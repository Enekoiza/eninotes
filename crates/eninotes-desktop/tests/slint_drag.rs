//! Cards and notebooks dragged with the pointer.
mod common;

use std::time::Duration;

use common::{
    TestStore,
    shell::{
        card_titles, centre, drag, element, long_sidebar, notebook, notebook_names, press, release,
        shell,
    },
};
use eninotes_desktop::{app::App, slint_ui::SlintApp, strings};
use i_slint_backend_testing::{
    ElementHandle, TestingBackend, TestingBackendOptions, mock_elapsed_time,
};
use slint::{
    ComponentHandle, LogicalPosition,
    platform::{Key, WindowEvent},
};
use tempfile::TempDir;

/// The point of a card that is `side` of its centre: before it or after it.
fn beside(shell: &SlintApp, title: &str, side: f32) -> LogicalPosition {
    let card = element(shell, title);
    let at = centre(&card);
    LogicalPosition::new(at.x + side * card.size().width / 4., at.y)
}

fn drag_onto(shell: &SlintApp, from: &str, to: LogicalPosition) {
    let from = centre(&element(shell, from));
    drag(shell, from, to);
    release(shell, to);
}

/// Shows the notebook again, as it is read from the store.
fn reload(shell: &SlintApp) {
    for name in ["Casa", "Entrada"] {
        let index = notebook_names(shell).iter().position(|n| n == name);
        shell
            .window()
            .invoke_select_notebook(index.expect("the notebook") as i32);
    }
}

#[test]
fn a_dragged_card_is_reordered_and_the_order_kept() {
    let (shell, _dir) = shell();
    let after_last = beside(&shell, "Tercera", 1.);
    drag_onto(&shell, "Primera", after_last);
    assert_eq!(card_titles(&shell), ["Segunda", "Tercera", "Primera"]);
    reload(&shell);
    assert_eq!(card_titles(&shell), ["Segunda", "Tercera", "Primera"]);
}

#[test]
fn a_hole_shows_where_the_card_would_land() {
    let (shell, _dir) = shell();
    let from = centre(&element(&shell, "Primera"));
    let to = beside(&shell, "Tercera", 1.);
    let hole =
        || ElementHandle::find_by_accessible_label(shell.window(), strings::DROP_HERE).count();
    assert_eq!(hole(), 0);
    drag(&shell, from, to);
    assert_eq!(hole(), 1);
    release(&shell, to);
    assert_eq!(hole(), 0);
}

#[test]
fn a_card_dropped_on_a_notebook_moves_to_it() {
    let (shell, _dir) = shell();
    let casa = centre(&element(&shell, "Casa"));
    drag_onto(&shell, "Segunda", casa);
    assert_eq!(card_titles(&shell), ["Primera", "Tercera"]);
    assert_eq!(notebook(&shell, "Casa").unwrap().count, 1);
}

#[test]
fn a_card_dropped_on_a_scrolled_notebook_moves_to_it() {
    let (shell, _dir) = long_sidebar();
    let names = notebook_names(&shell);
    let last = names.last().unwrap();
    shell
        .window()
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: centre(&element(&shell, &names[1])),
            delta_x: 0.,
            delta_y: -100_000.,
        });
    let to = centre(&element(&shell, last));
    drag_onto(&shell, "Segunda", to);
    assert_eq!(card_titles(&shell), ["Primera", "Tercera"]);
    assert_eq!(notebook(&shell, last).unwrap().count, 1);
}

#[test]
fn a_card_dropped_elsewhere_stays_where_it_was() {
    let (shell, _dir) = shell();
    let panel = LogicalPosition::new(1100., 400.);
    drag_onto(&shell, "Primera", panel);
    assert_eq!(card_titles(&shell), ["Primera", "Segunda", "Tercera"]);
}

#[test]
fn ctrl_z_undoes_a_drag() {
    let (shell, _dir) = shell();
    let after_last = beside(&shell, "Tercera", 1.);
    drag_onto(&shell, "Primera", after_last);
    press(&shell, &[Key::Control], "z");
    assert_eq!(card_titles(&shell), ["Primera", "Segunda", "Tercera"]);
}

#[test]
fn a_dragged_notebook_is_reordered() {
    let (shell, _dir) = shell();
    let names = notebook_names(&shell);
    let second = element(&shell, &names[1]);
    let at = centre(&second);
    let below = LogicalPosition::new(at.x, at.y + second.size().height / 4.);
    drag_onto(&shell, &names[0], below);
    assert_eq!(notebook_names(&shell), [names[1].clone(), names[0].clone()]);
}

/// The app on a store with more notes than the board can show at once.
fn thirty_notes() -> (SlintApp, TempDir) {
    let test = TestStore::new();
    let inbox = test.inbox();
    for number in 0..30 {
        test.note(inbox, &format!("Nota {number}"), "Texto");
    }
    let TestStore { store, dir, .. } = test;
    let shell = SlintApp::new(App::new(store).expect("load the store")).expect("the window");
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1400., 800.));
    (shell, dir)
}

#[test]
fn a_drag_near_the_bottom_edge_scrolls_the_board() {
    // The scroll runs on a timer, so this test needs the real clock.
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: false,
        ..Default::default()
    })))
    .expect("the testing platform");
    let (shell, _dir) = thirty_notes();
    let first = element(&shell, "Nota 29");
    let top = first.absolute_position().y;
    let from = centre(&first);
    let edge = LogicalPosition::new(from.x, 770.);
    drag(&shell, from, edge);
    // Each step scrolls at most 120 px (full speed for the 100 ms cap), less than
    // a card, so the card is still there to measure when the first step shows.
    let mut scrolled = false;
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
        if element(&shell, "Nota 28").absolute_position().y < top {
            scrolled = true;
            break;
        }
    }
    assert!(scrolled, "the board did not scroll");
    release(&shell, edge);
}

#[test]
fn the_edge_scroll_follows_the_time_that_passed() {
    i_slint_backend_testing::init_no_event_loop();
    let (shell, _dir) = thirty_notes();
    let from = centre(&element(&shell, "Nota 29"));
    let edge = LogicalPosition::new(from.x, 770.);
    drag(&shell, from, edge);
    slint::platform::update_timers_and_animations();
    let top = || element(&shell, "Nota 28").absolute_position().y;
    let start = top();
    mock_elapsed_time(Duration::from_millis(16));
    let short = top();
    mock_elapsed_time(Duration::from_millis(96));
    let long = top();
    assert!(short < start, "the board did not scroll");
    assert!(
        short - long > 3. * (start - short),
        "the scroll ignored the time that passed: {start}, {short}, {long}"
    );
    release(&shell, edge);
}

#[test]
fn a_notebook_dropped_in_the_gap_between_rows_lands_there() {
    let (shell, _dir) = long_sidebar();
    let from = centre(&element(&shell, "Libreta 05"));
    let above = element(&shell, "Libreta 00");
    let gap = above.absolute_position().y + above.size().height + 2.;
    drag_onto(&shell, "Libreta 05", LogicalPosition::new(from.x, gap));
    let names = notebook_names(&shell);
    let moved = names.iter().position(|n| n == "Libreta 05").unwrap();
    assert_eq!(names[moved + 1], "Libreta 01");
}

#[test]
fn a_notebook_dropped_below_the_last_row_goes_last() {
    let (shell, _dir) = shell();
    let names = notebook_names(&shell);
    let last = element(&shell, &names[1]);
    let below = LogicalPosition::new(
        centre(&last).x,
        last.absolute_position().y + last.size().height + 20.,
    );
    drag_onto(&shell, &names[0], below);
    assert_eq!(notebook_names(&shell), [names[1].clone(), names[0].clone()]);
}
