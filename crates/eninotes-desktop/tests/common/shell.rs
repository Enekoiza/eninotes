//! The Slint window on a temporary store.

use eninotes_desktop::{
    app::App,
    slint_ui::{CardRow, NotebookRow, SlintApp},
    strings,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use jiff::tz::TimeZone;
use slint::{
    ComponentHandle, LogicalPosition, Model, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};

use super::TestStore;

/// The app on a store with three notes in the Inbox and one more notebook.
pub fn shell() -> (SlintApp, tempfile::TempDir) {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Tercera", "Texto de la **tercera**.");
    test.note(inbox, "Segunda", "Texto de la segunda.");
    test.note(inbox, "Primera", "# Apartado\n\nTexto con `código`.");
    test.store.create_notebook("Casa").unwrap();
    shell_on(test)
}

/// The app on a store the test has filled.
pub fn shell_on(test: TestStore) -> (SlintApp, tempfile::TempDir) {
    shell_with(test, |app| app)
}

/// As `shell_on`, after `configure` has set the app up.
pub fn shell_with(
    test: TestStore,
    configure: impl FnOnce(App) -> App,
) -> (SlintApp, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let TestStore { store, dir, .. } = test;
    let app = configure(
        App::new(store)
            .expect("load the store")
            .with_time_zone(TimeZone::UTC),
    );
    let shell = SlintApp::new(app).expect("the window");
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1400., 800.));
    (shell, dir)
}

/// The app on a store with more notebooks than the sidebar can show at once.
pub fn long_sidebar() -> (SlintApp, tempfile::TempDir) {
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
    shell_on(test)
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

/// Whether an element with this accessible label is on screen.
pub fn shown(shell: &SlintApp, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(shell.window(), label)
        .next()
        .is_some()
}

/// Does what pressing the button with this label does.
pub fn activate(shell: &SlintApp, label: &str) {
    element(shell, label).invoke_accessible_default_action();
}

/// Clicks the field with this label and types the text into it.
pub fn type_into(shell: &SlintApp, label: &str, text: &str) {
    // The caption over a field has the same label.
    let field = ElementHandle::find_by_accessible_label(shell.window(), label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::TextInput))
        .unwrap_or_else(|| panic!("no field labelled {label}"));
    click(shell, centre(&field), PointerEventButton::Left);
    for letter in text.chars() {
        press(shell, &[], letter.to_string());
    }
}

/// Replaces what the field with this label holds.
pub fn retype(shell: &SlintApp, label: &str, text: &str) {
    type_into(shell, label, "");
    press(shell, &[Key::Control], "a");
    for letter in text.chars() {
        press(shell, &[], letter.to_string());
    }
}

/// What the clipboard holds, pasted over the body of the open note: the only
/// way the testing backend lets it be read.
pub fn pasted(shell: &SlintApp) -> String {
    type_into(shell, strings::BODY_FIELD, "");
    press(shell, &[Key::Control], "a");
    press(shell, &[Key::Control], "v");
    shell.window().get_note_body().to_string()
}
