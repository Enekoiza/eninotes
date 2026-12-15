//! What the sidebar asks of the app.

use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};
use uuid::Uuid;

use super::{MainWindow, View};
use crate::{app::App, strings, ui::dialog::Dialog};

pub(super) fn colour_names() -> ModelRc<SharedString> {
    let names: Vec<SharedString> = strings::COLOURS
        .iter()
        .map(|(name, _)| (*name).into())
        .collect();
    ModelRc::new(VecModel::from(names))
}

/// Runs `action` with the id a row of a model carries.
pub(super) fn with_id(view: &View, id: &str, action: impl FnOnce(&mut App, Uuid)) {
    if let Ok(id) = Uuid::parse_str(id) {
        view.change(|app| action(app, id));
    }
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_new_notebook(move || {
        this.change(|app| app.dialog = Some(Dialog::new_notebook()));
    });
    let this = view.clone();
    window.on_rename_notebook(move |id| {
        with_id(&this, &id, |app, id| {
            if let Some(notebook) = app.notebooks.iter().find(|n| n.id == id) {
                app.dialog = Some(Dialog::rename(notebook));
            }
        });
    });
    let this = view.clone();
    window.on_delete_notebook(move |id| {
        with_id(&this, &id, |app, id| {
            if let Some(notebook) = app.notebooks.iter().find(|n| n.id == id && !n.is_default) {
                app.dialog = Some(Dialog::delete_notebook(notebook));
            }
        });
    });
    let this = view.clone();
    window.on_step_notebook(move |id, down| {
        with_id(&this, &id, |app, id| {
            if let Some(index) = app.notebooks.iter().position(|n| n.id == id) {
                // Gaps are counted with the notebook still in place.
                let gap = if down {
                    index + 2
                } else {
                    index.saturating_sub(1)
                };
                app.move_notebook(id, gap);
            }
        });
        let Ok(app) = this.app.try_borrow() else {
            return this
                .window
                .upgrade()
                .map_or(0, |w| w.get_focused_notebook());
        };
        let index = app.notebooks.iter().position(|n| n.id.to_string() == *id);
        index.map_or(0, |i| i as i32)
    });
    let this = view.clone();
    window.on_reorder_notebook(move |id, gap| {
        let gap = usize::try_from(gap).unwrap_or(0);
        with_id(&this, &id, |app, id| app.move_notebook(id, gap));
    });
    let this = view.clone();
    window.on_colour_notebook(move |id, colour| {
        let hex = usize::try_from(colour)
            .ok()
            .and_then(|i| strings::COLOURS.get(i))
            .map(|(_, hex)| *hex);
        with_id(&this, &id, |app, id| app.set_notebook_colour(id, hex));
    });
}
