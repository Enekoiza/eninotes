//! Where a dragged card would land in the wrapped grid, and how the board scrolls under it.

/// The rectangle of a card, in whatever units the window drawing it uses.
#[derive(Clone, Copy)]
pub struct Cell {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Height of the band at the top and bottom of the board that scrolls it during a drag.
pub const EDGE_BAND: f32 = 48.0;
/// Scroll speed with the pointer at the very edge, in points per second.
pub const MAX_EDGE_SPEED: f32 = 1200.0;

/// How fast the board should scroll while a card is dragged at `pointer_y`
/// over a board whose visible part spans `top` to `bottom`, in points per
/// second. Positive moves the content down (reveals cards above); zero outside
/// the edge bands.
pub fn edge_scroll_speed(pointer_y: f32, top: f32, bottom: f32) -> f32 {
    let band = EDGE_BAND.min((bottom - top) / 2.0);
    if band <= 0.0 {
        return 0.0;
    }
    let into_top = (top + band - pointer_y) / band;
    let into_bottom = (pointer_y - (bottom - band)) / band;
    if into_top > 0.0 {
        MAX_EDGE_SPEED * into_top.min(1.0)
    } else if into_bottom > 0.0 {
        -MAX_EDGE_SPEED * into_bottom.min(1.0)
    } else {
        0.0
    }
}

/// The gap (`0..=cards.len()`) under the pointer, for card cells given in
/// board order, laid out left to right and then top to bottom.
pub fn drop_gap(x: f32, y: f32, cards: &[Cell]) -> usize {
    cards
        .iter()
        .position(|card| {
            let above_row = y < card.top;
            let left_half = y <= card.bottom && x < (card.left + card.right) / 2.0;
            above_row || left_half
        })
        .unwrap_or(cards.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five 100x80 cards in three columns, 10 apart.
    fn grid() -> Vec<Cell> {
        (0..5)
            .map(|i| {
                let left = (i % 3) as f32 * 110.0;
                let top = (i / 3) as f32 * 90.0;
                Cell {
                    left,
                    top,
                    right: left + 100.0,
                    bottom: top + 80.0,
                }
            })
            .collect()
    }

    #[test]
    fn pointer_on_left_half_inserts_before() {
        assert_eq!(drop_gap(120.0, 40.0, &grid()), 1);
    }

    #[test]
    fn pointer_on_right_half_inserts_after() {
        assert_eq!(drop_gap(190.0, 40.0, &grid()), 2);
    }

    #[test]
    fn pointer_past_last_card_appends() {
        assert_eq!(drop_gap(300.0, 130.0, &grid()), 5);
        assert_eq!(drop_gap(50.0, 500.0, &grid()), 5);
    }

    #[test]
    fn handles_row_wrapping() {
        // Right of the first row, left of the second, and the space between.
        assert_eq!(drop_gap(400.0, 40.0, &grid()), 3);
        assert_eq!(drop_gap(10.0, 130.0, &grid()), 3);
        assert_eq!(drop_gap(250.0, 85.0, &grid()), 3);
        assert_eq!(drop_gap(120.0, 130.0, &grid()), 4);
    }

    #[test]
    fn pointer_in_the_middle_does_not_scroll() {
        assert_eq!(edge_scroll_speed(300.0, 0.0, 600.0), 0.0);
    }

    #[test]
    fn pointer_at_the_bottom_edge_scrolls_down_at_full_speed() {
        assert_eq!(edge_scroll_speed(600.0, 0.0, 600.0), -MAX_EDGE_SPEED);
    }

    #[test]
    fn pointer_at_the_top_edge_scrolls_up_at_full_speed() {
        assert_eq!(edge_scroll_speed(0.0, 0.0, 600.0), MAX_EDGE_SPEED);
    }

    #[test]
    fn speed_ramps_up_across_the_band() {
        assert_eq!(
            edge_scroll_speed(600.0 - EDGE_BAND / 2.0, 0.0, 600.0),
            -MAX_EDGE_SPEED / 2.0
        );
        assert_eq!(
            edge_scroll_speed(EDGE_BAND / 2.0, 0.0, 600.0),
            MAX_EDGE_SPEED / 2.0
        );
    }

    #[test]
    fn bands_never_overlap_in_a_short_view() {
        assert_eq!(edge_scroll_speed(30.0, 0.0, 60.0), 0.0);
    }

    #[test]
    fn pointer_outside_the_view_is_clamped() {
        assert_eq!(edge_scroll_speed(700.0, 0.0, 600.0), -MAX_EDGE_SPEED);
    }
}
