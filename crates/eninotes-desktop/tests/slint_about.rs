//! The "about" screen, which credits Slint as its royalty-free licence requires.
mod common;

use common::shell::{activate, press, shell, shown};
use eninotes_desktop::strings;
use slint::platform::Key;

#[test]
fn the_about_screen_credits_slint() {
    let (shell, _dir) = shell();
    assert!(!shown(&shell, strings::ABOUT_NOTICE));

    activate(&shell, strings::ABOUT);

    assert!(shown(&shell, strings::ABOUT_NOTICE));
}

#[test]
fn the_about_screen_can_be_closed() {
    let (shell, _dir) = shell();
    activate(&shell, strings::ABOUT);

    activate(&shell, strings::DISMISS);

    assert!(!shown(&shell, strings::ABOUT_NOTICE));
}

#[test]
fn tab_stays_on_the_about_screen() {
    let (shell, _dir) = shell();
    activate(&shell, strings::ABOUT);
    // Close is all there is: Tab keeps coming back to it.
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Tab);
    press(&shell, &[], Key::Return);
    assert!(!shown(&shell, strings::ABOUT_NOTICE));
}

#[test]
fn shift_tab_stays_on_the_about_screen() {
    let (shell, _dir) = shell();
    activate(&shell, strings::ABOUT);
    press(&shell, &[Key::Shift], Key::Tab);
    press(&shell, &[], Key::Return);
    assert!(!shown(&shell, strings::ABOUT_NOTICE));
}
