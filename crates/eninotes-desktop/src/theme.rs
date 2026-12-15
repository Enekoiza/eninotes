//! The colour theme the user prefers (FR-ST-01), whatever draws the window.

use crate::strings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The value kept in the settings.
    pub const fn stored(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => strings::THEME_SYSTEM,
            Self::Light => strings::THEME_LIGHT,
            Self::Dark => strings::THEME_DARK,
        }
    }

    /// The preference stored under `value`; anything else follows the system.
    pub fn from_stored(value: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|theme| Some(theme.stored()) == value)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn a_stored_theme_is_read_back() {
        for theme in Theme::ALL {
            assert_eq!(Theme::from_stored(Some(theme.stored())), theme);
        }
    }

    #[test]
    fn anything_else_follows_the_system() {
        assert_eq!(Theme::from_stored(None), Theme::System);
        assert_eq!(Theme::from_stored(Some("sepia")), Theme::System);
    }
}
