//! The sign-in and devices dialogs.

use std::rc::Rc;

use jiff::tz::TimeZone;

use super::{DeviceRow, DevicesState, MainWindow, SignInState, View, rows_if_changed};
use crate::ui::dialog::{Dialog, device_line, revocable};

pub(super) fn render(window: &MainWindow, dialog: Option<&Dialog>, zone: &TimeZone) {
    render_devices(window, dialog, zone);
    let Some(Dialog::SignIn(form)) = dialog else {
        window.set_signin(SignInState::default());
        // Nothing typed is kept once the dialog is gone, least of all the password.
        for set in FIELDS {
            set(window, Default::default());
        }
        return;
    };
    let typed = [
        (window.get_signin_url(), &form.server_url),
        (window.get_signin_email(), &form.email),
        (window.get_signin_password(), &form.password),
        (window.get_signin_device(), &form.device_name),
    ];
    for ((shown, value), set) in typed.into_iter().zip(FIELDS) {
        if shown != value.as_str() {
            set(window, value.into());
        }
    }
    window.set_signin(SignInState {
        open: true,
        waiting: form.waiting,
        complete: form.complete(),
        error: form.error.as_deref().unwrap_or_default().into(),
    });
}

/// The list, unless a revocation is being asked about, which `dialog` draws.
fn render_devices(window: &MainWindow, dialog: Option<&Dialog>, zone: &TimeZone) {
    let shown = match dialog {
        Some(Dialog::Devices(devices)) if devices.revoking.is_none() => Some(devices),
        _ => None,
    };
    let mut stops = 0;
    let rows: Vec<DeviceRow> = shown
        .map(|devices| devices.list.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|device| {
            let stop = if revocable(device) {
                stops += 1;
                stops - 1
            } else {
                -1
            };
            DeviceRow {
                line: device_line(device, zone).into(),
                stop,
            }
        })
        .collect();
    if let Some(model) = rows_if_changed(window.get_device_rows(), rows) {
        window.set_device_rows(model);
    }
    window.set_devices(
        shown.map_or_else(DevicesState::default, |devices| DevicesState {
            open: true,
            loading: devices.waiting,
            error: devices.error.as_deref().unwrap_or_default().into(),
            revocable: stops,
        }),
    );
}

/// The setters of the four fields, in the order the window numbers them.
const FIELDS: [fn(&MainWindow, slint::SharedString); 4] = [
    MainWindow::set_signin_url,
    MainWindow::set_signin_email,
    MainWindow::set_signin_password,
    MainWindow::set_signin_device,
];

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_revoke_device(move |index| {
        this.change(|app| {
            if let Some(Dialog::Devices(devices)) = app.dialog.as_mut()
                && let Some(device) = usize::try_from(index)
                    .ok()
                    .and_then(|index| devices.list.get(index))
            {
                devices.revoking = Some((device.id.clone(), device.name.clone()));
            }
        });
    });
    let this = view.clone();
    window.on_signin_edited(move |field, text| {
        this.change(|app| {
            if let Some(Dialog::SignIn(form)) = app.dialog.as_mut() {
                let value = match field {
                    0 => &mut form.server_url,
                    1 => &mut form.email,
                    2 => &mut form.password,
                    _ => &mut form.device_name,
                };
                *value = text.into();
            }
        });
    });
}
