//! The Markdown of a note, split into the blocks the preview draws.

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use super::{BlockKind, PreviewBlock};

/// One block of a note, as the preview draws it.
#[derive(Debug, PartialEq)]
pub(super) enum Block {
    /// A paragraph or a list, as inline Markdown, and as written.
    Text {
        markdown: String,
        written: String,
    },
    Heading {
        level: u8,
        markdown: String,
        written: String,
    },
    Code(String),
    /// A block quote without its marks, and as written.
    Quote {
        markdown: String,
        written: String,
    },
    Rule,
    /// What the preview cannot draw (tables, images, block HTML), as written.
    Plain(String),
}

/// The blocks of `body`, in order.
pub(super) fn blocks(body: &str) -> Vec<Block> {
    let mut events = Parser::new_ext(body, Options::ENABLE_TABLES).into_offset_iter();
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
                Event::Html(_) => inside.unsupported = true,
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
        // Each block is read on its own, so its reference links need definitions.
        // Only the link style shows, so each label gets an empty destination: the
        // cost stays within the size of the block, however long the note's URLs are.
        inside.labels.sort_unstable();
        inside.labels.dedup();
        let linked = |mut markdown: String| {
            if !inside.labels.is_empty() {
                markdown.push('\n');
                for label in &inside.labels {
                    markdown.push_str("\n[");
                    markdown.push_str(label);
                    markdown.push_str("]: <>");
                }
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
                written: source.to_owned(),
            },
            Tag::Paragraph => Block::Text {
                markdown: linked(source.to_owned()),
                written: source.to_owned(),
            },
            Tag::List(_) if !nested => Block::Text {
                markdown: linked(source.to_owned()),
                written: source.to_owned(),
            },
            Tag::BlockQuote(_) if !nested => Block::Quote {
                markdown: linked(unquoted(source)),
                written: source.to_owned(),
            },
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
    /// The labels of the reference links it uses.
    labels: Vec<String>,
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
                id,
                ..
            } => self.labels.push(id.to_string()),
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

/// A heading's Markdown made bold, with its link definitions after it.
///
/// Styled text has no weight to set, so the heading goes inside strong marks:
/// `**`, or `__` when asterisks at its edges would merge with them. A heading
/// neither pair covers whole is left as written.
fn bold_heading(markdown: &str) -> String {
    let (heading, definitions) = markdown.split_once("\n\n").unwrap_or((markdown, ""));
    if heading.is_empty() {
        return String::new();
    }
    // A backslash that ends a heading is literal; doubled, it still is, and
    // it can no longer escape the closing marks.
    let mut heading = heading.to_owned();
    if heading.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1 {
        heading.push('\\');
    }
    for marks in ["**", "__"] {
        let bold = format!("{marks}{heading}{marks}\n\n{definitions}");
        if all_bold(&bold) {
            return bold;
        }
    }
    markdown.to_owned()
}

/// Whether `markdown` is one paragraph whose text is all inside strong marks,
/// read as Slint reads it.
fn all_bold(markdown: &str) -> bool {
    let mut events = Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH);
    if !matches!(events.next(), Some(Event::Start(Tag::Paragraph))) {
        return false;
    }
    let mut strong = 0usize;
    for event in events {
        match event {
            Event::Start(Tag::Strong) => strong += 1,
            Event::End(TagEnd::Strong) => strong = strong.saturating_sub(1),
            Event::Start(Tag::Paragraph) | Event::Rule | Event::Html(_) => return false,
            Event::Text(_) | Event::Code(_) | Event::InlineHtml(_) if strong == 0 => {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// The rows of the preview: the title, then the blocks of the body.
pub(super) fn preview(title: &str, body: &str) -> Vec<PreviewBlock> {
    let mut rows = vec![plain(BlockKind::Title, title)];
    rows.extend(blocks(body).into_iter().map(|block| match block {
        Block::Text { markdown, written } => styled(BlockKind::Text, 0, &markdown, &written),
        Block::Heading {
            level,
            markdown,
            written,
        } => styled(
            BlockKind::Heading,
            level,
            &bold_heading(&markdown),
            &written,
        ),
        Block::Quote { markdown, written } => styled(BlockKind::Quote, 0, &markdown, &written),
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

    fn heading(level: u8, markdown: &str, written: &str) -> Block {
        Heading {
            level,
            markdown: markdown.to_owned(),
            written: written.to_owned(),
        }
    }

    fn text(source: &str) -> Block {
        linked_text(source, source)
    }

    fn linked_text(markdown: &str, written: &str) -> Block {
        Text {
            markdown: markdown.to_owned(),
            written: written.to_owned(),
        }
    }

    fn quote(markdown: &str, written: &str) -> Block {
        Quote {
            markdown: markdown.to_owned(),
            written: written.to_owned(),
        }
    }

    #[test]
    fn headings_keep_their_level() {
        assert_eq!(
            blocks("# Uno\n### Tres ###\nDos\n---\n#"),
            [
                heading(1, "Uno", "# Uno"),
                heading(3, "Tres", "### Tres ###"),
                heading(2, "Dos", "Dos\n---"),
                heading(1, "", "#")
            ]
        );
    }

    #[test]
    fn fenced_code_is_a_block_of_its_own() {
        assert_eq!(
            blocks("Antes\n```sh\n# comentario\n\n  ls\n```\n    sangrado"),
            [
                text("Antes"),
                Code("# comentario\n\n  ls".into()),
                Code("sangrado".into())
            ]
        );
    }

    #[test]
    fn quotes_and_rules_are_blocks() {
        assert_eq!(
            blocks("> una **cita**\n> sigue\n\n---"),
            [
                quote("una **cita**\nsigue", "> una **cita**\n> sigue"),
                Rule
            ]
        );
    }

    #[test]
    fn lists_and_inline_styles_are_styled_text() {
        assert_eq!(
            blocks("Un *párrafo* con `código`.\n\n- a\n  - b\n\n1. c"),
            [
                text("Un *párrafo* con `código`."),
                text("- a\n  - b"),
                text("1. c")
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
                text("**bien**")
            ]
        );
    }

    #[test]
    fn inline_html_is_left_to_slint() {
        assert_eq!(
            blocks(
                "Un <u>sub</u> y <font color=\"red\">rojo</font>\n\n- <u>a</u>\n\n> <u>c</u>\n\n# <u>T</u>"
            ),
            [
                text("Un <u>sub</u> y <font color=\"red\">rojo</font>"),
                text("- <u>a</u>"),
                quote("<u>c</u>", "> <u>c</u>"),
                heading(1, "<u>T</u>", "# <u>T</u>")
            ]
        );
        assert_eq!(preview("T", "Un <u>sub</u>")[1].kind, BlockKind::Text);
        assert_eq!(preview("T", "# <u>T</u>")[1].kind, BlockKind::Heading);
    }

    #[test]
    fn a_block_slint_cannot_style_is_shown_as_written() {
        for (body, written) in [
            ("Ver <br> [x][e]\n\n[e]: /x", "Ver <br> [x][e]"),
            ("> a <br> b", "> a <br> b"),
            ("# a <br>", "# a <br>"),
            ("Un <u>sin cerrar", "Un <u>sin cerrar"),
        ] {
            let row = &preview("T", body)[1];
            assert_eq!(row.kind, BlockKind::Plain, "{body}");
            assert_eq!(row.text.as_str(), written);
        }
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
    fn a_reference_link_stays_a_link() {
        assert_eq!(
            blocks("Ver [esto][e].\n\nOtro párrafo\n\n[e]: https://example.com"),
            [
                linked_text("Ver [esto][e].\n\n[e]: <>", "Ver [esto][e]."),
                text("Otro párrafo")
            ]
        );
    }

    #[test]
    fn each_block_gets_only_the_labels_it_uses() {
        assert_eq!(
            blocks("[uno] y [Dos][].\n\n[tres]\n\n[uno]: /1\n[dos]: /2\n[tres]: /3"),
            [
                linked_text(
                    "[uno] y [Dos][].\n\n[Dos]: <>\n[uno]: <>",
                    "[uno] y [Dos][]."
                ),
                linked_text("[tres]\n\n[tres]: <>", "[tres]")
            ]
        );
    }

    #[test]
    fn reference_links_cost_grows_with_the_note() {
        let body = "[a]\n\n".repeat(2_000) + "[a]: /a\n[b]: " + &"u".repeat(50_000);
        let total: usize = blocks(&body)
            .iter()
            .map(|b| match b {
                Text { markdown, .. } => markdown.len(),
                _ => 0,
            })
            .sum();
        assert!(total < 3 * body.len());
    }

    #[test]
    fn headings_are_bold_whatever_their_edges() {
        assert_eq!(bold_heading("Uno"), "**Uno**\n\n");
        assert_eq!(bold_heading(""), "");
        assert_eq!(bold_heading("*a*"), "***a***\n\n");
        assert_eq!(bold_heading("a*"), "__a*__\n\n");
        assert_eq!(bold_heading("a **"), "__a **__\n\n");
        assert_eq!(bold_heading("_a"), "**_a**\n\n");
        assert_eq!(bold_heading("a\\"), "**a\\\\**\n\n");
        assert_eq!(bold_heading("*a_"), "*a_");
        assert_eq!(
            bold_heading("Ver [x][e]\n\n[e]: <>"),
            "**Ver [x][e]**\n\n[e]: <>"
        );
    }
}
