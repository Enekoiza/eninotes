//! What the board asks of the app.

use std::rc::Rc;

use uuid::Uuid;

use super::{MainWindow, View, sidebar::with_id};
use crate::app::App;

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_pin_card(move |id, pinned| {
        with_id(&this, &id, |app, id| app.set_pinned(id, pinned));
    });
    let this = view.clone();
    window.on_duplicate_card(move |id| with_id(&this, &id, App::duplicate_note));
    let this = view.clone();
    window.on_delete_card(move |id| with_id(&this, &id, App::delete_note));
    let this = view.clone();
    window.on_undo_move(move || this.change(App::undo_move));
    let this = view.clone();
    window.on_step_card(move |id, down| {
        with_id(&this, &id, |app, id| app.step_note(id, down));
        let Ok(app) = this.app.try_borrow() else {
            return this.window.upgrade().map_or(0, |w| w.get_focused_card());
        };
        let index = app
            .board
            .notes()
            .iter()
            .position(|n| n.id.to_string() == *id);
        index.map_or(0, |i| i as i32)
    });
    let this = view.clone();
    window.on_reorder_card(move |id, gap| {
        let gap = usize::try_from(gap).unwrap_or(0);
        with_id(&this, &id, |app, id| app.move_note(id, gap));
    });
    let this = view.clone();
    window.on_move_card(move |id, notebook| {
        if let Ok(notebook) = Uuid::parse_str(&notebook) {
            with_id(&this, &id, |app, id| app.move_to_notebook(id, notebook));
        }
    });
}
