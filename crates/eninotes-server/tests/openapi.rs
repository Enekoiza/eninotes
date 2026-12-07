//! The API describes itself (SRS 7.1).

mod common;

use common::TestApp;
use serde_json::Value;

async fn document(app: &TestApp) -> Value {
    let response = app.get("/v1/openapi.json", None).await;
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(response.headers()["content-type"], "application/json");
    response.json().await.unwrap()
}

#[tokio::test]
async fn documents_every_endpoint() {
    let app = TestApp::start().await;

    let document = document(&app).await;

    assert!(document["openapi"].as_str().unwrap().starts_with("3."));
    let mut paths: Vec<&str> = document["paths"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "/health",
            "/v1/auth/login",
            "/v1/auth/refresh",
            "/v1/devices",
            "/v1/devices/{id}",
            "/v1/mcp",
            "/v1/mcp/activity",
            "/v1/mcp/capabilities",
            "/v1/mcp/key",
            "/v1/mcp/remote-key",
            "/v1/mcp/settings",
            "/v1/notebooks",
            "/v1/notes",
            "/v1/notes/{id}",
            "/v1/sync/pull",
            "/v1/sync/push",
        ]
    );
}

#[tokio::test]
async fn every_operation_says_what_it_needs_and_what_it_answers() {
    let app = TestApp::start().await;

    let document = document(&app).await;

    let open = ["/health", "/v1/auth/login", "/v1/auth/refresh"];
    for (path, item) in document["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let what = format!("{method} {path}");
            assert!(operation["responses"].is_object(), "{what}");
            assert!(operation["summary"].is_string(), "{what}");
            let secured = operation["security"].is_array();
            assert_eq!(secured, !open.contains(&path.as_str()), "{what}");
            if secured {
                assert!(operation["responses"]["401"].is_object(), "{what}");
            }
        }
    }
    let schemas = document["components"]["schemas"].as_object().unwrap();
    for name in [
        "PushRequest",
        "PushResponse",
        "PullResponse",
        "Change",
        "Group",
        "DeviceInfo",
        "TokenResponse",
    ] {
        assert!(schemas.contains_key(name), "{name}");
    }
    assert!(document["components"]["securitySchemes"]["bearer"].is_object());
}
