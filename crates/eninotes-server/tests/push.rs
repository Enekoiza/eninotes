//! Sending changes (SRS 6.2).

mod common;

use common::{TestApp, edit_change, new_id, note_change, notebook_change};
use serde_json::{Value, json};

async fn count(app: &TestApp, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
        .fetch_one(&app.db.pool)
        .await
        .unwrap()
}

async fn counter(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT rev FROM rev_counter")
        .fetch_one(&app.db.pool)
        .await
        .unwrap()
}

async fn assert_problem(response: reqwest::Response, status: u16) {
    assert_eq!(response.status().as_u16(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
}

#[tokio::test]
async fn applies_new_notebooks_and_notes() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let (notebook, note) = (new_id(), new_id());
    let changes = [
        notebook_change(&notebook, "Inbox", "80"),
        note_change(&note, &notebook, "Shopping", "Milk", "80"),
    ];

    let response = app.push(&token, &changes).await;

    assert_eq!(response.status().as_u16(), 200);
    let body: Value = response.json().await.unwrap();
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    for (result, change) in results.iter().zip(&changes) {
        assert_eq!(result["change_id"], change["change_id"]);
        assert_eq!(result["outcome"], "applied");
    }
    let stored: (String, String, String) =
        sqlx::query_as("SELECT title, body, notebook_id FROM notes WHERE id = ?")
            .bind(&note)
            .fetch_one(&app.db.pool)
            .await
            .unwrap();
    assert_eq!(
        stored,
        ("Shopping".to_owned(), "Milk".to_owned(), notebook.clone())
    );
    let name: String = sqlx::query_scalar("SELECT name FROM notebooks WHERE id = ?")
        .bind(&notebook)
        .fetch_one(&app.db.pool)
        .await
        .unwrap();
    assert_eq!(name, "Inbox");
}

#[tokio::test]
async fn stamps_increasing_revisions() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let first = [
        notebook_change(&notebook, "Inbox", "80"),
        note_change(&new_id(), &notebook, "One", "", "80"),
        note_change(&new_id(), &notebook, "Two", "", "8080"),
    ];
    let second = [note_change(&new_id(), &notebook, "Three", "", "808080")];

    let revs = |body: Value| -> Vec<i64> {
        body["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["rev"].as_i64().unwrap())
            .collect()
    };
    let one: Value = app.push(&token, &first).await.json().await.unwrap();
    let two: Value = app.push(&token, &second).await.json().await.unwrap();

    assert_eq!(revs(one), [1, 2, 3]);
    assert_eq!(revs(two), [4]);
    assert_eq!(counter(&app).await, 4);
    let on_rows: Vec<i64> = sqlx::query_scalar("SELECT rev FROM notes ORDER BY rev")
        .fetch_all(&app.db.pool)
        .await
        .unwrap();
    assert_eq!(on_rows, [2, 3, 4]);
}

#[tokio::test]
async fn a_retried_push_is_a_no_op() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let changes = [
        notebook_change(&notebook, "Inbox", "80"),
        note_change(&new_id(), &notebook, "Once", "", "80"),
    ];

    let first: Value = app.push(&token, &changes).await.json().await.unwrap();
    let retry = app.push(&token, &changes).await;

    assert_eq!(retry.status().as_u16(), 200);
    let retry: Value = retry.json().await.unwrap();
    assert_eq!(retry, first);
    assert_eq!(counter(&app).await, 2);
    assert_eq!(count(&app, "notes").await, 1);
    assert_eq!(count(&app, "notebooks").await, 1);
}

#[tokio::test]
async fn more_than_200_changes_are_rejected() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let changes: Vec<Value> = (0..201)
        .map(|n| notebook_change(&new_id(), &format!("Notebook {n}"), "80"))
        .collect();

    let response = app.push(&token, &changes).await;

    assert_problem(response, 400).await;
    assert_eq!(count(&app, "notebooks").await, 0);
}

#[tokio::test]
async fn an_oversized_body_gets_413() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let too_big = "a".repeat(1024 * 1024 + 1);
    let changes = [
        notebook_change(&notebook, "Inbox", "80"),
        note_change(&new_id(), &notebook, "Big", &too_big, "80"),
    ];

    let response = app.push(&token, &changes).await;

    assert_problem(response, 413).await;
    assert_eq!(count(&app, "notebooks").await, 0);
}

#[tokio::test]
async fn a_push_may_carry_several_megabytes() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let body = "a".repeat(900 * 1024);
    let changes = [
        notebook_change(&notebook, "Inbox", "80"),
        note_change(&new_id(), &notebook, "One", &body, "80"),
        note_change(&new_id(), &notebook, "Two", &body, "8080"),
        note_change(&new_id(), &notebook, "Three", &body, "808080"),
    ];

    let response = app.push(&token, &changes).await;

    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(count(&app, "notes").await, 3);
}

#[tokio::test]
async fn invalid_changes_reject_the_whole_push() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let first = notebook_change(&notebook, "Inbox", "80");
    let invalid = [
        note_change(&new_id(), &notebook, &"t".repeat(201), "", "80"),
        note_change(&new_id(), &notebook, "Title", "", "not a position"),
        note_change(&new_id(), &new_id(), "Orphan", "", "80"),
    ];

    for bad in invalid {
        let response = app.push(&token, &[first.clone(), bad]).await;

        assert_problem(response, 400).await;
        assert_eq!(count(&app, "notebooks").await, 0);
        assert_eq!(counter(&app).await, 0);
    }
}

#[tokio::test]
async fn push_needs_a_device_that_is_not_revoked() {
    let app = TestApp::start().await;
    let first = app.login("PC").await;
    let second = app.login("Laptop").await;
    let changes = [notebook_change(&new_id(), "Inbox", "80")];

    let anonymous = app
        .client
        .post(app.url("/v1/sync/push"))
        .json(&serde_json::json!({ "changes": changes }))
        .send()
        .await
        .unwrap();
    assert_problem(anonymous, 401).await;

    let revoked = app
        .delete(
            &format!("/v1/devices/{}", second.device_id),
            &first.access_token,
        )
        .await;
    assert_eq!(revoked.status().as_u16(), 204);
    assert_problem(app.push(&second.access_token, &changes).await, 401).await;
    assert_eq!(app.push(&first.access_token, &changes).await.status(), 200);
}

/// Two devices, a notebook and a note at revision 2, as both of them last saw it.
struct Pair {
    app: TestApp,
    a: String,
    b: String,
    notebook: String,
    note: String,
}

async fn pair() -> Pair {
    let app = TestApp::start().await;
    let a = app.login("PC").await.access_token;
    let b = app.login("Laptop").await.access_token;
    let (notebook, note) = (new_id(), new_id());
    let created = app
        .push(
            &a,
            &[
                notebook_change(&notebook, "Inbox", "80"),
                note_change(&note, &notebook, "Original", "Body", "80"),
            ],
        )
        .await;
    assert_eq!(created.status().as_u16(), 200);
    Pair {
        app,
        a,
        b,
        notebook,
        note,
    }
}

impl Pair {
    async fn edit(&self, token: &str, base_rev: i64, groups: Value) -> Value {
        let change = edit_change("note", &self.note, base_rev, groups);
        let response = self.app.push(token, &[change]).await;
        assert_eq!(response.status().as_u16(), 200);
        let body: Value = response.json().await.unwrap();
        body["results"][0].clone()
    }

    async fn note_row(&self, id: &str) -> (String, String, String, Option<String>) {
        sqlx::query_as("SELECT title, body, position, deleted_at FROM notes WHERE id = ?")
            .bind(id)
            .fetch_one(&self.app.db.pool)
            .await
            .unwrap()
    }
}

fn content(title: &str, body: &str) -> Value {
    json!([{ "group": "content", "title": title, "body": body }])
}

#[tokio::test]
async fn concurrent_text_edits_create_a_copy_after_the_original() {
    let p = pair().await;
    let sibling = new_id();
    let pushed = p
        .app
        .push(
            &p.a,
            &[note_change(&sibling, &p.notebook, "Next", "", "8080")],
        )
        .await;
    assert_eq!(pushed.status().as_u16(), 200);

    let first = p.edit(&p.a, 2, content("From PC", "A")).await;
    assert_eq!(first["outcome"], "applied");
    let second = p.edit(&p.b, 2, content("From laptop", "B")).await;

    assert_eq!(second["outcome"], "conflict_copy");
    let original = p.note_row(&p.note).await;
    assert_eq!((original.0.as_str(), original.1.as_str()), ("From PC", "A"));
    let copy: (String, String, String, String) = sqlx::query_as(
        "SELECT title, body, position, notebook_id FROM notes WHERE title LIKE 'From laptop%'",
    )
    .fetch_one(&p.app.db.pool)
    .await
    .unwrap();
    assert!(
        copy.0.starts_with("From laptop (conflicto, Laptop, "),
        "{}",
        copy.0
    );
    assert_eq!(copy.1, "B");
    assert_eq!(copy.3, p.notebook);
    let next = p.note_row(&sibling).await.2;
    assert!(
        original.2 < copy.2 && copy.2 < next,
        "{} {} {}",
        original.2,
        copy.2,
        next
    );
    let copy_rev: i64 = sqlx::query_scalar("SELECT rev FROM notes WHERE title LIKE 'From laptop%'")
        .fetch_one(&p.app.db.pool)
        .await
        .unwrap();
    assert_eq!(second["rev"], copy_rev);
}

#[tokio::test]
async fn moved_and_edited_both_apply() {
    let p = pair().await;
    let moved = json!([{ "group": "placement", "notebook_id": p.notebook, "position": "8080" }]);

    let edited = p.edit(&p.a, 2, content("Edited", "A")).await;
    let result = p.edit(&p.b, 2, moved).await;

    assert_eq!(edited["outcome"], "applied");
    assert_eq!(result["outcome"], "applied");
    let row = p.note_row(&p.note).await;
    assert_eq!((row.0.as_str(), row.2.as_str()), ("Edited", "8080"));
}

#[tokio::test]
async fn the_last_movement_to_arrive_wins() {
    let p = pair().await;
    let to = |position: &str| json!([{ "group": "placement", "notebook_id": p.notebook, "position": position }]);

    p.edit(&p.a, 2, to("8080")).await;
    let result = p.edit(&p.b, 2, to("808080")).await;

    assert_eq!(result["outcome"], "merged");
    assert_eq!(p.note_row(&p.note).await.2, "808080");
}

#[tokio::test]
async fn a_stale_change_from_the_same_device_is_applied() {
    let p = pair().await;

    p.edit(&p.a, 2, content("First", "")).await;
    let result = p.edit(&p.a, 2, content("Second", "")).await;

    assert_eq!(result["outcome"], "applied");
    assert_eq!(p.note_row(&p.note).await.0, "Second");
}

#[tokio::test]
async fn editing_a_deleted_note_restores_it() {
    let p = pair().await;
    let delete = json!([{ "group": "lifecycle", "deleted_at": "2026-12-06T11:00:00Z" }]);

    p.edit(&p.a, 2, delete).await;
    assert!(p.note_row(&p.note).await.3.is_some());
    let result = p.edit(&p.b, 2, content("Still alive", "B")).await;

    assert_eq!(result["outcome"], "applied");
    let row = p.note_row(&p.note).await;
    assert_eq!(row.0, "Still alive");
    assert_eq!(row.3, None);
}

#[tokio::test]
async fn a_delete_loses_to_an_edit_it_did_not_see() {
    let p = pair().await;
    let delete = json!([{ "group": "lifecycle", "deleted_at": "2026-12-06T11:00:00Z" }]);

    p.edit(&p.a, 2, content("Edited", "A")).await;
    let result = p.edit(&p.b, 2, delete).await;

    assert_eq!(result["outcome"], "merged");
    assert_eq!(p.note_row(&p.note).await.3, None);
}

#[tokio::test]
async fn adding_to_a_deleted_notebook_restores_it() {
    let app = TestApp::start().await;
    let a = app.login("PC").await.access_token;
    let b = app.login("Laptop").await.access_token;
    let notebook = new_id();
    app.push(&a, &[notebook_change(&notebook, "Trip", "80")])
        .await;
    let delete = json!([{ "group": "lifecycle", "deleted_at": "2026-12-06T11:00:00Z" }]);
    let deleted = app
        .push(&a, &[edit_change("notebook", &notebook, 1, delete)])
        .await;
    assert_eq!(deleted.status().as_u16(), 200);

    let added = app
        .push(&b, &[note_change(&new_id(), &notebook, "Late", "", "80")])
        .await;

    assert_eq!(added.status().as_u16(), 200);
    let state: (Option<String>, i64) =
        sqlx::query_as("SELECT deleted_at, rev FROM notebooks WHERE id = ?")
            .bind(&notebook)
            .fetch_one(&app.db.pool)
            .await
            .unwrap();
    assert_eq!(state.0, None);
    assert!(state.1 > 2);
}

#[tokio::test]
async fn editing_a_row_that_does_not_exist_is_a_404() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let change = edit_change("note", &new_id(), 1, content("Ghost", ""));

    assert_problem(app.push(&token, &[change]).await, 404).await;
    assert_eq!(counter(&app).await, 0);
}

#[tokio::test]
async fn notebooks_take_edits_by_group() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    app.push(&token, &[notebook_change(&notebook, "Old", "80")])
        .await;
    let groups = json!([
        { "group": "name", "name": "New" },
        { "group": "color", "color": "#AABBCC" },
    ]);

    let response = app
        .push(&token, &[edit_change("notebook", &notebook, 1, groups)])
        .await;

    assert_eq!(response.status().as_u16(), 200);
    let row: (String, Option<String>, String) =
        sqlx::query_as("SELECT name, color, position FROM notebooks WHERE id = ?")
            .bind(&notebook)
            .fetch_one(&app.db.pool)
            .await
            .unwrap();
    assert_eq!(
        row,
        (
            "New".to_owned(),
            Some("#AABBCC".to_owned()),
            "80".to_owned()
        )
    );
}
