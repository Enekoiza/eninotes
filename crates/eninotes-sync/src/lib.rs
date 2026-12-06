//! The sync client (SRS 6, 7): pushes the local outbox to the server and
//! applies what the server has that this device lacks.

mod api;
mod credentials;
mod engine;
mod error;
mod scheduler;
mod sessions;
#[cfg(windows)]
mod windows_credentials;

pub use api::{Api, HttpApi, server_url};
pub use credentials::{CredentialStore, MemoryCredentials};
pub use engine::{Engine, Handover, Summary};
pub use error::{Error, Failure, Result};
pub use scheduler::{Scheduler, Status, Timing};
pub use sessions::{Guarded, Sessions, TakeOver};
#[cfg(windows)]
pub use windows_credentials::WindowsCredentials;
