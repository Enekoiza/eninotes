//! What both binaries need before there is a window.
use std::path::{Path, PathBuf};

#[cfg(windows)]
use eninotes_sync::{MCP_KEY_SERVICE, WindowsMcpKeys};
use jiff::{Timestamp, ZonedDateTime};

use crate::{
    app::App,
    strings,
    sync::LiveSync,
    update::{LiveUpdates, release_config},
    window::Repaint,
};

/// Connects the app to what it uses besides the store in `data`: the daily
/// copies, the sync, the MCP integration and, in a release build, the updates.
pub fn connect_services(app: App, data: &Path, repaint: Repaint) -> App {
    let app = app.with_backups(
        data.join("backups"),
        Box::new(|| ZonedDateTime::now().date()),
    );
    let sync = LiveSync::start(data.join("eninotes.db"), repaint.clone());
    let app = offer_mcp(app.with_sync(Box::new(sync)));
    // A development build would offer the published installer over itself.
    if cfg!(debug_assertions) {
        return app;
    }
    let version = env!("CARGO_PKG_VERSION")
        .parse()
        .expect("the package version is valid");
    let updates = LiveUpdates::start(release_config(), version, repaint);
    app.with_updates(Box::new(updates), Box::new(Timestamp::now))
}

/// The MCP integration, with the server that is installed next to the app.
#[cfg(windows)]
fn offer_mcp(app: App) -> App {
    let keys = WindowsMcpKeys::new(MCP_KEY_SERVICE);
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    app.with_mcp(Box::new(keys), folder.join("eninotes-mcp.exe"))
}

// Only Windows is supported (SRS 1): elsewhere there is nowhere to keep the key.
#[cfg(not(windows))]
fn offer_mcp(app: App) -> App {
    app
}

/// There is no window yet, so the system shows the message.
pub fn show_error(message: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(strings::WINDOW_TITLE)
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// `%LOCALAPPDATA%\Eninotes`, or `ENINOTES_DATA_DIR` for trying things out.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ENINOTES_DATA_DIR") {
        return dir.into();
    }
    let local = std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into());
    PathBuf::from(local).join("Eninotes")
}
