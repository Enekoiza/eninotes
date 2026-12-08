//! The refresh token in the Windows Credential Manager (FR-SY-01).
#![cfg(windows)]

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use eninotes_sync::{CredentialStore, WindowsCredentials};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A service name of its own, also among tests running at once, so that a test
/// never touches a real sign-in.
fn credentials() -> WindowsCredentials {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    WindowsCredentials::new(&format!("eninotes-test-{}-{nanos}-{n}", std::process::id()))
}

#[test]
fn nothing_is_stored_until_a_token_is_saved() {
    assert_eq!(credentials().load().unwrap(), None);
}

#[test]
fn a_saved_token_is_read_back_and_replaced_by_the_next_one() {
    let store = credentials();
    store.save("primero").unwrap();
    assert_eq!(store.load().unwrap().as_deref(), Some("primero"));
    store.save("segundo").unwrap();
    assert_eq!(store.load().unwrap().as_deref(), Some("segundo"));
    store.clear().unwrap();
}

#[test]
fn clearing_removes_the_token_and_clearing_again_is_fine() {
    let store = credentials();
    store.save("token").unwrap();
    store.clear().unwrap();
    assert_eq!(store.load().unwrap(), None);
    store.clear().unwrap();
}
