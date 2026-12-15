//! Export, import and the theme, and the messages they leave.

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{MainWindow, Tokens, View, sidebar::with_id};
use crate::{app::App, theme::Theme};

pub(super) fn theme_names() -> ModelRc<SharedString> {
    let names: Vec<SharedString> = Theme::ALL.iter().map(|t| t.label().into()).collect();
    ModelRc::new(VecModel::from(names))
}

pub(super) fn render(window: &MainWindow, app: &App) {
    let theme = Theme::ALL.iter().position(|t| *t == app.theme);
    let theme = theme.map_or(0, |i| i as i32);
    window.set_theme(theme);
    window.global::<Tokens>().set_theme(theme);
    window.set_notice(app.notice.as_deref().unwrap_or_default().into());
    window.set_error(app.error.as_deref().unwrap_or_default().into());
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_export_all(move || this.change(|app| app.export(None)));
    let this = view.clone();
    window.on_export_notebook(move |id| {
        with_id(&this, &id, |app, id| app.export(Some(id)));
    });
    let this = view.clone();
    window.on_import_notebook(move |id| with_id(&this, &id, App::import));
    let this = view.clone();
    window.on_choose_theme(move |index| {
        let chosen = usize::try_from(index).ok().and_then(|i| Theme::ALL.get(i));
        if let Some(theme) = chosen {
            this.change(|app| app.set_theme(*theme));
        }
    });
    let this = view.clone();
    window.on_dismiss_notice(move || this.change(|app| app.notice = None));
    let this = view.clone();
    window.on_dismiss_error(move || this.change(|app| app.error = None));
}
