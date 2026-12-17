//! The app with the Slint window, while it replaces the egui one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eninotes_desktop::{app::App, logging, slint_ui::SlintApp, startup};

fn main() -> Result<(), slint::PlatformError> {
    let data = startup::data_dir();
    logging::start(&data.join("logs"));
    let Some(app) = App::open_at(&data.join("eninotes.db"), startup::show_error) else {
        std::process::exit(1);
    };
    let app = startup::connect_services(app, &data, SlintApp::repaint());
    let shell = SlintApp::new(app)?;
    shell.change(|app| app.enable_hotkey(SlintApp::repaint()));
    shell.run()
}
