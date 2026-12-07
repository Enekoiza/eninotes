//! The local SQLite database (SRS 4.2). Calls block: they are small local
//! reads and writes, driven by a private runtime.

mod apply;
mod backup;
mod error;
mod notebooks;
mod notes;
mod outbox;
mod search;
mod settings;
mod sync_state;
pub mod text;
mod trash;

use std::{path::Path, str::FromStr};

use eninotes_core::position::Position;
use jiff::Timestamp;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use tokio::runtime::Runtime;
use uuid::Uuid;

pub use error::{Error, Result};
pub use outbox::Settled;
pub use search::{Fragment, SearchHit};
pub use trash::{Trash, TrashedNote, TrashedNotebook};

/// Where the current time comes from; tests supply their own.
pub type Clock = Box<dyn Fn() -> Timestamp + Send>;

pub struct Store {
    runtime: Runtime,
    pool: SqlitePool,
    clock: Clock,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_clock(path, Box::new(Timestamp::now))
    }

    pub fn open_with_clock(path: &Path, clock: Clock) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            // Every commit reaches the disk: a power cut loses nothing saved (NFR-05).
            .synchronous(SqliteSynchronous::Full);
        let pool = runtime.block_on(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(options)
                .await?;
            sqlx::migrate!("./migrations").run(&pool).await?;
            Ok::<_, Error>(pool)
        })?;
        let store = Self {
            runtime,
            pool,
            clock,
        };
        store.ensure_inbox()?;
        store.purge_expired()?;
        Ok(store)
    }

    pub fn journal_mode(&self) -> Result<String> {
        self.run(async {
            let mode = sqlx::query_scalar("PRAGMA journal_mode")
                .fetch_one(&self.pool)
                .await?;
            Ok(mode)
        })
    }

    /// Starts a write transaction that takes the write lock at once, so that
    /// two connections wait for each other instead of failing as busy when a
    /// read turns into a write.
    async fn write_tx(&self) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    fn run<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        self.runtime.block_on(work)
    }

    /// The current time as stored: UTC, ISO 8601, always the same width so
    /// that the text sorts by time.
    fn now(&self) -> String {
        timestamp_text((self.clock)())
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // Closing checkpoints the WAL and releases the file.
        self.runtime.block_on(self.pool.close());
    }
}

fn timestamp_text(time: Timestamp) -> String {
    format!("{time:.3}")
}

fn parse_id(text: &str) -> Result<Uuid> {
    Uuid::from_str(text).map_err(|_| Error::Corrupt("id"))
}

fn parse_position(text: &str) -> Result<Position> {
    Position::parse(text).map_err(|_| Error::Corrupt("position"))
}
