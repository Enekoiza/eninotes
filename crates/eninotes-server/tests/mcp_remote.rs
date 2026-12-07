//! M6: the MCP server claude.ai reaches over Streamable HTTP (SRS 8.1).

mod common;

use common::{Seeded, TestApp};
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, CallToolResult},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};

async fn connect(app: &TestApp, key: &str) -> RunningService<RoleClient, ()> {
    let config = StreamableHttpClientTransportConfig::with_uri(app.url("/mcp")).auth_header(key);
    ().serve(StreamableHttpClientTransport::from_config(config))
        .await
        .expect("connect")
}

async fn tool_names(client: &RunningService<RoleClient, ()>) -> Vec<String> {
    let tools = client.list_all_tools().await.expect("tools");
    tools
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect()
}

async fn call(
    client: &RunningService<RoleClient, ()>,
    tool: &'static str,
    arguments: Value,
) -> CallToolResult {
    let arguments = arguments.as_object().expect("an object").clone();
    client
        .call_tool(CallToolRequestParams::new(tool).with_arguments(arguments))
        .await
        .expect("an answer")
}

/// One JSON-RPC request, as bare HTTP.
fn request(app: &TestApp, key: Option<&str>, message: &Value) -> reqwest::RequestBuilder {
    let request = app
        .client
        .post(app.url("/mcp"))
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18")
        .json(message);
    match key {
        Some(key) => request.bearer_auth(key),
        None => request,
    }
}

fn initialize() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        },
    })
}

#[tokio::test]
async fn mcp_refuses_requests_without_a_current_key() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let revoked = app.mcp_remote_key(&token).await;
    app.delete("/v1/mcp/remote-key", &token).await;

    for key in [None, Some("enk_wrong"), Some(&token), Some(&revoked)] {
        let response = request(&app, key, &initialize()).send().await.unwrap();

        assert_eq!(response.status().as_u16(), 401, "{key:?}");
        assert_eq!(response.headers()["www-authenticate"], "Bearer", "{key:?}");
    }
}

#[tokio::test]
async fn a_remote_client_lists_only_the_enabled_tools() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let key = app.mcp_remote_key(&token).await;
    app.set_tools(&token, &["get_note", "create_note"]).await;

    let client = connect(&app, &key).await;

    let mut names = tool_names(&client).await;
    names.sort_unstable();
    assert_eq!(names, ["create_note", "get_note"]);
}

#[tokio::test]
async fn a_remote_client_creates_a_note_that_syncs() {
    let app = TestApp::start().await;
    let Seeded { token, .. } = app.seed().await;
    let key = app.mcp_remote_key(&token).await;
    let client = connect(&app, &key).await;

    let note = json!({ "title": "Desde claude.ai", "body": "hola" });
    let created = call(&client, "create_note", note).await;

    assert_ne!(created.is_error, Some(true), "{created:?}");
    let page: Value = app.pull(&token, "since=0").await.json().await.unwrap();
    let notes = page["notes"].as_array().unwrap();
    let note = notes
        .iter()
        .find(|n| n["title"] == "Desde claude.ai")
        .expect("the note");
    assert_eq!(note["body"], "hola");
    assert_eq!(note["origin"], "mcp");
}

#[tokio::test]
async fn a_disabled_tool_or_read_only_notebook_is_refused() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        work,
        shopping,
        ..
    } = app.seed().await;
    let key = app.mcp_remote_key(&token).await;
    app.restrict(&token, &work, true, false).await;
    let client = connect(&app, &key).await;

    let read_only = json!({ "body": "no", "notebook_id": work });
    let read_only = call(&client, "create_note", read_only).await;
    // Off by default.
    let disabled = json!({ "id": shopping, "body": "no" });
    let disabled = call(&client, "update_note", disabled).await;

    assert_eq!(read_only.is_error, Some(true));
    assert_eq!(disabled.is_error, Some(true));
    let page: Value = app.pull(&token, "since=0").await.json().await.unwrap();
    assert!(
        !page["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["body"] == "no")
    );
}

#[tokio::test]
async fn revoking_stops_the_next_request() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let key = app.mcp_remote_key(&token).await;
    let client = connect(&app, &key).await;
    assert!(!tool_names(&client).await.is_empty());

    app.delete("/v1/mcp/remote-key", &token).await;

    assert!(client.list_all_tools().await.is_err());
}

#[tokio::test]
async fn accepts_a_public_host_name_and_a_large_note() {
    let app = TestApp::start().await;
    let Seeded { token, .. } = app.seed().await;
    let key = app.mcp_remote_key(&token).await;
    app.set_setting(&token, "max_note_bytes", json!(1024 * 1024))
        .await;
    // Each of these takes six bytes of JSON.
    let body = "\u{1}".repeat(1024 * 1024);
    let message = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "create_note", "arguments": { "title": "Grande", "body": body } },
    });

    let response = request(&app, Some(&key), &message)
        .header("host", "notes.example.com")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status().as_u16(), 200);
    let answer: Value = response.json().await.unwrap();
    assert_ne!(answer["result"]["isError"], true, "{answer}");
}

#[tokio::test]
async fn the_local_key_is_refused() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let key = app.mcp_key(&token).await;

    let response = request(&app, Some(&key), &initialize())
        .send()
        .await
        .unwrap();

    assert_eq!(response.status().as_u16(), 401);
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    // It still works where the PCs use it.
    assert_eq!(app.capabilities(&key).await, 200);
}
