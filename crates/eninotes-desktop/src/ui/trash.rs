//! What has been deleted, to restore or remove for good.

use eframe::egui::{ScrollArea, Ui};

use super::dialog::Dialog;
use crate::{app::App, strings};

enum Action {
    RestoreNote(uuid::Uuid),
    RestoreNotebook(uuid::Uuid),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(trash) = &app.trash else {
        return;
    };
    let empty = trash.notebooks.is_empty() && trash.notes.is_empty();
    ui.heading(strings::TRASH);
    ui.label(strings::TRASH_HINT);
    if empty {
        ui.separator();
        ui.label(strings::TRASH_EMPTY);
        return;
    }
    let mut action = None;
    let mut ask_to_empty = false;
    if ui.button(strings::EMPTY_TRASH).clicked() {
        ask_to_empty = true;
    }
    ui.separator();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for item in &trash.notebooks {
            let name = &item.notebook.name;
            ui.horizontal(|ui| {
                if restore_button(ui, name) {
                    action = Some(Action::RestoreNotebook(item.notebook.id));
                }
                ui.label(strings::notebook_in_trash(name, item.note_count));
                ui.weak(strings::date_time(&item.deleted_at, &app.time_zone));
            });
        }
        for item in &trash.notes {
            let title = if item.note.title.is_empty() {
                strings::UNTITLED
            } else {
                &item.note.title
            };
            ui.horizontal(|ui| {
                if restore_button(ui, title) {
                    action = Some(Action::RestoreNote(item.note.id));
                }
                ui.label(title);
                ui.weak(strings::date_time(&item.deleted_at, &app.time_zone));
            });
        }
    });
    if ask_to_empty {
        app.dialog = Some(Dialog::EmptyTrash);
    }
    match action {
        Some(Action::RestoreNote(id)) => app.restore_note(id),
        Some(Action::RestoreNotebook(id)) => app.restore_notebook(id),
        None => return,
    }
    ui.ctx().request_repaint();
}

/// A short button whose accessible name says what it restores.
fn restore_button(ui: &mut Ui, name: &str) -> bool {
    let response = ui.button(strings::RESTORE);
    let label = strings::restore(name);
    ui.ctx()
        .accesskit_node_builder(response.id, |n| n.set_label(label));
    response.clicked()
}
