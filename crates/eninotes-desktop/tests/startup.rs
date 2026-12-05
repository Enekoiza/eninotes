//! Opening the database when the app starts.

use std::fs;

use eninotes_desktop::{app::App, strings};

#[test]
fn a_corrupt_database_is_explained() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("eninotes.db");
    fs::write(&path, [b'x'; 4096]).unwrap();
    let mut told = None;

    let app = App::open_at(&path, |message| told = Some(message.to_owned()));

    assert!(app.is_none());
    let expected = strings::startup_failed(&folder.path().display().to_string());
    assert_eq!(told, Some(expected));
}

#[test]
fn an_unusable_data_folder_is_explained() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("ocupado");
    fs::write(&file, "").unwrap();
    let mut told = None;

    let app = App::open_at(&file.join("eninotes.db"), |message| {
        told = Some(message.to_owned());
    });

    assert!(app.is_none());
    assert!(told.is_some());
}

#[test]
fn a_new_database_opens_silently() {
    let folder = tempfile::tempdir().unwrap();

    let app = App::open_at(&folder.path().join("eninotes.db"), |message| {
        panic!("unexpected message: {message}")
    });

    assert!(app.is_some());
}
