//! Purging tombstones and old change ids (SRS 6.5).

mod common;

use common::{TestApp, edit_change, new_id, note_change, notebook_change};
use eninotes_server::sync::purge_expired;
use serde_json::{Value, json};

const DAY: i64 = 24 * 60 * 60;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn delete() -> Value {
    json!([{ "group": "lifecycle", "deleted_at": "2026-12-06T11:00:00Z" }])
}

async fn count(app: &TestApp, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
        .fetch_one(&app.db.pool)
        .await
        .unwrap()
}

async fn purged_rev(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT purged_rev FROM rev_counter")
        .fetch_one(&app.db.pool)
        .await
        .unwrap()
}

struct Deleted {
    app: TestApp,
    token: String,
    notebook: String,
    gone: String,
    kept: String,
}

/// A notebook with two notes (revisions 2 and 3); the first is then deleted (revision 4).
async fn with_a_deleted_note() -> Deleted {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let (notebook, gone, kept) = (new_id(), new_id(), new_id());
    let created = app
        .push(
            &token,
            &[
                notebook_change(&notebook, "Inbox", "80"),
                note_change(&gone, &notebook, "Gone", "", "80"),
                note_change(&kept, &notebook, "Kept", "", "8080"),
            ],
        )
        .await;
    assert_eq!(created.status().as_u16(), 200);
    let deleted = app
        .push(&token, &[edit_change("note", &gone, 2, delete())])
        .await;
    assert_eq!(deleted.status().as_u16(), 200);
    Deleted {
        app,
        token,
        notebook,
        gone,
        kept,
    }
}

#[tokio::test]
async fn purges_tombstones_older_than_30_days() {
    let d = with_a_deleted_note().await;

    let early = purge_expired(&d.app.db.pool, now() + 29 * DAY)
        .await
        .unwrap();
    assert_eq!(early.notes, 0);
    assert_eq!(count(&d.app, "notes").await, 2);
    assert_eq!(purged_rev(&d.app).await, 0);

    let late = purge_expired(&d.app.db.pool, now() + 31 * DAY)
        .await
        .unwrap();
    assert_eq!(late.notes, 1);
    let left: Vec<String> = sqlx::query_scalar("SELECT id FROM notes")
        .fetch_all(&d.app.db.pool)
        .await
        .unwrap();
    assert_eq!(left, std::slice::from_ref(&d.kept));
    assert_eq!(purged_rev(&d.app).await, 4);
}

#[tokio::test]
async fn a_restored_note_is_not_purged() {
    let d = with_a_deleted_note().await;
    let groups = json!([{ "group": "lifecycle", "deleted_at": null }]);
    let restored = d
        .app
        .push(&d.token, &[edit_change("note", &d.gone, 4, groups)])
        .await;
    assert_eq!(restored.status().as_u16(), 200);

    purge_expired(&d.app.db.pool, now() + 60 * DAY)
        .await
        .unwrap();

    assert_eq!(count(&d.app, "notes").await, 2);
    assert_eq!(purged_rev(&d.app).await, 0);
}

#[tokio::test]
async fn a_deleted_notebook_goes_only_when_it_has_no_notes() {
    let d = with_a_deleted_note().await;
    let deleted = d
        .app
        .push(
            &d.token,
            &[edit_change("notebook", &d.notebook, 1, delete())],
        )
        .await;
    assert_eq!(deleted.status().as_u16(), 200);

    purge_expired(&d.app.db.pool, now() + 31 * DAY)
        .await
        .unwrap();
    assert_eq!(count(&d.app, "notebooks").await, 1, "a live note is inside");

    let groups = json!([{ "group": "lifecycle", "deleted_at": "2026-12-06T12:00:00Z" }]);
    let kept = d
        .app
        .push(&d.token, &[edit_change("note", &d.kept, 3, groups)])
        .await;
    assert_eq!(kept.status().as_u16(), 200);
    let purged = purge_expired(&d.app.db.pool, now() + 62 * DAY)
        .await
        .unwrap();
    assert_eq!((purged.notes, purged.notebooks), (1, 1));
    assert_eq!(count(&d.app, "notes").await, 0);
    assert_eq!(count(&d.app, "notebooks").await, 0);
}

#[tokio::test]
async fn answers_410_to_a_client_behind_the_purge() {
    let d = with_a_deleted_note().await;
    purge_expired(&d.app.db.pool, now() + 31 * DAY)
        .await
        .unwrap();

    let behind = d.app.pull(&d.token, "since=2").await;
    assert_eq!(behind.status().as_u16(), 410);
    assert_eq!(behind.headers()["content-type"], "application/problem+json");
    for query in ["since=4", "since=5", "since=0"] {
        let response = d.app.pull(&d.token, query).await;
        assert_eq!(response.status().as_u16(), 200, "{query}");
    }
}

#[tokio::test]
async fn a_full_resync_pages_to_the_end() {
    let d = with_a_deleted_note().await;
    purge_expired(&d.app.db.pool, now() + 31 * DAY)
        .await
        .unwrap();

    let first: Value = d
        .app
        .pull(&d.token, "since=1&limit=1&resync=true")
        .await
        .json()
        .await
        .unwrap();
    let next = first["next_since"].as_i64().unwrap();
    // Revision 3 is still below the purged revision 4, so only the flag lets the
    // next page through.
    let without = d.app.pull(&d.token, &format!("since={next}")).await;
    let with = d
        .app
        .pull(&d.token, &format!("since={next}&resync=true"))
        .await;

    assert_eq!(next, 3);
    assert_eq!(without.status().as_u16(), 410);
    assert_eq!(with.status().as_u16(), 200);
}

#[tokio::test]
async fn forgets_change_ids_after_7_days() {
    let d = with_a_deleted_note().await;
    assert_eq!(count(&d.app, "processed_changes").await, 4);

    let early = purge_expired(&d.app.db.pool, now() + 6 * DAY)
        .await
        .unwrap();
    assert_eq!(early.change_ids, 0);
    let late = purge_expired(&d.app.db.pool, now() + 8 * DAY)
        .await
        .unwrap();

    assert_eq!(late.change_ids, 4);
    assert_eq!(count(&d.app, "processed_changes").await, 0);
}

#[tokio::test]
async fn activity_can_be_purged_by_age_alone() {
    let app = TestApp::start().await;

    let indexes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.statistics
         WHERE table_schema = DATABASE() AND table_name = 'mcp_activity'
             AND column_name = 'at' AND seq_in_index = 1",
    )
    .fetch_one(&app.db.pool)
    .await
    .unwrap();

    assert_eq!(indexes, 1);
}
