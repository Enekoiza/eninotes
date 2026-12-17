//! The app with the Slint window, while it replaces the egui one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eninotes_desktop::{app::App, logging, slint_ui::SlintApp, startup};

fn main() -> Result<(), slint::PlatformError> {
    let data = startup::data_dir();
    logging::start(&data.join("logs"));
    let Some(app) = App::open_at(&data.join("eninotes.db"), startup::show_error) else {
        std::process::exit(1);
    };
    // Only the egui app is in the installer (`binaries` in Cargo.toml), so a
    // release build of this one is a local one: the update it offers installs
    // the egui app until this binary becomes `main`. Its sync shares the store
    // with an open egui app the way a second egui window already does.
    let app = startup::connect_services(app, &data, SlintApp::repaint());
    let shell = SlintApp::new(app)?;
    shell.change(|app| app.enable_hotkey(SlintApp::repaint()));
    shell.run()
}
