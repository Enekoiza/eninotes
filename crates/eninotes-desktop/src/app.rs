//! The M0 board: a wrapped grid of cards and a Markdown preview.

use eframe::egui::{
    self, Align2, CentralPanel, Color32, DragAndDrop, FontId, Id, LayerId, Order, Painter, Panel,
    Pos2, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    style::ScrollAnimation, vec2,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use eninotes_core::{board::Board, note::Note};
use uuid::Uuid;

use crate::{
    drop_target::{drop_gap, edge_scroll_speed},
    strings,
};

const CARD_SIZE: Vec2 = vec2(200.0, 120.0);
const SPACING: f32 = 12.0;
const PADDING: f32 = 10.0;
const ROUNDING: f32 = 8.0;

pub struct App {
    board: Board,
    selected: Option<Uuid>,
    markdown: CommonMarkCache,
}

impl App {
    pub fn new(board: Board) -> Self {
        Self {
            board,
            selected: None,
            markdown: CommonMarkCache::default(),
        }
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn show(&mut self, ui: &mut Ui) {
        Panel::right("preview").default_size(420.0).show(ui, |ui| {
            // Panels shrink to their content unless it claims the width.
            ui.take_available_width();
            self.preview(ui);
        });
        CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| self.grid(ui));
        });
    }

    fn preview(&mut self, ui: &mut Ui) {
        let cards = self.board.notes();
        let Some(card) = cards.iter().find(|c| Some(c.id) == self.selected) else {
            ui.label(strings::SELECT_A_NOTE);
            return;
        };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            CommonMarkViewer::new().show(ui, &mut self.markdown, &card.body);
        });
    }

    fn grid(&mut self, ui: &mut Ui) {
        let count = self.board.notes().len();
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

        for (index, card) in self.board.notes().iter().enumerate() {
            let shifted = gap.is_some_and(|gap| index >= gap);
            let rect = slot(index + usize::from(shifted));
            let response = ui.interact(rect, Id::unique(card.id), Sense::click_and_drag());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, card.title.as_str()));
            if response.clicked() {
                self.selected = Some(card.id);
            }
            if response.drag_started() {
                response.dnd_set_drag_payload(card.id);
            }
            if ui.is_rect_visible(rect) {
                let selected = self.selected == Some(card.id);
                paint_card(ui, ui.painter(), rect, card, selected);
                if dragged == Some(card.id) {
                    let veil = ui.visuals().panel_fill.gamma_multiply(0.6);
                    ui.painter().rect_filled(rect, ROUNDING, veil);
                }
            }
        }

        if let Some(gap) = gap {
            paint_hole(ui, slot(gap));
        }
        if let Some(id) = dragged {
            if let Some(pointer) = pointer {
                self.paint_ghost(ui, id, pointer);
            }
            if ui.input(|i| i.pointer.any_released()) {
                DragAndDrop::take_payload::<Uuid>(ui.ctx());
                if let Some(gap) = gap {
                    self.board.move_note(id, gap);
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
    }

    /// The dragged card, floating under the pointer above everything else.
    fn paint_ghost(&self, ui: &Ui, id: Uuid, pointer: Pos2) {
        let Some(card) = self.board.notes().iter().find(|c| c.id == id) else {
            return;
        };
        let layer = LayerId::new(Order::Tooltip, Id::unique("drag-ghost"));
        let rect = Rect::from_center_size(pointer, CARD_SIZE);
        paint_card(ui, &ui.ctx().layer_painter(layer), rect, card, true);
    }
}

fn paint_card(ui: &Ui, painter: &Painter, rect: Rect, card: &Note, selected: bool) {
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
    let title = painter.text(
        inner.min,
        Align2::LEFT_TOP,
        &card.title,
        FontId::proportional(16.0),
        visuals.strong_text_color(),
    );
    let excerpt: Vec<&str> = card
        .body
        .lines()
        .map(|line| line.trim_start_matches('#').trim())
        .filter(|line| !line.is_empty())
        .take(4)
        .collect();
    let galley = painter.layout(
        excerpt.join("\n"),
        FontId::proportional(13.0),
        visuals.text_color(),
        inner.width(),
    );
    painter.galley(
        title.left_bottom() + vec2(0.0, 6.0),
        galley,
        Color32::PLACEHOLDER,
    );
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
