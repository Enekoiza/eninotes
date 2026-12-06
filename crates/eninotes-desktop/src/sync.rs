//! What the app needs from the sync (FR-SY-01 to FR-SY-05), and the live
//! service that provides it.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use eframe::egui::Context;
use eninotes_proto::LoginRequest;
use eninotes_store::Store;
#[cfg(windows)]
use eninotes_sync::WindowsCredentials;
use eninotes_sync::{CredentialStore, Engine, Error, HttpApi, Scheduler, Status, Summary, Timing};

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
    Other(String),
}

pub trait SyncService {
    fn status(&self) -> Status;
    fn is_signed_in(&self) -> bool;
    /// Starts a round now (FR-SY-05).
    fn sync_now(&self);
    /// Something changed here; a round follows once the user pauses (FR-SY-02).
    fn local_change(&self);
    fn sign_in(&mut self, request: &SignIn) -> Result<(), SignInError>;
    fn sign_out(&mut self);
    /// Whether a round brought changes since the last call: the app reads
    /// them again.
    fn take_updates(&self) -> bool;
}

/// The name of the Credential Manager entry (FR-SY-01).
const CREDENTIAL_SERVICE: &str = "eninotes";
const SERVER_URL_KEY: &str = "server_url";

/// Syncs the database at `path` in a thread of its own, which has its own
/// connection to it.
pub struct LiveSync {
    path: PathBuf,
    context: Context,
    updates: Arc<AtomicBool>,
    scheduler: Option<Scheduler>,
}

impl LiveSync {
    /// Picks up where the last run left off, if the device was signed in.
    pub fn start(path: PathBuf, context: Context) -> Self {
        let mut live = Self {
            path,
            context,
            updates: Arc::default(),
            scheduler: None,
        };
        live.resume_saved();
        live
    }

    fn credentials() -> impl CredentialStore + Send + 'static {
        #[cfg(windows)]
        {
            WindowsCredentials::new(CREDENTIAL_SERVICE)
        }
        #[cfg(not(windows))]
        {
            // Only Windows is supported (SRS 1): elsewhere nothing is kept.
            eninotes_sync::MemoryCredentials::default()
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
            let engine = Engine::new(HttpApi::new(&url), Self::credentials());
            self.start_scheduler(engine);
        }
    }

    fn start_scheduler(
        &mut self,
        mut engine: Engine<HttpApi, impl CredentialStore + Send + 'static>,
    ) {
        let path = self.path.clone();
        let updates = self.updates.clone();
        let context = self.context.clone();
        let mut store: Option<Store> = None;
        self.scheduler = Some(Scheduler::spawn(
            Timing::default(),
            move || {
                if store.is_none() {
                    store = Some(Store::open(&path).map_err(Error::from)?);
                }
                let store = store.as_ref().expect("opened just above");
                engine.sync_once(store)
            },
            move |_: &Status, summary: Option<Summary>| {
                if summary.is_some_and(|s| s.pulled > 0) {
                    updates.store(true, Ordering::SeqCst);
                }
                context.request_repaint();
            },
        ));
    }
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

    fn sign_in(&mut self, request: &SignIn) -> Result<(), SignInError> {
        let url = request.server_url.trim();
        let store = Store::open(&self.path).map_err(|e| SignInError::Other(e.to_string()))?;
        let mut engine = Engine::new(HttpApi::new(url), Self::credentials());
        engine
            .login(
                &store,
                &LoginRequest {
                    email: request.email.trim().to_owned(),
                    password: request.password.clone(),
                    device_name: request.device_name.trim().to_owned(),
                },
            )
            .map_err(|error| match error {
                Error::Unauthorized => SignInError::Rejected,
                Error::Offline(_) => SignInError::Offline,
                other => SignInError::Other(other.to_string()),
            })?;
        store
            .set_sync_value(SERVER_URL_KEY, url)
            .map_err(|e| SignInError::Other(e.to_string()))?;
        drop(store);
        // Replaces any session that was running.
        self.scheduler = None;
        self.start_scheduler(engine);
        Ok(())
    }

    fn sign_out(&mut self) {
        self.scheduler = None;
        // The notes stay; only the session goes.
        Self::credentials().clear().ok();
    }

    fn take_updates(&self) -> bool {
        self.updates.swap(false, Ordering::SeqCst)
    }
}
