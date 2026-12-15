//! Export, import and the theme, from the foot of the Slint sidebar.
mod common;

use std::{path::Path, rc::Rc};

use common::shell::{card_titles, centre, click, element, notebook, shell};
use eninotes_desktop::{slint_ui::SlintApp, slint_ui::Tokens, strings};
use slint::{
    ComponentHandle, Model,
    platform::{PointerEventButton, WindowEvent, WindowEventDispatchResult},
};

/// Answers the folder dialog with `folder`.
fn pick(shell: &SlintApp, folder: Option<&Path>) {
    let folder = folder.map(Path::to_path_buf);
    shell.change(|app| app.set_folder_picker(Box::new(move || folder.clone())));
}

fn files(folder: &Path) -> usize {
    std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| if path.is_dir() { files(&path) } else { 1 })
        .sum()
}

#[test]
fn everything_is_exported_and_a_notice_says_so() {
    let (shell, _dir) = shell();
    let folder = tempfile::tempdir().unwrap();
    pick(&shell, Some(folder.path()));
    shell.window().invoke_export_all();
    assert_eq!(files(folder.path()), 3);
    assert_eq!(shell.window().get_notice(), strings::exported(3));
    shell.window().invoke_dismiss_notice();
    assert_eq!(shell.window().get_notice(), "");
}

#[test]
fn one_notebook_is_exported_and_imported_into_another() {
    let (shell, _dir) = shell();
    let folder = tempfile::tempdir().unwrap();
    pick(&shell, Some(folder.path()));
    let inbox = notebook(&shell, "Entrada").unwrap();
    shell.window().invoke_export_notebook(inbox.id);
    assert_eq!(files(folder.path()), 3);
    pick(&shell, Some(&folder.path().join("Entrada")));
    let casa = notebook(&shell, "Casa").unwrap();
    shell.window().invoke_import_notebook(casa.id);
    assert_eq!(notebook(&shell, "Casa").unwrap().count, 3);
    assert_eq!(shell.window().get_notice(), strings::imported(3, &[]));
    assert_eq!(card_titles(&shell).len(), 3);
}

#[test]
fn a_cancelled_folder_dialog_does_nothing() {
    let (shell, _dir) = shell();
    pick(&shell, None);
    shell.window().invoke_export_all();
    assert_eq!(shell.window().get_notice(), "");
}

#[test]
fn a_failed_export_shows_the_error() {
    let (shell, _dir) = shell();
    let file = tempfile::NamedTempFile::new().unwrap();
    pick(&shell, Some(file.path()));
    shell.window().invoke_export_all();
    assert_ne!(shell.window().get_error(), "");
    shell.window().invoke_dismiss_error();
    assert_eq!(shell.window().get_error(), "");
}

/// The folder dialog runs its own event loop, in which the timer keeps firing.
#[test]
fn a_tick_while_the_folder_dialog_is_open_is_ignored() {
    let (shell, _dir) = shell();
    let shell = Rc::new(shell);
    let inside = Rc::downgrade(&shell);
    shell.change(|app| {
        app.set_folder_picker(Box::new(move || {
            inside.upgrade().expect("the window").tick();
            None
        }))
    });
    shell.window().invoke_export_all();
}

#[test]
fn a_callback_while_the_folder_dialog_is_open_is_ignored() {
    let (shell, _dir) = shell();
    let cards = card_titles(&shell);
    let card_id = shell.window().get_cards().row_data(0).expect("a card").id;
    let shell = Rc::new(shell);
    let inside = Rc::downgrade(&shell);
    shell.change(|app| {
        app.set_folder_picker(Box::new(move || {
            let shell = inside.upgrade().expect("the window");
            shell.window().invoke_select_notebook(1);
            shell.render();
            let at = shell.window().invoke_step_card(card_id.clone(), true);
            assert_eq!(at, shell.window().get_focused_card());
            let closed = shell
                .window()
                .window()
                .dispatch_event_with_result(WindowEvent::CloseRequested)
                .unwrap();
            assert_eq!(closed, WindowEventDispatchResult::Rejected);
            None
        }))
    });
    shell.window().invoke_export_all();
    assert!(notebook(&shell, "Entrada").unwrap().selected);
    assert_eq!(card_titles(&shell), cards);
    assert!(!shell.window().get_close_refused());
}

#[test]
fn the_chosen_theme_is_applied_and_remembered() {
    let (shell, _dir) = shell();
    let tokens = shell.window().global::<Tokens>();
    let light = tokens.get_surface();
    shell.window().invoke_choose_theme(2);
    assert_eq!(shell.window().get_theme(), 2);
    assert!(tokens.get_dark());
    assert_ne!(tokens.get_surface(), light);
    let mut stored = None;
    shell.change(|app| stored = app.store().setting("theme").unwrap());
    assert_eq!(stored.as_deref(), Some("dark"));
    shell.window().invoke_choose_theme(1);
    assert!(!tokens.get_dark());
}

#[test]
fn the_theme_menu_offers_the_three_themes() {
    let (shell, _dir) = shell();
    let at = centre(&element(&shell, strings::THEME));
    click(&shell, at, PointerEventButton::Left);
    for label in [
        strings::THEME_SYSTEM,
        strings::THEME_LIGHT,
        strings::THEME_DARK,
    ] {
        element(&shell, label);
    }
}
