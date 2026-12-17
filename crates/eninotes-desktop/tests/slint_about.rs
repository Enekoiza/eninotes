//! The "about" screen, which credits Slint as its royalty-free licence requires.
mod common;

use common::shell::{activate, shell, shown};
use eninotes_desktop::strings;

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
