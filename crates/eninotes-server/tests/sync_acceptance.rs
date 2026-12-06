//! The M3 acceptance flow: two PCs, one server (SRS 11.2).
//! Two PCs edit different notes while offline, reconnect and end up
//! identical; a same-note conflict produces a conflict copy; a retried push
//! creates no duplicates.

mod common;

use common::{EMAIL, PASSWORD, TestApp};
use eninotes_proto::LoginRequest;
use eninotes_store::Store;
use eninotes_sync::{Engine, HttpApi, MemoryCredentials};
use tempfile::TempDir;
use tokio::runtime::Runtime;
use uuid::Uuid;

/// A notebook name and, for each of its notes, the title, body and whether it is pinned.
type Everything = Vec<(String, Vec<(String, String, bool)>)>;

struct Pc {
    store: Store,
    engine: Engine<HttpApi, MemoryCredentials>,
    _dir: TempDir,
}

impl Pc {
    fn new(app: &TestApp, name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("eninotes.db")).unwrap();
        let mut engine = Engine::new(HttpApi::new(&app.url("")), MemoryCredentials::default());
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

    fn sync(&mut self) {
        self.engine.sync_once(&self.store).unwrap();
    }

    fn inbox(&self) -> Uuid {
        self.store.notebooks().unwrap()[0].id
    }

    fn note(&self, title: &str) -> Uuid {
        for book in self.store.notebooks().unwrap() {
            for note in self.store.notes(book.id).unwrap() {
                if note.title == title {
                    return note.id;
                }
            }
        }
        panic!("no note titled {title}");
    }

    /// Everything the user can see, in the order they see it.
    fn everything(&self) -> Everything {
        self.store
            .notebooks()
            .unwrap()
            .into_iter()
            .map(|book| {
                let notes = self
                    .store
                    .notes(book.id)
                    .unwrap()
                    .into_iter()
                    .map(|n| (n.title, n.body, n.pinned))
                    .collect();
                (book.name, notes)
            })
            .collect()
    }
}

fn start() -> (Runtime, TestApp) {
    let runtime = Runtime::new().unwrap();
    let app = runtime.block_on(TestApp::start());
    (runtime, app)
}

/// Two PCs that already hold the same three notes.
fn two_pcs(app: &TestApp) -> (Pc, Pc) {
    let mut one = Pc::new(app, "uno");
    let inbox = one.inbox();
    for title in ["a", "b", "c"] {
        let note = one.store.create_note(inbox).unwrap();
        one.store
            .update_note(note.id, title, &format!("texto {title}"))
            .unwrap();
    }
    one.sync();
    let mut two = Pc::new(app, "dos");
    two.sync();
    one.sync();
    assert_eq!(one.everything(), two.everything());
    (one, two)
}

fn converge(one: &mut Pc, two: &mut Pc) {
    one.sync();
    two.sync();
    one.sync();
    two.sync();
}

#[test]
fn different_notes_edited_offline_end_up_identical() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);

    // Both are offline from here: nothing is synced until `converge`.
    let a = one.note("a");
    one.store
        .update_note(a, "a (uno)", "editada en uno")
        .unwrap();
    let new = one.store.create_note(one.inbox()).unwrap();
    one.store.update_note(new.id, "solo en uno", "").unwrap();
    let b = two.note("b");
    two.store
        .update_note(b, "b (dos)", "editada en dos")
        .unwrap();
    let c = two.note("c");
    two.store.set_pinned(c, true).unwrap();
    let other = two.store.create_notebook("viajes").unwrap();
    two.store.move_note_to_notebook(b, other.id).unwrap();

    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let seen = one.everything();
    let titles: Vec<_> = seen
        .iter()
        .flat_map(|(_, n)| n.iter().map(|t| t.0.clone()))
        .collect();
    for expected in ["a (uno)", "b (dos)", "c", "solo en uno"] {
        assert!(titles.contains(&expected.to_owned()), "missing {expected}");
    }
    assert_eq!(titles.len(), 4, "no duplicates");
    assert!(one.store.pending_changes(200).unwrap().is_empty());
    assert!(two.store.pending_changes(200).unwrap().is_empty());
}

#[test]
fn the_same_text_edited_on_both_keeps_the_first_and_saves_the_other_as_a_copy() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);

    let a = one.note("a");
    one.store.update_note(a, "a", "versión de uno").unwrap();
    let a_two = two.note("a");
    two.store.update_note(a_two, "a", "versión de dos").unwrap();

    one.sync(); // arrives first
    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let inbox = one.store.notes(one.inbox()).unwrap();
    let original = inbox.iter().find(|n| n.title == "a").unwrap();
    assert_eq!(original.body, "versión de uno");
    let copy = inbox
        .iter()
        .find(|n| n.title.starts_with("a (conflicto, dos"))
        .expect("a conflict copy in the same notebook");
    assert_eq!(copy.body, "versión de dos");
    assert_eq!(inbox.len(), 4);
}

#[test]
fn a_note_deleted_on_one_and_edited_on_the_other_comes_back_with_the_edit() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);

    let b = one.note("b");
    one.store.delete_note(b).unwrap();
    let b_two = two.note("b");
    two.store.update_note(b_two, "b", "editada").unwrap();

    one.sync();
    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let inbox = one.store.notes(one.inbox()).unwrap();
    let restored = inbox.iter().find(|n| n.title == "b").expect("restored");
    assert_eq!(restored.body, "editada");
}

#[test]
fn a_note_moved_on_one_and_edited_on_the_other_keeps_both() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);
    let book = one.store.create_notebook("viajes").unwrap();
    one.sync();
    two.sync();

    let a = one.note("a");
    one.store.move_note_to_notebook(a, book.id).unwrap();
    let a_two = two.note("a");
    two.store.update_note(a_two, "a editada", "").unwrap();

    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let moved = one.store.notes(book.id).unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].title, "a editada");
}

fn titles(pc: &Pc) -> Vec<String> {
    pc.everything()
        .into_iter()
        .flat_map(|(_, notes)| notes.into_iter().map(|n| n.0))
        .collect()
}

#[test]
fn a_stale_save_after_a_pull_keeps_the_winner_on_the_original_and_converges() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);

    // PC two has the note open, from the revision it holds now.
    let a_two = two.note("a");
    let seen = two.store.note_rev(a_two).unwrap();

    one.store
        .update_note(one.note("a"), "a", "versión de uno")
        .unwrap();
    one.sync();
    two.sync(); // the pull moves the note on while the text is still open
    two.store
        .update_note_from(a_two, "a", "versión de dos", seen)
        .unwrap();
    two.sync();
    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let inbox = one.store.notes(one.inbox()).unwrap();
    let original = inbox.iter().find(|n| n.title == "a").unwrap();
    assert_eq!(original.body, "versión de uno");
    let copies: Vec<_> = inbox
        .iter()
        .filter(|n| n.title.starts_with("a (conflicto, dos"))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].body, "versión de dos");
    assert_eq!(inbox.len(), 4);

    // A further edit as the editor does after reloading the winning text.
    let seen = two.store.note_seen_rev(a_two).unwrap();
    let body = two
        .store
        .notes(two.inbox())
        .unwrap()
        .into_iter()
        .find(|n| n.id == a_two)
        .unwrap()
        .body;
    two.store
        .update_note_from(a_two, "a", &format!("{body} y de dos"), seen)
        .unwrap();
    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let inbox = one.store.notes(one.inbox()).unwrap();
    let original = inbox.iter().find(|n| n.title == "a").unwrap();
    assert_eq!(original.body, "versión de uno y de dos");
    assert_eq!(inbox.len(), 4, "no new copy");
}

#[test]
fn a_note_saved_without_a_known_revision_does_not_overwrite_a_remote_edit() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);

    let n = two.store.create_note(two.inbox()).unwrap();
    two.store.update_note(n.id, "n", "de partida").unwrap();
    two.sync();
    one.sync();
    one.store.update_note(one.note("n"), "n", "de uno").unwrap();
    one.sync();
    two.sync();

    two.store
        .update_note_from(n.id, "n", "de dos", None)
        .unwrap();
    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    let inbox = one.store.notes(one.inbox()).unwrap();
    let original = inbox.iter().find(|x| x.title == "n").unwrap();
    assert_eq!(original.body, "de uno");
    let copy = inbox
        .iter()
        .find(|x| x.title.starts_with("n (conflicto"))
        .expect("a conflict copy");
    assert_eq!(copy.body, "de dos");
}

#[test]
fn an_unknown_revision_does_not_copy_an_edit_of_this_devices_own_text() {
    let (_runtime, app) = start();
    let (mut one, mut two) = two_pcs(&app);

    let m = two.store.create_note(two.inbox()).unwrap();
    two.store.update_note(m.id, "m", "uno").unwrap();
    two.sync();
    two.store.update_note_from(m.id, "m", "dos", None).unwrap();
    two.sync();
    converge(&mut one, &mut two);

    assert_eq!(one.everything(), two.everything());
    for pc in [&one, &two] {
        assert!(titles(pc).iter().all(|t| !t.contains("(conflicto")));
    }
}
