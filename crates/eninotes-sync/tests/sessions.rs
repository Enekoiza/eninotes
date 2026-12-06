//! A sign-in that has been left behind must not touch the credential store.

use eninotes_sync::{CredentialStore, Error, MemoryCredentials, Sessions};

#[test]
fn an_ended_session_can_no_longer_save_load_or_clear_its_token() {
    let sessions = Sessions::default();
    let store = std::sync::Arc::new(MemoryCredentials::default());
    let first = sessions.begin();
    let old = sessions.guard(first, SharedCredentials(store.clone()));
    old.save("kept").unwrap();

    sessions.end(|| store.clear().unwrap());
    assert!(!sessions.is_current(first));
    assert!(matches!(old.save("late"), Err(Error::NotSignedIn)));
    assert_eq!(store.load().unwrap(), None);

    // Another session saved something meanwhile.
    let second = sessions.begin();
    let current = sessions.guard(second, SharedCredentials(store.clone()));
    current.save("new").unwrap();
    assert_eq!(old.load().unwrap(), None);
    old.clear().unwrap();
    assert_eq!(store.load().unwrap().as_deref(), Some("new"));
}

#[test]
fn a_new_session_saves_normally() {
    let sessions = Sessions::default();
    let store = std::sync::Arc::new(MemoryCredentials::default());
    let session = sessions.begin();
    let guarded = sessions.guard(session, SharedCredentials(store.clone()));
    guarded.save("token").unwrap();
    assert_eq!(guarded.load().unwrap().as_deref(), Some("token"));
    assert_eq!(sessions.current(), session);
    guarded.clear().unwrap();
    assert_eq!(store.load().unwrap(), None);
}

#[test]
fn a_session_begins_after_another_only_if_that_one_is_still_current() {
    let sessions = Sessions::default();
    let session = sessions.begin();
    assert_eq!(sessions.begin_after(session), Some(session + 1));
    sessions.end(|| {});
    assert_eq!(sessions.begin_after(session + 1), None);
}

struct SharedCredentials(std::sync::Arc<MemoryCredentials>);

impl CredentialStore for SharedCredentials {
    fn load(&self) -> eninotes_sync::Result<Option<String>> {
        self.0.load()
    }
    fn save(&self, refresh_token: &str) -> eninotes_sync::Result<()> {
        self.0.save(refresh_token)
    }
    fn clear(&self) -> eninotes_sync::Result<()> {
        self.0.clear()
    }
}

#[test]
fn a_newer_attempt_stops_an_older_one_from_taking_over() {
    let s = Sessions::default();
    let cur = s.current();
    let old = s.new_attempt();
    let new = s.new_attempt();
    assert!(s.take_over(cur, old).is_none());
    let t = s.take_over(cur, new).unwrap();
    assert_eq!(t.begin(), cur + 1);
}
