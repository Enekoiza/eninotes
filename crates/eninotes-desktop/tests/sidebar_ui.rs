mod common;

use common::{
    TestStore,
    ui::{UiTest, start},
};
use eframe::egui::{Key, vec2};
use egui_kittest::kittest::Queryable;
use eninotes_desktop::strings;
use uuid::Uuid;

/// The Inbox with two notes, then an empty "Trabajo".
fn app() -> UiTest {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Segunda", "");
    test.note(inbox, "Primera", "");
    test.store.create_notebook("Trabajo").unwrap();
    start(test)
}

fn names(ui: &UiTest) -> Vec<String> {
    let notebooks = ui.state().store().notebooks().unwrap();
    notebooks.into_iter().map(|n| n.name).collect()
}

fn id_of(ui: &UiTest, name: &str) -> Uuid {
    let notebooks = ui.state().store().notebooks().unwrap();
    notebooks.iter().find(|n| n.name == name).unwrap().id
}

fn titles_in(ui: &UiTest, notebook: &str) -> Vec<String> {
    let notes = ui.state().store().notes(id_of(ui, notebook)).unwrap();
    notes.into_iter().map(|n| n.title).collect()
}

fn drag(ui: &mut UiTest, from: &str, to: eframe::egui::Pos2) {
    let start = ui.get_by_label(from).rect().center();
    ui.drag_at(start);
    ui.step();
    ui.hover_at(to);
    ui.step();
    ui.step();
    ui.drop_at(to);
    ui.run();
}

fn click(ui: &mut UiTest, label: &str) {
    ui.get_by_label(label).click();
    ui.run();
}

fn right_click(ui: &mut UiTest, label: &str) {
    ui.get_by_label(label).click_secondary();
    ui.run();
}

/// Types into the dialog's focused field and presses Enter.
fn answer(ui: &mut UiTest, text: &str) {
    ui.get_by_label(strings::NOTEBOOK_NAME).type_text(text);
    ui.run();
    ui.key_press(Key::Enter);
    ui.run();
}

#[test]
fn creates_notebook() {
    let mut ui = app();
    click(&mut ui, strings::NEW_NOTEBOOK);
    answer(&mut ui, "Casa");

    assert_eq!(names(&ui), ["Entrada", "Trabajo", "Casa"]);
    // The new notebook is opened.
    assert!(ui.state().board().notes().is_empty());
    assert!(ui.query_by_label("Primera").is_none());
}

#[test]
fn renames_notebook() {
    let mut ui = app();
    right_click(&mut ui, "Trabajo");
    click(&mut ui, strings::RENAME);
    ui.get_by_label(strings::NOTEBOOK_NAME).focus();
    ui.run();
    ui.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    ui.run();
    answer(&mut ui, "Oficina");

    assert_eq!(names(&ui), ["Entrada", "Oficina"]);
}

#[test]
fn selecting_a_notebook_shows_its_notes() {
    let mut ui = app();
    ui.get_by_label(&strings::note_count(2));
    click(&mut ui, "Trabajo");
    assert!(ui.query_by_label("Primera").is_none());
    click(&mut ui, "Entrada");
    ui.get_by_label("Primera");
}

#[test]
fn drag_reorders_notebooks() {
    let mut ui = app();
    let above_inbox = ui.get_by_label("Entrada").rect().center() - vec2(0.0, 8.0);
    drag(&mut ui, "Trabajo", above_inbox);
    assert_eq!(names(&ui), ["Trabajo", "Entrada"]);
}

#[test]
fn drop_card_on_notebook_moves_it() {
    let mut ui = app();
    let work = ui.get_by_label("Trabajo").rect().center();
    drag(&mut ui, "Segunda", work);

    assert_eq!(titles_in(&ui, "Trabajo"), ["Segunda"]);
    assert_eq!(titles_in(&ui, "Entrada"), ["Primera"]);
    assert!(ui.query_by_label("Segunda").is_none());
    // Both notebooks now hold one note.
    assert_eq!(ui.query_all_by_label(&strings::note_count(1)).count(), 2);
}

#[test]
fn context_menu_moves_note() {
    let mut ui = app();
    right_click(&mut ui, "Primera");
    ui.get_by_label_contains(strings::MOVE_TO).click();
    ui.run();
    // "Trabajo" is both in the sidebar and in the menu, which is on top.
    ui.query_all_by_label("Trabajo")
        .last()
        .expect("menu entry")
        .click();
    ui.run();

    assert_eq!(titles_in(&ui, "Trabajo"), ["Primera"]);
}

#[test]
fn inbox_has_no_delete() {
    let mut ui = app();
    right_click(&mut ui, "Entrada");
    ui.get_by_label(strings::RENAME);
    assert!(ui.query_by_label(strings::DELETE).is_none());
    ui.key_press(Key::Escape);
    ui.run();

    right_click(&mut ui, "Trabajo");
    click(&mut ui, strings::DELETE);
    // Nothing happens until it is confirmed.
    assert_eq!(names(&ui), ["Entrada", "Trabajo"]);
    click(&mut ui, strings::CONFIRM_DELETE);
    assert_eq!(names(&ui), ["Entrada"]);
}
