#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui::ViewportBuilder;
use eninotes_desktop::{app::App, strings};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1400.0, 800.0]),
        ..Default::default()
    };
    let Some(mut app) = App::open_at(&data_dir().join("eninotes.db"), show_error) else {
        std::process::exit(1);
    };
    eframe::run_native(
        strings::WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            app.enable_hotkey(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

/// There is no window yet, so the system shows the message.
fn show_error(message: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(strings::WINDOW_TITLE)
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// `%LOCALAPPDATA%\Eninotes`, or `ENINOTES_DATA_DIR` for trying things out.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ENINOTES_DATA_DIR") {
        return dir.into();
    }
    let local = std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into());
    PathBuf::from(local).join("Eninotes")
}
