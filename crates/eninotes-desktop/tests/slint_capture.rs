//! The quick capture of the Slint window.
mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{
    TestClock, TestStore, body_of,
    shell::{element, press, select, shell, shell_on},
    sql,
};
use eninotes_core::note::{MAX_BODY_BYTES, WARN_BODY_BYTES};
use eninotes_desktop::{app::App, slint_ui::SlintApp, strings};
use i_slint_backend_testing::ElementHandle;
use slint::{
    ComponentHandle, Model,
    platform::{Key, WindowEvent, WindowEventDispatchResult},
};

/// What the global hotkey does, then one tick.
fn press_hotkey(shell: &SlintApp) {
    shell.change(|app| app.capture_signal().store(true, Ordering::SeqCst));
    shell.tick();
}

fn capturing(shell: &SlintApp) -> bool {
    ElementHandle::find_by_accessible_label(shell.window(), strings::CAPTURE_BODY_FIELD)
        .next()
        .is_some()
}

#[test]
fn the_signal_opens_the_capture() {
    let (shell, _dir) = shell();
    assert!(!capturing(&shell));
    press_hotkey(&shell);
    assert!(capturing(&shell));
    element(&shell, strings::CAPTURE_TITLE_FIELD);
}

#[test]
fn capture_saves_to_inbox() {
    let (shell, dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "idea");
    press(&shell, &[Key::Control], Key::Return);

    assert!(!capturing(&shell));
    assert_eq!(shell.window().get_cards().row_count(), 4);
    assert_eq!(body_of(dir.path(), ""), "idea");
}

#[test]
fn escape_discards() {
    let (shell, _dir) = shell();
    press_hotkey(&shell);
    assert!(capturing(&shell));
    press(&shell, &[], "nada");
    press(&shell, &[], Key::Escape);

    assert!(!capturing(&shell));
    assert_eq!(shell.window().get_cards().row_count(), 3);
}

#[test]
fn the_buttons_save_and_discard() {
    let (shell, dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "con el botón");
    select(&shell, strings::SAVE);
    assert_eq!(body_of(dir.path(), ""), "con el botón");

    press_hotkey(&shell);
    press(&shell, &[], "nada");
    select(&shell, strings::CANCEL);
    assert!(!capturing(&shell));
    assert_eq!(shell.window().get_cards().row_count(), 4);
}

#[test]
fn a_minimised_window_goes_back_after_capturing() {
    let (shell, _dir) = shell();
    shell.window().window().set_minimized(true);
    press_hotkey(&shell);
    assert!(!shell.window().window().is_minimized());
    press(&shell, &[], Key::Escape);
    assert!(shell.window().window().is_minimized());
}

#[test]
fn a_capture_that_cannot_be_written_stays_open() {
    let (shell, dir) = shell();
    sql(
        dir.path(),
        "CREATE TRIGGER full_disk BEFORE INSERT ON notes
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    press_hotkey(&shell);
    press(&shell, &[], "idea");
    press(&shell, &[Key::Control], Key::Return);

    assert!(capturing(&shell));
    assert_eq!(shell.window().get_cards().row_count(), 3);
}

#[test]
fn hotkey_failure_shows_a_plain_message() {
    let (shell, _dir) = shell();
    shell.change(|app| app.hotkey_failed());
    assert_eq!(shell.window().get_error(), strings::HOTKEY_UNAVAILABLE);
}

/// The draft left by a shell that is gone, and a new shell on the same store.
fn restart(shell: SlintApp, dir: tempfile::TempDir) -> (Option<String>, SlintApp) {
    drop(shell);
    let TestStore { store, dir, .. } = TestStore::at(dir, TestClock::new());
    let draft = store.setting("capture_body").unwrap();
    // The folder has to outlive the shell, which the test does not look into.
    std::mem::forget(dir);
    let app = App::new(store).expect("load the store");
    (draft, SlintApp::new(app).expect("the window"))
}

#[test]
fn a_capture_survives_the_app_dying() {
    let (shell, dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "a");
    shell.tick();
    press(&shell, &[], " medias");
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();

    let (draft, shell) = restart(shell, dir);

    assert_eq!(draft.as_deref(), Some("a medias"));
    assert!(capturing(&shell));
    assert_eq!(shell.window().get_capture_body(), "a medias");
}

/// Types a capture, ends it with `key` and starts the app again.
fn ended_with(modifiers: &[Key], key: Key) {
    let (shell, dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "hecha");
    shell.tick();
    let mut draft = None;
    shell.change(|app| draft = app.store().setting("capture_body").unwrap());
    assert_eq!(draft.as_deref(), Some("hecha"));
    press(&shell, modifiers, key);

    let (_, shell) = restart(shell, dir);

    assert!(!capturing(&shell));
}

#[test]
fn a_saved_capture_does_not_come_back() {
    ended_with(&[Key::Control], Key::Return);
}

#[test]
fn a_discarded_capture_does_not_come_back() {
    ended_with(&[], Key::Escape);
}

#[test]
fn a_capture_near_the_limit_says_so() {
    let test = TestStore::new();
    let long = "x".repeat(WARN_BODY_BYTES);
    test.store.set_setting("capture_body", &long).unwrap();
    let (shell, _dir) = shell_on(test);

    element(&shell, strings::BODY_NEAR_LIMIT);
}

#[test]
fn a_capture_over_the_limit_is_not_taken() {
    let (shell, _dir) = shell();
    press_hotkey(&shell);
    let large = "a".repeat(MAX_BODY_BYTES + 1);
    shell
        .window()
        .invoke_capture_edited("".into(), large.into());

    assert_eq!(shell.window().get_capture_body(), "");
    element(&shell, strings::BODY_FULL);
}

fn close(shell: &SlintApp) -> WindowEventDispatchResult {
    shell
        .window()
        .window()
        .dispatch_event_with_result(WindowEvent::CloseRequested)
        .unwrap()
}

#[test]
fn closing_keeps_a_capture_with_text() {
    let (shell, _dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "idea");
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    assert!(capturing(&shell));

    press(&shell, &[], Key::Escape);
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
}

#[test]
fn closing_with_an_empty_capture_closes() {
    let (shell, _dir) = shell();
    press_hotkey(&shell);
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
}

#[test]
fn closing_highlights_save_and_cancel() {
    let (shell, _dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "idea");
    assert!(!shell.window().get_capture_highlight());

    close(&shell);
    assert!(shell.window().get_capture_highlight());
    // It blinks: off in the second phase, then lit for good.
    std::thread::sleep(Duration::from_millis(400));
    shell.tick();
    assert!(!shell.window().get_capture_highlight());
    std::thread::sleep(Duration::from_millis(1700));
    shell.tick();
    assert!(shell.window().get_capture_highlight());

    press(&shell, &[], Key::Escape);
    press_hotkey(&shell);
    assert!(!shell.window().get_capture_highlight());
}

#[test]
fn closing_while_minimised_brings_the_capture_back() {
    let (shell, _dir) = shell();
    press_hotkey(&shell);
    press(&shell, &[], "idea");
    shell.window().window().set_minimized(true);
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    assert!(!shell.window().window().is_minimized());
    assert!(capturing(&shell));
}

#[test]
fn a_capture_that_cannot_be_written_leaves_no_empty_note() {
    let (shell, dir) = shell();
    // The note is inserted empty first: only a body makes the write fail.
    sql(
        dir.path(),
        "CREATE TRIGGER full_disk BEFORE INSERT ON notes WHEN NEW.body <> ''
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    sql(
        dir.path(),
        "CREATE TRIGGER full_disk_update BEFORE UPDATE OF body ON notes WHEN NEW.body <> ''
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    press_hotkey(&shell);
    press(&shell, &[], "idea");
    for _ in 0..2 {
        press(&shell, &[Key::Control], Key::Return);
    }

    assert!(capturing(&shell));
    assert_eq!(shell.window().get_cards().row_count(), 3);
    shell.tick();
    assert_eq!(shell.window().get_cards().row_count(), 3);
}

#[test]
fn closing_anyway_still_keeps_a_capture() {
    let (shell, dir) = shell();
    shell.window().show().expect("the window");
    shell.window().invoke_open_card(1);
    sql(
        dir.path(),
        "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    shell.window().invoke_body_edited("uno".into());
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    shell.window().invoke_dialog_accept_pressed();

    press_hotkey(&shell);
    press(&shell, &[], "idea");
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    assert!(capturing(&shell));
    assert!(!shell.window().get_dialog_open());
}
