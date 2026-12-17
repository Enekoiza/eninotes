//! A store in a temporary folder, shared by the integration tests.
#![allow(dead_code)] // Each test binary uses its own subset.

pub mod mcp_fake;
pub mod shell;
pub mod sync_fake;
pub mod ui;
pub mod update_fake;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use eninotes_desktop::store::{Clock, Store};
use jiff::{SignedDuration, Timestamp};
use sqlx::{ConnectOptions, Connection, sqlite::SqliteConnectOptions};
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
        let store = Self::open(&dir, &clock);
        Self { store, clock, dir }
    }

    /// A store on a folder that has been used before.
    pub fn at(dir: TempDir, clock: TestClock) -> Self {
        let store = Self::open(&dir, &clock);
        Self { store, clock, dir }
    }

    fn open(dir: &TempDir, clock: &TestClock) -> Store {
        Store::open_with_clock(&dir.path().join("eninotes.db"), clock.clock()).expect("open store")
    }

    /// As if the app had been closed and started again.
    pub fn reopen(&mut self) {
        let replacement = Self::open(&self.dir, &self.clock);
        drop(std::mem::replace(&mut self.store, replacement));
    }

    pub fn inbox(&self) -> Uuid {
        let notebooks = self.store.notebooks().unwrap();
        notebooks.iter().find(|n| n.is_default).expect("inbox").id
    }

    pub fn note(&self, notebook: Uuid, title: &str, body: &str) -> Uuid {
        let id = self.store.create_note(notebook).unwrap().id;
        self.store.update_note(id, title, body).unwrap();
        id
    }
}

/// Runs one statement on the database behind the app's back.
pub fn sql(dir: &Path, statement: &'static str) {
    let options = SqliteConnectOptions::new().filename(dir.join("eninotes.db"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut db = options.connect().await.unwrap();
        sqlx::query(statement).execute(&mut db).await.unwrap();
        db.close().await.unwrap();
    });
}

/// The stored body of the note with this title.
pub fn body_of(dir: &Path, title: &str) -> String {
    let options = SqliteConnectOptions::new().filename(dir.join("eninotes.db"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut db = options.connect().await.unwrap();
        let body = sqlx::query_scalar("SELECT body FROM notes WHERE title = ?")
            .bind(title)
            .fetch_one(&mut db)
            .await
            .unwrap();
        db.close().await.unwrap();
        body
    })
}
