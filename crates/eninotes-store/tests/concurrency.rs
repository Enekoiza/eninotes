//! Two connections to the same file (the app and a sync thread) must never
//! fail with a busy error.

use eninotes_store::{Settled, Store};

#[test]
fn two_connections_writing_at_once_never_fail_busy() {
    let dir = tempfile::tempdir().expect("temporary folder");
    let path = dir.path().join("eninotes.db");
    let writer = Store::open(&path).unwrap();
    let inbox = writer
        .notebooks()
        .unwrap()
        .iter()
        .find(|n| n.is_default)
        .unwrap()
        .id;
    let syncer = Store::open(&path).unwrap();
    let typing = std::thread::spawn(move || {
        for _ in 0..300 {
            writer.create_note(inbox).unwrap();
        }
    });
    let syncing = std::thread::spawn(move || {
        for _ in 0..300 {
            let sent = syncer.pending_changes(200).unwrap();
            let settled: Vec<_> = sent
                .iter()
                .map(|c| Settled {
                    change_id: c.change_id.clone(),
                    entity: c.entity,
                    id: c.id.clone(),
                    rev: Some(1),
                    content: None,
                })
                .collect();
            syncer.settle_pushed(&settled).unwrap();
        }
    });
    typing.join().unwrap();
    syncing.join().unwrap();
}
