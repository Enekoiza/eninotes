//! A store in a temporary folder, shared by the integration tests.
#![allow(dead_code)] // Each test binary uses its own subset.

use std::sync::{Arc, Mutex};

use eninotes_store::{Clock, Settled, Store};
use jiff::{SignedDuration, Timestamp};
use tempfile::TempDir;
use uuid::Uuid;

/// A clock the tests move by hand.
#[derive(Clone)]
pub struct TestClock(Arc<Mutex<Timestamp>>);

impl TestClock {
    pub fn new() -> Self {
        let start = "2026-12-05T10:00:00Z".parse().expect("valid timestamp");
        Self(Arc::new(Mutex::new(start)))
    }

    pub fn advance(&self, by: SignedDuration) {
        *self.0.lock().unwrap() += by;
    }

    pub fn clock(&self) -> Clock {
        let time = self.0.clone();
        Box::new(move || *time.lock().unwrap())
    }
}

pub struct TestStore {
    pub store: Store,
    pub clock: TestClock,
    pub dir: TempDir,
}

impl TestStore {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("temporary folder");
        let clock = TestClock::new();
        let store = Store::open_with_clock(&dir.path().join("eninotes.db"), clock.clock())
            .expect("open store");
        Self { store, clock, dir }
    }

    /// As if the server had accepted everything queued, as revision 1.
    pub fn settle_all(&self) {
        let sent = self.store.pending_changes(200).unwrap();
        let settled: Vec<_> = sent
            .iter()
            .map(|c| Settled {
                change_id: c.change_id.clone(),
                entity: c.entity,
                id: c.id.clone(),
                rev: Some(1),
                content: None,
            })
            .collect();
        self.store.settle_pushed(&settled).unwrap();
    }

    pub fn inbox(&self) -> Uuid {
        let notebooks = self.store.notebooks().unwrap();
        notebooks.iter().find(|n| n.is_default).expect("inbox").id
    }
}
