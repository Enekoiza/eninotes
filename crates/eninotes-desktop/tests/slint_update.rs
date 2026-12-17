//! Offering a new version and installing it, in the Slint window.

mod common;

use common::{
    TestStore,
    shell::{activate, select, shell_with, shown, type_into},
    update_fake::{Fake, Now},
};
use eninotes_desktop::{slint_ui::SlintApp, strings, update::UpdateState};

fn with_updates(test: TestStore, fake: &Fake) -> (SlintApp, tempfile::TempDir) {
    let (service, source) = (fake.clone(), Now::new().source());
    shell_with(test, move |app| app.with_updates(Box::new(service), source))
}

fn available() -> UpdateState {
    UpdateState::Available {
        version: "0.2.0".into(),
    }
}

#[test]
fn an_available_update_is_announced() {
    let fake = Fake::in_state(UpdateState::Idle);
    let (shell, _dir) = with_updates(TestStore::new(), &fake);
    assert!(!shown(&shell, strings::UPDATE_INSTALL));

    fake.with(|s| s.state = available());
    shell.tick();

    assert!(shown(&shell, &strings::update_available("0.2.0")));
    assert!(shown(&shell, strings::UPDATE_INSTALL));
}

#[test]
fn a_failed_install_can_be_retried() {
    let fake = Fake::in_state(UpdateState::Failed);
    let (shell, _dir) = with_updates(TestStore::new(), &fake);
    assert!(shown(&shell, strings::UPDATE_FAILED));

    activate(&shell, strings::UPDATE_RETRY);

    assert_eq!(fake.with(|s| s.installs), 1);
    assert!(shown(&shell, strings::UPDATE_INSTALLING));
}

#[test]
fn installing_saves_first() {
    let test = TestStore::new();
    test.note(test.inbox(), "Abierta", "");
    let fake = Fake::in_state(available());
    let (shell, dir) = with_updates(test, &fake);
    fake.with(|s| s.db = Some(dir.path().to_owned()));
    select(&shell, "Abierta");
    type_into(&shell, strings::BODY_FIELD, "tecleado");

    activate(&shell, strings::UPDATE_INSTALL);
    assert_eq!(fake.with(|s| s.installs), 1);
    // The download has finished.
    fake.with(|s| s.state = UpdateState::ReadyToInstall);
    shell.tick();

    assert_eq!(
        fake.with(|s| s.body_at_finish.clone()).as_deref(),
        Some("tecleado")
    );
}
