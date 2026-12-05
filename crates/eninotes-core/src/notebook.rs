//! A notebook and the limits on its name (FR-NB-01).

use uuid::Uuid;

use crate::position::Position;

/// Longest name, in characters.
pub const MAX_NAME_CHARS: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Notebook {
    pub id: Uuid,
    pub position: Position,
    pub name: String,
    /// `#RRGGBB`, or none.
    pub color: Option<String>,
    /// The Inbox, which cannot be deleted (FR-NB-05).
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
}

/// The name as it should be stored: trimmed, 1 to 100 characters.
pub fn validate_name(name: &str) -> Result<&str, NameError> {
    let name = name.trim();
    match name.chars().count() {
        0 => Err(NameError::Empty),
        count if count > MAX_NAME_CHARS => Err(NameError::TooLong),
        _ => Ok(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_or_long_notebook_name() {
        assert_eq!(validate_name("  Trabajo "), Ok("Trabajo"));
        assert_eq!(
            validate_name(&"ñ".repeat(100)),
            Ok("ñ".repeat(100).as_str())
        );
        assert_eq!(validate_name("   "), Err(NameError::Empty));
        assert_eq!(validate_name(&"ñ".repeat(101)), Err(NameError::TooLong));
    }
}
