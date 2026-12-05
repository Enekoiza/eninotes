mod common;

use common::TestStore;
use eninotes_desktop::store::Fragment;
use uuid::Uuid;

fn found(test: &TestStore, query: &str, notebook: Option<Uuid>) -> Vec<Uuid> {
    let hits = test.store.search(query, notebook).unwrap();
    hits.into_iter().map(|h| h.note_id).collect()
}

fn marked(fragments: &[Fragment]) -> Vec<&str> {
    let matched = fragments.iter().filter(|f| f.matched);
    matched.map(|f| f.text.as_str()).collect()
}

#[test]
fn finds_title_and_body() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let by_title = test.note(inbox, "Receta de canción", "");
    let by_body = test.note(inbox, "otra", "una CANCIÓN muy larga");
    test.note(inbox, "nada", "que ver");

    let mut hits = found(&test, "cancion", None);
    hits.sort();
    assert_eq!(hits, [by_title, by_body]);
    // The word being typed matches from its first letters.
    assert_eq!(found(&test, "rece", None), [by_title]);
    // Every word must be there.
    assert_eq!(found(&test, "larga canción", None), [by_body]);
}

#[test]
fn limits_to_notebook() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(inbox, "informe", "");
    let at_work = test.note(work, "informe", "");

    assert_eq!(found(&test, "informe", None).len(), 2);
    assert_eq!(found(&test, "informe", Some(work)), [at_work]);
    assert_eq!(
        test.store.search("informe", Some(work)).unwrap()[0].notebook_name,
        "Trabajo"
    );
}

#[test]
fn snippet_marks_term() {
    let test = TestStore::new();
    let body = format!("{} aguja {}", "paja ".repeat(50), "heno ".repeat(50));
    test.note(test.inbox(), "La aguja", &body);

    let hit = test.store.search("aguja", None).unwrap().remove(0);
    assert_eq!(marked(&hit.title), ["aguja"]);
    assert_eq!(marked(&hit.snippet), ["aguja"]);
    let snippet: String = hit.snippet.iter().map(|f| f.text.as_str()).collect();
    assert!(snippet.len() < 120, "{snippet}");
}

#[test]
fn index_follows_edits() {
    let test = TestStore::new();
    let id = test.note(test.inbox(), "", "antiguo");
    test.store.update_note(id, "", "moderno").unwrap();
    assert!(found(&test, "antiguo", None).is_empty());
    assert_eq!(found(&test, "moderno", None), [id]);

    test.store.delete_note(id).unwrap();
    assert!(found(&test, "moderno", None).is_empty());
    test.store.restore_note(id).unwrap();
    assert_eq!(found(&test, "moderno", None), [id]);

    test.store.delete_note(id).unwrap();
    test.store.empty_trash().unwrap();
    assert!(found(&test, "moderno", None).is_empty());
}

#[test]
fn special_characters_do_not_fail() {
    let test = TestStore::new();
    let id = test.note(test.inbox(), "", "C++ y (paréntesis) \"comillas\" AND");
    for query in [
        "",
        "   ",
        "\"",
        "*",
        "-",
        "a:b",
        "(",
        "NEAR(",
        "' OR 1=1 --",
    ] {
        test.store.search(query, None).expect(query);
    }
    assert_eq!(found(&test, "C++", None), [id]);
    assert_eq!(found(&test, "\"comillas\"", None), [id]);
    assert_eq!(found(&test, "AND", None), [id]);
}
