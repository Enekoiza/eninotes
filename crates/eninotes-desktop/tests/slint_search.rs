//! The search results of the Slint window.
mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use i_slint_backend_testing::ElementHandle;
use slint::{Model, platform::Key};

use common::{
    TestStore,
    shell::{element, press, select, shell_on, shell_with},
    sql,
};
use eninotes_desktop::{
    app::App,
    slint_ui::SlintApp,
    store::Store,
    strings,
    sync::{SignIn, SignInError, SyncService},
};
use eninotes_sync::Status;

/// "Informe" in the Inbox and in "Trabajo", plus an unrelated note.
fn app() -> (SlintApp, tempfile::TempDir) {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(inbox, "Compra", "leche y pan");
    test.note(inbox, "Informe", "borrador");
    test.note(work, "Memoria", "el informe anual");
    shell_on(test)
}

/// Types into the search field, which takes the keyboard first.
fn search(shell: &SlintApp, query: &str) {
    select(shell, strings::SEARCH);
    type_text(shell, query);
}

fn type_text(shell: &SlintApp, text: &str) {
    for letter in text.chars() {
        press(shell, &[], letter.to_string());
    }
}

fn shown(shell: &SlintApp, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(shell.window(), label)
        .next()
        .is_some()
}

#[test]
fn shows_results_with_their_matches() {
    let (shell, _dir) = app();
    search(&shell, "informe");
    element(&shell, &strings::result_label("Informe", "Entrada"));
    element(&shell, &strings::result_label("Memoria", "Trabajo"));

    let matched: Vec<String> = shell
        .window()
        .get_hits()
        .iter()
        .flat_map(|hit| {
            hit.title
                .iter()
                .chain(hit.snippet.iter())
                .collect::<Vec<_>>()
        })
        .filter(|fragment| fragment.matched)
        .map(|fragment| fragment.text.to_lowercase())
        .collect();
    assert_eq!(matched, ["informe", "informe"]);
}

#[test]
fn says_when_there_are_none() {
    let (shell, _dir) = app();
    search(&shell, "zzz");
    element(&shell, strings::NO_RESULTS);
}

#[test]
fn can_search_only_this_notebook() {
    let (shell, _dir) = app();
    search(&shell, "informe");
    select(&shell, strings::ONLY_THIS_NOTEBOOK);
    element(&shell, &strings::result_label("Informe", "Entrada"));
    assert!(!shown(&shell, &strings::result_label("Memoria", "Trabajo")));
}

#[test]
fn search_keeps_the_focus_when_a_bar_appears() {
    let (shell, _dir) = app();
    search(&shell, "anual");
    shell.change(App::hotkey_failed);
    type_text(&shell, "zzz");
    element(&shell, strings::NO_RESULTS);
}

/// Whether the board shows `title` of `notebook` with its note open.
fn opened(shell: &SlintApp, notebook: &str, title: &str) -> bool {
    let window = shell.window();
    !window.get_searching() && window.get_heading() == notebook && window.get_note_title() == title
}

#[test]
fn opening_a_result_selects_the_note() {
    let (shell, _dir) = app();
    search(&shell, "anual");
    select(&shell, &strings::result_label("Memoria", "Trabajo"));
    assert!(opened(&shell, "Trabajo", "Memoria"));
    assert_eq!(shell.window().get_query(), "");
}

#[test]
fn a_result_does_not_open_over_unsaved_text() {
    let (shell, dir) = app();
    select(&shell, "Informe");
    sql(
        dir.path(),
        "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    shell.window().invoke_body_edited("borrador x".into());
    search(&shell, "anual");
    select(&shell, &strings::result_label("Memoria", "Trabajo"));

    assert!(shell.window().get_searching());
    assert_eq!(shell.window().get_note_title(), "Informe");
    assert_eq!(shell.window().get_note_body(), "borrador x");
}

#[test]
fn a_result_opens_with_the_keyboard() {
    let (shell, _dir) = app();
    search(&shell, "anual");
    // Past the scope toggle, to the only result.
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    assert!(opened(&shell, "Trabajo", "Memoria"));
}

#[test]
fn tabbing_down_scrolls_the_results() {
    let test = TestStore::new();
    let inbox = test.inbox();
    for n in 0..20 {
        test.note(inbox, &format!("Nota {n:02}"), "informe");
    }
    let (shell, _dir) = shell_on(test);
    search(&shell, "informe");
    let labels: Vec<String> = shell
        .window()
        .get_hits()
        .iter()
        .map(|hit| hit.label.to_string())
        .collect();
    press(&shell, &[], Key::Tab);
    for _ in &labels {
        press(&shell, &[], Key::Tab);
    }
    let last = element(&shell, labels.last().unwrap());
    let bottom = last.absolute_position().y + last.size().height;
    assert!(bottom <= 800., "the last result ends at {bottom}");
}

#[test]
fn shorter_results_scroll_back_into_sight() {
    let test = TestStore::new();
    let inbox = test.inbox();
    for n in 0..20 {
        test.note(inbox, &format!("Nota {n:02}"), "informe");
    }
    test.note(inbox, "Única", "informes");
    let (shell, _dir) = shell_on(test);
    search(&shell, "informe");
    let only = strings::result_label("Única", strings::INBOX);
    let top = element(&shell, &only).absolute_position().y;
    let count = shell.window().get_hits().row_count();
    for _ in 0..=count {
        press(&shell, &[], Key::Tab);
    }
    assert!(!shown(&shell, &only), "the list did not scroll");
    // With no result holding the keyboard, none reveals itself.
    select(&shell, strings::SEARCH);
    shell.window().invoke_query_edited("informes".into());
    // Slint puts the list back within its bounds. This runs that and also creates
    // the new rows, which a timer update alone does not.
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
    assert_eq!(element(&shell, &only).absolute_position().y, top);
}

/// A sync whose next tick brings changes when told to.
#[derive(Clone, Default)]
struct Pulls(Arc<AtomicBool>);

impl Pulls {
    fn arrive(&self, shell: &SlintApp) {
        self.0.store(true, Ordering::SeqCst);
        shell.tick();
    }
}

impl SyncService for Pulls {
    fn status(&self) -> Status {
        Status::Synced
    }
    fn is_signed_in(&self) -> bool {
        true
    }
    fn sync_now(&self) {}
    fn local_change(&self) {}
    fn sign_in(&mut self, _request: &SignIn) {}
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        None
    }
    fn sign_out(&mut self) {}
    fn take_updates(&self) -> bool {
        self.0.swap(false, Ordering::SeqCst)
    }
}

/// "Alfa" and "Beta" match "informe", searched for with the keyboard on the
/// result at `row`; the store is opened a second time, as a sync would.
fn on_result(row: usize) -> (SlintApp, tempfile::TempDir, Pulls, Store, [uuid::Uuid; 2]) {
    let test = TestStore::new();
    let inbox = test.inbox();
    let notes = [
        test.note(inbox, "Alfa", "informe uno"),
        test.note(inbox, "Beta", "informe dos"),
    ];
    let pulls = Pulls::default();
    let sync = pulls.clone();
    let (shell, dir) = shell_with(test, move |app| app.with_sync(Box::new(sync)));
    let other = Store::open(&dir.path().join("eninotes.db")).unwrap();
    search(&shell, "informe");
    // Past the scope toggle.
    for _ in 0..=row + 1 {
        press(&shell, &[], Key::Tab);
    }
    (shell, dir, pulls, other, notes)
}

#[test]
fn a_pulled_change_keeps_the_keyboard_on_the_result() {
    let (shell, _dir, pulls, other, [alfa, _]) = on_result(1);
    other.update_note(alfa, "Alfa", "informe cambiado").unwrap();
    pulls.arrive(&shell);
    press(&shell, &[], Key::Return);
    assert!(opened(&shell, strings::INBOX, "Beta"));
}

#[test]
fn a_pulled_result_keeps_the_keyboard_on_its_position() {
    let (shell, _dir, pulls, other, _) = on_result(1);
    let inbox = other
        .notebooks()
        .unwrap()
        .into_iter()
        .find(|n| n.is_default)
        .unwrap()
        .id;
    let gamma = other.create_note(inbox).unwrap().id;
    other.update_note(gamma, "Gamma", "informe tres").unwrap();
    pulls.arrive(&shell);
    assert_eq!(shell.window().get_hits().row_count(), 3);
    press(&shell, &[], Key::Return);
    assert!(opened(&shell, strings::INBOX, "Beta"));
}

#[test]
fn a_result_pulled_away_moves_the_keyboard_to_the_one_before() {
    let (shell, _dir, pulls, other, [_, beta]) = on_result(1);
    other.update_note(beta, "Beta", "nada").unwrap();
    pulls.arrive(&shell);
    assert_eq!(shell.window().get_hits().row_count(), 1);
    press(&shell, &[], Key::Return);
    assert!(opened(&shell, strings::INBOX, "Alfa"));
}

#[test]
fn results_pulled_away_give_the_keyboard_to_the_search_field() {
    let (shell, _dir, pulls, other, [alfa, beta]) = on_result(0);
    other.update_note(alfa, "Alfa", "nada").unwrap();
    other.update_note(beta, "Beta", "nada").unwrap();
    pulls.arrive(&shell);
    element(&shell, strings::NO_RESULTS);
    press(&shell, &[], "s");
    assert_eq!(shell.window().get_query(), "informes");
}
