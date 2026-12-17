#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::ViewportBuilder;
use eninotes_desktop::{
    app::App,
    logging,
    startup::{connect_services, data_dir, show_error},
    strings,
    window::repaint_of,
};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1400.0, 800.0]),
        ..Default::default()
    };
    let data = data_dir();
    logging::start(&data.join("logs"));
    let Some(app) = App::open_at(&data.join("eninotes.db"), show_error) else {
        std::process::exit(1);
    };
    eframe::run_native(
        strings::WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            let mut app = connect_services(app, &data, repaint_of(&cc.egui_ctx));
            app.enable_hotkey(repaint_of(&cc.egui_ctx));
            Ok(Box::new(app))
        }),
    )
}
