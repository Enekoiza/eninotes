//! What a sync needs to remember between runs (SRS 4.2, 6.2).

mod common;

use common::TestStore;
use eninotes_proto::Entity;
use eninotes_store::Settled;

fn rev_of_note(test: &TestStore, id: uuid::Uuid) -> Option<i64> {
    test.store.note_rev(id).unwrap()
}

#[test]
fn pending_changes_come_in_the_order_they_were_queued_and_respect_the_limit() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let a = test.store.create_note(inbox).unwrap();
    let b = test.store.create_note(inbox).unwrap();
    let ids: Vec<_> = test
        .store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, [inbox.to_string(), a.id.to_string(), b.id.to_string()]);
    assert_eq!(test.store.pending_changes(2).unwrap().len(), 2);
}

#[test]
fn settling_removes_the_change_and_records_the_revision() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    assert_eq!(rev_of_note(&test, note.id), None);
    let sent = test.store.pending_changes(200).unwrap();
    let mine = sent.iter().find(|c| c.id == note.id.to_string()).unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: mine.change_id.clone(),
            entity: Entity::Note,
            id: note.id.to_string(),
            rev: Some(7),
        }])
        .unwrap();
    assert_eq!(rev_of_note(&test, note.id), Some(7));
    assert!(
        test.store
            .pending_changes(200)
            .unwrap()
            .iter()
            .all(|c| c.id != note.id.to_string())
    );
}

#[test]
fn a_conflict_copy_settles_the_change_but_leaves_the_revision_alone() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    test.store.update_note(note.id, "mío", "").unwrap();
    let sent = test.store.pending_changes(200).unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: sent[0].change_id.clone(),
            entity: Entity::Note,
            id: note.id.to_string(),
            rev: None,
        }])
        .unwrap();
    assert_eq!(rev_of_note(&test, note.id), Some(1));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn an_edit_made_while_a_change_was_on_the_way_stays_queued_from_the_new_revision() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    test.store.update_note(note.id, "uno", "").unwrap();
    let sent = test.store.pending_changes(200).unwrap();
    // The user types again before the answer arrives.
    test.store.update_note(note.id, "dos", "").unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: sent[0].change_id.clone(),
            entity: Entity::Note,
            id: note.id.to_string(),
            rev: Some(5),
        }])
        .unwrap();
    let left = test.store.pending_changes(200).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].base_rev, Some(5));
    assert_ne!(left[0].change_id, sent[0].change_id);
}

#[test]
fn a_row_purged_before_it_was_sent_leaves_the_queue() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store.delete_note(note.id).unwrap();
    test.store.empty_trash().unwrap();
    assert!(
        test.store
            .pending_changes(200)
            .unwrap()
            .iter()
            .all(|c| c.id != note.id.to_string())
    );
}

#[test]
fn the_sync_state_is_remembered_across_reopening() {
    let test = TestStore::new();
    assert_eq!(test.store.sync_value("last_pulled_rev").unwrap(), None);
    test.store.set_sync_value("last_pulled_rev", "42").unwrap();
    test.store.set_sync_value("last_pulled_rev", "43").unwrap();
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("43")
    );
}
