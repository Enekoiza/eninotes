//! The desktop's HTTP client against the real server (SRS 7).

mod common;

use common::{EMAIL, PASSWORD, TestApp};
use eninotes_proto::{LoginRequest, PushRequest};
use eninotes_store::Store;
use eninotes_sync::{Api, Engine, Error, HttpApi, ManagementApi, MemoryCredentials};
use tokio::runtime::Runtime;

fn start() -> (Runtime, TestApp, HttpApi) {
    let runtime = Runtime::new().unwrap();
    let app = runtime.block_on(TestApp::start());
    let api = HttpApi::new(&app.url(""));
    (runtime, app, api)
}

fn credentials(device: &str) -> LoginRequest {
    LoginRequest {
        email: EMAIL.into(),
        password: PASSWORD.into(),
        device_name: device.into(),
    }
}

#[test]
fn login_returns_the_tokens_of_a_new_device() {
    let (_runtime, _app, api) = start();
    let tokens = api.login(&credentials("portátil")).unwrap();
    assert!(!tokens.access_token.is_empty());
    assert!(!tokens.refresh_token.is_empty());
    assert!(!tokens.device_id.is_empty());
}

#[test]
fn a_wrong_password_is_unauthorized() {
    let (_runtime, _app, api) = start();
    let mut wrong = credentials("portátil");
    wrong.password = "otra".into();
    assert!(matches!(api.login(&wrong), Err(Error::Unauthorized)));
}

#[test]
fn refreshing_rotates_the_pair_and_the_old_token_stops_working() {
    let (_runtime, _app, api) = start();
    let first = api.login(&credentials("portátil")).unwrap();
    let second = api.refresh(&first.refresh_token).unwrap();
    assert_ne!(second.refresh_token, first.refresh_token);
    assert!(matches!(
        api.refresh(&first.refresh_token),
        Err(Error::Unauthorized)
    ));
}

#[test]
fn a_server_that_cannot_be_reached_is_offline() {
    let api = HttpApi::new("http://127.0.0.1:9");
    assert!(matches!(
        api.login(&credentials("portátil")),
        Err(Error::Offline(_))
    ));
}

#[test]
fn a_revoked_device_is_unauthorized_when_it_pulls() {
    let (runtime, app, api) = start();
    let tokens = api.login(&credentials("portátil")).unwrap();
    let other = runtime.block_on(app.login("otro"));
    let gone = runtime.block_on(app.delete(
        &format!("/v1/devices/{}", tokens.device_id),
        &other.access_token,
    ));
    assert_eq!(gone.status().as_u16(), 204);
    assert!(matches!(
        api.pull(&tokens.access_token, 0, 500, false),
        Err(Error::Unauthorized)
    ));
}

#[test]
fn pulling_from_before_the_purged_deletions_is_gone_unless_asked_to_resync() {
    let (runtime, app, api) = start();
    let tokens = api.login(&credentials("portátil")).unwrap();
    runtime.block_on(async {
        sqlx::query("UPDATE rev_counter SET purged_rev = 50")
            .execute(&app.db.pool)
            .await
            .unwrap();
    });
    assert!(matches!(
        api.pull(&tokens.access_token, 10, 500, false),
        Err(Error::Gone)
    ));
    assert!(api.pull(&tokens.access_token, 0, 500, true).is_ok());
}

#[test]
fn an_empty_push_is_accepted() {
    let (_runtime, _app, api) = start();
    let tokens = api.login(&credentials("portátil")).unwrap();
    let response = api
        .push(&tokens.access_token, &PushRequest { changes: vec![] })
        .unwrap();
    assert!(response.results.is_empty());
}

#[test]
fn manages_the_integration_with_the_device_session() {
    let (_runtime, _app, api) = start();
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("eninotes.db")).unwrap();
    let mut engine = Engine::new(api, MemoryCredentials::default());
    engine.login(&store, &credentials("portátil")).unwrap();

    let status = engine.manage(|api, token| api.mcp_status(token)).unwrap();
    assert!(!status.enabled);
    let key = engine
        .manage(|api, token| api.new_mcp_key(token))
        .unwrap()
        .api_key;
    let mut settings = status.settings;
    settings.writes_per_minute = 5;
    engine
        .manage(|api, token| api.save_mcp_settings(token, &settings))
        .unwrap();

    let status = engine.manage(|api, token| api.mcp_status(token)).unwrap();
    assert!(status.enabled && key.ends_with(status.key_hint.as_deref().unwrap()));
    assert_eq!(status.settings.writes_per_minute, 5);
    let activity = engine.manage(|api, token| api.mcp_activity(token)).unwrap();
    assert!(activity.is_empty());
    engine
        .manage(|api, token| api.revoke_mcp_key(token))
        .unwrap();
    let status = engine.manage(|api, token| api.mcp_status(token)).unwrap();
    assert!(!status.enabled);

    engine.sign_out().unwrap();
    assert!(matches!(
        engine.manage(|api, token| api.mcp_status(token)),
        Err(Error::NotSignedIn)
    ));
}

#[test]
fn manages_the_remote_key() {
    let (_runtime, _app, api) = start();
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("eninotes.db")).unwrap();
    let mut engine = Engine::new(api, MemoryCredentials::default());
    engine.login(&store, &credentials("portátil")).unwrap();

    let key = engine
        .manage(|api, token| api.new_mcp_remote_key(token))
        .unwrap()
        .api_key;
    let status = engine.manage(|api, token| api.mcp_status(token)).unwrap();

    assert!(key.ends_with(status.remote_key_hint.as_deref().unwrap()));
    assert!(!status.enabled);
    engine
        .manage(|api, token| api.revoke_mcp_remote_key(token))
        .unwrap();
    let status = engine.manage(|api, token| api.mcp_status(token)).unwrap();
    assert_eq!(status.remote_key_hint, None);
}
