//! The notes of one notebook, in board order.

use std::ops::Range;

use uuid::Uuid;

use crate::{note::Note, position::Position};

#[derive(Clone, Debug, Default)]
pub struct Board {
    notes: Vec<Note>,
}

impl Board {
    pub fn new(mut notes: Vec<Note>) -> Self {
        notes.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
        Self { notes }
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The key that puts a note first in its group (FR-NT-01).
    pub fn top_position(&self, pinned: bool) -> Position {
        let first = self.notes[self.group(pinned)].first();
        Position::between(None, first.map(|n| &n.position))
            .expect("an open lower bound always has room")
    }

    pub fn insert(&mut self, note: Note) {
        let at = self
            .notes
            .partition_point(|n| sort_key(n) < sort_key(&note));
        self.notes.insert(at, note);
    }

    /// Moves a card into the gap before the card currently at `gap`;
    /// `gap == len` appends. Returns the ids of the notes whose position changed,
    /// or none if the note stayed where it was. A note stays
    /// among the pinned or unpinned notes, whichever it belongs to.
    ///
    /// Only the moved card gets a new position (FR-RO-03), except when it lands
    /// between cards sharing one key (two offline PCs): no key fits there, so
    /// the tied cards after the gap are re-keyed too.
    pub fn move_note(&mut self, id: Uuid, gap: usize) -> Vec<Uuid> {
        let Some(from) = self.notes.iter().position(|c| c.id == id) else {
            return Vec::new();
        };
        let group = self.group(self.notes[from].pinned);
        let gap = gap.clamp(group.start, group.end);
        let to = if gap > from { gap - 1 } else { gap };
        if to == from {
            return Vec::new();
        }
        let note = self.notes.remove(from);
        self.notes.insert(to, note);
        self.rekey(to)
    }

    /// The indexes of the pinned or of the unpinned notes.
    fn group(&self, pinned: bool) -> Range<usize> {
        let split = self.notes.partition_point(|n| n.pinned);
        if pinned {
            0..split
        } else {
            split..self.notes.len()
        }
    }

    /// Gives `cards[at]`, and any card tied with its left neighbour, fresh keys.
    fn rekey(&mut self, at: usize) -> Vec<Uuid> {
        // Keys are only compared within a group.
        let group = self.group(self.notes[at].pinned);
        let mut lower = (at > group.start).then(|| self.notes[at - 1].position.clone());
        let end = (at + 1..group.end)
            .find(|&i| lower.as_ref().is_none_or(|l| self.notes[i].position > *l))
            .unwrap_or(group.end);
        let upper = self.notes[..group.end].get(end).map(|n| n.position.clone());
        for note in &mut self.notes[at..end] {
            note.position = Position::between(lower.as_ref(), upper.as_ref())
                .expect("upper bound sorts after every new key");
            lower = Some(note.position.clone());
        }
        self.notes[at..end].iter().map(|n| n.id).collect()
    }
}

fn sort_key(note: &Note) -> (bool, &Position, Uuid) {
    (!note.pinned, &note.position, note.id)
}

const SAMPLE_MARKDOWN: &str = "# Nota de ejemplo

Texto con **negrita**, *cursiva*, `código` y un [enlace](https://commonmark.org).

## Lista

- Arrastra una tarjeta para reordenarla
- [x] Claves fraccionarias
- [ ] Decidir el framework

> Una cita, para ver cómo queda.

```rust
fn main() {
    println!(\"Hola\");
}
```

| Fase | Estado |
| ---- | ------ |
| M0   | En curso |
| M1   | Pendiente |
";

/// Throwaway content for the M0 spike; M1 reads notes from SQLite.
pub fn sample_notes(count: usize) -> Vec<Note> {
    let mut previous: Option<Position> = None;
    (1..=count)
        .map(|number| {
            let position = Position::between(previous.as_ref(), None)
                .expect("an open upper bound always has room");
            previous = Some(position.clone());
            Note {
                id: Uuid::now_v7(),
                notebook_id: Uuid::nil(),
                pinned: false,
                updated_at: String::new(),
                position,
                title: format!("Nota {number}"),
                body: if number == 1 {
                    SAMPLE_MARKDOWN.to_owned()
                } else {
                    format!(
                        "Contenido de la **nota {number}**.

- Primer punto
- Segundo punto"
                    )
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: u128, position: &Position, title: &str) -> Note {
        Note {
            id: Uuid::from_u128(id),
            notebook_id: Uuid::nil(),
            pinned: false,
            updated_at: String::new(),
            position: position.clone(),
            title: title.to_owned(),
            body: String::new(),
        }
    }

    fn keys(count: usize) -> Vec<Position> {
        let mut keys: Vec<Position> = Vec::new();
        for _ in 0..count {
            keys.push(Position::between(keys.last(), None).expect("ordered bounds"));
        }
        keys
    }

    fn board(titles: &[&str]) -> Board {
        let cards = titles.iter().zip(keys(titles.len())).enumerate();
        Board::new(
            cards
                .map(|(i, (title, key))| card(i as u128 + 1, &key, title))
                .collect(),
        )
    }

    fn titles(board: &Board) -> String {
        board.notes().iter().map(|c| c.title.as_str()).collect()
    }

    fn id_of(board: &Board, title: &str) -> Uuid {
        board.notes().iter().find(|c| c.title == title).unwrap().id
    }

    #[test]
    fn orders_by_position_then_id() {
        let k = keys(2);
        let board = Board::new(vec![
            card(3, &k[1], "c"),
            card(2, &k[0], "b"),
            card(1, &k[0], "a"),
        ]);
        assert_eq!(titles(&board), "abc");
    }

    #[test]
    fn move_note_to_index_reorders() {
        for (title, gap, expected) in [
            ("c", 0, "cabd"),
            ("a", 3, "bcad"),
            ("d", 1, "adbc"),
            ("a", 4, "bcda"),
        ] {
            let mut board = board(&["a", "b", "c", "d"]);
            assert!(!board.move_note(id_of(&board, title), gap).is_empty());
            assert_eq!(titles(&board), expected, "{title} into gap {gap}");
        }
    }

    #[test]
    fn move_changes_only_the_moved_card() {
        let mut board = board(&["a", "b", "c", "d"]);
        let before = board.notes().to_vec();
        let moved = id_of(&board, "d");
        board.move_note(moved, 1);
        for old in before.iter().filter(|c| c.id != moved) {
            assert!(board.notes().contains(old), "{} was modified", old.title);
        }
    }

    #[test]
    fn move_to_same_place_is_noop() {
        let mut board = board(&["a", "b", "c"]);
        let before = board.notes().to_vec();
        let b = id_of(&board, "b");
        assert!(board.move_note(b, 1).is_empty());
        assert!(board.move_note(b, 2).is_empty());
        assert!(board.move_note(Uuid::from_u128(99), 0).is_empty());
        assert_eq!(board.notes(), before);
    }

    #[test]
    fn move_between_duplicate_keys_still_works() {
        let k = keys(3);
        let mut board = Board::new(vec![
            card(1, &k[0], "a"),
            card(2, &k[0], "b"),
            card(3, &k[0], "c"),
            card(4, &k[1], "d"),
            card(5, &k[2], "e"),
        ]);
        assert!(!board.move_note(Uuid::from_u128(5), 1).is_empty());
        assert_eq!(titles(&board), "aebcd");
        // Only the moved card and the ones tied with its left neighbour change.
        assert_eq!(board.notes()[0].position, k[0]);
        assert_eq!(board.notes()[4].position, k[1]);
        assert!(
            board
                .notes()
                .windows(2)
                .all(|w| w[0].position < w[1].position)
        );
    }

    fn pinned_board(titles: &[&str], pinned: &[&str]) -> Board {
        let mut notes = board(titles).notes().to_vec();
        for note in &mut notes {
            note.pinned = pinned.contains(&note.title.as_str());
        }
        Board::new(notes)
    }

    #[test]
    fn pinned_sort_first() {
        let board = pinned_board(&["a", "b", "c", "d"], &["c", "d"]);
        assert_eq!(titles(&board), "cdab");
    }

    #[test]
    fn move_is_clamped_to_its_group() {
        // Shown as "cdab": c and d are pinned and have the larger keys.
        let mut board = pinned_board(&["a", "b", "c", "d"], &["c", "d"]);
        assert!(!board.move_note(id_of(&board, "c"), 4).is_empty());
        assert_eq!(titles(&board), "dcab");
        assert!(!board.move_note(id_of(&board, "b"), 0).is_empty());
        assert_eq!(titles(&board), "dcba");
        // The keys still reproduce this order after a reload.
        assert_eq!(titles(&Board::new(board.notes().to_vec())), "dcba");
    }

    #[test]
    fn new_note_goes_to_top() {
        let mut board = pinned_board(&["a", "b", "c"], &["c"]);
        let mut new = card(9, &board.top_position(false), "n");
        board.insert(new.clone());
        assert_eq!(titles(&board), "cnab");
        new = card(10, &board.top_position(true), "p");
        new.pinned = true;
        board.insert(new);
        assert_eq!(titles(&board), "pcnab");
        assert_eq!(titles(&Board::new(board.notes().to_vec())), "pcnab");
    }

    #[test]
    fn sample_notes_are_distinct_and_ordered() {
        let board = Board::new(sample_notes(200));
        assert_eq!(board.notes().len(), 200);
        assert!(
            board
                .notes()
                .windows(2)
                .all(|w| w[0].position < w[1].position)
        );
    }
}
