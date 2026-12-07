//! The daily backup of the database while the app runs (NFR-06).

mod common;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use common::{
    TestStore,
    ui::{UiTest, start_with},
};
use jiff::civil::{Date, date};

/// A calendar the tests turn by hand.
#[derive(Clone)]
struct Today(Arc<Mutex<Date>>);

impl Today {
    fn new(day: Date) -> Self {
        Self(Arc::new(Mutex::new(day)))
    }

    fn set(&self, day: Date) {
        *self.0.lock().unwrap() = day;
    }

    fn source(&self) -> Box<dyn Fn() -> Date> {
        let day = self.0.clone();
        Box::new(move || *day.lock().unwrap())
    }
}

fn start_backing_up(folder: &Path, today: &Today) -> UiTest {
    let (folder, source) = (folder.to_owned(), today.source());
    start_with(TestStore::new(), |app| app.with_backups(folder, source))
}

#[test]
fn opening_the_app_makes_todays_backup() {
    let folder = tempfile::tempdir().unwrap();
    let today = Today::new(date(2026, 12, 6));

    let _ui = start_backing_up(folder.path(), &today);

    assert!(folder.path().join("eninotes-2026-12-06.db").exists());
}

#[test]
fn a_new_day_while_open_makes_another_backup() {
    let folder = tempfile::tempdir().unwrap();
    let today = Today::new(date(2026, 12, 6));
    let mut ui = start_backing_up(folder.path(), &today);
    assert!(!folder.path().join("eninotes-2026-12-07.db").exists());

    today.set(date(2026, 12, 7));
    ui.step();

    assert!(folder.path().join("eninotes-2026-12-06.db").exists());
    assert!(folder.path().join("eninotes-2026-12-07.db").exists());
}

#[test]
fn frames_within_the_same_day_make_no_more_copies() {
    let folder = tempfile::tempdir().unwrap();
    let today = Today::new(date(2026, 12, 6));
    let mut ui = start_backing_up(folder.path(), &today);
    let copy = folder.path().join("eninotes-2026-12-06.db");
    std::fs::remove_file(&copy).unwrap();

    ui.step();

    assert!(!copy.exists());
}

#[test]
fn a_failing_backup_does_not_stop_the_app() {
    let dir = tempfile::tempdir().unwrap();
    // A file where the folder of copies should be.
    let blocked = dir.path().join("backups");
    std::fs::write(&blocked, "ocupado").unwrap();
    let today = Today::new(date(2026, 12, 6));

    let mut ui = start_backing_up(&blocked, &today);
    ui.step();

    assert!(!ui.state().store().notebooks().unwrap().is_empty());
}
