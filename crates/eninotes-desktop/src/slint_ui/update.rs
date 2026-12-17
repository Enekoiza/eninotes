//! The offer of a new version at the foot of the window.

use std::rc::Rc;

use super::{MainWindow, UpdateNotice, View};
use crate::app::App;

pub(super) fn state(app: &App) -> UpdateNotice {
    app.update_bar()
        .map_or_else(UpdateNotice::default, |bar| UpdateNotice {
            shown: true,
            problem: bar.problem,
            text: bar.text.into(),
            action: bar.action.unwrap_or_default().into(),
        })
}

pub(super) fn render(window: &MainWindow, app: &App) {
    window.set_update(state(app));
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_install_update(move || this.change(App::install_update));
}
