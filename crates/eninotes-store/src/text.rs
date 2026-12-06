//! The few texts the store writes into the database itself.

use eninotes_core::note::MAX_TITLE_CHARS;

/// The name of the notebook every database starts with.
pub const INBOX: &str = "Entrada";

/// Stands in for a notebook the server has not described yet.
pub const PENDING_NOTEBOOK: &str = "…";

const COPY_SUFFIX: &str = " (copia)";

/// The title of a duplicate, kept within the title limit.
pub fn copy_title(title: &str) -> String {
    if title.is_empty() {
        return String::new();
    }
    let room = MAX_TITLE_CHARS - COPY_SUFFIX.chars().count();
    let kept: String = title.chars().take(room).collect();
    format!("{kept}{COPY_SUFFIX}")
}
