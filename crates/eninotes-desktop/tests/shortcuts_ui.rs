mod common;

use std::sync::atomic::Ordering;

use common::{
    TestStore,
    ui::{UiTest, start, with_notes},
};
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

#[test]
fn ctrl_z_after_deleting_the_notebook_does_nothing() {
    let test = TestStore::new();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    for title in ["C", "B", "A"] {
        test.note(work, title, "");
    }
    let mut ui = start(test);
    ui.get_by_label("Trabajo").click();
    ui.run();
    ui.get_by_label("C").click();
    ui.run();
    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(titles(&ui), ["A", "C", "B"]);
    menu(&mut ui, "Trabajo", strings::DELETE);
    ui.get_by_label(strings::CONFIRM_DELETE).click();
    ui.run();

    press(&mut ui, Modifiers::COMMAND, Key::Z);

    let store = ui.state().store();
    store.restore_notebook(work).unwrap();
    let notes = store.notes(work).unwrap();
    let found: Vec<_> = notes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(found, ["A", "C", "B"]);
}

#[test]
fn ctrl_z_after_a_new_note_does_nothing() {
    let mut ui = with_notes(4);
    ui.get_by_label("Nota 1").click();
    ui.run();
    press(&mut ui, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(titles(&ui), ["Nota 2", "Nota 1", "Nota 3", "Nota 4"]);
    ui.get_by_label(strings::NEW_NOTE).click();
    ui.run();
    // Takes the focus from the title field.
    ui.get_by_label("Nota 3").click();
    ui.run();

    press(&mut ui, Modifiers::COMMAND, Key::Z);

    assert_eq!(titles(&ui), ["", "Nota 2", "Nota 1", "Nota 3", "Nota 4"]);
}

#[test]
fn ctrl_z_after_a_quick_capture_does_nothing() {
    let mut ui = with_notes(4);
    ui.get_by_label("Nota 1").click();
    ui.run();
    press(&mut ui, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(titles(&ui), ["Nota 2", "Nota 1", "Nota 3", "Nota 4"]);
    ui.state().capture_signal().store(true, Ordering::SeqCst);
    ui.run();
    ui.get_by_label(strings::CAPTURE_TITLE_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::CAPTURE_TITLE_FIELD)
        .type_text("Idea");
    ui.step();
    press(&mut ui, Modifiers::COMMAND, Key::Enter);
    ui.get_by_label("Nota 3").click();
    ui.run();

    press(&mut ui, Modifiers::COMMAND, Key::Z);

    assert_eq!(
        titles(&ui),
        ["Idea", "Nota 2", "Nota 1", "Nota 3", "Nota 4"]
    );
}

#[test]
fn ctrl_z_after_duplicating_does_nothing() {
    let mut ui = with_notes(4);
    ui.get_by_label("Nota 4").click();
    ui.run();
    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 2", "Nota 4", "Nota 3"]);
    menu(&mut ui, "Nota 2", strings::DUPLICATE);

    press(&mut ui, Modifiers::COMMAND, Key::Z);

    assert_eq!(
        titles(&ui),
        ["Nota 1", "Nota 2", "Nota 2 (copia)", "Nota 4", "Nota 3"]
    );
}

fn focus(ui: &mut UiTest, label: &str) {
    ui.get_by_label(label).focus();
    ui.run();
}

#[test]
fn plain_arrows_move_the_focus_between_cards() {
    let mut ui = with_notes(2);
    let one = ui.get_by_label("Nota 1").rect();
    let two = ui.get_by_label("Nota 2").rect();
    assert!(two.left() > one.right() && two.top() == one.top());
    focus(&mut ui, "Nota 1");

    press(&mut ui, Modifiers::NONE, Key::ArrowRight);
    assert!(ui.get_by_label("Nota 2").is_focused());
    press(&mut ui, Modifiers::NONE, Key::ArrowLeft);
    assert!(ui.get_by_label("Nota 1").is_focused());
    assert_eq!(titles(&ui), ["Nota 1", "Nota 2"]);
}

#[test]
fn alt_arrows_keep_the_focus_on_the_moved_card() {
    let mut ui = with_notes(4);
    focus(&mut ui, "Nota 3");

    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 3", "Nota 2", "Nota 4"]);
    assert!(ui.get_by_label("Nota 3").is_focused());
    press(&mut ui, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(titles(&ui), ["Nota 1", "Nota 2", "Nota 3", "Nota 4"]);
    assert!(ui.get_by_label("Nota 3").is_focused());
}

#[test]
fn shift_f10_opens_the_card_menu_ready_to_use() {
    let mut ui = with_notes(3);
    focus(&mut ui, "Nota 2");

    press(&mut ui, Modifiers::SHIFT, Key::F10);
    ui.get_by_label(strings::DUPLICATE);
    // The first entry has the focus.
    press(&mut ui, Modifiers::NONE, Key::Enter);

    assert_eq!(titles(&ui), ["Nota 2", "Nota 1", "Nota 3"]);
    assert!(ui.state().board().notes()[0].pinned);
}

#[test]
fn a_card_can_be_moved_to_another_notebook_from_the_keyboard() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Viajera", "");
    let other = test.store.create_notebook("Destino").unwrap().id;
    let mut ui = start(test);
    focus(&mut ui, "Viajera");
    press(&mut ui, Modifiers::NONE, Key::Menu);

    focus(&mut ui, strings::MOVE_TO);
    press(&mut ui, Modifiers::NONE, Key::Enter);
    // The notebook is also in the sidebar: the entry of the menu is the last.
    ui.get_all_by_label("Destino").last().unwrap().focus();
    ui.run();
    press(&mut ui, Modifiers::NONE, Key::Enter);

    assert_eq!(ui.state().store().notes(other).unwrap().len(), 1);
}

#[test]
fn the_menu_key_opens_the_notebook_menu() {
    let test = TestStore::new();
    test.store.create_notebook("Trabajo").unwrap();
    let mut ui = start(test);
    focus(&mut ui, "Trabajo");

    press(&mut ui, Modifiers::NONE, Key::Menu);
    ui.get_by_label(strings::EXPORT);
    press(&mut ui, Modifiers::NONE, Key::Enter);

    // The first entry renames.
    ui.get_by_label(strings::NOTEBOOK_NAME);
}

/// Notebook names as stored, in sidebar order.
fn names(ui: &UiTest) -> Vec<String> {
    let notebooks = ui.state().store().notebooks().unwrap();
    notebooks.into_iter().map(|n| n.name).collect()
}

#[test]
fn alt_arrows_reorder_notebooks() {
    let test = TestStore::new();
    test.store.create_notebook("Uno").unwrap();
    test.store.create_notebook("Dos").unwrap();
    let mut ui = start(test);
    let before = names(&ui);
    focus(&mut ui, &before[2]);

    press(&mut ui, Modifiers::ALT, Key::ArrowUp);
    assert_eq!(
        names(&ui),
        [&before[0], &before[2], &before[1]].map(String::clone)
    );
    assert!(ui.get_by_label(&before[2]).is_focused());
    press(&mut ui, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(names(&ui), before);
    assert!(ui.get_by_label(&before[2]).is_focused());
}

#[test]
fn plain_arrows_move_the_focus_between_notebooks() {
    let test = TestStore::new();
    test.store.create_notebook("Uno").unwrap();
    test.store.create_notebook("Dos").unwrap();
    let mut ui = start(test);
    let before = names(&ui);
    focus(&mut ui, &before[1]);

    press(&mut ui, Modifiers::NONE, Key::ArrowDown);
    assert!(ui.get_by_label(&before[2]).is_focused());
    press(&mut ui, Modifiers::NONE, Key::ArrowUp);
    assert!(ui.get_by_label(&before[1]).is_focused());
    assert_eq!(names(&ui), before);
}
