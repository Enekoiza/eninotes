//! The cards of one notebook, in board order.

use uuid::Uuid;

use crate::position::Position;

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: Uuid,
    pub position: Position,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default)]
pub struct Board {
    cards: Vec<Card>,
}

impl Board {
    pub fn new(mut cards: Vec<Card>) -> Self {
        cards.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
        Self { cards }
    }

    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    /// Moves a card into the gap before the card currently at `gap`;
    /// `gap == len` appends. Returns whether anything changed.
    ///
    /// Only the moved card gets a new position (FR-RO-03), except when it lands
    /// between cards sharing one key (two offline PCs): no key fits there, so
    /// the tied cards after the gap are re-keyed too.
    pub fn move_card(&mut self, id: Uuid, gap: usize) -> bool {
        let Some(from) = self.cards.iter().position(|c| c.id == id) else {
            return false;
        };
        let gap = gap.min(self.cards.len());
        let to = if gap > from { gap - 1 } else { gap };
        if to == from {
            return false;
        }
        let card = self.cards.remove(from);
        self.cards.insert(to, card);
        self.rekey(to);
        true
    }

    /// Gives `cards[at]`, and any card tied with its left neighbour, fresh keys.
    fn rekey(&mut self, at: usize) {
        let mut lower = at.checked_sub(1).map(|i| self.cards[i].position.clone());
        let end = (at + 1..self.cards.len())
            .find(|&i| lower.as_ref().is_none_or(|l| self.cards[i].position > *l))
            .unwrap_or(self.cards.len());
        let upper = self.cards.get(end).map(|c| c.position.clone());
        for card in &mut self.cards[at..end] {
            card.position = Position::between(lower.as_ref(), upper.as_ref())
                .expect("upper bound sorts after every new key");
            lower = Some(card.position.clone());
        }
    }
}

fn sort_key(card: &Card) -> (&Position, Uuid) {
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
pub fn sample_cards(count: usize) -> Vec<Card> {
    let mut previous: Option<Position> = None;
    (1..=count)
        .map(|number| {
            let position = Position::between(previous.as_ref(), None)
                .expect("an open upper bound always has room");
            previous = Some(position.clone());
            Card {
                id: Uuid::now_v7(),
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

    fn card(id: u128, position: &Position, title: &str) -> Card {
        Card {
            id: Uuid::from_u128(id),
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
        board.cards().iter().map(|c| c.title.as_str()).collect()
    }

    fn id_of(board: &Board, title: &str) -> Uuid {
        board.cards().iter().find(|c| c.title == title).unwrap().id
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
    fn move_card_to_index_reorders() {
        for (title, gap, expected) in [
            ("c", 0, "cabd"),
            ("a", 3, "bcad"),
            ("d", 1, "adbc"),
            ("a", 4, "bcda"),
        ] {
            let mut board = board(&["a", "b", "c", "d"]);
            assert!(board.move_card(id_of(&board, title), gap));
            assert_eq!(titles(&board), expected, "{title} into gap {gap}");
        }
    }

    #[test]
    fn move_changes_only_the_moved_card() {
        let mut board = board(&["a", "b", "c", "d"]);
        let before = board.cards().to_vec();
        let moved = id_of(&board, "d");
        board.move_card(moved, 1);
        for old in before.iter().filter(|c| c.id != moved) {
            assert!(board.cards().contains(old), "{} was modified", old.title);
        }
    }

    #[test]
    fn move_to_same_place_is_noop() {
        let mut board = board(&["a", "b", "c"]);
        let before = board.cards().to_vec();
        let b = id_of(&board, "b");
        assert!(!board.move_card(b, 1));
        assert!(!board.move_card(b, 2));
        assert!(!board.move_card(Uuid::from_u128(99), 0));
        assert_eq!(board.cards(), before);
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
        assert!(board.move_card(Uuid::from_u128(5), 1));
        assert_eq!(titles(&board), "aebcd");
        // Only the moved card and the ones tied with its left neighbour change.
        assert_eq!(board.cards()[0].position, k[0]);
        assert_eq!(board.cards()[4].position, k[1]);
        assert!(
            board
                .cards()
                .windows(2)
                .all(|w| w[0].position < w[1].position)
        );
    }

    #[test]
    fn sample_cards_are_distinct_and_ordered() {
        let board = Board::new(sample_cards(200));
        assert_eq!(board.cards().len(), 200);
        assert!(
            board
                .cards()
                .windows(2)
                .all(|w| w[0].position < w[1].position)
        );
    }
}
