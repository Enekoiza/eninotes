//! Quick capture into the Inbox, over whatever is on screen.

use std::{sync::atomic::Ordering, time::Duration};

use eninotes_core::note::{MAX_BODY_BYTES, MAX_TITLE_CHARS};

use crate::editor;
use crate::{
    app::App,
    store::{Result, Store},
    window::Window,
};

/// The highlight blinks for this long and then stays...
const BLINK_SECONDS: f64 = 2.0;
/// ...on and off this long each.
const PHASE_SECONDS: f64 = 0.3;

/// The settings that keep what is being typed, in case the app dies.
const DRAFT_TITLE: &str = "capture_title";
const DRAFT_BODY: &str = "capture_body";
/// A crash loses at most this much typing (NFR-05).
const DRAFT_SECONDS: f64 = 1.0;

/// Whether the highlight shows, this long after closing was tried.
fn lit(elapsed: f64) -> bool {
    elapsed >= BLINK_SECONDS || ((elapsed / PHASE_SECONDS) as u64).is_multiple_of(2)
}

#[derive(Default)]
pub struct Capture {
    pub(crate) title: String,
    pub(crate) body: String,
    /// Text was not taken because it does not fit.
    refused: bool,
    /// The window goes back to the taskbar afterwards.
    was_minimised: bool,
    /// Closing was tried: Save and Cancel ask to be chosen.
    highlight: bool,
    /// When it was first drawn, which a minimised window delays.
    highlight_since: Option<f64>,
    /// Typed since the draft was last written.
    unsaved: bool,
    written_at: Option<f64>,
}

impl Capture {
    /// The capture that was open when the app last stopped, if it had text.
    pub(crate) fn restored(store: &Store) -> Result<Option<Self>> {
        let title = store.setting(DRAFT_TITLE)?.unwrap_or_default();
        let body = store.setting(DRAFT_BODY)?.unwrap_or_default();
        let capture = Self {
            title,
            body,
            ..Self::default()
        };
        Ok(capture.has_text().then_some(capture))
    }

    /// Writes the draft, at most once every [`DRAFT_SECONDS`].
    fn keep_draft(&mut self, app: &mut App, window: &dyn Window) {
        if !self.unsaved {
            return;
        }
        let now = window.time();
        let wait = self.written_at.map_or(0.0, |at| DRAFT_SECONDS - (now - at));
        if wait > 0.0 {
            window.request_repaint_after(Duration::from_secs_f64(wait));
            return;
        }
        app.keep_draft(&self.title, &self.body);
        self.unsaved = false;
        self.written_at = Some(now);
    }

    /// Takes what was typed, cut to the limits of a note (NFR-17).
    pub(crate) fn edit(&mut self, title: &str, body: &str) {
        self.title = title.chars().take(MAX_TITLE_CHARS).collect();
        self.refused = body.len() > MAX_BODY_BYTES;
        if !self.refused {
            self.body = body.to_owned();
        }
        self.unsaved = true;
    }

    pub(crate) fn body_warning(&self) -> Option<(&'static str, bool)> {
        editor::body_warning(&self.body, self.refused)
    }

    /// Whether closing now would lose something typed.
    pub fn has_text(&self) -> bool {
        !self.title.is_empty() || !self.body.is_empty()
    }

    /// Points at the two ways out, as the window cannot close yet.
    pub(crate) fn highlight_buttons(&mut self) {
        self.highlight = true;
        self.highlight_since = None;
    }

    /// Whether to draw the highlight in this frame.
    pub(crate) fn highlighted(&mut self, window: &dyn Window) -> bool {
        if !self.highlight {
            return false;
        }
        let now = window.time();
        let elapsed = now - *self.highlight_since.get_or_insert(now);
        if elapsed < BLINK_SECONDS {
            let next = PHASE_SECONDS - elapsed % PHASE_SECONDS;
            window.request_repaint_after(Duration::from_secs_f64(next));
        }
        lit(elapsed)
    }
}

/// Writes the draft of the open capture, if it is due.
pub(crate) fn autosave(app: &mut App, window: &dyn Window) {
    if let Some(mut capture) = app.capture.take() {
        capture.keep_draft(app, window);
        app.capture = Some(capture);
    }
}

/// Writes the draft that [`Capture::restored`] reads.
pub(crate) fn keep(store: &Store, title: &str, body: &str) -> Result<()> {
    store.set_setting(DRAFT_TITLE, title)?;
    store.set_setting(DRAFT_BODY, body)
}

/// Opens the capture if it has been asked for. Runs even while minimised.
pub fn poll(app: &mut App, window: &dyn Window) {
    if !app.capture_requested.swap(false, Ordering::SeqCst) {
        return;
    }
    let minimised = window.minimised() == Some(true);
    if minimised {
        // Nothing is drawn while minimised, so the window comes back.
        window.set_minimised(false);
    }
    window.focus();
    // Asking again keeps what was already typed.
    app.capture.get_or_insert_with(|| Capture {
        was_minimised: minimised,
        ..Default::default()
    });
    window.request_repaint();
}

/// Closes the capture, saving it first if asked.
pub(crate) fn finish(app: &mut App, capture: Capture, save: bool, window: &dyn Window) {
    if save && !app.save_capture(&capture.title, &capture.body) {
        // Nothing typed is lost if it could not be written.
        app.capture = Some(capture);
        return;
    }
    app.keep_draft("", "");
    if capture.was_minimised {
        window.set_minimised(true);
    }
    window.request_repaint();
}
