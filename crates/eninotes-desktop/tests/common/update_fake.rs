//! A stand-in for the updater, and the clock that drives it.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use eninotes_desktop::update::{UpdateService, UpdateState};
use jiff::{SignedDuration, Timestamp};

use super::body_of;

pub struct Shared {
    pub state: UpdateState,
    pub checks: usize,
    pub installs: usize,
    pub finishes: usize,
    pub body_at_finish: Option<String>,
    pub db: Option<PathBuf>,
}

#[derive(Clone)]
pub struct Fake(Arc<Mutex<Shared>>);

impl Fake {
    pub fn in_state(state: UpdateState) -> Self {
        Self(Arc::new(Mutex::new(Shared {
            state,
            checks: 0,
            installs: 0,
            finishes: 0,
            body_at_finish: None,
            db: None,
        })))
    }

    pub fn with<T>(&self, read: impl FnOnce(&mut Shared) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }
}

impl UpdateService for Fake {
    fn state(&self) -> UpdateState {
        self.with(|s| s.state.clone())
    }
    fn check(&self) {
        self.with(|s| s.checks += 1);
    }
    fn install(&self) {
        self.with(|s| {
            s.installs += 1;
            s.state = UpdateState::Installing;
        });
    }
    fn finish_install(&self) {
        let db = self.with(|s| {
            s.finishes += 1;
            s.db.clone()
        });
        let body = db.map(|dir| body_of(&dir, "Abierta"));
        self.with(|s| {
            if body.is_some() {
                s.body_at_finish = body;
            }
            s.state = UpdateState::Installing;
        });
    }
}

/// A clock the tests move by hand.
#[derive(Clone)]
pub struct Now(Arc<Mutex<Timestamp>>);

impl Now {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(
            "2026-12-06T10:00:00Z".parse().unwrap(),
        )))
    }

    pub fn advance(&self, by: SignedDuration) {
        *self.0.lock().unwrap() += by;
    }

    pub fn source(&self) -> Box<dyn Fn() -> Timestamp> {
        let time = self.0.clone();
        Box::new(move || *time.lock().unwrap())
    }
}
