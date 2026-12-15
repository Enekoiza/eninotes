//! The theme menu (FR-ST-01).

use eframe::egui::{ThemePreference, Ui};

use crate::{app::App, strings, theme::Theme};

/// What egui calls the theme.
pub fn preference(theme: Theme) -> ThemePreference {
    match theme {
        Theme::System => ThemePreference::System,
        Theme::Light => ThemePreference::Light,
        Theme::Dark => ThemePreference::Dark,
    }
}

pub fn theme_menu(app: &mut App, ui: &mut Ui) {
    ui.menu_button(strings::THEME, |ui| {
        for theme in Theme::ALL {
            if ui.radio(app.theme == theme, theme.label()).clicked() {
                app.set_theme(theme);
                ui.ctx().request_repaint();
            }
        }
    });
}
