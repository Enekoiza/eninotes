use eframe::egui::{ScrollArea, Ui};
use egui_commonmark::CommonMarkViewer;

use crate::{app::App, strings};

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(note) = app
        .selected
        .and_then(|id| app.board.notes().iter().find(|n| n.id == id))
    else {
        ui.label(strings::SELECT_A_NOTE);
        return;
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        CommonMarkViewer::new().show(ui, &mut app.markdown, &note.body);
    });
}
