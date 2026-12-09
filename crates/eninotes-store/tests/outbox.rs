//! Every local edit leaves one pending change per row, listing the field
//! groups that moved (SRS 6.1, 6.2).

mod common;

use common::TestStore;
use eninotes_proto::{Change, Entity, Group};
use uuid::Uuid;

/// What the first sync would do with everything queued so far.
fn drain_inbox(test: &TestStore) {
    assert!(!test.store.pending_changes(200).unwrap().is_empty());
    test.settle_all();
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

fn pending_for(test: &TestStore, id: Uuid) -> Change {
    let mut found: Vec<_> = test
        .store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .filter(|c| c.id == id.to_string())
        .collect();
    assert_eq!(found.len(), 1, "one pending change per row");
    found.remove(0)
}

fn names(change: &Change) -> Vec<&'static str> {
    change
        .groups
        .iter()
        .map(|g| match g {
            Group::Content { .. } => "content",
            Group::Placement { .. } => "placement",
            Group::Position { .. } => "position",
            Group::Flags { .. } => "flags",
            Group::Name { .. } => "name",
            Group::Color { .. } => "color",
            Group::Lifecycle { .. } => "lifecycle",
        })
        .collect()
}

#[test]
fn the_first_inbox_is_queued_as_a_new_default_notebook() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let change = pending_for(&test, inbox);
    assert_eq!(change.entity, Entity::Notebook);
    assert_eq!(change.base_rev, None);
    assert!(change.is_default);
    assert_eq!(names(&change), ["name", "position", "color"]);
    assert!(change.created_at.is_some());
}

#[test]
fn a_new_note_is_queued_with_every_group_but_lifecycle() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(change.entity, Entity::Note);
    assert_eq!(change.base_rev, None);
    assert_eq!(names(&change), ["content", "placement", "flags"]);
    assert_eq!(
        change.groups[1],
        Group::Placement {
            notebook_id: inbox.to_string(),
            position: note.position.to_string()
        }
    );
}

#[test]
fn editing_a_new_note_keeps_one_change_with_the_latest_text() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store.update_note(note.id, "uno", "a").unwrap();
    test.store.update_note(note.id, "dos", "b").unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(change.base_rev, None);
    assert_eq!(
        change.groups[0],
        Group::Content {
            title: "dos".into(),
            body: "b".into()
        }
    );
}

#[test]
fn editing_the_text_of_a_synced_note_queues_content_with_its_base_rev() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    drain_inbox(&test);
    test.store.update_note(note.id, "título", "cuerpo").unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(change.base_rev, Some(1));
    assert_eq!(names(&change), ["content"]);
}

#[test]
fn two_edits_of_one_group_are_one_change_that_keeps_the_first_base_rev() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    drain_inbox(&test);
    test.store.update_note(note.id, "a", "").unwrap();
    test.store.update_note(note.id, "b", "").unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(change.base_rev, Some(1));
    assert_eq!(
        change.groups,
        [Group::Content {
            title: "b".into(),
            body: String::new()
        }]
    );
}

#[test]
fn moving_a_note_to_another_notebook_queues_placement() {
    let test = TestStore::new();
    let other = test.store.create_notebook("otra").unwrap();
    let note = test.store.create_note(test.inbox()).unwrap();
    drain_inbox(&test);
    test.store.move_note_to_notebook(note.id, other.id).unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(names(&change), ["placement"]);
    let Group::Placement { notebook_id, .. } = &change.groups[0] else {
        panic!("placement expected")
    };
    assert_eq!(notebook_id, &other.id.to_string());
}

#[test]
fn pinning_a_note_queues_flags_and_the_new_place() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    // Another note on top, so that the pinned one gets a key of its own.
    test.store.create_note(inbox).unwrap();
    drain_inbox(&test);
    test.store.set_pinned(note.id, true).unwrap();
    let change = pending_for(&test, note.id);
    assert!(names(&change).contains(&"flags"));
    assert!(change.groups.contains(&Group::Flags { pinned: true }));
}

#[test]
fn a_duplicate_is_a_new_note() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store.update_note(note.id, "t", "b").unwrap();
    drain_inbox(&test);
    let copy = test.store.duplicate_note(note.id).unwrap();
    let change = pending_for(&test, copy);
    assert_eq!(change.base_rev, None);
    assert_eq!(names(&change), ["content", "placement", "flags"]);
}

#[test]
fn deleting_and_restoring_a_note_queues_lifecycle() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    drain_inbox(&test);
    test.store.delete_note(note.id).unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(names(&change), ["lifecycle"]);
    let Group::Lifecycle { deleted_at } = &change.groups[0] else {
        panic!()
    };
    assert!(deleted_at.is_some());

    test.store.restore_note(note.id).unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(change.groups, [Group::Lifecycle { deleted_at: None }]);
}

#[test]
fn a_change_gets_a_new_id_when_the_row_changes_again() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    drain_inbox(&test);
    test.store.update_note(note.id, "a", "").unwrap();
    let first = pending_for(&test, note.id).change_id;
    // Asking again, with nothing new, is the same retry.
    assert_eq!(pending_for(&test, note.id).change_id, first);
    test.store.update_note(note.id, "b", "").unwrap();
    assert_ne!(pending_for(&test, note.id).change_id, first);
}

#[test]
fn a_new_note_edited_while_its_create_was_on_the_way_is_sent_next_as_an_edit() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    let sent = test.store.pending_changes(200).unwrap();
    let mine = sent.iter().find(|c| c.id == note.id.to_string()).unwrap();
    test.store.update_note(note.id, "dos", "b").unwrap();
    test.store
        .settle_pushed(&[eninotes_store::Settled {
            change_id: mine.change_id.clone(),
            entity: Entity::Note,
            id: note.id.to_string(),
            rev: Some(5),
            content: None,
        }])
        .unwrap();
    let next = pending_for(&test, note.id);
    assert_eq!(next.base_rev, Some(5));
    assert_eq!(next.created_at, None);
    assert_eq!(
        next.groups,
        [Group::Content {
            title: "dos".into(),
            body: "b".into()
        }]
    );
}

#[test]
fn a_create_resent_after_an_edit_keeps_its_change_id() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    let first = pending_for(&test, note.id).change_id;
    test.store.update_note(note.id, "dos", "b").unwrap();
    let again = pending_for(&test, note.id);
    assert_eq!(again.change_id, first);
    assert_eq!(again.base_rev, None);
}

fn pulled(test: &TestStore, note: Uuid, notebook: Uuid, title: &str, rev: i64) {
    const WHEN: &str = "2026-12-05T11:00:00.000Z";
    let row = eninotes_proto::NoteRow {
        id: note.to_string(),
        notebook_id: notebook.to_string(),
        title: title.into(),
        body: String::new(),
        position: "80".into(),
        pinned: false,
        origin: "desktop".into(),
        created_at: WHEN.into(),
        updated_at: WHEN.into(),
        deleted_at: None,
        rev,
    };
    test.store
        .apply_pull(&eninotes_proto::PullResponse {
            notebooks: Vec::new(),
            notes: vec![row],
            next_since: rev,
            has_more: false,
        })
        .unwrap();
}

#[test]
fn saving_text_typed_before_a_pull_sends_the_revision_the_editor_saw() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    test.settle_all();
    pulled(&test, note.id, inbox, "remota", 2);
    assert_eq!(test.store.note_rev(note.id).unwrap(), Some(2));

    test.store
        .update_note_from(note.id, "mía", "", Some(1))
        .unwrap();
    assert_eq!(pending_for(&test, note.id).base_rev, Some(1));
}

#[test]
fn saving_text_that_started_from_the_current_revision_keeps_it_as_base() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    test.settle_all();
    pulled(&test, note.id, inbox, "remota", 2);

    test.store
        .update_note_from(note.id, "mía", "", Some(2))
        .unwrap();
    assert_eq!(pending_for(&test, note.id).base_rev, Some(2));
}

#[test]
fn saving_text_from_an_unknown_revision_sends_it_from_revision_zero() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    test.settle_all();
    pulled(&test, note.id, inbox, "remota", 2);

    test.store
        .update_note_from(note.id, "mía", "", None)
        .unwrap();
    assert_eq!(pending_for(&test, note.id).base_rev, Some(0));
}

#[test]
fn a_new_note_saved_from_an_unknown_revision_stays_a_create() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();

    test.store
        .update_note_from(note.id, "mía", "", None)
        .unwrap();
    let change = pending_for(&test, note.id);
    assert_eq!(change.base_rev, None);
    assert!(change.created_at.is_some());
}

#[test]
fn update_note_still_sends_from_the_current_revision() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    test.settle_all();
    pulled(&test, note.id, inbox, "remota", 2);

    test.store.update_note(note.id, "mía", "").unwrap();
    assert_eq!(pending_for(&test, note.id).base_rev, Some(2));
}

/// A notebook made, deleted and purged before it was ever sent: its queued
/// change is left with no row behind it.
fn orphan_a_change(test: &TestStore) {
    test.settle_all();
    let notebook = test.store.create_notebook("x").unwrap();
    test.store.delete_notebook(notebook.id).unwrap();
    test.store.empty_trash().unwrap();
}

#[test]
fn a_live_change_queued_behind_one_purged_before_it_was_sent_is_seen() {
    let test = TestStore::new();
    orphan_a_change(&test);
    test.store.create_note(test.inbox()).unwrap();

    assert!(test.store.has_pending_changes().unwrap());
}

#[test]
fn a_queue_left_with_only_rows_purged_before_they_were_sent_has_nothing_to_send() {
    let test = TestStore::new();
    orphan_a_change(&test);

    assert!(!test.store.has_pending_changes().unwrap());
}

#[test]
fn asking_whether_anything_is_queued_leaves_the_queue_as_it_was() {
    let test = TestStore::new();
    test.settle_all();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store.delete_note(note.id).unwrap();
    assert!(test.store.has_pending_changes().unwrap());

    test.store.empty_trash().unwrap();

    assert!(matches!(
        test.store.note_rev(note.id),
        Err(eninotes_store::Error::NotFound)
    ));
}
