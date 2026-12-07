//! A note and the limits on its content (FR-NT-02, NFR-17).

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use uuid::Uuid;

use crate::position::Position;

/// Longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 200;
/// Largest body, in bytes of UTF-8.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
/// From this size on the user is warned that the limit is close.
pub const WARN_BODY_BYTES: usize = MAX_BODY_BYTES / 10 * 9;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: Uuid,
    pub notebook_id: Uuid,
    pub position: Position,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    /// Created or changed through the MCP server (FR-NT-09).
    pub from_mcp: bool,
    /// UTC, ISO 8601 (SRS 4.2).
    pub updated_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodySize {
    Fits,
    NearLimit,
    TooLarge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleTooLong;

pub fn validate_title(title: &str) -> Result<(), TitleTooLong> {
    if title.chars().count() > MAX_TITLE_CHARS {
        Err(TitleTooLong)
    } else {
        Ok(())
    }
}

pub fn body_size(body: &str) -> BodySize {
    match body.len() {
        len if len > MAX_BODY_BYTES => BodySize::TooLarge,
        len if len >= WARN_BODY_BYTES => BodySize::NearLimit,
        _ => BodySize::Fits,
    }
}

/// The first `max_lines` lines of the rendered body, without Markdown markers.
pub fn excerpt(body: &str, max_lines: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let flush = |line: &mut String, lines: &mut Vec<String>| {
        let text = std::mem::take(line);
        if !text.trim().is_empty() {
            lines.push(text.trim().to_owned());
        }
    };
    let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    // The parser is lazy, so a long body costs no more than its first lines.
    for event in Parser::new_ext(body, options) {
        match event {
            Event::Text(text) => {
                // Code blocks arrive with their line breaks inside the text.
                for (i, part) in text.split('\n').enumerate() {
                    if i > 0 {
                        flush(&mut line, &mut lines);
                    }
                    line.push_str(part);
                }
            }
            Event::Code(code) => line.push_str(&code),
            Event::End(TagEnd::TableCell) => line.push(' '),
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::TableHead
                | TagEnd::TableRow,
            ) => flush(&mut line, &mut lines),
            // A nested list starts on its own line.
            Event::Start(Tag::List(_)) => flush(&mut line, &mut lines),
            _ => {}
        }
        if lines.len() >= max_lines {
            break;
        }
    }
    flush(&mut line, &mut lines);
    lines.truncate(max_lines);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_long_title() {
        assert_eq!(validate_title(""), Ok(()));
        assert_eq!(validate_title(&"ñ".repeat(200)), Ok(()));
        assert_eq!(validate_title(&"ñ".repeat(201)), Err(TitleTooLong));
    }

    #[test]
    fn warns_then_blocks_body_size() {
        let body = |bytes: usize| "a".repeat(bytes);
        assert_eq!(body_size(&body(WARN_BODY_BYTES - 1)), BodySize::Fits);
        assert_eq!(body_size(&body(WARN_BODY_BYTES)), BodySize::NearLimit);
        assert_eq!(body_size(&body(MAX_BODY_BYTES)), BodySize::NearLimit);
        assert_eq!(body_size(&body(MAX_BODY_BYTES + 1)), BodySize::TooLarge);
    }

    #[test]
    fn excerpt_is_plain_text() {
        let body = "# Título\n\nTexto con **negrita** y [enlace](https://a.es).\n\n\
                    - [x] uno\n- `dos`\n\n> cita\n\n| a | b |\n| - | - |\n| c | d |\n";
        assert_eq!(
            excerpt(body, 10),
            "Título\nTexto con negrita y enlace.\nuno\ndos\ncita\na b\nc d"
        );
        assert_eq!(excerpt(body, 2), "Título\nTexto con negrita y enlace.");
        assert_eq!(excerpt("uno\ndos", 4), "uno\ndos");
        assert_eq!(excerpt("", 4), "");
    }
}
