//! Timings with 5,000 notes (NFR-01 to 03). Slow to set up and meaningful only
//! optimised: `cargo test --release --test performance -- --ignored --nocapture`.

mod common;

use std::time::{Duration, Instant};

use common::{TestStore, ui::start};
use egui_kittest::kittest::Queryable;
use eninotes_core::{board::Board, note::MAX_BODY_BYTES};
use eninotes_desktop::strings;

const NOTES: usize = 5_000;

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let result = work();
    let elapsed = started.elapsed();
    println!("{what}: {elapsed:?}");
    (result, elapsed)
}

fn within(limit_ms: u64, what: &str, work: impl FnOnce()) {
    let ((), elapsed) = timed(what, work);
    let limit = Duration::from_millis(limit_ms);
    assert!(elapsed < limit, "{what} took {elapsed:?}, limit {limit:?}");
}

fn filled() -> TestStore {
    let test = TestStore::new();
    let inbox = test.inbox();
    for number in 0..NOTES {
        let body = format!(
            "# Nota {number}\n\n{}",
            "Texto de relleno con **negrita**. ".repeat(20)
        );
        test.note(inbox, &format!("Nota {number}"), &body);
    }
    test
}

#[test]
#[ignore = "slow; run in release"]
fn five_thousand_notes() {
    let test = filled();
    let inbox = test.inbox();

    within(100, "search", || {
        assert!(
            !test
                .store
                .search("relleno negrita", None)
                .unwrap()
                .is_empty()
        );
    });
    let mut board = Board::new(test.store.notes(inbox).unwrap());
    let last = board.notes().last().unwrap().id;
    within(50, "persisting a drop", || {
        let changed = board.move_note(last, 1);
        test.store.save_positions(&board, &changed).unwrap();
    });

    // Close the database, so that opening it counts as part of starting.
    let TestStore { store, clock, dir } = test;
    drop(store);
    let (mut ui, startup) = timed("startup to first frames", || {
        start(TestStore::at(dir, clock))
    });
    assert!(startup < Duration::from_secs(1), "startup took {startup:?}");

    // A frame at 60 fps lasts 16.7 ms.
    within(17, "one frame of the board", || ui.step());
}

#[test]
#[ignore = "slow; run in release"]
fn one_megabyte_note() {
    let test = TestStore::new();
    let line = format!("{}\n", "palabra ".repeat(12));
    let mut body = line.repeat(MAX_BODY_BYTES / line.len() + 1);
    body.truncate(MAX_BODY_BYTES - 1000);
    test.note(test.inbox(), "Grande", &body);
    let mut ui = start(test);

    ui.get_by_label("Grande").click();
    timed("opening it", || ui.step());
    timed("an idle frame in the editor", || ui.step());
    ui.get_by_label(strings::BODY_FIELD).focus();
    ui.step();
    ui.get_by_label(strings::BODY_FIELD).type_text("x");
    timed("a keystroke", || ui.step());
    ui.get_by_label(strings::PREVIEW).click();
    ui.step();
    timed("an idle frame in the preview", || ui.step());
}
