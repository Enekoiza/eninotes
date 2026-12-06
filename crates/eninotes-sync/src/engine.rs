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
}

pub struct Engine<A, C> {
    api: A,
    credentials: C,
    access: Option<Access>,
}

impl<A: Api, C: CredentialStore> Engine<A, C> {
    pub fn new(api: A, credentials: C) -> Self {
        Self {
            api,
            credentials,
            access: None,
        }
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

    /// Sends what is queued and fetches what is new. A device that has never
    /// pulled fetches first, so that it takes the server's Inbox before it
    /// could send its own.
    pub fn sync_once(&mut self, store: &Store) -> Result<Summary> {
        let mut summary = Summary::default();
        let first_time = store.sync_value("last_pulled_rev")?.is_none();
        if first_time {
            self.pull(store, &mut summary)?;
            self.push(store, &mut summary)?;
        } else {
            self.push(store, &mut summary)?;
            self.pull(store, &mut summary)?;
        }
        Ok(summary)
    }

    fn push(&mut self, store: &Store, summary: &mut Summary) -> Result<()> {
        loop {
            let changes = store.pending_changes(PUSH_BATCH)?;
            if changes.is_empty() {
                return Ok(());
            }
            let request = PushRequest {
                changes: changes.clone(),
            };
            let response = match self.with_token(|api, token| api.push(token, &request)) {
                Ok(response) => response,
                Err(Error::Rejected { status, .. }) if is_refusal(status) && changes.len() > 1 => {
                    // The server applies a push as one transaction, so a refused
                    // batch changed nothing and sending its changes one at a time
                    // is safe: one refused change does not hold back the rest.
                    self.push_one_by_one(store, &changes, summary)?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let settled = settled_of(&changes, &response);
            if settled.is_empty() {
                return Err(Error::Rejected {
                    status: 200,
                    detail: "the server answered none of the changes sent".into(),
                });
            }
            store.settle_pushed(&settled)?;
            summary.pushed += settled.len();
        }
    }

    /// Sends the changes of a refused batch one by one, each with the id it
    /// already has. Returns the first refusal, after the others were tried.
    fn push_one_by_one(
        &mut self,
        store: &Store,
        changes: &[Change],
        summary: &mut Summary,
    ) -> Result<()> {
        let mut refused = None;
        for change in changes {
            let request = PushRequest {
                changes: vec![change.clone()],
            };
            match self.with_token(|api, token| api.push(token, &request)) {
                Ok(response) => {
                    let settled = settled_of(std::slice::from_ref(change), &response);
                    if settled.is_empty() {
                        refused.get_or_insert(Error::Rejected {
                            status: 200,
                            detail: "the server answered none of the changes sent".into(),
                        });
                        continue;
                    }
                    store.settle_pushed(&settled)?;
                    summary.pushed += settled.len();
                }
                Err(Error::Rejected { status, detail }) if is_refusal(status) => {
                    refused.get_or_insert(Error::Rejected { status, detail });
                }
                Err(error) => return Err(error),
            }
        }
        refused.map_or(Ok(()), Err)
    }

    fn pull(&mut self, store: &Store, summary: &mut Summary) -> Result<()> {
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
                // Pending changes went out before this pull, so nothing is lost.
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
    /// goes on untouched until the server has accepted the login and the store
    /// has recorded the account; only then does it end and the new token is
    /// kept.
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
        if !handover.sessions.is_current(handover.expected) {
            return Err(Error::NotSignedIn);
        }
        store.begin_session(server_url, &request.email)?;
        let session = handover
            .sessions
            .begin_after(handover.expected)
            .ok_or(Error::NotSignedIn)?;
        let mut engine = Engine::new(api, handover.sessions.guard(session, credentials));
        engine.keep(store, &tokens)?;
        Ok((engine, session))
    }
}

/// Whether the server refused a change itself, rather than being busy or down.
fn is_refusal(status: u16) -> bool {
    matches!(status, 400 | 404 | 409 | 413)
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
