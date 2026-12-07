//! Writing notes with the MCP key (SRS 8.2, FR-MCP-04, 08 and 09).

mod common;

use std::{pin::pin, time::Duration};

use common::{Seeded, TestApp, edit_change, new_id};
use serde_json::{Value, json};

async fn pulled(app: &TestApp, token: &str) -> Value {
    let response = app.pull(token, "since=0").await;
    assert_eq!(response.status().as_u16(), 200);
    response.json().await.unwrap()
}

fn row<'a>(rows: &'a Value, id: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

async fn written(response: reqwest::Response) -> Value {
    let status = response.status().as_u16();
    let body: Value = response.json().await.unwrap();
    assert!(status == 200 || status == 201, "{status} {body}");
    body
}

#[tokio::test]
async fn creates_a_note_on_top_of_the_default_notebook() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        inbox,
        work,
        shopping,
        ..
    } = app.seed().await;

    let note = json!({ "title": "De Claude", "body": "hola" });
    let created = written(app.mcp_post(&key, "/v1/notes", &note).await).await;
    app.set_setting(&token, "default_notebook_id", json!(work))
        .await;
    let second = written(app.mcp_post(&key, "/v1/notes", &note).await).await;

    assert_eq!(created["notebook_id"], inbox);
    assert_eq!(second["notebook_id"], work);
    let notes = pulled(&app, &token).await["notes"].clone();
    let new = row(&notes, created["id"].as_str().unwrap());
    assert_eq!(new["body"], "hola");
    assert!(
        new["position"].as_str().unwrap() < row(&notes, &shopping)["position"].as_str().unwrap()
    );
}

#[tokio::test]
async fn appends_to_a_note() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        shopping,
        ..
    } = app.seed().await;

    let path = format!("/v1/notes/{shopping}");
    written(
        app.mcp_patch(&key, &path, &json!({ "append": "huevos" }))
            .await,
    )
    .await;

    let notes = pulled(&app, &token).await["notes"].clone();
    assert_eq!(row(&notes, &shopping)["body"], "leche y pan\n\nhuevos");
}

#[tokio::test]
async fn a_desktop_edit_made_meanwhile_becomes_a_conflict_copy() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        shopping,
        ..
    } = app.seed().await;
    let before = pulled(&app, &token).await["notes"].clone();
    let base = row(&before, &shopping)["rev"].as_i64().unwrap();

    let path = format!("/v1/notes/{shopping}");
    written(
        app.mcp_patch(&key, &path, &json!({ "append": "huevos" }))
            .await,
    )
    .await;
    let edit = edit_change(
        "note",
        &shopping,
        base,
        json!([{ "group": "content", "title": "Compra", "body": "solo café" }]),
    );
    let pushed: Value = app.push(&token, &[edit]).await.json().await.unwrap();

    assert_eq!(pushed["results"][0]["outcome"], "conflict_copy");
    let notes = pulled(&app, &token).await["notes"].clone();
    assert_eq!(row(&notes, &shopping)["body"], "leche y pan\n\nhuevos");
    assert!(
        notes
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["body"] == "solo café")
    );
}

#[tokio::test]
async fn update_and_create_notebook_are_off_by_default() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        shopping,
        ..
    } = app.seed().await;
    let path = format!("/v1/notes/{shopping}");
    let replace = json!({ "body": "otra cosa" });
    let notebook = json!({ "name": "Nueva" });

    let refused = app.mcp_patch(&key, &path, &replace).await;
    assert_eq!(refused.status().as_u16(), 403);
    let refused = app.mcp_post(&key, "/v1/notebooks", &notebook).await;
    assert_eq!(refused.status().as_u16(), 403);

    app.set_tools(&token, &["update_note", "create_notebook"])
        .await;
    written(app.mcp_patch(&key, &path, &replace).await).await;
    let created = written(app.mcp_post(&key, "/v1/notebooks", &notebook).await).await;

    let page = pulled(&app, &token).await;
    assert_eq!(row(&page["notes"], &shopping)["body"], "otra cosa");
    assert_eq!(row(&page["notes"], &shopping)["title"], "Compra");
    assert_eq!(
        row(&page["notebooks"], created["id"].as_str().unwrap())["name"],
        "Nueva"
    );
}

#[tokio::test]
async fn refuses_a_notebook_without_write_access() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        work,
        report,
        ..
    } = app.seed().await;
    app.restrict(&token, &work, true, false).await;

    let note = json!({ "notebook_id": work, "title": "x", "body": "y" });
    let created = app.mcp_post(&key, "/v1/notes", &note).await;
    let appended = app
        .mcp_patch(
            &key,
            &format!("/v1/notes/{report}"),
            &json!({ "append": "z" }),
        )
        .await;

    assert_eq!(created.status().as_u16(), 403);
    assert_eq!(appended.status().as_u16(), 403);
}

#[tokio::test]
async fn refuses_what_it_cannot_write() {
    let app = TestApp::start().await;
    let Seeded {
        key,
        shopping,
        trashed,
        ..
    } = app.seed().await;
    let path = format!("/v1/notes/{shopping}");

    for (body, status) in [
        (json!({}), 400),
        (json!({ "append": "a", "body": "b" }), 400),
        (json!({ "append": "" }), 400),
    ] {
        let response = app.mcp_patch(&key, &path, &body).await;
        assert_eq!(response.status().as_u16(), status, "{body}");
    }
    let gone = app
        .mcp_patch(
            &key,
            &format!("/v1/notes/{trashed}"),
            &json!({ "append": "a" }),
        )
        .await;
    assert_eq!(gone.status().as_u16(), 404);
    let long = json!({ "title": "t".repeat(201), "body": "" });
    let refused = app.mcp_post(&key, "/v1/notes", &long).await;
    assert_eq!(refused.status().as_u16(), 400);
}

#[tokio::test]
async fn writes_are_logged_and_marked_as_mcp() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        shopping,
        ideas,
        ..
    } = app.seed().await;

    let note = json!({ "title": "Nueva", "body": "secreto" });
    let created = written(app.mcp_post(&key, "/v1/notes", &note).await).await;
    let path = format!("/v1/notes/{shopping}");
    written(
        app.mcp_patch(&key, &path, &json!({ "append": "huevos" }))
            .await,
    )
    .await;

    let activity: Value = app
        .get("/v1/mcp/activity", Some(&token))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(activity[0]["tool"], "append_to_note");
    assert_eq!(activity[0]["note_id"], shopping);
    assert_eq!(activity[0]["title"], "Compra");
    assert_eq!(activity[1]["tool"], "create_note");
    assert_eq!(activity[1]["note_id"], created["id"]);
    assert!(activity[1]["at"].as_i64().unwrap() > 0);
    assert!(!activity.to_string().contains("secreto"));
    let origin = async |id: &str| -> String {
        sqlx::query_scalar("SELECT origin FROM notes WHERE id = ?")
            .bind(id)
            .fetch_one(&app.db.pool)
            .await
            .unwrap()
    };
    assert_eq!(origin(created["id"].as_str().unwrap()).await, "mcp");
    assert_eq!(origin(&shopping).await, "mcp");
    assert_eq!(origin(&ideas).await, "desktop");
}

#[tokio::test]
async fn there_is_no_delete() {
    let app = TestApp::start().await;
    let Seeded { key, shopping, .. } = app.seed().await;

    let note = app.delete(&format!("/v1/notes/{shopping}"), &key).await;
    let notebooks = app.delete("/v1/notebooks", &key).await;

    assert_eq!(note.status().as_u16(), 405);
    assert_eq!(notebooks.status().as_u16(), 405);
}

#[tokio::test]
async fn a_write_waiting_while_the_key_is_rotated_is_refused() {
    let app = TestApp::start().await;
    let Seeded { token, key, .. } = app.seed().await;
    let user: String = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&app.db.pool)
        .await
        .unwrap();
    let mut tx = app.db.pool.begin().await.unwrap();
    sqlx::query("SELECT rev FROM rev_counter WHERE user_id = ? FOR UPDATE")
        .bind(&user)
        .fetch_one(&mut *tx)
        .await
        .unwrap();

    // The key is rotated after the write was let in and before its turn comes.
    let note = json!({ "title": "Tarde", "body": "x" });
    let (response, ()) = tokio::join!(app.mcp_post(&key, "/v1/notes", &note), async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        app.mcp_key(&token).await;
        tx.rollback().await.unwrap();
    });

    assert_eq!(response.status().as_u16(), 401);
    let notes = pulled(&app, &token).await["notes"].clone();
    assert!(
        !notes
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["title"] == "Tarde")
    );
}

/// Whether `request` is still running after a while; it can be awaited later.
async fn waits<F: Future + Unpin>(request: &mut F) -> bool {
    tokio::time::timeout(Duration::from_secs(1), request)
        .await
        .is_err()
}

#[tokio::test]
async fn a_write_waits_for_a_rotation_in_progress_and_is_refused() {
    let app = TestApp::start().await;
    let Seeded { token, key, .. } = app.seed().await;
    let user: String = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&app.db.pool)
        .await
        .unwrap();
    // The old key still lets the request in: only the write itself can refuse it.
    let mut tx = app.db.pool.begin().await.unwrap();
    sqlx::query("UPDATE mcp_keys SET id = ? WHERE user_id = ?")
        .bind(new_id())
        .bind(&user)
        .execute(&mut *tx)
        .await
        .unwrap();

    let note = json!({ "title": "Tarde", "body": "x" });
    let mut write = pin!(app.mcp_post(&key, "/v1/notes", &note));
    let waited = waits(&mut write).await;
    // Released before asserting: the database cannot be dropped while it is open.
    tx.commit().await.unwrap();
    assert!(waited, "the write did not wait");

    assert_eq!(write.await.status().as_u16(), 401);
    let notes = pulled(&app, &token).await["notes"].clone();
    assert!(
        !notes
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["title"] == "Tarde")
    );
}

#[tokio::test]
async fn a_rotation_waits_for_a_write_already_past_the_key_check() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        shopping,
        ..
    } = app.seed().await;
    // Stops the write after it has checked the key.
    let mut hold = app.db.pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM notes WHERE id = ? FOR UPDATE")
        .bind(&shopping)
        .fetch_one(&mut *hold)
        .await
        .unwrap();

    let path = format!("/v1/notes/{shopping}");
    let append = json!({ "append": "huevos" });
    let mut write = pin!(app.mcp_patch(&key, &path, &append));
    let write_waited = waits(&mut write).await;
    let mut rotation = pin!(app.mcp_key(&token));
    let rotation_waited = waits(&mut rotation).await;
    hold.rollback().await.unwrap();
    assert!(write_waited, "the write did not wait");
    // Both finish before asserting: the database cannot be dropped while a
    // write is half done. A rotation that did not wait is already over.
    let response = if rotation_waited {
        tokio::join!(write, rotation).0
    } else {
        write.await
    };
    assert!(rotation_waited, "the rotation did not wait");
    assert_eq!(response.status().as_u16(), 200);
    let note = json!({ "title": "Tarde", "body": "x" });
    let late = app.mcp_post(&key, "/v1/notes", &note).await;
    assert_eq!(late.status().as_u16(), 401);
}

#[tokio::test]
async fn the_title_of_an_unreadable_note_is_not_returned() {
    let app = TestApp::start().await;
    let Seeded {
        token,
        key,
        work,
        report,
        ..
    } = app.seed().await;
    app.restrict(&token, &work, false, true).await;
    let path = format!("/v1/notes/{report}");

    let appended = written(app.mcp_patch(&key, &path, &json!({ "append": "z" })).await).await;
    app.set_tools(&token, &["update_note"]).await;
    let renamed = written(
        app.mcp_patch(&key, &path, &json!({ "title": "Nuevo" }))
            .await,
    )
    .await;
    let replaced = written(app.mcp_patch(&key, &path, &json!({ "body": "otro" })).await).await;

    assert!(appended.get("title").is_none(), "{appended}");
    assert_eq!(renamed["title"], "Nuevo");
    assert!(replaced.get("title").is_none(), "{replaced}");
    let activity: Value = app
        .get("/v1/mcp/activity", Some(&token))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(activity[0]["title"], "Nuevo");
    assert_eq!(activity[2]["title"], "Informe");
}
