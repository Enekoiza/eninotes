//! Where the refresh token lives between runs (FR-SY-01).

use std::sync::Mutex;

use crate::Result;

/// The place a device keeps its refresh token. On Windows that is the
/// Credential Manager; tests use memory.
pub trait CredentialStore {
    fn load(&self) -> Result<Option<String>>;
    fn save(&self, refresh_token: &str) -> Result<()>;
    fn clear(&self) -> Result<()>;
}

#[derive(Default)]
pub struct MemoryCredentials(Mutex<Option<String>>);

impl CredentialStore for MemoryCredentials {
    fn load(&self) -> Result<Option<String>> {
        Ok(self.0.lock().expect("not poisoned").clone())
    }

    fn save(&self, refresh_token: &str) -> Result<()> {
        *self.0.lock().expect("not poisoned") = Some(refresh_token.to_owned());
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        *self.0.lock().expect("not poisoned") = None;
        Ok(())
    }
}
