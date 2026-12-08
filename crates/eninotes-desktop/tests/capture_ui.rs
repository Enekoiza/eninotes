mod common;

use std::sync::atomic::Ordering;

use common::{
    TestStore, sql,
    ui::{UiTest, commands, request_close, start},
};
use eframe::egui::{Key, Modifiers, RawInput, Shape, ViewportCommand, ViewportEvent, ViewportId};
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

#[test]
fn closing_keeps_a_capture_with_text() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "idea");

    request_close(&mut ui);
    assert!(commands(&ui).contains(&ViewportCommand::CancelClose));
    ui.get_by_label(strings::CAPTURE_BODY_FIELD);

    ui.key_press(Key::Escape);
    ui.run();
    request_close(&mut ui);
    assert!(!commands(&ui).contains(&ViewportCommand::CancelClose));
}

#[test]
fn closing_with_an_empty_capture_closes() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();

    request_close(&mut ui);
    assert!(!commands(&ui).contains(&ViewportCommand::CancelClose));
}

#[test]
fn closing_while_minimised_brings_the_capture_back() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "idea");
    ui.input_mut()
        .viewports
        .entry(eframe::egui::ViewportId::ROOT)
        .or_default()
        .minimized = Some(true);

    request_close(&mut ui);
    let commands = commands(&ui);
    assert!(commands.contains(&ViewportCommand::CancelClose));
    assert!(commands.contains(&ViewportCommand::Minimized(false)));
}

#[test]
fn a_capture_that_cannot_be_written_leaves_no_empty_note() {
    let mut ui = app();
    sql(
        ui.dir.path(),
        "CREATE TRIGGER full_disk BEFORE INSERT ON notes WHEN NEW.body <> ''
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    sql(
        ui.dir.path(),
        "CREATE TRIGGER full_disk_update BEFORE UPDATE OF body ON notes WHEN NEW.body <> ''
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "idea");
    for _ in 0..2 {
        ui.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        ui.run_steps(3);
    }

    assert!(inbox_notes(&ui).is_empty());
    ui.get_by_label(strings::CAPTURE_BODY_FIELD);
}

#[test]
fn closing_while_minimised_is_handled_without_drawing() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "idea");

    // What eframe does while minimised: only `logic`, no frame.
    let mut input = RawInput::default();
    let window = input.viewports.entry(ViewportId::ROOT).or_default();
    window.minimized = Some(true);
    window.events.push(ViewportEvent::Close);
    let ctx = ui.ctx.clone();
    let output = ctx.run_logic(&input, |ctx| ui.state_mut().tick(ctx));

    let commands = &output.viewport_commands[&ViewportId::ROOT];
    assert!(commands.contains(&ViewportCommand::CancelClose));
    assert!(commands.contains(&ViewportCommand::Minimized(false)));
}

#[test]
fn closing_is_guarded_once_per_frame() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "idea");

    request_close(&mut ui);

    let cancels = commands(&ui)
        .into_iter()
        .filter(|c| *c == ViewportCommand::CancelClose)
        .count();
    assert_eq!(cancels, 1);
}

/// Whether the button is drawn filled with the highlight colour.
fn highlighted(ui: &UiTest, button: &str) -> bool {
    let rect = ui.get_by_label(button).rect();
    let colour = ui.ctx.global_style().visuals.selection.bg_fill;
    ui.output()
        .shapes
        .iter()
        .any(|clipped| match &clipped.shape {
            Shape::Rect(shape) => {
                shape.fill == colour
                    && shape.rect.contains(rect.center())
                    && (shape.rect.width() - rect.width()).abs() < 4.0
            }
            _ => false,
        })
}

/// A capture holding some text, on screen.
fn capturing() -> UiTest {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "idea");
    ui.run();
    ui
}

#[test]
fn buttons_are_plain_until_closing_is_tried() {
    let ui = capturing();
    assert!(!highlighted(&ui, strings::SAVE));
    assert!(!highlighted(&ui, strings::CANCEL));
}

#[test]
fn closing_highlights_save_and_cancel() {
    let mut ui = capturing();
    request_close(&mut ui);
    assert!(highlighted(&ui, strings::SAVE));
    assert!(highlighted(&ui, strings::CANCEL));
}

#[test]
fn a_new_capture_is_not_highlighted() {
    let mut ui = capturing();
    request_close(&mut ui);
    ui.key_press(Key::Escape);
    ui.run();
    press_hotkey(&mut ui);
    ui.run();

    assert!(!highlighted(&ui, strings::SAVE));
    assert!(!highlighted(&ui, strings::CANCEL));
}

#[test]
fn the_highlight_stays_after_blinking() {
    let mut ui = capturing();
    request_close(&mut ui);
    // Steps of 0.25 s: well past the blinking.
    ui.run_steps(12);
    assert!(highlighted(&ui, strings::SAVE));
    assert!(highlighted(&ui, strings::CANCEL));
}

/// The app starting again on the same notes, as after being killed.
fn restart(ui: UiTest) -> UiTest {
    let UiTest {
        harness,
        clock,
        dir,
    } = ui;
    drop(harness);
    start(TestStore::at(dir, clock))
}

#[test]
fn a_capture_survives_the_app_dying() {
    let mut ui = app();
    press_hotkey(&mut ui);
    ui.run();
    type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "a medias");

    let ui = restart(ui);

    ui.get_by_label(strings::CAPTURE_BODY_FIELD);
    assert_eq!(
        ui.state()
            .store()
            .setting("capture_body")
            .unwrap()
            .as_deref(),
        Some("a medias")
    );
}

#[test]
fn a_saved_or_discarded_capture_does_not_come_back() {
    for (modifiers, key) in [
        (Modifiers::COMMAND, Key::Enter),
        (Modifiers::NONE, Key::Escape),
    ] {
        let mut ui = app();
        press_hotkey(&mut ui);
        ui.run();
        type_into(&mut ui, strings::CAPTURE_BODY_FIELD, "hecha");
        ui.key_press_modifiers(modifiers, key);
        ui.run();

        let ui = restart(ui);

        assert!(ui.query_by_label(strings::CAPTURE_BODY_FIELD).is_none());
    }
}

#[test]
fn a_capture_near_the_limit_says_so() {
    let test = TestStore::new();
    let long = "x".repeat(eninotes_core::note::WARN_BODY_BYTES);
    test.store.set_setting("capture_body", &long).unwrap();

    let ui = start(test);

    ui.get_by_label(strings::BODY_NEAR_LIMIT);
}
