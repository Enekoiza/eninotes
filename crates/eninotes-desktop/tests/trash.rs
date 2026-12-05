mod common;

use common::TestStore;
use jiff::SignedDuration;
use uuid::Uuid;

const DAY: SignedDuration = SignedDuration::from_hours(24);
const MINUTE: SignedDuration = SignedDuration::from_mins(1);

fn trashed_notes(test: &TestStore) -> Vec<Uuid> {
    let trash = test.store.trash().unwrap();
    trash.notes.into_iter().map(|t| t.note.id).collect()
}

#[test]
fn delete_is_soft() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let id = test.note(inbox, "a", "texto");

    test.store.delete_note(id).unwrap();
    assert!(test.store.notes(inbox).unwrap().is_empty());
    assert_eq!(trashed_notes(&test), [id]);

    test.store.restore_note(id).unwrap();
    assert_eq!(test.store.notes(inbox).unwrap()[0].body, "texto");
    assert!(trashed_notes(&test).is_empty());
}

#[test]
fn notebook_restores_with_its_notes() {
    let test = TestStore::new();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    let earlier = test.note(work, "borrada antes", "");
    test.note(work, "a", "");
    test.note(work, "b", "");
    test.store.delete_note(earlier).unwrap();
    test.clock.advance(MINUTE);
    test.store.delete_notebook(work).unwrap();

    // The notebook is one entry; only the note deleted on its own is listed.
    let trash = test.store.trash().unwrap();
    assert_eq!(trash.notebooks.len(), 1);
    assert_eq!(trash.notebooks[0].note_count, 2);
    assert_eq!(trashed_notes(&test), [earlier]);

    test.store.restore_notebook(work).unwrap();
    assert_eq!(test.store.notes(work).unwrap().len(), 2);
    assert_eq!(trashed_notes(&test), [earlier]);
    assert!(test.store.trash().unwrap().notebooks.is_empty());
}

#[test]
fn restoring_note_restores_notebook() {
    let test = TestStore::new();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    let earlier = test.note(work, "borrada antes", "");
    let other = test.note(work, "otra", "");
    test.store.delete_note(earlier).unwrap();
    test.clock.advance(MINUTE);
    test.store.delete_notebook(work).unwrap();

    test.store.restore_note(earlier).unwrap();

    assert_eq!(test.store.notebooks().unwrap().len(), 2);
    assert_eq!(test.store.notes(work).unwrap()[0].id, earlier);
    assert_eq!(trashed_notes(&test), [other]);
}

#[test]
fn purges_after_30_days() {
    let mut test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(work, "dentro", "");
    let id = test.note(inbox, "a", "");
    test.store.delete_note(id).unwrap();
    test.store.delete_notebook(work).unwrap();

    test.clock.advance(DAY * 29);
    test.store.purge_expired().unwrap();
    assert_eq!(trashed_notes(&test), [id]);
    assert_eq!(test.store.trash().unwrap().notebooks.len(), 1);

    test.clock.advance(DAY);
    // Starting the app purges too.
    test.reopen();
    let trash = test.store.trash().unwrap();
    assert!(trash.notes.is_empty() && trash.notebooks.is_empty());
}

#[test]
fn empty_trash_removes_all() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(work, "dentro", "");
    let keep = test.note(inbox, "se queda", "");
    let gone = test.note(inbox, "fuera", "");
    test.store.delete_note(gone).unwrap();
    test.store.delete_notebook(work).unwrap();

    test.store.empty_trash().unwrap();

    let trash = test.store.trash().unwrap();
    assert!(trash.notes.is_empty() && trash.notebooks.is_empty());
    assert_eq!(test.store.notes(inbox).unwrap()[0].id, keep);
    assert!(test.store.restore_note(gone).is_err());
}
