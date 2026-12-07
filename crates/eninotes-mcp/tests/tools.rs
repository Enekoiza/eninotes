//! The MCP tools against a stand-in for the Eninotes server (SRS 8.2).

use eninotes_mcp::Server;
use eninotes_sync::McpConnection;
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, CallToolResult},
    service::RunningService,
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, header, method, path, query_param},
};

const KEY: &str = "enk_test";

/// A client talking to the server in memory, as Claude does over stdio.
async fn client(connection: Option<McpConnection>) -> RunningService<RoleClient, ()> {
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let server = Server::new(move || Ok(connection.clone()));
        server.serve(server_end).await.unwrap().waiting().await.ok();
    });
    ().serve(client_end).await.unwrap()
}

async fn connected(server: &MockServer) -> RunningService<RoleClient, ()> {
    client(Some(McpConnection {
        server_url: server.uri(),
        api_key: KEY.into(),
    }))
    .await
}

async fn enabled(server: &MockServer, tools: &[&str]) {
    Mock::given(method("GET"))
        .and(path("/v1/mcp/capabilities"))
        .and(header("authorization", format!("Bearer {KEY}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "tools": tools })))
        .mount(server)
        .await;
}

async fn call(
    client: &RunningService<RoleClient, ()>,
    tool: &'static str,
    arguments: Value,
) -> CallToolResult {
    let arguments = arguments.as_object().unwrap().clone();
    client
        .call_tool(CallToolRequestParams::new(tool).with_arguments(arguments))
        .await
        .unwrap()
}

fn text(result: &CallToolResult) -> &str {
    &result.content[0].as_text().unwrap().text
}

async fn names(client: &RunningService<RoleClient, ()>) -> Vec<String> {
    let tools = client.list_all_tools().await.unwrap();
    let mut names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn lists_only_the_enabled_tools() {
    let server = MockServer::start().await;
    enabled(&server, &["get_note", "update_note"]).await;

    assert_eq!(
        names(&connected(&server).await).await,
        ["get_note", "update_note"]
    );
}

#[tokio::test]
async fn each_tool_calls_its_endpoint_with_the_key() {
    let server = MockServer::start().await;
    let id = "01890000-0000-7000-8000-000000000001";
    let note = format!("/v1/notes/{id}");
    let expected = [
        Mock::given(method("GET")).and(path("/v1/notebooks")),
        Mock::given(method("GET"))
            .and(path("/v1/notes"))
            .and(query_param("q", "pan & vino"))
            .and(query_param("notebook", id))
            .and(query_param("limit", "5")),
        Mock::given(method("GET")).and(path(note.clone())),
        Mock::given(method("POST"))
            .and(path("/v1/notes"))
            .and(body_json(
                json!({ "notebook_id": null, "title": "t", "body": "b" }),
            )),
        Mock::given(method("PATCH"))
            .and(path(note.clone()))
            .and(body_json(json!({ "append": "más" }))),
        Mock::given(method("PATCH"))
            .and(path(note))
            .and(body_json(json!({ "title": "otro" }))),
        Mock::given(method("POST"))
            .and(path("/v1/notebooks"))
            .and(body_json(json!({ "name": "Viajes" }))),
    ];
    for mock in expected {
        mock.and(header("authorization", format!("Bearer {KEY}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
            .expect(1)
            .mount(&server)
            .await;
    }
    let client = connected(&server).await;

    for (tool, arguments) in [
        ("list_notebooks", json!({})),
        (
            "search_notes",
            json!({ "query": "pan & vino", "notebook_id": id, "limit": 5 }),
        ),
        ("get_note", json!({ "id": id })),
        ("create_note", json!({ "title": "t", "body": "b" })),
        ("append_to_note", json!({ "id": id, "text": "más" })),
        ("update_note", json!({ "id": id, "title": "otro" })),
        ("create_notebook", json!({ "name": "Viajes" })),
    ] {
        let result = call(&client, tool, arguments).await;
        assert_ne!(result.is_error, Some(true), "{tool}: {}", text(&result));
        assert!(text(&result).contains("\"ok\""), "{tool}");
    }
}

#[tokio::test]
async fn an_id_cannot_reach_another_endpoint() {
    let server = MockServer::start().await;
    let client = connected(&server).await;

    let result = call(&client, "get_note", json!({ "id": "../mcp/activity" })).await;

    assert_eq!(result.is_error, Some(true));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn server_refusals_become_readable_tool_errors() {
    let server = MockServer::start().await;
    Mock::given(path("/v1/notebooks"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "detail": "The tool `list_notebooks` is turned off in Eninotes"
        })))
        .mount(&server)
        .await;
    Mock::given(path("/v1/notes"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let client = connected(&server).await;

    let off = call(&client, "list_notebooks", json!({})).await;
    let revoked = call(&client, "search_notes", json!({ "query": "x" })).await;

    assert_eq!(off.is_error, Some(true));
    assert!(text(&off).contains("turned off"), "{}", text(&off));
    assert_eq!(revoked.is_error, Some(true));
    assert!(text(&revoked).contains("key"), "{}", text(&revoked));
    assert!(!text(&revoked).contains(KEY));
}

#[tokio::test]
async fn a_missing_key_is_explained() {
    let client = client(None).await;

    let tools = names(&client).await;
    let result = call(&client, "list_notebooks", json!({})).await;

    assert!(tools.contains(&"create_note".to_owned()));
    assert!(!tools.contains(&"update_note".to_owned()));
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("Eninotes"), "{}", text(&result));
}
