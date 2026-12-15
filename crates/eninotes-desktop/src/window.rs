//! What the app asks of the window it is in, whatever draws it.

use std::{sync::Arc, time::Duration};

use eframe::egui::{Context, ViewportCommand};

/// Wakes the window up from any thread, so that it shows what changed.
#[derive(Clone)]
pub struct Repaint(Arc<dyn Fn() + Send + Sync>);

impl Repaint {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }

    pub fn request_repaint(&self) {
        (self.0)();
    }
}

pub trait Window {
    /// Seconds on a clock that only goes forward.
    fn time(&self) -> f64;
    /// Whether the window has the focus, if it says.
    fn focused(&self) -> Option<bool>;
    fn close_requested(&self) -> bool;
    fn minimised(&self) -> Option<bool>;
    fn set_visible(&self, visible: bool);
    fn set_minimised(&self, minimised: bool);
    /// Keeps the window open after a request to close it.
    fn cancel_close(&self);
    /// Brings the window to the front.
    fn focus(&self);
    fn request_repaint(&self);
    fn request_repaint_after(&self, wait: Duration);
}

impl Window for Context {
    fn time(&self) -> f64 {
        self.input(|i| i.time)
    }

    fn focused(&self) -> Option<bool> {
        self.input(|i| i.viewport().focused)
    }

    fn close_requested(&self) -> bool {
        self.input(|i| i.viewport().close_requested())
    }

    fn minimised(&self) -> Option<bool> {
        self.input(|i| i.viewport().minimized)
    }

    fn set_visible(&self, visible: bool) {
        self.send_viewport_cmd(ViewportCommand::Visible(visible));
    }

    fn set_minimised(&self, minimised: bool) {
        self.send_viewport_cmd(ViewportCommand::Minimized(minimised));
    }

    fn cancel_close(&self) {
        self.send_viewport_cmd(ViewportCommand::CancelClose);
    }

    fn focus(&self) {
        self.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn request_repaint(&self) {
        Self::request_repaint(self);
    }

    fn request_repaint_after(&self, wait: Duration) {
        Self::request_repaint_after(self, wait);
    }
}

/// A [`Repaint`] that wakes up the egui window.
pub fn repaint_of(context: &Context) -> Repaint {
    let context = context.clone();
    Repaint::new(move || context.request_repaint())
}
