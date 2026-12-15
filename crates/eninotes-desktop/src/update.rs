//! What the app needs from the updater (NFR-16): whether a new version is
//! out, and installing it when the user asks.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use crate::window::Repaint;
use cargo_packager_updater::{Config, Update, UpdaterBuilder, semver::Version};

/// Where the update stands, as far as the user needs to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    /// Nothing to offer: no newer version, or it could not be found out.
    Idle,
    /// A newer version is out; the user can install it.
    Available { version: String },
    /// Downloading it.
    Installing,
    /// Downloaded; installs once the app has saved what is open.
    ReadyToInstall,
    /// The install did not complete.
    Failed,
}

pub trait UpdateService {
    fn state(&self) -> UpdateState;
    /// Looks for a newer version without waiting for the answer.
    fn check(&self);
    /// Downloads the version on offer without waiting. Once it is downloaded
    /// the state is `ReadyToInstall`, or `Failed`. The app has already saved
    /// what was open.
    fn install(&self);
    /// Installs what was downloaded. The app saves first: on Windows the
    /// process ends here.
    fn finish_install(&self);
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

/// Downloads the installer of `update` and checks its signature.
///
/// No overall deadline: `REQUEST_TIMEOUT` suits the manifest, not an
/// installer of tens of MB. reqwest's blocking client still gives up after
/// 30 s without data.
pub fn download(update: &Update) -> cargo_packager_updater::Result<Vec<u8>> {
    let mut update = update.clone();
    update.timeout = None;
    update.download()
}

struct Inner {
    state: UpdateState,
    /// What `Available` and `Failed` refer to.
    update: Option<Update>,
    /// The installer, once downloaded.
    bytes: Option<Vec<u8>>,
    checking: bool,
}

/// Looks for new versions and installs them on threads of its own.
pub struct LiveUpdates {
    config: Config,
    current: Version,
    context: Repaint,
    inner: Arc<Mutex<Inner>>,
}

impl LiveUpdates {
    /// `current` is the version that is running.
    pub fn start(config: Config, current: Version, context: Repaint) -> Self {
        Self {
            config,
            current,
            context,
            inner: Arc::new(Mutex::new(Inner {
                state: UpdateState::Idle,
                update: None,
                bytes: None,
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
            if inner.checking
                || matches!(
                    inner.state,
                    UpdateState::Installing | UpdateState::ReadyToInstall
                )
            {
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
                Ok(Some(_))
                    if matches!(
                        inner.state,
                        UpdateState::Installing | UpdateState::ReadyToInstall
                    ) => {}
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
                Err(e) => tracing::error!("cannot check for updates: {e}"),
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
            match download(&update) {
                Ok(bytes) => {
                    let mut inner = lock(&inner);
                    inner.bytes = Some(bytes);
                    inner.state = UpdateState::ReadyToInstall;
                }
                Err(e) => {
                    tracing::error!("cannot download the update: {e}");
                    lock(&inner).state = UpdateState::Failed;
                }
            }
            context.request_repaint();
        });
    }

    fn finish_install(&self) {
        let (update, bytes) = {
            let mut inner = lock(&self.inner);
            if inner.state != UpdateState::ReadyToInstall {
                return;
            }
            let (Some(bytes), Some(update)) = (inner.bytes.take(), inner.update.clone()) else {
                inner.state = UpdateState::Failed;
                return;
            };
            inner.state = UpdateState::Installing;
            (update, bytes)
        };
        // On Windows this ends the process once the installer has started.
        if let Err(e) = update.install(bytes) {
            tracing::error!("cannot install the update: {e}");
            lock(&self.inner).state = UpdateState::Failed;
            self.context.request_repaint();
        }
    }
}
