mod common;

use common::TestStore;
use eninotes_core::{
    board::Board,
    note::{MAX_BODY_BYTES, MAX_TITLE_CHARS},
};
use eninotes_desktop::store::Error;

#[test]
fn first_run_creates_inbox_once() {
    let mut test = TestStore::new();
    let notebooks = test.store.notebooks().unwrap();
    assert_eq!(notebooks.len(), 1);
    assert_eq!(notebooks[0].name, "Entrada");
    assert!(notebooks[0].is_default);

    test.reopen();
    assert_eq!(test.store.notebooks().unwrap(), notebooks);
}

#[test]
fn uses_wal() {
    let test = TestStore::new();
    assert_eq!(test.store.journal_mode().unwrap(), "wal");
}

#[test]
fn notes_survive_reopen() {
    let mut test = TestStore::new();
    let inbox = test.inbox();
    let first = test.note(inbox, "primera", "# Hola");
    let second = test.note(inbox, "segunda", "texto");
    let mut board = Board::new(test.store.notes(inbox).unwrap());
    // The newest note starts at the top (FR-NT-01).
    assert_eq!(board.notes()[0].id, second);

    let changed = board.move_note(first, 0);
    test.store.save_positions(&board, &changed).unwrap();
    test.reopen();

    let notes = test.store.notes(inbox).unwrap();
    assert_eq!(notes, board.notes());
    assert_eq!(notes[0].title, "primera");
    assert_eq!(notes[0].body, "# Hola");
}

#[test]
fn move_updates_only_one_row() {
    let test = TestStore::new();
    let inbox = test.inbox();
    for title in ["a", "b", "c", "d"] {
        test.note(inbox, title, "");
    }
    let before = test.store.notes(inbox).unwrap();
    let mut board = Board::new(before.clone());
    let moved = before[3].id;

    let changed = board.move_note(moved, 1);
    assert_eq!(changed, [moved]);
    test.store.save_positions(&board, &changed).unwrap();

    let after = test.store.notes(inbox).unwrap();
    assert_eq!(after[1].id, moved);
    for old in before.iter().filter(|n| n.id != moved) {
        assert!(after.contains(old), "{} was modified", old.title);
    }
}

#[test]
fn create_note_with_writes_text_once_or_not_at_all() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "antes", "");

    let created = test
        .store
        .create_note_with(inbox, "nueva", "texto")
        .unwrap();
    let notes = test.store.notes(inbox).unwrap();
    assert_eq!(notes[0], created);
    assert_eq!(notes[0].title, "nueva");
    assert_eq!(notes[0].body, "texto");

    let long = "a".repeat(MAX_TITLE_CHARS + 1);
    assert!(matches!(
        test.store.create_note_with(inbox, &long, ""),
        Err(Error::TitleTooLong)
    ));
    let large = "a".repeat(MAX_BODY_BYTES + 1);
    assert!(matches!(
        test.store.create_note_with(inbox, "", &large),
        Err(Error::BodyTooLarge)
    ));
    assert_eq!(test.store.notes(inbox).unwrap(), notes);
}
