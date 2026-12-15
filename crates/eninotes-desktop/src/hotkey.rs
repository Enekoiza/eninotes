//! The system-wide Ctrl+Shift+Alt+N of the quick capture (FR-ST-04). It only
//! works while the app is running.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::window::Repaint;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

fn shortcut() -> HotKey {
    HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::SHIFT | Modifiers::ALT),
        Code::KeyN,
    )
}

/// Registers the hotkey; it works for as long as the manager is kept.
/// Must be called on the thread that runs the window's event loop.
pub fn register(
    repaint: Repaint,
    pressed: Arc<AtomicBool>,
) -> Result<GlobalHotKeyManager, global_hotkey::Error> {
    let manager = GlobalHotKeyManager::new()?;
    manager.register(shortcut())?;
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            pressed.store(true, Ordering::SeqCst);
            // Wakes the app even if it is minimised.
            repaint.request_repaint();
        }
    }));
    Ok(manager)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_capture_is_ctrl_shift_alt_n() {
        let expected = HotKey::new(
            Some(Modifiers::CONTROL | Modifiers::SHIFT | Modifiers::ALT),
            Code::KeyN,
        );
        assert_eq!(shortcut(), expected);
    }
}
