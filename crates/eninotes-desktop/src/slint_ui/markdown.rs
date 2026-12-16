//! The Markdown of a note, split into the blocks the preview draws.

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};

use super::{BlockKind, PreviewBlock};

/// One block of a note, as the preview draws it.
#[derive(Debug, PartialEq)]
pub(super) enum Block {
    /// A paragraph or a list, as inline Markdown.
    Text(String),
    Heading {
        level: u8,
        markdown: String,
    },
    Code(String),
    Quote(String),
    Rule,
    /// What the preview cannot draw (tables, images, HTML), as written.
    Plain(String),
}

/// The blocks of `body`, in order.
pub(super) fn blocks(body: &str) -> Vec<Block> {
    let parser = Parser::new_ext(body, Options::ENABLE_TABLES);
    // Each block is read on its own, so one that uses a reference link needs
    // the definitions, wherever the note has them.
    let mut definitions: Vec<_> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| definition.span.clone())
        .collect();
    definitions.sort_by_key(|span| span.start);
    let definitions: Vec<_> = definitions
        .into_iter()
        .map(|span| body[span].trim_end())
        .collect();
    let mut events = parser.into_offset_iter();
    let mut blocks = Vec::new();
    while let Some((event, range)) = events.next() {
        let tag = match event {
            Event::Start(tag) => tag,
            Event::Rule => {
                blocks.push(Block::Rule);
                continue;
            }
            _ => continue,
        };
        let mut depth = 1;
        let mut inside = Inside::default();
        for (event, inner) in events.by_ref() {
            match &event {
                Event::Start(tag) => {
                    depth += 1;
                    inside.see(tag);
                }
                Event::End(_) => depth -= 1,
                Event::Rule => inside.rule = true,
                Event::Html(_) | Event::InlineHtml(_) => inside.unsupported = true,
                Event::Text(text) => inside.text.push_str(text),
                _ => {}
            }
            if depth == 0 {
                break;
            }
            let start = inside.content.as_ref().map_or(inner.start, |c| c.start);
            let end = inside.content.as_ref().map_or(inner.end, |c| c.end);
            inside.content = Some(start.min(inner.start)..end.max(inner.end));
        }
        let source = body[range].trim_end();
        let linked = |mut markdown: String| {
            if inside.reference && !definitions.is_empty() {
                markdown.push_str("\n\n");
                markdown.push_str(&definitions.join("\n"));
            }
            markdown
        };
        let nested = inside.code || inside.heading || inside.quote || inside.rule;
        blocks.push(match tag {
            _ if inside.unsupported => Block::Plain(source.to_owned()),
            Tag::CodeBlock(_) => Block::Code(inside.text.trim_end_matches('\n').to_owned()),
            Tag::Heading { level, .. } => Block::Heading {
                level: level as u8,
                markdown: linked(
                    inside
                        .content
                        .clone()
                        .map_or_else(String::new, |c| body[c].trim_end().to_owned()),
                ),
            },
            Tag::Paragraph => Block::Text(linked(source.to_owned())),
            Tag::List(_) if !nested => Block::Text(linked(source.to_owned())),
            Tag::BlockQuote(_) if !nested => Block::Quote(linked(unquoted(source))),
            _ => Block::Plain(source.to_owned()),
        });
    }
    blocks
}

/// What a top-level block holds.
#[derive(Default)]
struct Inside {
    /// Where its content is in the note.
    content: Option<std::ops::Range<usize>>,
    text: String,
    code: bool,
    heading: bool,
    quote: bool,
    rule: bool,
    reference: bool,
    unsupported: bool,
}

impl Inside {
    fn see(&mut self, tag: &Tag) {
        match tag {
            Tag::CodeBlock(_) => self.code = true,
            Tag::Heading { .. } => self.heading = true,
            Tag::BlockQuote(_) => self.quote = true,
            Tag::Image { .. } | Tag::Table(_) | Tag::HtmlBlock => self.unsupported = true,
            Tag::Link {
                link_type: LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut,
                ..
            } => self.reference = true,
            _ => {}
        }
    }
}

/// A block quote without its `>` marks.
fn unquoted(source: &str) -> String {
    source
        .lines()
        .map(|line| {
            let text = line.trim_start();
            text.strip_prefix('>')
                .map_or(text, |rest| rest.strip_prefix(' ').unwrap_or(rest))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The rows of the preview: the title, then the blocks of the body.
pub(super) fn preview(title: &str, body: &str) -> Vec<PreviewBlock> {
    let mut rows = vec![plain(BlockKind::Title, title)];
    rows.extend(blocks(body).into_iter().map(|block| match block {
        Block::Text(markdown) => styled(BlockKind::Text, 0, &markdown, &markdown),
        Block::Heading { level, markdown } => {
            // Styled text has no weight to set, so the heading is made bold.
            // Link definitions, after the blank line, stay outside the marks.
            let (heading, definitions) = match markdown.split_once("\n\n") {
                Some((heading, definitions)) => (heading, definitions),
                None => (markdown.as_str(), ""),
            };
            let bold = if heading.is_empty() {
                String::new()
            } else {
                format!("**{heading}**\n\n{definitions}")
            };
            styled(BlockKind::Heading, level, &bold, heading)
        }
        Block::Quote(markdown) => styled(BlockKind::Quote, 0, &markdown, &markdown),
        Block::Code(code) => plain(BlockKind::Code, &code),
        Block::Rule => plain(BlockKind::Rule, ""),
        Block::Plain(text) => plain(BlockKind::Plain, &text),
    }));
    rows
}

fn plain(kind: BlockKind, text: &str) -> PreviewBlock {
    PreviewBlock {
        kind,
        text: text.into(),
        ..PreviewBlock::default()
    }
}

/// A block as styled text, or `written` as it is if Slint cannot style it.
fn styled(kind: BlockKind, level: u8, markdown: &str, written: &str) -> PreviewBlock {
    match slint::StyledText::from_markdown(markdown) {
        Ok(styled) => PreviewBlock {
            kind,
            level: level.into(),
            styled,
            ..PreviewBlock::default()
        },
        Err(_) => plain(BlockKind::Plain, written),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use Block::{Code, Heading, Plain, Quote, Rule, Text};

    fn heading(level: u8, text: &str) -> Block {
        Heading {
            level,
            markdown: text.to_owned(),
        }
    }

    #[test]
    fn headings_keep_their_level() {
        assert_eq!(
            blocks("# Uno\n### Tres ###\nDos\n---\n#"),
            [
                heading(1, "Uno"),
                heading(3, "Tres"),
                heading(2, "Dos"),
                heading(1, "")
            ]
        );
    }

    #[test]
    fn fenced_code_is_a_block_of_its_own() {
        assert_eq!(
            blocks("Antes\n```sh\n# comentario\n\n  ls\n```\n    sangrado"),
            [
                Text("Antes".into()),
                Code("# comentario\n\n  ls".into()),
                Code("sangrado".into())
            ]
        );
    }

    #[test]
    fn quotes_and_rules_are_blocks() {
        assert_eq!(
            blocks("> una **cita**\n> sigue\n\n---"),
            [Quote("una **cita**\nsigue".into()), Rule]
        );
    }

    #[test]
    fn lists_and_inline_styles_are_styled_text() {
        assert_eq!(
            blocks("Un *párrafo* con `código`.\n\n- a\n  - b\n\n1. c"),
            [
                Text("Un *párrafo* con `código`.".into()),
                Text("- a\n  - b".into()),
                Text("1. c".into())
            ]
        );
    }

    #[test]
    fn tables_images_and_html_fall_back_to_plain_text_in_their_block() {
        assert_eq!(
            blocks("|a|\n|-|\n|1|\n\n![foto](f.png)\n\n<p>x</p>\n\n**bien**"),
            [
                Plain("|a|\n|-|\n|1|".into()),
                Plain("![foto](f.png)".into()),
                Plain("<p>x</p>".into()),
                Text("**bien**".into())
            ]
        );
    }

    #[test]
    fn what_a_list_or_quote_cannot_hold_leaves_it_as_written() {
        assert_eq!(
            blocks("- a\n\n  ```\n  x\n  ```\n\n> # H"),
            [
                Plain("- a\n\n  ```\n  x\n  ```".into()),
                Plain("> # H".into())
            ]
        );
    }

    #[test]
    fn a_reference_link_keeps_its_destination() {
        assert_eq!(
            blocks("Ver [esto][e].\n\nOtro párrafo\n\n[e]: https://example.com"),
            [
                Text("Ver [esto][e].\n\n[e]: https://example.com".into()),
                Text("Otro párrafo".into())
            ]
        );
    }
}
