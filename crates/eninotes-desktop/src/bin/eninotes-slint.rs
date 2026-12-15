//! The app with the Slint window, while it replaces the egui one.
use std::path::PathBuf;

use eninotes_desktop::{app::App, logging, slint_ui::SlintApp, strings};

fn main() -> Result<(), slint::PlatformError> {
    let data = std::env::var_os("ENINOTES_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let local = std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into());
            PathBuf::from(local).join("Eninotes")
        });
    logging::start(&data.join("logs"));
    let Some(app) = App::open_at(&data.join("eninotes.db"), |message| {
        eprintln!("{}: {message}", strings::WINDOW_TITLE);
    }) else {
        std::process::exit(1);
    };
    SlintApp::new(app)?.run()
}
