//! The sync bar at the foot of the window.

use std::rc::Rc;

use super::{MainWindow, SyncState, View};
use crate::{app::App, ui::dialog::Dialog};

pub(super) fn state(app: &App) -> SyncState {
    let Some(bar) = app.sync_bar() else {
        return SyncState::default();
    };
    SyncState {
        shown: true,
        signed_in: bar.signed_in,
        expired: bar.expired,
        problem: bar.problem,
        can_sync: bar.can_sync,
        text: bar.text.into(),
    }
}

pub(super) fn render(window: &MainWindow, app: &App) {
    window.set_sync(state(app));
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_sync_now(move || this.change(|app| app.sync_now()));
    let this = view.clone();
    window.on_sign_in(move || this.change(|app| app.dialog = Some(Dialog::sign_in())));
    let this = view.clone();
    window.on_sign_out(move || this.change(App::sign_out));
    let this = view.clone();
    window.on_show_devices(move || this.change(App::show_devices));
}
