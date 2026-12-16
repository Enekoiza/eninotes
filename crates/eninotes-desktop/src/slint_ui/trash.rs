//! What has been deleted, to restore or remove for good.

use std::rc::Rc;

use super::{MainWindow, TrashRow, View, rows_if_changed, sidebar::with_id};
use crate::{app::App, store::Trash, strings, ui::dialog::Dialog};

pub(super) fn render(window: &MainWindow, app: &App) {
    window.set_trash_open(app.trash.is_some());
    let rows = app
        .trash
        .as_ref()
        .map_or_else(Vec::new, |trash| rows(trash, app));
    if let Some(model) = rows_if_changed(window.get_trash_rows(), rows) {
        window.set_trash_rows(model);
    }
}

/// Notebooks first, then the notes deleted on their own.
fn rows(trash: &Trash, app: &App) -> Vec<TrashRow> {
    let notebooks = trash.notebooks.iter().map(|item| TrashRow {
        id: item.notebook.id.to_string().into(),
        notebook: true,
        title: strings::notebook_in_trash(&item.notebook.name, item.note_count).into(),
        date: strings::date_time(&item.deleted_at, &app.time_zone).into(),
        restore_label: strings::restore(&item.notebook.name).into(),
    });
    let notes = trash.notes.iter().map(|item| {
        let title = if item.note.title.is_empty() {
            strings::UNTITLED
        } else {
            &item.note.title
        };
        TrashRow {
            id: item.note.id.to_string().into(),
            notebook: false,
            title: title.into(),
            date: strings::date_time(&item.deleted_at, &app.time_zone).into(),
            restore_label: strings::restore(title).into(),
        }
    });
    notebooks.chain(notes).collect()
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_show_trash(move || this.change(App::show_trash));
    let this = view.clone();
    window.on_ask_empty_trash(move || this.change(|app| app.dialog = Some(Dialog::EmptyTrash)));
    let this = view.clone();
    window.on_restore_item(move |id, notebook| {
        let restore = if notebook {
            App::restore_notebook
        } else {
            App::restore_note
        };
        with_id(&this, &id, restore);
    });
}
