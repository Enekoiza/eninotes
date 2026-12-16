//! The open note: Markdown source or rendered preview, saved as you type.

use std::{any::TypeId, ops::Range};

use eframe::egui::{ScrollArea, TextBuffer, TextEdit, Ui, text::CharIndex};
use egui_commonmark::CommonMarkViewer;
use eninotes_core::note::{BodySize, MAX_BODY_BYTES, MAX_TITLE_CHARS, Note, body_size};
use uuid::Uuid;

use crate::{app::App, strings, window::Window};

/// Saved after a pause this long...
const PAUSE_SECONDS: f64 = 0.5;
/// ...or this long after the first unsaved change, if the typing goes on.
const LONGEST_SECONDS: f64 = 1.0;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Tab {
    #[default]
    Edit,
    Preview,
}

/// The text being worked on.
pub struct Editor {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    /// The revision of the note the text was taken from, if it has one.
    pub rev: Option<i64>,
    /// When the unsaved changes began and were last added to.
    pub unsaved: Option<(f64, f64)>,
    /// Whether the last insertion did not fit.
    refused: bool,
    pub focus_title: bool,
}

impl Editor {
    pub fn new(note: &Note, rev: Option<i64>) -> Self {
        Self {
            id: note.id,
            title: note.title.clone(),
            body: note.body.clone(),
            rev,
            unsaved: None,
            refused: false,
            focus_title: false,
        }
    }

    /// Takes the body typed, unless it is too large to be saved (NFR-17).
    pub(crate) fn take_body(&mut self, body: &str) -> bool {
        let fits = body.len() <= MAX_BODY_BYTES;
        self.refused = !fits;
        if fits {
            self.body = body.to_owned();
        }
        fits
    }

    /// What to say about the size of the body, and whether text was refused.
    pub(crate) fn body_warning(&self) -> Option<(&'static str, bool)> {
        body_warning(&self.body, self.refused)
    }
}

/// What to say about the size of a body, and whether text was refused.
pub(super) fn body_warning(body: &str, refused: bool) -> Option<(&'static str, bool)> {
    if refused {
        Some((strings::BODY_FULL, true))
    } else if body_size(body) != BodySize::Fits {
        Some((strings::BODY_NEAR_LIMIT, false))
    } else {
        None
    }
}

/// Saves the open note once it is due, and wakes the app up for it.
pub fn autosave(app: &mut App, window: &dyn Window) {
    let Some((since, last)) = app.editor.as_ref().and_then(|e| e.unsaved) else {
        return;
    };
    let now = window.time();
    let due = (last + PAUSE_SECONDS).min(since + LONGEST_SECONDS);
    if now >= due {
        if !app.flush()
            && let Some(editor) = app.editor.as_mut()
        {
            // Try again after another pause, not on every frame.
            editor.unsaved = Some((now, now));
            window.request_repaint_after(std::time::Duration::from_secs_f64(PAUSE_SECONDS));
        }
    } else {
        window.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(editor) = app.editor.as_mut() else {
        ui.label(strings::SELECT_A_NOTE);
        return;
    };
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.tab, Tab::Edit, strings::EDIT);
        ui.selectable_value(&mut app.tab, Tab::Preview, strings::PREVIEW);
    });
    ui.separator();
    match app.tab {
        Tab::Edit => source(editor, ui),
        Tab::Preview => {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.heading(&editor.title);
                CommonMarkViewer::new().show(ui, &mut app.markdown, &editor.body);
            });
        }
    }
}

fn source(editor: &mut Editor, ui: &mut Ui) {
    let title = ui.add(
        TextEdit::singleline(&mut editor.title)
            .id_salt(("title", editor.id))
            .char_limit(MAX_TITLE_CHARS)
            .desired_width(f32::INFINITY)
            .hint_text(strings::TITLE_FIELD),
    );
    ui.ctx()
        .accesskit_node_builder(title.id, |n| n.set_label(strings::TITLE_FIELD));
    if std::mem::take(&mut editor.focus_title) {
        title.request_focus();
    }

    if let Some((warning, full)) = editor.body_warning() {
        let visuals = ui.visuals();
        let colour = if full {
            visuals.error_fg_color
        } else {
            visuals.warn_fg_color
        };
        ui.colored_label(colour, warning);
    }

    let mut changed = title.changed();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let before = editor.body.len();
        let mut refused = false;
        let mut buffer = Limited::new(&mut editor.body, &mut refused);
        let body = ui.add(
            TextEdit::multiline(&mut buffer)
                .id_salt(("body", editor.id))
                .desired_width(f32::INFINITY)
                .desired_rows(30),
        );
        ui.ctx()
            .accesskit_node_builder(body.id, |n| n.set_label(strings::BODY_FIELD));
        changed |= body.changed();
        if refused {
            editor.refused = true;
        } else if editor.body.len() != before {
            editor.refused = false;
        }
    });

    if changed {
        let now = ui.input(|i| i.time);
        let since = editor.unsaved.map_or(now, |(since, _)| since);
        editor.unsaved = Some((since, now));
    }
}

/// A body that cannot grow past its limit (NFR-17), so it can always be saved.
pub(super) struct Limited<'a> {
    text: &'a mut String,
    refused: &'a mut bool,
}

impl<'a> Limited<'a> {
    pub(super) fn new(text: &'a mut String, refused: &'a mut bool) -> Self {
        Self { text, refused }
    }
}

impl TextBuffer for Limited<'_> {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.text
    }

    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        if self.text.len() + text.len() > MAX_BODY_BYTES {
            *self.refused = true;
            return 0;
        }
        TextBuffer::insert_text(self.text, text, char_index)
    }

    fn delete_char_range(&mut self, char_range: Range<CharIndex>) {
        TextBuffer::delete_char_range(self.text, char_range);
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<Limited<'static>>()
    }
}
