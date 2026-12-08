//! The modal questions: notebook names and confirmations.

use eframe::egui::{Context, Id, Key, Modal, TextEdit, Ui, ViewportCommand};
use eninotes_core::notebook::{MAX_NAME_CHARS, Notebook, validate_name};
use eninotes_proto::DeviceInfo;
use jiff::{Timestamp, tz::TimeZone};
use uuid::Uuid;

use crate::{
    app::App,
    strings,
    sync::{DeviceRequest, McpError, McpRequest, SignIn, SignInError},
};

pub enum Dialog {
    /// Creates a notebook, or renames the one with the id.
    Name {
        id: Option<Uuid>,
        name: String,
        focus: bool,
    },
    DeleteNotebook {
        id: Uuid,
        name: String,
    },
    EmptyTrash,
    /// Asks before revoking the MCP key (FR-MCP-01).
    DisableMcp,
    /// Asks before revoking the key of the claude.ai connector.
    RevokeRemoteMcp,
    /// Asks before closing the window with text that could not be saved.
    CloseUnsaved,
    /// Signs this PC in to the sync server (FR-SY-01).
    SignIn(SignInForm),
    /// The devices of the account (FR-SY-07).
    Devices(Devices),
}

/// What is known of the devices, and the one about to be revoked.
#[derive(Default)]
pub struct Devices {
    list: Vec<DeviceInfo>,
    error: Option<String>,
    waiting: bool,
    revoking: Option<(String, String)>,
}

#[derive(Default)]
pub struct SignInForm {
    server_url: String,
    email: String,
    password: String,
    device_name: String,
    /// Why the last attempt failed.
    error: Option<String>,
    /// An attempt is going on in the background.
    waiting: bool,
    focus: bool,
}

impl SignInForm {
    fn complete(&self) -> bool {
        [
            &self.server_url,
            &self.email,
            &self.password,
            &self.device_name,
        ]
        .iter()
        .all(|field| !field.trim().is_empty())
    }
}

impl Dialog {
    pub fn new_notebook() -> Self {
        Self::Name {
            id: None,
            name: String::new(),
            focus: true,
        }
    }

    pub fn rename(notebook: &Notebook) -> Self {
        Self::Name {
            id: Some(notebook.id),
            name: notebook.name.clone(),
            focus: true,
        }
    }

    pub fn sign_in() -> Self {
        Self::SignIn(SignInForm {
            focus: true,
            ..SignInForm::default()
        })
    }

    /// The list, which has just been asked for.
    pub fn devices() -> Self {
        Self::Devices(Devices {
            waiting: true,
            ..Devices::default()
        })
    }

    pub fn delete_notebook(notebook: &Notebook) -> Self {
        Self::DeleteNotebook {
            id: notebook.id,
            name: notebook.name.clone(),
        }
    }
}

enum Answer {
    Waiting,
    Cancelled,
    Confirmed,
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut dialog) = app.dialog.take() else {
        return;
    };
    if let Dialog::SignIn(form) = &mut dialog
        && form.waiting
    {
        match app.poll_sign_in() {
            Some(Ok(())) => {
                // Signed in: the dialog is done.
                ctx.request_repaint();
                return;
            }
            Some(Err(error)) => {
                form.waiting = false;
                form.error = Some(sign_in_message(error));
            }
            None => {}
        }
    }
    if let Dialog::Devices(devices) = &mut dialog
        && devices.waiting
        && let Some(answer) = app.sync.as_mut().and_then(|sync| sync.poll_devices())
    {
        devices.waiting = false;
        match answer {
            Ok(list) => {
                devices.list = list;
                devices.error = None;
            }
            Err(error) => devices.error = Some(devices_message(error)),
        }
    }
    let waiting = matches!(&dialog, Dialog::SignIn(form) if form.waiting);
    let modal = Modal::new(Id::unique("dialog")).show(ctx, |ui| match &mut dialog {
        Dialog::Name { name, focus, .. } => name_field(ui, name, focus),
        Dialog::DeleteNotebook { name, .. } => {
            ui.label(strings::confirm_delete_notebook(name));
            buttons(ui, strings::CONFIRM_DELETE, true, true)
        }
        Dialog::EmptyTrash => {
            ui.label(strings::CONFIRM_EMPTY_TRASH);
            buttons(ui, strings::DELETE_FOR_GOOD, true, true)
        }
        Dialog::DisableMcp => {
            ui.label(strings::MCP_CONFIRM_DISABLE);
            buttons(ui, strings::MCP_DISABLE_CONFIRM, true, true)
        }
        Dialog::RevokeRemoteMcp => {
            ui.label(strings::MCP_CONFIRM_REMOTE_REVOKE);
            buttons(ui, strings::MCP_REMOTE_REVOKE_CONFIRM, true, true)
        }
        Dialog::CloseUnsaved => {
            ui.label(strings::CLOSE_UNSAVED);
            buttons(ui, strings::CLOSE_ANYWAY, true, true)
        }
        Dialog::SignIn(form) => sign_in_form(ui, form),
        Dialog::Devices(devices) => device_list(ui, devices, &app.time_zone),
    });
    let answer = if modal.should_close() && !waiting {
        Answer::Cancelled
    } else {
        modal.inner
    };
    if !matches!(answer, Answer::Waiting) {
        // What the answer changes is drawn on the next frame.
        ctx.request_repaint();
    }
    match answer {
        Answer::Waiting => app.dialog = Some(dialog),
        Answer::Cancelled => {}
        Answer::Confirmed => match dialog {
            Dialog::SignIn(mut form) => {
                let request = SignIn {
                    server_url: form.server_url.clone(),
                    email: form.email.clone(),
                    password: form.password.clone(),
                    device_name: form.device_name.clone(),
                };
                match app.sign_in(&request) {
                    Ok(()) => {
                        form.waiting = true;
                        form.error = None;
                    }
                    Err(error) => form.error = Some(sign_in_message(error)),
                }
                app.dialog = Some(Dialog::SignIn(form));
            }
            Dialog::Devices(mut devices) => {
                if let Some((id, _)) = devices.revoking.take() {
                    if let Some(sync) = app.sync.as_mut() {
                        sync.devices(DeviceRequest::Revoke(id));
                        devices.waiting = true;
                    }
                    app.dialog = Some(Dialog::Devices(devices));
                }
            }
            Dialog::Name { id: None, name, .. } => app.create_notebook(&name),
            Dialog::Name {
                id: Some(id), name, ..
            } => app.rename_notebook(id, &name),
            Dialog::DeleteNotebook { id, .. } => app.delete_notebook(id),
            Dialog::EmptyTrash => app.empty_trash(),
            Dialog::DisableMcp => app.mcp_request(McpRequest::Revoke),
            Dialog::RevokeRemoteMcp => app.mcp_request(McpRequest::RevokeRemoteKey),
            Dialog::CloseUnsaved => {
                app.close_anyway = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        },
    }
}

fn devices_message(error: McpError) -> String {
    match error {
        McpError::SignedOut => strings::DEVICES_SIGNED_OUT.to_owned(),
        McpError::Offline => strings::DEVICES_OFFLINE.to_owned(),
        McpError::Failed(failure) => strings::devices_failed(failure),
    }
}

/// `Confirmed` only revokes the device that was asked about.
fn device_list(ui: &mut Ui, devices: &mut Devices, zone: &TimeZone) -> Answer {
    if let Some((_, name)) = &devices.revoking {
        ui.label(strings::confirm_revoke_device(name));
        return match buttons(ui, strings::REVOKE_DEVICE_CONFIRM, true, true) {
            // Back to the list, not out of it.
            Answer::Cancelled => {
                devices.revoking = None;
                ui.ctx().request_repaint();
                Answer::Waiting
            }
            answer => answer,
        };
    }
    ui.heading(strings::DEVICES);
    if devices.waiting {
        ui.label(strings::DEVICES_LOADING);
    }
    if let Some(error) = &devices.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    for device in &devices.list {
        ui.horizontal(|ui| {
            let seen = Timestamp::from_second(device.last_seen_at)
                .map(|at| strings::date_time(&at.to_string(), zone))
                .unwrap_or_default();
            let mut line = format!("{} · {seen}", device.name);
            for (applies, mark) in [
                (device.current, strings::THIS_DEVICE),
                (device.revoked, strings::DEVICE_REVOKED),
            ] {
                if applies {
                    line.push_str(" · ");
                    line.push_str(mark);
                }
            }
            ui.label(line);
            if !device.current
                && !device.revoked
                && !devices.waiting
                && ui.button(strings::REVOKE_DEVICE).clicked()
            {
                devices.revoking = Some((device.id.clone(), device.name.clone()));
                ui.ctx().request_repaint();
            }
        });
    }
    if ui.button(strings::CLOSE).clicked() {
        Answer::Cancelled
    } else {
        Answer::Waiting
    }
}

fn sign_in_message(error: SignInError) -> String {
    match error {
        SignInError::Rejected => strings::SIGN_IN_REFUSED.to_owned(),
        SignInError::Offline => strings::SIGN_IN_OFFLINE.to_owned(),
        SignInError::InsecureUrl => strings::SIGN_IN_INSECURE.to_owned(),
        SignInError::Replaced => strings::SIGN_IN_REPLACED.to_owned(),
        SignInError::Failed(failure) => strings::sign_in_failed(failure),
    }
}

fn sign_in_form(ui: &mut Ui, form: &mut SignInForm) -> Answer {
    let focus = std::mem::take(&mut form.focus);
    let mut entered = false;
    for (label, value, secret) in [
        (strings::SERVER_URL, &mut form.server_url, false),
        (strings::EMAIL, &mut form.email, false),
        (strings::PASSWORD, &mut form.password, true),
        (strings::DEVICE_NAME, &mut form.device_name, false),
    ] {
        ui.label(label);
        let field = ui.add(
            TextEdit::singleline(value)
                .password(secret)
                .hint_text(label)
                .desired_width(f32::INFINITY),
        );
        ui.ctx()
            .accesskit_node_builder(field.id, |node| node.set_label(label));
        if focus && label == strings::SERVER_URL {
            field.request_focus();
        }
        entered |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    }
    if let Some(error) = &form.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    let complete = form.complete() && !form.waiting;
    let label = if form.waiting {
        strings::SIGNING_IN
    } else {
        strings::SIGN_IN_BUTTON
    };
    match buttons(ui, label, complete, !form.waiting) {
        Answer::Waiting if entered && complete => Answer::Confirmed,
        answer => answer,
    }
}

fn name_field(ui: &mut Ui, name: &mut String, focus: &mut bool) -> Answer {
    let field = ui.add(
        TextEdit::singleline(name)
            .char_limit(MAX_NAME_CHARS)
            .hint_text(strings::NOTEBOOK_NAME),
    );
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(strings::NOTEBOOK_NAME));
    if std::mem::take(focus) {
        field.request_focus();
    }
    let valid = validate_name(name).is_ok();
    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    match buttons(ui, strings::SAVE, valid, true) {
        Answer::Waiting if entered && valid => Answer::Confirmed,
        answer => answer,
    }
}

fn buttons(ui: &mut Ui, confirm: &str, enabled: bool, cancellable: bool) -> Answer {
    ui.horizontal(|ui| {
        if ui
            .add_enabled(enabled, eframe::egui::Button::new(confirm))
            .clicked()
        {
            Answer::Confirmed
        } else if ui
            .add_enabled(cancellable, eframe::egui::Button::new(strings::CANCEL))
            .clicked()
        {
            Answer::Cancelled
        } else {
            Answer::Waiting
        }
    })
    .inner
}
