//! Where the MCP server finds its key (SRS 8.3). The app stores it and
//! `eninotes-mcp` reads it, so no configuration file ever holds the secret.

use std::sync::Mutex;

use crate::{Result, server_url};

/// The name the key is kept under in the Credential Manager.
pub const MCP_KEY_SERVICE: &str = "eninotes-mcp";

#[derive(Clone, PartialEq, Eq)]
pub struct McpConnection {
    pub server_url: String,
    pub api_key: String,
}

impl McpConnection {
    /// Both values in the one string a credential holds.
    pub fn encode(&self) -> String {
        format!("{}\n{}", self.server_url, self.api_key)
    }

    /// `None` for anything [`McpConnection::encode`] did not write, and for an
    /// address the key must not be sent to.
    pub fn decode(text: &str) -> Option<Self> {
        let (url, api_key) = text.split_once('\n')?;
        Some(Self {
            server_url: server_url(url)?,
            api_key: api_key.to_owned(),
        })
    }
}

/// The key never shows in a log.
impl std::fmt::Debug for McpConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpConnection")
            .field("server_url", &self.server_url)
            .finish_non_exhaustive()
    }
}

/// On Windows that is the Credential Manager (NFR-09); tests use memory.
pub trait McpKeyStore {
    fn load(&self) -> Result<Option<McpConnection>>;
    fn save(&self, connection: &McpConnection) -> Result<()>;
    fn clear(&self) -> Result<()>;
}

#[derive(Default)]
pub struct MemoryMcpKeys(Mutex<Option<McpConnection>>);

impl McpKeyStore for MemoryMcpKeys {
    fn load(&self) -> Result<Option<McpConnection>> {
        Ok(self.0.lock().expect("not poisoned").clone())
    }

    fn save(&self, connection: &McpConnection) -> Result<()> {
        *self.0.lock().expect("not poisoned") = Some(connection.clone());
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        *self.0.lock().expect("not poisoned") = None;
        Ok(())
    }
}
