//! The log file (NFR-11). A release build has no console, so what goes wrong
//! is written next to the data. Notes are never logged.

use std::path::Path;

use tracing::{Subscriber, level_filters::LevelFilter};
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};

/// One file a day, and no more than this many.
const FILES: usize = 7;

/// Writes warnings and errors to `folder`.
pub fn subscriber(folder: &Path) -> Result<impl Subscriber + Send + Sync + use<>, InitError> {
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("eninotes")
        .filename_suffix("log")
        .max_log_files(FILES)
        .build(folder)?;
    Ok(tracing_subscriber::fmt()
        .with_max_level(LevelFilter::WARN)
        .with_ansi(false)
        .with_writer(file)
        .finish())
}

/// Makes it the log of the whole app. Without one the app still works.
pub fn start(folder: &Path) {
    match subscriber(folder) {
        Ok(log) => {
            tracing::subscriber::set_global_default(log).ok();
        }
        Err(error) => eprintln!("cannot write a log: {error}"),
    }
}
