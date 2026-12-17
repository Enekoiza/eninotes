//! The sync state in the status bar (FR-SY-04) and its buttons.

use eframe::egui::{Button, Panel, Ui};

use super::dialog::Dialog;
use crate::{app::App, strings};

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    let Some(bar) = app.sync_bar() else {
        return;
    };
    Panel::bottom("sync").show(ui, |ui| {
        ui.horizontal(|ui| {
            if !bar.signed_in {
                if ui.button(strings::SIGN_IN).clicked() {
                    app.dialog = Some(Dialog::sign_in());
                }
                return;
            }
            if bar.problem {
                ui.colored_label(ui.visuals().error_fg_color, bar.text);
            } else {
                ui.label(bar.text);
            }
            if ui
                .add_enabled(bar.can_sync, Button::new(strings::SYNC_NOW))
                .clicked()
            {
                app.sync_now();
            }
            if bar.expired && ui.button(strings::SIGN_IN).clicked() {
                app.dialog = Some(Dialog::sign_in());
            }
            if !bar.expired && ui.button(strings::DEVICES).clicked() {
                app.show_devices();
            }
            if ui.button(strings::SIGN_OUT).clicked() {
                app.sign_out();
            }
        });
    });
}
