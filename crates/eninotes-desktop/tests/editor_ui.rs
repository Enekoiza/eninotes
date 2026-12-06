mod common;

use std::sync::atomic::Ordering;

use common::{
    TestStore, sql,
    ui::{UiTest, commands, request_close, start},
};
use eframe::egui::ViewportCommand;
use egui_kittest::kittest::Queryable;
use eninotes_core::note::MAX_BODY_BYTES;
use eninotes_desktop::strings;

/// Two notes, the first one open.
fn app(first_body: &str) -> UiTest {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Otra", "");
    test.note(inbox, "Abierta", first_body);
    let mut ui = start(test);
    ui.get_by_label("Abierta").click();
    ui.run();
    ui
}

fn stored(ui: &UiTest, title: &str) -> String {
    let app = ui.state();
    let inbox = app.board().notes()[0].notebook_id;
    let notes = app.store().notes(inbox).unwrap();
    notes.into_iter().find(|n| n.title == title).unwrap().body
}

/// One frame; the harness advances the clock a quarter of a second each time.
fn type_body(ui: &mut UiTest, text: &str) {
    if !ui.get_by_label(strings::BODY_FIELD).is_focused() {
        ui.get_by_label(strings::BODY_FIELD).focus();
        ui.step();
    }
    ui.get_by_label(strings::BODY_FIELD).type_text(text);
    ui.step();
}

#[test]
fn toggles_edit_and_preview() {
    let mut ui = app("# Encabezado");
    ui.get_by_label(strings::BODY_FIELD);
    ui.get_by_label(strings::PREVIEW).click();
    ui.run();
    // Rendered, without its Markdown marker.
    ui.get_by_label("Encabezado");
    assert!(ui.query_by_label(strings::BODY_FIELD).is_none());

    ui.get_by_label(strings::EDIT).click();
    ui.run();
    ui.get_by_label(strings::BODY_FIELD);
}

#[test]
fn saves_after_pause() {
    let mut ui = app("");
    type_body(&mut ui, "hola");
    assert_eq!(stored(&ui, "Abierta"), "");

    ui.run_steps(4);
    assert_eq!(stored(&ui, "Abierta"), "hola");
    // The card follows.
    assert_eq!(ui.state().board().notes()[0].body, "hola");
}

#[test]
fn saves_during_continuous_typing() {
    let mut ui = app("");
    for _ in 0..8 {
        type_body(&mut ui, "a");
    }
    // Never a pause, yet it was written (NFR-05).
    assert!(stored(&ui, "Abierta").len() >= 4);
}

#[test]
fn flushes_on_note_switch_and_close() {
    let mut ui = app("");
    type_body(&mut ui, "uno");
    ui.get_by_label("Otra").click();
    ui.step();
    ui.step();
    assert_eq!(stored(&ui, "Abierta"), "uno");

    type_body(&mut ui, "dos");
    assert_eq!(stored(&ui, "Otra"), "");
    ui.state_mut().close();
    assert_eq!(stored(&ui, "Otra"), "dos");
}

#[test]
fn blocks_oversized_body() {
    // Three bytes short of the limit.
    let line = format!("{}\n", "a".repeat(99));
    let mut body = line.repeat(MAX_BODY_BYTES / 100 + 1);
    body.truncate(MAX_BODY_BYTES - 3);
    let mut ui = app(&body);
    ui.get_by_label(strings::BODY_NEAR_LIMIT);

    type_body(&mut ui, "123456");
    ui.run_steps(4);
    assert_eq!(stored(&ui, "Abierta").len(), MAX_BODY_BYTES - 3);
    ui.get_by_label(strings::BODY_FULL);

    type_body(&mut ui, "12");
    ui.run_steps(4);
    assert_eq!(stored(&ui, "Abierta").len(), MAX_BODY_BYTES - 1);
}

/// Makes every write of a body fail.
const FULL_DISK: &str = "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
     BEGIN SELECT RAISE(ABORT, 'disk full'); END";

#[test]
fn a_failed_save_keeps_the_text() {
    let mut ui = app("");
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "uno");
    ui.run_steps(5);
    ui.get_by_label(strings::DISMISS);

    // Leaving the note would lose what could not be written.
    let open = ui.state().selected();
    ui.get_by_label("Otra").click();
    ui.run_steps(3);
    assert_eq!(ui.state().selected(), open);

    sql(ui.dir.path(), "DROP TRIGGER full_disk");
    ui.run_steps(8);
    assert_eq!(stored(&ui, "Abierta"), "uno");
}

#[test]
fn a_note_whose_revision_cannot_be_read_does_not_open() {
    let mut ui = app("");
    let open = ui.state().selected();
    sql(ui.dir.path(), "DROP TABLE outbox");
    ui.get_by_label("Otra").click();
    ui.run_steps(3);
    assert_eq!(ui.state().selected(), open);
    ui.get_by_label(strings::DISMISS);
}

#[test]
fn closing_saves_what_is_unsaved() {
    let mut ui = app("");
    type_body(&mut ui, "dos");

    request_close(&mut ui);
    assert!(!commands(&ui).contains(&ViewportCommand::CancelClose));
    assert_eq!(stored(&ui, "Abierta"), "dos");
}

#[test]
fn closing_when_the_note_cannot_be_written_asks_first() {
    let mut ui = app("");
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "uno");

    request_close(&mut ui);
    assert!(commands(&ui).contains(&ViewportCommand::CancelClose));
    ui.run_steps(2);
    ui.get_by_label(strings::CLOSE_UNSAVED);
    ui.get_by_label(strings::DISMISS);

    ui.get_by_label(strings::CANCEL).click();
    ui.step();
    ui.step();
    assert!(ui.query_by_label(strings::CLOSE_UNSAVED).is_none());

    request_close(&mut ui);
    assert!(commands(&ui).contains(&ViewportCommand::CancelClose));
    ui.run_steps(2);
    ui.get_by_label(strings::CLOSE_ANYWAY).click();
    ui.step();
    assert!(commands(&ui).contains(&ViewportCommand::Close));

    request_close(&mut ui);
    assert!(!commands(&ui).contains(&ViewportCommand::CancelClose));
}

#[test]
fn closing_again_once_it_can_be_written_saves_and_closes() {
    let mut ui = app("");
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "uno");
    request_close(&mut ui);
    assert!(commands(&ui).contains(&ViewportCommand::CancelClose));

    sql(ui.dir.path(), "DROP TRIGGER full_disk");
    request_close(&mut ui);
    assert!(!commands(&ui).contains(&ViewportCommand::CancelClose));
    assert_eq!(stored(&ui, "Abierta"), "uno");
}

#[test]
fn closing_anyway_still_keeps_a_capture() {
    let mut ui = app("");
    sql(ui.dir.path(), FULL_DISK);
    type_body(&mut ui, "uno");
    request_close(&mut ui);
    ui.run_steps(2);
    ui.get_by_label(strings::CLOSE_ANYWAY).click();
    ui.step();

    ui.state().capture_signal().store(true, Ordering::SeqCst);
    ui.run_steps(2);
    ui.get_by_label(strings::CAPTURE_BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::CAPTURE_BODY_FIELD)
        .type_text("idea");
    ui.step();

    request_close(&mut ui);
    assert!(commands(&ui).contains(&ViewportCommand::CancelClose));
    ui.get_by_label(strings::CAPTURE_BODY_FIELD);
    assert!(ui.query_by_label(strings::CLOSE_UNSAVED).is_none());
}
