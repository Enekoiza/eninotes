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

use eframe::egui::{CentralPanel, Id, Key, Modifiers, Panel, Popup, Response, ScrollArea, Ui};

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

/// The context menu of `response`, opened by a right click or, while it has
/// the focus, by the Menu key or Shift+F10 (NFR-12). `content` is told when to
/// give its first entry the focus.
fn context_menu(response: &Response, content: impl FnOnce(&mut Ui, bool)) {
    let ctx = &response.ctx;
    let id = Popup::default_response_id(response);
    let wants_focus = Id::unique("menu-wants-focus");
    let asked = response.has_focus()
        && ctx.input_mut(|i| {
            i.consume_key(Modifiers::SHIFT, Key::F10) || i.consume_key(Modifiers::NONE, Key::Menu)
        });
    if asked {
        Popup::open_id(ctx, id);
        ctx.data_mut(|data| data.insert_temp(wants_focus, Some(id)));
        ctx.request_repaint();
    }
    let mut popup = Popup::context_menu(response);
    // Opened by key there is no pointer to open at, so it hangs from the widget.
    if Popup::is_id_open(ctx, id) && Popup::position_of_id(ctx, id).is_none() {
        popup = popup.anchor(response);
    }
    popup.show(|ui| {
        let focus = !ui.is_sizing_pass()
            && ui.data(|data| data.get_temp::<Option<Id>>(wants_focus)) == Some(Some(id));
        if focus {
            ui.data_mut(|data| data.remove_temp::<Option<Id>>(wants_focus));
        }
        content(ui, focus);
    });
}
