//! The Windows Credential Manager as a [`CredentialStore`] (FR-SY-01).

use keyring::{Entry, Error as KeyringError};

use crate::{CredentialStore, Error, Result};

/// The name the token is kept under: one token per Windows account.
const ACCOUNT: &str = "refresh-token";

pub struct WindowsCredentials {
    service: String,
}

impl WindowsCredentials {
    /// `service` names the entry, such as `eninotes`.
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    fn entry(&self) -> Result<Entry> {
        Entry::new(&self.service, ACCOUNT).map_err(failed)
    }
}

fn failed(error: KeyringError) -> Error {
    Error::Credentials(error.to_string())
}

impl CredentialStore for WindowsCredentials {
    fn load(&self) -> Result<Option<String>> {
        match self.entry()?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    fn save(&self, refresh_token: &str) -> Result<()> {
        self.entry()?.set_password(refresh_token).map_err(failed)
    }

    fn clear(&self) -> Result<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }
}
