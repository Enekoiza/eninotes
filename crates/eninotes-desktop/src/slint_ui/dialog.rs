//! The dialogs of the app that Slint draws so far: notebook names, deletion and
//! emptying the trash.

use std::rc::Rc;

use eninotes_core::notebook::{MAX_NAME_CHARS, validate_name};

use super::{MainWindow, View};
use crate::{strings, ui::dialog::Dialog};

pub(super) fn render(window: &MainWindow, dialog: Option<&Dialog>) {
    let (naming, message, accept, name, valid) = match dialog {
        Some(Dialog::Name { id, name, .. }) => (
            true,
            if id.is_some() {
                strings::RENAME.to_owned()
            } else {
                strings::NEW_NOTEBOOK.to_owned()
            },
            strings::SAVE,
            name.as_str(),
            validate_name(name).is_ok(),
        ),
        Some(Dialog::DeleteNotebook { name, .. }) => (
            false,
            strings::confirm_delete_notebook(name),
            strings::CONFIRM_DELETE,
            "",
            true,
        ),
        Some(Dialog::EmptyTrash) => (
            false,
            strings::CONFIRM_EMPTY_TRASH.to_owned(),
            strings::DELETE_FOR_GOOD,
            "",
            true,
        ),
        _ => {
            window.set_dialog_open(false);
            return;
        }
    };
    window.set_dialog_naming(naming);
    window.set_dialog_message(message.into());
    window.set_dialog_accept(accept.into());
    window.set_dialog_valid(valid);
    if window.get_dialog_name() != name {
        window.set_dialog_name(name.into());
    }
    window.set_dialog_open(true);
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_dialog_edited(move |text| {
        this.change(|app| {
            if let Some(Dialog::Name { name, .. }) = app.dialog.as_mut() {
                *name = text.chars().take(MAX_NAME_CHARS).collect();
            }
        });
    });
    let this = view.clone();
    window.on_dialog_accept_pressed(move || {
        this.change(|app| match app.dialog.take() {
            Some(Dialog::Name { id, name, focus }) => match (validate_name(&name), id) {
                (Ok(valid), Some(id)) => app.rename_notebook(id, valid),
                (Ok(valid), None) => app.create_notebook(valid),
                (Err(_), _) => app.dialog = Some(Dialog::Name { id, name, focus }),
            },
            Some(Dialog::DeleteNotebook { id, .. }) => app.delete_notebook(id),
            Some(Dialog::EmptyTrash) => app.empty_trash(),
            other => app.dialog = other,
        });
    });
    let this = view.clone();
    window.on_dialog_cancelled(move || this.change(|app| app.dialog = None));
}
