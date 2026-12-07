//! The MCP API key and its settings (SRS 8.3, FR-MCP-01 and 02).

mod common;

use common::TestApp;
use serde_json::{Value, json};

#[tokio::test]
async fn a_new_key_is_returned_once_and_stored_hashed() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;

    let before = app.mcp_status(&token).await;
    let key = app.mcp_key(&token).await;
    let after = app.mcp_status(&token).await;

    assert_eq!(before["enabled"], false);
    assert!(key.starts_with("enk_") && key.len() > 40, "{key}");
    assert_eq!(after["enabled"], true);
    assert_eq!(after["key_hint"], key[key.len() - 4..]);
    assert!(!after.to_string().contains(&key));
    let plain: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mcp_keys WHERE key_hash = ?")
        .bind(key.as_bytes())
        .fetch_one(&app.db.pool)
        .await
        .unwrap();
    assert_eq!(plain, 0);
    assert_eq!(app.capabilities(&key).await, 200);
}

#[tokio::test]
async fn rotating_or_disabling_refuses_the_old_key_at_once() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;

    let first = app.mcp_key(&token).await;
    let second = app.mcp_key(&token).await;

    assert_eq!(app.capabilities(&first).await, 401);
    assert_eq!(app.capabilities(&second).await, 200);

    let disabled = app.delete("/v1/mcp/key", &token).await;

    assert_eq!(disabled.status().as_u16(), 204);
    assert_eq!(app.capabilities(&second).await, 401);
    assert_eq!(app.mcp_status(&token).await["enabled"], false);
}

#[tokio::test]
async fn a_key_cannot_sync_or_manage() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let key = app.mcp_key(&token).await;

    for path in ["/v1/sync/pull?since=0", "/v1/devices", "/v1/mcp"] {
        let response = app.get(path, Some(&key)).await;
        assert_eq!(response.status().as_u16(), 401, "{path}");
    }
    assert_eq!(app.push(&key, &[]).await.status().as_u16(), 401);
}

#[tokio::test]
async fn a_device_token_cannot_use_resources() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    app.mcp_key(&token).await;

    assert_eq!(app.capabilities(&token).await, 401);
}

#[tokio::test]
async fn settings_start_with_the_safe_tools_and_survive_a_rotation() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    app.mcp_key(&token).await;

    let defaults = app.mcp_status(&token).await["settings"].clone();

    assert_eq!(
        defaults,
        json!({
            "tools": ["list_notebooks", "search_notes", "get_note", "create_note",
                "append_to_note"],
            "default_notebook_id": null,
            "restrictions": [],
            "max_note_bytes": 102_400,
            "writes_per_minute": 30,
        })
    );

    let notebook = common::new_id();
    let changed = json!({
        "tools": ["get_note", "update_note"],
        "default_notebook_id": null,
        "restrictions": [{ "notebook_id": notebook, "read": true, "write": false }],
        "max_note_bytes": 2048,
        "writes_per_minute": 5,
    });
    let saved = app.put_settings(&token, &changed).await;
    assert_eq!(saved.status().as_u16(), 200);
    app.mcp_key(&token).await;

    assert_eq!(app.mcp_status(&token).await["settings"], changed);
}

#[tokio::test]
async fn settings_out_of_range_are_refused() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let good = app.mcp_status(&token).await["settings"].clone();

    for (field, value) in [
        ("max_note_bytes", json!(0)),
        ("max_note_bytes", json!(1_048_577)),
        ("writes_per_minute", json!(0)),
        ("writes_per_minute", json!(601)),
        ("default_notebook_id", json!(common::new_id())),
        (
            "restrictions",
            json!([{ "notebook_id": "x", "read": true, "write": true }]),
        ),
    ] {
        let mut settings: Value = good.clone();
        settings[field] = value;
        let response = app.put_settings(&token, &settings).await;
        assert_eq!(response.status().as_u16(), 400, "{field}");
    }
}

#[tokio::test]
async fn a_tool_from_a_newer_release_is_ignored() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let key = app.mcp_key(&token).await;
    app.set_tools(&token, &["list_notebooks"]).await;
    sqlx::query("UPDATE mcp_settings SET tools = ?")
        .bind(r#"["list_notebooks","delete_everything"]"#)
        .execute(&app.db.pool)
        .await
        .unwrap();

    let status = app.mcp_status(&token).await;

    assert_eq!(status["settings"]["tools"], json!(["list_notebooks"]));
    assert_eq!(app.capabilities(&key).await, 200);
}
