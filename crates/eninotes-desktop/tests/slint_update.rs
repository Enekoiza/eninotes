//! Offering a new version and installing it, in the Slint window.

mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{
    TestStore, body_of,
    shell::{activate, press, select, shell_with, shown, type_into},
    sql,
    update_fake::{Fake, Now},
};
use eninotes_desktop::{slint_ui::SlintApp, strings, update::UpdateState};
use jiff::SignedDuration;
use slint::platform::Key;

fn with_updates(test: TestStore, fake: &Fake) -> (SlintApp, tempfile::TempDir) {
    let (service, source) = (fake.clone(), Now::new().source());
    shell_with(test, move |app| app.with_updates(Box::new(service), source))
}

fn available() -> UpdateState {
    UpdateState::Available {
        version: "0.2.0".into(),
    }
}

#[test]
fn an_available_update_is_announced() {
    let fake = Fake::in_state(UpdateState::Idle);
    let (shell, _dir) = with_updates(TestStore::new(), &fake);
    assert!(!shown(&shell, strings::UPDATE_INSTALL));

    fake.with(|s| s.state = available());
    shell.tick();

    assert!(shown(&shell, &strings::update_available("0.2.0")));
    assert!(shown(&shell, strings::UPDATE_INSTALL));
}

#[test]
fn a_failed_install_can_be_retried() {
    let fake = Fake::in_state(UpdateState::Failed);
    let (shell, _dir) = with_updates(TestStore::new(), &fake);
    assert!(shown(&shell, strings::UPDATE_FAILED));

    activate(&shell, strings::UPDATE_RETRY);

    assert_eq!(fake.with(|s| s.installs), 1);
    assert!(shown(&shell, strings::UPDATE_INSTALLING));
}

#[test]
fn installing_saves_first() {
    let test = TestStore::new();
    test.note(test.inbox(), "Abierta", "");
    let fake = Fake::in_state(available());
    let (shell, dir) = with_updates(test, &fake);
    fake.with(|s| s.db = Some(dir.path().to_owned()));
    select(&shell, "Abierta");
    type_into(&shell, strings::BODY_FIELD, "tecleado");

    activate(&shell, strings::UPDATE_INSTALL);
    assert_eq!(fake.with(|s| s.installs), 1);
    // The download has finished.
    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();

    assert_eq!(
        fake.with(|s| s.body_at_finish.clone()).as_deref(),
        Some("tecleado")
    );
}

const FULL_DISK: &str = "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
     BEGIN SELECT RAISE(ABORT, 'disk full'); END";

/// Two notes, the second one open.
fn with_open_note(fake: &Fake) -> (SlintApp, tempfile::TempDir) {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Otra", "");
    test.note(inbox, "Abierta", "");
    let (shell, dir) = with_updates(test, fake);
    fake.with(|s| s.db = Some(dir.path().to_owned()));
    select(&shell, "Abierta");
    (shell, dir)
}

/// Lets the autosave fire, then takes in what came of it.
fn autosave(shell: &SlintApp) {
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
}

#[test]
fn no_update_shows_nothing() {
    let (shell, _dir) = with_updates(TestStore::new(), &Fake::in_state(UpdateState::Idle));
    shell.tick();

    assert!(!shown(&shell, strings::UPDATE_INSTALL));
    assert!(!shown(&shell, strings::UPDATE_FAILED));
    assert!(!shown(&shell, strings::UPDATE_INSTALLING));
}

#[test]
fn an_app_without_an_updater_shows_nothing() {
    let (shell, _dir) = shell_with(TestStore::new(), |app| app);
    shell.tick();

    assert!(!shown(&shell, strings::UPDATE_INSTALL));
}

#[test]
fn pressing_install_saves_the_open_note_first() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_open_note(&fake);
    type_into(&shell, strings::BODY_FIELD, "sin guardar");
    assert_eq!(body_of(dir.path(), "Abierta"), "");

    activate(&shell, strings::UPDATE_INSTALL);

    assert_eq!(body_of(dir.path(), "Abierta"), "sin guardar");
    assert_eq!(fake.with(|s| s.installs), 1);
    assert!(shown(&shell, strings::UPDATE_INSTALLING));
}

#[test]
fn text_typed_during_the_download_is_saved_before_installing() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_open_note(&fake);
    type_into(&shell, strings::BODY_FIELD, "antes");
    activate(&shell, strings::UPDATE_INSTALL);
    assert_eq!(fake.with(|s| s.installs), 1);
    assert_eq!(body_of(dir.path(), "Abierta"), "antes");

    type_into(&shell, strings::BODY_FIELD, " durante");
    // The autosave has not fired yet.
    assert!(!body_of(dir.path(), "Abierta").contains("durante"));

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();

    assert_eq!(fake.with(|s| s.finishes), 1);
    let body = fake.with(|s| s.body_at_finish.clone());
    assert!(body.unwrap().contains("durante"));
}

#[test]
fn the_install_waits_while_the_note_cannot_be_saved() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_open_note(&fake);
    activate(&shell, strings::UPDATE_INSTALL);
    sql(dir.path(), FULL_DISK);
    type_into(&shell, strings::BODY_FIELD, "no cabe");

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();

    assert_eq!(fake.with(|s| s.finishes), 0);
    assert!(shown(&shell, strings::UPDATE_UNSAVED));

    sql(dir.path(), "DROP TRIGGER full_disk");
    autosave(&shell);

    assert_eq!(fake.with(|s| s.finishes), 1);
    let body = fake.with(|s| s.body_at_finish.clone());
    assert!(body.unwrap().contains("no cabe"));
}

#[test]
fn the_unsaved_notice_goes_once_the_note_is_saved() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_open_note(&fake);
    activate(&shell, strings::UPDATE_INSTALL);
    sql(dir.path(), FULL_DISK);
    type_into(&shell, strings::BODY_FIELD, "no cabe");

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();

    assert_eq!(fake.with(|s| s.finishes), 0);
    assert!(shown(&shell, strings::UPDATE_UNSAVED));

    sql(dir.path(), "DROP TRIGGER full_disk");
    autosave(&shell);

    assert_eq!(fake.with(|s| s.finishes), 1);

    fake.with(|s| s.state = UpdateState::Failed);
    shell.tick();

    assert!(shown(&shell, strings::UPDATE_FAILED));
    assert!(!shown(&shell, strings::UPDATE_UNSAVED));
}

#[test]
fn the_install_waits_while_a_capture_has_text() {
    let fake = Fake::in_state(UpdateState::Installing);
    let (shell, dir) = with_updates(TestStore::new(), &fake);
    // What the global hotkey does.
    shell.change(|app| app.capture_signal().store(true, Ordering::SeqCst));
    shell.tick();
    type_into(&shell, strings::CAPTURE_BODY_FIELD, "idea");

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();

    assert_eq!(fake.with(|s| s.finishes), 0);
    assert!(shown(&shell, strings::CAPTURE_BODY_FIELD));

    press(&shell, &[Key::Control], Key::Return);
    shell.tick();

    assert_eq!(fake.with(|s| s.finishes), 1);
    assert_eq!(body_of(dir.path(), ""), "idea");
}

/// An open note that cannot be saved, with its failed autosave already shown.
fn with_failing_note(fake: &Fake) -> (SlintApp, tempfile::TempDir) {
    let (shell, dir) = with_open_note(fake);
    sql(dir.path(), FULL_DISK);
    type_into(&shell, strings::BODY_FIELD, "no cabe");
    autosave(&shell);
    assert!(shown(&shell, strings::DISMISS));
    (shell, dir)
}

#[test]
fn install_is_not_started_if_saving_fails() {
    let fake = Fake::in_state(available());
    let (shell, _dir) = with_failing_note(&fake);

    activate(&shell, strings::UPDATE_INSTALL);
    shell.tick();

    assert_eq!(fake.with(|s| s.installs), 0);
    assert!(shown(&shell, strings::UPDATE_UNSAVED));
}

#[test]
fn the_unsaved_notice_goes_once_install_can_save() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_failing_note(&fake);

    activate(&shell, strings::UPDATE_INSTALL);
    shell.tick();

    assert_eq!(fake.with(|s| s.installs), 0);
    assert!(shown(&shell, strings::UPDATE_UNSAVED));

    sql(dir.path(), "DROP TRIGGER full_disk");
    activate(&shell, strings::UPDATE_INSTALL);
    shell.tick();

    assert_eq!(fake.with(|s| s.installs), 1);
    assert!(!shown(&shell, strings::UPDATE_UNSAVED));
}

#[test]
fn the_unsaved_notice_goes_once_the_autosave_recovers() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_failing_note(&fake);
    activate(&shell, strings::UPDATE_INSTALL);
    shell.tick();
    assert!(shown(&shell, strings::UPDATE_UNSAVED));

    sql(dir.path(), "DROP TRIGGER full_disk");
    autosave(&shell);

    assert_eq!(body_of(dir.path(), "Abierta"), "no cabe");
    assert_eq!(fake.with(|s| s.installs), 0);
    assert!(!shown(&shell, strings::UPDATE_UNSAVED));
}

#[test]
fn the_unsaved_notice_goes_when_no_install_waits() {
    let fake = Fake::in_state(available());
    let (shell, dir) = with_open_note(&fake);
    activate(&shell, strings::UPDATE_INSTALL);
    sql(dir.path(), FULL_DISK);
    type_into(&shell, strings::BODY_FIELD, "no cabe");
    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();
    assert!(shown(&shell, strings::UPDATE_UNSAVED));

    fake.with(|s| s.state = UpdateState::Idle);
    shell.tick();

    // Still unsaved: the notice went because nothing waits, not because of a save.
    assert_eq!(body_of(dir.path(), "Abierta"), "");
    assert!(!shown(&shell, strings::UPDATE_UNSAVED));
}

#[test]
fn the_check_runs_at_startup_and_every_24_hours() {
    let fake = Fake::in_state(UpdateState::Idle);
    let now = Now::new();
    let (service, source) = (fake.clone(), now.source());
    let (shell, _dir) = shell_with(TestStore::new(), move |app| {
        app.with_updates(Box::new(service), source)
    });
    shell.tick();
    assert_eq!(fake.with(|s| s.checks), 1);

    now.advance(SignedDuration::from_mins(23 * 60 + 59));
    shell.tick();
    assert_eq!(fake.with(|s| s.checks), 1);

    now.advance(SignedDuration::from_mins(2));
    shell.tick();
    assert_eq!(fake.with(|s| s.checks), 2);

    shell.tick();
    assert_eq!(fake.with(|s| s.checks), 2);
}
