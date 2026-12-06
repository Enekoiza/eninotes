mod common;

use std::sync::{Arc, Mutex};

use common::{
    TestStore,
    ui::{UiTest, start, start_with},
};
use egui_kittest::kittest::{NodeT, Queryable};
use eninotes_desktop::{
    store::Store,
    strings,
    sync::{SignIn, SignInError, SyncService},
};
use eninotes_sync::Status;

#[derive(Default)]
struct Shared {
    status: Option<Status>,
    signed_in: bool,
    sync_now: usize,
    local_changes: usize,
    sign_ins: Vec<SignIn>,
    sign_in_error: Option<fn() -> SignInError>,
    signed_out: usize,
    updates: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Shared>>);

impl Fake {
    fn signed_in(status: Status) -> Self {
        let fake = Self::default();
        {
            let mut shared = fake.0.lock().unwrap();
            shared.signed_in = true;
            shared.status = Some(status);
        }
        fake
    }

    fn with<T>(&self, read: impl FnOnce(&mut Shared) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }
}

impl SyncService for Fake {
    fn status(&self) -> Status {
        self.with(|s| s.status.clone().unwrap_or(Status::Synced))
    }
    fn is_signed_in(&self) -> bool {
        self.with(|s| s.signed_in)
    }
    fn sync_now(&self) {
        self.with(|s| s.sync_now += 1);
    }
    fn local_change(&self) {
        self.with(|s| s.local_changes += 1);
    }
    fn sign_in(&mut self, request: &SignIn) -> Result<(), SignInError> {
        self.with(|s| {
            s.sign_ins.push(request.clone());
            match s.sign_in_error {
                Some(error) => Err(error()),
                None => {
                    s.signed_in = true;
                    Ok(())
                }
            }
        })
    }
    fn sign_out(&mut self) {
        self.with(|s| {
            s.signed_in = false;
            s.signed_out += 1;
        });
    }
    fn take_updates(&self) -> bool {
        self.with(|s| std::mem::take(&mut s.updates))
    }
}

fn app_with(fake: &Fake) -> UiTest {
    let service = fake.clone();
    start_with(TestStore::new(), move |app| {
        app.with_sync(Box::new(service))
    })
}

/// The text box under a label: the label itself is shown above it.
fn type_into(ui: &mut UiTest, field: &str, text: &str) {
    ui.get_all_by_label(field).last().unwrap().focus();
    ui.run();
    ui.get_all_by_label(field).last().unwrap().type_text(text);
    ui.run();
}

fn fill_in(ui: &mut UiTest) {
    type_into(ui, strings::SERVER_URL, "https://notas.example.com");
    type_into(ui, strings::EMAIL, "yo@example.com");
    type_into(ui, strings::PASSWORD, "secreto");
    type_into(ui, strings::DEVICE_NAME, "Portátil");
}

#[test]
fn an_app_without_sync_shows_nothing_about_it() {
    let ui = start(TestStore::new());
    assert!(ui.query_by_label(strings::SYNC_NOW).is_none());
    assert!(ui.query_by_label(strings::SIGN_IN).is_none());
}

#[test]
fn the_status_bar_shows_each_state() {
    for (status, text) in [
        (Status::Synced, strings::SYNC_SYNCED.to_owned()),
        (Status::Syncing, strings::SYNC_SYNCING.to_owned()),
        (Status::Offline, strings::SYNC_OFFLINE.to_owned()),
        (Status::SignedOut, strings::SYNC_SIGNED_OUT.to_owned()),
        (
            Status::Error("el servidor respondió 500".into()),
            strings::sync_error("el servidor respondió 500"),
        ),
    ] {
        let fake = Fake::signed_in(status);
        let ui = app_with(&fake);
        assert!(ui.query_by_label(&text).is_some(), "missing {text}");
    }
}

#[test]
fn sync_now_asks_for_a_round() {
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_with(&fake);
    ui.get_by_label(strings::SYNC_NOW).click();
    ui.run();
    assert_eq!(fake.with(|s| s.sync_now), 1);
}

#[test]
fn without_a_session_the_bar_offers_to_sign_in_and_not_to_sync() {
    let fake = Fake::default();
    let ui = app_with(&fake);
    assert!(ui.query_by_label(strings::SIGN_IN).is_some());
    assert!(ui.query_by_label(strings::SYNC_NOW).is_none());
}

#[test]
fn signing_in_needs_every_field_and_sends_what_was_typed() {
    let fake = Fake::default();
    let mut ui = app_with(&fake);
    ui.get_by_label(strings::SIGN_IN).click();
    ui.run();
    assert!(
        ui.get_by_label(strings::SIGN_IN_BUTTON)
            .accesskit_node()
            .is_disabled()
    );

    fill_in(&mut ui);
    ui.get_by_label(strings::SIGN_IN_BUTTON).click();
    ui.run();

    let sent = fake.with(|s| s.sign_ins.clone());
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].server_url, "https://notas.example.com");
    assert_eq!(sent[0].email, "yo@example.com");
    assert_eq!(sent[0].password, "secreto");
    assert_eq!(sent[0].device_name, "Portátil");
    // It worked: the dialog is gone and the bar offers to sync.
    assert!(ui.query_by_label(strings::SIGN_IN_BUTTON).is_none());
    assert!(ui.query_by_label(strings::SYNC_NOW).is_some());
}

#[test]
fn a_refused_sign_in_says_why_and_keeps_the_dialog() {
    for (error, message) in [
        (
            (|| SignInError::Rejected) as fn() -> SignInError,
            strings::SIGN_IN_REFUSED.to_owned(),
        ),
        (|| SignInError::Offline, strings::SIGN_IN_OFFLINE.to_owned()),
        (
            || SignInError::Other("sin rastro".into()),
            strings::sign_in_failed("sin rastro"),
        ),
    ] {
        let fake = Fake::default();
        fake.with(|s| s.sign_in_error = Some(error));
        let mut ui = app_with(&fake);
        ui.get_by_label(strings::SIGN_IN).click();
        ui.run();
        fill_in(&mut ui);
        ui.get_by_label(strings::SIGN_IN_BUTTON).click();
        ui.run();
        assert!(ui.query_by_label(&message).is_some(), "missing {message}");
        assert!(ui.query_by_label(strings::SIGN_IN_BUTTON).is_some());
    }
}

#[test]
fn signing_out_goes_back_to_offering_to_sign_in() {
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_with(&fake);
    ui.get_by_label(strings::SIGN_OUT).click();
    ui.run();
    assert_eq!(fake.with(|s| s.signed_out), 1);
    assert!(ui.query_by_label(strings::SIGN_IN).is_some());
}

#[test]
fn a_local_edit_tells_the_sync_to_follow() {
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_with(&fake);
    let before = fake.with(|s| s.local_changes);
    ui.get_by_label(strings::NEW_NOTE).click();
    ui.run();
    assert!(fake.with(|s| s.local_changes) > before);
}

#[test]
fn what_a_round_brings_appears_without_telling_the_sync_about_it() {
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_with(&fake);
    let before = fake.with(|s| s.local_changes);

    // Another connection, as the sync thread has, adds a note.
    let path = ui.dir.path().join("eninotes.db");
    let other = Store::open(&path).unwrap();
    let inbox = other.notebooks().unwrap()[0].id;
    other.create_note_with(inbox, "Llegó por sync", "").unwrap();
    fake.with(|s| s.updates = true);
    ui.run();

    assert!(ui.query_by_label_contains("Llegó por sync").is_some());
    assert_eq!(fake.with(|s| s.local_changes), before);
}
