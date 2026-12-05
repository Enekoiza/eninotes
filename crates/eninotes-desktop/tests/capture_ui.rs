mod common;

use std::sync::atomic::Ordering;

use common::{
    TestStore,
    ui::{UiTest, start},
};
use eframe::egui::{Key, Modifiers, ViewportCommand};
use egui_kittest::kittest::Queryable;
use eninotes_desktop::strings;

/// On an empty "Trabajo", away from the Inbox.
fn app() -> UiTest {
    let test = TestStore::new();
    test.store.create_notebook("Trabajo").unwrap();
    let mut ui = start(test);
    ui.get_by_label("Trabajo").click();
    ui.run();
    ui
}

/// What the global hotkey does, then one frame.
fn press_hotkey(ui: &mut UiTest) {
    ui.state().capture_signal().store(true, Ordering::SeqCst);
    ui.step();
}

fn type_into(ui: &mut UiTest, field: &str, text: &str) {
    ui.get_by_label(field).focus();
    ui.step();
    ui.get_by_label(field).type_text(text);
    ui.step();
}

fn inbox_notes(ui: &UiTest) -> Vec<(String, String)> {
    let store = ui.state().store();
    let inbox = store.notebooks().unwrap()[0].id;
    let notes = store.notes(inbox).unwrap();
    notes.into_iter().map(|n| (n.title, n.body)).collect()
}

fn commands(ui: &UiTest) -> Vec<ViewportCommand> {
    let output = ui.output().viewport_output.values();
    output.flat_map(|v| v.commands.clone()).collect()
}

#[test]
fn hotkey_event_opens_capture() {
    let mut ui = app();
    assert!(ui.query_by_label(strings::CAPTURE_BODY_FIELD).is_none());

    press_hotkey(&mut ui);
    // The window is brought to the front.
    assert!(commands(&ui).contains(&ViewportCommand::Focus));
    ui.run();
    ui.get_by_label(strings::CAPTURE_BODY_FIELD);
}

#[test]
fn capture_saves_to_inbox() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_TITLE_FIELD, "Idea");
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "al vuelo");
    ui.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    ui.run();

    assert_eq!(
        inbox_notes(&ui),
        [("Idea".to_owned(), "al vuelo".to_owned())]
    );
    assert!(ui.query_by_label(strings::CAPTURE_BODY_FIELD).is_none());
    // The notebook on screen does not change.
    assert!(ui.state().board().notes().is_empty());
    ui.get_by_label(&strings::note_count(1));
}

#[test]
fn escape_discards() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "nada");
    ui.key_press(Key::Escape);
    ui.run();

    assert!(inbox_notes(&ui).is_empty());
    assert!(ui.query_by_label(strings::CAPTURE_BODY_FIELD).is_none());
}

#[test]
fn a_minimised_window_goes_back_after_capturing() {
    let mut ui = app();
    ui.input_mut()
        .viewports
        .entry(eframe::egui::ViewportId::ROOT)
        .or_default()
        .minimized = Some(true);
    press_hotkey(&mut ui);
    assert!(commands(&ui).contains(&ViewportCommand::Minimized(false)));
    ui.input_mut()
        .viewports
        .entry(eframe::egui::ViewportId::ROOT)
        .or_default()
        .minimized = Some(false);
    ui.run();

    // Only the key going down, to look at the frame that closes the capture.
    ui.key_down(Key::Escape);
    ui.step();
    assert!(commands(&ui).contains(&ViewportCommand::Minimized(true)));
}

#[test]
fn hotkey_failure_shows_a_plain_message() {
    let mut ui = app();
    ui.state_mut().hotkey_failed();
    ui.run();
    // The whole message, with no technical detail appended.
    ui.get_by_label(strings::HOTKEY_UNAVAILABLE);
}
