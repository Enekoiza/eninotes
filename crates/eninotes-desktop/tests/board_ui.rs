mod common;

use common::{
    TestStore,
    ui::{UiTest, start, with_notes as harness},
};
use eframe::egui::{Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use eninotes_desktop::{app::App, strings};
use eninotes_proto::{NoteRow, PullResponse};

fn first_titles(harness: &Harness<'_, App>, count: usize) -> Vec<String> {
    let cards = harness.state().board().notes();
    cards.iter().take(count).map(|c| c.title.clone()).collect()
}

/// A point on the left half of a card: dropping there inserts before it.
fn left_half(harness: &Harness<'_, App>, title: &str) -> Pos2 {
    let rect = harness.get_by_label(title).rect();
    rect.center() - vec2(rect.width() / 4.0, 0.0)
}

fn start_drag(harness: &mut Harness<'_, App>, from: &str, to: Pos2) {
    let start = harness.get_by_label(from).rect().center();
    harness.drag_at(start);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.step();
}

#[test]
fn board_holds_200_cards() {
    let harness = harness(200);
    assert_eq!(harness.state().board().notes().len(), 200);
    harness.get_by_label("Nota 1");
    harness.get_by_label("Nota 200");
}

#[test]
fn dragging_a_card_reorders_the_board() {
    let mut harness = harness(200);
    let target = left_half(&harness, "Nota 1");
    start_drag(&mut harness, "Nota 3", target);
    harness.drop_at(target);
    harness.run();
    assert_eq!(
        first_titles(&harness, 4),
        ["Nota 3", "Nota 1", "Nota 2", "Nota 4"]
    );
}

#[test]
fn placeholder_is_shown_while_dragging() {
    let mut harness = harness(20);
    assert!(harness.query_by_label(strings::DROP_HERE).is_none());

    let target = left_half(&harness, "Nota 2");
    let slot = harness.get_by_label("Nota 2").rect();
    start_drag(&mut harness, "Nota 5", target);
    // The hole opens where the card will land, pushing "Nota 2" along.
    assert_eq!(harness.get_by_label(strings::DROP_HERE).rect(), slot);
    assert_ne!(harness.get_by_label("Nota 2").rect(), slot);

    harness.drop_at(target);
    harness.run();
    assert!(harness.query_by_label(strings::DROP_HERE).is_none());
}

#[test]
fn dragging_near_the_bottom_edge_scrolls_the_board() {
    let mut harness = harness(200);
    let near_bottom = pos2(300.0, 780.0);
    let before = harness.get_by_label("Nota 2").rect();
    // `step`, not `run`: scrolling repaints continuously while dragging.
    start_drag(&mut harness, "Nota 1", near_bottom);
    for _ in 0..5 {
        harness.step();
    }
    let scrolled = harness.get_by_label("Nota 2").rect();
    assert!(
        scrolled.top() < before.top() - 100.0,
        "moved from {before:?} to {scrolled:?}"
    );

    // It keeps scrolling while the pointer is held still.
    for _ in 0..3 {
        harness.step();
    }
    assert!(harness.get_by_label("Nota 2").rect().top() < scrolled.top());

    harness.drop_at(near_bottom);
    harness.run();
    let cards = harness.state().board().notes();
    let index = cards.iter().position(|c| c.title == "Nota 1").unwrap();
    assert!(index > 20, "dropped at {index}");
}

#[test]
fn dragging_into_the_margin_below_the_board_scrolls_and_drops() {
    let mut harness = harness(200);
    let in_margin = pos2(300.0, 795.0);
    let before = harness.get_by_label("Nota 2").rect();
    start_drag(&mut harness, "Nota 1", in_margin);
    for _ in 0..5 {
        harness.step();
    }
    let scrolled = harness.get_by_label("Nota 2").rect();
    assert!(
        scrolled.top() < before.top() - 100.0,
        "moved from {before:?} to {scrolled:?}"
    );

    harness.drop_at(in_margin);
    harness.run();
    let cards = harness.state().board().notes();
    let index = cards.iter().position(|c| c.title == "Nota 1").unwrap();
    assert!(index > 20, "dropped at {index}");
}

#[test]
fn dropping_below_the_window_cancels() {
    let mut harness = harness(200);
    let outside = pos2(300.0, 850.0);
    let before = harness.get_by_label("Nota 2").rect();
    let order = first_titles(&harness, 200);
    start_drag(&mut harness, "Nota 1", outside);
    for _ in 0..5 {
        harness.step();
    }
    assert_eq!(harness.get_by_label("Nota 2").rect(), before);

    harness.drop_at(outside);
    harness.run();
    assert_eq!(first_titles(&harness, 200), order);
}

#[test]
fn hovering_near_the_edge_without_dragging_does_not_scroll() {
    let mut harness = harness(200);
    let before = harness.get_by_label("Nota 2").rect();
    harness.hover_at(pos2(300.0, 780.0));
    for _ in 0..5 {
        harness.step();
    }
    assert_eq!(harness.get_by_label("Nota 2").rect(), before);
}

#[test]
fn dragging_over_the_preview_does_not_scroll_the_board() {
    let mut harness = harness(200);
    let over_preview = pos2(1200.0, 780.0);
    let before = harness.get_by_label("Nota 2").rect();
    let order = first_titles(&harness, 200);
    start_drag(&mut harness, "Nota 1", over_preview);
    for _ in 0..5 {
        harness.step();
    }
    assert_eq!(harness.get_by_label("Nota 2").rect(), before);

    harness.drop_at(over_preview);
    harness.run();
    assert_eq!(first_titles(&harness, 200), order);
}

#[test]
fn selected_note_shows_markdown_preview() {
    let mut harness = harness(20);
    harness.get_by_label(strings::SELECT_A_NOTE);
    harness.get_by_label("Nota 1").click();
    harness.run();
    harness.get_by_label(strings::PREVIEW).click();
    harness.run();
    assert!(harness.query_by_label(strings::SELECT_A_NOTE).is_none());
    // The heading is rendered, without its Markdown marker.
    harness.get_by_label("Nota de ejemplo");
}

#[test]
fn preview_panel_keeps_its_width_when_nearly_empty() {
    let harness = harness(20);
    let label = harness.get_by_label(strings::SELECT_A_NOTE).rect();
    assert!(
        label.left() <= common::ui::WIDTH - 400.0,
        "panel starts at {label:?}"
    );
}

#[test]
fn new_note_appears_first() {
    let mut harness = harness(3);
    harness.get_by_label(strings::NEW_NOTE).click();
    harness.run();

    let app = harness.state();
    let notes = app.board().notes();
    assert_eq!(notes.len(), 4);
    assert_eq!(notes[0].title, "");
    assert_eq!(app.selected(), Some(notes[0].id));
    let inbox = notes[0].notebook_id;
    assert_eq!(app.store().notes(inbox).unwrap(), notes);
    harness.get_by_label(strings::UNTITLED);
}

#[test]
fn card_shows_modified_time() {
    let harness = harness(1);
    harness.get_by_label("5 dic 2026, 10:00");
}

#[test]
fn drop_persists() {
    let mut harness: UiTest = harness(4);
    let target = left_half(&harness, "Nota 1");
    start_drag(&mut harness, "Nota 3", target);
    harness.drop_at(target);
    harness.run();

    let app = harness.state();
    let notebook = app.board().notes()[0].notebook_id;
    let stored = app.store().notes(notebook).unwrap();
    assert_eq!(stored[0].title, "Nota 3");
    assert_eq!(stored, app.board().notes());
}

#[test]
fn a_note_from_claude_shows_a_badge() {
    let test = TestStore::new();
    let inbox = test.inbox();
    test.note(inbox, "mía", "texto");
    let when = "2026-12-05T11:00:00.000Z".to_owned();
    let pulled = NoteRow {
        id: uuid::Uuid::now_v7().to_string(),
        notebook_id: inbox.to_string(),
        title: "de claude".into(),
        body: "hola".into(),
        position: "8180".into(),
        pinned: false,
        origin: "mcp".into(),
        created_at: when.clone(),
        updated_at: when,
        deleted_at: None,
        rev: 5,
    };
    test.store
        .apply_pull(&PullResponse {
            notebooks: vec![],
            notes: vec![pulled],
            next_since: 5,
            has_more: false,
        })
        .unwrap();

    let ui = start(test);

    let badge = ui.get_by_label(strings::FROM_CLAUDE).rect();
    assert!(ui.get_by_label("de claude").rect().contains_rect(badge));
}
