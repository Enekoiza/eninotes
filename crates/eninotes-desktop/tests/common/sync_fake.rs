//! A stand-in for the sync, which records what the app asks of it.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use eninotes_desktop::sync::{DeviceRequest, McpError, SignIn, SignInError, SyncService};
use eninotes_proto::DeviceInfo;
use eninotes_sync::Status;

#[derive(Default)]
pub struct Shared {
    pub status: Option<Status>,
    pub signed_in: bool,
    pub sync_now: usize,
    pub local_changes: usize,
    pub focused: usize,
    /// How long each flush was allowed to take.
    pub flushes: Vec<Duration>,
    pub sign_ins: Vec<SignIn>,
    pub sign_in_error: Option<fn() -> SignInError>,
    /// The outcome of the attempt that was started, until it is polled.
    pub pending: Option<Result<(), SignInError>>,
    /// While set, the attempt is still going.
    pub hold: bool,
    pub signed_out: usize,
    pub updates: bool,
    pub downloading: Option<usize>,
    pub devices: Vec<DeviceInfo>,
    pub device_requests: Vec<DeviceRequest>,
    pub device_answer: bool,
}

#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<Shared>>);

impl Fake {
    pub fn signed_in(status: Status) -> Self {
        let fake = Self::default();
        {
            let mut shared = fake.0.lock().unwrap();
            shared.signed_in = true;
            shared.status = Some(status);
        }
        fake
    }

    pub fn with<T>(&self, read: impl FnOnce(&mut Shared) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }
}

impl SyncService for Fake {
    fn status(&self) -> Status {
        self.with(|s| s.status.clone().unwrap_or(Status::Synced))
    }
    fn is_signed_in(&self) -> bool {
        self.with(|s| s.signed_in)
    }
    fn sync_now(&self) {
        self.with(|s| s.sync_now += 1);
    }
    fn local_change(&self) {
        self.with(|s| s.local_changes += 1);
    }
    fn window_focused(&self) {
        self.with(|s| s.focused += 1);
    }
    fn flush(&self, wait: Duration) {
        self.with(|s| s.flushes.push(wait));
    }
    fn sign_in(&mut self, request: &SignIn) {
        self.with(|s| {
            s.sign_ins.push(request.clone());
            s.pending = Some(match s.sign_in_error {
                Some(error) => Err(error()),
                None => Ok(()),
            });
        });
    }
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        self.with(|s| {
            if s.hold {
                return None;
            }
            let outcome = s.pending.take();
            if matches!(outcome, Some(Ok(()))) {
                s.signed_in = true;
            }
            outcome
        })
    }
    fn sign_out(&mut self) {
        self.with(|s| {
            s.signed_in = false;
            s.signed_out += 1;
        });
    }
    fn take_updates(&self) -> bool {
        self.with(|s| std::mem::take(&mut s.updates))
    }
    fn downloading(&self) -> Option<usize> {
        self.with(|s| s.downloading)
    }
    fn devices(&mut self, request: DeviceRequest) {
        self.with(|s| {
            s.device_requests.push(request);
            s.device_answer = true;
        });
    }
    fn poll_devices(&mut self) -> Option<Result<Vec<DeviceInfo>, McpError>> {
        self.with(|s| std::mem::take(&mut s.device_answer).then(|| Ok(s.devices.clone())))
    }
}

/// A session with this PC and one other device.
pub fn two_devices() -> Fake {
    let fake = Fake::signed_in(Status::Synced);
    let device = |id: &str, name: &str, current| DeviceInfo {
        id: id.into(),
        name: name.into(),
        created_at: 1_790_000_000,
        last_seen_at: 1_790_000_000,
        revoked: false,
        current,
    };
    fake.with(|s| {
        s.devices = vec![
            device("a", "Sobremesa", true),
            device("b", "Portátil", false),
        ];
    });
    fake
}
