//! The offer of a new version in the status bar (NFR-16).

use eframe::egui::{Panel, Ui};

use crate::{app::App, strings, update::UpdateState};

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    let Some(state) = app.update_state() else {
        return;
    };
    if state == UpdateState::Idle {
        return;
    }
    Panel::bottom("update").show(ui, |ui| {
        ui.horizontal(|ui| match state {
            UpdateState::Idle => {}
            UpdateState::Available { version } => {
                ui.label(strings::update_available(&version));
                if ui.button(strings::UPDATE_INSTALL).clicked() {
                    app.install_update();
                }
            }
            UpdateState::Installing | UpdateState::ReadyToInstall => {
                ui.label(strings::UPDATE_INSTALLING);
            }
            UpdateState::Failed => {
                ui.colored_label(ui.visuals().error_fg_color, strings::UPDATE_FAILED);
                if ui.button(strings::UPDATE_RETRY).clicked() {
                    app.install_update();
                }
            }
        });
    });
}
