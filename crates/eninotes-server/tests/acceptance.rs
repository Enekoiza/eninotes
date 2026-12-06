//! The M2 acceptance scenario, over real HTTP and a real MySQL: a test client
//! registers a device, pushes changes, pulls them back in revision order and is
//! rejected after revocation.

mod common;

use common::{TestApp, edit_change, new_id, note_change, notebook_change};
use serde_json::{Value, json};

#[tokio::test]
async fn a_device_registers_pushes_pulls_and_is_revoked() {
    let app = TestApp::start().await;

    // Registers a device.
    let laptop = app.login("Laptop").await;
    let phone = app.login("Phone").await;

    // Pushes changes: a notebook, two notes and an edit of the first note.
    let (notebook, first, second) = (new_id(), new_id(), new_id());
    let pushed = app
        .push(
            &laptop.access_token,
            &[
                notebook_change(&notebook, "Inbox", "80"),
                note_change(&first, &notebook, "First", "one", "80"),
                note_change(&second, &notebook, "Second", "two", "8080"),
            ],
        )
        .await;
    assert_eq!(pushed.status().as_u16(), 200);
    let edit = edit_change(
        "note",
        &first,
        2,
        json!([{ "group": "content", "title": "First, edited", "body": "one" }]),
    );
    assert_eq!(
        app.push(&laptop.access_token, &[edit])
            .await
            .status()
            .as_u16(),
        200
    );

    // Pulls them back from another device, in revision order.
    let page: Value = app
        .pull(&phone.access_token, "since=0")
        .await
        .json()
        .await
        .unwrap();
    let notes: Vec<(&str, i64)> = page["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["title"].as_str().unwrap(), n["rev"].as_i64().unwrap()))
        .collect();
    assert_eq!(notes, [("Second", 3), ("First, edited", 4)]);
    assert_eq!(page["notebooks"][0]["name"], "Inbox");
    assert_eq!(
        (page["next_since"].as_i64(), page["has_more"].as_bool()),
        (Some(4), Some(false))
    );

    // Is rejected after revocation.
    let revoked = app
        .delete(
            &format!("/v1/devices/{}", laptop.device_id),
            &phone.access_token,
        )
        .await;
    assert_eq!(revoked.status().as_u16(), 204);
    assert_eq!(
        app.pull(&laptop.access_token, "since=0")
            .await
            .status()
            .as_u16(),
        401
    );
    assert_eq!(
        app.push(&laptop.access_token, &[]).await.status().as_u16(),
        401
    );
    assert_eq!(
        app.refresh(&laptop.refresh_token).await.status().as_u16(),
        401
    );
    assert_eq!(
        app.pull(&phone.access_token, "since=0")
            .await
            .status()
            .as_u16(),
        200
    );
}
