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
    /// The server answered a push without saying anything about the changes
    /// sent.
    Unanswered,
    /// A change was refused; the rest of the round, pull included, still ran.
    Refused {
        cause: Box<Error>,
        summary: crate::Summary,
    },
    /// No refresh token is stored: the device has not signed in.
    NotSignedIn,
    /// The credential store failed.
    Credentials(String),
    Store(eninotes_store::Error),
}

/// What went wrong, for the user; no technical detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server answered with this status and refused the request.
    Rejected(u16),
    /// The credential store could not be used.
    Credentials,
    /// The local notes could not be read or saved.
    Store,
    /// Anything else, such as an answer that was not understood.
    Unexpected,
}

impl Error {
    /// What to tell the user about this error.
    pub fn failure(&self) -> Failure {
        match self {
            Self::Rejected { status, .. } => Failure::Rejected(*status),
            Self::Refused { cause, .. } => cause.failure(),
            Self::Credentials(_) => Failure::Credentials,
            Self::Store(_) => Failure::Store,
            _ => Failure::Unexpected,
        }
    }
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
            Self::Unanswered => f.write_str("the server answered none of the changes sent"),
            Self::Refused { cause, .. } => write!(f, "the server refused a change: {cause}"),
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
