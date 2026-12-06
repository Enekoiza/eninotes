//! Checking a pushed change before anything is written.

use axum::http::StatusCode;
use eninotes_core::{
    note::{MAX_BODY_BYTES, validate_title},
    notebook::validate_name,
    position::Position,
};
use eninotes_proto::{Change, Entity, Group};
use uuid::Uuid;

use crate::{
    clock::{civil_from_days, days_from_civil},
    error::ApiError,
};

const MAX_TIMESTAMP_CHARS: usize = 40;
/// The width of the `position` columns.
const MAX_POSITION_BYTES: usize = 1024;
const COLOR_LEN: usize = 7;

/// The values a change carries, one slot per field group.
#[derive(Default)]
pub(super) struct Groups {
    /// Title and body.
    pub content: Option<(String, String)>,
    /// Notebook and position of a note.
    pub placement: Option<(String, String)>,
    /// The position of a notebook.
    pub position: Option<String>,
    pub pinned: Option<bool>,
    pub name: Option<String>,
    pub color: Option<Option<String>>,
    pub deleted_at: Option<Option<String>>,
}

pub(super) struct Parsed {
    /// As the client sent it, so the response can echo it.
    pub change_id: String,
    /// The canonical form, as stored and looked up.
    pub change_key: String,
    pub entity: Entity,
    pub id: String,
    pub base_rev: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
    pub is_default: bool,
    pub groups: Groups,
}

fn bad(index: usize, detail: impl std::fmt::Display) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, format!("change {index}: {detail}"))
}

fn uuid(index: usize, field: &str, text: &str) -> Result<String, ApiError> {
    Uuid::parse_str(text)
        .map(|uuid| uuid.to_string())
        .map_err(|_| bad(index, format!("`{field}` is not a UUID")))
}

fn timestamp(index: usize, field: &str, text: &str) -> Result<String, ApiError> {
    if text.is_empty() || text.chars().count() > MAX_TIMESTAMP_CHARS {
        return Err(bad(
            index,
            format!("`{field}` must have 1 to {MAX_TIMESTAMP_CHARS} characters"),
        ));
    }
    normalise_timestamp(text).ok_or_else(|| {
        bad(
            index,
            format!("`{field}` must be an RFC 3339 time such as 2026-12-06T10:00:00Z"),
        )
    })
}

/// Checks `YYYY-MM-DDTHH:MM:SS[.F{1,9}](Z|+HH:MM|-HH:MM)` (ASCII only) and returns
/// the instant in UTC as `YYYY-MM-DDTHH:MM:SS.mmmZ`. The fraction is cut, not
/// rounded, to milliseconds; a leap second becomes second 59.
fn normalise_timestamp(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let digits = |from: usize, len: usize| -> Option<i64> {
        let part = bytes.get(from..from + len)?;
        part.iter().all(u8::is_ascii_digit).then(|| {
            part.iter()
                .fold(0, |sum, digit| sum * 10 + i64::from(digit - b'0'))
        })
    };
    let literal = |at: usize, expected: u8| bytes.get(at) == Some(&expected);
    let in_range = |value: Option<i64>, low: i64, high: i64| {
        value.filter(|value| (low..=high).contains(value))
    };
    let year = in_range(digits(0, 4), 0, 9999)?;
    let month = in_range(digits(5, 2), 1, 12)?;
    let day = in_range(digits(8, 2), 1, 31)?;
    let hour = in_range(digits(11, 2), 0, 23)?;
    let minute = in_range(digits(14, 2), 0, 59)?;
    let second = in_range(digits(17, 2), 0, 60)?.min(59);
    if !(literal(4, b'-')
        && literal(7, b'-')
        && literal(10, b'T')
        && literal(13, b':')
        && literal(16, b':'))
    {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > days_in_month {
        return None;
    }

    let mut at = 19;
    let mut millis = 0;
    if literal(at, b'.') {
        let fraction = bytes[at + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if !(1..=9).contains(&fraction) {
            return None;
        }
        let kept = fraction.min(3);
        millis = digits(at + 1, kept)? * 10_i64.pow(3 - kept as u32);
        at += 1 + fraction;
    }
    let offset_minutes = if literal(at, b'Z') {
        if at + 1 != bytes.len() {
            return None;
        }
        0
    } else {
        let sign = if literal(at, b'+') {
            1
        } else if literal(at, b'-') {
            -1
        } else {
            return None;
        };
        let hours = in_range(digits(at + 1, 2), 0, 23)?;
        let minutes = in_range(digits(at + 4, 2), 0, 59)?;
        if !literal(at + 3, b':') || at + 6 != bytes.len() {
            return None;
        }
        sign * (hours * 60 + minutes)
    };

    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second
        - offset_minutes * 60;
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    if !(0..=9999).contains(&year) {
        return None;
    }
    let of_day = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (of_day / 3600, of_day % 3600 / 60, of_day % 60);
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    ))
}

fn position(index: usize, text: &str) -> Result<String, ApiError> {
    if text.len() > MAX_POSITION_BYTES {
        return Err(bad(index, "`position` is longer than 1024 characters"));
    }
    Position::parse(text)
        .map(|position| position.to_string())
        .map_err(|_| bad(index, "`position` is not a valid position key"))
}

fn color(index: usize, color: Option<String>) -> Result<Option<String>, ApiError> {
    match color {
        Some(text)
            if text.len() != COLOR_LEN
                || !text.starts_with('#')
                || !text[1..].bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Err(bad(index, "`color` must be #RRGGBB or null"))
        }
        other => Ok(other),
    }
}

pub(super) fn parse(index: usize, change: Change) -> Result<Parsed, ApiError> {
    let id = uuid(index, "id", &change.id)?;
    let change_key = uuid(index, "change_id", &change.change_id)?;
    if change.base_rev.is_some_and(|rev| rev < 0) {
        return Err(bad(index, "`base_rev` cannot be negative"));
    }
    let updated_at = timestamp(index, "updated_at", &change.updated_at)?;
    let created_at = match (&change.created_at, change.base_rev) {
        (Some(text), _) => timestamp(index, "created_at", text)?,
        (None, None) => return Err(bad(index, "a new row needs `created_at`")),
        (None, Some(_)) => updated_at.clone(),
    };

    let mut groups = Groups::default();
    let mut seen = Vec::new();
    for group in change.groups {
        let (label, allowed) = match &group {
            Group::Content { .. } => ("content", change.entity == Entity::Note),
            Group::Placement { .. } => ("placement", change.entity == Entity::Note),
            Group::Position { .. } => ("position", change.entity == Entity::Notebook),
            Group::Flags { .. } => ("flags", change.entity == Entity::Note),
            Group::Name { .. } => ("name", change.entity == Entity::Notebook),
            Group::Color { .. } => ("color", change.entity == Entity::Notebook),
            Group::Lifecycle { .. } => ("lifecycle", true),
        };
        if !allowed {
            return Err(bad(
                index,
                format!("`{label}` does not belong to this entity"),
            ));
        }
        if seen.contains(&label) {
            return Err(bad(index, format!("`{label}` appears twice")));
        }
        seen.push(label);
        match group {
            Group::Content { title, body } => {
                if validate_title(&title).is_err() {
                    return Err(bad(index, "`title` has more than 200 characters"));
                }
                if body.len() > MAX_BODY_BYTES {
                    return Err(ApiError::new(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        format!("change {index}: `body` is larger than 1 MiB"),
                    ));
                }
                groups.content = Some((title, body));
            }
            Group::Placement {
                notebook_id,
                position: key,
            } => {
                groups.placement = Some((
                    uuid(index, "notebook_id", &notebook_id)?,
                    position(index, &key)?,
                ));
            }
            Group::Position { position: key } => groups.position = Some(position(index, &key)?),
            Group::Flags { pinned } => groups.pinned = Some(pinned),
            Group::Name { name } => {
                let name = validate_name(&name)
                    .map_err(|_| bad(index, "`name` must have 1 to 100 characters"))?;
                groups.name = Some(name.to_owned());
            }
            Group::Color { color: value } => groups.color = Some(color(index, value)?),
            Group::Lifecycle { deleted_at } => {
                let deleted_at = deleted_at
                    .map(|text| timestamp(index, "deleted_at", &text))
                    .transpose()?;
                groups.deleted_at = Some(deleted_at);
            }
        }
    }

    let parsed = Parsed {
        change_id: change.change_id,
        change_key,
        entity: change.entity,
        id,
        base_rev: change.base_rev,
        created_at,
        updated_at,
        is_default: change.is_default,
        groups,
    };
    if parsed.base_rev.is_none() {
        require_every_group(index, &parsed)?;
    } else if seen.is_empty() {
        return Err(bad(index, "an edit needs at least one group"));
    }
    Ok(parsed)
}

/// A new row is written in one go, so it must say everything the row needs.
fn require_every_group(index: usize, parsed: &Parsed) -> Result<(), ApiError> {
    let groups = &parsed.groups;
    let missing = match parsed.entity {
        Entity::Note => [
            ("content", groups.content.is_none()),
            ("placement", groups.placement.is_none()),
            ("flags", groups.pinned.is_none()),
        ],
        Entity::Notebook => [
            ("name", groups.name.is_none()),
            ("position", groups.position.is_none()),
            ("color", groups.color.is_none()),
        ],
    };
    match missing.iter().find(|(_, absent)| *absent) {
        Some((label, _)) => Err(bad(index, format!("a new row needs `{label}`"))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::normalise_timestamp;

    fn normalised(text: &str) -> Option<String> {
        normalise_timestamp(text)
    }

    #[test]
    fn keeps_the_desktop_format() {
        assert_eq!(
            normalised("2026-12-06T10:00:00.123Z").as_deref(),
            Some("2026-12-06T10:00:00.123Z")
        );
    }

    #[test]
    fn pads_and_truncates_the_fraction() {
        for (text, expected) in [
            ("2026-12-06T10:00:00Z", "2026-12-06T10:00:00.000Z"),
            ("2026-12-06T10:00:00.1Z", "2026-12-06T10:00:00.100Z"),
            ("2026-12-06T10:00:00.123456789Z", "2026-12-06T10:00:00.123Z"),
            ("2026-12-31T23:59:59.9999Z", "2026-12-31T23:59:59.999Z"),
        ] {
            assert_eq!(normalised(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn converts_offsets_to_utc() {
        for (text, expected) in [
            ("2026-12-06T11:30:00+01:00", "2026-12-06T10:30:00.000Z"),
            ("2026-01-01T00:30:00+01:00", "2025-12-31T23:30:00.000Z"),
            ("2024-02-28T23:30:00-01:00", "2024-02-29T00:30:00.000Z"),
            ("2026-02-28T23:30:00-01:00", "2026-03-01T00:30:00.000Z"),
            ("2026-12-06T10:00:00-00:00", "2026-12-06T10:00:00.000Z"),
        ] {
            assert_eq!(normalised(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn rejects_days_the_month_does_not_have() {
        for text in [
            "2026-02-29T10:00:00Z",
            "2026-02-31T10:00:00Z",
            "2026-04-31T10:00:00Z",
            "1900-02-29T10:00:00Z",
        ] {
            assert_eq!(normalised(text), None, "{text}");
        }
        for text in ["2000-02-29T10:00:00Z", "2024-02-29T10:00:00Z"] {
            assert!(normalised(text).is_some(), "{text}");
        }
    }

    #[test]
    fn clamps_a_leap_second() {
        assert_eq!(
            normalised("2016-12-31T23:59:60Z").as_deref(),
            Some("2016-12-31T23:59:59.000Z")
        );
    }

    #[test]
    fn rejects_instants_outside_years_0000_to_9999() {
        assert_eq!(normalised("0000-01-01T00:00:00+00:01"), None);
        assert_eq!(normalised("9999-12-31T23:59:30-00:01"), None);
    }

    #[test]
    fn rejects_malformed_text() {
        for text in [
            "2026-12-06T10:00:00Zé",
            "yesterday",
            "2026-13-06T10:00:00Z",
            "2026-12-06 10:00:00Z",
            "2026-12-06T10:00:00",
            "2026-12-06T10:00:00.Z",
        ] {
            assert_eq!(normalised(text), None, "{text}");
        }
    }
}
