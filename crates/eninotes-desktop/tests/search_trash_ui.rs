mod common;

use common::{
    TestStore,
    ui::{UiTest, start},
};
use egui_kittest::kittest::Queryable;
use eninotes_desktop::strings;

/// "Informe" in the Inbox and in "Trabajo", plus an unrelated note.
fn app() -> UiTest {
    let test = TestStore::new();
    let inbox = test.inbox();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    test.note(inbox, "Compra", "leche y pan");
    test.note(inbox, "Informe", "borrador");
    test.note(work, "Memoria", "el informe anual");
    start(test)
}

fn click(ui: &mut UiTest, label: &str) {
    ui.get_by_label(label).click();
    ui.run();
}

fn search(ui: &mut UiTest, query: &str) {
    ui.get_by_label(strings::SEARCH).focus();
    ui.run();
    ui.get_by_label(strings::SEARCH).type_text(query);
    ui.run();
}

fn menu(ui: &mut UiTest, target: &str, entry: &str) {
    ui.get_by_label(target).click_secondary();
    ui.run();
    click(ui, entry);
}

#[test]
fn shows_highlighted_results() {
    let mut ui = app();
    search(&mut ui, "informe");
    ui.get_by_label(&strings::result_label("Informe", "Entrada"));
    ui.get_by_label(&strings::result_label("Memoria", "Trabajo"));
    assert!(ui.query_by_label("Compra").is_none());

    click(&mut ui, strings::ONLY_THIS_NOTEBOOK);
    assert!(
        ui.query_by_label(&strings::result_label("Memoria", "Trabajo"))
            .is_none()
    );
    search(&mut ui, "zzz");
    ui.get_by_label(strings::NO_RESULTS);
}

#[test]
fn opening_result_selects_note() {
    let mut ui = app();
    search(&mut ui, "anual");
    click(&mut ui, &strings::result_label("Memoria", "Trabajo"));

    // Back on the board, in that notebook, with the note open.
    let app = ui.state();
    assert_eq!(app.board().notes()[0].title, "Memoria");
    assert_eq!(app.selected(), Some(app.board().notes()[0].id));
    ui.get_by_label("Memoria");
}

#[test]
fn restores_from_trash() {
    let mut ui = app();
    menu(&mut ui, "Compra", strings::DELETE);
    assert!(ui.query_by_label("Compra").is_none());
    menu(&mut ui, "Trabajo", strings::DELETE);
    click(&mut ui, strings::CONFIRM_DELETE);

    click(&mut ui, strings::TRASH);
    ui.get_by_label(&strings::notebook_in_trash("Trabajo", 1));
    click(&mut ui, &strings::restore("Compra"));
    click(&mut ui, &strings::restore("Trabajo"));
    ui.get_by_label(strings::TRASH_EMPTY);

    click(&mut ui, "Entrada");
    ui.get_by_label("Compra");
    ui.get_by_label("Trabajo");
}

#[test]
fn empty_trash_asks_first() {
    let mut ui = app();
    menu(&mut ui, "Compra", strings::DELETE);
    click(&mut ui, strings::TRASH);
    click(&mut ui, strings::EMPTY_TRASH);
    assert_eq!(ui.state().store().trash().unwrap().notes.len(), 1);
    click(&mut ui, strings::DELETE_FOR_GOOD);

    assert!(ui.state().store().trash().unwrap().notes.is_empty());
    ui.get_by_label(strings::TRASH_EMPTY);
}
