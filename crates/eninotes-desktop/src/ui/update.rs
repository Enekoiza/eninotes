//! The offer of a new version in the status bar (NFR-16).

use eframe::egui::{Panel, Ui};

use crate::app::App;

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    let Some(bar) = app.update_bar() else {
        return;
    };
    Panel::bottom("update").show(ui, |ui| {
        ui.horizontal(|ui| {
            if bar.problem {
                ui.colored_label(ui.visuals().error_fg_color, bar.text);
            } else {
                ui.label(bar.text);
            }
            if let Some(action) = bar.action
                && ui.button(action).clicked()
            {
                app.install_update();
            }
        });
    });
}
