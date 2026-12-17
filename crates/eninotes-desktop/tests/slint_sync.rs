//! The sync in the Slint window: its bar, what it brings and what goes out.

mod common;

use common::{
    TestStore,
    shell::{activate, card_titles, press, select, shell_with, shown, type_into},
    sql,
    sync_fake::Fake,
};
use eninotes_desktop::{
    slint_ui::SlintApp,
    store::{Settled, Store},
    strings,
};
use eninotes_proto::{Change, NoteRow, NotebookRow, PullResponse};
use eninotes_sync::{Failure, Status};
use slint::{
    ComponentHandle, Model,
    platform::{Key, WindowEvent, WindowEventDispatchResult},
};
use std::{sync::atomic::Ordering, time::Duration};
use uuid::Uuid;

fn synced_with(fake: &Fake) -> (SlintApp, tempfile::TempDir) {
    let service = fake.clone();
    shell_with(TestStore::new(), move |app| {
        app.with_sync(Box::new(service))
    })
}

#[test]
fn an_app_without_sync_shows_no_bar() {
    let (shell, _dir) = shell_with(TestStore::new(), |app| app);
    assert!(!shown(&shell, strings::SYNC_NOW));
    assert!(!shown(&shell, strings::SIGN_IN));
}

#[test]
fn the_status_bar_shows_each_state() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir) = synced_with(&fake);
    assert!(shown(&shell, strings::SYNC_SYNCED));
    for (status, text) in [
        (Status::Syncing, strings::SYNC_SYNCING.to_owned()),
        (Status::Offline, strings::SYNC_OFFLINE.to_owned()),
        (Status::SignedOut, strings::SYNC_SIGNED_OUT.to_owned()),
        (
            Status::Error(Failure::Rejected(500)),
            strings::sync_error(Failure::Rejected(500)),
        ),
        (
            Status::Error(Failure::Store),
            strings::sync_error(Failure::Store),
        ),
    ] {
        fake.with(|s| s.status = Some(status));
        // Nothing but the tick tells the window.
        shell.tick();
        assert!(shown(&shell, &text), "missing {text}");
    }
}

#[test]
fn the_first_download_shows_its_progress() {
    let fake = Fake::signed_in(Status::Syncing);
    let (shell, _dir) = synced_with(&fake);
    fake.with(|s| s.downloading = Some(120));
    shell.tick();
    assert!(shown(&shell, &strings::downloading(120)));
}

#[test]
fn sync_now_asks_for_a_round() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir) = synced_with(&fake);
    activate(&shell, strings::SYNC_NOW);
    assert_eq!(fake.with(|s| s.sync_now), 1);
}

#[test]
fn without_a_session_the_bar_offers_to_sign_in_and_not_to_sync() {
    let fake = Fake::default();
    let (shell, _dir) = synced_with(&fake);
    assert!(shown(&shell, strings::SIGN_IN));
    assert!(!shown(&shell, strings::SYNC_NOW));
}

const WHEN: &str = "2026-12-05T11:00:00.000Z";

/// A window on one synced note, which is open, and a second handle to its
/// store for what the server sends.
fn with_open_note() -> (SlintApp, tempfile::TempDir, Fake, Store, Uuid, Uuid) {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.note(inbox, "local", "cuerpo");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    let settled: Vec<_> = other
        .pending_changes(200)
        .unwrap()
        .iter()
        .map(|change| Settled {
            change_id: change.change_id.clone(),
            entity: change.entity,
            id: change.id.clone(),
            rev: Some(1),
            content: None,
        })
        .collect();
    other.settle_pushed(&settled).unwrap();
    let fake = Fake::signed_in(Status::Synced);
    let service = fake.clone();
    let (shell, dir) = shell_with(test, move |app| app.with_sync(Box::new(service)));
    select(&shell, "local");
    (shell, dir, fake, other, inbox, note)
}

/// The server's version of the note arrives.
fn pull_edit(store: &Store, fake: &Fake, notebook: Uuid, note: Uuid) {
    let row = NoteRow {
        id: note.to_string(),
        notebook_id: notebook.to_string(),
        title: "remota".into(),
        body: "del servidor".into(),
        position: "80".into(),
        pinned: false,
        origin: "desktop".into(),
        created_at: WHEN.into(),
        updated_at: WHEN.into(),
        deleted_at: None,
        rev: 2,
    };
    store
        .apply_pull(&PullResponse {
            notebooks: Vec::new(),
            notes: vec![row],
            next_since: 2,
            has_more: false,
        })
        .unwrap();
    fake.with(|s| s.updates = true);
}

#[test]
fn a_pulled_edit_shows_in_the_open_note() {
    let (shell, _dir, fake, store, inbox, note) = with_open_note();
    assert_eq!(shell.window().get_note_title(), "local");

    pull_edit(&store, &fake, inbox, note);
    shell.tick();

    assert_eq!(shell.window().get_note_title(), "remota");
    assert_eq!(shell.window().get_note_body(), "del servidor");
}

#[test]
fn a_pull_never_overwrites_unsaved_typing() {
    let (shell, _dir, fake, store, inbox, note) = with_open_note();
    type_into(&shell, strings::BODY_FIELD, "tecleado ");
    let typed = shell.window().get_note_body();
    assert!(typed.contains("tecleado"));

    pull_edit(&store, &fake, inbox, note);
    shell.tick();

    assert_eq!(shell.window().get_note_body(), typed);
}

#[test]
fn coming_back_to_the_window_syncs() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir) = synced_with(&fake);
    for focused in [true, true, false] {
        shell.focus_changed(focused);
        shell.tick();
    }
    assert_eq!(fake.with(|s| s.focused), 0);

    shell.focus_changed(true);
    shell.tick();

    assert_eq!(fake.with(|s| s.focused), 1);
}

#[test]
fn closing_sends_unsent_changes() {
    let fake = Fake::signed_in(Status::Synced);
    let service = fake.clone();
    let test = TestStore::new();
    test.note(test.inbox(), "local", "cuerpo");
    let (shell, _dir) = shell_with(test, move |app| app.with_sync(Box::new(service)));

    assert!(shell.close());

    assert_eq!(fake.with(|s| s.flushes.len()), 1);
}

#[test]
fn the_daily_backup_is_written() {
    let test = TestStore::new();
    let folder = test.dir.path().join("backups");
    let copies = folder.clone();
    let (shell, _dir) = shell_with(test, move |app| {
        app.with_backups(copies, Box::new(|| jiff::civil::date(2026, 12, 6)))
    });
    shell.tick();

    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1);
}

#[test]
fn a_failed_save_shows_its_banner() {
    let (shell, dir, ..) = with_open_note();
    sql(
        dir.path(),
        "CREATE TRIGGER refuse BEFORE UPDATE ON notes BEGIN SELECT RAISE(ABORT, 'no'); END",
    );
    type_into(&shell, strings::BODY_FIELD, "tecleado");

    // Saving on close is the save that does not wait a second.
    shell.close();
    shell.tick();

    assert!(shown(&shell, strings::DISMISS));
}

/// As if the server had accepted everything queued, as revision 1.
fn settle_all(store: &Store) {
    let settled: Vec<_> = store
        .pending_changes(200)
        .unwrap()
        .iter()
        .map(|c| Settled {
            change_id: c.change_id.clone(),
            entity: c.entity,
            id: c.id.clone(),
            rev: Some(1),
            content: None,
        })
        .collect();
    store.settle_pushed(&settled).unwrap();
}

/// The change waiting for a note, as the sync would take it.
fn pending_of(store: &Store, id: Uuid) -> Option<Change> {
    store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .find(|c| c.id == id.to_string())
}

/// The server answered the pending change of a note with a conflict copy.
fn settle_as_conflict_copy(store: &Store, id: Uuid) {
    let change = pending_of(store, id).expect("a change to settle");
    store
        .settle_pushed(&[Settled {
            change_id: change.change_id,
            entity: change.entity,
            id: id.to_string(),
            rev: None,
            content: None,
        }])
        .unwrap();
}

/// Writes what is unsaved at once, as the autosave does after its pause.
fn save_now(shell: &SlintApp) {
    shell.close();
}

#[test]
fn a_local_edit_tells_the_sync_to_follow() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir) = synced_with(&fake);
    let before = fake.with(|s| s.local_changes);
    shell.window().invoke_new_note();
    assert!(fake.with(|s| s.local_changes) > before);
}

#[test]
fn what_a_round_brings_appears_without_telling_the_sync_about_it() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, dir) = synced_with(&fake);
    let before = fake.with(|s| s.local_changes);

    // Another connection, as the sync thread has, adds a note.
    let other = Store::open(&dir.path().join("eninotes.db")).unwrap();
    let inbox = other.notebooks().unwrap()[0].id;
    other.create_note_with(inbox, "Llegó por sync", "").unwrap();
    fake.with(|s| s.updates = true);
    shell.tick();

    assert!(card_titles(&shell).contains(&"Llegó por sync".to_owned()));
    assert_eq!(fake.with(|s| s.local_changes), before);
}

#[test]
fn typed_text_saved_after_a_pull_keeps_the_seen_revision_as_base() {
    let (shell, _dir, fake, other, inbox, note) = with_open_note();
    type_into(&shell, strings::BODY_FIELD, "tecleado");
    assert!(other.pending_changes(200).unwrap().is_empty());

    pull_edit(&other, &fake, inbox, note);
    shell.tick();
    shell.window().invoke_new_note();

    let mine = pending_of(&other, note).expect("the typed text was saved");
    assert_eq!(mine.base_rev, Some(1));
}

#[test]
fn an_open_note_follows_the_winning_text_once_its_stale_save_became_a_conflict_copy() {
    let (shell, _dir, fake, other, inbox, note) = with_open_note();
    type_into(&shell, strings::BODY_FIELD, "tecleado");

    // A pull brings another text while the typing is still unsaved.
    pull_edit(&other, &fake, inbox, note);
    shell.tick();
    save_now(&shell);
    assert_eq!(pending_of(&other, note).unwrap().base_rev, Some(1));

    // A refresh with nothing unsaved must not take the winner's revision.
    fake.with(|s| s.updates = true);
    shell.tick();

    settle_as_conflict_copy(&other, note);
    pull_edit(&other, &fake, inbox, note);
    shell.tick();

    assert_eq!(shell.window().get_note_title(), "remota");
}

#[test]
fn typing_through_a_pulled_conflict_never_saves_over_the_winning_text() {
    let (shell, _dir, fake, other, inbox, note) = with_open_note();
    type_into(&shell, strings::BODY_FIELD, "tecleado");

    pull_edit(&other, &fake, inbox, note);
    type_into(&shell, strings::BODY_FIELD, "más");
    shell.tick();
    save_now(&shell);
    assert_eq!(pending_of(&other, note).unwrap().base_rev, Some(1));

    type_into(&shell, strings::BODY_FIELD, "más");
    fake.with(|s| s.updates = true);
    type_into(&shell, strings::BODY_FIELD, "más");

    settle_as_conflict_copy(&other, note);
    pull_edit(&other, &fake, inbox, note);
    type_into(&shell, strings::BODY_FIELD, "más");
    shell.tick();
    save_now(&shell);

    let pending = pending_of(&other, note).expect("the typed text was saved");
    assert_eq!(pending.base_rev, Some(1));
}

#[test]
fn a_new_notes_text_saved_after_a_pull_is_sent_from_revision_zero() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    let fake = Fake::signed_in(Status::Synced);
    let service = fake.clone();
    let (shell, _dir) = shell_with(test, move |app| app.with_sync(Box::new(service)));
    shell.window().invoke_new_note();
    press(&shell, &[], "nueva");
    let mut id = None;
    shell.change(|app| id = app.selected());
    let id = id.expect("the new note is open");

    settle_all(&other);
    pull_edit(&other, &fake, inbox, id);
    shell.tick();
    save_now(&shell);

    assert_eq!(pending_of(&other, id).unwrap().base_rev, Some(0));
}

#[test]
fn when_the_servers_inbox_replaces_the_local_one_the_board_follows() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "previa", "");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    let fake = Fake::signed_in(Status::Synced);
    let service = fake.clone();
    let (shell, _dir) = shell_with(test, move |app| app.with_sync(Box::new(service)));

    let book = NotebookRow {
        id: Uuid::now_v7().to_string(),
        name: "Entrada".into(),
        position: "80".into(),
        color: None,
        is_default: true,
        created_at: WHEN.into(),
        updated_at: WHEN.into(),
        deleted_at: None,
        rev: 1,
    };
    other
        .apply_pull(&PullResponse {
            notebooks: vec![book],
            notes: Vec::new(),
            next_since: 1,
            has_more: false,
        })
        .unwrap();
    fake.with(|s| s.updates = true);
    shell.tick();
    assert!(card_titles(&shell).contains(&"previa".to_owned()));

    shell.window().invoke_new_note();
    assert!(!shown(&shell, strings::DISMISS));
    assert_eq!(shell.window().get_cards().row_count(), 2);
}

#[test]
fn reordering_tells_the_sync_to_follow() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Segunda", "");
    test.note(inbox, "Primera", "");
    let fake = Fake::signed_in(Status::Synced);
    let service = fake.clone();
    let (shell, _dir) = shell_with(test, move |app| app.with_sync(Box::new(service)));
    select(&shell, "Primera");
    let before = fake.with(|s| s.local_changes);

    press(&shell, &[Key::Alt], Key::DownArrow);

    assert!(fake.with(|s| s.local_changes) > before);
}

/// A window on an Inbox with the note "local", and a second connection to it.
fn with_a_note(fake: &Fake, sent: bool) -> (SlintApp, tempfile::TempDir, Store) {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "local", "");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    if sent {
        settle_all(&other);
    }
    let service = fake.clone();
    let (shell, dir) = shell_with(test, move |app| app.with_sync(Box::new(service)));
    (shell, dir, other)
}

fn request_close(shell: &SlintApp) -> WindowEventDispatchResult {
    shell
        .window()
        .window()
        .dispatch_event_with_result(WindowEvent::CloseRequested)
        .unwrap()
}

#[test]
fn closing_with_unsent_changes_sends_them_first() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, _other) = with_a_note(&fake, false);

    shell.close();

    assert_eq!(fake.with(|s| s.flushes.clone()), [Duration::from_secs(3)]);
}

#[test]
fn closing_saves_the_open_text_before_sending_it() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, other) = with_a_note(&fake, true);
    select(&shell, "local");
    type_into(&shell, strings::BODY_FIELD, "tecleado");
    assert!(other.pending_changes(200).unwrap().is_empty());

    shell.close();

    assert!(!other.pending_changes(200).unwrap().is_empty());
    assert_eq!(fake.with(|s| s.flushes.len()), 1);
}

#[test]
fn closing_with_nothing_to_send_does_not_wait() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, _other) = with_a_note(&fake, true);

    shell.close();

    assert!(fake.with(|s| s.flushes.is_empty()));
}

#[test]
fn closing_without_a_session_does_not_wait() {
    let fake = Fake::default();
    let (shell, _dir, _other) = with_a_note(&fake, false);

    shell.close();

    assert!(fake.with(|s| s.flushes.is_empty()));
}

#[test]
fn closing_the_window_with_unsent_changes_lets_it_go() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, _other) = with_a_note(&fake, false);

    assert_eq!(request_close(&shell), WindowEventDispatchResult::Accepted);
}

/// In the second connection: a notebook made, deleted and purged before it was
/// ever sent, which leaves a queued change with no row behind it.
fn orphan_a_change(other: &Store) {
    let notebook = other.create_notebook("x").unwrap();
    other.delete_notebook(notebook.id).unwrap();
    other.empty_trash().unwrap();
}

#[test]
fn closing_goes_through_even_behind_a_change_purged_before_it_was_sent() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, other) = with_a_note(&fake, true);
    orphan_a_change(&other);
    let inbox = other
        .notebooks()
        .unwrap()
        .into_iter()
        .find(|n| n.is_default)
        .unwrap();
    other.create_note(inbox.id).unwrap();

    assert_eq!(request_close(&shell), WindowEventDispatchResult::Accepted);
}

#[test]
fn closing_with_only_purged_unsent_changes_does_not_wait() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, other) = with_a_note(&fake, true);
    orphan_a_change(&other);

    assert_eq!(request_close(&shell), WindowEventDispatchResult::Accepted);
    shell.close();
    assert!(fake.with(|s| s.flushes.is_empty()));
}

#[test]
fn a_close_held_back_by_a_capture_does_not_let_the_window_go() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir, _other) = with_a_note(&fake, false);
    shell.change(|app| app.capture_signal().store(true, Ordering::SeqCst));
    shell.tick();
    press(&shell, &[], "idea");

    assert_eq!(request_close(&shell), WindowEventDispatchResult::Rejected);
}
