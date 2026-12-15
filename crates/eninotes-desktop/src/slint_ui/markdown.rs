//! The Markdown of a note, as Slint's styled text can show it.

/// The Markdown of a note. Slint has no headings, so they are made bold.
pub(super) fn markdown(body: &str) -> slint::StyledText {
    slint::StyledText::from_markdown(&bold_headings(body))
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(body))
}

/// `body` with each ATX heading made bold; fenced code is left as written.
///
/// Follows CommonMark: up to three spaces of indent, one to six `#` and an
/// optional closing run of `#`, also as the first block of a list item. A
/// setext underline (`===`, `---` under a line that is not blank: text, an
/// empty list item or an empty heading) is escaped so that it is shown as
/// written, except a lone `-` that starts a new item: one left of the open
/// item's content column, or one not under text. A list marker interrupts the
/// paragraph above it (when outside a list, or at or past the open item's
/// content column) only if the item is not empty and, when ordered, starts at
/// 1; otherwise the line is paragraph text and a heading after the marker is
/// escaped, not made bold. An empty heading in a list item leaves the item
/// empty, or, right under a paragraph, the marker as text (`-` escaped, so it
/// is not read as an underline); an empty heading elsewhere leaves a blank
/// line. Only spaces and tabs make a line blank, as in CommonMark. A fence
/// closes only on a bare run of the same character at least as long as the one
/// that opened it, and a backtick fence opens only when the line has no further
/// backticks (otherwise it is inline code).
///
/// Limit: one list level is followed at a time. Nested lists indented more
/// than three spaces, block quotes and a `---` under a blank line are left
/// alone and fall back to plain text, as Slint rejects block quotes, rules and
/// code blocks anyway.
fn bold_headings(body: &str) -> String {
    // CommonMark counts only spaces and tabs as blank, not U+00A0 or U+3000.
    const BLANK: [char; 2] = [' ', '\t'];
    let mut fence: Option<(char, usize)> = None;
    let mut after_text = false;
    let mut after_line = false;
    let mut after_empty_item = false;
    // The content column of the open list item, 0 if there is none.
    let mut item = 0;
    body.lines()
        .map(|line| {
            let text = line.trim_start_matches(' ');
            let indent = line.len() - text.len();
            // An empty heading is written as a blank line.
            let blank = line.trim_matches(BLANK).is_empty()
                || indent <= 3 && fence.is_none() && atx_heading(text) == Some("");
            let follows_text = std::mem::replace(&mut after_text, !blank);
            let follows_line =
                std::mem::replace(&mut after_line, !line.trim_matches(BLANK).is_empty());
            // A list item that starts empty ends at a blank line.
            if std::mem::take(&mut after_empty_item) && blank {
                item = 0;
            }
            if indent > 3 {
                return line.to_owned();
            }
            let run = |c: char| text.len() - text.trim_start_matches(c).len();
            if let Some(c) = text.chars().next().filter(|c| matches!(c, '`' | '~')) {
                let n = run(c);
                match fence {
                    None if n >= 3 && (c != '`' || !text[n..].contains('`')) => {
                        fence = Some((c, n));
                        return line.to_owned();
                    }
                    Some((open, len)) if c == open && n >= len && text[n..].trim().is_empty() => {
                        fence = None;
                        return line.to_owned();
                    }
                    _ => {}
                }
            }
            if fence.is_some() {
                return line.to_owned();
            }
            // Under any line but a blank one, as a run under an empty list
            // item would otherwise be a rule.
            let is_underline = follows_text || (follows_line && text.trim_end() != "-");
            if let Some(c) = text.chars().next().filter(|c| matches!(c, '=' | '-'))
                && is_underline
                && text[run(c)..].trim_matches(BLANK).is_empty()
                && !(text.trim_end() == "-" && indent < item)
            {
                if !follows_text && indent < item {
                    item = 0;
                }
                return format!("{}\\{text}", &line[..indent]);
            }
            let marker = list_marker(text);
            let content = &text[marker..];
            let heading = atx_heading(content);
            let empty = heading.unwrap_or(content).trim_matches(BLANK).is_empty();
            let ordered = text.starts_with(|c: char| c.is_ascii_digit());
            let interrupts = follows_text && (item == 0 || indent >= item);
            let opens_item = marker > 0
                && !(interrupts
                    && (empty || (ordered && !matches!(text.get(..2), Some("1." | "1)")))));
            if opens_item {
                // Content that starts on the next line goes one column past the marker.
                item = indent
                    + if empty {
                        text[..marker].trim_end().len() + 1
                    } else {
                        marker
                    };
                // `- -` is a list holding an empty list.
                after_text = !empty && list_marker(content) < content.len();
                after_empty_item = empty;
            } else if !follows_text && !blank && indent < item {
                item = 0;
            }
            let prefix = if marker > 0 {
                &line[..line.len() - text.len() + marker]
            } else {
                ""
            };
            match heading {
                None => line.to_owned(),
                Some("") if interrupts && prefix.trim_end().ends_with('-') => {
                    format!("{}\\-", &line[..indent])
                }
                Some("") => prefix.trim_end().to_owned(),
                Some(heading) if marker == 0 || opens_item => format!("{prefix}**{heading}**"),
                // Escaped, as it is text whether or not the line is a list item.
                Some(_) => format!("{prefix}\\{content}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text of the ATX heading that `text` is (empty if it has none), or
/// `None` if it is not one.
fn atx_heading(text: &str) -> Option<&str> {
    let hashes = text.len() - text.trim_start_matches('#').len();
    let rest = &text[hashes..];
    if !(1..=6).contains(&hashes) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let rest = rest.trim();
    let open = rest.trim_end_matches('#');
    Some(if open.is_empty() || open.ends_with([' ', '\t']) {
        open.trim_end()
    } else {
        rest
    })
}

/// The length of the list marker that opens `text` and the spaces after it (or
/// the end of the line), or 0.
fn list_marker(text: &str) -> usize {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = if (1..=9).contains(&digits) {
        text[digits..].strip_prefix(['.', ')'])
    } else {
        text.strip_prefix(['-', '*', '+'])
    };
    after
        .filter(|after| after.is_empty() || after.starts_with([' ', '\t']))
        .map_or(0, |after| {
            text.len() - after.trim_start_matches([' ', '\t']).len()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_closes_only_on_a_bare_run_as_long_as_its_own() {
        assert_eq!(
            bold_headings("````md\n```\n```rust\n~~~~\n# dentro\n````\n# Fuera"),
            "````md\n```\n```rust\n~~~~\n# dentro\n````\n**Fuera**"
        );
    }

    #[test]
    fn a_heading_has_one_to_six_marks_and_at_most_three_spaces_of_indent() {
        assert_eq!(
            bold_headings("###### Seis\n####### Siete\n   # Tres\n    # Cuatro"),
            "**Seis**\n####### Siete\n**Tres**\n    # Cuatro"
        );
    }

    #[test]
    fn a_closing_run_of_marks_is_dropped() {
        assert_eq!(
            bold_headings("# Título ##\n## C#\n### ###"),
            "**Título**\n**C#**\n"
        );
    }

    #[test]
    fn a_heading_is_made_bold() {
        assert_eq!(bold_headings("## Apartado \nTexto"), "**Apartado**\nTexto");
    }

    #[test]
    fn an_empty_heading_does_not_turn_the_note_plain() {
        assert_eq!(
            markdown("# \nTexto **fuerte**"),
            slint::StyledText::from_markdown("\nTexto **fuerte**").unwrap()
        );
    }

    #[test]
    fn fenced_code_is_left_as_written() {
        assert_eq!(
            bold_headings("```sh\n# comentario\n```\n# Fuera"),
            "```sh\n# comentario\n```\n**Fuera**"
        );
    }

    #[test]
    fn what_slint_cannot_show_falls_back_to_plain_text() {
        assert_eq!(
            markdown("> cita"),
            slint::StyledText::from_plain_text("> cita")
        );
    }

    #[test]
    fn a_line_with_backticks_on_both_sides_is_inline_code_not_a_fence() {
        assert_eq!(
            bold_headings("```código```\n# Título"),
            "```código```\n**Título**"
        );
    }

    #[test]
    fn a_setext_underline_is_shown_as_written() {
        assert_eq!(
            bold_headings("Título\n===\nOtro\n---\n\n---"),
            "Título\n\\===\nOtro\n\\---\n\n---"
        );
        assert_eq!(
            markdown("Título\n===\nTexto **fuerte**"),
            slint::StyledText::from_markdown("Título\n\\===\nTexto **fuerte**").unwrap()
        );
    }

    #[test]
    fn a_heading_in_a_list_item_is_made_bold() {
        assert_eq!(
            bold_headings("- # Uno\n1. ## Dos ##\n* #x"),
            "- **Uno**\n1. **Dos**\n* #x"
        );
        assert_eq!(
            markdown("- # Uno"),
            slint::StyledText::from_markdown("- **Uno**").unwrap()
        );
    }

    #[test]
    fn an_empty_item_after_an_item_stays_an_item() {
        assert_eq!(bold_headings("- a\n- "), "- a\n- ");
        assert_eq!(bold_headings("- a\nb\n-\n-"), "- a\nb\n-\n-");
        assert_eq!(bold_headings("1. a\n  -"), "1. a\n  -");
        assert_eq!(bold_headings("- a\n  -"), "- a\n  \\-");
        assert_eq!(
            markdown("- a\n- "),
            slint::StyledText::from_markdown("- a\n- ").unwrap()
        );
    }

    #[test]
    fn a_dash_under_a_paragraph_or_a_heading_is_escaped() {
        assert_eq!(bold_headings("Texto\n- "), "Texto\n\\- ");
        assert_eq!(bold_headings("# H\n---"), "**H**\n\\---");
        assert_eq!(bold_headings("- a\n\nb\n-"), "- a\n\nb\n\\-");
        assert_eq!(bold_headings("Texto\n2. a\n-"), "Texto\n2. a\n\\-");
        assert_eq!(
            markdown("# H\n---"),
            slint::StyledText::from_markdown("**H**\n\\---").unwrap()
        );
    }

    #[test]
    fn an_empty_heading_in_a_list_item_leaves_an_empty_item() {
        assert_eq!(bold_headings("- #\n1. ##"), "-\n1.");
        assert_eq!(
            markdown("- #\nTexto **fuerte**"),
            slint::StyledText::from_markdown("-\nTexto **fuerte**").unwrap()
        );
    }

    #[test]
    fn an_empty_item_does_not_interrupt_a_paragraph() {
        assert_eq!(bold_headings("a\n*\n-"), "a\n*\n\\-");
        assert_eq!(bold_headings("a\n1.\n-"), "a\n1.\n\\-");
        assert_eq!(bold_headings("a\n+ \n-"), "a\n+ \n\\-");
        assert_eq!(bold_headings("a\n1)\n="), "a\n1)\n\\=");
        assert_eq!(bold_headings("Texto\n- #"), "Texto\n\\-");
        assert_eq!(
            markdown("a\n*\n-"),
            slint::StyledText::from_markdown("a\n*\n\\-").unwrap()
        );
    }

    #[test]
    fn an_item_of_an_open_list_need_not_start_at_one() {
        assert_eq!(bold_headings("10. j\n2. b\n   -"), "10. j\n2. b\n   \\-");
        assert_eq!(bold_headings("- a\n2. b\n  -"), "- a\n2. b\n  -");
        assert_eq!(bold_headings("1. a\n10. j\n   -"), "1. a\n10. j\n   -");
        assert_eq!(
            markdown("10. j\n2. b\n   -"),
            slint::StyledText::from_markdown("10. j\n2. b\n   \\-").unwrap()
        );
    }

    #[test]
    fn a_run_under_an_empty_item_is_not_a_rule() {
        assert_eq!(bold_headings("- a\n-\n---"), "- a\n-\n\\---");
        assert_eq!(bold_headings("- #\n---"), "-\n\\---");
        assert_eq!(
            markdown("- a\n-\n---"),
            slint::StyledText::from_markdown("- a\n-\n\\---").unwrap()
        );
    }

    #[test]
    fn an_item_that_starts_empty_ends_at_a_blank_line() {
        assert_eq!(bold_headings("-\n\n  b\n-"), "-\n\n  b\n\\-");
        assert_eq!(bold_headings("1.\n  b\n2.\n  -"), "1.\n  b\n2.\n  \\-");
    }

    #[test]
    fn unicode_whitespace_does_not_make_a_line_blank() {
        assert_eq!(bold_headings("\u{a0}\n==="), "\u{a0}\n\\===");
        assert_eq!(bold_headings("a\n\u{a0}\n---"), "a\n\u{a0}\n\\---");
        assert_eq!(bold_headings("\u{3000}\n---"), "\u{3000}\n\\---");
        assert_eq!(
            bold_headings("Texto\n- \u{a0}\n  ---"),
            "Texto\n- \u{a0}\n  \\---"
        );
        assert_eq!(
            markdown("\u{a0}\n==="),
            slint::StyledText::from_markdown("\u{a0}\n\\===").unwrap()
        );
    }

    #[test]
    fn a_heading_is_bold_only_after_a_marker_that_opens_an_item() {
        assert_eq!(bold_headings("Texto\n#\n-"), "Texto\n\n-");
        assert_eq!(bold_headings("Texto\n2. # x"), "Texto\n2. \\# x");
        assert_eq!(bold_headings("- a\n  b\n  2. # x"), "- a\n  b\n  2. \\# x");
    }
}
