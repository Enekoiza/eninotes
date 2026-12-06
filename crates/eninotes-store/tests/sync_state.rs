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
            .begin_session("https://a.example", "a@x")
            .unwrap()
    );
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "9").unwrap();
    test.store.begin_resync().unwrap();

    assert!(
        test.store
            .begin_session("https://a.example", "b@x")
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
        .begin_session("https://a.example", "Yo@X")
        .unwrap();
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "9").unwrap();

    assert!(
        !test
            .store
            .begin_session("https://a.example", " yo@x ")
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
        .begin_session("https://a.example", "yo@x")
        .unwrap();
    test.settle_all();
    test.store.set_sync_value("last_pulled_rev", "9").unwrap();

    assert!(
        !test
            .store
            .begin_session("https://b.example", "yo@x")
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
