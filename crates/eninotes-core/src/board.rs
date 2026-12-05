//! The notes of one notebook, in board order.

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

    /// Moves a card into the gap before the card currently at `gap`;
    /// `gap == len` appends. Returns whether anything changed.
    ///
    /// Only the moved card gets a new position (FR-RO-03), except when it lands
    /// between cards sharing one key (two offline PCs): no key fits there, so
    /// the tied cards after the gap are re-keyed too.
    pub fn move_note(&mut self, id: Uuid, gap: usize) -> bool {
        let Some(from) = self.notes.iter().position(|c| c.id == id) else {
            return false;
        };
        let gap = gap.min(self.notes.len());
        let to = if gap > from { gap - 1 } else { gap };
        if to == from {
            return false;
        }
        let note = self.notes.remove(from);
        self.notes.insert(to, note);
        self.rekey(to);
        true
    }

    /// Gives `cards[at]`, and any card tied with its left neighbour, fresh keys.
    fn rekey(&mut self, at: usize) {
        let mut lower = at.checked_sub(1).map(|i| self.notes[i].position.clone());
        let end = (at + 1..self.notes.len())
            .find(|&i| lower.as_ref().is_none_or(|l| self.notes[i].position > *l))
            .unwrap_or(self.notes.len());
        let upper = self.notes.get(end).map(|c| c.position.clone());
        for note in &mut self.notes[at..end] {
            note.position = Position::between(lower.as_ref(), upper.as_ref())
                .expect("upper bound sorts after every new key");
            lower = Some(note.position.clone());
        }
    }
}

fn sort_key(card: &Note) -> (&Position, Uuid) {
    (&card.position, card.id)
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
            assert!(board.move_note(id_of(&board, title), gap));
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
        assert!(!board.move_note(b, 1));
        assert!(!board.move_note(b, 2));
        assert!(!board.move_note(Uuid::from_u128(99), 0));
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
        assert!(board.move_note(Uuid::from_u128(5), 1));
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
