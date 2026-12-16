//! The quick capture, as the Slint window draws it.

use std::rc::Rc;

use super::{MainWindow, View};
use crate::{
    ui::capture::{self, Capture},
    window::Window,
};

pub(super) fn render(window: &MainWindow, capture: Option<&mut Capture>, clock: &dyn Window) {
    let Some(capture) = capture else {
        window.set_capture_open(false);
        return;
    };
    if window.get_capture_title() != capture.title.as_str() {
        window.set_capture_title(capture.title.as_str().into());
    }
    if window.get_capture_body() != capture.body.as_str() {
        window.set_capture_body(capture.body.as_str().into());
    }
    let (warning, full) = capture.body_warning().unwrap_or(("", false));
    window.set_capture_warning(warning.into());
    window.set_capture_full(full);
    window.set_capture_highlight(capture.highlighted(clock));
    window.set_capture_open(true);
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_capture_edited(move |title, body| {
        this.change(|app| {
            if let Some(capture) = app.capture.as_mut() {
                capture.edit(&title, &body);
            }
        });
    });
    let finish = |view: &Rc<View>, save: bool| {
        let this = view.clone();
        move || {
            this.change(|app| {
                if let Some(open) = app.capture.take() {
                    capture::finish(app, open, save, &this.clock);
                }
            });
        }
    };
    window.on_capture_save(finish(view, true));
    window.on_capture_discard(finish(view, false));
}
