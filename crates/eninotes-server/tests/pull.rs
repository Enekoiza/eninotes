//! Fetching changes (SRS 6.3).

mod common;

use common::{TestApp, edit_change, new_id, note_change, notebook_change};
use serde_json::{Value, json};

async fn seeded(notes: usize) -> (TestApp, String, String) {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let mut changes = vec![notebook_change(&notebook, "Inbox", "80")];
    for n in 0..notes {
        let position = format!("{}80", "80".repeat(n + 1));
        changes.push(note_change(
            &new_id(),
            &notebook,
            &format!("Note {n}"),
            "",
            &position,
        ));
    }
    let pushed = app.push(&token, &changes).await;
    assert_eq!(pushed.status().as_u16(), 200);
    (app, token, notebook)
}

async fn pulled(app: &TestApp, token: &str, query: &str) -> Value {
    let response = app.pull(token, query).await;
    assert_eq!(response.status().as_u16(), 200);
    response.json().await.unwrap()
}

fn revs(page: &Value, list: &str) -> Vec<i64> {
    page[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["rev"].as_i64().unwrap())
        .collect()
}

fn ids(page: &Value) -> Vec<String> {
    ["notebooks", "notes"]
        .iter()
        .flat_map(|list| page[*list].as_array().unwrap())
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn returns_changes_after_since_in_revision_order() {
    let (app, token, _) = seeded(3).await;

    let all = pulled(&app, &token, "since=0").await;
    assert_eq!(revs(&all, "notebooks"), [1]);
    assert_eq!(revs(&all, "notes"), [2, 3, 4]);
    assert_eq!(all["next_since"], 4);
    assert_eq!(all["has_more"], false);

    let later = pulled(&app, &token, "since=2").await;
    assert_eq!(revs(&later, "notebooks"), Vec::<i64>::new());
    assert_eq!(revs(&later, "notes"), [3, 4]);
    assert_eq!(later["notes"][0]["title"], "Note 1");

    let nothing = pulled(&app, &token, "since=4").await;
    assert_eq!(ids(&nothing).len(), 0);
    assert_eq!(nothing["next_since"], 4);
    assert_eq!(nothing["has_more"], false);
}

#[tokio::test]
async fn an_edit_moves_a_row_to_the_end_of_the_order() {
    let (app, token, _) = seeded(2).await;
    let first = pulled(&app, &token, "since=0").await;
    let note = first["notes"][0]["id"].as_str().unwrap();
    let groups = json!([{ "group": "content", "title": "Edited", "body": "" }]);
    let edit = edit_change("note", note, 2, groups);
    assert_eq!(app.push(&token, &[edit]).await.status().as_u16(), 200);

    let page = pulled(&app, &token, "since=3").await;

    assert_eq!(revs(&page, "notes"), [4]);
    assert_eq!(page["notes"][0]["title"], "Edited");
}

#[tokio::test]
async fn pages_with_next_since_and_has_more() {
    let (app, token, _) = seeded(4).await;
    let mut seen = Vec::new();
    let mut since = 0;
    let mut pages = Vec::new();

    loop {
        let page = pulled(&app, &token, &format!("since={since}&limit=2")).await;
        let count = ids(&page).len();
        assert!(count <= 2);
        seen.extend(ids(&page));
        pages.push((count, page["has_more"].as_bool().unwrap()));
        since = page["next_since"].as_i64().unwrap();
        if !page["has_more"].as_bool().unwrap() {
            break;
        }
    }

    assert_eq!(pages, [(2, true), (2, true), (1, false)]);
    assert_eq!(since, 5);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 5);
}

#[tokio::test]
async fn includes_tombstones() {
    let (app, token, _) = seeded(1).await;
    let first = pulled(&app, &token, "since=0").await;
    let note = first["notes"][0]["id"].as_str().unwrap();
    let delete = json!([{ "group": "lifecycle", "deleted_at": "2026-12-06T11:00:00Z" }]);
    let pushed = app
        .push(&token, &[edit_change("note", note, 2, delete)])
        .await;
    assert_eq!(pushed.status().as_u16(), 200);

    let page = pulled(&app, &token, "since=2").await;

    assert_eq!(page["notes"].as_array().unwrap().len(), 1);
    assert_eq!(page["notes"][0]["deleted_at"], "2026-12-06T11:00:00.000Z");
    assert_eq!(page["notes"][0]["title"], "Note 0");
}

#[tokio::test]
async fn a_bad_limit_is_a_400_and_a_large_one_is_capped() {
    let (app, token, _) = seeded(1).await;

    for query in ["since=0&limit=0", "since=-1", "since=x"] {
        let response = app.pull(&token, query).await;
        assert_eq!(response.status().as_u16(), 400, "{query}");
        assert_eq!(
            response.headers()["content-type"],
            "application/problem+json"
        );
    }
    let page = pulled(&app, &token, "since=0&limit=100000").await;
    assert_eq!(ids(&page).len(), 2);
}

#[tokio::test]
async fn pull_needs_a_device_that_is_not_revoked() {
    let app = TestApp::start().await;
    let first = app.login("PC").await;
    let second = app.login("Laptop").await;

    let anonymous = app.get("/v1/sync/pull?since=0", None).await;
    assert_eq!(anonymous.status().as_u16(), 401);
    let revoked = app
        .delete(
            &format!("/v1/devices/{}", second.device_id),
            &first.access_token,
        )
        .await;
    assert_eq!(revoked.status().as_u16(), 204);
    assert_eq!(
        app.pull(&second.access_token, "since=0")
            .await
            .status()
            .as_u16(),
        401
    );
    assert_eq!(
        app.pull(&first.access_token, "since=0")
            .await
            .status()
            .as_u16(),
        200
    );
}

#[tokio::test]
async fn pages_are_cut_by_size_as_well_as_by_count() {
    const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let notebook = new_id();
    let first = app
        .push(&token, &[notebook_change(&notebook, "Inbox", "80")])
        .await;
    assert_eq!(first.status().as_u16(), 200);
    let body = "a".repeat(1_000_000);
    for batch in 0..3 {
        let changes: Vec<Value> = (0..3)
            .map(|n| {
                let position = format!("{}80", "80".repeat(batch * 3 + n + 1));
                note_change(&new_id(), &notebook, "Big", &body, &position)
            })
            .collect();
        let pushed = app.push(&token, &changes).await;
        assert_eq!(pushed.status().as_u16(), 200);
    }
    let second = app
        .push(&token, &[notebook_change(&new_id(), "Second", "8080")])
        .await;
    assert_eq!(second.status().as_u16(), 200);

    let mut seen = Vec::new();
    let mut pages = Vec::new();
    let mut since = 0;
    loop {
        let page = pulled(&app, &token, &format!("since={since}")).await;
        let next_since = page["next_since"].as_i64().unwrap();
        let rows = ids(&page).len();
        assert!(rows > 0, "an empty page");
        for list in ["notebooks", "notes"] {
            for rev in revs(&page, list) {
                assert!(
                    rev > since && rev <= next_since,
                    "{rev} not in {since}..{next_since}"
                );
            }
        }
        let bytes: usize = page["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|note| note["body"].as_str().unwrap().len())
            .sum();
        assert!(bytes <= MAX_PAGE_BYTES, "{bytes} bytes in one page");
        seen.extend(ids(&page));
        let has_more = page["has_more"].as_bool().unwrap();
        pages.push(has_more);
        since = next_since;
        if !has_more {
            break;
        }
    }

    assert!(pages.len() > 1);
    assert!(pages[0]);
    assert_eq!(seen.len(), 11);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 11);
    assert_eq!(since, 11);
}

#[tokio::test]
async fn notes_keep_the_size_of_their_text() {
    let app = TestApp::start().await;
    let token = app.login("PC").await.access_token;
    let (notebook, note) = (new_id(), new_id());
    let pushed = app
        .push(
            &token,
            &[
                notebook_change(&notebook, "Inbox", "80"),
                note_change(&note, &notebook, "Título", "é\n\"x", "80"),
            ],
        )
        .await;
    assert_eq!(pushed.status().as_u16(), 200);
    let size = || async {
        sqlx::query_scalar::<_, i64>("SELECT text_bytes FROM notes WHERE id = ?")
            .bind(&note)
            .fetch_one(&app.db.pool)
            .await
            .unwrap()
    };

    assert_eq!(size().await, 12);

    let content = json!([{ "group": "content", "title": "T", "body": "ñññ" }]);
    let edited = app
        .push(&token, &[edit_change("note", &note, 2, content)])
        .await;
    assert_eq!(edited.status().as_u16(), 200);
    assert_eq!(size().await, 7);
}

#[tokio::test]
async fn pull_reports_the_origin_and_a_desktop_edit_keeps_it() {
    let app = TestApp::start().await;
    let seeded = app.seed().await;
    let note = serde_json::json!({ "body": "de claude" });
    let created: serde_json::Value = app
        .mcp_post(&seeded.key, "/v1/notes", &note)
        .await
        .json()
        .await
        .unwrap();
    let find = async |id: &str| -> serde_json::Value {
        let page: serde_json::Value = app
            .pull(&seeded.token, "since=0")
            .await
            .json()
            .await
            .unwrap();
        let notes = page["notes"].as_array().unwrap();
        notes.iter().find(|n| n["id"] == id).unwrap().clone()
    };
    let id = created["id"].as_str().unwrap();
    let before = find(id).await;
    assert_eq!(before["origin"], "mcp");
    assert_eq!(find(&seeded.shopping).await["origin"], "desktop");

    let edit = common::edit_change(
        "note",
        id,
        before["rev"].as_i64().unwrap(),
        serde_json::json!([{ "group": "content", "title": "mía", "body": "texto" }]),
    );
    assert_eq!(
        app.push(&seeded.token, &[edit]).await.status().as_u16(),
        200
    );

    let after = find(id).await;
    assert_eq!(after["body"], "texto");
    assert_eq!(after["origin"], "mcp");
}
