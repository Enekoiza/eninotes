//! The dialog, capture and editor types live at the root of the crate, not under a window toolkit.

use eninotes_desktop::{
    capture::Capture,
    dialog::Dialog,
    editor::{Editor, Tab},
};

#[test]
fn a_new_notebook_dialog_has_no_id_and_an_empty_name() {
    assert!(matches!(
        Dialog::new_notebook(),
        Dialog::Name { id: None, ref name, .. } if name.is_empty()
    ));
}

#[test]
fn a_capture_without_text_has_nothing_to_lose() {
    assert!(!Capture::default().has_text());
}

#[test]
fn the_editor_tabs_are_named_outside_the_toolkit() {
    let tabs = [Tab::Edit, Tab::Preview];
    assert_eq!(tabs.len(), 2);
    let _: Option<Editor> = None;
}
