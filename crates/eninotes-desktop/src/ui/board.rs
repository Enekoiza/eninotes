//! The cards of the current notebook, in a wrapped grid with drag and drop.

use eframe::egui::{
    self, Align2, Color32, DragAndDrop, EventFilter, FontId, Id, Key, LayerId, Modifiers, Order,
    Painter, Pos2, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo,
    style::ScrollAnimation, vec2,
};
use eninotes_core::note::Note;
use uuid::Uuid;

use crate::{
    app::App,
    drop_target::{drop_gap, edge_scroll_speed},
    strings,
};

const CARD_SIZE: Vec2 = vec2(200.0, 130.0);
const SPACING: f32 = 12.0;
const PADDING: f32 = 10.0;
const ROUNDING: f32 = 8.0;
const SMALL_TEXT: f32 = 11.0;

pub(super) const ARROWS: EventFilter = EventFilter {
    tab: false,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: false,
};

/// Something asked of a card, carried out once the grid is drawn.
enum Command {
    MoveTo(Uuid, Uuid),
    Pin(Uuid, bool),
    Duplicate(Uuid),
    Delete(Uuid),
    Step(Uuid, bool),
    Undo,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let count = app.board.notes().len();
    let dragged = DragAndDrop::payload::<Uuid>(ui.ctx()).map(|id| *id);
    let step = CARD_SIZE + Vec2::splat(SPACING);
    let columns = (((ui.available_width() + SPACING) / step.x) as usize).max(1);
    // One spare slot while dragging, for the hole.
    let rows = (count + usize::from(dragged.is_some())).div_ceil(columns);
    let size = vec2(ui.available_width(), rows as f32 * step.y);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let slot = |index: usize| {
        let cell = vec2((index % columns) as f32, (index / columns) as f32);
        Rect::from_min_size(area.min + cell * step, CARD_SIZE)
    };

    // The gap is measured against the resting grid, so it cannot oscillate
    // when the cards shift to open the hole.
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let view = ui.clip_rect();
    // The panel margin above and below the board still counts as the board,
    // so a drag pushed to the window edge keeps scrolling and can drop.
    let zone = Rect::from_x_y_ranges(view.x_range(), ui.ctx().content_rect().y_range());
    let gap = dragged.and(pointer).filter(|p| zone.contains(*p)).map(|p| {
        let p = Pos2::new(p.x, view.y_range().clamp(p.y));
        drop_gap(p, &(0..count).map(slot).collect::<Vec<_>>())
    });

    let mut clicked = None;
    let mut command = None;
    // Once a frame, and owned so the loop can still fill the excerpt cache.
    let others: Vec<(Uuid, String)> = app
        .notebooks
        .iter()
        .filter(|n| n.id != app.notebook)
        .map(|n| (n.id, n.name.clone()))
        .collect();
    for index in 0..count {
        let shifted = gap.is_some_and(|gap| index >= gap);
        let rect = slot(index + usize::from(shifted));
        let note = &app.board.notes()[index];
        let id = note.id;
        let response = ui.interact(rect, Id::unique(id), Sense::click_and_drag());
        let title = display_title(note);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
        if response.clicked() {
            clicked = Some(id);
            response.request_focus();
        }
        if response.has_focus() {
            // Keep the arrows for reordering instead of moving the focus.
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, ARROWS));
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                    command = Some(Command::Step(id, false));
                } else if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
                    command = Some(Command::Step(id, true));
                }
            });
        }
        if response.drag_started() {
            response.dnd_set_drag_payload(id);
        }
        let pinned = note.pinned;
        let from_mcp = note.from_mcp;
        super::context_menu(&response, |ui, focus| {
            let pin = if pinned { strings::UNPIN } else { strings::PIN };
            let first = ui.button(pin);
            if focus {
                first.request_focus();
            }
            if first.clicked() {
                command = Some(Command::Pin(id, !pinned));
            }
            if ui.button(strings::DUPLICATE).clicked() {
                command = Some(Command::Duplicate(id));
            }
            if ui.button(strings::DELETE).clicked() {
                command = Some(Command::Delete(id));
            }
            ui.add_enabled_ui(!others.is_empty(), |ui| {
                ui.menu_button(strings::MOVE_TO, |ui| {
                    for (notebook, name) in &others {
                        if ui.button(name).clicked() {
                            command = Some(Command::MoveTo(id, *notebook));
                        }
                    }
                });
            });
        });
        if ui.is_rect_visible(rect) {
            let selected = app.selected() == Some(id);
            let modified = strings::date_time(&note.updated_at, &app.time_zone);
            let (note, excerpt) = app.card(index);
            // The card with the keyboard focus is outlined like the open one.
            let outlined = selected || response.has_focus();
            let time = paint_card(ui, ui.painter(), rect, note, excerpt, &modified, outlined);
            let time = ui.interact(time, Id::unique((id, "modified")), Sense::hover());
            time.widget_info(|| WidgetInfo::labeled(Role::Label, true, modified.as_str()));
            if pinned {
                let centre = rect.right_top() + vec2(-PADDING, PADDING);
                ui.painter()
                    .circle_filled(centre, 4.0, ui.visuals().selection.stroke.color);
                let mark = Rect::from_center_size(centre, Vec2::splat(8.0));
                let mark = ui.interact(mark, Id::unique((id, "pinned")), Sense::hover());
                mark.widget_info(|| WidgetInfo::labeled(Role::Label, true, strings::PINNED));
            }
            if from_mcp {
                badge(ui, id, rect);
            }
            if dragged == Some(id) {
                let veil = ui.visuals().panel_fill.gamma_multiply(0.6);
                ui.painter().rect_filled(rect, ROUNDING, veil);
            }
        }
    }
    if let Some(id) = clicked {
        app.open(id);
    }
    // Ctrl+Z belongs to the text field while one has the focus.
    let typing = ui
        .memory(|m| m.focused())
        .is_some_and(|id| TextEdit::load_state(ui.ctx(), id).is_some());
    if !typing && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
        command = Some(Command::Undo);
    }
    if let Some(command) = command {
        match command {
            Command::MoveTo(note, notebook) => app.move_to_notebook(note, notebook),
            Command::Pin(note, pinned) => app.set_pinned(note, pinned),
            Command::Duplicate(note) => app.duplicate_note(note),
            Command::Delete(note) => app.delete_note(note),
            Command::Step(note, down) => app.step_note(note, down),
            Command::Undo => app.undo_move(),
        }
        // The grid just drawn is out of date.
        ui.ctx().request_repaint();
        return;
    }

    if let Some(gap) = gap {
        paint_hole(ui, slot(gap));
    }
    let Some(id) = dragged else {
        return;
    };
    if let Some(pointer) = pointer {
        paint_ghost(app, ui, id, pointer);
    }
    if ui.input(|i| i.pointer.any_released()) {
        DragAndDrop::take_payload::<Uuid>(ui.ctx());
        if let Some(gap) = gap {
            app.move_note(id, gap);
            ui.ctx().request_repaint();
        }
    } else if gap.is_some()
        && let Some(pointer) = pointer
    {
        // Scroll when the drag nears the top or bottom of the board,
        // at a speed independent of the frame rate.
        let speed = edge_scroll_speed(pointer.y, view.y_range());
        if speed != 0.0 {
            let dt = ui.input(|i| i.stable_dt).min(0.1);
            ui.scroll_with_delta_animation(vec2(0.0, speed * dt), ScrollAnimation::none());
            // Keep scrolling while the pointer is held still.
            ui.ctx().request_repaint();
        }
    }
}

/// Marks a card written with Claude (FR-NT-09), opposite the modification time.
fn badge(ui: &Ui, id: Uuid, card: Rect) {
    let text = ui.painter().text(
        card.right_bottom() - Vec2::splat(PADDING),
        Align2::RIGHT_BOTTOM,
        strings::FROM_CLAUDE_BADGE,
        FontId::proportional(SMALL_TEXT),
        ui.visuals().selection.stroke.color,
    );
    let mark = ui.interact(text, Id::unique((id, "from-mcp")), Sense::hover());
    mark.widget_info(|| WidgetInfo::labeled(Role::Label, true, strings::FROM_CLAUDE));
}

/// The dragged card, floating under the pointer above everything else.
fn paint_ghost(app: &mut App, ui: &Ui, id: Uuid, pointer: Pos2) {
    let Some(index) = app.board.notes().iter().position(|n| n.id == id) else {
        return;
    };
    let layer = LayerId::new(Order::Tooltip, Id::unique("drag-ghost"));
    let rect = Rect::from_center_size(pointer, CARD_SIZE);
    let updated_at = &app.board.notes()[index].updated_at;
    let modified = strings::date_time(updated_at, &app.time_zone);
    let (note, excerpt) = app.card(index);
    let painter = ui.ctx().layer_painter(layer);
    paint_card(ui, &painter, rect, note, excerpt, &modified, true);
}

fn display_title(note: &Note) -> &str {
    if note.title.is_empty() {
        strings::UNTITLED
    } else {
        &note.title
    }
}

/// Draws a card and returns where its modification time went.
fn paint_card(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    note: &Note,
    excerpt: &str,
    modified: &str,
    selected: bool,
) -> Rect {
    let visuals = ui.visuals();
    let stroke = if selected {
        Stroke::new(2.0, visuals.selection.stroke.color)
    } else {
        visuals.widgets.noninteractive.bg_stroke
    };
    painter.rect(
        rect,
        ROUNDING,
        visuals.faint_bg_color,
        stroke,
        StrokeKind::Inside,
    );

    let inner = rect.shrink(PADDING);
    let painter = painter.with_clip_rect(inner.intersect(painter.clip_rect()));
    let time = painter.text(
        inner.left_bottom(),
        Align2::LEFT_BOTTOM,
        modified,
        FontId::proportional(SMALL_TEXT),
        visuals.weak_text_color(),
    );
    let title = painter.text(
        inner.min,
        Align2::LEFT_TOP,
        display_title(note),
        FontId::proportional(16.0),
        visuals.strong_text_color(),
    );
    // The excerpt stops above the time.
    let body = Rect::from_min_max(
        title.left_bottom() + vec2(0.0, 6.0),
        egui::pos2(inner.right(), time.top() - 4.0),
    );
    let galley = painter.layout(
        excerpt.to_owned(),
        FontId::proportional(13.0),
        visuals.text_color(),
        inner.width(),
    );
    painter
        .with_clip_rect(body.intersect(painter.clip_rect()))
        .galley(body.min, galley, Color32::PLACEHOLDER);
    time
}

fn paint_hole(ui: &mut Ui, rect: Rect) {
    let response = ui.interact(rect, ui.scope_id().with("drop-hole"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, strings::DROP_HERE));
    let accent = ui.visuals().selection.stroke.color;
    ui.painter().rect(
        rect,
        ROUNDING,
        ui.visuals().selection.bg_fill.gamma_multiply(0.3),
        Stroke::new(2.0, accent),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        strings::DROP_HERE,
        FontId::proportional(14.0),
        accent,
    );
}
