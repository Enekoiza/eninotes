//! Listing and revoking devices (FR-SY-07) and the liveness check.

mod common;

use common::{JWT_SECRET, TestApp};
use eninotes_proto::DeviceInfo;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::json;

async fn devices(app: &TestApp, token: &str) -> Vec<DeviceInfo> {
    let response = app.get("/v1/devices", Some(token)).await;
    assert_eq!(response.status().as_u16(), 200);
    response.json().await.unwrap()
}

#[tokio::test]
async fn lists_devices() {
    let app = TestApp::start().await;
    let study = app.login("Study PC").await;
    let laptop = app.login("Laptop").await;

    let listed = devices(&app, &study.access_token).await;

    let summary: Vec<_> = listed
        .iter()
        .map(|d| (d.id.as_str(), d.name.as_str(), d.current, d.revoked))
        .collect();
    assert_eq!(
        summary,
        [
            (study.device_id.as_str(), "Study PC", true, false),
            (laptop.device_id.as_str(), "Laptop", false, false),
        ]
    );
}

#[tokio::test]
async fn a_revoked_device_gets_401_at_once() {
    let app = TestApp::start().await;
    let study = app.login("Study PC").await;
    let laptop = app.login("Laptop").await;

    let response = app
        .delete(
            &format!("/v1/devices/{}", laptop.device_id),
            &study.access_token,
        )
        .await;

    assert_eq!(response.status().as_u16(), 204);
    let refused = app.get("/v1/devices", Some(&laptop.access_token)).await;
    assert_eq!(refused.status().as_u16(), 401);
    let listed = devices(&app, &study.access_token).await;
    assert!(listed.iter().any(|d| d.id == laptop.device_id && d.revoked));
}

#[tokio::test]
async fn a_revoked_device_cannot_refresh() {
    let app = TestApp::start().await;
    let study = app.login("Study PC").await;
    let laptop = app.login("Laptop").await;

    app.delete(
        &format!("/v1/devices/{}", laptop.device_id),
        &study.access_token,
    )
    .await;

    let response = app.refresh(&laptop.refresh_token).await;
    assert_eq!(response.status().as_u16(), 401);
}

#[tokio::test]
async fn revoking_an_unknown_device_is_404() {
    let app = TestApp::start().await;
    let study = app.login("Study PC").await;

    let response = app
        .delete("/v1/devices/no-such-device", &study.access_token)
        .await;

    assert_eq!(response.status().as_u16(), 404);
}

#[tokio::test]
async fn requests_without_a_valid_token_get_401() {
    let app = TestApp::start().await;
    let tokens = app.login("PC").await;
    let claims = |exp: i64| json!({ "sub": "x", "dev": tokens.device_id, "iat": 0, "exp": exp });
    let sign = |secret: &str, exp: i64| {
        let key = EncodingKey::from_secret(secret.as_bytes()).unwrap();
        encode(&Header::default(), &claims(exp), &key).unwrap()
    };
    let forged = sign("another-secret-of-thirty-two-byte", 4_000_000_000);
    let expired = sign(JWT_SECRET, 1_000);

    for token in [None, Some("garbage"), Some(&forged), Some(&expired)] {
        let response = app.get("/v1/devices", token).await;
        assert_eq!(response.status().as_u16(), 401, "{token:?}");
        assert_eq!(
            response.headers()["content-type"],
            "application/problem+json"
        );
    }
}

#[tokio::test]
async fn health_answers_ok() {
    let app = TestApp::start().await;

    let response = app.get("/health", None).await;

    assert_eq!(response.status().as_u16(), 200);
}
