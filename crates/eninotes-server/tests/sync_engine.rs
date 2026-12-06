//! One round of sync between a desktop store and the real server (SRS 6).

mod common;

use std::cell::Cell;

use common::{EMAIL, PASSWORD, TestApp};
use eninotes_proto::{LoginRequest, PullResponse, PushRequest, PushResponse, TokenResponse};
use eninotes_store::Store;
use eninotes_sync::{Api, CredentialStore, Engine, Error, HttpApi, MemoryCredentials, Result};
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
