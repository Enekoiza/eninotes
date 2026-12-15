//! The main window drawn with Slint: notebooks, cards and the open note.
mod common;

use std::time::Duration;

use common::{TestStore, body_of, sql};
use eninotes_core::note::{MAX_BODY_BYTES, MAX_TITLE_CHARS};
use eninotes_desktop::{app::App, slint_ui::SlintApp, strings};
use i_slint_backend_testing::ElementHandle;
use jiff::tz::TimeZone;
use slint::{
    ComponentHandle, Model,
    platform::{PointerEventButton, WindowEvent, WindowEventDispatchResult},
};

/// The app on a store with three notes in the Inbox and one more notebook.
fn shell() -> (SlintApp, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Tercera", "Texto de la **tercera**.");
    test.note(inbox, "Segunda", "Texto de la segunda.");
    test.note(inbox, "Primera", "# Apartado\n\nTexto con `código`.");
    test.store.create_notebook("Casa").unwrap();
    let TestStore { store, dir, .. } = test;
    let app = App::new(store)
        .expect("load the store")
        .with_time_zone(TimeZone::UTC);
    (SlintApp::new(app).expect("the window"), dir)
}

fn card_titles(shell: &SlintApp) -> Vec<String> {
    shell
        .window()
        .get_cards()
        .iter()
        .map(|card| card.title.to_string())
        .collect()
}

#[test]
fn main_window_shows_notebooks_and_cards() {
    let (shell, _dir) = shell();
    let window = shell.window();
    let names: Vec<_> = window
        .get_notebooks()
        .iter()
        .map(|row| row.name.to_string())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"Casa".to_owned()));
    assert_eq!(card_titles(&shell), ["Primera", "Segunda", "Tercera"]);
    assert!(!window.get_note_open());
}

#[test]
fn opening_a_card_shows_the_note() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    let window = shell.window();
    assert!(window.get_note_open());
    assert_eq!(window.get_note_title(), "Segunda");
    assert_eq!(window.get_note_body(), "Texto de la segunda.");
    assert!(window.get_cards().row_data(1).unwrap().selected);
}

#[test]
fn a_new_note_opens_empty_on_the_board() {
    let (shell, _dir) = shell();
    shell.window().invoke_new_note();
    let window = shell.window();
    assert!(window.get_note_open());
    assert_eq!(window.get_note_title(), "");
    assert_eq!(window.get_cards().row_count(), 4);
}

#[test]
fn choosing_another_notebook_shows_its_notes() {
    let (shell, _dir) = shell();
    let window = shell.window();
    let casa = window
        .get_notebooks()
        .iter()
        .position(|row| row.name == "Casa")
        .expect("the notebook") as i32;
    window.invoke_select_notebook(casa);
    assert_eq!(window.get_heading(), "Casa");
    assert_eq!(window.get_cards().row_count(), 0);
}

#[test]
fn typing_is_saved_after_a_pause() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited("Cambiado".into());
    assert_eq!(body_of(dir.path(), "Segunda"), "Texto de la segunda.");
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert_eq!(body_of(dir.path(), "Segunda"), "Cambiado");
}

#[test]
fn the_preview_can_be_chosen_and_left() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(0);
    shell.window().invoke_show_preview(true);
    assert!(shell.window().get_preview());
    shell.window().invoke_show_preview(false);
    assert!(!shell.window().get_preview());
}

#[test]
fn the_search_box_keeps_what_is_typed() {
    let (shell, _dir) = shell();
    shell.window().invoke_query_edited("tercera".into());
    assert_eq!(shell.window().get_query(), "tercera");
}

fn close(shell: &SlintApp) -> WindowEventDispatchResult {
    shell
        .window()
        .window()
        .dispatch_event_with_result(WindowEvent::CloseRequested)
        .unwrap()
}

#[test]
fn a_kept_capture_draft_does_not_keep_the_window_open() {
    i_slint_backend_testing::init_no_event_loop();
    let test = TestStore::new();
    test.store.set_setting("capture_body", "Borrador").unwrap();
    let TestStore { store, dir, clock } = test;
    let app = App::new(store).expect("load the store");
    let shell = SlintApp::new(app).expect("the window");
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
    drop(shell);
    let store = TestStore::at(dir, clock).store;
    assert_eq!(
        store.setting("capture_body").unwrap().as_deref(),
        Some("Borrador")
    );
}

#[test]
fn closing_saves_what_was_typed() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited("Cambiado".into());
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
    assert_eq!(body_of(dir.path(), "Segunda"), "Cambiado");
}

/// Makes every write of a body fail.
const FULL_DISK: &str = "CREATE TRIGGER full_disk BEFORE UPDATE OF body ON notes
     BEGIN SELECT RAISE(ABORT, 'disk full'); END";

/// A shell with the second note edited while its body cannot be written.
fn unwritable() -> (SlintApp, tempfile::TempDir) {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    sql(dir.path(), FULL_DISK);
    shell.window().invoke_body_edited("Cambiado".into());
    (shell, dir)
}

#[test]
fn closing_when_the_note_cannot_be_written_asks_once() {
    let (shell, _dir) = unwritable();
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    assert!(shell.window().get_close_refused());
    assert_eq!(
        shell.window().get_labels().close_unsaved,
        strings::CLOSE_UNSAVED
    );
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
}

#[test]
fn typing_after_a_refused_close_asks_again() {
    let (shell, _dir) = unwritable();
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    shell
        .window()
        .invoke_body_edited("Cambiado otra vez".into());
    assert!(!shell.window().get_close_refused());
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
}

#[test]
fn closing_again_once_it_can_be_written_saves_and_closes() {
    let (shell, dir) = unwritable();
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    sql(dir.path(), "DROP TRIGGER full_disk");
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
    assert_eq!(body_of(dir.path(), "Segunda"), "Cambiado");
}

#[test]
fn the_warning_goes_once_a_retry_saves_the_note() {
    let (shell, dir) = unwritable();
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    sql(dir.path(), "DROP TRIGGER full_disk");
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    assert_eq!(body_of(dir.path(), "Segunda"), "Cambiado");
    assert!(!shell.window().get_close_refused());
}

#[test]
fn a_failing_retry_keeps_the_warning() {
    let (shell, dir) = unwritable();
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    shell.render();
    assert_eq!(body_of(dir.path(), "Segunda"), "Texto de la segunda.");
    assert!(shell.window().get_close_refused());
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
}

#[test]
fn a_refused_close_brings_back_a_minimised_window() {
    let (shell, _dir) = unwritable();
    shell.window().window().set_minimized(true);
    assert_eq!(close(&shell), WindowEventDispatchResult::Rejected);
    assert!(!shell.window().window().is_minimized());
}

#[test]
fn closing_the_app_tells_whether_the_note_was_saved() {
    let (shell, _dir) = unwritable();
    let mut saved = true;
    shell.change(|app| saved = app.close());
    assert!(!saved);
}

#[test]
fn closing_the_app_tells_when_everything_was_saved() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited("Cambiado".into());
    let mut saved = false;
    shell.change(|app| saved = app.close());
    assert!(saved);
}

#[test]
fn an_idle_tick_does_not_redraw() {
    let (shell, _dir) = shell();
    shell.window().set_heading("centinela".into());
    shell.tick();
    assert_eq!(shell.window().get_heading(), "centinela");
}

#[test]
fn a_save_on_tick_is_shown_on_its_card() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited("Cambiado".into());
    std::thread::sleep(Duration::from_millis(1100));
    shell.tick();
    let card = shell
        .window()
        .get_cards()
        .iter()
        .find(|card| card.title == "Segunda")
        .expect("the card");
    assert!(card.excerpt.contains("Cambiado"));
}

#[test]
fn the_preview_is_not_rebuilt_when_the_note_is_unchanged() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(0);
    shell.window().invoke_show_preview(true);
    let sentinel = slint::StyledText::from_plain_text("centinela");
    shell.window().set_preview_text(sentinel.clone());
    shell.render();
    assert_eq!(shell.window().get_preview_text(), sentinel);
    shell.window().invoke_body_edited("Otro".into());
    assert_ne!(shell.window().get_preview_text(), sentinel);
}

/// A shell with the second note open, edited to be far taller than the window.
fn long_note() -> (SlintApp, tempfile::TempDir) {
    let (shell, dir) = shell();
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1100., 700.));
    shell.window().invoke_open_card(1);
    shell
        .window()
        .invoke_body_edited("Una línea más.\n".repeat(300).into());
    (shell, dir)
}

fn body_field(shell: &SlintApp) -> ElementHandle {
    ElementHandle::find_by_accessible_label(shell.window(), strings::BODY_FIELD)
        .next()
        .expect("the body field")
}

/// A quick press, drag up by 200 px and release, starting 300 px below `top`.
fn quick_drag_up(shell: &SlintApp, top: slint::LogicalPosition) {
    let window = shell.window().window();
    let from = slint::LogicalPosition::new(top.x + 20., top.y + 300.);
    let to = slint::LogicalPosition::new(top.x + 20., top.y + 100.);
    window.dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerMoved { position: to });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: to,
        button: PointerEventButton::Left,
    });
}

fn preview_content(shell: &SlintApp) -> ElementHandle {
    ElementHandle::find_by_element_id(shell.window(), "NotePanel::preview-content")
        .next()
        .expect("the preview")
}

#[test]
fn a_long_note_scrolls_in_the_panel() {
    let (shell, _dir) = long_note();
    let field = body_field(&shell);
    assert!(field.size().height > 700.);
    let top = field.absolute_position();
    shell
        .window()
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(top.x + 20., top.y + 20.),
            delta_x: 0.,
            delta_y: -400.,
        });
    assert!(field.absolute_position().y < top.y);
}

#[test]
fn a_quick_drag_in_a_long_note_selects_instead_of_scrolling() {
    let (shell, _dir) = long_note();
    let field = body_field(&shell);
    let top = field.absolute_position();
    quick_drag_up(&shell, top);
    assert_eq!(field.absolute_position().y, top.y);
    let before = shell.window().get_note_body();
    let window = shell.window().window();
    window.dispatch_event(WindowEvent::KeyPressed { text: "x".into() });
    window.dispatch_event(WindowEvent::KeyReleased { text: "x".into() });
    let after = shell.window().get_note_body();
    assert!(
        after.len() < before.len() && after.contains('x'),
        "the dragged-over text was not selected"
    );
}

#[test]
fn a_long_note_scrolls_in_the_preview() {
    let (shell, _dir) = long_note();
    shell.window().invoke_show_preview(true);
    let content = preview_content(&shell);
    assert!(content.size().height > 700.);
    let top = content.absolute_position();
    shell
        .window()
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(top.x + 20., top.y + 20.),
            delta_x: 0.,
            delta_y: -400.,
        });
    assert!(content.absolute_position().y < top.y);
}

/// The selection of `StyledText` cannot be observed with the testing backend.
#[test]
fn a_quick_drag_in_the_preview_does_not_scroll() {
    let (shell, _dir) = long_note();
    shell.window().invoke_show_preview(true);
    let content = preview_content(&shell);
    let top = content.absolute_position();
    quick_drag_up(&shell, top);
    assert_eq!(content.absolute_position().y, top.y);
}

#[test]
fn the_caret_stays_in_sight_at_the_end_of_a_long_note() {
    let (shell, _dir) = long_note();
    let field = body_field(&shell);
    let top = field.absolute_position();
    let at = slint::LogicalPosition::new(top.x + 20., top.y + 20.);
    let window = shell.window().window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at,
        button: PointerEventButton::Left,
    });
    let end = i32::try_from(shell.window().get_note_body().len()).unwrap();
    field.set_accessible_selection_offsets(end, end);
    assert!(field.absolute_position().y < top.y);
}

#[test]
fn a_body_over_the_limit_is_not_taken() {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    // Over the limit in bytes, under it in characters.
    let large = "é".repeat(MAX_BODY_BYTES / 2 + 1);
    shell.window().set_note_body(large.clone().into());
    shell.window().invoke_body_edited(large.into());
    assert_eq!(shell.window().get_note_body(), "Texto de la segunda.");
    assert_eq!(close(&shell), WindowEventDispatchResult::Accepted);
    assert_eq!(body_of(dir.path(), "Segunda"), "Texto de la segunda.");
}

#[test]
fn a_long_title_is_cut_to_the_limit() {
    let (shell, _dir) = shell();
    shell.window().invoke_open_card(1);
    shell
        .window()
        .invoke_title_edited("é".repeat(MAX_TITLE_CHARS + 5).into());
    assert_eq!(shell.window().get_note_title(), "é".repeat(MAX_TITLE_CHARS));
}
