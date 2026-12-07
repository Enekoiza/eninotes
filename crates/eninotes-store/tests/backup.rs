//! Copies of the database file (SRS NFR-06).

mod common;

use common::TestStore;
use eninotes_store::Store;

#[test]
fn a_backup_opens_with_the_same_notes() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let book = test.store.create_notebook("viajes").unwrap();
    let note = test
        .store
        .create_note_with(book.id, "Lisboa", "pastel de nata")
        .unwrap();
    test.store.set_setting("theme", "dark").unwrap();
    let target = test.dir.path().join("copy.db");

    test.store.backup_to(&target).unwrap();

    let copy = Store::open(&target).unwrap();
    let notes = copy.notes(book.id).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, note.id);
    assert_eq!(notes[0].body, "pastel de nata");
    assert!(copy.notebooks().unwrap().iter().any(|n| n.id == inbox));
    assert_eq!(copy.setting("theme").unwrap().as_deref(), Some("dark"));
}

#[test]
fn a_backup_includes_changes_not_yet_checkpointed() {
    let test = TestStore::new();
    let inbox = test.inbox();
    // The store keeps its connection open, so these writes are still in the WAL.
    let id = test
        .store
        .create_note_with(inbox, "recién escrita", "solo en el WAL")
        .unwrap()
        .id;
    assert!(test.dir.path().join("eninotes.db-wal").exists());
    let target = test.dir.path().join("copy.db");

    test.store.backup_to(&target).unwrap();

    let copy = Store::open(&target).unwrap();
    assert!(copy.notes(inbox).unwrap().iter().any(|n| n.id == id));
}

#[test]
fn an_existing_destination_is_not_overwritten() {
    let test = TestStore::new();
    let target = test.dir.path().join("copy.db");
    std::fs::write(&target, "mine").unwrap();

    let result = test.store.backup_to(&target);

    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
}

#[test]
fn a_destination_in_a_missing_folder_fails_without_leftovers() {
    let test = TestStore::new();
    let target = test.dir.path().join("missing").join("copy.db");

    assert!(test.store.backup_to(&target).is_err());
    assert!(!target.exists());
}

mod daily {
    use super::*;
    use jiff::civil::date;

    fn names(folder: &std::path::Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_first_run_of_a_day_makes_one_copy() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");

        let made = test.store.backup_daily(&folder, date(2026, 12, 6)).unwrap();

        assert_eq!(made, Some(folder.join("eninotes-2026-12-06.db")));
        assert_eq!(names(&folder), ["eninotes-2026-12-06.db"]);
        assert!(Store::open(&folder.join("eninotes-2026-12-06.db")).is_ok());
    }

    #[test]
    fn a_second_run_the_same_day_makes_none() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");
        test.store.backup_daily(&folder, date(2026, 12, 6)).unwrap();
        let first = std::fs::metadata(folder.join("eninotes-2026-12-06.db")).unwrap();
        test.store
            .create_note_with(test.inbox(), "después", "")
            .unwrap();

        let made = test.store.backup_daily(&folder, date(2026, 12, 6)).unwrap();

        assert_eq!(made, None);
        let again = std::fs::metadata(folder.join("eninotes-2026-12-06.db")).unwrap();
        assert_eq!(first.len(), again.len());
        assert_eq!(names(&folder).len(), 1);
    }

    #[test]
    fn only_the_seven_newest_copies_are_kept() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");

        for day in 1..=9 {
            test.store
                .backup_daily(&folder, date(2026, 12, day))
                .unwrap();
        }

        let expected: Vec<_> = (3..=9)
            .map(|day| format!("eninotes-2026-12-{day:02}.db"))
            .collect();
        assert_eq!(names(&folder), expected);
    }

    #[test]
    fn other_files_in_the_folder_are_left_alone() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("notas.txt"), "mío").unwrap();
        std::fs::write(folder.join("eninotes-viejo.db"), "mío").unwrap();

        for day in 1..=9 {
            test.store
                .backup_daily(&folder, date(2026, 12, day))
                .unwrap();
        }

        let found = names(&folder);
        assert!(found.contains(&"notas.txt".to_owned()));
        assert!(found.contains(&"eninotes-viejo.db".to_owned()));
        assert_eq!(found.len(), 9);
    }

    #[test]
    fn todays_copy_is_kept_when_others_have_later_dates() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");
        std::fs::create_dir_all(&folder).unwrap();
        for day in 10..=16 {
            std::fs::write(folder.join(format!("eninotes-2026-12-{day:02}.db")), "x").unwrap();
        }

        let made = test.store.backup_daily(&folder, date(2026, 12, 6)).unwrap();

        let today = folder.join("eninotes-2026-12-06.db");
        assert_eq!(made, Some(today.clone()));
        assert!(Store::open(&today).is_ok());
        let mut expected = vec!["eninotes-2026-12-06.db".to_owned()];
        expected.extend((11..=16).map(|day| format!("eninotes-2026-12-{day:02}.db")));
        assert_eq!(names(&folder), expected);
    }

    #[test]
    fn a_copy_that_cannot_be_deleted_does_not_fail_the_backup() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");
        // A directory with a copy's name: removing it as a file fails everywhere.
        std::fs::create_dir_all(folder.join("eninotes-2026-11-30.db")).unwrap();
        for day in 1..=6 {
            std::fs::write(folder.join(format!("eninotes-2026-12-{day:02}.db")), "x").unwrap();
        }

        let made = test.store.backup_daily(&folder, date(2026, 12, 7)).unwrap();

        let today = folder.join("eninotes-2026-12-07.db");
        assert_eq!(made, Some(today.clone()));
        assert!(today.exists());
        assert!(folder.join("eninotes-2026-11-30.db").is_dir());
        assert_eq!(names(&folder).len(), 8);
    }

    #[test]
    fn a_leftover_partial_file_is_replaced_and_never_counted() {
        let test = TestStore::new();
        let folder = test.dir.path().join("backups");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("eninotes-2026-12-06.db.partial"), "a medias").unwrap();

        test.store.backup_daily(&folder, date(2026, 12, 6)).unwrap();

        assert_eq!(names(&folder), ["eninotes-2026-12-06.db"]);
        assert!(Store::open(&folder.join("eninotes-2026-12-06.db")).is_ok());
    }
}
