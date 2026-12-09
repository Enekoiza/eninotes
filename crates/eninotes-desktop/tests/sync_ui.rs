mod common;

use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

use common::{
    TestStore,
    ui::{UiTest, commands, request_close, start, start_with},
};
use eframe::egui::{Key, Modifiers, ViewportCommand, ViewportId};
use egui_kittest::kittest::{NodeT, Queryable};
use eninotes_desktop::{
    store::{Settled, Store},
    strings,
    sync::{DeviceRequest, McpError, SignIn, SignInError, SyncService},
};
use eninotes_proto::DeviceInfo;
use eninotes_sync::{Failure, Status};

#[derive(Default)]
struct Shared {
    status: Option<Status>,
    signed_in: bool,
    sync_now: usize,
    local_changes: usize,
    focused: usize,
    /// How long each flush was allowed to take.
    flushes: Vec<Duration>,
    sign_ins: Vec<SignIn>,
    sign_in_error: Option<fn() -> SignInError>,
    /// The outcome of the attempt that was started, until it is polled.
    pending: Option<Result<(), SignInError>>,
    /// While set, the attempt is still going.
    hold: bool,
    signed_out: usize,
    updates: bool,
    downloading: Option<usize>,
    devices: Vec<DeviceInfo>,
    device_requests: Vec<DeviceRequest>,
    device_answer: bool,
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
    fn window_focused(&self) {
        self.with(|s| s.focused += 1);
    }
    fn flush(&self, wait: Duration) {
        self.with(|s| s.flushes.push(wait));
    }
    fn sign_in(&mut self, request: &SignIn) {
        self.with(|s| {
            s.sign_ins.push(request.clone());
            s.pending = Some(match s.sign_in_error {
                Some(error) => Err(error()),
                None => Ok(()),
            });
        });
    }
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        self.with(|s| {
            if s.hold {
                return None;
            }
            let outcome = s.pending.take();
            if matches!(outcome, Some(Ok(()))) {
                s.signed_in = true;
            }
            outcome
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
    fn downloading(&self) -> Option<usize> {
        self.with(|s| s.downloading)
    }
    fn devices(&mut self, request: DeviceRequest) {
        self.with(|s| {
            s.device_requests.push(request);
            s.device_answer = true;
        });
    }
    fn poll_devices(&mut self) -> Option<Result<Vec<DeviceInfo>, McpError>> {
        self.with(|s| std::mem::take(&mut s.device_answer).then(|| Ok(s.devices.clone())))
    }
}

fn app_with(fake: &Fake) -> UiTest {
    app_on(TestStore::new(), fake)
}

fn app_on(test: TestStore, fake: &Fake) -> UiTest {
    let service = fake.clone();
    start_with(test, move |app| app.with_sync(Box::new(service)))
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
            Status::Error(Failure::Rejected(500)),
            strings::sync_error(Failure::Rejected(500)),
        ),
        (
            Status::Error(Failure::Store),
            strings::sync_error(Failure::Store),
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
            || SignInError::Failed(Failure::Store),
            strings::sign_in_failed(Failure::Store),
        ),
        (
            || SignInError::Failed(Failure::Credentials),
            strings::sign_in_failed(Failure::Credentials),
        ),
        (
            || SignInError::Replaced,
            strings::SIGN_IN_REPLACED.to_owned(),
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
fn failures_read_in_spanish() {
    assert_eq!(
        strings::sync_error(Failure::Rejected(409)),
        "Error de sincronización: el servidor ha rechazado la petición (código 409)"
    );
    assert_eq!(
        strings::sign_in_failed(Failure::Store),
        "No se ha podido iniciar sesión: no se han podido leer o guardar las notas en este equipo"
    );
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

const WHEN: &str = "2026-12-05T11:00:00.000Z";

fn pull_of(
    notebooks: Vec<eninotes_proto::NotebookRow>,
    notes: Vec<eninotes_proto::NoteRow>,
    rev: i64,
) -> eninotes_proto::PullResponse {
    eninotes_proto::PullResponse {
        notebooks,
        notes,
        next_since: rev,
        has_more: false,
    }
}

fn note_row(
    id: uuid::Uuid,
    notebook: uuid::Uuid,
    title: &str,
    rev: i64,
) -> eninotes_proto::NoteRow {
    eninotes_proto::NoteRow {
        id: id.to_string(),
        notebook_id: notebook.to_string(),
        title: title.into(),
        body: "cuerpo".into(),
        position: "80".into(),
        pinned: false,
        origin: "desktop".into(),
        created_at: WHEN.into(),
        updated_at: WHEN.into(),
        deleted_at: None,
        rev,
    }
}

fn open_title(ui: &UiTest) -> Option<String> {
    ui.get_by_label(strings::TITLE_FIELD)
        .accesskit_node()
        .value()
        .map(|v| v.to_owned())
}

#[test]
fn a_pulled_edit_replaces_the_open_note_without_unsaved_changes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.note(inbox, "local", "cuerpo");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    settle_all(&other);
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);
    ui.get_by_label("local").click();
    ui.run();
    assert_eq!(open_title(&ui).as_deref(), Some("local"));

    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(note, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.run();

    assert_eq!(open_title(&ui).as_deref(), Some("remota"));
}

#[test]
fn typed_text_saved_after_a_pull_keeps_the_seen_revision_as_base() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.note(inbox, "local", "");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    settle_all(&other);
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);
    ui.get_by_label("local").click();
    ui.run();

    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::BODY_FIELD).type_text("tecleado");
    ui.step();
    assert!(other.pending_changes(200).unwrap().is_empty());

    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(note, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.step();
    ui.get_by_label(strings::NEW_NOTE).click();
    ui.run();

    let pending = other.pending_changes(200).unwrap();
    let mine = pending
        .iter()
        .find(|c| c.id == note.to_string())
        .expect("the typed text was saved");
    assert_eq!(mine.base_rev, Some(1));
}

/// The change waiting for a note, as the sync would take it.
fn pending_of(store: &Store, id: uuid::Uuid) -> Option<eninotes_proto::Change> {
    store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .find(|c| c.id == id.to_string())
}

/// The server answered the pending change of a note with a conflict copy.
fn settle_as_conflict_copy(store: &Store, id: uuid::Uuid) {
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

#[test]
fn an_open_note_follows_the_winning_text_once_its_stale_save_became_a_conflict_copy() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.note(inbox, "local", "cuerpo");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    settle_all(&other);
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);
    ui.get_by_label("local").click();
    ui.run();

    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::BODY_FIELD).type_text("tecleado");
    ui.step();

    // A pull brings another text while the typing is still unsaved.
    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(note, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.step();

    for _ in 0..4 {
        ui.step();
    }
    assert_eq!(pending_of(&other, note).unwrap().base_rev, Some(1));

    // A refresh with nothing unsaved must not take the winner's revision.
    fake.with(|s| s.updates = true);
    ui.step();

    settle_as_conflict_copy(&other, note);
    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(note, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.run();

    assert_eq!(open_title(&ui).as_deref(), Some("remota"));
}

#[test]
fn typing_through_a_pulled_conflict_never_saves_over_the_winning_text() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let note = test.note(inbox, "local", "cuerpo");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    settle_all(&other);
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);
    ui.get_by_label("local").click();
    ui.run();

    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::BODY_FIELD).type_text("tecleado");
    ui.step();

    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(note, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.get_by_label(strings::BODY_FIELD).type_text("más");
    ui.step();

    for _ in 0..4 {
        ui.step();
    }
    assert_eq!(pending_of(&other, note).unwrap().base_rev, Some(1));

    ui.get_by_label(strings::BODY_FIELD).type_text("más");
    ui.step();
    fake.with(|s| s.updates = true);
    ui.get_by_label(strings::BODY_FIELD).type_text("más");
    ui.step();

    settle_as_conflict_copy(&other, note);
    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(note, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.get_by_label(strings::BODY_FIELD).type_text("más");
    ui.step();

    for _ in 0..4 {
        ui.step();
    }
    let pending = pending_of(&other, note).expect("the typed text was saved");
    assert_eq!(pending.base_rev, Some(1));
}

#[test]
fn a_new_notes_text_saved_after_a_pull_is_sent_from_revision_zero() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);
    ui.get_by_label(strings::NEW_NOTE).click();
    ui.run();
    ui.get_by_label(strings::TITLE_FIELD).type_text("nueva");
    ui.step();
    let id = ui.state().selected().expect("the new note is open");

    settle_all(&other);
    other
        .apply_pull(&pull_of(
            Vec::new(),
            vec![note_row(id, inbox, "remota", 2)],
            2,
        ))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.step();

    for _ in 0..4 {
        ui.step();
    }
    assert_eq!(pending_of(&other, id).unwrap().base_rev, Some(0));
}

#[test]
fn when_the_servers_inbox_replaces_the_local_one_the_board_follows() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "previa", "");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);

    let server_inbox = uuid::Uuid::now_v7();
    let book = eninotes_proto::NotebookRow {
        id: server_inbox.to_string(),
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
        .apply_pull(&pull_of(vec![book], Vec::new(), 1))
        .unwrap();
    fake.with(|s| s.updates = true);
    ui.run();
    assert!(ui.query_by_label_contains("previa").is_some());

    ui.get_by_label(strings::NEW_NOTE).click();
    ui.run();
    assert!(ui.query_by_label_contains(strings::ERROR).is_none());
    assert_eq!(ui.state().board().notes().len(), 2);
}

#[test]
fn an_http_address_is_refused_before_contacting_the_server() {
    let fake = Fake::default();
    let mut ui = app_with(&fake);
    ui.get_by_label(strings::SIGN_IN).click();
    ui.run();
    type_into(&mut ui, strings::SERVER_URL, "http://notas.example.com");
    type_into(&mut ui, strings::EMAIL, "yo@example.com");
    type_into(&mut ui, strings::PASSWORD, "secreto");
    type_into(&mut ui, strings::DEVICE_NAME, "Portátil");
    ui.get_by_label(strings::SIGN_IN_BUTTON).click();
    ui.run();

    assert!(ui.query_by_label(strings::SIGN_IN_INSECURE).is_some());
    assert!(fake.with(|s| s.sign_ins.is_empty()));
}

#[test]
fn while_signing_in_the_dialog_says_so_and_cannot_send_again() {
    let fake = Fake::default();
    fake.with(|s| s.hold = true);
    let mut ui = app_with(&fake);
    ui.get_by_label(strings::SIGN_IN).click();
    ui.run();
    fill_in(&mut ui);
    ui.get_by_label(strings::SIGN_IN_BUTTON).click();
    ui.run();

    assert!(
        ui.get_by_label(strings::SIGNING_IN)
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        ui.get_by_label(strings::CANCEL)
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(fake.with(|s| s.sign_ins.len()), 1);

    fake.with(|s| s.hold = false);
    ui.run();
    assert!(ui.query_by_label(strings::SIGNING_IN).is_none());
    assert!(ui.query_by_label(strings::SYNC_NOW).is_some());
}

#[test]
fn reordering_tells_the_sync_to_follow() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Segunda", "");
    test.note(inbox, "Primera", "");
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_on(test, &fake);
    // A click opens the card and gives it the focus the arrows need.
    ui.get_by_label("Primera").click();
    ui.run();
    let before = fake.with(|s| s.local_changes);

    ui.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
    ui.run();

    assert!(fake.with(|s| s.local_changes) > before);
}

fn two_devices() -> Fake {
    let fake = Fake::signed_in(Status::Synced);
    let device = |id: &str, name: &str, current| DeviceInfo {
        id: id.into(),
        name: name.into(),
        created_at: 1_790_000_000,
        last_seen_at: 1_790_000_000,
        revoked: false,
        current,
    };
    fake.with(|s| {
        s.devices = vec![
            device("a", "Sobremesa", true),
            device("b", "Portátil", false),
        ]
    });
    fake
}

#[test]
fn the_devices_are_listed_and_only_another_one_can_be_revoked() {
    let fake = two_devices();
    let mut ui = app_with(&fake);

    ui.get_by_label(strings::DEVICES).click();
    ui.run();

    assert!(ui.query_by_label_contains("Sobremesa").is_some());
    assert!(ui.query_by_label_contains("Portátil").is_some());
    assert_eq!(ui.query_all_by_label(strings::REVOKE_DEVICE).count(), 1);
    assert_eq!(
        fake.with(|s| s.device_requests.clone()),
        [DeviceRequest::Load]
    );
}

#[test]
fn revoking_a_device_asks_first() {
    let fake = two_devices();
    let mut ui = app_with(&fake);
    ui.get_by_label(strings::DEVICES).click();
    ui.run();

    ui.get_by_label(strings::REVOKE_DEVICE).click();
    ui.run();
    assert_eq!(fake.with(|s| s.device_requests.len()), 1);
    ui.get_by_label(strings::REVOKE_DEVICE_CONFIRM).click();
    ui.run();

    assert_eq!(
        fake.with(|s| s.device_requests.last().cloned()),
        Some(DeviceRequest::Revoke("b".into()))
    );
}

#[test]
fn the_first_download_shows_how_far_it_has_got() {
    let fake = Fake::signed_in(Status::Syncing);
    fake.with(|s| s.downloading = Some(1500));

    let ui = app_with(&fake);

    assert!(ui.query_by_label(&strings::downloading(1500)).is_some());
}

/// What the window says about having the focus, then one frame.
fn set_focus(ui: &mut UiTest, focused: bool) {
    ui.input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .focused = Some(focused);
    ui.step();
}

#[test]
fn coming_back_to_the_window_tells_the_sync() {
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_with(&fake);
    set_focus(&mut ui, false);

    set_focus(&mut ui, true);

    assert_eq!(fake.with(|s| s.focused), 1);
}

#[test]
fn staying_focused_or_leaving_tells_the_sync_nothing() {
    let fake = Fake::signed_in(Status::Synced);
    let mut ui = app_with(&fake);
    // The window opens with the focus: the sync has just started by itself.
    set_focus(&mut ui, true);
    set_focus(&mut ui, true);
    set_focus(&mut ui, false);
    set_focus(&mut ui, false);

    assert_eq!(fake.with(|s| s.focused), 0);
}

/// An app on an Inbox with the note "local", and a second connection to it.
fn app_with_a_note(fake: &Fake, sent: bool) -> (UiTest, Store) {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "local", "");
    let other = Store::open(&test.dir.path().join("eninotes.db")).unwrap();
    if sent {
        settle_all(&other);
    }
    (app_on(test, fake), other)
}

#[test]
fn closing_with_unsent_changes_sends_them_first() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, _other) = app_with_a_note(&fake, false);

    ui.state_mut().close();

    assert_eq!(fake.with(|s| s.flushes.clone()), [Duration::from_secs(3)]);
}

#[test]
fn closing_saves_the_open_text_before_sending_it() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, other) = app_with_a_note(&fake, true);
    ui.get_by_label("local").click();
    ui.run();
    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::BODY_FIELD).type_text("tecleado");
    ui.step();
    assert!(other.pending_changes(200).unwrap().is_empty());

    ui.state_mut().close();

    assert!(!other.pending_changes(200).unwrap().is_empty());
    assert_eq!(fake.with(|s| s.flushes.len()), 1);
}

#[test]
fn closing_with_nothing_to_send_does_not_wait() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, _other) = app_with_a_note(&fake, true);

    ui.state_mut().close();

    assert!(fake.with(|s| s.flushes.is_empty()));
}

#[test]
fn closing_without_a_session_does_not_wait() {
    let fake = Fake::default();
    let (mut ui, _other) = app_with_a_note(&fake, false);

    ui.state_mut().close();

    assert!(fake.with(|s| s.flushes.is_empty()));
}

#[test]
fn closing_with_unsent_changes_hides_the_window_first() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, _other) = app_with_a_note(&fake, false);

    request_close(&mut ui);

    let asked = commands(&ui);
    assert!(asked.contains(&ViewportCommand::Visible(false)));
    assert!(!asked.contains(&ViewportCommand::CancelClose));
}

#[test]
fn closing_with_nothing_to_send_keeps_the_window_until_it_ends() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, _other) = app_with_a_note(&fake, true);

    request_close(&mut ui);

    assert!(!commands(&ui).contains(&ViewportCommand::Visible(false)));
}

/// In the second connection: a notebook made, deleted and purged before it was
/// ever sent, which leaves a queued change with no row behind it.
fn orphan_a_change(other: &Store) {
    let notebook = other.create_notebook("x").unwrap();
    other.delete_notebook(notebook.id).unwrap();
    other.empty_trash().unwrap();
}

#[test]
fn closing_hides_the_window_even_behind_a_change_purged_before_it_was_sent() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, other) = app_with_a_note(&fake, true);
    orphan_a_change(&other);
    let inbox = other
        .notebooks()
        .unwrap()
        .into_iter()
        .find(|n| n.is_default)
        .unwrap();
    other.create_note(inbox.id).unwrap();

    request_close(&mut ui);

    assert!(commands(&ui).contains(&ViewportCommand::Visible(false)));
}

#[test]
fn closing_with_only_purged_unsent_changes_keeps_the_window() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, other) = app_with_a_note(&fake, true);
    orphan_a_change(&other);

    request_close(&mut ui);

    assert!(!commands(&ui).contains(&ViewportCommand::Visible(false)));
    ui.state_mut().close();
    assert!(fake.with(|s| s.flushes.is_empty()));
}

#[test]
fn a_close_held_back_by_a_capture_does_not_hide_the_window() {
    let fake = Fake::signed_in(Status::Synced);
    let (mut ui, _other) = app_with_a_note(&fake, false);
    ui.state().capture_signal().store(true, Ordering::SeqCst);
    ui.step();
    ui.run();
    ui.get_by_label(strings::CAPTURE_BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::CAPTURE_BODY_FIELD)
        .type_text("idea");
    ui.step();

    request_close(&mut ui);

    let asked = commands(&ui);
    assert!(asked.contains(&ViewportCommand::CancelClose));
    assert!(!asked.contains(&ViewportCommand::Visible(false)));
}
