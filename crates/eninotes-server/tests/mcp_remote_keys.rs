//! The key of the claude.ai connector (SRS 8): apart from the local one, so
//! that either can be revoked on its own.

mod common;

use common::{Seeded, TestApp};
use serde_json::json;

#[tokio::test]
async fn a_remote_key_is_returned_once_and_stored_hashed() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;

    let before = app.mcp_status(&token).await;
    let key = app.mcp_remote_key(&token).await;
    let after = app.mcp_status(&token).await;

    assert_eq!(before["remote_key_hint"], json!(null));
    assert!(key.starts_with("enk_") && key.len() > 40, "{key}");
    assert_eq!(after["remote_key_hint"], key[key.len() - 4..]);
    // The local integration is a different thing.
    assert_eq!(after["enabled"], false);
    assert!(!after.to_string().contains(&key));
    let plain: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mcp_remote_keys WHERE key_hash = ?")
        .bind(key.as_bytes())
        .fetch_one(&app.db.pool)
        .await
        .unwrap();
    assert_eq!(plain, 0);
    assert_eq!(app.capabilities(&key).await, 200);
}

#[tokio::test]
async fn rotating_or_revoking_refuses_the_old_remote_key() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;

    let first = app.mcp_remote_key(&token).await;
    let second = app.mcp_remote_key(&token).await;

    assert_eq!(app.capabilities(&first).await, 401);
    assert_eq!(app.capabilities(&second).await, 200);

    let revoked = app.delete("/v1/mcp/remote-key", &token).await;

    assert_eq!(revoked.status().as_u16(), 204);
    assert_eq!(app.capabilities(&second).await, 401);
    assert_eq!(app.mcp_status(&token).await["remote_key_hint"], json!(null));
}

#[tokio::test]
async fn each_key_is_revoked_on_its_own() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let local = app.mcp_key(&token).await;
    let remote = app.mcp_remote_key(&token).await;

    app.delete("/v1/mcp/key", &token).await;

    assert_eq!(app.capabilities(&local).await, 401);
    assert_eq!(app.capabilities(&remote).await, 200);

    let local = app.mcp_key(&token).await;
    app.delete("/v1/mcp/remote-key", &token).await;

    assert_eq!(app.capabilities(&local).await, 200);
    assert_eq!(app.capabilities(&remote).await, 401);
}

#[tokio::test]
async fn a_remote_key_can_write_and_cannot_sync_or_manage() {
    let app = TestApp::start().await;
    let Seeded { token, .. } = app.seed().await;
    let key = app.mcp_remote_key(&token).await;

    let note = json!({ "title": "Desde claude.ai", "body": "hola" });
    let created = app.mcp_post(&key, "/v1/notes", &note).await;

    assert_eq!(created.status().as_u16(), 201);
    for path in ["/v1/sync/pull?since=0", "/v1/devices", "/v1/mcp"] {
        let response = app.get(path, Some(&key)).await;
        assert_eq!(response.status().as_u16(), 401, "{path}");
    }
    let rotate = app.mcp_post(&key, "/v1/mcp/remote-key", &json!({})).await;
    assert_eq!(rotate.status().as_u16(), 401);
}

#[tokio::test]
async fn the_activity_tells_the_keys_apart() {
    let app = TestApp::start().await;
    let Seeded { token, key, .. } = app.seed().await;
    let remote = app.mcp_remote_key(&token).await;

    for (key, title) in [(&key, "Local"), (&remote, "Remota")] {
        let note = json!({ "title": title, "body": "" });
        let created = app.mcp_post(key, "/v1/notes", &note).await;
        assert!(created.status().is_success(), "{title}");
    }
    let response = app.get("/v1/mcp/activity", Some(&token)).await;
    let activity: serde_json::Value = response.json().await.unwrap();

    assert_eq!(activity[0]["title"], "Remota");
    assert_eq!(activity[0]["remote"], true);
    assert_eq!(activity[1]["title"], "Local");
    assert_eq!(activity[1]["remote"], false);
}

#[test]
fn an_older_server_activity_is_local() {
    let entry = json!({ "at": 1, "tool": "create_note", "note_id": null, "title": "x" });

    let activity = serde_json::from_value::<eninotes_proto::McpActivity>(entry).unwrap();

    assert!(!activity.remote);
}

#[tokio::test]
async fn a_write_waiting_when_the_remote_key_is_revoked_is_refused() {
    let app = TestApp::start().await;
    let Seeded { token, .. } = app.seed().await;
    let key = app.mcp_remote_key(&token).await;
    let user: String = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&app.db.pool)
        .await
        .unwrap();
    let mut tx = app.db.pool.begin().await.unwrap();
    sqlx::query("SELECT rev FROM rev_counter WHERE user_id = ? FOR UPDATE")
        .bind(&user)
        .fetch_one(&mut *tx)
        .await
        .unwrap();

    // Revoked after the write was let in and before its turn comes.
    let note = json!({ "title": "Tarde", "body": "x" });
    let (response, ()) = tokio::join!(app.mcp_post(&key, "/v1/notes", &note), async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        app.delete("/v1/mcp/remote-key", &token).await;
        tx.rollback().await.unwrap();
    });

    assert_eq!(response.status().as_u16(), 401);
}
