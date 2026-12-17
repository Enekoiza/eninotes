//! The sync in the Slint window: its bar, what it brings and what goes out.

mod common;

use common::{
    TestStore,
    shell::{activate, select, shell_with, shown, type_into},
    sql,
    sync_fake::Fake,
};
use eninotes_desktop::{
    slint_ui::SlintApp,
    store::{Settled, Store},
    strings,
};
use eninotes_proto::{NoteRow, PullResponse};
use eninotes_sync::{Failure, Status};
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
