//! The notebooks: choose, create, edit, reorder and drop notes onto them.

use eframe::egui::{
    Align2, Color32, DragAndDrop, FontId, Id, Key, Modifiers, Panel, Rect, Response, Role,
    ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use eninotes_core::notebook::Notebook;
use uuid::Uuid;

use super::{board::ARROWS, dialog::Dialog};
use crate::{app::App, strings};

const ROW_HEIGHT: f32 = 28.0;
const DOT_RADIUS: f32 = 5.0;

/// What is dragged when a notebook is being reordered; notes drag a bare id.
struct DraggedNotebook(Uuid);

enum Action {
    Select(Uuid),
    Open(Dialog),
    Colour(Uuid, Option<&'static str>),
    MoveNote(Uuid, Uuid),
    MoveNotebook(Uuid, usize),
    Export(Uuid),
    Import(Uuid),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    search_box(app, ui);
    Panel::bottom("sidebar_actions").show(ui, |ui| {
        super::settings::theme_menu(app, ui);
        if ui.button(strings::EXPORT_ALL).clicked() {
            app.export(None);
            ui.ctx().request_repaint();
        }
        if app.mcp_setup.is_some()
            && ui
                .selectable_label(app.mcp.is_some(), strings::MCP)
                .clicked()
        {
            app.show_mcp();
        }
        if ui
            .selectable_label(app.trash.is_some(), strings::TRASH)
            .clicked()
        {
            app.show_trash();
        }
    });
    if ui.button(strings::NEW_NOTEBOOK).clicked() {
        app.dialog = Some(Dialog::new_notebook());
    }
    ui.separator();
    ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| list(app, ui));
}

fn search_box(app: &mut App, ui: &mut Ui) {
    let field = ui.add(
        TextEdit::singleline(&mut app.query)
            .id_salt("search")
            .hint_text(strings::SEARCH)
            .desired_width(f32::INFINITY),
    );
    ui.ctx()
        .accesskit_node_builder(field.id, |n| n.set_label(strings::SEARCH));
    let mut changed = field.changed();
    if !app.query.is_empty() {
        changed |= ui
            .checkbox(&mut app.only_current, strings::ONLY_THIS_NOTEBOOK)
            .changed();
    }
    if changed {
        app.search_changed();
    }
}

fn list(app: &mut App, ui: &mut Ui) {
    let mut action = None;
    let mut rows = Vec::new();
    for notebook in &app.notebooks {
        let count = app.counts.get(&notebook.id).copied().unwrap_or(0);
        let response = row(ui, notebook, count, notebook.id == app.notebook);
        rows.push(response.rect);
        if response.clicked() {
            action = Some(Action::Select(notebook.id));
        }
        if response.drag_started() {
            DragAndDrop::set_payload(ui.ctx(), DraggedNotebook(notebook.id));
        }
        // A card released here moves to this notebook (FR-NT-06).
        if response.dnd_hover_payload::<Uuid>().is_some() {
            let stroke = Stroke::new(2.0, ui.visuals().selection.stroke.color);
            ui.painter()
                .rect_stroke(response.rect, 4.0, stroke, eframe::egui::StrokeKind::Inside);
        }
        // Taking a payload of the wrong type would discard it, so check first.
        if DragAndDrop::has_payload_of_type::<Uuid>(ui.ctx())
            && let Some(note) = response.dnd_release_payload::<Uuid>()
        {
            action = Some(Action::MoveNote(*note, notebook.id));
        }
        if response.has_focus() {
            // Keep the arrows for reordering instead of moving the focus.
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, ARROWS));
            let index = rows.len() - 1;
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                    let gap = index.saturating_sub(1);
                    action = Some(Action::MoveNotebook(notebook.id, gap));
                } else if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
                    // Gaps are counted with the notebook still in place.
                    action = Some(Action::MoveNotebook(notebook.id, index + 2));
                }
            });
        }
        super::context_menu(&response, |ui, focus| {
            let rename = ui.button(strings::RENAME);
            if focus {
                rename.request_focus();
            }
            if rename.clicked() {
                action = Some(Action::Open(Dialog::rename(notebook)));
            }
            ui.menu_button(strings::COLOUR, |ui| {
                if ui.button(strings::NO_COLOUR).clicked() {
                    action = Some(Action::Colour(notebook.id, None));
                }
                for (name, hex) in strings::COLOURS {
                    if ui.button(name).clicked() {
                        action = Some(Action::Colour(notebook.id, Some(hex)));
                    }
                }
            });
            if ui.button(strings::EXPORT).clicked() {
                action = Some(Action::Export(notebook.id));
            }
            if ui.button(strings::IMPORT).clicked() {
                action = Some(Action::Import(notebook.id));
            }
            if !notebook.is_default && ui.button(strings::DELETE).clicked() {
                action = Some(Action::Open(Dialog::delete_notebook(notebook)));
            }
        });
    }
    action = reorder(ui, &rows).or(action);

    match action {
        Some(Action::Select(id)) => app.select_notebook(id),
        Some(Action::Open(dialog)) => app.dialog = Some(dialog),
        Some(Action::Colour(id, colour)) => app.set_notebook_colour(id, colour),
        Some(Action::MoveNote(note, notebook)) => app.move_to_notebook(note, notebook),
        Some(Action::MoveNotebook(id, gap)) => app.move_notebook(id, gap),
        Some(Action::Export(id)) => app.export(Some(id)),
        Some(Action::Import(id)) => app.import(id),
        None => {}
    }
}

/// Shows where a dragged notebook would land, and reports the drop.
fn reorder(ui: &Ui, rows: &[Rect]) -> Option<Action> {
    let dragged = DragAndDrop::payload::<DraggedNotebook>(ui.ctx())?;
    let pointer = ui.input(|i| i.pointer.interact_pos())?;
    let inside = ui.clip_rect().contains(pointer);
    let gap = rows.iter().filter(|r| r.center().y < pointer.y).count();
    if inside {
        let y = match rows.get(gap) {
            Some(row) => row.top(),
            None => rows.last()?.bottom(),
        };
        let stroke = Stroke::new(2.0, ui.visuals().selection.stroke.color);
        ui.painter().hline(ui.clip_rect().x_range(), y, stroke);
    }
    if !ui.input(|i| i.pointer.any_released()) {
        return None;
    }
    DragAndDrop::take_payload::<DraggedNotebook>(ui.ctx());
    inside.then_some(Action::MoveNotebook(dragged.0, gap))
}

fn row(ui: &mut Ui, notebook: &Notebook, count: usize, selected: bool) -> Response {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(
        rect,
        Id::unique(("notebook", notebook.id)),
        Sense::click_and_drag(),
    );
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &notebook.name));

    let visuals = ui.visuals();
    if selected {
        ui.painter()
            .rect_filled(rect, 4.0, visuals.selection.bg_fill);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if response.has_focus() {
        let stroke = Stroke::new(2.0, visuals.selection.stroke.color);
        ui.painter()
            .rect_stroke(rect, 4.0, stroke, eframe::egui::StrokeKind::Inside);
    }
    let dot = pos2(rect.left() + 10.0, rect.center().y);
    match notebook
        .color
        .as_deref()
        .and_then(|c| Color32::from_hex(c).ok())
    {
        Some(colour) => {
            ui.painter().circle_filled(dot, DOT_RADIUS, colour);
        }
        None => {
            let stroke = Stroke::new(1.0, visuals.weak_text_color());
            ui.painter().circle_stroke(dot, DOT_RADIUS, stroke);
        }
    }
    let number = ui.painter().text(
        pos2(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        strings::number(count),
        FontId::proportional(12.0),
        visuals.weak_text_color(),
    );
    let name_area = Rect::from_min_max(
        pos2(rect.left() + 22.0, rect.top()),
        pos2(number.left() - 6.0, rect.bottom()),
    );
    ui.painter().with_clip_rect(name_area).text(
        name_area.left_center(),
        Align2::LEFT_CENTER,
        &notebook.name,
        FontId::proportional(14.0),
        visuals.text_color(),
    );
    let number = ui.interact(number, Id::unique(("count", notebook.id)), Sense::hover());
    number.widget_info(|| WidgetInfo::labeled(Role::Label, true, strings::note_count(count)));
    response
}
