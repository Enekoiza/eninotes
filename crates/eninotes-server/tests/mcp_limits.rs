//! Limits on what the MCP key writes (FR-MCP-07).

mod common;

use common::{Seeded, TestApp};
use eninotes_server::sync::purge_expired;
use serde_json::json;

const DAY: i64 = 24 * 60 * 60;

#[tokio::test]
async fn refuses_text_over_the_size_limit() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        shopping,
        ..
    } = app.seed().await;
    app.set_tools(&token, &["create_note", "append_to_note", "update_note"])
        .await;
    app.set_setting(&token, "max_note_bytes", json!(10)).await;
    let path = format!("/v1/notes/{shopping}");
    let long = "ñ".repeat(6);

    let create = json!({ "body": long });
    let created = app.mcp_post(&key, "/v1/notes", &create).await;
    let appended = app.mcp_patch(&key, &path, &json!({ "append": long })).await;
    let updated = app.mcp_patch(&key, &path, &json!({ "body": long })).await;
    // The limit is on what is sent, not on what the note already holds.
    let short = app.mcp_patch(&key, &path, &json!({ "append": "ok" })).await;

    assert_eq!(created.status().as_u16(), 413);
    assert_eq!(appended.status().as_u16(), 413);
    assert_eq!(updated.status().as_u16(), 413);
    assert_eq!(short.status().as_u16(), 200);
}

#[tokio::test]
async fn refuses_writes_over_the_per_minute_limit() {
    let app = TestApp::start().await;
    let Seeded { token, key, .. } = app.seed().await;
    app.set_setting(&token, "writes_per_minute", json!(2)).await;
    let note = json!({ "body": "x" });

    let mut statuses = Vec::new();
    for _ in 0..3 {
        let response = app.mcp_post(&key, "/v1/notes", &note).await;
        statuses.push(response.status().as_u16());
    }
    assert_eq!(statuses, [201, 201, 429]);

    // A minute later there is room again.
    sqlx::query("UPDATE mcp_activity SET at = at - 61")
        .execute(&app.db.pool)
        .await
        .unwrap();
    let later = app.mcp_post(&key, "/v1/notes", &note).await;
    assert_eq!(later.status().as_u16(), 201);
}

#[tokio::test]
async fn old_activity_is_purged() {
    let app = TestApp::start().await;
    let Seeded { key, .. } = app.seed().await;
    let note = json!({ "body": "x" });
    app.mcp_post(&key, "/v1/notes", &note).await;
    let kept = async || -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM mcp_activity")
            .fetch_one(&app.db.pool)
            .await
            .unwrap()
    };
    let now: i64 = sqlx::query_scalar("SELECT at FROM mcp_activity")
        .fetch_one(&app.db.pool)
        .await
        .unwrap();

    purge_expired(&app.db.pool, now + 89 * DAY).await.unwrap();
    assert_eq!(kept().await, 1);
    purge_expired(&app.db.pool, now + 91 * DAY).await.unwrap();
    assert_eq!(kept().await, 0);
}
