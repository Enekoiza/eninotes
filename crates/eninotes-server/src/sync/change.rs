//! Checking a pushed change before anything is written.

use axum::http::StatusCode;
use eninotes_core::{
    note::{MAX_BODY_BYTES, validate_title},
    notebook::validate_name,
    position::Position,
};
use eninotes_proto::{Change, Entity, Group};
use uuid::Uuid;

use crate::error::ApiError;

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
    if !is_rfc3339(text) {
        return Err(bad(
            index,
            format!("`{field}` must be an RFC 3339 time such as 2026-12-06T10:00:00Z"),
        ));
    }
    Ok(text.to_owned())
}

/// `YYYY-MM-DDTHH:MM:SS[.F{1,9}](Z|+HH:MM|-HH:MM)`, ASCII only.
fn is_rfc3339(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = |from: usize, len: usize| -> Option<u32> {
        let part = bytes.get(from..from + len)?;
        part.iter().all(u8::is_ascii_digit).then(|| {
            part.iter()
                .fold(0, |sum, digit| sum * 10 + u32::from(digit - b'0'))
        })
    };
    let literal = |at: usize, expected: u8| bytes.get(at) == Some(&expected);
    let in_range = |value: Option<u32>, low: u32, high: u32| {
        value.is_some_and(|value| (low..=high).contains(&value))
    };
    if !(in_range(digits(0, 4), 0, 9999)
        && literal(4, b'-')
        && in_range(digits(5, 2), 1, 12)
        && literal(7, b'-')
        && in_range(digits(8, 2), 1, 31)
        && literal(10, b'T')
        && in_range(digits(11, 2), 0, 23)
        && literal(13, b':')
        && in_range(digits(14, 2), 0, 59)
        && literal(16, b':')
        && in_range(digits(17, 2), 0, 60))
    {
        return false;
    }
    let mut at = 19;
    if literal(at, b'.') {
        let fraction = bytes[at + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if !(1..=9).contains(&fraction) {
            return false;
        }
        at += 1 + fraction;
    }
    if literal(at, b'Z') {
        return at + 1 == bytes.len();
    }
    (literal(at, b'+') || literal(at, b'-'))
        && in_range(digits(at + 1, 2), 0, 23)
        && literal(at + 3, b':')
        && in_range(digits(at + 4, 2), 0, 59)
        && at + 6 == bytes.len()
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
