//! The questions of the app: a notebook's name, or something to confirm. The
//! sign-in and devices dialogs are in `account`.

use std::rc::Rc;

use eninotes_core::notebook::{MAX_NAME_CHARS, validate_name};

use slint::ComponentHandle;

use super::{MainWindow, View};
use crate::{
    strings,
    sync::McpRequest,
    ui::dialog::{self, Dialog},
};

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
        Some(Dialog::CloseUnsaved) => (
            false,
            strings::CLOSE_UNSAVED.to_owned(),
            strings::CLOSE_ANYWAY,
            "",
            true,
        ),
        Some(Dialog::DisableMcp) => (
            false,
            strings::MCP_CONFIRM_DISABLE.to_owned(),
            strings::MCP_DISABLE_CONFIRM,
            "",
            true,
        ),
        Some(Dialog::RevokeRemoteMcp) => (
            false,
            strings::MCP_CONFIRM_REMOTE_REVOKE.to_owned(),
            strings::MCP_REMOTE_REVOKE_CONFIRM,
            "",
            true,
        ),
        Some(Dialog::Devices(devices)) if devices.revoking.is_some() => (
            false,
            devices
                .revoking
                .as_ref()
                .map_or_else(String::new, |(_, name)| {
                    strings::confirm_revoke_device(name)
                }),
            strings::REVOKE_DEVICE_CONFIRM,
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
        let mut close = false;
        this.change(|app| match app.dialog.take() {
            Some(Dialog::Name { id, name, focus }) => match (validate_name(&name), id) {
                (Ok(valid), Some(id)) => app.rename_notebook(id, valid),
                (Ok(valid), None) => app.create_notebook(valid),
                (Err(_), _) => app.dialog = Some(Dialog::Name { id, name, focus }),
            },
            Some(Dialog::DeleteNotebook { id, .. }) => app.delete_notebook(id),
            Some(Dialog::EmptyTrash) => app.empty_trash(),
            Some(Dialog::CloseUnsaved) => {
                app.close_anyway = true;
                close = true;
            }
            Some(Dialog::SignIn(form)) if form.complete() && !form.waiting => {
                dialog::submit_sign_in(app, form);
            }
            Some(Dialog::Devices(devices)) => dialog::revoke_asked(app, devices),
            Some(Dialog::DisableMcp) => app.mcp_request(McpRequest::Revoke),
            Some(Dialog::RevokeRemoteMcp) => app.mcp_request(McpRequest::RevokeRemoteKey),
            other => app.dialog = other,
        });
        // Hiding the only window ends the event loop.
        if close && let Some(window) = this.window.upgrade() {
            let _ = window.hide();
        }
    });
    let this = view.clone();
    window.on_dialog_cancelled(move || {
        this.change(|app| match app.dialog.as_mut() {
            // Back to the list, not out of it.
            Some(Dialog::Devices(devices)) if devices.revoking.is_some() => devices.revoking = None,
            _ => app.dialog = None,
        });
    });
}
