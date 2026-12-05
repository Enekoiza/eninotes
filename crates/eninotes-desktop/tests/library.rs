mod common;

use common::TestStore;
use eninotes_desktop::store::Error;

fn names(test: &TestStore) -> Vec<String> {
    let notebooks = test.store.notebooks().unwrap();
    notebooks.into_iter().map(|n| n.name).collect()
}

#[test]
fn creates_and_renames_notebook() {
    let test = TestStore::new();
    let id = test.store.create_notebook("  Trabajo ").unwrap().id;
    assert_eq!(names(&test), ["Entrada", "Trabajo"]);

    test.store.rename_notebook(id, "Casa").unwrap();
    test.store
        .set_notebook_color(id, Some("#3B82F6"))
        .unwrap();
    let notebook = test.store.notebooks().unwrap().remove(1);
    assert_eq!(notebook.name, "Casa");
    assert_eq!(notebook.color.as_deref(), Some("#3B82F6"));

    assert!(matches!(
        test.store.create_notebook("  "),
        Err(Error::InvalidName)
    ));
    assert!(matches!(
        test.store.rename_notebook(id, &"a".repeat(101)),
        Err(Error::InvalidName)
    ));
}

#[test]
fn inbox_cannot_be_deleted() {
    let test = TestStore::new();
    assert!(matches!(
        test.store.delete_notebook(test.inbox()),
        Err(Error::InboxIsPermanent)
    ));
    assert_eq!(names(&test), ["Entrada"]);
}

#[test]
fn notebook_order_persists() {
    let mut test = TestStore::new();
    test.store.create_notebook("a").unwrap();
    let b = test.store.create_notebook("b").unwrap().id;

    test.store.move_notebook(b, 0).unwrap();
    test.reopen();
    assert_eq!(names(&test), ["b", "Entrada", "a"]);

    test.store.move_notebook(b, 3).unwrap();
    assert_eq!(names(&test), ["Entrada", "a", "b"]);
}

#[test]
fn counts_live_notes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(inbox, "a", "");
    test.note(inbox, "b", "");
    test.note(work, "c", "");
    test.store.delete_notebook(work).unwrap();

    let counts = test.store.note_counts().unwrap();
    assert_eq!(counts.get(&inbox), Some(&2));
    assert_eq!(counts.get(&work), None);
}

#[test]
fn moves_note_to_top_of_other_notebook() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(work, "ya estaba", "");
    let moved = test.note(inbox, "viajera", "");

    test.store.move_note_to_notebook(moved, work).unwrap();

    assert!(test.store.notes(inbox).unwrap().is_empty());
    let notes = test.store.notes(work).unwrap();
    assert_eq!(notes[0].id, moved);
    assert_eq!(notes.len(), 2);
}
