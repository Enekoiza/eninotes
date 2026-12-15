//! The main window drawn with Slint: notebooks, cards and the open note.
mod common;

use std::time::Duration;

use common::{TestStore, body_of};
use eninotes_desktop::{app::App, slint_ui::SlintApp};
use jiff::tz::TimeZone;
use slint::Model;

/// The app on a store with three notes in the Inbox and one more notebook.
fn shell() -> (SlintApp, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Tercera", "Texto de la **tercera**.");
    test.note(inbox, "Segunda", "Texto de la segunda.");
    test.note(inbox, "Primera", "# Apartado\n\nTexto con `código`.");
    test.store.create_notebook("Casa").unwrap();
    let TestStore { store, dir, .. } = test;
    let app = App::new(store)
        .expect("load the store")
        .with_time_zone(TimeZone::UTC);
    (SlintApp::new(app).expect("the window"), dir)
}

fn card_titles(shell: &SlintApp) -> Vec<String> {
    shell
        .window()
        .get_cards()
        .iter()
        .map(|card| card.title.to_string())
        .collect()
}

#[test]
fn main_window_shows_notebooks_and_cards() {
    let (shell, _dir) = shell();
    let window = shell.window();
    let names: Vec<_> = window
        .get_notebooks()
        .iter()
        .map(|row| row.name.to_string())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"Casa".to_owned()));
    assert_eq!(card_titles(&shell), ["Primera", "Segunda", "Tercera"]);
    assert!(!window.get_note_open());
}

#[test]
fn opening_a_card_shows_the_note() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    let window = shell.window();
    assert!(window.get_note_open());
    assert_eq!(window.get_note_title(), "Segunda");
    assert_eq!(window.get_note_body(), "Texto de la segunda.");
    assert!(window.get_cards().row_data(1).unwrap().selected);
}

#[test]
fn a_new_note_opens_empty_on_the_board() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_note();
    let window = shell.window();
    assert!(window.get_note_open());
    assert_eq!(window.get_note_title(), "");
    assert_eq!(window.get_cards().row_count(), 4);
}

#[test]
fn choosing_another_notebook_shows_its_notes() {
    let (shell, _dir) = shell();
    let window = shell.window();
    let casa = window
        .get_notebooks()
        .iter()
        .position(|row| row.name == "Casa")
        .expect("the notebook") as i32;
    window.invoke_select_notebook(casa);
    assert_eq!(window.get_heading(), "Casa");
    assert_eq!(window.get_cards().row_count(), 0);
}

#[test]
fn typing_is_saved_after_a_pause() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited("Cambiado".into());
    assert_eq!(body_of(dir.path(), "Segunda"), "Texto de la segunda.");
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert_eq!(body_of(dir.path(), "Segunda"), "Cambiado");
}

#[test]
fn the_preview_can_be_chosen_and_left() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(0);
    shell.window().invoke_show_preview(true);
    assert!(shell.window().get_preview());
    shell.window().invoke_show_preview(false);
    assert!(!shell.window().get_preview());
}

#[test]
fn the_search_box_keeps_what_is_typed() {
    let (shell, _dir) = shell();
    shell.window().invoke_query_edited("tercera".into());
    assert_eq!(shell.window().get_query(), "tercera");
}
