//! The Slint board and sidebar driven with the keyboard (NFR-12).
mod common;

use common::shell::{card, card_titles, element, notebook_names, press, select, shell};
use eninotes_desktop::strings;
use slint::platform::Key;

#[test]
fn arrows_move_the_focus_between_cards_and_enter_opens_one() {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    assert_eq!(shell.window().get_focused_card(), 0);
    press(&shell, &[], Key::RightArrow);
    assert_eq!(shell.window().get_focused_card(), 1);
    press(&shell, &[], Key::Return);
    assert_eq!(shell.window().get_note_title(), "Segunda");
    press(&shell, &[], Key::LeftArrow);
    press(&shell, &[], Key::LeftArrow);
    assert_eq!(shell.window().get_focused_card(), 0);
}

#[test]
fn alt_arrows_move_the_focused_card_and_keep_the_focus_on_it() {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    press(&shell, &[Key::Alt], Key::DownArrow);
    assert_eq!(card_titles(&shell), ["Segunda", "Primera", "Tercera"]);
    assert_eq!(shell.window().get_focused_card(), 1);
    press(&shell, &[Key::Alt], Key::UpArrow);
    assert_eq!(card_titles(&shell), ["Primera", "Segunda", "Tercera"]);
}

#[test]
fn ctrl_z_undoes_the_last_move() {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    press(&shell, &[Key::Alt], Key::DownArrow);
    press(&shell, &[Key::Control], "z");
    assert_eq!(card_titles(&shell), ["Primera", "Segunda", "Tercera"]);
}

#[test]
fn ctrl_z_in_the_editor_leaves_the_board_alone() {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    press(&shell, &[Key::Alt], Key::DownArrow);
    select(&shell, strings::BODY_FIELD);
    press(&shell, &[Key::Control], "z");
    assert_eq!(card_titles(&shell), ["Segunda", "Primera", "Tercera"]);
}

/// Opens the menu of the second card with these keys and takes its first entry.
fn pin_from_the_menu(modifiers: &[Key], key: Key) {
    let (shell, _dir) = shell();
    select(&shell, "Segunda");
    press(&shell, modifiers, key);
    element(&shell, strings::PIN);
    press(&shell, &[], Key::DownArrow);
    press(&shell, &[], Key::Return);
    assert!(card(&shell, "Segunda").pinned);
}

#[test]
fn shift_f10_opens_the_card_menu() {
    pin_from_the_menu(&[Key::Shift], Key::F10);
}

#[test]
fn the_menu_key_opens_the_card_menu() {
    pin_from_the_menu(&[], Key::Menu);
}

#[test]
fn arrows_move_between_notebooks_and_enter_chooses_one() {
    let (shell, _dir) = shell();
    let names = notebook_names(&shell);
    select(&shell, &names[0]);
    press(&shell, &[], Key::DownArrow);
    assert_eq!(shell.window().get_focused_notebook(), 1);
    press(&shell, &[], Key::Return);
    assert_eq!(shell.window().get_heading(), names[1].as_str());
}

#[test]
fn alt_arrows_reorder_notebooks() {
    let (shell, _dir) = shell();
    let names = notebook_names(&shell);
    select(&shell, &names[0]);
    press(&shell, &[Key::Alt], Key::DownArrow);
    assert_eq!(notebook_names(&shell), [names[1].clone(), names[0].clone()]);
    assert_eq!(shell.window().get_focused_notebook(), 1);
}

#[test]
fn the_menu_key_opens_the_notebook_menu() {
    let (shell, _dir) = shell();
    select(&shell, "Casa");
    press(&shell, &[], Key::Menu);
    element(&shell, strings::RENAME);
    press(&shell, &[], Key::DownArrow);
    press(&shell, &[], Key::Return);
    assert_eq!(shell.window().get_dialog_name(), "Casa");
}
