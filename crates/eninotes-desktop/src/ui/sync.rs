//! The sync state in the status bar (FR-SY-04) and its buttons.

use eframe::egui::{Panel, Ui};
use eninotes_sync::Status;

use super::dialog::Dialog;
use crate::{app::App, strings};

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    let Some((status, signed_in)) = app.sync_status() else {
        return;
    };
    Panel::bottom("sync").show(ui, |ui| {
        ui.horizontal(|ui| {
            if !signed_in {
                if ui.button(strings::SIGN_IN).clicked() {
                    app.dialog = Some(Dialog::sign_in());
                }
                return;
            }
            let text = match &status {
                Status::Synced => strings::SYNC_SYNCED.to_owned(),
                Status::Syncing => match app.sync.as_ref().and_then(|sync| sync.downloading()) {
                    Some(received) => strings::downloading(received),
                    None => strings::SYNC_SYNCING.to_owned(),
                },
                Status::Offline => strings::SYNC_OFFLINE.to_owned(),
                Status::SignedOut => strings::SYNC_SIGNED_OUT.to_owned(),
                Status::Error(failure) => strings::sync_error(*failure),
            };
            if matches!(status, Status::Error(_) | Status::SignedOut) {
                ui.colored_label(ui.visuals().error_fg_color, text);
            } else {
                ui.label(text);
            }
            let can_sync = !matches!(status, Status::Syncing | Status::SignedOut);
            if ui
                .add_enabled(can_sync, eframe::egui::Button::new(strings::SYNC_NOW))
                .clicked()
            {
                app.sync_now();
            }
            if status == Status::SignedOut && ui.button(strings::SIGN_IN).clicked() {
                app.dialog = Some(Dialog::sign_in());
            }
            if status != Status::SignedOut && ui.button(strings::DEVICES).clicked() {
                app.show_devices();
            }
            if ui.button(strings::SIGN_OUT).clicked() {
                app.sign_out();
            }
        });
    });
}
