//! Offering a new version and installing it (NFR-16), with a stand-in for
//! the updater.

mod common;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering},
};

use common::{
    TestStore, body_of, sql,
    ui::{UiTest, start_with},
};
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use eninotes_desktop::{
    strings,
    update::{UpdateService, UpdateState},
};
use jiff::{SignedDuration, Timestamp};

struct Shared {
    state: UpdateState,
    checks: usize,
    installs: usize,
    finishes: usize,
    body_at_finish: Option<String>,
    db: Option<PathBuf>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Shared>>);

impl Fake {
    fn in_state(state: UpdateState) -> Self {
        Self(Arc::new(Mutex::new(Shared {
            state,
            checks: 0,
            installs: 0,
            finishes: 0,
            body_at_finish: None,
            db: None,
        })))
    }

    fn with<T>(&self, read: impl FnOnce(&mut Shared) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }
}

impl UpdateService for Fake {
    fn state(&self) -> UpdateState {
        self.with(|s| s.state.clone())
    }
    fn check(&self) {
        self.with(|s| s.checks += 1);
    }
    fn install(&self) {
        self.with(|s| {
            s.installs += 1;
            s.state = UpdateState::Installing;
        });
    }
    fn finish_install(&self) {
        let db = self.with(|s| {
            s.finishes += 1;
            s.db.clone()
        });
        let body = db.map(|dir| body_of(&dir, "Abierta"));
        self.with(|s| {
            if body.is_some() {
                s.body_at_finish = body;
            }
            s.state = UpdateState::Installing;
        });
    }
}

/// A clock the tests move by hand.
#[derive(Clone)]
struct Now(Arc<Mutex<Timestamp>>);

impl Now {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(
            "2026-12-06T10:00:00Z".parse().unwrap(),
        )))
    }

    fn advance(&self, by: SignedDuration) {
        *self.0.lock().unwrap() += by;
    }

    fn source(&self) -> Box<dyn Fn() -> Timestamp> {
        let time = self.0.clone();
        Box::new(move || *time.lock().unwrap())
    }
}

fn app_with(test: TestStore, fake: &Fake, now: &Now) -> UiTest {
    let (service, source) = (fake.clone(), now.source());
    start_with(test, move |app| app.with_updates(Box::new(service), source))
}

fn available() -> UpdateState {
    UpdateState::Available {
        version: "0.2.0".into(),
    }
}

/// Two notes, the first one open.
fn with_open_note(fake: &Fake) -> UiTest {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Otra", "");
    test.note(inbox, "Abierta", "");
    let mut ui = app_with(test, fake, &Now::new());
    ui.get_by_label("Abierta").click();
    ui.run();
    fake.with(|s| s.db = Some(ui.dir.path().to_owned()));
    ui
}

fn type_body(ui: &mut UiTest, text: &str) {
    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::BODY_FIELD).type_text(text);
    ui.step();
}

fn stored_body(ui: &UiTest) -> String {
    let app = ui.state();
    let inbox = app.board().notes()[0].notebook_id;
    let notes = app.store().notes(inbox).unwrap();
    notes
        .into_iter()
        .find(|n| n.title == "Abierta")
        .unwrap()
        .body
}

const FULL_DISK: &str = "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
     BEGIN SELECT RAISE(ABORT, 'disk full'); END";

#[test]
fn no_update_shows_nothing() {
    let mut ui = app_with(
        TestStore::new(),
        &Fake::in_state(UpdateState::Idle),
        &Now::new(),
    );
    ui.run();

    assert!(ui.query_by_label(strings::UPDATE_INSTALL).is_none());
    assert!(ui.query_by_label(strings::UPDATE_FAILED).is_none());
    assert!(ui.query_by_label(strings::UPDATE_INSTALLING).is_none());
}

#[test]
fn an_app_without_an_updater_shows_nothing() {
    let mut ui = common::ui::start(TestStore::new());
    ui.run();

    assert!(ui.query_by_label(strings::UPDATE_INSTALL).is_none());
}

#[test]
fn an_available_version_is_offered_in_the_status_bar() {
    let mut ui = app_with(TestStore::new(), &Fake::in_state(available()), &Now::new());
    ui.run();

    ui.get_by_label(&strings::update_available("0.2.0"));
    ui.get_by_label(strings::UPDATE_INSTALL);
}

#[test]
fn pressing_install_saves_the_open_note_first() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    type_body(&mut ui, "sin guardar");
    assert_eq!(stored_body(&ui), "");

    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run();

    assert_eq!(stored_body(&ui), "sin guardar");
    assert_eq!(fake.with(|s| s.installs), 1);
    ui.get_by_label(strings::UPDATE_INSTALLING);
}

#[test]
fn text_typed_during_the_download_is_saved_before_installing() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    type_body(&mut ui, "antes");
    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run();
    assert_eq!(fake.with(|s| s.installs), 1);
    assert_eq!(stored_body(&ui), "antes");

    type_body(&mut ui, " durante");
    // Only two steps: the autosave has not fired yet.
    assert!(!stored_body(&ui).contains("durante"));

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    ui.step();

    assert_eq!(fake.with(|s| s.finishes), 1);
    let body = fake.with(|s| s.body_at_finish.clone());
    assert!(body.unwrap().contains("durante"));
}

#[test]
fn the_install_waits_while_the_note_cannot_be_saved() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run();
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "no cabe");

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.finishes), 0);
    ui.get_by_label(strings::UPDATE_UNSAVED);

    sql(ui.dir.path(), "DROP TRIGGER full_disk");
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.finishes), 1);
    let body = fake.with(|s| s.body_at_finish.clone());
    assert!(body.unwrap().contains("no cabe"));
}

#[test]
fn the_unsaved_notice_goes_once_the_note_is_saved() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run();
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "no cabe");

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.finishes), 0);
    ui.get_by_label(strings::UPDATE_UNSAVED);

    sql(ui.dir.path(), "DROP TRIGGER full_disk");
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.finishes), 1);

    fake.with(|s| s.state = UpdateState::Failed);
    ui.run();

    ui.get_by_label(strings::UPDATE_FAILED);
    assert!(ui.query_by_label(strings::UPDATE_UNSAVED).is_none());
}

#[test]
fn the_install_waits_while_a_capture_has_text() {
    let fake = Fake::in_state(UpdateState::Installing);
    let mut ui = app_with(TestStore::new(), &fake, &Now::new());
    ui.run();
    // What the global hotkey does.
    ui.state().capture_signal().store(true, Ordering::SeqCst);
    ui.step();
    ui.run();
    ui.get_by_label(strings::CAPTURE_BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::CAPTURE_BODY_FIELD)
        .type_text("idea");
    ui.step();

    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.finishes), 0);
    ui.get_by_label(strings::CAPTURE_BODY_FIELD);

    ui.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    ui.run();

    assert_eq!(fake.with(|s| s.finishes), 1);
    let app = ui.state();
    let inbox = app.store().notebooks().unwrap()[0].id;
    let notes = app.store().notes(inbox).unwrap();
    assert!(notes.iter().any(|n| n.body == "idea"));
}

#[test]
fn install_is_not_started_if_saving_fails() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "no cabe");
    // The failed autosave shows its error first, which moves the button.
    ui.run_steps(5);
    ui.get_by_label(strings::DISMISS);

    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.installs), 0);
    ui.get_by_label(strings::UPDATE_UNSAVED);
}

#[test]
fn the_unsaved_notice_goes_once_install_can_save() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "no cabe");
    // The failed autosave shows its error first, which moves the button.
    ui.run_steps(5);
    ui.get_by_label(strings::DISMISS);

    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.installs), 0);
    ui.get_by_label(strings::UPDATE_UNSAVED);

    sql(ui.dir.path(), "DROP TRIGGER full_disk");
    ui.run_steps(3);
    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run_steps(3);

    assert_eq!(fake.with(|s| s.installs), 1);
    assert!(ui.query_by_label(strings::UPDATE_UNSAVED).is_none());
}

#[test]
fn the_unsaved_notice_goes_once_the_autosave_recovers() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "no cabe");
    // The failed autosave shows its error first, which moves the button.
    ui.run_steps(5);
    ui.get_by_label(strings::DISMISS);
    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run_steps(3);
    ui.get_by_label(strings::UPDATE_UNSAVED);

    sql(ui.dir.path(), "DROP TRIGGER full_disk");
    ui.run_steps(3);

    assert_eq!(stored_body(&ui), "no cabe");
    assert_eq!(fake.with(|s| s.installs), 0);
    assert!(ui.query_by_label(strings::UPDATE_UNSAVED).is_none());
}

#[test]
fn the_unsaved_notice_goes_when_no_install_waits() {
    let fake = Fake::in_state(available());
    let mut ui = with_open_note(&fake);
    ui.get_by_label(strings::UPDATE_INSTALL).click();
    ui.run();
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "no cabe");
    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    ui.run_steps(3);
    ui.get_by_label(strings::UPDATE_UNSAVED);

    fake.with(|s| s.state = UpdateState::Idle);
    ui.run_steps(2);

    // Still unsaved: the notice went because nothing waits, not because of a save.
    assert_eq!(stored_body(&ui), "");
    assert!(ui.query_by_label(strings::UPDATE_UNSAVED).is_none());
}

#[test]
fn a_failed_install_is_reported_and_can_be_retried() {
    let fake = Fake::in_state(UpdateState::Failed);
    let mut ui = app_with(TestStore::new(), &fake, &Now::new());
    ui.run();

    ui.get_by_label(strings::UPDATE_FAILED);
    ui.get_by_label(strings::UPDATE_RETRY).click();
    ui.run();

    assert_eq!(fake.with(|s| s.installs), 1);
    ui.get_by_label(strings::UPDATE_INSTALLING);
}

#[test]
fn the_check_runs_at_startup_and_every_24_hours() {
    let fake = Fake::in_state(UpdateState::Idle);
    let now = Now::new();
    let mut ui = app_with(TestStore::new(), &fake, &now);
    ui.run();
    assert_eq!(fake.with(|s| s.checks), 1);

    now.advance(SignedDuration::from_mins(23 * 60 + 59));
    ui.step();
    assert_eq!(fake.with(|s| s.checks), 1);

    now.advance(SignedDuration::from_mins(2));
    ui.step();
    assert_eq!(fake.with(|s| s.checks), 2);

    ui.step();
    assert_eq!(fake.with(|s| s.checks), 2);
}
