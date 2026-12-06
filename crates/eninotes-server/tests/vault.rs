//! Secrets come from HashiCorp Vault (KV version 2).

use eninotes_server::{
    config::ServerSecrets,
    vault::{Client, Error},
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
};

const TOKEN: &str = "hvs.very-secret-token";
const JWT_SECRET: &str = "0123456789abcdef0123456789abcdef";
const DATABASE_URL: &str = "mysql://eninotes:db-password@127.0.0.1/eninotes";

fn complete() -> Value {
    json!({
        "database_url": DATABASE_URL,
        "jwt_secret": JWT_SECRET,
        "account_email": "owner@example.com",
        "account_password": "account-password",
    })
}

async fn vault_with(data: Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/secret/data/eninotes/server"))
        .and(header("X-Vault-Token", TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": { "data": data } })))
        .mount(&server)
        .await;
    server
}

async fn load(server: &MockServer) -> Result<ServerSecrets, Error> {
    let client = Client::new(&server.uri(), TOKEN.to_owned())?;
    ServerSecrets::load(&client, "secret/eninotes/server").await
}

#[tokio::test]
async fn reads_secrets_from_kv_v2() {
    let server = vault_with(complete()).await;

    let secrets = load(&server).await.unwrap();

    assert_eq!(secrets.database_url, DATABASE_URL);
    assert_eq!(secrets.jwt_secret, JWT_SECRET);
    let account = secrets.account.expect("the account is in the secret");
    assert_eq!(account.email, "owner@example.com");
    assert_eq!(account.password, "account-password");
}

#[tokio::test]
async fn keeps_a_path_prefix_in_the_vault_address() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/prefix/v1/secret/data/eninotes/server"))
        .and(header("X-Vault-Token", TOKEN))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "data": { "data": complete() } })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let client = Client::new(&format!("{}/prefix", server.uri()), TOKEN.to_owned()).unwrap();

    let secrets = ServerSecrets::load(&client, "secret/eninotes/server")
        .await
        .unwrap();

    assert_eq!(secrets.database_url, DATABASE_URL);
}

#[tokio::test]
async fn the_account_keys_are_optional() {
    let server = vault_with(json!({
        "database_url": DATABASE_URL,
        "jwt_secret": JWT_SECRET,
    }))
    .await;

    assert!(load(&server).await.unwrap().account.is_none());
}

#[tokio::test]
async fn fails_when_vault_is_sealed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(503).set_body_json(json!({ "errors": ["Vault is sealed"] })),
        )
        .mount(&server)
        .await;

    let error = load(&server).await.unwrap_err();

    assert!(error.to_string().contains("sealed"), "{error}");
}

#[tokio::test]
async fn fails_when_vault_is_unreachable() {
    let client = Client::new("http://127.0.0.1:1", TOKEN.to_owned()).unwrap();

    let error = ServerSecrets::load(&client, "secret/eninotes/server")
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Unreachable(_)), "{error}");
}

#[tokio::test]
async fn fails_naming_the_missing_key() {
    for key in ["database_url", "jwt_secret"] {
        let mut data = complete();
        data.as_object_mut().unwrap().remove(key);
        let server = vault_with(data).await;

        let error = load(&server).await.unwrap_err();

        assert!(error.to_string().contains(key), "{error}");
    }
}

#[tokio::test]
async fn rejects_a_short_jwt_secret() {
    let mut data = complete();
    data["jwt_secret"] = json!("too-short");
    let server = vault_with(data).await;

    let error = load(&server).await.unwrap_err();

    assert!(error.to_string().contains("jwt_secret"), "{error}");
}

#[tokio::test]
async fn errors_and_debug_output_never_contain_secret_values() {
    let mut data = complete();
    data["jwt_secret"] = json!(12345678);
    let server = vault_with(data).await;
    let error = load(&server).await.unwrap_err();

    let good = vault_with(complete()).await;
    let secrets = load(&good).await.unwrap();
    let client = Client::new(&good.uri(), TOKEN.to_owned()).unwrap();

    let shown = format!("{error} {error:?} {secrets:?} {client:?}");

    for secret in [
        TOKEN,
        JWT_SECRET,
        "db-password",
        "account-password",
        "12345678",
    ] {
        assert!(!shown.contains(secret), "{secret} leaked: {shown}");
    }
}

#[test]
fn refuses_plain_http_off_this_machine() {
    let error = Client::new("http://vault.example.com", TOKEN.to_owned()).unwrap_err();

    assert!(matches!(error, Error::Insecure), "{error}");
    assert!(Client::new("https://vault.example.com", TOKEN.to_owned()).is_ok());
}

#[tokio::test]
async fn renews_its_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/token/renew-self"))
        .and(header("X-Vault-Token", TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    let client = Client::new(&server.uri(), TOKEN.to_owned()).unwrap();

    client.renew_token().await.unwrap();
}
