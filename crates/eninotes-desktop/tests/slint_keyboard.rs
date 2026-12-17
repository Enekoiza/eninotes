//! The Slint board and sidebar driven with the keyboard (NFR-12).
mod common;

use std::sync::atomic::Ordering;

use common::{
    TestStore,
    shell::{
        card, card_titles, centre, click, element, long_sidebar, notebook, notebook_names, press,
        select, shell, shell_on,
    },
};
use eninotes_desktop::strings;
use slint::{
    LogicalPosition,
    platform::{Key, PointerEventButton},
};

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

#[test]
fn a_closed_dialog_gives_the_keyboard_back_to_the_notebooks() {
    let (shell, _dir) = shell();
    select(&shell, "Casa");
    press(&shell, &[], Key::Menu);
    element(&shell, strings::RENAME);
    press(&shell, &[], Key::DownArrow);
    press(&shell, &[], Key::Return);
    assert!(shell.window().get_dialog_open());
    press(&shell, &[], Key::Escape);
    assert!(!shell.window().get_dialog_open());
    press(&shell, &[], Key::UpArrow);
    assert_eq!(shell.window().get_focused_notebook(), 0);
}

#[test]
fn a_closed_dialog_gives_the_keyboard_back_to_the_cards() {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    shell
        .window()
        .invoke_rename_notebook(notebook(&shell, "Casa").unwrap().id);
    press(&shell, &[], Key::Escape);
    assert!(!shell.window().get_dialog_open());
    press(&shell, &[], Key::RightArrow);
    assert_eq!(shell.window().get_focused_card(), 1);
}

#[test]
fn the_focused_notebook_stays_in_view_and_its_menu_opens_there() {
    let (shell, _dir) = long_sidebar();
    let names = notebook_names(&shell);
    select(&shell, &names[0]);
    for _ in 1..names.len() {
        press(&shell, &[], Key::DownArrow);
    }
    assert_eq!(
        shell.window().get_focused_notebook(),
        names.len() as i32 - 1
    );
    element(&shell, names.last().unwrap());
    while shell.window().get_focused_notebook() > 20 {
        press(&shell, &[], Key::UpArrow);
    }
    let row = element(&shell, &names[20]).absolute_position();
    press(&shell, &[], Key::Menu);
    // A popup places its entries from its own corner, so the entry is only
    // under this point if the menu opened on the row.
    let entry = centre(&element(&shell, strings::RENAME));
    let on_screen = LogicalPosition::new(row.x + 20. + entry.x, row.y + 20. + entry.y);
    click(&shell, on_screen, PointerEventButton::Left);
    assert!(shell.window().get_dialog_open());
    assert_eq!(shell.window().get_dialog_name(), names[20].as_str());
}

#[test]
fn the_focus_ring_stays_on_a_card_when_the_board_gets_shorter() {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    press(&shell, &[], Key::RightArrow);
    press(&shell, &[], Key::RightArrow);
    assert_eq!(shell.window().get_focused_card(), 2);
    shell
        .window()
        .invoke_delete_card(card(&shell, "Tercera").id);
    slint::platform::update_timers_and_animations();
    assert_eq!(shell.window().get_focused_card(), 1);
}

#[test]
fn the_focus_ring_stays_on_a_notebook_when_the_list_gets_shorter() {
    let (shell, _dir) = shell();
    select(&shell, "Casa");
    assert_eq!(shell.window().get_focused_notebook(), 1);
    let casa = notebook(&shell, "Casa").unwrap();
    shell.window().invoke_delete_notebook(casa.id);
    shell.window().invoke_dialog_accept_pressed();
    slint::platform::update_timers_and_animations();
    assert_eq!(shell.window().get_focused_notebook(), 0);
}

#[test]
fn tab_stays_inside_a_dialog() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_notebook();
    // The field, Cancel, Save and the field again.
    for _ in 0..3 {
        press(&shell, &[], Key::Tab);
    }
    press(&shell, &[], "x");
    assert_eq!(shell.window().get_dialog_name(), "x");
    for _ in 0..3 {
        press(&shell, &[Key::Shift], Key::Tab);
    }
    press(&shell, &[], "y");
    assert_eq!(shell.window().get_dialog_name(), "xy");
}

#[test]
fn tab_stays_inside_the_capture() {
    let (shell, _dir) = shell();
    shell.change(|app| app.capture_signal().store(true, Ordering::SeqCst));
    shell.tick();
    // The text, Save, Cancel and the title.
    for _ in 0..3 {
        press(&shell, &[], Key::Tab);
    }
    press(&shell, &[], "t");
    assert_eq!(shell.window().get_capture_title(), "t");
    for _ in 0..3 {
        press(&shell, &[Key::Shift], Key::Tab);
    }
    press(&shell, &[], "b");
    assert_eq!(shell.window().get_capture_body(), "b");
}

#[test]
fn a_dialog_has_the_keyboard_again_after_a_capture_over_it() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_notebook();
    press(&shell, &[], "a");
    shell.change(|app| app.capture_signal().store(true, Ordering::SeqCst));
    shell.tick();
    press(&shell, &[], Key::Escape);
    assert!(shell.window().get_dialog_open());
    press(&shell, &[], Key::Escape);
    assert!(!shell.window().get_dialog_open());
}

#[test]
fn a_cancelled_dialog_gives_the_keyboard_back_to_new_notebook() {
    let (shell, _dir) = shell();
    select(&shell, "Entrada");
    press(&shell, &[Key::Shift], Key::Tab);
    press(&shell, &[], Key::Return);
    assert!(shell.window().get_dialog_open());
    press(&shell, &[], Key::Escape);
    assert!(!shell.window().get_dialog_open());
    press(&shell, &[], Key::Return);
    assert!(shell.window().get_dialog_open());
}

/// The titles after `act`, with a card moved first so that there is something to undo.
fn undo_after(
    act: impl FnOnce(&eninotes_desktop::slint_ui::SlintApp),
) -> (Vec<String>, Vec<String>) {
    let (shell, _dir) = shell();
    select(&shell, "Primera");
    press(&shell, &[Key::Alt], Key::DownArrow);
    assert_eq!(card_titles(&shell), ["Segunda", "Primera", "Tercera"]);
    act(&shell);
    select(&shell, "Tercera");
    let before = card_titles(&shell);
    press(&shell, &[Key::Control], "z");
    (before, card_titles(&shell))
}

#[test]
fn ctrl_z_undoes_only_the_last_move() {
    let (shell, _dir) = shell();
    select(&shell, "Tercera");
    press(&shell, &[Key::Alt], Key::UpArrow);
    press(&shell, &[Key::Alt], Key::UpArrow);
    assert_eq!(card_titles(&shell), ["Tercera", "Primera", "Segunda"]);
    press(&shell, &[Key::Control], "z");
    assert_eq!(card_titles(&shell), ["Primera", "Tercera", "Segunda"]);
    press(&shell, &[Key::Control], "z");
    assert_eq!(card_titles(&shell), ["Primera", "Tercera", "Segunda"]);
}

#[test]
fn ctrl_z_after_a_new_note_does_nothing() {
    let (before, after) = undo_after(|shell| shell.window().invoke_new_note());
    assert_eq!(before[0], strings::UNTITLED);
    assert_eq!(before, after);
}

#[test]
fn ctrl_z_after_a_quick_capture_does_nothing() {
    let (before, after) = undo_after(|shell| {
        shell.change(|app| app.capture_signal().store(true, Ordering::SeqCst));
        shell.tick();
        press(shell, &[], "idea");
        press(shell, &[Key::Control], Key::Return);
    });
    assert_eq!(before.len(), 4);
    assert_eq!(before, after);
}

#[test]
fn ctrl_z_after_duplicating_does_nothing() {
    let (before, after) = undo_after(|shell| {
        shell
            .window()
            .invoke_duplicate_card(card(shell, "Segunda").id);
    });
    assert_eq!(before.len(), 4);
    assert_eq!(before, after);
}

#[test]
fn ctrl_z_after_deleting_the_notebook_does_nothing() {
    let test = TestStore::new();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    for title in ["C", "B", "A"] {
        test.note(work, title, "");
    }
    let (shell, _dir) = shell_on(test);
    select(&shell, "Trabajo");
    select(&shell, "C");
    press(&shell, &[Key::Alt], Key::UpArrow);
    assert_eq!(card_titles(&shell), ["A", "C", "B"]);
    shell
        .window()
        .invoke_delete_notebook(work.to_string().into());
    shell.window().invoke_dialog_accept_pressed();
    assert!(notebook(&shell, "Trabajo").is_none());

    select(&shell, "Entrada");
    press(&shell, &[Key::Control], "z");

    let mut found = Vec::new();
    shell.change(|app| {
        app.store().restore_notebook(work).unwrap();
        found = app.store().notes(work).unwrap();
    });
    let titles: Vec<_> = found.iter().map(|note| note.title.as_str()).collect();
    assert_eq!(titles, ["A", "C", "B"]);
}

#[test]
fn a_card_can_be_moved_to_another_notebook_from_the_keyboard() {
    let (shell, _dir) = shell();
    select(&shell, "Segunda");
    press(&shell, &[], Key::Menu);
    element(&shell, strings::MOVE_TO);
    // Pin, Duplicate and Delete come first; the fourth entry opens the notebooks.
    for _ in 0..4 {
        press(&shell, &[], Key::DownArrow);
    }
    press(&shell, &[], Key::RightArrow);
    press(&shell, &[], Key::DownArrow);
    press(&shell, &[], Key::Return);

    assert_eq!(card_titles(&shell), ["Primera", "Tercera"]);
    assert_eq!(notebook(&shell, "Casa").unwrap().count, 1);
}
