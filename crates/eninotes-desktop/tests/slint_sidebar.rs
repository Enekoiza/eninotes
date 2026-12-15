//! The notebooks of the Slint sidebar and the dialogs they open.
mod common;

use slint::Model;

use common::shell::{answer_name, notebook, notebook_names, shell};
use eninotes_desktop::strings;

#[test]
fn a_notebook_is_created_and_selected() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_notebook();
    assert!(shell.window().get_dialog_open());
    assert!(shell.window().get_dialog_naming());
    answer_name(&shell, "  Viajes ");
    assert!(!shell.window().get_dialog_open());
    assert!(notebook(&shell, "Viajes").expect("the notebook").selected);
    assert_eq!(shell.window().get_heading(), "Viajes");
}

#[test]
fn an_empty_name_is_not_accepted() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_notebook();
    answer_name(&shell, "   ");
    assert!(shell.window().get_dialog_open());
    assert!(!shell.window().get_dialog_valid());
    assert_eq!(notebook_names(&shell).len(), 2);
}

#[test]
fn a_long_name_is_cut_to_the_limit() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_notebook();
    shell.window().invoke_dialog_edited("é".repeat(105).into());
    assert_eq!(shell.window().get_dialog_name(), "é".repeat(100));
}

#[test]
fn a_cancelled_dialog_changes_nothing() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_notebook();
    shell.window().invoke_dialog_edited("Viajes".into());
    shell.window().invoke_dialog_cancelled();
    assert!(!shell.window().get_dialog_open());
    assert_eq!(notebook_names(&shell).len(), 2);
}

#[test]
fn a_notebook_is_renamed() {
    let (shell, _dir) = shell();
    let casa = notebook(&shell, "Casa").unwrap();
    shell.window().invoke_rename_notebook(casa.id);
    assert_eq!(shell.window().get_dialog_name(), "Casa");
    answer_name(&shell, "Hogar");
    assert!(notebook(&shell, "Hogar").is_some());
    assert!(notebook(&shell, "Casa").is_none());
}

#[test]
fn a_notebook_takes_and_loses_a_colour() {
    let (shell, _dir) = shell();
    let casa = notebook(&shell, "Casa").unwrap();
    shell.window().invoke_colour_notebook(casa.id.clone(), 0);
    let red = slint::Color::from_rgb_u8(0xEF, 0x44, 0x44);
    assert_eq!(notebook(&shell, "Casa").unwrap().colour, red);
    shell.window().invoke_colour_notebook(casa.id, -1);
    assert_eq!(notebook(&shell, "Casa").unwrap().colour.alpha(), 0);
}

#[test]
fn a_notebook_is_deleted_after_confirming() {
    let (shell, _dir) = shell();
    let casa = notebook(&shell, "Casa").unwrap();
    shell.window().invoke_delete_notebook(casa.id);
    assert!(shell.window().get_dialog_open());
    assert!(!shell.window().get_dialog_naming());
    assert_eq!(
        shell.window().get_dialog_message(),
        strings::confirm_delete_notebook("Casa")
    );
    assert!(notebook(&shell, "Casa").is_some());
    shell.window().invoke_dialog_accept_pressed();
    assert!(notebook(&shell, "Casa").is_none());
}

#[test]
fn the_inbox_cannot_be_deleted() {
    let (shell, _dir) = shell();
    let inbox = shell
        .window()
        .get_notebooks()
        .iter()
        .find(|row| row.is_default)
        .expect("the inbox");
    shell.window().invoke_delete_notebook(inbox.id);
    assert!(!shell.window().get_dialog_open());
}
