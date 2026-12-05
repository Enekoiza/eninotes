//! Where a dragged card would land in the wrapped grid.

use eframe::egui::{Pos2, Rect};

/// The gap (`0..=cards.len()`) under the pointer, for card rects given in
/// board order, laid out left to right and then top to bottom.
pub fn drop_gap(pointer: Pos2, cards: &[Rect]) -> usize {
    cards
        .iter()
        .position(|card| {
            let above_row = pointer.y < card.top();
            let left_half = pointer.y <= card.bottom() && pointer.x < card.center().x;
            above_row || left_half
        })
        .unwrap_or(cards.len())
}

#[cfg(test)]
mod tests {
    use eframe::egui::{pos2, vec2};

    use super::*;

    /// Five 100x80 cards in three columns, 10 apart.
    fn grid() -> Vec<Rect> {
        (0..5)
            .map(|i| {
                let min = pos2((i % 3) as f32 * 110.0, (i / 3) as f32 * 90.0);
                Rect::from_min_size(min, vec2(100.0, 80.0))
            })
            .collect()
    }

    #[test]
    fn pointer_on_left_half_inserts_before() {
        assert_eq!(drop_gap(pos2(120.0, 40.0), &grid()), 1);
    }

    #[test]
    fn pointer_on_right_half_inserts_after() {
        assert_eq!(drop_gap(pos2(190.0, 40.0), &grid()), 2);
    }

    #[test]
    fn pointer_past_last_card_appends() {
        assert_eq!(drop_gap(pos2(300.0, 130.0), &grid()), 5);
        assert_eq!(drop_gap(pos2(50.0, 500.0), &grid()), 5);
    }

    #[test]
    fn handles_row_wrapping() {
        // Right of the first row, left of the second, and the space between.
        assert_eq!(drop_gap(pos2(400.0, 40.0), &grid()), 3);
        assert_eq!(drop_gap(pos2(10.0, 130.0), &grid()), 3);
        assert_eq!(drop_gap(pos2(250.0, 85.0), &grid()), 3);
        assert_eq!(drop_gap(pos2(120.0, 130.0), &grid()), 4);
    }
}
