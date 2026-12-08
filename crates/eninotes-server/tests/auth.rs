//! Signing in and rotating tokens (SRS 7.1).

mod common;

use common::{EMAIL, PASSWORD, TestApp};
use eninotes_proto::TokenResponse;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde_json::{Value, json};

fn credentials(email: &str, password: &str, device: &str) -> Value {
    json!({ "email": email, "password": password, "device_name": device })
}

async fn assert_problem(response: reqwest::Response, status: u16) {
    assert_eq!(response.status().as_u16(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let problem: Value = response.json().await.unwrap();
    assert_eq!(problem["status"], status);
    assert!(problem["title"].is_string(), "{problem}");
}

#[tokio::test]
async fn login_registers_a_device() {
    let app = TestApp::start().await;

    let response = app
        .post("/v1/auth/login", &credentials(EMAIL, PASSWORD, "Study PC"))
        .await;

    assert_eq!(response.status().as_u16(), 200);
    let tokens: TokenResponse = response.json().await.unwrap();
    let devices: Vec<(String, String)> = sqlx::query_as("SELECT id, name FROM devices")
        .fetch_all(&app.db.pool)
        .await
        .unwrap();
    assert_eq!(devices, [(tokens.device_id.clone(), "Study PC".to_owned())]);
    assert_eq!(tokens.expires_in, 15 * 60);
    let claims = decode::<Value>(
        &tokens.access_token,
        &DecodingKey::from_secret(common::JWT_SECRET.as_bytes()).unwrap(),
        &Validation::new(Algorithm::HS256),
    )
    .unwrap()
    .claims;
    assert_eq!(claims["dev"], tokens.device_id);
    assert_eq!(
        claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(),
        15 * 60
    );
    let (stored_for, lifetime): (String, i64) = sqlx::query_as(
        "SELECT r.device_id, r.expires_at - d.created_at
         FROM refresh_tokens r JOIN devices d ON d.id = r.device_id
         WHERE r.token_hash = UNHEX(SHA2(?, 256))",
    )
    .bind(&tokens.refresh_token)
    .fetch_one(&app.db.pool)
    .await
    .unwrap();
    assert_eq!(stored_for, tokens.device_id);
    assert!((lifetime - 90 * 24 * 3600).abs() <= 5, "{lifetime}");
}

#[tokio::test]
async fn login_rejects_a_wrong_password_or_email() {
    let app = TestApp::start().await;

    for (email, password) in [(EMAIL, "wrong"), ("other@example.com", PASSWORD)] {
        let response = app
            .post("/v1/auth/login", &credentials(email, password, "PC"))
            .await;
        assert_problem(response, 401).await;
    }
}

#[tokio::test]
async fn login_rejects_a_bad_device_name_or_body() {
    let app = TestApp::start().await;

    for body in [
        credentials(EMAIL, PASSWORD, "   "),
        credentials(EMAIL, PASSWORD, &"x".repeat(101)),
        json!({ "email": EMAIL }),
    ] {
        let response = app.post("/v1/auth/login", &body).await;
        assert_problem(response, 400).await;
    }
}

#[tokio::test]
async fn refresh_rotates_the_token() {
    let app = TestApp::start().await;
    let first = app.login("PC").await;

    let response = app.refresh(&first.refresh_token).await;

    assert_eq!(response.status().as_u16(), 200);
    let second: TokenResponse = response.json().await.unwrap();
    assert_eq!(second.device_id, first.device_id);
    assert_ne!(second.refresh_token, first.refresh_token);
    assert_eq!(
        app.refresh(&second.refresh_token).await.status().as_u16(),
        200
    );
}

#[tokio::test]
async fn a_used_refresh_token_is_rejected() {
    let app = TestApp::start().await;
    let first = app.login("PC").await;
    app.refresh(&first.refresh_token).await;

    assert_problem(app.refresh(&first.refresh_token).await, 401).await;
}

#[tokio::test]
async fn an_expired_refresh_token_is_rejected() {
    let app = TestApp::start().await;
    let tokens = app.login("PC").await;
    sqlx::query("UPDATE refresh_tokens SET expires_at = UNIX_TIMESTAMP() - 1")
        .execute(&app.db.pool)
        .await
        .unwrap();

    assert_problem(app.refresh(&tokens.refresh_token).await, 401).await;
}

#[tokio::test]
async fn sixth_login_in_a_minute_gets_429() {
    let app = TestApp::start().await;
    let wrong = credentials(EMAIL, "wrong", "PC");
    for _ in 0..5 {
        let response = app.post("/v1/auth/login", &wrong).await;
        assert_eq!(response.status().as_u16(), 401);
    }

    assert_problem(app.post("/v1/auth/login", &wrong).await, 429).await;

    // The limit is per address, as the reverse proxy reports it.
    let elsewhere = app
        .client
        .post(app.url("/v1/auth/login"))
        .header("x-forwarded-for", "203.0.113.7")
        .json(&wrong)
        .send()
        .await
        .unwrap();
    assert_eq!(elsewhere.status().as_u16(), 401);
}

#[tokio::test]
async fn all_addresses_together_share_a_limit() {
    let app = TestApp::start().await;
    let wrong = credentials(EMAIL, "wrong", "PC");

    // Thirty attempts at once, each from its own address, so none hits the
    // per-address limit and none has time to see the shared one refill.
    let attempts: Vec<_> = (0..30)
        .map(|n| {
            let request = app
                .client
                .post(app.url("/v1/auth/login"))
                .header("x-forwarded-for", format!("203.0.113.{n}"))
                .json(&wrong);
            tokio::spawn(async move { request.send().await.unwrap().status().as_u16() })
        })
        .collect();
    let mut statuses = Vec::new();
    for attempt in attempts {
        statuses.push(attempt.await.unwrap());
    }

    assert_eq!(statuses.iter().filter(|s| **s == 401).count(), 20);
    assert_eq!(statuses.iter().filter(|s| **s == 429).count(), 10);
}

#[tokio::test]
async fn attempts_turned_away_by_address_do_not_use_the_shared_limit() {
    let app = TestApp::start().await;
    let wrong = credentials(EMAIL, "wrong", "PC");

    // One address sends more attempts than the shared limit holds (20). Only the
    // first five reach it; if the other twenty used it up as well, the sign-in
    // from another address below would get 429.
    let mut statuses = Vec::new();
    for _ in 0..25 {
        statuses.push(app.post("/v1/auth/login", &wrong).await.status().as_u16());
    }
    let expected: Vec<u16> = [401; 5].into_iter().chain([429; 20]).collect();
    assert_eq!(statuses, expected);

    let elsewhere = app
        .client
        .post(app.url("/v1/auth/login"))
        .header("x-forwarded-for", "203.0.113.50")
        .json(&credentials(EMAIL, PASSWORD, "Laptop"))
        .send()
        .await
        .unwrap();
    assert_eq!(elsewhere.status().as_u16(), 200);
}

/// Five a minute, not five and then one every few seconds (SRS 7.1).
#[tokio::test]
async fn the_sixth_attempt_still_waits_after_thirteen_seconds() {
    let app = TestApp::start().await;
    let wrong = credentials(EMAIL, "wrong", "PC");
    for _ in 0..5 {
        app.post("/v1/auth/login", &wrong).await;
    }

    tokio::time::sleep(std::time::Duration::from_secs(13)).await;

    assert_problem(app.post("/v1/auth/login", &wrong).await, 429).await;
}

#[tokio::test]
async fn unknown_routes_and_methods_are_problems_too() {
    let app = TestApp::start().await;

    let unknown = app.client.get(app.url("/v1/nothing")).send().await.unwrap();
    assert_problem(unknown, 404).await;

    let wrong = app.client.delete(app.url("/health")).send().await.unwrap();
    assert_problem(wrong, 405).await;
}
