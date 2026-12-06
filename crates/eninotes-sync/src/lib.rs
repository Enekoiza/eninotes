//! The sync client (SRS 6, 7): pushes the local outbox to the server and
//! applies what the server has that this device lacks.

mod api;
mod credentials;
mod engine;
mod error;
mod scheduler;
#[cfg(windows)]
mod windows_credentials;

pub use api::{Api, HttpApi};
pub use credentials::{CredentialStore, MemoryCredentials};
pub use engine::{Engine, Summary};
pub use error::{Error, Result};
pub use scheduler::{Scheduler, Status, Timing};
#[cfg(windows)]
pub use windows_credentials::WindowsCredentials;
