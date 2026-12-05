//! The theme menu (FR-ST-01).

use eframe::egui::{ThemePreference, Ui};

use crate::{app::App, strings};

const THEMES: [(ThemePreference, &str, &str); 3] = [
    (ThemePreference::System, "system", strings::THEME_SYSTEM),
    (ThemePreference::Light, "light", strings::THEME_LIGHT),
    (ThemePreference::Dark, "dark", strings::THEME_DARK),
];

/// The preference stored under `value`; anything else follows the system.
pub fn theme_from(value: Option<&str>) -> ThemePreference {
    THEMES
        .iter()
        .find(|(_, stored, _)| Some(*stored) == value)
        .map_or(ThemePreference::System, |(theme, ..)| *theme)
}

pub fn theme_menu(app: &mut App, ui: &mut Ui) {
    ui.menu_button(strings::THEME, |ui| {
        for (theme, stored, label) in THEMES {
            if ui.radio(app.theme == theme, label).clicked() {
                app.set_theme(theme, stored);
                ui.ctx().request_repaint();
            }
        }
    });
}
