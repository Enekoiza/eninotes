//! Which sign-in is the live one. A sign-in runs on a thread of its own, so
//! by the time it finishes the user may have signed out or tried again; its
//! credential store is then cut off, so that it cannot bring back a token
//! that was cleared.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{CredentialStore, Error, Result};

#[derive(Default)]
struct State {
    current: u64,
    attempt: u64,
}

/// The number of the current session; each sign-in and sign-out moves it on.
///
/// Nothing that locks `Sessions` (a `Guarded` store, `is_current`) may be
/// called while a `TakeOver` is held.
#[derive(Clone, Default)]
pub struct Sessions(Arc<Mutex<State>>);

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn current(&self) -> u64 {
        self.lock().current
    }

    pub fn is_current(&self, session: u64) -> bool {
        self.current() == session
    }

    /// Starts a new session, which ends every earlier one.
    pub fn begin(&self) -> u64 {
        let mut state = self.lock();
        state.current += 1;
        state.current
    }

    /// Starts a new session only if `expected` is still the current one: a
    /// sign-out or another sign-in since then wins.
    pub fn begin_after(&self, expected: u64) -> Option<u64> {
        let mut state = self.lock();
        if state.current != expected {
            return None;
        }
        state.current += 1;
        Some(state.current)
    }

    /// Starts a sign-in attempt; every earlier one can no longer take over.
    pub fn new_attempt(&self) -> u64 {
        let mut state = self.lock();
        state.attempt += 1;
        state.attempt
    }

    /// Holds off every sign-in and sign-out until the returned turn is dropped
    /// or begins the new session. Only if `expected` is still the current
    /// session and `attempt` the latest attempt.
    pub fn take_over(&self, expected: u64, attempt: u64) -> Option<TakeOver<'_>> {
        let state = self.lock();
        (state.current == expected && state.attempt == attempt).then_some(TakeOver(state))
    }

    /// Ends the current session and runs `clear` before anything else can
    /// save a token.
    pub fn end(&self, clear: impl FnOnce()) {
        let mut state = self.lock();
        state.current += 1;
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

/// The right to start the next session, with every other sign-in and
/// sign-out held off.
pub struct TakeOver<'a>(MutexGuard<'a, State>);

impl TakeOver<'_> {
    /// Starts the new session, which ends the one that was running.
    pub fn begin(mut self) -> u64 {
        self.0.current += 1;
        self.0.current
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
        let state = self.sessions.lock();
        if state.current != self.session {
            return Err(Error::NotSignedIn);
        }
        self.inner.save(refresh_token)
    }

    fn clear(&self) -> Result<()> {
        let state = self.sessions.lock();
        if state.current != self.session {
            return Ok(());
        }
        self.inner.clear()
    }
}
