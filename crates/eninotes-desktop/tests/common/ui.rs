//! The whole app on a temporary store, driven headlessly.

use std::ops::{Deref, DerefMut};

use eframe::egui::{ViewportCommand, ViewportEvent, ViewportId, vec2};
use egui_kittest::Harness;
use eninotes_desktop::app::App;
use jiff::tz::TimeZone;
use tempfile::TempDir;

use super::{TestClock, TestStore};

pub const WIDTH: f32 = 1400.0;
pub const HEIGHT: f32 = 800.0;

pub struct UiTest {
    // Declared first so the database closes before its folder is removed.
    pub harness: Harness<'static, App>,
    pub clock: TestClock,
    pub dir: TempDir,
}

impl Deref for UiTest {
    type Target = Harness<'static, App>;

    fn deref(&self) -> &Self::Target {
        &self.harness
    }
}

impl DerefMut for UiTest {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.harness
    }
}

/// Starts the app on whatever the test has put in the store.
pub fn start(test: TestStore) -> UiTest {
    start_with(test, |app| app)
}

/// As `start`, after `configure` has set the app up.
pub fn start_with(test: TestStore, configure: impl FnOnce(App) -> App) -> UiTest {
    let TestStore { store, clock, dir } = test;
    let app = configure(
        App::new(store)
            .expect("load the store")
            .with_time_zone(TimeZone::UTC),
    );
    let mut harness = Harness::builder()
        .with_size(vec2(WIDTH, HEIGHT))
        // egui_commonmark draws its copy button with a glyph that only system
        // fonts have, and the headless harness has none.
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, app: &mut App| {
                // As eframe does: `logic` first, then the frame.
                app.tick(ui.ctx());
                app.show(ui);
            },
            app,
        );
    harness.run();
    UiTest {
        harness,
        clock,
        dir,
    }
}

/// An Inbox holding "Nota 1" (at the top) to "Nota `count`".
pub fn with_notes(count: usize) -> UiTest {
    let test = TestStore::new();
    let inbox = test.inbox();
    for number in (1..=count).rev() {
        let body = if number == 1 {
            "# Nota de ejemplo\n\nTexto con **negrita**.".to_owned()
        } else {
            format!("Contenido de la **nota {number}**.")
        };
        test.note(inbox, &format!("Nota {number}"), &body);
    }
    start(test)
}

/// What the last frame asked of the window.
pub fn commands(ui: &UiTest) -> Vec<ViewportCommand> {
    let output = ui.output().viewport_output.values();
    output.flat_map(|v| v.commands.clone()).collect()
}

/// What the close button of the window does, then one frame.
pub fn request_close(ui: &mut UiTest) {
    ui.input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    ui.step();
}
