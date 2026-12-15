#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui::ViewportBuilder;
use eninotes_desktop::{
    app::App,
    logging, strings,
    sync::LiveSync,
    update::{LiveUpdates, release_config},
    window::repaint_of,
};
#[cfg(windows)]
use eninotes_sync::{MCP_KEY_SERVICE, WindowsMcpKeys};
use jiff::{Timestamp, ZonedDateTime};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1400.0, 800.0]),
        ..Default::default()
    };
    let data = data_dir();
    let database = data.join("eninotes.db");
    logging::start(&data.join("logs"));
    let Some(app) = App::open_at(&database, show_error) else {
        std::process::exit(1);
    };
    let mut app = app.with_backups(
        data.join("backups"),
        Box::new(|| ZonedDateTime::now().date()),
    );
    eframe::run_native(
        strings::WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            app.enable_hotkey(repaint_of(&cc.egui_ctx));
            let sync = LiveSync::start(database, repaint_of(&cc.egui_ctx));
            let app = app.with_sync(Box::new(sync));
            let app = offer_mcp(app);
            // A development build would offer the published installer over itself.
            let app = if cfg!(debug_assertions) {
                app
            } else {
                let version = env!("CARGO_PKG_VERSION")
                    .parse()
                    .expect("the package version is valid");
                let updates =
                    LiveUpdates::start(release_config(), version, repaint_of(&cc.egui_ctx));
                app.with_updates(Box::new(updates), Box::new(Timestamp::now))
            };
            Ok(Box::new(app))
        }),
    )
}

/// The MCP integration, with the server that is installed next to the app.
#[cfg(windows)]
fn offer_mcp(app: App) -> App {
    let keys = WindowsMcpKeys::new(MCP_KEY_SERVICE);
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_default();
    app.with_mcp(Box::new(keys), folder.join("eninotes-mcp.exe"))
}

// Only Windows is supported (SRS 1): elsewhere there is nowhere to keep the key.
#[cfg(not(windows))]
fn offer_mcp(app: App) -> App {
    app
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
