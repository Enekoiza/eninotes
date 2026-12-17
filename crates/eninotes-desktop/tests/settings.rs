mod common;

use common::{TestStore, shell::shell_on};
use eninotes_desktop::{app::App, slint_ui::SlintApp};

const DARK: i32 = 2;

#[test]
fn theme_persists() {
    let test = TestStore::new();
    let clock = test.clock.clone();
    let (shell, dir) = shell_on(test);
    assert_ne!(shell.window().get_theme(), DARK);

    shell.window().invoke_choose_theme(DARK);
    assert_eq!(shell.window().get_theme(), DARK);

    // Close the app and start it again on the same folder.
    drop(shell);
    // The platform of the testing backend can be set once per process.
    let TestStore {
        store, dir: _dir, ..
    } = TestStore::at(dir, clock);
    let shell = SlintApp::new(App::new(store).expect("load the store")).expect("the window");
    assert_eq!(shell.window().get_theme(), DARK);
}
