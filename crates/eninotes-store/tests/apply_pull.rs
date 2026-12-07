//! Applying a page the server sent (SRS 6.3, 6.5).

mod common;

use common::TestStore;
use eninotes_proto::{NoteRow, NotebookRow, PullResponse};
use uuid::Uuid;

const WHEN: &str = "2026-12-05T11:00:00.000Z";

fn notebook(id: Uuid, name: &str, rev: i64) -> NotebookRow {
    NotebookRow {
        id: id.to_string(),
        name: name.into(),
        position: "80".into(),
        color: None,
        is_default: false,
        created_at: WHEN.into(),
        updated_at: WHEN.into(),
        deleted_at: None,
        rev,
    }
}

fn note(id: Uuid, notebook: Uuid, title: &str, rev: i64) -> NoteRow {
    NoteRow {
        id: id.to_string(),
        notebook_id: notebook.to_string(),
        title: title.into(),
        body: format!("cuerpo de {title}"),
        position: "80".into(),
        pinned: false,
        origin: "desktop".into(),
        created_at: WHEN.into(),
        updated_at: WHEN.into(),
        deleted_at: None,
        rev,
    }
}

fn page(notebooks: Vec<NotebookRow>, notes: Vec<NoteRow>, next_since: i64) -> PullResponse {
    PullResponse {
        notebooks,
        notes,
        next_since,
        has_more: false,
    }
}

/// A database that has already synced once: the Inbox is on the server.
fn synced() -> (TestStore, Uuid) {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.settle_all();
    (test, inbox)
}

#[test]
fn new_rows_are_stored_with_their_revision_and_queue_nothing() {
    let (test, _) = synced();
    let book = Uuid::now_v7();
    let id = Uuid::now_v7();
    test.store
        .apply_pull(&page(
            vec![notebook(book, "viajes", 5)],
            vec![note(id, book, "hola", 6)],
            6,
        ))
        .unwrap();
    let notes = test.store.notes(book).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].title, "hola");
    assert_eq!(notes[0].body, "cuerpo de hola");
    assert_eq!(test.store.note_rev(id).unwrap(), Some(6));
    assert!(test.store.notebooks().unwrap().iter().any(|n| n.id == book));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn the_position_reached_is_remembered() {
    let (test, _) = synced();
    test.store.apply_pull(&page(vec![], vec![], 9)).unwrap();
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("9")
    );
}

#[test]
fn a_known_row_is_updated_in_place() {
    let (test, inbox) = synced();
    let local = test.store.create_note(inbox).unwrap();
    test.settle_all();
    let mut row = note(local.id, inbox, "del servidor", 8);
    row.pinned = true;
    test.store.apply_pull(&page(vec![], vec![row], 8)).unwrap();
    let notes = test.store.notes(inbox).unwrap();
    assert_eq!(notes[0].title, "del servidor");
    assert!(notes[0].pinned);
    assert_eq!(test.store.note_rev(local.id).unwrap(), Some(8));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn a_group_with_a_pending_change_is_kept_and_the_others_are_applied() {
    let (test, inbox) = synced();
    let local = test.store.create_note(inbox).unwrap();
    test.settle_all();
    test.store.update_note(local.id, "mío", "mi texto").unwrap();

    let mut row = note(local.id, inbox, "suyo", 9);
    row.pinned = true;
    test.store.apply_pull(&page(vec![], vec![row], 9)).unwrap();

    let notes = test.store.notes(inbox).unwrap();
    assert_eq!(notes[0].title, "mío");
    assert_eq!(notes[0].body, "mi texto");
    assert!(notes[0].pinned, "the flags group had nothing pending");
    // It is resent, still from the revision the edit began at.
    let pending = test.store.pending_changes(200).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].base_rev, Some(1));
}

#[test]
fn a_tombstone_sends_the_note_to_the_trash() {
    let (test, inbox) = synced();
    let local = test.store.create_note(inbox).unwrap();
    test.settle_all();
    let mut row = note(local.id, inbox, "adiós", 10);
    row.deleted_at = Some("2026-12-05T12:00:00.000Z".into());
    test.store.apply_pull(&page(vec![], vec![row], 10)).unwrap();
    assert!(test.store.notes(inbox).unwrap().is_empty());
    assert_eq!(test.store.trash().unwrap().notes.len(), 1);
}

#[test]
fn a_note_that_arrives_before_its_notebook_still_fits() {
    let (test, _) = synced();
    let book = Uuid::now_v7();
    let id = Uuid::now_v7();
    test.store
        .apply_pull(&page(vec![], vec![note(id, book, "huérfana", 4)], 4))
        .unwrap();
    // The notebook arrives on a later page and takes its place.
    test.store
        .apply_pull(&page(vec![notebook(book, "viajes", 5)], vec![], 5))
        .unwrap();
    let books = test.store.notebooks().unwrap();
    assert_eq!(books.iter().filter(|n| n.name == "viajes").count(), 1);
    assert_eq!(test.store.notes(book).unwrap().len(), 1);
}

#[test]
fn a_new_device_adopts_the_inbox_of_the_server() {
    // Never synced: its own Inbox is still waiting to be sent.
    let test = TestStore::new();
    let local = test.inbox();
    let jotted = test.store.create_note(local).unwrap();

    let server_inbox = Uuid::now_v7();
    let mut inbox = notebook(server_inbox, "Entrada", 1);
    inbox.is_default = true;
    test.store
        .apply_pull(&page(vec![inbox], vec![], 1))
        .unwrap();

    let books = test.store.notebooks().unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, server_inbox);
    assert!(books[0].is_default);
    assert_eq!(test.store.notes(server_inbox).unwrap()[0].id, jotted.id);
    // Its Inbox is not sent; the note that moved in is still new.
    let pending = test.store.pending_changes(200).unwrap();
    assert!(pending.iter().all(|c| c.id != local.to_string()));
    let note = pending
        .iter()
        .find(|c| c.id == jotted.id.to_string())
        .unwrap();
    assert_eq!(note.base_rev, None);
    assert!(matches!(
        &note.groups[1],
        eninotes_proto::Group::Placement { notebook_id, .. } if notebook_id == &server_inbox.to_string()
    ));
}

#[test]
fn a_pulled_note_keeps_its_origin() {
    let (test, inbox) = synced();
    let created = Uuid::now_v7();
    let mine = test.store.create_note(inbox).unwrap().id;
    test.settle_all();
    let from_mcp = |id: Uuid| {
        let notes = test.store.notes(inbox).unwrap();
        notes.iter().find(|n| n.id == id).unwrap().from_mcp
    };
    assert!(!from_mcp(mine));

    let mut new = note(created, inbox, "nueva", 5);
    new.origin = "mcp".into();
    let mut changed = note(mine, inbox, "cambiada", 6);
    changed.origin = "mcp".into();
    test.store
        .apply_pull(&page(vec![], vec![new, changed], 6))
        .unwrap();

    assert!(from_mcp(created));
    assert!(from_mcp(mine));
    // Editing it here does not take the mark away.
    test.store.update_note(created, "mía", "texto").unwrap();
    assert!(from_mcp(created));
}
