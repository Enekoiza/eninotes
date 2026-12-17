//! The modal questions: notebook names and confirmations.

use eninotes_core::notebook::Notebook;
use eninotes_proto::DeviceInfo;
use jiff::{Timestamp, tz::TimeZone};
use uuid::Uuid;

use crate::{
    app::App,
    strings,
    sync::{DeviceRequest, McpError, SignIn, SignInError},
};

pub enum Dialog {
    /// Creates a notebook, or renames the one with the id.
    Name {
        id: Option<Uuid>,
        name: String,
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
    pub(crate) list: Vec<DeviceInfo>,
    pub(crate) error: Option<String>,
    pub(crate) waiting: bool,
    pub(crate) revoking: Option<(String, String)>,
}

#[derive(Default)]
pub struct SignInForm {
    pub(crate) server_url: String,
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) device_name: String,
    /// Why the last attempt failed.
    pub(crate) error: Option<String>,
    /// An attempt is going on in the background.
    pub(crate) waiting: bool,
}

impl SignInForm {
    pub(crate) fn complete(&self) -> bool {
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
        }
    }

    pub fn rename(notebook: &Notebook) -> Self {
        Self::Name {
            id: Some(notebook.id),
            name: notebook.name.clone(),
        }
    }

    pub fn sign_in() -> Self {
        Self::SignIn(SignInForm::default())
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

/// Takes in what the sync answered to the open dialog, if anything.
pub(crate) fn poll(app: &mut App) {
    match app.dialog.as_ref() {
        Some(Dialog::SignIn(form)) if form.waiting => {
            let Some(outcome) = app.poll_sign_in() else {
                return;
            };
            match (outcome, app.dialog.as_mut()) {
                (Err(error), Some(Dialog::SignIn(form))) => {
                    form.waiting = false;
                    form.error = Some(sign_in_message(error));
                }
                // Signed in: the dialog is done.
                _ => app.dialog = None,
            }
        }
        Some(Dialog::Devices(devices)) if devices.waiting => {
            let Some(answer) = app.sync.as_mut().and_then(|sync| sync.poll_devices()) else {
                return;
            };
            if let Some(Dialog::Devices(devices)) = app.dialog.as_mut() {
                devices.waiting = false;
                match answer {
                    Ok(list) => {
                        devices.list = list;
                        devices.error = None;
                    }
                    Err(error) => devices.error = Some(devices_message(error)),
                }
            }
        }
        _ => return,
    }
    app.changed();
}

/// Sends what the form holds; the dialog stays until there is an answer.
pub(crate) fn submit_sign_in(app: &mut App, mut form: SignInForm) {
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

/// Revokes the device that was asked about, and goes back to the list.
pub(crate) fn revoke_asked(app: &mut App, mut devices: Devices) {
    if let Some((id, _)) = devices.revoking.take() {
        if let Some(sync) = app.sync.as_mut() {
            sync.devices(DeviceRequest::Revoke(id));
            devices.waiting = true;
        }
        app.dialog = Some(Dialog::Devices(devices));
    }
}

/// A device in one line: its name, when it was last seen and what it is.
pub(crate) fn device_line(device: &DeviceInfo, zone: &TimeZone) -> String {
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
    line
}

/// Whether it can be revoked from here.
pub(crate) fn revocable(device: &DeviceInfo) -> bool {
    !device.current && !device.revoked
}

fn devices_message(error: McpError) -> String {
    match error {
        McpError::SignedOut => strings::DEVICES_SIGNED_OUT.to_owned(),
        McpError::Offline => strings::DEVICES_OFFLINE.to_owned(),
        McpError::Failed(failure) => strings::devices_failed(failure),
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
