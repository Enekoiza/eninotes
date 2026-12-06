//! Stopping the server for a deployment.

mod common;

use common::{EMAIL, PASSWORD, TestApp};
use serde_json::json;

#[tokio::test]
async fn finishes_the_request_in_flight_before_stopping() {
    let (app, stop, server) = TestApp::start_stoppable().await;
    let body = json!({ "email": EMAIL, "password": PASSWORD, "device_name": "PC" });
    let sign_in = tokio::spawn({
        let (client, url) = (app.client.clone(), app.url("/v1/auth/login"));
        async move { client.post(url).json(&body).send().await }
    });
    // Long enough for the request to arrive and start checking the password.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    stop.send(()).unwrap();

    let response = sign_in.await.unwrap().expect("the request was answered");
    assert_eq!(response.status().as_u16(), 200);
    server.await.unwrap().expect("the server stopped cleanly");
    assert!(
        app.client.get(app.url("/health")).send().await.is_err(),
        "the server is still accepting connections"
    );
}
