//! The Slint window on a temporary store.

use eninotes_desktop::{
    app::App,
    slint_ui::{CardRow, NotebookRow, SlintApp},
};
use i_slint_backend_testing::ElementHandle;
use jiff::tz::TimeZone;
use slint::{
    ComponentHandle, LogicalPosition, Model, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};

use super::TestStore;

/// The app on a store with three notes in the Inbox and one more notebook.
pub fn shell() -> (SlintApp, tempfile::TempDir) {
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
    let shell = SlintApp::new(app).expect("the window");
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1400., 800.));
    (shell, dir)
}

/// The app on a store the test has filled.
pub fn shell_on(test: TestStore) -> (SlintApp, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let TestStore { store, dir, .. } = test;
    let app = App::new(store)
        .expect("load the store")
        .with_time_zone(TimeZone::UTC);
    let shell = SlintApp::new(app).expect("the window");
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1400., 800.));
    (shell, dir)
}

/// The app on a store with more notebooks than the sidebar can show at once.
pub fn long_sidebar() -> (SlintApp, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Tercera", "Texto de la **tercera**.");
    test.note(inbox, "Segunda", "Texto de la segunda.");
    test.note(inbox, "Primera", "# Apartado\n\nTexto con `código`.");
    for n in 0..40 {
        test.store
            .create_notebook(&format!("Libreta {n:02}"))
            .unwrap();
    }
    let TestStore { store, dir, .. } = test;
    let app = App::new(store)
        .expect("load the store")
        .with_time_zone(TimeZone::UTC);
    let shell = SlintApp::new(app).expect("the window");
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1400., 800.));
    (shell, dir)
}

pub fn card_titles(shell: &SlintApp) -> Vec<String> {
    shell
        .window()
        .get_cards()
        .iter()
        .map(|card| card.title.to_string())
        .collect()
}

/// The row of the notebook with this name.
pub fn notebook(shell: &SlintApp, name: &str) -> Option<NotebookRow> {
    shell
        .window()
        .get_notebooks()
        .iter()
        .find(|row| row.name == name)
}

pub fn notebook_names(shell: &SlintApp) -> Vec<String> {
    shell
        .window()
        .get_notebooks()
        .iter()
        .map(|row| row.name.to_string())
        .collect()
}

/// Types a name into the open dialog and accepts it.
pub fn answer_name(shell: &SlintApp, name: &str) {
    shell.window().set_dialog_name(name.into());
    shell.window().invoke_dialog_edited(name.into());
    shell.window().invoke_dialog_accept_pressed();
}

/// The card with this title.
pub fn card(shell: &SlintApp, title: &str) -> CardRow {
    shell
        .window()
        .get_cards()
        .iter()
        .find(|card| card.title == title)
        .expect("the card")
}

/// The first element with this accessible label.
pub fn element(shell: &SlintApp, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(shell.window(), label)
        .next()
        .unwrap_or_else(|| panic!("no element labelled {label}"))
}

pub fn centre(element: &ElementHandle) -> LogicalPosition {
    let at = element.absolute_position();
    let size = element.size();
    LogicalPosition::new(at.x + size.width / 2., at.y + size.height / 2.)
}

pub fn click(shell: &SlintApp, at: LogicalPosition, button: PointerEventButton) {
    let window = shell.window().window();
    window.dispatch_event(WindowEvent::PointerMoved { position: at });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at,
        button,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at,
        button,
    });
}

/// Presses and releases `key` while the modifiers are held.
pub fn press(shell: &SlintApp, modifiers: &[Key], key: impl Into<SharedString>) {
    let window = shell.window().window();
    for modifier in modifiers {
        window.dispatch_event(WindowEvent::KeyPressed {
            text: (*modifier).into(),
        });
    }
    let text = key.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    for modifier in modifiers {
        window.dispatch_event(WindowEvent::KeyReleased {
            text: (*modifier).into(),
        });
    }
}

/// Clicks the card or notebook with this label, which gives its list the keyboard.
pub fn select(shell: &SlintApp, label: &str) {
    let at = centre(&element(shell, label));
    click(shell, at, PointerEventButton::Left);
}

/// Presses at `from` and moves to `to`, leaving the button down.
pub fn drag(shell: &SlintApp, from: LogicalPosition, to: LogicalPosition) {
    let window = shell.window().window();
    window.dispatch_event(WindowEvent::PointerMoved { position: from });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button: PointerEventButton::Left,
    });
    // In steps, as a drag starts only past a threshold.
    for step in 1..=10 {
        let part = step as f32 / 10.;
        window.dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(
                from.x + (to.x - from.x) * part,
                from.y + (to.y - from.y) * part,
            ),
        });
    }
}

/// Releases the button at `at`.
pub fn release(shell: &SlintApp, at: LogicalPosition) {
    shell
        .window()
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: at,
            button: PointerEventButton::Left,
        });
}
