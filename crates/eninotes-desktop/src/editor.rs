//! The open note: Markdown source or rendered preview, saved as you type.

use eninotes_core::note::{BodySize, MAX_BODY_BYTES, Note, body_size};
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
pub(crate) fn body_warning(body: &str, refused: bool) -> Option<(&'static str, bool)> {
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
