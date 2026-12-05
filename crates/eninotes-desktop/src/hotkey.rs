//! The system-wide Ctrl+Alt+N of the quick capture (FR-ST-04). It only works
//! while the app is running.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use eframe::egui::Context;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

/// Registers the hotkey; it works for as long as the manager is kept.
/// Must be called on the thread that runs the window's event loop.
pub fn register(
    ctx: Context,
    pressed: Arc<AtomicBool>,
) -> Result<GlobalHotKeyManager, global_hotkey::Error> {
    let manager = GlobalHotKeyManager::new()?;
    manager.register(HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::ALT),
        Code::KeyN,
    ))?;
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            pressed.store(true, Ordering::SeqCst);
            // Wakes the app even if it is minimised.
            ctx.request_repaint();
        }
    }));
    Ok(manager)
}
