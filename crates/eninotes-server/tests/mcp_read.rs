//! Reading notes with the MCP key (SRS 8.2, FR-MCP-03 and 05).

mod common;

use common::{Seeded, TestApp};
use serde_json::{Value, json};

async fn get_json(app: &TestApp, key: &str, path: &str) -> Value {
    let response = app.get(path, Some(key)).await;
    assert_eq!(response.status().as_u16(), 200, "{path}");
    response.json().await.unwrap()
}

async fn status(app: &TestApp, key: &str, path: &str) -> u16 {
    app.get(path, Some(key)).await.status().as_u16()
}

fn titles(notes: &Value) -> Vec<&str> {
    notes
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["title"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn lists_notebooks_with_note_counts() {
    let app = TestApp::start().await;
    let Seeded {
        key, inbox, work, ..
    } = app.seed().await;

    let notebooks = get_json(&app, &key, "/v1/notebooks").await;

    assert_eq!(
        notebooks,
        json!([
            { "id": inbox, "name": "Inbox", "is_default": true, "note_count": 2,
              "writable": true },
            { "id": work, "name": "Trabajo", "is_default": false, "note_count": 1,
              "writable": true },
        ])
    );
}

#[tokio::test]
async fn searches_ignoring_accents_and_returns_snippets() {
    let app = TestApp::start().await;
    let Seeded {
        key, work, report, ..
    } = app.seed().await;

    let found = get_json(&app, &key, "/v1/notes?q=camion").await;

    assert_eq!(titles(&found), ["Informe"]);
    assert_eq!(found[0]["id"], report);
    assert_eq!(found[0]["notebook_id"], work);
    let snippet = found[0]["snippet"].as_str().unwrap();
    assert!(snippet.contains("camión"), "{snippet}");
    assert!(snippet.chars().count() <= 200);

    let both_words = get_json(&app, &key, "/v1/notes?q=informe%20ruta").await;
    assert_eq!(titles(&both_words), ["Informe"]);
    let wildcard = get_json(&app, &key, "/v1/notes?q=%25").await;
    assert!(titles(&wildcard).is_empty(), "{wildcard}");
    let limited = get_json(&app, &key, "/v1/notes?limit=1").await;
    assert_eq!(titles(&limited).len(), 1);
}

#[tokio::test]
async fn reads_one_note() {
    let app = TestApp::start().await;
    let Seeded {
        key, work, report, ..
    } = app.seed().await;

    let note = get_json(&app, &key, &format!("/v1/notes/{report}")).await;

    assert_eq!(note["title"], "Informe");
    assert_eq!(note["notebook_id"], work);
    assert!(note["body"].as_str().unwrap().ends_with("fin de la ruta"));
    assert_eq!(
        status(&app, &key, &format!("/v1/notes/{}", common::new_id())).await,
        404
    );
}

#[tokio::test]
async fn hides_unreadable_notebooks_and_trashed_notes() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        work,
        report,
        trashed,
        ..
    } = app.seed().await;
    assert_eq!(
        status(&app, &key, &format!("/v1/notes/{trashed}")).await,
        404
    );
    app.restrict(&token, &work, false, true).await;

    let notebooks = get_json(&app, &key, "/v1/notebooks").await;
    let notes = get_json(&app, &key, "/v1/notes").await;

    assert_eq!(notebooks.as_array().unwrap().len(), 1);
    assert_eq!(titles(&notes).len(), 2);
    assert!(!titles(&notes).contains(&"Informe"));
    assert!(!titles(&notes).contains(&"Borrada"));
    assert_eq!(
        status(&app, &key, &format!("/v1/notes/{report}")).await,
        403
    );
    assert_eq!(
        status(&app, &key, &format!("/v1/notes?notebook={work}")).await,
        403
    );
}

#[tokio::test]
async fn refuses_a_disabled_tool() {
    let app = TestApp::start().await;
    let Seeded {
        token, key, report, ..
    } = app.seed().await;
    app.set_tools(&token, &[]).await;

    for path in [
        "/v1/notebooks".to_owned(),
        "/v1/notes".to_owned(),
        format!("/v1/notes/{report}"),
    ] {
        assert_eq!(status(&app, &key, &path).await, 403, "{path}");
    }
}
