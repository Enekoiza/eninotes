//! What goes wrong is written to a file, without the notes (NFR-11).

mod common;

use std::fs;

use common::{
    TestStore,
    shell::{card, shell_on},
    sql,
};
use eninotes_desktop::logging;

#[test]
fn a_failure_is_logged_without_the_note() {
    let folder = tempfile::tempdir().unwrap();
    let subscriber = logging::subscriber(folder.path()).unwrap();

    tracing::subscriber::with_default(subscriber, || {
        let test = TestStore::new();
        test.note(test.inbox(), "TITULO-PRIVADO", "CUERPO-PRIVADO");
        sql(
            test.dir.path(),
            "CREATE TRIGGER broken BEFORE UPDATE ON notes
             BEGIN SELECT RAISE(ABORT, 'disco roto'); END",
        );
        let (shell, _dir) = shell_on(test);
        shell
            .window()
            .invoke_pin_card(card(&shell, "TITULO-PRIVADO").id, true);
    });

    let log: String = fs::read_dir(folder.path())
        .unwrap()
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert!(log.contains("disco roto"), "{log}");
    assert!(!log.contains("TITULO-PRIVADO"), "{log}");
    assert!(!log.contains("CUERPO-PRIVADO"), "{log}");
}
