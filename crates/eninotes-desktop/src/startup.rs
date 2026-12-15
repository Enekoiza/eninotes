//! What both binaries need before there is a window.
use std::path::PathBuf;

use crate::strings;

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
