//! Command line and start-up from the Vault secret.

mod common;

use common::TestDb;
use eninotes_server::{cli::Options, startup};
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

fn options(args: &[&str]) -> Result<Options, String> {
    Options::parse(args.iter().map(|a| a.to_string()))
}

#[test]
fn reads_the_vault_location_from_arguments() {
    let parsed = options(&[
        "--vault-addr",
        "https://vault.example.com",
        "--vault-path",
        "secret/eninotes/server",
    ])
    .unwrap();

    assert_eq!(parsed.vault_addr, "https://vault.example.com");
    assert_eq!(parsed.vault_path, "secret/eninotes/server");
    // Only this machine: the reverse proxy is what faces the network.
    assert_eq!(parsed.listen.to_string(), "127.0.0.1:8080");
}

#[test]
fn the_listening_address_can_change() {
    let parsed = options(&[
        "--vault-addr",
        "https://v.example.com",
        "--vault-path",
        "secret/x",
        "--listen",
        "127.0.0.1:9000",
    ])
    .unwrap();

    assert_eq!(parsed.listen.to_string(), "127.0.0.1:9000");
}

#[test]
fn names_a_missing_or_unknown_argument() {
    let missing = options(&["--vault-addr", "https://v.example.com"]).unwrap_err();
    let unknown = options(&["--password", "x"]).unwrap_err();

    assert!(missing.contains("--vault-path"), "{missing}");
    assert!(unknown.contains("--password"), "{unknown}");
}

#[tokio::test]
async fn starts_from_the_vault_secret() {
    let db = TestDb::empty().await;
    let vault = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/secret/data/eninotes/server"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "data": { "data": {
                "database_url": db.url(),
                "jwt_secret": common::JWT_SECRET,
                "account_email": common::EMAIL,
                "account_password": common::PASSWORD,
            }}})),
        )
        .mount(&vault)
        .await;
    let parsed = options(&[
        "--vault-addr",
        &vault.uri(),
        "--vault-path",
        "secret/eninotes/server",
    ])
    .unwrap();

    let _app = startup::prepare(&parsed, "token".to_owned()).await.unwrap();

    let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(accounts, 1);
}
