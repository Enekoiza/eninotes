//! The search results of the Slint window.
mod common;

use i_slint_backend_testing::ElementHandle;
use slint::{Model, platform::Key};

use common::{
    TestStore,
    shell::{element, press, select, shell_on},
    sql,
};
use eninotes_desktop::{app::App, slint_ui::SlintApp, strings};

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
