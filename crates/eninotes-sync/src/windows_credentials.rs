//! The Windows Credential Manager as a [`CredentialStore`] (FR-SY-01).

use keyring::{Entry, Error as KeyringError};

use crate::{CredentialStore, Error, McpConnection, McpKeyStore, Result};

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

/// The MCP key and the server it opens, in the same Credential Manager.
pub struct WindowsMcpKeys(WindowsCredentials);

impl WindowsMcpKeys {
    /// `service` names the entry, such as `eninotes-mcp`.
    pub fn new(service: &str) -> Self {
        Self(WindowsCredentials::new(service))
    }
}

impl McpKeyStore for WindowsMcpKeys {
    fn load(&self) -> Result<Option<McpConnection>> {
        Ok(self.0.load()?.as_deref().and_then(McpConnection::decode))
    }

    fn save(&self, connection: &McpConnection) -> Result<()> {
        self.0.save(&connection.encode())
    }

    fn clear(&self) -> Result<()> {
        self.0.clear()
    }
}
