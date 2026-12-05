mod common;

use std::fs;

use common::{TestStore, sql, ui::start};
use egui_kittest::kittest::Queryable;
use eninotes_core::note::MAX_BODY_BYTES;
use eninotes_desktop::{strings, transfer};

fn read(path: std::path::PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

#[test]
fn sanitises_file_names() {
    for (title, expected) in [
        ("Informe 2026", "Informe 2026"),
        ("a/b\\c:d*e?f\"g<h>i|j", "a-b-c-d-e-f-g-h-i-j"),
        ("  puntos...  ", "puntos"),
        ("", "Sin título"),
        ("..", "Sin título"),
        ("con", "_con"),
        ("LPT1.notas", "_LPT1.notas"),
        ("línea\nnueva", "línea-nueva"),
    ] {
        assert_eq!(transfer::file_name(title), expected, "{title:?}");
    }
    assert_eq!(transfer::file_name(&"ñ".repeat(200)).chars().count(), 100);
}

#[test]
fn exports_folder_per_notebook() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(inbox, "Uno", "# uno");
    test.note(work, "Dos", "dos");
    test.note(work, "Dos", "otra dos");
    let out = tempfile::tempdir().unwrap();

    let written = transfer::export(&test.store, None, out.path()).unwrap();

    assert_eq!(written, 3);
    assert_eq!(read(out.path().join("Entrada/Uno.md")), "# uno");
    // The newest note is first on the board, so it takes the plain name.
    assert_eq!(read(out.path().join("Trabajo/Dos.md")), "otra dos");
    assert_eq!(read(out.path().join("Trabajo/Dos (2).md")), "dos");
}

#[test]
fn does_not_overwrite() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "Uno", "nuevo");
    let out = tempfile::tempdir().unwrap();
    fs::create_dir(out.path().join("Entrada")).unwrap();
    fs::write(out.path().join("Entrada/Uno.md"), "mío").unwrap();

    transfer::export(&test.store, Some(inbox), out.path()).unwrap();

    assert_eq!(read(out.path().join("Entrada/Uno.md")), "mío");
    assert_eq!(read(out.path().join("Entrada (2)/Uno.md")), "nuevo");
}

#[test]
fn imports_md_files() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("b.MD"), "segunda").unwrap();
    fs::write(folder.path().join("a.md"), "\u{feff}primera\r\nlínea").unwrap();
    fs::write(folder.path().join("ignorada.txt"), "no").unwrap();

    let report = transfer::import(&test.store, inbox, folder.path()).unwrap();

    assert_eq!(report.imported, 2);
    assert!(report.skipped.is_empty());
    let notes = test.store.notes(inbox).unwrap();
    let found: Vec<_> = notes
        .iter()
        .map(|n| (n.title.as_str(), n.body.as_str()))
        .collect();
    assert_eq!(found, [("a", "primera\nlínea"), ("b", "segunda")]);
}

#[test]
fn reports_skipped_files() {
    let test = TestStore::new();
    let inbox = test.inbox();
    let folder = tempfile::tempdir().unwrap();
    fs::write(
        folder.path().join("enorme.md"),
        "a".repeat(MAX_BODY_BYTES + 1),
    )
    .unwrap();
    fs::write(folder.path().join("latin1.md"), [0xF1, 0x6F]).unwrap();
    fs::write(folder.path().join("bien.md"), "vale").unwrap();

    let report = transfer::import(&test.store, inbox, folder.path()).unwrap();

    assert_eq!(report.imported, 1);
    assert_eq!(report.skipped, ["enorme.md", "latin1.md"]);
}

#[test]
fn export_all_from_the_sidebar() {
    let test = TestStore::new();
    test.note(test.inbox(), "Uno", "uno");
    let out = tempfile::tempdir().unwrap();
    let chosen = out.path().to_path_buf();
    let mut ui = start(test);
    ui.state_mut()
        .set_folder_picker(Box::new(move || Some(chosen.clone())));

    ui.get_by_label(strings::EXPORT_ALL).click();
    ui.run();

    assert_eq!(read(out.path().join("Entrada/Uno.md")), "uno");
    ui.get_by_label(&strings::exported(1));
}

#[test]
fn a_failed_import_leaves_no_empty_note() {
    let test = TestStore::new();
    let inbox = test.inbox();
    sql(
        test.dir.path(),
        "CREATE TRIGGER full_disk BEFORE INSERT ON notes WHEN NEW.body <> ''
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    sql(
        test.dir.path(),
        "CREATE TRIGGER full_disk_update BEFORE UPDATE OF body ON notes WHEN NEW.body <> ''
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("a.md"), "texto").unwrap();

    assert!(transfer::import(&test.store, inbox, folder.path()).is_err());
    assert!(test.store.notes(inbox).unwrap().is_empty());
}

#[test]
fn a_failed_import_adds_nothing() {
    let test = TestStore::new();
    let inbox = test.inbox();
    sql(
        test.dir.path(),
        "CREATE TRIGGER full_disk BEFORE INSERT ON notes WHEN NEW.body = 'falla'
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    );
    let folder = tempfile::tempdir().unwrap();
    for (name, body) in [("a.md", "bien"), ("b.md", "falla"), ("c.md", "bien")] {
        fs::write(folder.path().join(name), body).unwrap();
    }

    assert!(transfer::import(&test.store, inbox, folder.path()).is_err());
    assert!(test.store.notes(inbox).unwrap().is_empty());
}
