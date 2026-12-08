//! One round of sync between a desktop store and the real server (SRS 6).

mod common;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use common::{EMAIL, PASSWORD, TestApp};
use eninotes_proto::{
    Group, LoginRequest, NotebookRow, PullResponse, PushRequest, PushResponse, TokenResponse,
};
use eninotes_store::Store;
use eninotes_sync::{
    Api, CredentialStore, Engine, Error, Failure, Handover, HttpApi, MemoryCredentials, Result,
    Sessions,
};
use tempfile::TempDir;
use tokio::runtime::Runtime;

struct Pc<A: Api> {
    store: Store,
    engine: Engine<A, MemoryCredentials>,
    _dir: TempDir,
}

impl Pc<HttpApi> {
    fn sign_in(app: &TestApp, name: &str) -> Self {
        Self::with_api(HttpApi::new(&app.url("")), name)
    }
}

impl<A: Api> Pc<A> {
    fn with_api(api: A, name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
        let mut engine = Engine::new(api, MemoryCredentials::default());
        engine
            .login(
                &store,
                &LoginRequest {
                    email: EMAIL.into(),
                    password: PASSWORD.into(),
                    device_name: name.into(),
                },
            )
            .unwrap();
        Self {
            store,
            engine,
            _dir: dir,
        }
    }

    fn sync(&mut self) -> Result<eninotes_sync::Summary> {
        self.engine.sync_once(&self.store)
    }

    fn titles(&self) -> Vec<String> {
        let mut titles = Vec::new();
        for book in self.store.notebooks().unwrap() {
            for note in self.store.notes(book.id).unwrap() {
                titles.push(note.title);
            }
        }
        titles.sort();
        titles
    }
}

fn start() -> (Runtime, TestApp) {
    let runtime = Runtime::new().unwrap();
    let app = runtime.block_on(TestApp::start());
    (runtime, app)
}

#[test]
fn a_sync_sends_what_is_queued_and_a_second_device_receives_it() {
    let (_runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    let inbox = first.store.notebooks().unwrap()[0].id;
    let note = first.store.create_note(inbox).unwrap();
    first.store.update_note(note.id, "hola", "mundo").unwrap();
    first.sync().unwrap();
    assert!(first.store.pending_changes(200).unwrap().is_empty());
    assert!(first.store.note_rev(note.id).unwrap().is_some());

    let mut second = Pc::sign_in(&app, "dos");
    second.sync().unwrap();
    assert_eq!(second.titles(), ["hola"]);
    // One Inbox on each PC, and it is the same one.
    let a = first.store.notebooks().unwrap();
    let b = second.store.notebooks().unwrap();
    assert_eq!(a.len(), 1);
    assert_eq!(a, b);
}

#[test]
fn many_notes_travel_in_several_pages() {
    let (_runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    let inbox = first.store.notebooks().unwrap()[0].id;
    let notes: Vec<_> = (0..650)
        .map(|i| (format!("nota {i:03}"), String::new()))
        .collect();
    first.store.create_notes(inbox, notes).unwrap();
    first.sync().unwrap();

    let mut second = Pc::sign_in(&app, "dos");
    second.sync().unwrap();
    assert_eq!(second.titles().len(), 650);
}

/// Sends the push for real but drops the answer, as a timeout would.
struct LosesOneAnswer<'a> {
    inner: HttpApi,
    lose: &'a Cell<bool>,
}

impl Api for LosesOneAnswer<'_> {
    fn login(&self, request: &LoginRequest) -> Result<TokenResponse> {
        self.inner.login(request)
    }
    fn refresh(&self, refresh_token: &str) -> Result<TokenResponse> {
        self.inner.refresh(refresh_token)
    }
    fn push(&self, access_token: &str, request: &PushRequest) -> Result<PushResponse> {
        let answer = self.inner.push(access_token, request)?;
        if self.lose.replace(false) {
            return Err(Error::Offline("timed out".into()));
        }
        Ok(answer)
    }
    fn pull(&self, token: &str, since: i64, limit: u32, resync: bool) -> Result<PullResponse> {
        self.inner.pull(token, since, limit, resync)
    }
}

#[test]
fn a_push_whose_answer_was_lost_is_not_applied_twice() {
    let (_runtime, app) = start();
    let lose = Cell::new(false);
    let mut first = Pc::with_api(
        LosesOneAnswer {
            inner: HttpApi::new(&app.url("")),
            lose: &lose,
        },
        "uno",
    );
    let inbox = first.store.notebooks().unwrap()[0].id;
    let note = first.store.create_note(inbox).unwrap();
    first.store.update_note(note.id, "una sola", "").unwrap();

    lose.set(true);
    assert!(matches!(first.sync(), Err(Error::Offline(_))));
    // Nothing was settled, so the same changes go out again.
    assert!(!first.store.pending_changes(200).unwrap().is_empty());
    first.sync().unwrap();
    assert!(first.store.pending_changes(200).unwrap().is_empty());
    assert!(first.store.note_rev(note.id).unwrap().is_some());

    let mut second = Pc::sign_in(&app, "dos");
    second.sync().unwrap();
    assert_eq!(second.titles(), ["una sola"]);
}

#[test]
fn without_a_network_the_changes_stay_queued() {
    let (_runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    first.sync().unwrap();
    let inbox = first.store.notebooks().unwrap()[0].id;
    first.store.create_note(inbox).unwrap();

    // The same device, with the server gone.
    let mut offline = Engine::new(
        HttpApi::new("http://127.0.0.1:9"),
        MemoryCredentials::default(),
    );
    offline.credentials().save("a token").unwrap();
    assert!(matches!(
        offline.sync_once(&first.store),
        Err(Error::Offline(_))
    ));
    assert_eq!(first.store.pending_changes(200).unwrap().len(), 1);
}

#[test]
fn a_device_that_is_not_signed_in_does_not_sync() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
    let mut engine = Engine::new(
        HttpApi::new("http://127.0.0.1:9"),
        MemoryCredentials::default(),
    );
    assert!(matches!(engine.sync_once(&store), Err(Error::NotSignedIn)));
}

#[test]
fn a_revoked_device_stops_but_keeps_its_notes_and_its_queue() {
    let (runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    first.sync().unwrap();
    let inbox = first.store.notebooks().unwrap()[0].id;
    first.store.create_note(inbox).unwrap();

    let other = runtime.block_on(app.login("otro"));
    runtime.block_on(async {
        let devices: Vec<(String,)> = sqlx::query_as("SELECT id FROM devices WHERE name = 'uno'")
            .fetch_all(&app.db.pool)
            .await
            .unwrap();
        let response = app
            .delete(
                &format!("/v1/devices/{}", devices[0].0),
                &other.access_token,
            )
            .await;
        assert_eq!(response.status().as_u16(), 204);
    });
    assert!(matches!(first.sync(), Err(Error::Unauthorized)));
    assert_eq!(first.store.pending_changes(200).unwrap().len(), 1);
    assert_eq!(first.store.notes(inbox).unwrap().len(), 1);
}

#[test]
fn syncing_with_a_fresh_engine_rotates_and_saves_the_refresh_token() {
    let (_runtime, app) = start();
    let first = Pc::sign_in(&app, "uno");
    let before = first.engine.credentials().load().unwrap().unwrap();
    // A restart: the stored token is all that is left.
    let mut engine = Engine::new(HttpApi::new(&app.url("")), MemoryCredentials::default());
    engine.credentials().save(&before).unwrap();
    engine.sync_once(&first.store).unwrap();
    let after = engine.credentials().load().unwrap().unwrap();
    assert_ne!(before, after);
}

#[test]
fn a_gone_answer_makes_a_full_resync_that_drops_what_the_server_no_longer_has() {
    let (runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    let inbox = first.store.notebooks().unwrap()[0].id;
    let doomed = first.store.create_note(inbox).unwrap();
    first.store.update_note(doomed.id, "borrada", "").unwrap();
    let kept = first.store.create_note(inbox).unwrap();
    first.store.update_note(kept.id, "se queda", "").unwrap();
    first.sync().unwrap();
    // The next round brings its own changes back, so it has pulled something.
    first.sync().unwrap();

    // The server purges one note, and the device is too far behind to be told.
    runtime.block_on(async {
        sqlx::query("DELETE FROM notes WHERE title = 'borrada'")
            .execute(&app.db.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE rev_counter SET purged_rev = 1000000")
            .execute(&app.db.pool)
            .await
            .unwrap();
    });
    // And a change made here meanwhile must not be lost.
    let new = first.store.create_note(inbox).unwrap();
    first.store.update_note(new.id, "nueva", "").unwrap();
    first.sync().unwrap();

    assert_eq!(first.titles(), ["nueva", "se queda"]);
    assert!(first.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn an_edit_after_a_lost_create_answer_still_reaches_the_server() {
    let (_runtime, app) = start();
    let lose = Cell::new(false);
    let mut first = Pc::with_api(
        LosesOneAnswer {
            inner: HttpApi::new(&app.url("")),
            lose: &lose,
        },
        "uno",
    );
    let inbox = first.store.notebooks().unwrap()[0].id;
    let note = first.store.create_note(inbox).unwrap();

    lose.set(true);
    assert!(matches!(first.sync(), Err(Error::Offline(_))));
    // Typed after the create went out, before its answer was known.
    first.store.update_note(note.id, "dos", "").unwrap();
    first.sync().unwrap();
    assert!(first.store.pending_changes(200).unwrap().is_empty());

    let mut second = Pc::sign_in(&app, "dos");
    second.sync().unwrap();
    assert_eq!(second.titles(), ["dos"]);
}

type Hook = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

/// Sends the push for real, then runs a hook before the answer is handed back,
/// as an edit made while the request was on the way.
struct RunsDuringPush {
    inner: HttpApi,
    during: Hook,
    sent: Rc<RefCell<Vec<PushRequest>>>,
}

impl Api for RunsDuringPush {
    fn login(&self, request: &LoginRequest) -> Result<TokenResponse> {
        self.inner.login(request)
    }
    fn refresh(&self, refresh_token: &str) -> Result<TokenResponse> {
        self.inner.refresh(refresh_token)
    }
    fn push(&self, access_token: &str, request: &PushRequest) -> Result<PushResponse> {
        self.sent.borrow_mut().push(request.clone());
        let answer = self.inner.push(access_token, request)?;
        let hook = self.during.borrow_mut().take();
        if let Some(hook) = hook {
            hook();
        }
        Ok(answer)
    }
    fn pull(&self, token: &str, since: i64, limit: u32, resync: bool) -> Result<PullResponse> {
        self.inner.pull(token, since, limit, resync)
    }
}

#[test]
fn a_pin_made_while_an_edited_text_was_on_the_way_sends_only_the_pin() {
    let (_runtime, app) = start();
    let during: Hook = Rc::new(RefCell::new(None));
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut first = Pc::with_api(
        RunsDuringPush {
            inner: HttpApi::new(&app.url("")),
            during: during.clone(),
            sent: sent.clone(),
        },
        "uno",
    );
    let inbox = first.store.notebooks().unwrap()[0].id;
    let note = first.store.create_note(inbox).unwrap();
    first.sync().unwrap();
    first.store.update_note(note.id, "uno", "").unwrap();

    let path = first._dir.path().join("eninotes.db");
    let id = note.id;
    *during.borrow_mut() = Some(Box::new(move || {
        let other = Store::open(&path).unwrap();
        other.set_pinned(id, true).unwrap();
    }));
    first.sync().unwrap();

    let sent = sent.borrow();
    let id = note.id.to_string();
    let groups_of = |request: &PushRequest| {
        request
            .changes
            .iter()
            .find(|change| change.id == id)
            .map(|change| change.groups.clone())
    };
    let texts: Vec<_> = sent.iter().filter_map(groups_of).collect();
    let last = texts.last().unwrap();
    assert_eq!(*last, [Group::Flags { pinned: true }]);
    let before = &texts[texts.len() - 2];
    assert!(before.contains(&Group::Content {
        title: "uno".into(),
        body: String::new()
    }));
    assert!(first.store.pending_changes(200).unwrap().is_empty());
}

/// Answers pulls from a script and records how it was asked; nothing else.
struct ScriptedPulls<'a> {
    answers: std::cell::RefCell<Vec<Result<PullResponse>>>,
    asked: &'a std::cell::RefCell<Vec<(i64, bool)>>,
}

impl Api for ScriptedPulls<'_> {
    fn login(&self, _: &LoginRequest) -> Result<TokenResponse> {
        unreachable!("no login in this test")
    }
    fn refresh(&self, _: &str) -> Result<TokenResponse> {
        Ok(TokenResponse {
            access_token: "access".into(),
            refresh_token: "refresh".into(),
            expires_in: 900,
            device_id: "device".into(),
        })
    }
    fn push(&self, _: &str, _: &PushRequest) -> Result<PushResponse> {
        unreachable!("nothing is queued")
    }
    fn pull(&self, _: &str, since: i64, _: u32, resync: bool) -> Result<PullResponse> {
        self.asked.borrow_mut().push((since, resync));
        self.answers.borrow_mut().remove(0)
    }
}

fn page(next_since: i64, has_more: bool) -> PullResponse {
    PullResponse {
        notebooks: Vec::new(),
        notes: Vec::new(),
        next_since,
        has_more,
    }
}

#[test]
fn an_interrupted_resync_starts_again_from_the_beginning() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
    // Not the first round: a pull has been made before.
    store.set_sync_value("last_pulled_rev", "5").unwrap();
    // Settle the Inbox, so that nothing is queued.
    let queued = store.pending_changes(200).unwrap();
    let settled: Vec<_> = queued
        .iter()
        .map(|c| eninotes_store::Settled {
            change_id: c.change_id.clone(),
            entity: c.entity,
            id: c.id.clone(),
            rev: Some(1),
            content: None,
        })
        .collect();
    store.settle_pushed(&settled).unwrap();

    let asked = std::cell::RefCell::new(Vec::new());
    let api = ScriptedPulls {
        answers: std::cell::RefCell::new(vec![
            Err(Error::Gone),
            Ok(page(10, true)),
            Err(Error::Offline("gone away".into())),
            Ok(page(10, false)),
        ]),
        asked: &asked,
    };
    let credentials = MemoryCredentials::default();
    credentials.save("stored").unwrap();
    let mut engine = Engine::new(api, credentials);

    assert!(matches!(engine.sync_once(&store), Err(Error::Offline(_))));
    engine.sync_once(&store).unwrap();
    assert_eq!(
        *asked.borrow(),
        [(5, false), (0, true), (10, true), (0, true)]
    );
}

/// Refuses every push that holds the change `bad`, with `status`, and applies
/// any other one; records how many changes each push held.
struct RefusesOne<'a> {
    bad: String,
    status: u16,
    detail: &'static str,
    pushes: &'a std::cell::RefCell<Vec<usize>>,
    pulls: &'a Cell<usize>,
    next_rev: Cell<i64>,
}

impl Api for RefusesOne<'_> {
    fn login(&self, _: &LoginRequest) -> Result<TokenResponse> {
        unreachable!("no login in this test")
    }
    fn refresh(&self, _: &str) -> Result<TokenResponse> {
        Ok(tokens("device"))
    }
    fn push(&self, _: &str, request: &PushRequest) -> Result<PushResponse> {
        self.pushes.borrow_mut().push(request.changes.len());
        if request.changes.iter().any(|change| change.id == self.bad) {
            return Err(Error::Rejected {
                status: self.status,
                detail: self.detail.into(),
            });
        }
        let results = request
            .changes
            .iter()
            .map(|change| {
                let rev = self.next_rev.get();
                self.next_rev.set(rev + 1);
                eninotes_proto::ChangeResult {
                    change_id: change.change_id.clone(),
                    outcome: eninotes_proto::Outcome::Applied,
                    rev,
                }
            })
            .collect();
        Ok(PushResponse { results })
    }
    fn pull(&self, _: &str, _: i64, _: u32, _: bool) -> Result<PullResponse> {
        self.pulls.set(self.pulls.get() + 1);
        Ok(page(1, false))
    }
}

fn tokens(device: &str) -> TokenResponse {
    TokenResponse {
        access_token: "access".into(),
        refresh_token: "refresh".into(),
        expires_in: 900,
        device_id: device.into(),
    }
}

/// A store with its Inbox and three notes, all queued, that has pulled before.
fn store_with_three_notes() -> (TempDir, Store, [uuid::Uuid; 3]) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
    store.set_sync_value("last_pulled_rev", "1").unwrap();
    let inbox = store.notebooks().unwrap()[0].id;
    let notes = [(); 3].map(|()| store.create_note(inbox).unwrap().id);
    (dir, store, notes)
}

fn engine_for<A: Api>(api: A) -> Engine<A, MemoryCredentials> {
    let credentials = MemoryCredentials::default();
    credentials.save("stored").unwrap();
    Engine::new(api, credentials)
}

/// Answers pulls from a script, then with nothing new; applies every push, or
/// fails them all.
struct ScriptedRound {
    pulls: RefCell<Vec<PullResponse>>,
    push_fails: bool,
    next_rev: Cell<i64>,
}

impl Api for ScriptedRound {
    fn login(&self, _: &LoginRequest) -> Result<TokenResponse> {
        unreachable!("no login in this test")
    }
    fn refresh(&self, _: &str) -> Result<TokenResponse> {
        Ok(tokens("device"))
    }
    fn push(&self, _: &str, request: &PushRequest) -> Result<PushResponse> {
        if self.push_fails {
            return Err(Error::Offline("timed out".into()));
        }
        let results = request
            .changes
            .iter()
            .map(|change| {
                let rev = self.next_rev.get();
                self.next_rev.set(rev + 1);
                eninotes_proto::ChangeResult {
                    change_id: change.change_id.clone(),
                    outcome: eninotes_proto::Outcome::Applied,
                    rev,
                }
            })
            .collect();
        Ok(PushResponse { results })
    }
    fn pull(&self, _: &str, since: i64, _: u32, _: bool) -> Result<PullResponse> {
        let mut pulls = self.pulls.borrow_mut();
        if pulls.is_empty() {
            return Ok(page(since, false));
        }
        Ok(pulls.remove(0))
    }
}

fn deleted_notebook(id: uuid::Uuid, rev: i64) -> NotebookRow {
    let when = "2026-12-05T11:00:00.000Z";
    NotebookRow {
        id: id.to_string(),
        name: "libro".into(),
        position: "80".into(),
        color: None,
        is_default: false,
        created_at: when.into(),
        updated_at: when.into(),
        deleted_at: Some(when.into()),
        rev,
    }
}

/// A store with two notebooks of one note each, nothing queued, that has pulled
/// before.
fn store_with_two_notebooks() -> (TempDir, Store, [uuid::Uuid; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
    let books = ["A", "B"].map(|name| {
        let book = store.create_notebook(name).unwrap().id;
        store.create_note_with(book, "dentro", "").unwrap();
        book
    });
    let settled: Vec<_> = store
        .pending_changes(200)
        .unwrap()
        .iter()
        .map(|c| eninotes_store::Settled {
            change_id: c.change_id.clone(),
            entity: c.entity,
            id: c.id.clone(),
            rev: Some(1),
            content: None,
        })
        .collect();
    store.settle_pushed(&settled).unwrap();
    store.set_sync_value("last_pulled_rev", "5").unwrap();
    (dir, store, books)
}

#[test]
fn a_delete_brought_by_the_pull_after_a_restore_is_restored_too() {
    let (_dir, store, [a, b]) = store_with_two_notebooks();
    let mut engine = engine_for(ScriptedRound {
        pulls: RefCell::new(vec![
            PullResponse {
                notebooks: vec![deleted_notebook(a, 6)],
                ..page(6, false)
            },
            PullResponse {
                notebooks: vec![deleted_notebook(b, 8)],
                ..page(8, false)
            },
        ]),
        push_fails: false,
        next_rev: Cell::new(10),
    });

    let summary = engine.sync_once(&store).unwrap();

    let books: Vec<_> = store.notebooks().unwrap().iter().map(|n| n.id).collect();
    assert!(books.contains(&a));
    assert!(books.contains(&b));
    assert_eq!(summary.restored, 2);
}

#[test]
fn a_restore_is_reported_even_if_the_round_then_fails() {
    let (_dir, store, [a, _]) = store_with_two_notebooks();
    let mut engine = engine_for(ScriptedRound {
        pulls: RefCell::new(vec![PullResponse {
            notebooks: vec![deleted_notebook(a, 6)],
            ..page(6, false)
        }]),
        push_fails: true,
        next_rev: Cell::new(10),
    });
    let heard = Arc::new(Mutex::new(0));
    let record = heard.clone();
    engine.on_restore(move |restored| *record.lock().unwrap() += restored);

    assert!(matches!(engine.sync_once(&store), Err(Error::Offline(_))));

    assert_eq!(*heard.lock().unwrap(), 1);
    assert!(store.notebooks().unwrap().iter().any(|n| n.id == a));
}

#[test]
fn a_change_the_server_refuses_does_not_hold_back_the_others() {
    let (_dir, store, [a, b, c]) = store_with_three_notes();
    let pushes = std::cell::RefCell::new(Vec::new());
    let pulls = Cell::new(0);
    let mut engine = engine_for(RefusesOne {
        bad: b.to_string(),
        status: 409,
        detail: "change 0: a row with this id already exists",
        pushes: &pushes,
        pulls: &pulls,
        next_rev: Cell::new(10),
    });

    let Err(Error::Refused { cause, summary }) = engine.sync_once(&store) else {
        panic!("the round should report the refusal");
    };
    assert!(matches!(*cause, Error::Rejected { status: 409, .. }));
    assert_eq!(summary.pushed, 3);
    assert_eq!(*pushes.borrow(), [4, 1, 1, 1, 1]);
    assert_eq!(pulls.get(), 1);

    let left: Vec<_> = store
        .pending_changes(200)
        .unwrap()
        .into_iter()
        .map(|change| change.id)
        .collect();
    assert_eq!(left, [b.to_string()]);
    assert!(store.note_rev(a).unwrap().is_some());
    assert!(store.note_rev(c).unwrap().is_some());
}

#[test]
fn a_busy_server_is_not_asked_change_by_change() {
    let (_dir, store, [_, b, _]) = store_with_three_notes();
    let pushes = std::cell::RefCell::new(Vec::new());
    let pulls = Cell::new(0);
    let mut engine = engine_for(RefusesOne {
        bad: b.to_string(),
        status: 429,
        detail: "change 0: a row with this id already exists",
        pushes: &pushes,
        pulls: &pulls,
        next_rev: Cell::new(10),
    });

    assert!(matches!(
        engine.sync_once(&store),
        Err(Error::Rejected { status: 429, .. })
    ));

    assert_eq!(*pushes.borrow(), [4]);
    assert_eq!(store.pending_changes(200).unwrap().len(), 4);
}

#[test]
fn a_refused_change_does_not_stop_the_later_batches() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
    store.set_sync_value("last_pulled_rev", "1").unwrap();
    let inbox = store.notebooks().unwrap()[0].id;
    let bad = store.create_note(inbox).unwrap().id;
    let more: Vec<_> = (0..249)
        .map(|i| (format!("nota {i:03}"), String::new()))
        .collect();
    store.create_notes(inbox, more).unwrap();
    assert_eq!(store.pending_changes(500).unwrap().len(), 251);

    let pushes = std::cell::RefCell::new(Vec::new());
    let pulls = Cell::new(0);
    let mut engine = engine_for(RefusesOne {
        bad: bad.to_string(),
        status: 409,
        detail: "change 0: a row with this id already exists",
        pushes: &pushes,
        pulls: &pulls,
        next_rev: Cell::new(10),
    });

    let Err(Error::Refused { cause, summary }) = engine.sync_once(&store) else {
        panic!("the round should report the refusal");
    };
    assert!(matches!(*cause, Error::Rejected { status: 409, .. }));
    assert_eq!(summary.pushed, 250);
    let left: Vec<_> = store
        .pending_changes(500)
        .unwrap()
        .into_iter()
        .map(|change| change.id)
        .collect();
    assert_eq!(left, [bad.to_string()]);
    let pushes = pushes.borrow();
    assert_eq!(pushes.len(), 202);
    assert_eq!(pushes[0], 200);
    assert_eq!(*pushes.last().unwrap(), 51);
    assert_eq!(pulls.get(), 1);
}

#[test]
fn a_refusal_that_names_no_change_is_not_sent_change_by_change() {
    let (_dir, store, [_, b, _]) = store_with_three_notes();
    let pushes = std::cell::RefCell::new(Vec::new());
    let pulls = Cell::new(0);
    let mut engine = engine_for(RefusesOne {
        bad: b.to_string(),
        status: 404,
        detail: "",
        pushes: &pushes,
        pulls: &pulls,
        next_rev: Cell::new(10),
    });

    assert!(matches!(
        engine.sync_once(&store),
        Err(Error::Rejected { status: 404, .. })
    ));

    assert_eq!(*pushes.borrow(), [4]);
    assert_eq!(pulls.get(), 0);
    assert_eq!(store.pending_changes(200).unwrap().len(), 4);
}

#[test]
fn the_server_names_the_change_it_refuses() {
    let (_runtime, app) = start();
    let pc = Pc::sign_in(&app, "uno");
    let inbox = pc.store.notebooks().unwrap()[0].id;
    pc.store.create_note(inbox).unwrap();
    let mut change = pc.store.pending_changes(1).unwrap().remove(0);
    let api = HttpApi::new(&app.url(""));
    let tokens = api
        .login(&LoginRequest {
            email: EMAIL.into(),
            password: PASSWORD.into(),
            device_name: "dos".into(),
        })
        .unwrap();
    api.push(
        &tokens.access_token,
        &PushRequest {
            changes: vec![change.clone()],
        },
    )
    .unwrap();

    // The same row created again, as a new change.
    change.change_id = uuid::Uuid::now_v7().to_string();
    let refused = api.push(
        &tokens.access_token,
        &PushRequest {
            changes: vec![change],
        },
    );

    let Err(Error::Rejected {
        status: 409,
        detail,
    }) = refused
    else {
        panic!("the server should refuse with a 409");
    };
    assert!(detail.starts_with("change 0: "), "{detail}");
}

/// Answers every push with no result at all.
struct AnswersNothing;

impl Api for AnswersNothing {
    fn login(&self, _: &LoginRequest) -> Result<TokenResponse> {
        unreachable!("no login in this test")
    }
    fn refresh(&self, _: &str) -> Result<TokenResponse> {
        Ok(tokens("device"))
    }
    fn push(&self, _: &str, _: &PushRequest) -> Result<PushResponse> {
        Ok(PushResponse {
            results: Vec::new(),
        })
    }
    fn pull(&self, _: &str, _: i64, _: u32, _: bool) -> Result<PullResponse> {
        Ok(page(1, false))
    }
}

#[test]
fn a_push_the_server_answers_with_nothing_is_unexpected() {
    let (_dir, store, _) = store_with_three_notes();
    let mut engine = engine_for(AnswersNothing);

    let Err(error) = engine.sync_once(&store) else {
        panic!("an empty answer is a failure");
    };

    assert!(matches!(error, Error::Unanswered));
    assert_eq!(error.failure(), Failure::Unexpected);
}

/// Answers a login from a script; nothing else is reachable.
struct LoginOnly {
    answer: RefCell<Option<Result<TokenResponse>>>,
}

impl LoginOnly {
    fn new(answer: Result<TokenResponse>) -> Self {
        Self {
            answer: RefCell::new(Some(answer)),
        }
    }
}

impl Api for LoginOnly {
    fn login(&self, _: &LoginRequest) -> Result<TokenResponse> {
        self.answer.borrow_mut().take().expect("one login")
    }
    fn refresh(&self, _: &str) -> Result<TokenResponse> {
        unreachable!("a sign-in does not refresh")
    }
    fn push(&self, _: &str, _: &PushRequest) -> Result<PushResponse> {
        unreachable!("a sign-in does not push")
    }
    fn pull(&self, _: &str, _: i64, _: u32, _: bool) -> Result<PullResponse> {
        unreachable!("a sign-in does not pull")
    }
}

struct SharedCredentials(Arc<MemoryCredentials>);

impl CredentialStore for SharedCredentials {
    fn load(&self) -> Result<Option<String>> {
        self.0.load()
    }
    fn save(&self, refresh_token: &str) -> Result<()> {
        self.0.save(refresh_token)
    }
    fn clear(&self) -> Result<()> {
        self.0.clear()
    }
}

fn login_request(email: &str) -> LoginRequest {
    LoginRequest {
        email: email.into(),
        password: "secret".into(),
        device_name: "pc".into(),
    }
}

/// A store that is signed in as `a@x`, and the session that signed in.
fn signed_in_store() -> (TempDir, Store, Sessions, u64) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
    store.begin_session("https://a", "a@x", "device-a").unwrap();
    let sessions = Sessions::default();
    let running = sessions.begin();
    (dir, store, sessions, running)
}

#[test]
fn a_refused_sign_in_leaves_the_running_session_and_its_token_alone() {
    let (_dir, store, sessions, running) = signed_in_store();
    let credentials = Arc::new(MemoryCredentials::default());
    credentials.save("old").unwrap();
    let rounds = Mutex::new(());

    let result = Engine::sign_in(
        LoginOnly::new(Err(Error::Unauthorized)),
        SharedCredentials(credentials.clone()),
        &Handover {
            sessions: &sessions,
            expected: running,
            rounds: &rounds,
            attempt: sessions.new_attempt(),
        },
        &store,
        "https://b",
        &login_request("b@x"),
    );

    assert!(matches!(result, Err(Error::Unauthorized)));
    assert!(sessions.is_current(running));
    assert_eq!(credentials.load().unwrap().as_deref(), Some("old"));
    assert_eq!(store.sync_value("account").unwrap().as_deref(), Some("a@x"));
}

/// Records which account the store held when the token was saved.
struct RecordsAccount {
    path: std::path::PathBuf,
    account_at_save: Rc<RefCell<Option<Option<String>>>>,
}

impl CredentialStore for RecordsAccount {
    fn load(&self) -> Result<Option<String>> {
        Ok(None)
    }
    fn save(&self, _: &str) -> Result<()> {
        let store = Store::open(&self.path).unwrap();
        *self.account_at_save.borrow_mut() = Some(store.sync_value("account").unwrap());
        Ok(())
    }
    fn clear(&self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn a_sign_in_records_the_account_before_it_keeps_the_new_token() {
    let (dir, store, sessions, running) = signed_in_store();
    let account_at_save = Rc::new(RefCell::new(None));
    let rounds = Mutex::new(());

    let result = Engine::sign_in(
        LoginOnly::new(Ok(tokens("device-b"))),
        RecordsAccount {
            path: dir.path().join("eninotes.db"),
            account_at_save: account_at_save.clone(),
        },
        &Handover {
            sessions: &sessions,
            expected: running,
            rounds: &rounds,
            attempt: sessions.new_attempt(),
        },
        &store,
        "https://b",
        &login_request("b@x"),
    );

    let Ok((_engine, session)) = result else {
        panic!("the sign-in should work");
    };
    assert_eq!(
        *account_at_save.borrow(),
        Some(Some("b@x".to_owned())),
        "the account is recorded before the token is kept"
    );
    assert_ne!(session, running);
    assert!(sessions.is_current(session));
    assert_eq!(
        store.sync_value("device_id").unwrap().as_deref(),
        Some("device-b")
    );
}

/// Cannot keep a token, but can forget one.
struct CannotSave(Rc<RefCell<Option<String>>>);

impl CredentialStore for CannotSave {
    fn load(&self) -> Result<Option<String>> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, _: &str) -> Result<()> {
        Err(Error::Credentials("the vault is locked".into()))
    }
    fn clear(&self) -> Result<()> {
        *self.0.borrow_mut() = None;
        Ok(())
    }
}

#[test]
fn a_sign_in_that_cannot_keep_its_token_leaves_no_token_behind() {
    let (_dir, store, sessions, running) = signed_in_store();
    let held = Rc::new(RefCell::new(Some("old".to_owned())));
    let rounds = Mutex::new(());

    let result = Engine::sign_in(
        LoginOnly::new(Ok(tokens("device-b"))),
        CannotSave(held.clone()),
        &Handover {
            sessions: &sessions,
            expected: running,
            rounds: &rounds,
            attempt: sessions.new_attempt(),
        },
        &store,
        "https://b",
        &login_request("b@x"),
    );

    assert!(matches!(result, Err(Error::Credentials(_))));
    assert_eq!(*held.borrow(), None);
    // The store was reset for b@x, which cannot be undone: the running session
    // ends and its token is cleared so that it never syncs another account's
    // store.
    assert_eq!(store.sync_value("account").unwrap().as_deref(), Some("b@x"));
    assert!(!sessions.is_current(running));
}

#[test]
fn a_sign_in_to_the_same_account_that_cannot_keep_its_token_changes_nothing() {
    let (_dir, store, sessions, running) = signed_in_store();
    let held = Rc::new(RefCell::new(Some("old".to_owned())));
    let rounds = Mutex::new(());

    let result = Engine::sign_in(
        LoginOnly::new(Ok(tokens("device-b"))),
        CannotSave(held.clone()),
        &Handover {
            sessions: &sessions,
            expected: running,
            rounds: &rounds,
            attempt: sessions.new_attempt(),
        },
        &store,
        "https://b",
        &login_request("a@x"),
    );

    assert!(matches!(result, Err(Error::Credentials(_))));
    assert_eq!(store.sync_value("account").unwrap().as_deref(), Some("a@x"));
    assert_eq!(
        store.sync_value("server_url").unwrap().as_deref(),
        Some("https://a")
    );
    assert_eq!(
        store.sync_value("device_id").unwrap().as_deref(),
        Some("device-a")
    );
    assert!(sessions.is_current(running));
    assert_eq!(held.borrow().as_deref(), Some("old"));
}

/// While it saves, a sign-out is started on another thread; it must wait.
struct SignsOutWhileSaving {
    sessions: Sessions,
    slipped: Rc<Cell<bool>>,
    done: Arc<AtomicBool>,
    worker: Rc<RefCell<Option<std::thread::JoinHandle<()>>>>,
}

impl CredentialStore for SignsOutWhileSaving {
    fn load(&self) -> Result<Option<String>> {
        Ok(None)
    }
    fn save(&self, _: &str) -> Result<()> {
        let sessions = self.sessions.clone();
        let done = self.done.clone();
        *self.worker.borrow_mut() = Some(std::thread::spawn(move || {
            sessions.end(|| {});
            done.store(true, Ordering::SeqCst);
        }));
        std::thread::sleep(std::time::Duration::from_millis(150));
        self.slipped.set(self.done.load(Ordering::SeqCst));
        Ok(())
    }
    fn clear(&self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn a_sign_out_cannot_slip_into_a_sign_in_that_is_taking_over() {
    let (_dir, store, sessions, running) = signed_in_store();
    let slipped = Rc::new(Cell::new(false));
    let worker = Rc::new(RefCell::new(None));
    let rounds = Mutex::new(());

    let result = Engine::sign_in(
        LoginOnly::new(Ok(tokens("device-b"))),
        SignsOutWhileSaving {
            sessions: sessions.clone(),
            slipped: slipped.clone(),
            done: Arc::new(AtomicBool::new(false)),
            worker: worker.clone(),
        },
        &Handover {
            sessions: &sessions,
            expected: running,
            rounds: &rounds,
            attempt: sessions.new_attempt(),
        },
        &store,
        "https://b",
        &login_request("b@x"),
    );

    let Ok((_engine, session)) = result else {
        panic!("the sign-in should work");
    };
    assert!(!slipped.get(), "the sign-out waited for the take-over");
    worker.borrow_mut().take().unwrap().join().unwrap();
    assert!(!sessions.is_current(session));
}

#[test]
fn an_abandoned_sign_in_changes_nothing() {
    let (_dir, store, sessions, running) = signed_in_store();
    let credentials = Arc::new(MemoryCredentials::default());
    credentials.save("old").unwrap();
    let rounds = Mutex::new(());
    let attempt = sessions.new_attempt();
    sessions.new_attempt();

    let result = Engine::sign_in(
        LoginOnly::new(Ok(tokens("device-b"))),
        SharedCredentials(credentials.clone()),
        &Handover {
            sessions: &sessions,
            expected: running,
            rounds: &rounds,
            attempt,
        },
        &store,
        "https://b",
        &login_request("b@x"),
    );

    assert!(matches!(result, Err(Error::NotSignedIn)));
    assert_eq!(store.sync_value("account").unwrap().as_deref(), Some("a@x"));
    assert!(sessions.is_current(running));
    assert_eq!(credentials.load().unwrap().as_deref(), Some("old"));
}

#[test]
fn a_sign_in_overtaken_by_a_sign_out_changes_nothing() {
    let (_dir, store, sessions, _running) = signed_in_store();
    let credentials = Arc::new(MemoryCredentials::default());
    credentials.save("old").unwrap();
    let rounds = Mutex::new(());
    let expected = sessions.current();
    sessions.end(|| {});

    let result = Engine::sign_in(
        LoginOnly::new(Ok(tokens("device-b"))),
        SharedCredentials(credentials.clone()),
        &Handover {
            sessions: &sessions,
            expected,
            rounds: &rounds,
            attempt: sessions.new_attempt(),
        },
        &store,
        "https://b",
        &login_request("b@x"),
    );

    assert!(matches!(result, Err(Error::NotSignedIn)));
    assert_eq!(store.sync_value("account").unwrap().as_deref(), Some("a@x"));
    assert_eq!(credentials.load().unwrap().as_deref(), Some("old"));
}

/// The two devices hold the same note, and the second has then changed its
/// text without the first having heard of it.
fn changed_elsewhere<A: Api>(app: &TestApp, first: &mut Pc<A>) -> uuid::Uuid {
    let inbox = first.store.notebooks().unwrap()[0].id;
    let note = first.store.create_note(inbox).unwrap();
    first.store.update_note(note.id, "original", "").unwrap();
    first.sync().unwrap();
    let mut second = Pc::sign_in(app, "dos");
    second.sync().unwrap();
    second.store.update_note(note.id, "de dos", "").unwrap();
    second.sync().unwrap();
    note.id
}

fn assert_both_texts_survive<A: Api>(app: &TestApp, first: &mut Pc<A>) {
    first.sync().unwrap();
    let mut third = Pc::sign_in(app, "tres");
    third.sync().unwrap();
    let titles = third.titles();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert_eq!(titles[0], "de dos");
    assert!(
        titles[1].starts_with("de uno (conflicto, uno, "),
        "{titles:?}"
    );
}

#[test]
fn typing_while_a_pin_is_on_the_way_keeps_the_other_devices_text() {
    let (_runtime, app) = start();
    let during: Hook = Rc::new(RefCell::new(None));
    let mut first = Pc::with_api(
        RunsDuringPush {
            inner: HttpApi::new(&app.url("")),
            during: during.clone(),
            sent: Rc::default(),
        },
        "uno",
    );
    let id = changed_elsewhere(&app, &mut first);
    first.store.set_pinned(id, true).unwrap();
    let path = first._dir.path().join("eninotes.db");
    *during.borrow_mut() = Some(Box::new(move || {
        let other = Store::open(&path).unwrap();
        other.update_note(id, "de uno", "").unwrap();
    }));

    first.sync().unwrap();

    assert_both_texts_survive(&app, &mut first);
}

/// Everything works except the next pull, once asked to fail.
struct LosesOnePull {
    inner: HttpApi,
    lose: Rc<Cell<bool>>,
}

impl Api for LosesOnePull {
    fn login(&self, request: &LoginRequest) -> Result<TokenResponse> {
        self.inner.login(request)
    }
    fn refresh(&self, refresh_token: &str) -> Result<TokenResponse> {
        self.inner.refresh(refresh_token)
    }
    fn push(&self, access_token: &str, request: &PushRequest) -> Result<PushResponse> {
        self.inner.push(access_token, request)
    }
    fn pull(&self, token: &str, since: i64, limit: u32, resync: bool) -> Result<PullResponse> {
        if self.lose.replace(false) {
            return Err(Error::Offline("timed out".into()));
        }
        self.inner.pull(token, since, limit, resync)
    }
}

#[test]
fn an_edit_after_a_failed_pull_keeps_the_other_devices_text() {
    let (_runtime, app) = start();
    let lose = Rc::new(Cell::new(false));
    let mut first = Pc::with_api(
        LosesOnePull {
            inner: HttpApi::new(&app.url("")),
            lose: lose.clone(),
        },
        "uno",
    );
    let id = changed_elsewhere(&app, &mut first);
    first.store.set_pinned(id, true).unwrap();
    lose.set(true);
    assert!(matches!(first.sync(), Err(Error::Offline(_))));

    first.store.update_note(id, "de uno", "").unwrap();

    assert_both_texts_survive(&app, &mut first);
}

/// Two devices that both hold a notebook with one note in it.
fn shared_notebook(app: &TestApp) -> (Pc<HttpApi>, Pc<HttpApi>, uuid::Uuid, uuid::Uuid) {
    let mut first = Pc::sign_in(app, "uno");
    let book = first.store.create_notebook("libro").unwrap().id;
    let note = first.store.create_note(book).unwrap().id;
    first.store.update_note(note, "dentro", "").unwrap();
    first.sync().unwrap();
    let mut second = Pc::sign_in(app, "dos");
    second.sync().unwrap();
    (first, second, book, note)
}

/// After both have caught up, the notebook is back on both with these notes.
fn assert_notebook_kept(
    first: &mut Pc<HttpApi>,
    second: &mut Pc<HttpApi>,
    book: uuid::Uuid,
    expected: &[&str],
) {
    for _ in 0..2 {
        second.sync().unwrap();
        first.sync().unwrap();
    }
    for pc in [first, second] {
        assert!(pc.store.notebooks().unwrap().iter().any(|n| n.id == book));
        let notes = pc.store.notes(book).unwrap();
        let mut titles: Vec<_> = notes.iter().map(|n| n.title.as_str()).collect();
        titles.sort();
        assert_eq!(titles, expected);
    }
}

#[test]
fn a_note_added_before_the_notebook_delete_arrives_keeps_the_notebook() {
    let (_runtime, app) = start();
    let (mut first, mut second, book, _) = shared_notebook(&app);
    let added = second.store.create_note(book).unwrap().id;
    second.store.update_note(added, "nueva", "").unwrap();
    second.sync().unwrap();

    first.store.delete_notebook(book).unwrap();
    first.sync().unwrap();

    assert_notebook_kept(&mut first, &mut second, book, &["nueva"]);
}

#[test]
fn a_note_edited_after_its_notebook_was_deleted_brings_the_notebook_back() {
    let (_runtime, app) = start();
    let (mut first, mut second, book, note) = shared_notebook(&app);
    first.store.delete_notebook(book).unwrap();
    first.sync().unwrap();

    second.store.update_note(note, "editada", "").unwrap();
    second.sync().unwrap();

    assert_notebook_kept(&mut first, &mut second, book, &["editada"]);
}

#[test]
fn a_note_edited_before_the_notebook_delete_arrives_keeps_the_notebook() {
    let (_runtime, app) = start();
    let (mut first, mut second, book, note) = shared_notebook(&app);
    second.store.update_note(note, "editada", "").unwrap();
    second.sync().unwrap();

    first.store.delete_notebook(book).unwrap();
    first.sync().unwrap();

    assert_notebook_kept(&mut first, &mut second, book, &["editada"]);
}

#[test]
fn a_round_reports_the_notebooks_it_brought_back() {
    let (_runtime, app) = start();
    let (mut first, mut second, book, note) = shared_notebook(&app);
    first.store.delete_notebook(book).unwrap();
    first.sync().unwrap();

    second.store.update_note(note, "editada", "").unwrap();
    let summary = second.sync().unwrap();

    assert_eq!(summary.restored, 1);
}

#[test]
fn a_new_sign_in_can_still_delete_a_notebook_it_brought_back() {
    let (_runtime, app) = start();
    let (mut first, mut second, book, note) = shared_notebook(&app);
    first.store.delete_notebook(book).unwrap();
    first.sync().unwrap();
    second.store.update_note(note, "editada", "").unwrap();
    assert_eq!(second.sync().unwrap().restored, 1);

    second
        .engine
        .login(
            &second.store,
            &LoginRequest {
                email: EMAIL.into(),
                password: PASSWORD.into(),
                device_name: "dos".into(),
            },
        )
        .unwrap();
    second.store.delete_notebook(book).unwrap();
    second.sync().unwrap();
    first.sync().unwrap();

    for pc in [first, second] {
        assert!(!pc.store.notebooks().unwrap().iter().any(|n| n.id == book));
    }
}

#[test]
fn a_new_sign_in_after_a_first_sync_keeps_its_own_edit() {
    let (_runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    let inbox = first.store.notebooks().unwrap()[0].id;
    let note = first.store.create_note(inbox).unwrap().id;
    first.store.update_note(note, "original", "").unwrap();
    first.sync().unwrap();

    let mut second = Pc::sign_in(&app, "dos");
    let path = second._dir.path().join("eninotes.db");
    let once = Arc::new(AtomicBool::new(false));
    // Typed as soon as the first download shows the note, so that the same
    // round sends it.
    second.engine.on_page(move |page| {
        if page.first && !once.swap(true, Ordering::SeqCst) {
            let other = Store::open(&path).unwrap();
            other.update_note(note, "de dos", "").unwrap();
        }
    });
    second.sync().unwrap();
    second
        .engine
        .login(
            &second.store,
            &LoginRequest {
                email: EMAIL.into(),
                password: PASSWORD.into(),
                device_name: "dos".into(),
            },
        )
        .unwrap();
    second.store.update_note(note, "otra vez", "").unwrap();
    second.sync().unwrap();

    let mut third = Pc::sign_in(&app, "tres");
    third.sync().unwrap();
    assert_eq!(third.titles(), ["otra vez"]);
}

#[test]
fn each_page_of_a_download_is_reported() {
    let (_runtime, app) = start();
    let mut first = Pc::sign_in(&app, "uno");
    let inbox = first.store.notebooks().unwrap()[0].id;
    let notes: Vec<_> = (0..650)
        .map(|i| (format!("nota {i:03}"), String::new()))
        .collect();
    first.store.create_notes(inbox, notes).unwrap();
    first.sync().unwrap();
    let mut second = Pc::sign_in(&app, "dos");
    let heard = Arc::new(Mutex::new(Vec::new()));
    let record = heard.clone();
    second
        .engine
        .on_page(move |page| record.lock().unwrap().push(page));

    second.sync().unwrap();
    second.sync().unwrap();

    let heard = heard.lock().unwrap();
    // The Inbox and the 650 notes, in two pages of the first download.
    let first_download: Vec<_> = heard.iter().filter(|p| p.first).collect();
    assert_eq!(first_download.len(), 2);
    assert_eq!(first_download[0].received, 500);
    assert_eq!(first_download[1].received, 651);
}
