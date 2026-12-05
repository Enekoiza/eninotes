#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::ViewportBuilder;
use eninotes_core::board::{Board, sample_notes};
use eninotes_desktop::{app::App, strings};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1200.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        strings::WINDOW_TITLE,
        options,
        Box::new(|_| Ok(Box::new(App::new(Board::new(sample_notes(200)))))),
    )
}
