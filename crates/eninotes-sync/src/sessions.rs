//! Which sign-in is the live one. A sign-in runs on a thread of its own, so
//! by the time it finishes the user may have signed out or tried again; its
//! credential store is then cut off, so that it cannot bring back a token
//! that was cleared.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{CredentialStore, Error, Result};

/// The number of the current session; each sign-in and sign-out moves it on.
#[derive(Clone, Default)]
pub struct Sessions(Arc<Mutex<u64>>);

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, u64> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn current(&self) -> u64 {
        *self.lock()
    }

    pub fn is_current(&self, session: u64) -> bool {
        self.current() == session
    }

    /// Starts a new session, which ends every earlier one.
    pub fn begin(&self) -> u64 {
        let mut current = self.lock();
        *current += 1;
        *current
    }

    /// Starts a new session only if `expected` is still the current one: a
    /// sign-out or another sign-in since then wins.
    pub fn begin_after(&self, expected: u64) -> Option<u64> {
        let mut current = self.lock();
        if *current != expected {
            return None;
        }
        *current += 1;
        Some(*current)
    }

    /// Ends the current session and runs `clear` before anything else can
    /// save a token.
    pub fn end(&self, clear: impl FnOnce()) {
        let mut current = self.lock();
        *current += 1;
        clear();
    }

    /// A view of `inner` that only works while `session` is the current one.
    pub fn guard<C>(&self, session: u64, inner: C) -> Guarded<C> {
        Guarded {
            sessions: self.clone(),
            session,
            inner,
        }
    }
}

pub struct Guarded<C> {
    sessions: Sessions,
    session: u64,
    inner: C,
}

impl<C> Guarded<C> {
    pub fn inner(&self) -> &C {
        &self.inner
    }
}

impl<C: CredentialStore> CredentialStore for Guarded<C> {
    fn load(&self) -> Result<Option<String>> {
        if !self.sessions.is_current(self.session) {
            return Ok(None);
        }
        self.inner.load()
    }

    fn save(&self, refresh_token: &str) -> Result<()> {
        let current = self.sessions.lock();
        if *current != self.session {
            return Err(Error::NotSignedIn);
        }
        self.inner.save(refresh_token)
    }

    fn clear(&self) -> Result<()> {
        let current = self.sessions.lock();
        if *current != self.session {
            return Ok(());
        }
        self.inner.clear()
    }
}
