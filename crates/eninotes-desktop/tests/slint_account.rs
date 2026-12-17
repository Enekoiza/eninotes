//! Signing in and out, and the devices of the account, in the Slint window.

mod common;

use common::{
    TestStore,
    shell::{activate, element, retype, shell_with, shown, type_into},
    sync_fake::{Fake, two_devices},
};
use eninotes_desktop::{
    slint_ui::SlintApp,
    strings,
    sync::{DeviceRequest, SignInError},
};
use eninotes_sync::{Failure, Status};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use jiff::{Timestamp, tz::TimeZone};

fn with_sync(fake: &Fake) -> (SlintApp, tempfile::TempDir) {
    let service = fake.clone();
    shell_with(TestStore::new(), move |app| {
        app.with_sync(Box::new(service))
    })
}

fn fill_in(shell: &SlintApp) {
    type_into(shell, strings::SERVER_URL, "https://notas.example.com");
    type_into(shell, strings::EMAIL, "yo@example.com");
    type_into(shell, strings::PASSWORD, "secreto");
    type_into(shell, strings::DEVICE_NAME, "Portátil");
}

fn enabled(shell: &SlintApp, label: &str) -> bool {
    element(shell, label).accessible_enabled() != Some(false)
}

#[test]
fn signing_in_sends_what_was_typed() {
    let fake = Fake::default();
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::SIGN_IN);
    assert!(!enabled(&shell, strings::SIGN_IN_BUTTON));

    fill_in(&shell);
    activate(&shell, strings::SIGN_IN_BUTTON);

    let sent = fake.with(|s| s.sign_ins.clone());
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].server_url, "https://notas.example.com");
    assert_eq!(sent[0].email, "yo@example.com");
    assert_eq!(sent[0].password, "secreto");
    assert_eq!(sent[0].device_name, "Portátil");
    // It worked: the dialog is gone and the bar offers to sync.
    shell.tick();
    assert!(!shown(&shell, strings::SIGN_IN_BUTTON));
    assert!(shown(&shell, strings::SYNC_NOW));
}

#[test]
fn a_refused_sign_in_says_why_and_keeps_the_dialog() {
    let fake = Fake::default();
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::SIGN_IN);
    fill_in(&shell);
    // The dialog stays after a refusal, so one window can try every one.
    for (error, message) in [
        (
            (|| SignInError::Rejected) as fn() -> SignInError,
            strings::SIGN_IN_REFUSED.to_owned(),
        ),
        (|| SignInError::Offline, strings::SIGN_IN_OFFLINE.to_owned()),
        (
            || SignInError::Failed(Failure::Store),
            strings::sign_in_failed(Failure::Store),
        ),
        (
            || SignInError::Failed(Failure::Credentials),
            strings::sign_in_failed(Failure::Credentials),
        ),
        (
            || SignInError::Replaced,
            strings::SIGN_IN_REPLACED.to_owned(),
        ),
    ] {
        fake.with(|s| s.sign_in_error = Some(error));
        activate(&shell, strings::SIGN_IN_BUTTON);
        shell.tick();
        assert!(shown(&shell, &message), "missing {message}");
        assert!(shown(&shell, strings::SIGN_IN_BUTTON));
    }
}

#[test]
fn the_dialog_cannot_send_twice() {
    let fake = Fake::default();
    fake.with(|s| s.hold = true);
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::SIGN_IN);
    fill_in(&shell);
    activate(&shell, strings::SIGN_IN_BUTTON);
    shell.tick();

    assert!(!enabled(&shell, strings::SIGNING_IN));
    assert!(!enabled(&shell, strings::CANCEL));
    activate(&shell, strings::SIGNING_IN);
    assert_eq!(fake.with(|s| s.sign_ins.len()), 1);
}

#[test]
fn a_held_sign_in_finishes_once_it_is_answered() {
    let fake = Fake::default();
    fake.with(|s| s.hold = true);
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::SIGN_IN);
    fill_in(&shell);
    activate(&shell, strings::SIGN_IN_BUTTON);
    shell.tick();
    assert!(shown(&shell, strings::SIGNING_IN));

    fake.with(|s| s.hold = false);
    shell.tick();

    assert!(!shown(&shell, strings::SIGNING_IN));
    assert!(shown(&shell, strings::SYNC_NOW));
}

#[test]
fn an_http_address_is_refused_before_contacting_the_server() {
    let fake = Fake::default();
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::SIGN_IN);
    fill_in(&shell);
    type_into(&shell, strings::SERVER_URL, "x");
    retype(&shell, strings::SERVER_URL, "http://notas.example.com");
    activate(&shell, strings::SIGN_IN_BUTTON);
    shell.tick();

    assert!(shown(&shell, strings::SIGN_IN_INSECURE));
    assert!(fake.with(|s| s.sign_ins.is_empty()));
}

#[test]
fn failures_read_in_spanish() {
    assert_eq!(
        strings::sync_error(Failure::Rejected(409)),
        "Error de sincronización: el servidor ha rechazado la petición (código 409)"
    );
    assert_eq!(
        strings::sign_in_failed(Failure::Store),
        "No se ha podido iniciar sesión: no se han podido leer o guardar las notas en este equipo"
    );
}

#[test]
fn signing_out_offers_to_sign_in() {
    let fake = Fake::signed_in(Status::Synced);
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::SIGN_OUT);
    assert_eq!(fake.with(|s| s.signed_out), 1);
    assert!(shown(&shell, strings::SIGN_IN));
    assert!(!shown(&shell, strings::SYNC_NOW));
}

fn buttons(shell: &SlintApp, label: &str) -> usize {
    ElementHandle::find_by_accessible_label(shell.window(), label)
        .filter(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .count()
}

#[test]
fn devices_are_listed_and_only_another_can_be_revoked() {
    let fake = two_devices();
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::DEVICES);
    assert!(shown(&shell, strings::DEVICES_LOADING));
    shell.tick();

    let seen = Timestamp::from_second(1_790_000_000).unwrap().to_string();
    let seen = strings::date_time(&seen, &TimeZone::UTC);
    let this_pc = format!("Sobremesa · {seen} · {}", strings::THIS_DEVICE);
    assert!(shown(&shell, &this_pc));
    assert!(shown(&shell, &format!("Portátil · {seen}")));
    assert_eq!(buttons(&shell, strings::REVOKE_DEVICE), 1);
    assert_eq!(
        fake.with(|s| s.device_requests.clone()),
        [DeviceRequest::Load]
    );
    activate(&shell, strings::CLOSE);
    assert!(!shown(&shell, &this_pc));
}

#[test]
fn revoking_asks_first() {
    let fake = two_devices();
    let (shell, _dir) = with_sync(&fake);
    activate(&shell, strings::DEVICES);
    shell.tick();

    activate(&shell, strings::REVOKE_DEVICE);
    assert_eq!(fake.with(|s| s.device_requests.len()), 1);
    // Cancelling goes back to the list, not out of it.
    activate(&shell, strings::CANCEL);
    assert_eq!(buttons(&shell, strings::REVOKE_DEVICE), 1);

    activate(&shell, strings::REVOKE_DEVICE);
    activate(&shell, strings::REVOKE_DEVICE_CONFIRM);
    assert_eq!(
        fake.with(|s| s.device_requests.last().cloned()),
        Some(DeviceRequest::Revoke("b".into()))
    );
}
