#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui::ViewportBuilder;
use eninotes_desktop::{app::App, store::Store, strings};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1400.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        strings::WINDOW_TITLE,
        options,
        Box::new(|cc| {
            let store = Store::open(&data_dir().join("eninotes.db"))?;
            let mut app = App::new(store)?;
            app.enable_hotkey(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

/// `%LOCALAPPDATA%\Eninotes`, or `ENINOTES_DATA_DIR` for trying things out.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ENINOTES_DATA_DIR") {
        return dir.into();
    }
    let local = std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into());
    PathBuf::from(local).join("Eninotes")
}
