//! The daily backup of the database while the app runs (NFR-06).

mod common;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use common::{TestStore, shell::shell_with};
use eninotes_desktop::slint_ui::SlintApp;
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

fn start_backing_up(folder: &Path, today: &Today) -> (SlintApp, tempfile::TempDir) {
    let (folder, source) = (folder.to_owned(), today.source());
    let (shell, dir) = shell_with(TestStore::new(), |app| app.with_backups(folder, source));
    shell.tick();
    (shell, dir)
}

#[test]
fn opening_the_app_makes_todays_backup() {
    let folder = tempfile::tempdir().unwrap();
    let today = Today::new(date(2026, 12, 6));

    let _shell = start_backing_up(folder.path(), &today);

    assert!(folder.path().join("eninotes-2026-12-06.db").exists());
}

#[test]
fn a_new_day_while_open_makes_another_backup() {
    let folder = tempfile::tempdir().unwrap();
    let today = Today::new(date(2026, 12, 6));
    let (shell, _dir) = start_backing_up(folder.path(), &today);
    assert!(!folder.path().join("eninotes-2026-12-07.db").exists());

    today.set(date(2026, 12, 7));
    shell.tick();

    assert!(folder.path().join("eninotes-2026-12-06.db").exists());
    assert!(folder.path().join("eninotes-2026-12-07.db").exists());
}

#[test]
fn frames_within_the_same_day_make_no_more_copies() {
    let folder = tempfile::tempdir().unwrap();
    let today = Today::new(date(2026, 12, 6));
    let (shell, _dir) = start_backing_up(folder.path(), &today);
    let copy = folder.path().join("eninotes-2026-12-06.db");
    std::fs::remove_file(&copy).unwrap();

    shell.tick();

    assert!(!copy.exists());
}

#[test]
fn a_failing_backup_does_not_stop_the_app() {
    let dir = tempfile::tempdir().unwrap();
    // A file where the folder of copies should be.
    let blocked = dir.path().join("backups");
    std::fs::write(&blocked, "ocupado").unwrap();
    let today = Today::new(date(2026, 12, 6));

    let (shell, _dir) = start_backing_up(&blocked, &today);
    shell.tick();

    let mut notebooks = 0;
    shell.change(|app| notebooks = app.store().notebooks().unwrap().len());
    assert!(notebooks > 0);
}
