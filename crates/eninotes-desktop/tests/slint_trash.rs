//! The trash of the Slint window.
mod common;

use i_slint_backend_testing::ElementHandle;
use slint::{Model, platform::Key};

use common::shell::{card, card_titles, element, notebook, notebook_names, press, select, shell};
use eninotes_desktop::{slint_ui::SlintApp, strings};

fn delete_note(shell: &SlintApp, title: &str) {
    let id = card(shell, title).id;
    shell.window().invoke_delete_card(id);
}

fn delete_notebook(shell: &SlintApp, name: &str) {
    let id = notebook(shell, name).expect("the notebook").id;
    shell.window().invoke_delete_notebook(id);
    shell.window().invoke_dialog_accept_pressed();
}

fn shown(shell: &SlintApp, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(shell.window(), label)
        .next()
        .is_some()
}

#[test]
fn lists_what_was_deleted() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    delete_notebook(&shell, "Casa");
    select(&shell, strings::TRASH);

    element(&shell, "Segunda");
    element(&shell, &strings::notebook_in_trash("Casa", 0));
    element(&shell, &strings::restore("Segunda"));
    element(&shell, &strings::restore("Casa"));
}

#[test]
fn restores_a_note_and_a_notebook() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    delete_notebook(&shell, "Casa");
    select(&shell, strings::TRASH);
    select(&shell, &strings::restore("Segunda"));
    select(&shell, &strings::restore("Casa"));
    element(&shell, strings::TRASH_EMPTY);

    select(&shell, "Entrada");
    assert!(!shell.window().get_trash_open());
    assert!(card_titles(&shell).contains(&"Segunda".to_owned()));
    assert!(notebook_names(&shell).contains(&"Casa".to_owned()));
}

#[test]
fn restores_with_the_keyboard() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, strings::TRASH);
    // From the search field, above the trash.
    select(&shell, strings::SEARCH);
    // Past the button that empties the trash, to the only item.
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    element(&shell, strings::TRASH_EMPTY);
}

#[test]
fn an_empty_trash_says_so() {
    let (shell, _dir) = shell();
    select(&shell, strings::TRASH);
    element(&shell, strings::TRASH_EMPTY);
    assert!(!shown(&shell, strings::EMPTY_TRASH));
}

#[test]
fn emptying_the_trash_asks_first() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, strings::TRASH);
    select(&shell, strings::EMPTY_TRASH);
    assert!(shell.window().get_dialog_open());
    assert_eq!(
        shell.window().get_dialog_message(),
        strings::CONFIRM_EMPTY_TRASH
    );
    element(&shell, "Segunda");

    shell.window().invoke_dialog_accept_pressed();
    element(&shell, strings::TRASH_EMPTY);
    assert!(!shown(&shell, &strings::restore("Segunda")));
}

#[test]
fn cancelling_keeps_the_trash() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, strings::TRASH);
    select(&shell, strings::EMPTY_TRASH);
    shell.window().invoke_dialog_cancelled();
    assert!(!shell.window().get_dialog_open());
    element(&shell, &strings::restore("Segunda"));
}

#[test]
fn a_cancelled_dialog_gives_the_keyboard_back_to_the_button() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, strings::TRASH);
    select(&shell, strings::SEARCH);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    assert!(shell.window().get_dialog_open());
    press(&shell, &[], Key::Escape);
    assert!(!shell.window().get_dialog_open());
    // The button that empties the trash has the keyboard again.
    press(&shell, &[], Key::Return);
    assert!(shell.window().get_dialog_open());
}

#[test]
fn an_emptied_trash_gives_the_keyboard_to_the_search_field() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, strings::TRASH);
    select(&shell, strings::SEARCH);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    shell.window().invoke_dialog_accept_pressed();
    element(&shell, strings::TRASH_EMPTY);
    press(&shell, &[], "q");
    assert_eq!(shell.window().get_query(), "q");
}

#[test]
fn cards_left_for_the_trash_do_not_take_the_keyboard_back() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, "Primera");
    select(&shell, strings::TRASH);
    select(&shell, strings::EMPTY_TRASH);
    press(&shell, &[], Key::Escape);
    assert!(!shell.window().get_dialog_open());
    // The hidden cards did not take it: Tab reaches the trash, from the start.
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    assert!(shell.window().get_dialog_open());
}

#[test]
fn restoring_with_the_keyboard_moves_it_to_the_next_item() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    delete_note(&shell, "Tercera");
    select(&shell, strings::TRASH);
    select(&shell, strings::SEARCH);
    // Past the button that empties the trash, to the first item.
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    assert_eq!(shell.window().get_trash_rows().row_count(), 1);
    // The keyboard stayed on the list: Return restores the other item.
    press(&shell, &[], Key::Return);
    element(&shell, strings::TRASH_EMPTY);
}

#[test]
fn restoring_the_last_item_with_the_keyboard_gives_it_to_the_search_field() {
    let (shell, _dir) = shell();
    delete_note(&shell, "Segunda");
    select(&shell, strings::TRASH);
    select(&shell, strings::SEARCH);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    element(&shell, strings::TRASH_EMPTY);
    press(&shell, &[], "q");
    assert_eq!(shell.window().get_query(), "q");
}
