/// Why a call to the server, or a step of a sync, did not work.
#[derive(Debug)]
pub enum Error {
    /// The server could not be reached; the changes stay queued.
    Offline(String),
    /// The server does not accept this device or these credentials.
    Unauthorized,
    /// The device's last pull is older than what the server kept (SRS 6.5).
    Gone,
    /// The server answered, but not with what was expected.
    Rejected {
        status: u16,
        detail: String,
    },
    /// No refresh token is stored: the device has not signed in.
    NotSignedIn,
    /// The credential store failed.
    Credentials(String),
    Store(eninotes_store::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline(reason) => write!(f, "cannot reach the server: {reason}"),
            Self::Unauthorized => f.write_str("the server does not accept this device"),
            Self::Gone => f.write_str("the server no longer holds the changes since the last pull"),
            Self::Rejected { status, detail } => {
                write!(f, "the server answered {status}: {detail}")
            }
            Self::NotSignedIn => f.write_str("this device is not signed in"),
            Self::Credentials(reason) => write!(f, "cannot use the credential store: {reason}"),
            Self::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<eninotes_store::Error> for Error {
    fn from(error: eninotes_store::Error) -> Self {
        Self::Store(error)
    }
}
