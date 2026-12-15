//! A notebook with 200 cards (NFR-05).
mod common;

use std::time::{Duration, Instant};

use common::{TestStore, shell::element};
use eninotes_desktop::{app::App, slint_ui::SlintApp};
use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, Model};

fn shell() -> (SlintApp, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let test = TestStore::new();
    let inbox = test.inbox();
    for number in 0..200 {
        test.note(inbox, &format!("Nota {number}"), &"Texto. ".repeat(40));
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
fn all_the_cards_are_there_and_the_wheel_reaches_the_last() {
    let (shell, _dir) = shell();
    assert_eq!(shell.window().get_cards().row_count(), 200);
    // The newest is first; what is out of sight is not there to be found.
    let first = element(&shell, "Nota 199").absolute_position();
    assert!(
        ElementHandle::find_by_accessible_label(shell.window(), "Nota 0")
            .next()
            .is_none()
    );
    shell
        .window()
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(first.x + 20., first.y + 20.),
            delta_x: 0.,
            delta_y: -100_000.,
        });
    element(&shell, "Nota 0");
}

#[test]
fn choosing_a_card_updates_the_rows_in_place() {
    let (shell, _dir) = shell();
    let cards = shell.window().get_cards();
    let notebooks = shell.window().get_notebooks();
    let started = Instant::now();
    for index in 0..20 {
        shell.window().invoke_open_card(index);
    }
    let taken = started.elapsed();
    assert_eq!(shell.window().get_cards(), cards, "the cards were rebuilt");
    assert_eq!(shell.window().get_notebooks(), notebooks);
    assert!(cards.row_data(19).unwrap().selected);
    assert!(!cards.row_data(18).unwrap().selected);
    // Loose: it only has to catch work that grows out of hand.
    assert!(taken < Duration::from_secs(2), "{taken:?} for 20 cards");
}
