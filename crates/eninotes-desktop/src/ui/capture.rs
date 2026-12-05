//! Quick capture into the Inbox, over whatever is on screen.

use std::sync::atomic::Ordering;

use eframe::egui::{Context, Id, Key, Modal, Modifiers, TextEdit, Ui, ViewportCommand};
use eninotes_core::note::MAX_TITLE_CHARS;

use super::editor::Limited;
use crate::{app::App, strings};

#[derive(Default)]
pub struct Capture {
    title: String,
    body: String,
    focus: bool,
    /// The window goes back to the taskbar afterwards.
    was_minimised: bool,
}

impl Capture {
    /// Whether closing now would lose something typed.
    pub(crate) fn has_text(&self) -> bool {
        !self.title.is_empty() || !self.body.is_empty()
    }
}

/// Opens the capture if it has been asked for. Runs even while minimised.
pub fn poll(app: &mut App, ctx: &Context) {
    if !app.capture_requested.swap(false, Ordering::SeqCst) {
        return;
    }
    let minimised = ctx.input(|i| i.viewport().minimized) == Some(true);
    if minimised {
        // eframe draws nothing while minimised, so the window comes back.
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    }
    ctx.send_viewport_cmd(ViewportCommand::Focus);
    // Asking again keeps what was already typed.
    let capture = app.capture.get_or_insert_with(|| Capture {
        was_minimised: minimised,
        ..Default::default()
    });
    capture.focus = true;
    ctx.request_repaint();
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
            app.capture = Some(capture);
            return;
        }
        Answer::Save => {
            if !app.save_capture(&capture.title, &capture.body) {
                // Nothing typed is lost if it could not be written.
                app.capture = Some(capture);
                return;
            }
        }
        Answer::Discard => {}
    }
    if capture.was_minimised {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    ctx.request_repaint();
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
    if std::mem::take(&mut capture.focus) {
        body.request_focus();
    }
    if refused {
        ui.colored_label(ui.visuals().error_fg_color, strings::BODY_FULL);
    }
    ui.weak(strings::CAPTURE_HINT);
    ui.horizontal(|ui| {
        if ui.button(strings::SAVE).clicked() {
            Answer::Save
        } else if ui.button(strings::CANCEL).clicked() {
            Answer::Discard
        } else {
            Answer::Waiting
        }
    })
    .inner
}
