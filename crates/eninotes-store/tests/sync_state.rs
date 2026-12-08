//! What a sync needs to remember between runs (SRS 4.2, 6.2).

mod common;

use common::TestStore;
use eninotes_proto::{Entity, Group};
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
            content: None,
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
fn a_conflict_copy_settles_the_change_and_marks_the_row_as_from_its_base() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    pulled(&test, note.id, test.inbox(), "remota", 3);
    test.store
        .update_note_from(note.id, "mío", "", Some(1))
        .unwrap();
    settle_as_conflict_copy(&test, note.id);
    assert_eq!(rev_of_note(&test, note.id), Some(1));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("2")
    );
}

#[test]
fn a_conflict_copy_writes_no_cursor_when_there_is_none() {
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
            content: None,
        }])
        .unwrap();
    assert_eq!(rev_of_note(&test, note.id), Some(1));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
    assert_eq!(test.store.sync_value("last_pulled_rev").unwrap(), None);
}

fn pulled(test: &TestStore, note: uuid::Uuid, notebook: uuid::Uuid, title: &str, rev: i64) {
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

/// A note settled at revision 1, pulled again as "remota" at revision 7, then
/// saved from revision 1: the change the server answers with a conflict copy.
fn conflicted(test: &TestStore) -> uuid::Uuid {
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    pulled(test, note.id, test.inbox(), "remota", 7);
    test.store
        .update_note_from(note.id, "mía", "", Some(1))
        .unwrap();
    note.id
}

fn settle_as_conflict_copy(test: &TestStore, id: uuid::Uuid) {
    let sent = test.store.pending_changes(200).unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: sent[0].change_id.clone(),
            entity: Entity::Note,
            id: id.to_string(),
            rev: None,
            content: None,
        }])
        .unwrap();
}

#[test]
fn a_conflict_copy_rewinds_the_pull_cursor_to_just_before_the_original() {
    let test = TestStore::new();
    let id = conflicted(&test);
    settle_as_conflict_copy(&test, id);
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("6")
    );
    assert_eq!(rev_of_note(&test, id), Some(1));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn a_conflict_copy_never_moves_the_pull_cursor_forward() {
    let test = TestStore::new();
    let id = conflicted(&test);
    test.store.set_sync_value("last_pulled_rev", "0").unwrap();
    settle_as_conflict_copy(&test, id);
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("0")
    );
}

#[test]
fn a_conflict_copy_never_writes_the_pull_cursor_below_one() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "7").unwrap();
    test.store
        .update_note_from(note.id, "mía", "", None)
        .unwrap();
    settle_as_conflict_copy(&test, note.id);
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("1")
    );
    assert_eq!(rev_of_note(&test, note.id), Some(0));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn a_conflict_copy_rewinds_the_cursor_only_to_just_before_the_row() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    pulled(&test, note.id, test.inbox(), "dos", 2);
    pulled(&test, note.id, test.inbox(), "remota", 50);
    test.store.set_sync_value("last_pulled_rev", "60").unwrap();
    test.store
        .update_note_from(note.id, "mía", "", Some(2))
        .unwrap();
    settle_as_conflict_copy(&test, note.id);
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("49")
    );
    assert_eq!(rev_of_note(&test, note.id), Some(2));
}

#[test]
fn a_conflict_copy_never_raises_a_cursor_below_the_row() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    pulled(&test, note.id, test.inbox(), "dos", 2);
    pulled(&test, note.id, test.inbox(), "remota", 50);
    test.store.set_sync_value("last_pulled_rev", "30").unwrap();
    test.store
        .update_note_from(note.id, "mía", "", Some(2))
        .unwrap();
    settle_as_conflict_copy(&test, note.id);
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("30")
    );
    assert_eq!(rev_of_note(&test, note.id), Some(2));
}

#[test]
fn a_conflict_copy_on_a_row_without_a_revision_pulls_again_from_one() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store.set_sync_value("last_pulled_rev", "7").unwrap();
    let sent = test.store.pending_changes(200).unwrap();
    let mine = sent.iter().find(|c| c.id == note.id.to_string()).unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: mine.change_id.clone(),
            entity: Entity::Note,
            id: note.id.to_string(),
            rev: None,
            content: None,
        }])
        .unwrap();
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("1")
    );
}

#[test]
fn an_unreadable_cursor_is_rewound_to_just_before_the_row() {
    let test = TestStore::new();
    let id = conflicted(&test);
    test.store.set_sync_value("last_pulled_rev", "x").unwrap();
    settle_as_conflict_copy(&test, id);
    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("6")
    );
}

#[test]
fn the_original_pulled_again_after_a_conflict_replaces_the_losing_text() {
    let test = TestStore::new();
    let id = conflicted(&test);
    settle_as_conflict_copy(&test, id);
    pulled(&test, id, test.inbox(), "remota", 7);
    let notes = test.store.notes(test.inbox()).unwrap();
    let note = notes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(note.title, "remota");
    assert_eq!(rev_of_note(&test, id), Some(7));
}

#[test]
fn the_seen_revision_of_unsent_text_is_the_one_it_came_from() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    // Never sent: no revision yet.
    assert_eq!(test.store.note_seen_rev(note.id).unwrap(), None);
    test.settle_all();
    assert_eq!(test.store.note_seen_rev(note.id).unwrap(), Some(1));

    pulled(&test, note.id, inbox, "remota", 2);
    assert_eq!(test.store.note_seen_rev(note.id).unwrap(), Some(2));

    test.store
        .update_note_from(note.id, "mía", "", Some(1))
        .unwrap();
    assert_eq!(test.store.note_seen_rev(note.id).unwrap(), Some(1));
    assert_eq!(test.store.note_rev(note.id).unwrap(), Some(2));
}

#[test]
fn the_seen_revision_follows_the_revision_while_only_placement_or_pin_is_pending() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    test.settle_all();
    pulled(&test, note.id, inbox, "remota", 2);
    test.store.set_pinned(note.id, true).unwrap();
    assert_eq!(test.store.pending_changes(200).unwrap().len(), 1);
    assert_eq!(
        test.store.note_seen_rev(note.id).unwrap(),
        test.store.note_rev(note.id).unwrap()
    );
}

#[test]
fn a_reopened_note_after_a_conflict_saves_from_the_base() {
    let test = TestStore::new();
    let id = conflicted(&test);
    settle_as_conflict_copy(&test, id);
    let seen = test.store.note_seen_rev(id).unwrap();
    test.store.update_note_from(id, "otra", "", seen).unwrap();
    let pending = test.store.pending_changes(200).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].base_rev, Some(1));
}

#[test]
fn an_edit_made_while_a_change_was_on_the_way_stays_queued_from_the_revision_seen() {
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
            content: Some(("uno".into(), String::new())),
        }])
        .unwrap();
    let left = test.store.pending_changes(200).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].base_rev, Some(1));
    assert!(left[0].groups.contains(&Group::Content {
        title: "dos".into(),
        body: String::new()
    }));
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

fn set(ids: &[uuid::Uuid]) -> std::collections::HashSet<String> {
    ids.iter().map(ToString::to_string).collect()
}

#[test]
fn a_resync_keeps_unsent_notes_and_sends_their_purged_notebook_again() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let book = test.store.create_notebook("B").unwrap();
    test.settle_all();
    let note = test.store.create_note(book.id).unwrap();

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    assert_eq!(test.store.notes(book.id).unwrap().len(), 1);
    let pending = test.store.pending_changes(200).unwrap();
    let ids: Vec<_> = pending.iter().map(|c| c.id.clone()).collect();
    assert_eq!(ids, [book.id.to_string(), note.id.to_string()]);
    assert_eq!(pending[0].base_rev, None);
    assert!(pending[0].created_at.is_some());
    assert_eq!(pending[1].base_rev, None);
}

#[test]
fn a_resync_sends_again_as_new_an_unsent_edit_of_a_purged_note() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    test.settle_all();
    test.store.update_note(note.id, "editada", "").unwrap();

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    let pending = test.store.pending_changes(200).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, note.id.to_string());
    assert_eq!(pending[0].base_rev, None);
    assert!(pending[0].created_at.is_some());
    assert_eq!(rev_of_note(&test, note.id), None);
}

#[test]
fn a_resync_still_drops_purged_rows_without_local_changes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let book = test.store.create_notebook("B").unwrap();
    let note = test.store.create_note(book.id).unwrap();
    test.settle_all();

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    assert!(
        test.store
            .notebooks()
            .unwrap()
            .iter()
            .all(|n| n.id != book.id)
    );
    assert!(test.store.note_rev(note.id).is_err());
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn finishing_a_resync_clears_its_flag() {
    let test = TestStore::new();
    assert!(!test.store.resync_pending().unwrap());
    test.store.begin_resync().unwrap();
    assert!(test.store.resync_pending().unwrap());
    test.store
        .drop_unseen(&set(&[test.inbox()]), &set(&[]))
        .unwrap();
    assert!(!test.store.resync_pending().unwrap());
}

#[test]
fn signing_in_to_another_account_sends_everything_again_as_new() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    assert!(
        !test
            .store
            .begin_session("https://a.example", "a@x", "device-a")
            .unwrap()
    );
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "9").unwrap();
    test.store.begin_resync().unwrap();

    assert!(
        test.store
            .begin_session("https://a.example", "b@x", "device-b")
            .unwrap()
    );

    assert_eq!(test.store.sync_value("last_pulled_rev").unwrap(), None);
    assert!(!test.store.resync_pending().unwrap());
    assert_eq!(rev_of_note(&test, note.id), None);
    let pending = test.store.pending_changes(200).unwrap();
    let ids: Vec<_> = pending.iter().map(|c| c.id.clone()).collect();
    assert_eq!(ids, [inbox.to_string(), note.id.to_string()]);
    assert!(pending.iter().all(|c| c.base_rev.is_none()));
    assert!(pending.iter().all(|c| c.created_at.is_some()));
}

#[test]
fn signing_in_again_to_the_same_account_keeps_the_sync_state() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store
        .begin_session("https://a.example", "Yo@X", "device-a")
        .unwrap();
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "9").unwrap();

    assert!(
        !test
            .store
            .begin_session("https://a.example", " yo@x ", "device-a")
            .unwrap()
    );

    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("9")
    );
    assert_eq!(rev_of_note(&test, note.id), Some(1));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn signing_in_with_another_url_but_the_same_account_keeps_the_sync_state() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.store
        .begin_session("https://a.example", "yo@x", "device-a")
        .unwrap();
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "9").unwrap();

    assert!(
        !test
            .store
            .begin_session("https://b.example", "yo@x", "device-a")
            .unwrap()
    );

    assert_eq!(
        test.store.sync_value("last_pulled_rev").unwrap().as_deref(),
        Some("9")
    );
    assert_eq!(rev_of_note(&test, note.id), Some(1));
    assert!(test.store.pending_changes(200).unwrap().is_empty());
    assert_eq!(
        test.store.sync_value("server_url").unwrap().as_deref(),
        Some("https://b.example")
    );
}

#[test]
fn beginning_a_session_records_the_device_with_the_account() {
    let test = TestStore::new();
    test.store
        .begin_session("https://a.example", "a@x", "device-a")
        .unwrap();

    assert_eq!(
        test.store.sync_value("device_id").unwrap().as_deref(),
        Some("device-a")
    );
}

#[test]
fn restoring_sync_values_sets_and_clears_them_together() {
    let test = TestStore::new();
    test.store.set_sync_value("server_url", "x").unwrap();
    test.store.set_sync_value("account", "b@x").unwrap();

    test.store
        .restore_sync_values(&[("server_url", None), ("account", Some("a@x".into()))])
        .unwrap();

    assert_eq!(test.store.sync_value("server_url").unwrap(), None);
    assert_eq!(
        test.store.sync_value("account").unwrap().as_deref(),
        Some("a@x")
    );
}

fn pending_of(test: &TestStore, id: uuid::Uuid) -> Option<eninotes_proto::Change> {
    let id = id.to_string();
    test.store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .find(|c| c.id == id)
}

#[test]
fn signing_in_to_another_account_sends_a_pending_notebook_with_real_dates() {
    let test = TestStore::new();
    test.store
        .begin_session("https://a.example", "a@x", "device-a")
        .unwrap();
    test.settle_all();
    let placeholder_id = uuid::Uuid::now_v7();
    pulled(&test, uuid::Uuid::now_v7(), placeholder_id, "remota", 5);

    assert!(
        test.store
            .begin_session("https://a.example", "b@x", "device-b")
            .unwrap()
    );

    let change = pending_of(&test, placeholder_id).expect("the notebook is queued");
    assert!(change.created_at.is_some_and(|at| !at.is_empty()));
    assert!(!change.updated_at.is_empty());
    assert!(change.groups.contains(&Group::Name { name: "…".into() }));
}

#[test]
fn signing_in_to_another_account_forgets_an_empty_pending_notebook() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.store
        .begin_session("https://a.example", "a@x", "device-a")
        .unwrap();
    test.settle_all();
    let placeholder_id = uuid::Uuid::now_v7();
    let note = uuid::Uuid::now_v7();
    pulled(&test, note, placeholder_id, "remota", 5);
    pulled(&test, note, inbox, "remota", 6);

    assert!(
        test.store
            .begin_session("https://a.example", "b@x", "device-b")
            .unwrap()
    );

    assert!(
        test.store
            .notebooks()
            .unwrap()
            .iter()
            .all(|n| n.id != placeholder_id)
    );
    assert!(pending_of(&test, placeholder_id).is_none());
}

#[test]
fn a_resync_sends_a_pending_notebook_that_holds_unsent_notes_with_real_dates() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.settle_all();
    let placeholder_id = uuid::Uuid::now_v7();
    let note = uuid::Uuid::now_v7();
    pulled(&test, note, placeholder_id, "remota", 5);
    test.store.update_note(note, "editada", "").unwrap();

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    let pending = test.store.pending_changes(200).unwrap();
    let book = pending
        .iter()
        .position(|c| c.id == placeholder_id.to_string())
        .expect("the notebook is sent");
    let text = pending
        .iter()
        .position(|c| c.id == note.to_string())
        .expect("the note is sent");
    assert!(book < text);
    assert!(
        pending[book]
            .created_at
            .as_ref()
            .is_some_and(|at| !at.is_empty())
    );
    assert_eq!(pending[book].base_rev, None);
}

#[test]
fn a_resync_never_deletes_a_notebook_that_still_holds_notes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.settle_all();
    let placeholder_id = uuid::Uuid::now_v7();
    let note = uuid::Uuid::now_v7();
    pulled(&test, note, placeholder_id, "remota", 5);

    test.store
        .drop_unseen(&set(&[inbox]), &set(&[note]))
        .unwrap();

    assert!(test.store.note_rev(note).is_ok_and(|rev| rev == Some(5)));
}

#[test]
fn a_pin_made_while_a_conflicted_text_was_on_the_way_does_not_send_the_text_again() {
    let test = TestStore::new();
    let id = conflicted(&test);
    let sent = test.store.pending_changes(200).unwrap();
    test.store.set_pinned(id, true).unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: sent[0].change_id.clone(),
            entity: Entity::Note,
            id: id.to_string(),
            rev: None,
            content: Some(("mía".into(), String::new())),
        }])
        .unwrap();
    let left = test.store.pending_changes(200).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].groups, [Group::Flags { pinned: true }]);
}

#[test]
fn a_pin_made_while_an_accepted_text_was_on_the_way_sends_only_the_pin() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    test.store.update_note(note.id, "uno", "").unwrap();
    let sent = test.store.pending_changes(200).unwrap();
    test.store.set_pinned(note.id, true).unwrap();
    test.store
        .settle_pushed(&[Settled {
            change_id: sent[0].change_id.clone(),
            entity: Entity::Note,
            id: note.id.to_string(),
            rev: Some(5),
            content: Some(("uno".into(), String::new())),
        }])
        .unwrap();
    let left = test.store.pending_changes(200).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].groups, [Group::Flags { pinned: true }]);
    assert_eq!(left[0].base_rev, Some(1));
}

fn queued_delete(test: &TestStore, id: uuid::Uuid) -> bool {
    test.store.pending_changes(200).unwrap().iter().any(|c| {
        c.id == id.to_string()
            && c.groups.iter().any(|g| {
                matches!(
                    g,
                    Group::Lifecycle {
                        deleted_at: Some(_)
                    }
                )
            })
    })
}

#[test]
fn emptying_the_trash_still_sends_an_unsent_delete() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    let book = test.store.create_notebook("libro").unwrap();
    let inside = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_note(note.id).unwrap();
    test.store.delete_notebook(book.id).unwrap();

    test.store.empty_trash().unwrap();

    let trash = test.store.trash().unwrap();
    assert!(trash.notes.is_empty() && trash.notebooks.is_empty());
    assert!(queued_delete(&test, note.id));
    assert!(queued_delete(&test, inside.id));
    assert!(queued_delete(&test, book.id));
}

#[test]
fn the_30_day_purge_still_sends_an_unsent_delete() {
    let test = TestStore::new();
    let note = test.store.create_note(test.inbox()).unwrap();
    test.settle_all();
    test.store.delete_note(note.id).unwrap();
    test.clock
        .advance(jiff::SignedDuration::from_hours(31 * 24));

    test.store.purge_expired().unwrap();

    assert!(test.store.trash().unwrap().notes.is_empty());
    assert!(queued_delete(&test, note.id));
}

#[test]
fn a_purged_row_goes_once_the_server_accepts_the_delete() {
    let test = TestStore::new();
    let book = test.store.create_notebook("libro").unwrap();
    let inside = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_notebook(book.id).unwrap();
    test.store.empty_trash().unwrap();
    assert!(queued_delete(&test, inside.id));

    test.settle_all();

    assert!(test.store.note_rev(inside.id).is_err());
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn a_purge_never_takes_a_live_note_with_its_notebook() {
    let test = TestStore::new();
    let book = test.store.create_notebook("libro").unwrap();
    test.settle_all();
    let note = test.store.create_note(book.id).unwrap();
    test.settle_all();
    // As another device's delete of the notebook would arrive.
    test.store
        .apply_pull(&eninotes_proto::PullResponse {
            notebooks: vec![eninotes_proto::NotebookRow {
                id: book.id.to_string(),
                name: "libro".into(),
                position: book.position.to_string(),
                color: None,
                is_default: false,
                created_at: "2026-12-05T10:00:00.000Z".into(),
                updated_at: "2026-12-05T10:00:00.000Z".into(),
                deleted_at: Some("2026-12-05T10:00:00.000Z".into()),
                rev: 9,
            }],
            notes: Vec::new(),
            next_since: 9,
            has_more: false,
        })
        .unwrap();

    test.store.empty_trash().unwrap();

    assert_eq!(rev_of_note(&test, note.id), Some(1));
}

/// A notebook deleted by another device and then purged here, holding a note
/// trashed later that is not old enough to be purged yet.
fn purged_notebook_with_a_later_trashed_note(test: &TestStore) -> (uuid::Uuid, uuid::Uuid) {
    const WHEN: &str = "2026-12-05T09:00:00.000Z";
    let book = test.store.create_notebook("libro").unwrap();
    let note = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store
        .apply_pull(&eninotes_proto::PullResponse {
            notebooks: vec![eninotes_proto::NotebookRow {
                id: book.id.to_string(),
                name: "libro".into(),
                position: book.position.to_string(),
                color: None,
                is_default: false,
                created_at: WHEN.into(),
                updated_at: WHEN.into(),
                deleted_at: Some(WHEN.into()),
                rev: 9,
            }],
            notes: Vec::new(),
            next_since: 9,
            has_more: false,
        })
        .unwrap();
    test.clock.advance(jiff::SignedDuration::from_hours(1));
    test.store.delete_note(note.id).unwrap();
    test.clock
        .advance(jiff::SignedDuration::from_hours(30 * 24 - 1));
    test.store.purge_expired().unwrap();
    (book.id, note.id)
}

#[test]
fn a_purge_never_takes_a_trashed_note_with_its_notebook() {
    let test = TestStore::new();

    let (_, inside) = purged_notebook_with_a_later_trashed_note(&test);

    assert!(test.store.note_rev(inside).is_ok());
    assert!(queued_delete(&test, inside));
    assert!(
        test.store
            .trash()
            .unwrap()
            .notes
            .iter()
            .any(|n| n.note.id == inside)
    );
}

#[test]
fn restoring_a_note_keeps_its_notebook_after_a_later_purge() {
    let test = TestStore::new();
    let (book, inside) = purged_notebook_with_a_later_trashed_note(&test);

    test.store.restore_note(inside).unwrap();
    test.settle_all();
    test.store.delete_note(inside).unwrap();
    test.store.empty_trash().unwrap();
    test.settle_all();

    assert!(test.store.notebooks().unwrap().iter().any(|n| n.id == book));
}

#[test]
fn restoring_a_purged_notebook_keeps_it_and_its_notes() {
    let test = TestStore::new();
    let book = test.store.create_notebook("libro").unwrap();
    test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_notebook(book.id).unwrap();
    test.store.empty_trash().unwrap();

    test.store.restore_notebook(book.id).unwrap();
    test.settle_all();

    assert_eq!(test.store.notes(book.id).unwrap().len(), 1);
    assert!(
        test.store
            .notebooks()
            .unwrap()
            .iter()
            .any(|n| n.id == book.id)
    );
}

#[test]
fn signing_in_to_another_account_forgets_what_was_purged_from_the_trash() {
    let test = TestStore::new();
    test.store
        .begin_session("https://a.example", "a@x", "device-a")
        .unwrap();
    let note = test.store.create_note(test.inbox()).unwrap();
    let book = test.store.create_notebook("libro").unwrap();
    let inside = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_note(note.id).unwrap();
    test.store.delete_notebook(book.id).unwrap();
    test.store.empty_trash().unwrap();
    assert!(queued_delete(&test, note.id));

    assert!(
        test.store
            .begin_session("https://a.example", "b@x", "device-b")
            .unwrap()
    );

    assert!(test.store.note_rev(note.id).is_err());
    assert!(test.store.note_rev(inside.id).is_err());
    assert!(pending_of(&test, note.id).is_none());
    assert!(pending_of(&test, inside.id).is_none());
    assert!(pending_of(&test, book.id).is_none());
}

#[test]
fn a_resync_forgets_what_was_purged_from_the_trash() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.store.create_note(inbox).unwrap();
    let book = test.store.create_notebook("libro").unwrap();
    let inside = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_note(note.id).unwrap();
    test.store.delete_notebook(book.id).unwrap();
    test.store.empty_trash().unwrap();
    assert!(queued_delete(&test, note.id));

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    assert!(test.store.note_rev(note.id).is_err());
    assert!(test.store.note_rev(inside.id).is_err());
    assert!(pending_of(&test, note.id).is_none());
    assert!(pending_of(&test, inside.id).is_none());
    assert!(pending_of(&test, book.id).is_none());
}

#[test]
fn signing_in_to_another_account_forgets_a_pending_notebook_holding_only_purged_notes() {
    let test = TestStore::new();
    test.store
        .begin_session("https://a.example", "a@x", "device-a")
        .unwrap();
    test.settle_all();
    let stub = uuid::Uuid::now_v7();
    let note = uuid::Uuid::now_v7();
    pulled(&test, note, stub, "remota", 5);
    test.store.delete_note(note).unwrap();
    test.store.empty_trash().unwrap();

    assert!(
        test.store
            .begin_session("https://a.example", "b@x", "device-b")
            .unwrap()
    );

    assert!(test.store.notebooks().unwrap().iter().all(|n| n.id != stub));
    assert!(pending_of(&test, stub).is_none());
    assert!(test.store.note_rev(note).is_err());
}

#[test]
fn a_resync_forgets_a_pending_notebook_holding_only_purged_notes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.settle_all();
    let stub = uuid::Uuid::now_v7();
    let note = uuid::Uuid::now_v7();
    pulled(&test, note, stub, "remota", 5);
    test.store.delete_note(note).unwrap();
    test.store.empty_trash().unwrap();

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    assert!(test.store.notebooks().unwrap().iter().all(|n| n.id != stub));
    assert!(pending_of(&test, stub).is_none());
    assert!(test.store.note_rev(note).is_err());
}

#[test]
fn a_resync_forgets_a_notebook_the_server_purged_when_it_holds_only_purged_notes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let book = test.store.create_notebook("libro").unwrap();
    let note = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_note(note.id).unwrap();
    test.store.empty_trash().unwrap();

    test.store.drop_unseen(&set(&[inbox]), &set(&[])).unwrap();

    assert!(
        test.store
            .notebooks()
            .unwrap()
            .iter()
            .all(|n| n.id != book.id)
    );
    assert!(pending_of(&test, book.id).is_none());
    assert!(test.store.note_rev(note.id).is_err());
    assert!(test.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn a_resync_keeps_the_delete_of_a_purged_note_the_server_still_has() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let book = test.store.create_notebook("libro").unwrap();
    let note = test.store.create_note(book.id).unwrap();
    test.settle_all();
    test.store.delete_note(note.id).unwrap();
    test.store.empty_trash().unwrap();

    test.store
        .drop_unseen(&set(&[inbox, book.id]), &set(&[note.id]))
        .unwrap();

    assert!(test.store.note_rev(note.id).is_ok_and(|rev| rev == Some(1)));
    assert!(queued_delete(&test, note.id));
}
