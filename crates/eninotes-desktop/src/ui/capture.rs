//! Quick capture into the Inbox, over whatever is on screen.

use std::{sync::atomic::Ordering, time::Duration};

use eframe::egui::{Button, Context, Id, Key, Modal, Modifiers, TextEdit, Ui};
use eninotes_core::note::{BodySize, MAX_BODY_BYTES, MAX_TITLE_CHARS, body_size};

use super::editor::{self, Limited};
use crate::{
    app::App,
    store::{Result, Store},
    strings,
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
    focus: bool,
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
            focus: true,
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
    pub(crate) fn has_text(&self) -> bool {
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
        // eframe draws nothing while minimised, so the window comes back.
        window.set_minimised(false);
    }
    window.focus();
    // Asking again keeps what was already typed.
    let capture = app.capture.get_or_insert_with(|| Capture {
        was_minimised: minimised,
        ..Default::default()
    });
    capture.focus = true;
    window.request_repaint();
}

enum Answer {
    Waiting,
    Save,
    Discard,
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut capture) = app.capture.take() else {
        return;
    };
    // Taken before the text field can read them.
    let (save, discard) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    // A click outside does not discard what has been typed.
    let modal = Modal::new(Id::unique("capture")).show(ctx, |ui| form(&mut capture, ui));
    let answer = match modal.inner {
        _ if save => Answer::Save,
        _ if discard => Answer::Discard,
        answer => answer,
    };
    match answer {
        Answer::Waiting => {
            capture.keep_draft(app, ctx);
            app.capture = Some(capture);
        }
        Answer::Save => finish(app, capture, true, ctx),
        Answer::Discard => finish(app, capture, false, ctx),
    }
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

fn form(capture: &mut Capture, ui: &mut Ui) -> Answer {
    ui.set_width(420.0);
    ui.heading(strings::CAPTURE);
    let title = ui.add(
        TextEdit::singleline(&mut capture.title)
            .char_limit(MAX_TITLE_CHARS)
            .desired_width(f32::INFINITY)
            .hint_text(strings::TITLE_FIELD),
    );
    ui.ctx()
        .accesskit_node_builder(title.id, |n| n.set_label(strings::CAPTURE_TITLE_FIELD));
    let mut refused = false;
    let mut buffer = Limited::new(&mut capture.body, &mut refused);
    let body = ui.add(
        TextEdit::multiline(&mut buffer)
            .desired_width(f32::INFINITY)
            .desired_rows(6),
    );
    ui.ctx()
        .accesskit_node_builder(body.id, |n| n.set_label(strings::CAPTURE_BODY_FIELD));
    capture.unsaved |= title.changed() || body.changed();
    if std::mem::take(&mut capture.focus) {
        body.request_focus();
    }
    if refused {
        ui.colored_label(ui.visuals().error_fg_color, strings::BODY_FULL);
    } else if body_size(&capture.body) != BodySize::Fits {
        ui.colored_label(ui.visuals().warn_fg_color, strings::BODY_NEAR_LIMIT);
    }
    ui.weak(strings::CAPTURE_HINT);
    let highlight = capture.highlighted(ui.ctx());
    ui.horizontal(|ui| {
        let colour = ui.visuals().selection.bg_fill;
        let mut button = |label| {
            let button = Button::new(label);
            ui.add(if highlight {
                button.fill(colour)
            } else {
                button
            })
            .clicked()
        };
        if button(strings::SAVE) {
            Answer::Save
        } else if button(strings::CANCEL) {
            Answer::Discard
        } else {
            Answer::Waiting
        }
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blinks_and_then_stays_lit() {
        for (elapsed, expected) in [
            (0.0, true),
            (0.35, false),
            (0.65, true),
            (0.95, false),
            (2.1, true),
            (100.0, true),
        ] {
            assert_eq!(lit(elapsed), expected, "at {elapsed} s");
        }
    }
}
