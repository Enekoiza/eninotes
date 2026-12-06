use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Database(sqlx::Error),
    Migration(sqlx::migrate::MigrateError),
    Io(std::io::Error),
    /// A stored value this version cannot read.
    Corrupt(&'static str),
    /// A name, title or body outside its limits.
    InvalidName,
    TitleTooLong,
    BodyTooLarge,
    /// The Inbox cannot be deleted (FR-NB-05).
    InboxIsPermanent,
    /// The note or notebook is not there.
    NotFound,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(e) => write!(f, "database error: {e}"),
            Self::Migration(e) => write!(f, "migration error: {e}"),
            Self::Io(e) => write!(f, "file error: {e}"),
            Self::Corrupt(what) => write!(f, "unreadable {what} in the database"),
            Self::InvalidName => f.write_str("invalid notebook name"),
            Self::TitleTooLong => f.write_str("title too long"),
            Self::BodyTooLarge => f.write_str("note too large"),
            Self::InboxIsPermanent => f.write_str("the inbox cannot be deleted"),
            Self::NotFound => f.write_str("not found"),
        }
    }
}

impl std::error::Error for Error {}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Self::Database(e)
    }
}

impl From<sqlx::migrate::MigrateError> for Error {
    fn from(e: sqlx::migrate::MigrateError) -> Self {
        Self::Migration(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
