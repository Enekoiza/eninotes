//! A stand-in for the server's MCP endpoints and for the key store.

use std::sync::{Arc, Mutex};

use eninotes_desktop::sync::{McpError, McpReply, McpRequest, SignIn, SignInError, SyncService};
use eninotes_proto::{McpActivity, McpSettings, McpStatus};
use eninotes_sync::{McpConnection, McpKeyStore, MemoryMcpKeys, Status};

pub const URL: &str = "https://notas.example.com";

pub fn key(end: &str) -> String {
    format!("enk_{}{end}", "0".repeat(60))
}

#[derive(Default)]
pub struct Server {
    pub signed_out: bool,
    /// What every request answers while set.
    pub fails: Option<fn() -> McpError>,
    pub hint: Option<String>,
    pub remote_hint: Option<String>,
    pub settings: McpSettings,
    pub activity: Vec<McpActivity>,
    pub requests: Vec<McpRequest>,
    pub pending: Option<Result<McpReply, McpError>>,
    /// While set, answers wait in `held` until released.
    pub hold: bool,
    pub held: Option<Result<McpReply, McpError>>,
    /// The session ran out: the status bar offers to sign in again.
    pub expired: bool,
    /// While set, a sign-in does not finish.
    pub sign_in_hold: bool,
    pub sign_in_error: Option<fn() -> SignInError>,
    pub sign_in_outcome: Option<Result<(), SignInError>>,
}

#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<Server>>);

impl Fake {
    pub fn with<T>(&self, read: impl FnOnce(&mut Server) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }

    pub fn enabled(end: &str) -> Self {
        let fake = Self::default();
        fake.with(|s| s.hint = Some(end.to_owned()));
        fake
    }
}

impl SyncService for Fake {
    fn status(&self) -> Status {
        if self.with(|s| s.expired) {
            Status::SignedOut
        } else {
            Status::Synced
        }
    }
    fn is_signed_in(&self) -> bool {
        self.with(|s| !s.signed_out)
    }
    fn sync_now(&self) {}
    fn local_change(&self) {}
    fn sign_in(&mut self, _request: &SignIn) {
        self.with(|s| {
            s.sign_in_outcome = Some(match s.sign_in_error {
                Some(error) => Err(error()),
                None => Ok(()),
            });
        });
    }
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        self.with(|s| {
            if s.sign_in_hold {
                return None;
            }
            let outcome = s.sign_in_outcome.take();
            if matches!(outcome, Some(Ok(()))) {
                s.expired = false;
            }
            outcome
        })
    }
    fn sign_out(&mut self) {
        self.with(|s| s.signed_out = true);
    }
    fn take_updates(&self) -> bool {
        false
    }
    fn server_url(&self) -> Option<String> {
        self.with(|s| (!s.signed_out).then(|| URL.to_owned()))
    }
    fn manage(&mut self, request: McpRequest) {
        self.with(|s| {
            s.requests.push(request.clone());
            let (mut new_key, mut new_remote_key) = (None, None);
            match request {
                McpRequest::Load => {}
                McpRequest::NewKey => {
                    new_key = Some(key("beef"));
                    s.hint = Some("beef".into());
                }
                McpRequest::Revoke => s.hint = None,
                McpRequest::NewRemoteKey => {
                    new_remote_key = Some(key("f00d"));
                    s.remote_hint = Some("f00d".into());
                }
                McpRequest::RevokeRemoteKey => s.remote_hint = None,
                McpRequest::Save(settings) => s.settings = settings,
            }
            let reply = match s.fails {
                Some(error) => Err(error()),
                None => Ok(McpReply {
                    new_key,
                    new_remote_key,
                    status: McpStatus {
                        enabled: s.hint.is_some(),
                        key_hint: s.hint.clone(),
                        remote_key_hint: s.remote_hint.clone(),
                        settings: s.settings.clone(),
                    },
                    activity: s.activity.clone(),
                }),
            };
            if s.hold {
                s.held = Some(reply);
            } else {
                s.pending = Some(reply);
            }
        });
    }
    fn poll_manage(&mut self) -> Option<Result<McpReply, McpError>> {
        self.with(|s| s.pending.take())
    }
}

#[derive(Clone, Default)]
pub struct Keys(Arc<MemoryMcpKeys>);

impl McpKeyStore for Keys {
    fn load(&self) -> eninotes_sync::Result<Option<McpConnection>> {
        self.0.load()
    }
    fn save(&self, connection: &McpConnection) -> eninotes_sync::Result<()> {
        self.0.save(connection)
    }
    fn clear(&self) -> eninotes_sync::Result<()> {
        self.0.clear()
    }
}

/// Lets the answer that was held back arrive.
pub fn release(fake: &Fake) {
    fake.with(|s| {
        s.hold = false;
        s.pending = s.held.take();
    });
}

pub fn stored(keys: &Keys) -> Option<String> {
    keys.load().unwrap().map(|c| c.api_key)
}
