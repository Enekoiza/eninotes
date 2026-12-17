//! The cards of the Slint board and what can be done with them.
mod common;

use common::shell::{card, card_titles, centre, click, element, notebook, shell};
use eninotes_desktop::{slint_ui::SlintApp, strings};
use i_slint_backend_testing::ElementHandle;
use slint::{LogicalPosition, Model, platform::PointerEventButton};

/// Clicks an entry of a menu opened at `at`: its elements are placed from there.
fn choose(shell: &SlintApp, at: LogicalPosition, entry: &ElementHandle) {
    let inside = centre(entry);
    let on_screen = LogicalPosition::new(at.x + inside.x, at.y + inside.y);
    click(shell, on_screen, PointerEventButton::Left);
}

#[test]
fn pinning_moves_a_card_to_the_top_and_marks_it() {
    let (shell, _dir) = shell();
    shell
        .window()
        .invoke_pin_card(card(&shell, "Tercera").id, true);
    assert_eq!(card_titles(&shell), ["Tercera", "Primera", "Segunda"]);
    assert!(card(&shell, "Tercera").pinned);
    shell
        .window()
        .invoke_pin_card(card(&shell, "Tercera").id, false);
    assert!(!card(&shell, "Tercera").pinned);
}

#[test]
fn a_duplicate_sits_after_the_original() {
    let (shell, _dir) = shell();
    shell
        .window()
        .invoke_duplicate_card(card(&shell, "Primera").id);
    let titles = card_titles(&shell);
    assert_eq!(titles.len(), 4);
    assert!(titles[1].starts_with("Primera"), "{titles:?}");
}

#[test]
fn a_deleted_card_leaves_the_board_and_closes() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    shell
        .window()
        .invoke_delete_card(card(&shell, "Segunda").id);
    assert_eq!(card_titles(&shell), ["Primera", "Tercera"]);
    assert!(!shell.window().get_note_open());
}

#[test]
fn a_card_moves_to_another_notebook() {
    let (shell, _dir) = shell();
    let targets: Vec<_> = shell
        .window()
        .get_move_targets()
        .iter()
        .map(|row| row.name.to_string())
        .collect();
    assert_eq!(targets, ["Casa"]);
    let casa = notebook(&shell, "Casa").unwrap();
    shell
        .window()
        .invoke_move_card(card(&shell, "Segunda").id, casa.id);
    assert_eq!(card_titles(&shell), ["Primera", "Tercera"]);
    assert_eq!(notebook(&shell, "Casa").unwrap().count, 1);
}

#[test]
fn a_right_click_opens_the_card_menu() {
    let (shell, _dir) = shell();
    let at = centre(&element(&shell, "Segunda"));
    click(&shell, at, PointerEventButton::Right);
    let pin = element(&shell, strings::PIN);
    choose(&shell, at, &pin);
    assert!(card(&shell, "Segunda").pinned);
}

#[test]
fn a_right_click_opens_the_notebook_menu() {
    let (shell, _dir) = shell();
    let at = centre(&element(&shell, "Casa"));
    click(&shell, at, PointerEventButton::Right);
    let rename = element(&shell, strings::RENAME);
    choose(&shell, at, &rename);
    assert_eq!(shell.window().get_dialog_name(), "Casa");
}

/// Behaviour the board already had, kept while it changes.
#[test]
fn a_card_shows_when_it_was_changed_and_whether_claude_wrote_it() {
    let (shell, _dir) = shell();
    let card = card(&shell, "Primera");
    assert!(!card.date.is_empty());
    assert!(!card.from_claude);
}

#[test]
fn a_new_note_appears_first_and_is_stored() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_note();

    assert_eq!(
        card_titles(&shell),
        [strings::UNTITLED, "Primera", "Segunda", "Tercera"]
    );
    assert!(shell.window().get_cards().row_data(0).unwrap().selected);
    let mut stored = Vec::new();
    shell.change(|app| {
        let inbox = app.store().notebooks().unwrap()[0].id;
        stored = app.store().notes(inbox).unwrap();
    });
    let titles: Vec<_> = stored.iter().map(|note| note.title.as_str()).collect();
    assert_eq!(titles, ["", "Primera", "Segunda", "Tercera"]);
}
