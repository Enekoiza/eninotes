//! The sync client (SRS 6, 7): pushes the local outbox to the server and
//! applies what the server has that this device lacks.

mod api;
mod credentials;
mod engine;
mod error;
mod mcp_key;
mod scheduler;
mod sessions;
#[cfg(windows)]
mod windows_credentials;

pub use api::{Api, HttpApi, ManagementApi, server_url};
pub use credentials::{CredentialStore, MemoryCredentials};
pub use engine::{Engine, Handover, Page, Summary};
pub use error::{Error, Failure, Result};
pub use mcp_key::{MCP_KEY_SERVICE, McpConnection, McpKeyStore, MemoryMcpKeys};
pub use scheduler::{Scheduler, Status, Timing};
pub use sessions::{Guarded, Sessions, TakeOver};
#[cfg(windows)]
pub use windows_credentials::{WindowsCredentials, WindowsMcpKeys};
