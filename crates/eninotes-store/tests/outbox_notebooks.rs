//! Notebook edits and the trash join the outbox the same way (SRS 6.1).

mod common;

use common::TestStore;
use eninotes_proto::{Change, Entity, Group};
use uuid::Uuid;

fn settle_all(test: &TestStore) {
    test.settle_all();
}

fn pending_for(test: &TestStore, id: Uuid) -> Change {
    let found: Vec<_> = test
        .store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .filter(|c| c.id == id.to_string())
        .collect();
    assert_eq!(found.len(), 1);
    found.into_iter().next().unwrap()
}

#[test]
fn a_new_notebook_is_queued_whole() {
    let test = TestStore::new();
    let book = test.store.create_notebook("viajes").unwrap();
    let change = pending_for(&test, book.id);
    assert_eq!(change.entity, Entity::Notebook);
    assert_eq!(change.base_rev, None);
    assert!(!change.is_default);
    assert_eq!(
        change.groups,
        [
            Group::Name {
                name: "viajes".into()
            },
            Group::Position {
                position: book.position.to_string()
            },
            Group::Color { color: None },
        ]
    );
}

#[test]
fn renaming_colouring_and_moving_a_notebook_queue_their_groups() {
    let test = TestStore::new();
    let first = test.store.create_notebook("a").unwrap();
    test.store.create_notebook("b").unwrap();
    settle_all(&test);

    test.store.rename_notebook(first.id, "z").unwrap();
    assert_eq!(
        pending_for(&test, first.id).groups,
        [Group::Name { name: "z".into() }]
    );
    settle_all(&test);

    test.store
        .set_notebook_color(first.id, Some("red"))
        .unwrap();
    assert_eq!(
        pending_for(&test, first.id).groups,
        [Group::Color {
            color: Some("red".into())
        }]
    );
    settle_all(&test);

    test.store.move_notebook(first.id, 3).unwrap();
    let change = pending_for(&test, first.id);
    assert_eq!(change.base_rev, Some(1));
    assert!(matches!(change.groups[..], [Group::Position { .. }]));
}

#[test]
fn deleting_a_notebook_queues_it_and_each_of_its_notes() {
    let test = TestStore::new();
    let book = test.store.create_notebook("viajes").unwrap();
    let note = test.store.create_note(book.id).unwrap();
    settle_all(&test);

    test.store.delete_notebook(book.id).unwrap();
    for id in [book.id, note.id] {
        let change = pending_for(&test, id);
        assert!(matches!(
            &change.groups[..],
            [Group::Lifecycle {
                deleted_at: Some(_)
            }]
        ));
    }

    settle_all(&test);
    test.store.restore_notebook(book.id).unwrap();
    for id in [book.id, note.id] {
        assert_eq!(
            pending_for(&test, id).groups,
            [Group::Lifecycle { deleted_at: None }]
        );
    }
}

#[test]
fn emptying_the_trash_queues_nothing() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    settle_all(&test);
    test.store.delete_note(note.id).unwrap();
    settle_all(&test);
    test.store.empty_trash().unwrap();
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn a_notebook_goes_before_a_note_that_was_queued_earlier_and_moved_into_it() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    test.store.update_note(note.id, "antes", "").unwrap();
    let book = test.store.create_notebook("después").unwrap();
    test.store.move_note_to_notebook(note.id, book.id).unwrap();
    let ids: Vec<_> = test
        .store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, [book.id.to_string(), note.id.to_string()]);
}
