//! Sort keys for cards and notebooks (fractional indexing, SRS 4.3).

use std::fmt;

use loro_fractional_index::FractionalIndex;

/// Every key produced by the library ends with this byte.
const TERMINATOR: &str = "80";

/// A sort key whose text form orders byte by byte, as SQLite and `ascii_bin` do.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position(FractionalIndex);

#[derive(Debug, PartialEq, Eq)]
pub enum PositionError {
    /// The lower bound does not sort strictly before the upper bound.
    UnorderedBounds,
    /// The text is not a key produced by this module.
    Malformed,
}

impl fmt::Display for PositionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnorderedBounds => "position bounds are not in ascending order",
            Self::Malformed => "malformed position key",
        })
    }
}

impl std::error::Error for PositionError {}

impl Position {
    /// A key strictly between the bounds; `None` leaves that side open.
    pub fn between(
        lower: Option<&Position>,
        upper: Option<&Position>,
    ) -> Result<Position, PositionError> {
        FractionalIndex::new(lower.map(|p| &p.0), upper.map(|p| &p.0))
            .map(Position)
            .ok_or(PositionError::UnorderedBounds)
    }

    pub fn parse(text: &str) -> Result<Position, PositionError> {
        // The library neither validates nor rejects bad input: it can panic.
        // Lowercase is refused because it would not sort with uppercase keys.
        let is_hex = |b: u8| matches!(b, b'0'..=b'9' | b'A'..=b'F');
        if !text.len().is_multiple_of(2) || !text.ends_with(TERMINATOR) || !text.bytes().all(is_hex)
        {
            return Err(PositionError::Malformed);
        }
        Ok(Position(FractionalIndex::from_hex_string(text)))
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(lower: Option<&Position>, upper: Option<&Position>) -> Position {
        Position::between(lower, upper).expect("ordered bounds")
    }

    fn assert_sorts_before(a: &Position, b: &Position) {
        assert!(a < b, "{a} should sort before {b}");
        assert!(a.to_string() < b.to_string(), "text order of {a} and {b}");
    }

    #[test]
    fn first_key_is_valid() {
        let first = key(None, None);
        assert_eq!(Position::parse(&first.to_string()), Ok(first));
    }

    #[test]
    fn key_after_sorts_after() {
        let first = key(None, None);
        assert_sorts_before(&first, &key(Some(&first), None));
    }

    #[test]
    fn key_before_sorts_before() {
        let first = key(None, None);
        assert_sorts_before(&key(None, Some(&first)), &first);
    }

    #[test]
    fn key_between_sorts_between() {
        let a = key(None, None);
        let c = key(Some(&a), None);
        let b = key(Some(&a), Some(&c));
        assert_sorts_before(&a, &b);
        assert_sorts_before(&b, &c);
    }

    #[test]
    fn rejects_unordered_bounds() {
        let a = key(None, None);
        let b = key(Some(&a), None);
        let unordered = Err(PositionError::UnorderedBounds);
        assert_eq!(Position::between(Some(&b), Some(&a)), unordered);
        assert_eq!(Position::between(Some(&a), Some(&a)), unordered);
    }

    #[test]
    fn rejects_malformed_key() {
        for text in ["", "zz", "80a", "800", "7F", "a080", "ñ80", "a€"] {
            assert_eq!(
                Position::parse(text),
                Err(PositionError::Malformed),
                "{text:?}"
            );
        }
    }

    #[test]
    fn repeated_inserts_stay_ordered_with_bounded_length() {
        let low = key(None, None);
        let mut high = key(Some(&low), None);
        for _ in 0..1_000 {
            let mid = key(Some(&low), Some(&high));
            assert_sorts_before(&low, &mid);
            assert_sorts_before(&mid, &high);
            high = mid;
        }
        // 1,000 inserts here give a 20-character key; the bound is deliberately loose.
        assert!(high.to_string().len() <= 300, "{high}");
    }

    #[test]
    fn inserting_between_keys_made_by_repeated_prepends_works() {
        let mut keys = vec![key(None, None)];
        for _ in 0..400 {
            let top = key(None, Some(&keys[0]));
            assert_sorts_before(&top, &keys[0]);
            keys.insert(0, top);
        }
        for pair in keys.windows(2) {
            let mid = key(Some(&pair[0]), Some(&pair[1]));
            assert_sorts_before(&pair[0], &mid);
            assert_sorts_before(&mid, &pair[1]);
        }
    }
}
