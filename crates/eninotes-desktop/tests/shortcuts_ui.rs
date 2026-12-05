mod common;

use common::ui::{UiTest, with_notes};
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use eninotes_desktop::strings;

/// Titles as stored, in board order.
fn titles(ui: &UiTest) -> Vec<String> {
    let app = ui.state();
    let inbox = app.board().notes()[0].notebook_id;
    let notes = app.store().notes(inbox).unwrap();
    assert_eq!(notes, app.board().notes(), "screen and database differ");
    notes.into_iter().map(|n| n.title).collect()
}

fn menu(ui: &mut UiTest, card: &str, entry: &str) {
    ui.get_by_label(card).click_secondary();
    ui.run();
    ui.get_by_label(entry).click();
    ui.run();
}

fn press(ui: &mut UiTest, modifiers: Modifiers, key: Key) {
    ui.key_press_modifiers(modifiers, key);
    ui.run();
}

#[test]
fn pin_moves_to_top() {
    let mut ui = with_notes(4);
    menu(&mut ui, "Nota 3", strings::PIN);
    assert_eq!(titles(&ui), ["Nota 3", "Nota 1", "Nota 2", "Nota 4"]);
    assert!(ui.state().board().notes()[0].pinned);
    ui.get_by_label(strings::PINNED);

    menu(&mut ui, "Nota 3", strings::UNPIN);
    assert!(ui.query_by_label(strings::PINNED).is_none());
}

#[test]
fn duplicate_sits_after_original() {
    let mut ui = with_notes(3);
    menu(&mut ui, "Nota 2", strings::DUPLICATE);
    assert_eq!(
        titles(&ui),
        ["Nota 1", "Nota 2", "Nota 2 (copia)", "Nota 3"]
    );
    let notes = ui.state().board().notes();
    assert_eq!(notes[2].body, notes[1].body);
}

#[test]
fn alt_arrows_move_focused_card() {
    let mut ui = with_notes(4);
    ui.get_by_label("Nota 3").click();
    ui.run();

    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 3", "Nota 2", "Nota 4"]);
    press(&mut ui, Modifiers::ALT, Key::ArrowDown);
    press(&mut ui, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 2", "Nota 4", "Nota 3"]);
}

#[test]
fn ctrl_z_undoes_last_move() {
    let mut ui = with_notes(4);
    ui.get_by_label("Nota 4").click();
    ui.run();
    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 4", "Nota 2", "Nota 3"]);

    press(&mut ui, Modifiers::COMMAND, Key::Z);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 2", "Nota 4", "Nota 3"]);
    // Only the last move.
    press(&mut ui, Modifiers::COMMAND, Key::Z);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 2", "Nota 4", "Nota 3"]);
}

#[test]
fn ctrl_z_in_the_editor_leaves_the_board_alone() {
    let mut ui = with_notes(3);
    ui.get_by_label("Nota 3").click();
    ui.run();
    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.run();

    press(&mut ui, Modifiers::COMMAND, Key::Z);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 3", "Nota 2"]);
}
