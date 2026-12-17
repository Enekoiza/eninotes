//! The open note in the Slint window: saving, limits and focus.
mod common;

use std::time::{Duration, Instant};

use common::{
    body_of,
    shell::{press, shell},
    sql,
};
use eninotes_core::note::MAX_BODY_BYTES;
use eninotes_desktop::{slint_ui::SlintApp, strings};

#[test]
fn continuous_typing_is_saved_without_a_pause() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    let started = Instant::now();
    let mut typed = String::new();
    // Never half a second without a key, for longer than the save may wait.
    while started.elapsed() < Duration::from_millis(1500) {
        typed.push('a');
        shell.window().invoke_body_edited(typed.as_str().into());
        shell.tick();
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(body_of(dir.path(), "Segunda").starts_with("aaaa"));
}

#[test]
fn switching_note_saves_what_was_typed() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited("Cambiado".into());
    shell.window().invoke_open_card(0);
    assert_eq!(body_of(dir.path(), "Segunda"), "Cambiado");
}

#[test]
fn a_note_whose_revision_cannot_be_read_does_not_open() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    sql(dir.path(), "DROP TABLE outbox");
    shell.window().invoke_open_card(0);
    assert_eq!(shell.window().get_note_title(), "Segunda");
}

/// A body `short` bytes under the limit, typed into the second note.
fn nearly_full(short: usize) -> (SlintApp, tempfile::TempDir, String) {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    let body = "a".repeat(MAX_BODY_BYTES - short);
    shell.window().invoke_body_edited(body.as_str().into());
    (shell, dir, body)
}

#[test]
fn a_body_near_the_limit_warns() {
    let (shell, _dir, _) = nearly_full(3);
    assert_eq!(shell.window().get_body_warning(), strings::BODY_NEAR_LIMIT);
    assert!(!shell.window().get_body_full());
}

#[test]
fn a_refused_insertion_says_the_note_is_full() {
    let (shell, _dir, body) = nearly_full(3);
    let larger = format!("{body}123456");
    shell.window().invoke_body_edited(larger.into());
    assert_eq!(shell.window().get_body_warning(), strings::BODY_FULL);
    assert!(shell.window().get_body_full());
}

#[test]
fn the_warning_clears_after_deleting() {
    let (shell, _dir, body) = nearly_full(3);
    shell
        .window()
        .invoke_body_edited(format!("{body}123456").into());
    shell.window().invoke_body_edited("corta".into());
    assert_eq!(shell.window().get_body_warning(), "");
    assert!(!shell.window().get_body_full());
}

#[test]
fn another_note_does_not_inherit_the_warning() {
    let (shell, _dir, body) = nearly_full(3);
    shell
        .window()
        .invoke_body_edited(format!("{body}123456").into());
    shell.window().invoke_open_card(0);
    assert_eq!(shell.window().get_body_warning(), "");
}

#[test]
fn a_new_note_takes_typing_in_its_title() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_note();
    press(&shell, &[], "a");
    assert_eq!(shell.window().get_note_title(), "a");
}

#[test]
fn a_new_note_takes_the_focus_from_the_open_one() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_show_preview(true);
    shell.window().invoke_new_note();
    press(&shell, &[], "b");
    assert_eq!(shell.window().get_note_title(), "b");
    shell.window().invoke_new_note();
    press(&shell, &[], "c");
    assert_eq!(shell.window().get_note_title(), "c");
}

#[test]
fn a_failed_save_keeps_the_text() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    sql(
        dir.path(),
        "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    shell.window().invoke_body_edited("uno".into());
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert!(!shell.window().get_error().is_empty());

    // Leaving the note would lose what could not be written.
    shell.window().invoke_open_card(0);
    assert_eq!(shell.window().get_note_title(), "Segunda");

    sql(dir.path(), "DROP TRIGGER full_disk");
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert_eq!(body_of(dir.path(), "Segunda"), "uno");
}

#[test]
fn a_refused_insertion_changes_nothing_that_is_stored() {
    let (shell, dir, body) = nearly_full(3);
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    shell
        .window()
        .invoke_body_edited(format!("{body}123456").into());
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert_eq!(body_of(dir.path(), "Segunda").len(), MAX_BODY_BYTES - 3);

    // What fits is taken.
    shell
        .window()
        .invoke_body_edited(format!("{body}12").into());
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert_eq!(body_of(dir.path(), "Segunda").len(), MAX_BODY_BYTES - 1);
}
