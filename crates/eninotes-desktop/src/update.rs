//! What the app needs from the updater (NFR-16): whether a new version is
//! out, and installing it when the user asks.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use cargo_packager_updater::{Config, Update, UpdaterBuilder, semver::Version};
use eframe::egui::Context;

/// Where the update stands, as far as the user needs to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    /// Nothing to offer: no newer version, or it could not be found out.
    Idle,
    /// A newer version is out; the user can install it.
    Available { version: String },
    /// Downloading or installing it.
    Installing,
    /// The install did not complete.
    Failed,
}

pub trait UpdateService {
    fn state(&self) -> UpdateState;
    /// Looks for a newer version without waiting for the answer.
    fn check(&self);
    /// Downloads and installs the version on offer. The app has already
    /// saved what was open.
    fn install(&self);
}

/// Where the release workflow publishes the manifest of the newest release.
const MANIFEST_URL: &str =
    "https://github.com/Enekoiza/eninotes/releases/latest/download/latest.json";

/// The public half of the key that signs the installers; the private half
/// is a secret of the repository.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ1QjkzQUE4NjgxMkIzNTgKUldSWXN4Sm9xRHE1UmNLQVJlcjlIcG1NTzJYZ01BRUo3ZnRUMFFrKzl5Mm9Rbk1DM290cWkwVEEK";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The updater settings of the released app.
pub fn release_config() -> Config {
    Config {
        endpoints: vec![MANIFEST_URL.parse().expect("a valid address")],
        pubkey: PUBLIC_KEY.to_owned(),
        ..Default::default()
    }
}

struct Inner {
    state: UpdateState,
    /// What `Available` and `Failed` refer to.
    update: Option<Update>,
    checking: bool,
}

/// Looks for new versions and installs them on threads of its own.
pub struct LiveUpdates {
    config: Config,
    current: Version,
    context: Context,
    inner: Arc<Mutex<Inner>>,
}

impl LiveUpdates {
    /// `current` is the version that is running.
    pub fn start(config: Config, current: Version, context: Context) -> Self {
        Self {
            config,
            current,
            context,
            inner: Arc::new(Mutex::new(Inner {
                state: UpdateState::Idle,
                update: None,
                checking: false,
            })),
        }
    }

    pub fn is_checking(&self) -> bool {
        lock(&self.inner).checking
    }
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl UpdateService for LiveUpdates {
    fn state(&self) -> UpdateState {
        lock(&self.inner).state.clone()
    }

    fn check(&self) {
        {
            let mut inner = lock(&self.inner);
            if inner.checking || inner.state == UpdateState::Installing {
                return;
            }
            inner.checking = true;
        }
        let (config, current) = (self.config.clone(), self.current.clone());
        let (inner, context) = (self.inner.clone(), self.context.clone());
        thread::spawn(move || {
            let found = UpdaterBuilder::new(current, config)
                .timeout(REQUEST_TIMEOUT)
                .build()
                .and_then(|updater| updater.check());
            let mut inner = lock(&inner);
            inner.checking = false;
            match found {
                // Never in the way of an install that started meanwhile.
                Ok(Some(_)) if inner.state == UpdateState::Installing => {}
                Ok(Some(update)) => {
                    inner.state = UpdateState::Available {
                        version: update.version.clone(),
                    };
                    inner.update = Some(update);
                }
                Ok(None) => {
                    if matches!(inner.state, UpdateState::Available { .. }) {
                        inner.state = UpdateState::Idle;
                        inner.update = None;
                    }
                }
                // Offline, or a server that is down: what was known stays.
                Err(e) => eprintln!("cannot check for updates: {e}"),
            }
            drop(inner);
            context.request_repaint();
        });
    }

    fn install(&self) {
        let update = {
            let mut inner = lock(&self.inner);
            if !matches!(
                inner.state,
                UpdateState::Available { .. } | UpdateState::Failed
            ) {
                return;
            }
            let Some(update) = inner.update.clone() else {
                return;
            };
            inner.state = UpdateState::Installing;
            update
        };
        self.context.request_repaint();
        let (inner, context) = (self.inner.clone(), self.context.clone());
        thread::spawn(move || {
            // On Windows this ends the process once the installer has started.
            if let Err(e) = update.download_and_install() {
                eprintln!("cannot install the update: {e}");
                lock(&inner).state = UpdateState::Failed;
                context.request_repaint();
            }
        });
    }
}
