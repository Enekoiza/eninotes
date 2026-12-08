//! Data that existed before sync was added must reach the server.

use eninotes_proto::Entity;
use eninotes_store::Store;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

const NOW: &str = "2026-01-01T00:00:00.000Z";
/// Trashed recently enough not to be purged on opening.
const RECENT: &str = "2099-01-01T00:00:00.000Z";

#[test]
fn rows_from_before_sync_are_queued_as_new() {
    let dir = tempfile::tempdir().expect("temporary folder");
    let path = dir.path().join("eninotes.db");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(true);
        let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::migrate!("./migrations")
            .run_to(3, &mut conn)
            .await
            .unwrap();
        for (id, name, default) in [("inbox", "Inbox", 1), ("work", "Work", 0)] {
            sqlx::query(
                "INSERT INTO notebooks (id, name, position, is_default, created_at, updated_at)
                 VALUES (?, ?, 'a', ?, ?, ?)",
            )
            .bind(id)
            .bind(name)
            .bind(default)
            .bind(NOW)
            .bind(NOW)
            .execute(&mut conn)
            .await
            .unwrap();
        }
        for (id, deleted) in [("n1", None), ("n2", Some(RECENT))] {
            sqlx::query(
                "INSERT INTO notes (id, notebook_id, title, body, position, created_at, updated_at, deleted_at)
                 VALUES (?, 'work', 't', 'b', 'a', ?, ?, ?)",
            )
            .bind(id)
            .bind(NOW)
            .bind(NOW)
            .bind(deleted)
            .execute(&mut conn)
            .await
            .unwrap();
        }
        conn.close().await.unwrap();
    });
    drop(runtime);

    let store = Store::open(&path).unwrap();
    let pending = store.pending_changes(200).unwrap();
    let shape: Vec<_> = pending.iter().map(|c| (c.entity, c.id.as_str())).collect();
    assert_eq!(
        shape,
        [
            (Entity::Notebook, "inbox"),
            (Entity::Notebook, "work"),
            (Entity::Note, "n1"),
            (Entity::Note, "n2"),
        ]
    );
    assert!(pending.iter().all(|c| c.base_rev.is_none()));
}

#[test]
fn a_trash_from_the_previous_version_stays_visible() {
    let dir = tempfile::tempdir().expect("temporary folder");
    let path = dir.path().join("eninotes.db");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(true);
        let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::migrate!("./migrations")
            .run_to(4, &mut conn)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO notebooks (id, name, position, is_default, created_at, updated_at)
             VALUES ('019a0000-0000-7000-8000-000000000001', 'Inbox', '80', 1, ?, ?)",
        )
        .bind(NOW)
        .bind(NOW)
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO notes (id, notebook_id, title, body, position, created_at, updated_at, deleted_at)
             VALUES ('019a0000-0000-7000-8000-000000000002',
                     '019a0000-0000-7000-8000-000000000001', 'vieja', '', '80', ?, ?, ?)",
        )
        .bind(NOW)
        .bind(NOW)
        .bind(RECENT)
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
    });
    drop(runtime);

    let store = Store::open(&path).unwrap();

    let trash = store.trash().unwrap();
    assert_eq!(trash.notes.len(), 1);
    assert_eq!(trash.notes[0].note.title, "vieja");
}
