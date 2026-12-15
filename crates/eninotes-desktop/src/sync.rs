//! What the app needs from the sync (FR-SY-01 to FR-SY-05), and the live
//! service that provides it.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

use crate::window::Repaint;
use eninotes_proto::{DeviceInfo, LoginRequest, McpActivity, McpSettings, McpStatus};
use eninotes_store::Store;
#[cfg(windows)]
use eninotes_sync::WindowsCredentials;
use eninotes_sync::{
    CredentialStore, Engine, Error, Failure, Guarded, Handover, HttpApi, ManagementApi, Scheduler,
    Sessions, Status, Summary, Timing, server_url,
};

/// What the sign-in dialog collects.
#[derive(Clone, Debug)]
pub struct SignIn {
    pub server_url: String,
    pub email: String,
    pub password: String,
    pub device_name: String,
}

#[derive(Debug)]
pub enum SignInError {
    /// The server refused the email or the password.
    Rejected,
    /// The server could not be reached.
    Offline,
    /// The address is not `https://`, nor `http://` for this same PC.
    InsecureUrl,
    /// A sign-out or another sign-in came first; nothing changed.
    Replaced,
    /// Anything else, for the user.
    Failed(Failure),
}

/// What the "Claude integration" screen asks of the server (SRS 8.3).
#[derive(Clone, Debug, PartialEq)]
pub enum McpRequest {
    Load,
    /// Turns the integration on, or replaces the key.
    NewKey,
    Revoke,
    /// Generates or replaces the key of the claude.ai connector.
    NewRemoteKey,
    RevokeRemoteKey,
    Save(McpSettings),
}

/// How the integration stands after a request.
#[derive(Clone)]
pub struct McpReply {
    /// Only after [`McpRequest::NewKey`].
    pub new_key: Option<String>,
    /// Only after [`McpRequest::NewRemoteKey`].
    pub new_remote_key: Option<String>,
    pub status: McpStatus,
    pub activity: Vec<McpActivity>,
}

/// What the list of devices asks of the server (FR-SY-07).
#[derive(Clone, Debug, PartialEq)]
pub enum DeviceRequest {
    Load,
    Revoke(String),
}

#[derive(Debug)]
pub enum McpError {
    SignedOut,
    Offline,
    Failed(Failure),
}

pub trait SyncService {
    fn status(&self) -> Status;
    fn is_signed_in(&self) -> bool;
    /// Starts a round now (FR-SY-05).
    fn sync_now(&self);
    /// Something changed here; a round follows once the user pauses (FR-SY-02).
    fn local_change(&self);
    /// The window has the focus again: what changed elsewhere is worth asking for.
    fn window_focused(&self) {}
    /// Sends what is queued before the app ends, waiting no longer than `wait`.
    fn flush(&self, _wait: Duration) {}
    /// Starts signing in without waiting for the server; `poll_sign_in` says
    /// how it went.
    fn sign_in(&mut self, request: &SignIn);
    /// The outcome of the sign-in that was started, once there is one.
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>>;
    fn sign_out(&mut self);
    /// Whether a round brought changes since the last call: the app reads
    /// them again.
    fn take_updates(&self) -> bool;
    /// While the first download runs, how many items have arrived.
    fn downloading(&self) -> Option<usize> {
        None
    }
    /// The server this PC is signed in to.
    fn server_url(&self) -> Option<String> {
        None
    }
    /// Starts a request about the MCP integration without waiting for the
    /// server; `poll_manage` says how it went.
    fn manage(&mut self, _request: McpRequest) {}
    fn poll_manage(&mut self) -> Option<Result<McpReply, McpError>> {
        None
    }
    /// Starts a request about the devices; `poll_devices` brings the list as
    /// it stands afterwards.
    fn devices(&mut self, _request: DeviceRequest) {}
    fn poll_devices(&mut self) -> Option<Result<Vec<DeviceInfo>, McpError>> {
        None
    }
}

/// The name of the Credential Manager entry (FR-SY-01).
const CREDENTIAL_SERVICE: &str = "eninotes";
const SERVER_URL_KEY: &str = "server_url";

#[cfg(windows)]
type Credentials = WindowsCredentials;
// Only Windows is supported (SRS 1): elsewhere nothing is kept.
#[cfg(not(windows))]
type Credentials = eninotes_sync::MemoryCredentials;

type SessionEngine = Engine<HttpApi, Guarded<Credentials>>;

/// A sign-in running on a thread of its own.
struct Attempt {
    outcome: Receiver<Result<(SessionEngine, u64), SignInError>>,
    url: String,
}

/// Syncs the database at `path` in a thread of its own, which has its own
/// connection to it.
pub struct LiveSync {
    path: PathBuf,
    context: Repaint,
    updates: Arc<AtomicBool>,
    downloading: Arc<Mutex<Option<usize>>>,
    scheduler: Option<Scheduler<SessionEngine>>,
    /// The server of the running session.
    url: Option<String>,
    sessions: Sessions,
    /// Held by a round while it runs, and while a sign-in changes the store.
    rounds: Arc<Mutex<()>>,
    attempt: Option<Attempt>,
    /// An outcome known without asking the server.
    ready: Option<Result<(), SignInError>>,
    /// Where the answer to the last request about MCP will arrive.
    managing: Option<Receiver<Result<McpReply, McpError>>>,
    /// Where the answer to the last request about the devices will arrive.
    listing: Option<Receiver<Result<Vec<DeviceInfo>, McpError>>>,
}

impl LiveSync {
    /// Picks up where the last run left off, if the device was signed in.
    pub fn start(path: PathBuf, context: Repaint) -> Self {
        let mut live = Self {
            path,
            context,
            updates: Arc::default(),
            downloading: Arc::default(),
            scheduler: None,
            url: None,
            sessions: Sessions::default(),
            rounds: Arc::default(),
            attempt: None,
            ready: None,
            managing: None,
            listing: None,
        };
        live.resume_saved();
        live
    }

    fn credentials() -> Credentials {
        #[cfg(windows)]
        {
            WindowsCredentials::new(CREDENTIAL_SERVICE)
        }
        #[cfg(not(windows))]
        {
            Credentials::default()
        }
    }

    fn resume_saved(&mut self) {
        let Ok(store) = Store::open(&self.path) else {
            return;
        };
        let Ok(Some(url)) = store.sync_value(SERVER_URL_KEY) else {
            return;
        };
        drop(store);
        if matches!(Self::credentials().load(), Ok(Some(_))) {
            let session = self.sessions.current();
            let credentials = self.sessions.guard(session, Self::credentials());
            let engine = Engine::new(HttpApi::new(&url), credentials);
            self.url = Some(url);
            self.start_scheduler(engine, session);
        }
    }

    /// Runs a request on the sync thread, which owns the tokens: two users of
    /// one refresh token would spend it twice.
    fn ask<T: Send + 'static>(
        &self,
        call: impl FnOnce(&mut SessionEngine) -> eninotes_sync::Result<T> + Send + 'static,
    ) -> Receiver<Result<T, McpError>> {
        let (send, answer) = mpsc::channel();
        let Some(scheduler) = &self.scheduler else {
            send.send(Err(McpError::SignedOut)).ok();
            return answer;
        };
        let (sessions, rounds, context) = (
            self.sessions.clone(),
            self.rounds.clone(),
            self.context.clone(),
        );
        let session = sessions.current();
        scheduler.run(move |engine| {
            let _turn = rounds.lock().unwrap_or_else(PoisonError::into_inner);
            let result = if sessions.is_current(session) {
                call(engine).map_err(mcp_error)
            } else {
                Err(McpError::SignedOut)
            };
            send.send(result).ok();
            context.request_repaint();
        });
        answer
    }

    fn start_scheduler(&mut self, mut engine: SessionEngine, session: u64) {
        // Each page is shown as it arrives, also if the round fails later.
        let (updates, downloading, context) = (
            self.updates.clone(),
            self.downloading.clone(),
            self.context.clone(),
        );
        engine.on_page(move |page| {
            if page.received > 0 {
                updates.store(true, Ordering::SeqCst);
            }
            if page.first {
                *downloading.lock().unwrap_or_else(PoisonError::into_inner) = Some(page.received);
            }
            context.request_repaint();
        });
        // A notebook brought back is in the store before the round sends it.
        let (restored, repaint) = (self.updates.clone(), self.context.clone());
        engine.on_restore(move |_| {
            restored.store(true, Ordering::SeqCst);
            repaint.request_repaint();
        });
        let downloading = self.downloading.clone();
        let starting = self.context.clone();
        let path = self.path.clone();
        let updates = self.updates.clone();
        let context = self.context.clone();
        let sessions = self.sessions.clone();
        let rounds = self.rounds.clone();
        let mut store: Option<Store> = None;
        self.scheduler = Some(Scheduler::spawn_with_state(
            Timing::default(),
            engine,
            move |engine: &mut SessionEngine| {
                // The status bar says "syncing" while the round runs.
                starting.request_repaint();
                let _turn = rounds.lock().unwrap_or_else(PoisonError::into_inner);
                // A round of a session that has ended must not sync.
                if !sessions.is_current(session) {
                    return Err(Error::NotSignedIn);
                }
                if store.is_none() {
                    store = Some(
                        Store::open(&path)
                            .map_err(Error::from)
                            .inspect_err(|error| tracing::error!("sync round failed: {error}"))?,
                    );
                }
                let store = store.as_ref().expect("opened just above");
                engine
                    .sync_once(store)
                    .inspect_err(|error| tracing::error!("sync round failed: {error}"))
            },
            move |_: &Status, summary: Option<Summary>| {
                *downloading.lock().unwrap_or_else(PoisonError::into_inner) = None;
                if brings_updates(summary) {
                    updates.store(true, Ordering::SeqCst);
                }
                context.request_repaint();
            },
        ));
    }
}

/// Whether a round that ended with `summary` changed what the app shows.
fn brings_updates(summary: Option<Summary>) -> bool {
    summary.is_some_and(|s| s.pulled > 0 || s.restored > 0)
}

/// Does what was asked and reads how the integration stands afterwards.
fn perform(engine: &mut SessionEngine, request: &McpRequest) -> eninotes_sync::Result<McpReply> {
    match request {
        McpRequest::Load | McpRequest::NewKey | McpRequest::NewRemoteKey => {}
        McpRequest::Revoke => engine.manage(|api, token| api.revoke_mcp_key(token))?,
        McpRequest::RevokeRemoteKey => {
            engine.manage(|api, token| api.revoke_mcp_remote_key(token))?;
        }
        McpRequest::Save(settings) => {
            engine.manage(|api, token| api.save_mcp_settings(token, settings))?;
        }
    }
    let mut reply = McpReply {
        new_key: None,
        new_remote_key: None,
        status: engine.manage(|api, token| api.mcp_status(token))?,
        activity: engine.manage(|api, token| api.mcp_activity(token))?,
    };
    // Last, so that nothing can fail after it and lose the only sight of the key.
    if *request == McpRequest::NewKey {
        let key = engine.manage(|api, token| api.new_mcp_key(token))?.api_key;
        reply.status.enabled = true;
        reply.status.key_hint = hint(&key);
        reply.new_key = Some(key);
    }
    if *request == McpRequest::NewRemoteKey {
        let key = engine
            .manage(|api, token| api.new_mcp_remote_key(token))?
            .api_key;
        reply.status.remote_key_hint = hint(&key);
        reply.new_remote_key = Some(key);
    }
    Ok(reply)
}

/// What the server will say of a key it has just made.
fn hint(key: &str) -> Option<String> {
    key.get(key.len().saturating_sub(4)..).map(str::to_owned)
}

fn mcp_error(error: Error) -> McpError {
    tracing::error!("server request failed: {error}");
    match error {
        Error::Unauthorized | Error::NotSignedIn => McpError::SignedOut,
        Error::Offline(_) => McpError::Offline,
        other => McpError::Failed(other.failure()),
    }
}

fn sign_in_error(error: Error) -> SignInError {
    tracing::error!("sign-in failed: {error}");
    match error {
        Error::Unauthorized => SignInError::Rejected,
        Error::Offline(_) => SignInError::Offline,
        Error::NotSignedIn => SignInError::Replaced,
        other => SignInError::Failed(other.failure()),
    }
}

/// The answer that was waited for, once it is there.
fn answer<T>(waiting: &mut Option<Receiver<Result<T, McpError>>>) -> Option<Result<T, McpError>> {
    let result = match waiting.as_ref()?.try_recv() {
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(McpError::Failed(Failure::Unexpected)),
        Ok(result) => result,
    };
    *waiting = None;
    Some(result)
}

impl SyncService for LiveSync {
    fn status(&self) -> Status {
        self.scheduler
            .as_ref()
            .map_or(Status::SignedOut, Scheduler::status)
    }

    fn is_signed_in(&self) -> bool {
        self.scheduler.is_some()
    }

    fn sync_now(&self) {
        if let Some(scheduler) = &self.scheduler {
            scheduler.sync_now();
        }
    }

    fn local_change(&self) {
        if let Some(scheduler) = &self.scheduler {
            scheduler.local_change();
        }
    }

    fn window_focused(&self) {
        if let Some(scheduler) = &self.scheduler {
            scheduler.focused();
        }
    }

    fn flush(&self, wait: Duration) {
        if let Some(scheduler) = &self.scheduler {
            scheduler.flush(wait);
        }
    }

    fn sign_in(&mut self, request: &SignIn) {
        self.attempt = None;
        self.ready = None;
        // An earlier attempt can no longer take over.
        let attempt = self.sessions.new_attempt();
        let Some(url) = server_url(&request.server_url) else {
            self.ready = Some(Err(SignInError::InsecureUrl));
            return;
        };
        // The running session goes on until the new one takes over.
        let expected = self.sessions.current();
        let sessions = self.sessions.clone();
        let login = LoginRequest {
            email: request.email.trim().to_owned(),
            password: request.password.clone(),
            device_name: request.device_name.trim().to_owned(),
        };
        let (path, rounds, context) =
            (self.path.clone(), self.rounds.clone(), self.context.clone());
        let saved_url = url.clone();
        let (send, outcome) = mpsc::channel();
        // The server may take a while: the window must stay alive meanwhile.
        std::thread::spawn(move || {
            let result = (|| {
                let store = Store::open(&path).map_err(|error| {
                    tracing::error!("cannot open the notes to sign in: {error}");
                    SignInError::Failed(Failure::Store)
                })?;
                let handover = Handover {
                    sessions: &sessions,
                    expected,
                    rounds: &rounds,
                    attempt,
                };
                Engine::sign_in(
                    HttpApi::new(&url),
                    Self::credentials(),
                    &handover,
                    &store,
                    &url,
                    &login,
                )
                .map_err(sign_in_error)
            })();
            send.send(result).ok();
            context.request_repaint();
        });
        self.attempt = Some(Attempt {
            outcome,
            url: saved_url,
        });
    }

    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        if let Some(ready) = self.ready.take() {
            return Some(ready);
        }
        let attempt = self.attempt.as_ref()?;
        let url = attempt.url.clone();
        let result = match attempt.outcome.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(SignInError::Failed(Failure::Unexpected)),
            Ok(result) => result,
        };
        self.attempt = None;
        match result {
            Ok((engine, session)) if self.sessions.is_current(session) => {
                // Replacing the scheduler stops the old one.
                self.url = Some(url);
                self.start_scheduler(engine, session);
                Some(Ok(()))
            }
            Ok(_) => Some(Err(SignInError::Replaced)),
            Err(error) => Some(Err(error)),
        }
    }

    fn sign_out(&mut self) {
        self.attempt = None;
        self.managing = None;
        self.listing = None;
        self.ready = None;
        self.scheduler = None;
        self.url = None;
        // The notes stay; only the session goes.
        self.sessions.end(|| {
            Self::credentials().clear().ok();
        });
    }

    fn take_updates(&self) -> bool {
        self.updates.swap(false, Ordering::SeqCst)
    }

    fn server_url(&self) -> Option<String> {
        self.url.clone()
    }

    fn downloading(&self) -> Option<usize> {
        *self
            .downloading
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn manage(&mut self, request: McpRequest) {
        self.managing = Some(self.ask(move |engine| perform(engine, &request)));
    }

    fn devices(&mut self, request: DeviceRequest) {
        self.listing = Some(self.ask(move |engine| {
            if let DeviceRequest::Revoke(id) = &request {
                engine.manage(|api, token| api.revoke_device(token, id))?;
            }
            engine.manage(|api, token| api.devices(token))
        }));
    }

    fn poll_devices(&mut self) -> Option<Result<Vec<DeviceInfo>, McpError>> {
        answer(&mut self.listing)
    }

    fn poll_manage(&mut self) -> Option<Result<McpReply, McpError>> {
        answer(&mut self.managing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_updates_the_screen_only_when_it_brought_something() {
        assert!(!brings_updates(None));
        assert!(!brings_updates(Some(Summary::default())));
        assert!(!brings_updates(Some(Summary {
            pushed: 3,
            resynced: true,
            ..Summary::default()
        })));
        assert!(brings_updates(Some(Summary {
            pulled: 1,
            ..Summary::default()
        })));
        assert!(brings_updates(Some(Summary {
            restored: 1,
            ..Summary::default()
        })));
    }
}
