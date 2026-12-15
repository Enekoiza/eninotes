//! What Slint asks while something is dragged: the payload, the gap under the
//! pointer and the speed to scroll at.

use std::rc::Rc;

use slint::{ComponentHandle, DataTransfer, SharedString};

use super::{Drag, MainWindow};
use crate::drop_target::{Cell, drop_gap, edge_scroll_speed};

/// What a drag inside the window carries.
enum Payload {
    Card(SharedString),
    Notebook(SharedString),
}

fn transfer(payload: Payload) -> DataTransfer {
    let mut data = DataTransfer::default();
    data.set_user_data(Rc::new(payload));
    data
}

fn payload(data: &DataTransfer) -> Option<Rc<Payload>> {
    data.user_data()?.downcast().ok()
}

pub(super) fn connect(window: &MainWindow) {
    let drag = window.global::<Drag>();
    drag.on_card_payload(|id| transfer(Payload::Card(id)));
    drag.on_notebook_payload(|id| transfer(Payload::Notebook(id)));
    drag.on_card_of(|data| match payload(&data).as_deref() {
        Some(Payload::Card(id)) => id.clone(),
        _ => SharedString::new(),
    });
    drag.on_notebook_of(|data| match payload(&data).as_deref() {
        Some(Payload::Notebook(id)) => id.clone(),
        _ => SharedString::new(),
    });
    drag.on_gap(|x, y, columns, width, height, spacing, count| {
        let columns = usize::try_from(columns).unwrap_or(1).max(1);
        let cells: Vec<Cell> = (0..usize::try_from(count).unwrap_or(0))
            .map(|index| {
                let left = (index % columns) as f32 * (width + spacing);
                let top = (index / columns) as f32 * (height + spacing);
                Cell {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                }
            })
            .collect();
        drop_gap(x, y, &cells) as i32
    });
    drag.on_scroll_speed(|y, height| edge_scroll_speed(y, 0.0, height));
}
