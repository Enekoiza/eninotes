//! The window layout; one module per area.

mod board;
pub mod capture;
pub mod dialog;
pub mod editor;
mod mcp;
mod search;
pub mod settings;
mod sidebar;
mod sync;
mod trash;
mod update;

use eframe::egui::{CentralPanel, Panel, ScrollArea, Ui};

use crate::{app::App, strings};

pub fn show(app: &mut App, ui: &mut Ui) {
    if let Some(error) = app.error.clone() {
        Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, error);
                if ui.button(strings::DISMISS).clicked() {
                    app.error = None;
                }
            });
        });
    }
    sync::status_bar(app, ui);
    update::status_bar(app, ui);
    if let Some(notice) = app.notice.clone() {
        Panel::bottom("notice").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(notice);
                if ui.button(strings::DISMISS).clicked() {
                    app.notice = None;
                }
            });
        });
    }
    Panel::left("sidebar").default_size(220.0).show(ui, |ui| {
        ui.take_available_width();
        sidebar::show(app, ui);
    });
    editor::autosave(app, ui.ctx());
    Panel::right("note").default_size(420.0).show(ui, |ui| {
        // Panels shrink to their content unless it claims the width.
        ui.take_available_width();
        editor::show(app, ui);
    });
    CentralPanel::default().show(ui, |ui| {
        if !app.query.is_empty() {
            search::show(app, ui);
            return;
        }
        if app.mcp.is_some() {
            mcp::show(app, ui);
            return;
        }
        if app.trash.is_some() {
            trash::show(app, ui);
            return;
        }
        if ui.button(strings::NEW_NOTE).clicked() {
            app.new_note();
        }
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| board::show(app, ui));
    });
    dialog::show(app, ui.ctx());
    capture::poll(app, ui.ctx());
    capture::show(app, ui.ctx());
}
