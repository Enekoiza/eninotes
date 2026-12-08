//! The interface follows es-ES (NFR-13).

mod common;

use std::fs;

use common::TestStore;
use eninotes_desktop::{store::Error, strings, transfer};

#[test]
fn errors_are_explained_in_spanish() {
    let errors = [
        Error::Io(std::io::Error::other("access denied")),
        Error::Corrupt("note"),
        Error::InvalidName,
        Error::TitleTooLong,
        Error::BodyTooLarge,
        Error::InboxIsPermanent,
        Error::NotFound,
    ];
    for error in errors {
        let shown = strings::error(&error);
        assert!(shown.starts_with(strings::ERROR), "{shown}");
        assert!(!shown.contains(&error.to_string()), "{shown}");
    }
}

#[test]
fn numbers_are_grouped_from_ten_thousand() {
    assert_eq!(strings::number(1500), "1500");
    assert_eq!(strings::number(10_000), "10.000");
    assert_eq!(strings::number(1_234_567), "1.234.567");
    assert_eq!(strings::note_count(12_000), "12.000 notas");
}

#[test]
fn imported_files_are_ordered_as_in_spanish() {
    let test = TestStore::new();
    let folder = tempfile::tempdir().unwrap();
    for name in ["ozono", "ñandú", "zorro", "árbol", "nube", "avión"] {
        fs::write(folder.path().join(format!("{name}.md")), "").unwrap();
    }

    transfer::import(&test.store, test.inbox(), folder.path()).unwrap();

    let notes = test.store.notes(test.inbox()).unwrap();
    let titles: Vec<_> = notes.into_iter().map(|n| n.title).collect();
    assert_eq!(
        titles,
        ["árbol", "avión", "nube", "ñandú", "ozono", "zorro"]
    );
}
