//! M5 done when: a note created through the MCP server reaches every device,
//! and a notebook without write access is refused.

mod common;

use common::{Seeded, TestApp};
use eninotes_mcp::Server;
use eninotes_sync::McpConnection;
use rmcp::{ServiceExt, model::CallToolRequestParams};
use serde_json::{Value, json};

#[tokio::test]
async fn a_note_created_by_the_mcp_server_reaches_two_devices() {
    let app = TestApp::start().await;
    let Seeded {
        token, key, work, ..
    } = app.seed().await;
    let laptop = app.login("Portátil").await.access_token;
    app.restrict(&token, &work, true, false).await;
    let connection = McpConnection {
        server_url: app.url(""),
        api_key: key,
    };
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let server = Server::new(move || Ok(Some(connection.clone())));
        server.serve(server_end).await.unwrap().waiting().await.ok();
    });
    let client = ().serve(client_end).await.unwrap();
    let call = |arguments: Value| {
        let arguments = arguments.as_object().unwrap().clone();
        client.call_tool(CallToolRequestParams::new("create_note").with_arguments(arguments))
    };

    let created = call(json!({ "title": "Desde MCP", "body": "hola" }))
        .await
        .unwrap();
    let refused = call(json!({ "body": "no", "notebook_id": work }))
        .await
        .unwrap();

    assert_ne!(created.is_error, Some(true));
    assert_eq!(refused.is_error, Some(true));
    for device in [&token, &laptop] {
        let page: Value = app.pull(device, "since=0").await.json().await.unwrap();
        let notes = page["notes"].as_array().unwrap();
        let note = notes.iter().find(|n| n["title"] == "Desde MCP").unwrap();
        assert_eq!(note["body"], "hola");
        assert_eq!(note["origin"], "mcp");
        assert!(notes.iter().all(|n| n["body"] != "no"));
    }
}
