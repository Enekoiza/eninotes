//! Where a dragged card would land in the wrapped grid, and how the board scrolls under it.

use eframe::egui::{Pos2, Rangef, Rect};

/// Height of the band at the top and bottom of the board that scrolls it during a drag.
pub const EDGE_BAND: f32 = 48.0;
/// Scroll speed with the pointer at the very edge, in points per second.
pub const MAX_EDGE_SPEED: f32 = 1200.0;

/// How fast the board should scroll while a card is dragged at `pointer_y`
/// over a board whose visible part spans `view`, in points per second.
/// Positive moves the content down (reveals cards above), as in
/// `Ui::scroll_with_delta`; zero outside the edge bands.
pub fn edge_scroll_speed(pointer_y: f32, view: Rangef) -> f32 {
    let band = EDGE_BAND.min(view.span() / 2.0);
    if band <= 0.0 {
        return 0.0;
    }
    let into_top = (view.min + band - pointer_y) / band;
    let into_bottom = (pointer_y - (view.max - band)) / band;
    if into_top > 0.0 {
        MAX_EDGE_SPEED * into_top.min(1.0)
    } else if into_bottom > 0.0 {
        -MAX_EDGE_SPEED * into_bottom.min(1.0)
    } else {
        0.0
    }
}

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

    #[test]
    fn pointer_in_the_middle_does_not_scroll() {
        let view = Rangef::new(0.0, 600.0);
        assert_eq!(edge_scroll_speed(300.0, view), 0.0);
    }

    #[test]
    fn pointer_at_the_bottom_edge_scrolls_down_at_full_speed() {
        let view = Rangef::new(0.0, 600.0);
        assert_eq!(edge_scroll_speed(600.0, view), -MAX_EDGE_SPEED);
    }

    #[test]
    fn pointer_at_the_top_edge_scrolls_up_at_full_speed() {
        let view = Rangef::new(0.0, 600.0);
        assert_eq!(edge_scroll_speed(0.0, view), MAX_EDGE_SPEED);
    }

    #[test]
    fn speed_ramps_up_across_the_band() {
        let view = Rangef::new(0.0, 600.0);
        assert_eq!(
            edge_scroll_speed(600.0 - EDGE_BAND / 2.0, view),
            -MAX_EDGE_SPEED / 2.0
        );
        assert_eq!(
            edge_scroll_speed(EDGE_BAND / 2.0, view),
            MAX_EDGE_SPEED / 2.0
        );
    }

    #[test]
    fn bands_never_overlap_in_a_short_view() {
        let view = Rangef::new(0.0, 60.0);
        assert_eq!(edge_scroll_speed(30.0, view), 0.0);
    }

    #[test]
    fn pointer_outside_the_view_is_clamped() {
        let view = Rangef::new(0.0, 600.0);
        assert_eq!(edge_scroll_speed(700.0, view), -MAX_EDGE_SPEED);
    }
}
