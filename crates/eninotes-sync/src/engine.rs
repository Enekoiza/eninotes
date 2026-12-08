//! One round of sync (SRS 6.2, 6.3, 6.5).

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use eninotes_proto::{
    Change, Group, LoginRequest, Outcome, PushRequest, PushResponse, TokenResponse,
};
use eninotes_store::{Settled, Store};

use crate::{Api, CredentialStore, Error, Guarded, Result, Sessions};

/// A push carries at most this many changes (SRS 6.2).
const PUSH_BATCH: usize = 200;
/// A pull asks for at most this many rows (SRS 6.3).
const PULL_PAGE: u32 = 500;
/// Renew an access token a little before it runs out.
const TOKEN_MARGIN: Duration = Duration::from_secs(30);

/// What a round did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Changes the server accepted.
    pub pushed: usize,
    /// Rows received.
    pub pulled: usize,
    /// Whether everything was fetched again after a `Gone`.
    pub resynced: bool,
    /// Deleted notebooks brought back because they still hold a live note,
    /// counted each time one comes back.
    pub restored: usize,
}

/// A page of a download that has just been applied.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    /// Part of the first download of this device (FR-SY-08).
    pub first: bool,
    /// Rows received so far in this download.
    pub received: usize,
}

struct Access {
    token: String,
    expires: Instant,
}

/// What a sign-in needs to take over from the session that is running.
pub struct Handover<'a> {
    pub sessions: &'a Sessions,
    /// The session the sign-in replaces.
    pub expected: u64,
    /// Held by every round of sync, so that a sign-in never changes the
    /// account under one.
    pub rounds: &'a Mutex<()>,
    /// The attempt this sign-in is, from `Sessions::new_attempt`.
    pub attempt: u64,
}

pub struct Engine<A, C> {
    api: A,
    credentials: C,
    access: Option<Access>,
    on_page: Option<Box<dyn Fn(Page) + Send>>,
    on_restore: Option<Box<dyn Fn(usize) + Send>>,
}

impl<A: Api, C: CredentialStore> Engine<A, C> {
    pub fn new(api: A, credentials: C) -> Self {
        Self {
            api,
            credentials,
            access: None,
            on_page: None,
            on_restore: None,
        }
    }

    /// `hear` is told of each page as soon as it is in the store.
    pub fn on_page(&mut self, hear: impl Fn(Page) + Send + 'static) {
        self.on_page = Some(Box::new(hear));
    }

    /// `hear` is told how many deleted notebooks were brought back as soon as
    /// that is in the store, also if the rest of the round then fails.
    pub fn on_restore(&mut self, hear: impl Fn(usize) + Send + 'static) {
        self.on_restore = Some(Box::new(hear));
    }

    pub fn credentials(&self) -> &C {
        &self.credentials
    }

    /// Signs this device in and keeps the refresh token in the credential
    /// store, never in the database (FR-SY-01).
    pub fn login(&mut self, store: &Store, request: &LoginRequest) -> Result<()> {
        let tokens = self.api.login(request)?;
        self.keep(store, &tokens)
    }

    /// Keeps what a login gave. If it cannot all be kept, no token is left
    /// behind.
    fn keep(&mut self, store: &Store, tokens: &TokenResponse) -> Result<()> {
        let kept = self
            .credentials
            .save(&tokens.refresh_token)
            .and_then(|()| Ok(store.set_sync_value("device_id", &tokens.device_id)?));
        if let Err(error) = kept {
            self.credentials.clear().ok();
            return Err(error);
        }
        self.remember(&tokens.access_token, tokens.expires_in);
        Ok(())
    }

    /// Forgets the session of this device; its notes stay.
    pub fn sign_out(&mut self) -> Result<()> {
        self.access = None;
        self.credentials.clear()
    }

    /// Runs a call that is not part of a sync with this device's session.
    pub fn manage<T>(&mut self, call: impl Fn(&A, &str) -> Result<T>) -> Result<T> {
        self.with_token(call)
    }

    /// Sends what is queued and fetches what is new. A device that has never
    /// pulled fetches first, so that it takes the server's Inbox before it
    /// could send its own. A refused change stays queued; the others and the
    /// pull still go, then the refusal is returned with what the round did.
    /// Every push that sends something is followed by a pull. After the last
    /// pull, deleted notebooks that still hold a live note are brought back and
    /// sent; once more if the pull after that brings another such delete.
    pub fn sync_once(&mut self, store: &Store) -> Result<Summary> {
        let mut summary = Summary::default();
        let first_time = store.sync_value("last_pulled_rev")?.is_none();
        let mut refused = if first_time {
            self.pull(store, &mut summary)?;
            self.push_then_pull(store, &mut summary)?
        } else {
            let refused = self.push(store, &mut summary)?;
            self.pull(store, &mut summary)?;
            refused
        };
        // The pull that follows a restore can bring the delete of another notebook
        // that still holds a live note: one more pass, after that last pull, at most.
        for _ in 0..2 {
            let restored = store.restore_notebooks_in_use()?;
            if restored == 0 {
                break;
            }
            summary.restored += restored as usize;
            if let Some(hear) = &self.on_restore {
                hear(restored as usize);
            }
            let again = self.push_then_pull(store, &mut summary)?;
            refused = refused.or(again);
        }
        match refused {
            None => Ok(summary),
            Some(cause) => Err(Error::Refused {
                cause: Box::new(cause),
                summary,
            }),
        }
    }

    /// Sends what is queued and, if anything went out, pulls: the server takes a
    /// stale base as this device's own only while its device id stays the same,
    /// and a new sign-in gets a new one, so what this device wrote must be seen
    /// at its new revisions before it is edited again.
    fn push_then_pull(&mut self, store: &Store, summary: &mut Summary) -> Result<Option<Error>> {
        let before = summary.pushed;
        let refused = self.push(store, summary)?;
        if summary.pushed > before {
            self.pull(store, summary)?;
        }
        Ok(refused)
    }

    /// Sends everything queued that the server does not refuse. Returns the
    /// first refusal, if there was one.
    fn push(&mut self, store: &Store, summary: &mut Summary) -> Result<Option<Error>> {
        let mut refusals = Refusals::default();
        loop {
            // Refused changes stay queued and come first: ask for enough to
            // see past them.
            let changes: Vec<Change> = store
                .pending_changes(PUSH_BATCH + refusals.ids.len())?
                .into_iter()
                .filter(|change| !refusals.ids.contains(&change.id))
                .take(PUSH_BATCH)
                .collect();
            if changes.is_empty() {
                return Ok(refusals.first);
            }
            let request = PushRequest {
                changes: changes.clone(),
            };
            let response = match self.with_token(|api, token| api.push(token, &request)) {
                Ok(response) => response,
                Err(error) if is_refusal(&error) => {
                    // The server applies a push as one transaction, so a refused
                    // batch changed nothing and sending its changes one at a time
                    // is safe: one refused change does not hold back the rest.
                    if let [change] = changes.as_slice() {
                        refusals.add(change, error);
                    } else {
                        self.push_one_by_one(store, &changes, summary, &mut refusals)?;
                    }
                    continue;
                }
                Err(error) => return Err(error),
            };
            let settled = settled_of(&changes, &response);
            if settled.is_empty() {
                return Err(Error::Unanswered);
            }
            store.settle_pushed(&settled)?;
            summary.pushed += settled.len();
        }
    }

    /// Sends the changes of a refused batch one by one, each with the id it
    /// already has. The refused ones are noted in `refusals`.
    fn push_one_by_one(
        &mut self,
        store: &Store,
        changes: &[Change],
        summary: &mut Summary,
        refusals: &mut Refusals,
    ) -> Result<()> {
        for change in changes {
            let request = PushRequest {
                changes: vec![change.clone()],
            };
            match self.with_token(|api, token| api.push(token, &request)) {
                Ok(response) => {
                    let settled = settled_of(std::slice::from_ref(change), &response);
                    if settled.is_empty() {
                        refusals.add(change, Error::Unanswered);
                        continue;
                    }
                    store.settle_pushed(&settled)?;
                    summary.pushed += settled.len();
                }
                Err(error) if is_refusal(&error) => refusals.add(change, error),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn pull(&mut self, store: &Store, summary: &mut Summary) -> Result<()> {
        let first = store.sync_value("last_pulled_rev")?.is_none();
        let before = summary.pulled;
        let mut since = match store.sync_value("last_pulled_rev")? {
            Some(text) => text.parse().unwrap_or(0),
            None => 0,
        };
        // A resync cut short starts again: the rows seen so far are forgotten
        // with the process, and what was not seen would be taken as purged.
        let mut resync = store.resync_pending()?;
        if resync {
            since = 0;
            summary.resynced = true;
        }
        let mut seen = Seen::default();
        loop {
            let page = match self.with_token(|api, token| api.pull(token, since, PULL_PAGE, resync))
            {
                Ok(page) => page,
                // Pending changes went out before this pull, or were refused by
                // the server and are still queued (a resync keeps rows with
                // changes to send), so nothing is lost.
                Err(Error::Gone) if !resync => {
                    store.begin_resync()?;
                    resync = true;
                    summary.resynced = true;
                    since = 0;
                    continue;
                }
                Err(error) => return Err(error),
            };
            if resync {
                seen.note(&page);
            }
            summary.pulled += page.notebooks.len() + page.notes.len();
            store.apply_pull(&page)?;
            if let Some(hear) = &self.on_page {
                hear(Page {
                    first,
                    received: summary.pulled - before,
                });
            }
            since = page.next_since;
            if !page.has_more {
                break;
            }
        }
        if resync {
            store.drop_unseen(&seen.notebooks, &seen.notes)?;
        }
        Ok(())
    }

    /// Runs a call with an access token, renewing it once if the server says
    /// it is no longer good.
    fn with_token<T>(&mut self, call: impl Fn(&A, &str) -> Result<T>) -> Result<T> {
        let cached = self.access.is_some();
        let token = self.access_token()?;
        match call(&self.api, &token) {
            Err(Error::Unauthorized) if cached => {
                self.access = None;
                let token = self.access_token()?;
                call(&self.api, &token)
            }
            other => other,
        }
    }

    fn access_token(&mut self) -> Result<String> {
        if let Some(access) = &self.access
            && access.expires > Instant::now()
        {
            return Ok(access.token.clone());
        }
        self.access = None;
        let stored = self.credentials.load()?.ok_or(Error::NotSignedIn)?;
        let tokens = self.api.refresh(&stored)?;
        // The old token is spent: keep the new one before anything else.
        self.credentials.save(&tokens.refresh_token)?;
        self.remember(&tokens.access_token, tokens.expires_in);
        Ok(tokens.access_token)
    }

    fn remember(&mut self, token: &str, expires_in: i64) {
        let lifetime = Duration::from_secs(expires_in.max(0) as u64);
        self.access = Some(Access {
            token: token.to_owned(),
            expires: Instant::now() + lifetime.saturating_sub(TOKEN_MARGIN),
        });
    }
}

impl<A: Api, C: CredentialStore> Engine<A, Guarded<C>> {
    /// Signs in as a new session that replaces `expected`. The running session
    /// goes on untouched until the server has accepted the login. From there
    /// the sign-in is atomic against a sign-out and against other attempts: no
    /// other can come between the check and the take-over. A failure before the
    /// account is recorded, or a failed save of the token that changed no
    /// account, leaves everything as it was. A failed save after the account
    /// changed cannot be undone: the running session ends and its token is
    /// cleared, so that it never syncs another account's store.
    pub fn sign_in(
        api: A,
        credentials: C,
        handover: &Handover<'_>,
        store: &Store,
        server_url: &str,
        request: &LoginRequest,
    ) -> Result<(Self, u64)> {
        let tokens = api.login(request)?;
        // No round of sync runs while the account changes.
        let _turn = handover
            .rounds
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // No sign-out or other sign-in can come between this check and the take-over.
        let take_over = handover
            .sessions
            .take_over(handover.expected, handover.attempt)
            .ok_or(Error::NotSignedIn)?;
        let mut before = Vec::new();
        for key in ["server_url", "account", "device_id"] {
            before.push((key, store.sync_value(key)?));
        }
        let reset = store.begin_session(server_url, &request.email, &tokens.device_id)?;
        if let Err(error) = credentials.save(&tokens.refresh_token) {
            let undone = !reset && store.restore_sync_values(&before).is_ok();
            if !undone {
                // The store now belongs to the new account, which cannot be
                // undone: the old token must never sync it.
                credentials.clear().ok();
                take_over.begin();
            }
            return Err(error);
        }
        let session = take_over.begin();
        let mut engine = Engine::new(api, handover.sessions.guard(session, credentials));
        engine.remember(&tokens.access_token, tokens.expires_in);
        Ok((engine, session))
    }
}

/// Whether the server refused a change itself, rather than being busy or down.
/// The server names the change it refuses ("change 3: ..."); a 400 or 404
/// without that is a failure of the request (a route that does not exist, a
/// proxy), not of a change.
fn is_refusal(error: &Error) -> bool {
    match error {
        Error::Rejected { status: 413, .. } => true,
        Error::Rejected {
            status: 400 | 404 | 409,
            detail,
        } => detail.starts_with("change "),
        _ => false,
    }
}

/// The changes the server refused in this round, which stay queued.
#[derive(Default)]
struct Refusals {
    ids: HashSet<String>,
    first: Option<Error>,
}

impl Refusals {
    fn add(&mut self, change: &Change, error: Error) {
        self.ids.insert(change.id.clone());
        self.first.get_or_insert(error);
    }
}

/// What the server said about each change it answered.
fn settled_of(changes: &[Change], response: &PushResponse) -> Vec<Settled> {
    changes
        .iter()
        .filter_map(|sent| {
            let result = response
                .results
                .iter()
                .find(|result| result.change_id == sent.change_id)?;
            Some(Settled {
                change_id: sent.change_id.clone(),
                entity: sent.entity,
                id: sent.id.clone(),
                // A conflict copy has no revision: the store fetches the row again.
                rev: (result.outcome != Outcome::ConflictCopy).then_some(result.rev),
                // A create keeps its id when the row is edited again, so the server may
                // answer it with what it was told the first time: its text proves nothing.
                content: if sent.created_at.is_some() {
                    None
                } else {
                    sent.groups.iter().find_map(|group| match group {
                        Group::Content { title, body } => Some((title.clone(), body.clone())),
                        _ => None,
                    })
                },
            })
        })
        .collect()
}

/// The rows a full resync brought, to tell what the server no longer has.
#[derive(Default)]
struct Seen {
    notebooks: HashSet<String>,
    notes: HashSet<String>,
}

impl Seen {
    fn note(&mut self, page: &eninotes_proto::PullResponse) {
        self.notebooks
            .extend(page.notebooks.iter().map(|row| row.id.clone()));
        self.notes
            .extend(page.notes.iter().map(|row| row.id.clone()));
    }
}
