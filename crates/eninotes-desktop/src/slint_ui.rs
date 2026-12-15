//! The window drawn with Slint: a view of the state of [`App`], redrawn after
//! each change, and the callbacks that change it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use eninotes_core::note::{MAX_BODY_BYTES, MAX_TITLE_CHARS};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    app::App,
    strings,
    ui::editor::{Editor, Tab},
    window::{Repaint, Window},
};

slint::include_modules!();

/// How often the app does what runs between frames: due saves, the hotkey...
const TICK: Duration = Duration::from_millis(100);

/// The clock and the window state the app asks about.
struct SlintWindow {
    started: Instant,
    window: slint::Weak<MainWindow>,
}

impl SlintWindow {
    fn with_window(&self, then: impl FnOnce(&MainWindow)) {
        if let Some(window) = self.window.upgrade() {
            then(&window);
        }
    }
}

impl Window for SlintWindow {
    fn time(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Slint does not tell the app when the window gets the focus back.
    fn focused(&self) -> Option<bool> {
        None
    }

    /// Slint asks to close through its own callback, which does not run the guard.
    fn close_requested(&self) -> bool {
        false
    }

    fn minimised(&self) -> Option<bool> {
        self.window
            .upgrade()
            .map(|window| window.window().is_minimized())
    }

    fn set_visible(&self, visible: bool) {
        self.with_window(|window| {
            let _ = if visible {
                window.show()
            } else {
                window.hide()
            };
        });
    }

    fn set_minimised(&self, minimised: bool) {
        self.with_window(|window| window.window().set_minimized(minimised));
    }

    /// The close callback refuses on its own; see `connect`.
    fn cancel_close(&self) {}

    fn focus(&self) {
        self.with_window(|window| {
            let _ = window.show();
        });
    }

    /// Callbacks and the tick redraw what changed through `View::render`; there is nothing to ask for.
    fn request_repaint(&self) {}

    /// The repeating timer in `SlintApp::run` runs the tick every `TICK`, even minimised, so a due save needs no wake-up.
    fn request_repaint_after(&self, _wait: Duration) {}
}

/// The Slint window and the app it shows.
pub struct SlintApp {
    window: MainWindow,
    view: Rc<View>,
}

/// What the callbacks hold on to. The window is weak: it owns the callbacks.
struct View {
    app: RefCell<App>,
    window: slint::Weak<MainWindow>,
    clock: SlintWindow,
    /// The body the shown preview text was built from.
    preview_of: RefCell<Option<String>>,
    /// Whether a close was refused because the open note could not be saved; the
    /// next close goes through. Cleared by typing and once nothing is left unsaved.
    close_refused: Cell<bool>,
}

impl SlintApp {
    pub fn new(app: App) -> Result<Self, slint::PlatformError> {
        let window = MainWindow::new()?;
        let view = Rc::new(View {
            app: RefCell::new(app),
            window: window.as_weak(),
            clock: SlintWindow {
                started: Instant::now(),
                window: window.as_weak(),
            },
            preview_of: RefCell::new(None),
            close_refused: Cell::new(false),
        });
        window.set_labels(labels());
        connect(&window, &view);
        view.render();
        Ok(Self { window, view })
    }

    pub fn window(&self) -> &MainWindow {
        &self.window
    }

    /// What other threads (the sync, the hotkey) call when something changed; see the comment.
    pub fn repaint(&self) -> Repaint {
        // Other threads need not wake the loop: the repeating timer in `run` polls
        // the sync and the hotkey every `TICK`, so what they bring shows within 100 ms.
        Repaint::new(|| {})
    }

    /// What the app does between frames, then shows what came of it.
    pub fn tick(&self) {
        self.view.tick();
    }

    /// Shows the window until it is closed.
    pub fn run(self) -> Result<(), slint::PlatformError> {
        let timer = slint::Timer::default();
        let view = self.view.clone();
        timer.start(slint::TimerMode::Repeated, TICK, move || view.tick());
        self.window.run()?;
        // On macOS the default menu's Quit (Cmd+Q) ends the process inside the
        // event loop, so neither the close callback nor this line runs there;
        // autosave (at most 1 s) bounds what is lost.
        if !self.view.app.borrow_mut().close() {
            tracing::warn!("quit with unsaved changes to the open note; they were not written");
        }
        Ok(())
    }

    /// Reads the state of the app into the window.
    pub fn render(&self) {
        self.view.render();
    }

    /// Runs `action` on the app, as a callback of the window would.
    pub fn change(&self, action: impl FnOnce(&mut App)) {
        self.view.change(action);
    }
}

impl View {
    fn tick(&self) {
        let before = self.app.borrow().revision();
        self.app.borrow_mut().tick(&self.clock);
        if self.app.borrow().revision() != before {
            self.render();
        }
    }

    fn change(&self, action: impl FnOnce(&mut App)) {
        action(&mut self.app.borrow_mut());
        self.render();
    }

    /// Records that the open note was typed in.
    fn typed(&self, action: impl FnOnce(&mut Editor)) {
        let now = self.clock.time();
        self.close_refused.set(false);
        self.change(|app| {
            if let Some(editor) = app.editor.as_mut() {
                action(editor);
                let since = editor.unsaved.map_or(now, |(since, _)| since);
                editor.unsaved = Some((since, now));
            }
        });
    }

    fn render(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let mut app = self.app.borrow_mut();
        let notebooks: Vec<NotebookRow> = app
            .notebooks
            .iter()
            .map(|notebook| NotebookRow {
                name: notebook.name.as_str().into(),
                count: app.counts.get(&notebook.id).copied().unwrap_or(0) as i32,
                selected: notebook.id == app.notebook,
                colour: notebook
                    .color
                    .as_deref()
                    .and_then(colour)
                    .unwrap_or(slint::Color::from_argb_u8(0, 0, 0, 0)),
            })
            .collect();
        let heading = app
            .notebooks
            .iter()
            .find(|notebook| notebook.id == app.notebook)
            .map_or_else(String::new, |notebook| notebook.name.clone());
        let selected = app.selected();
        let zone = app.time_zone.clone();
        let mut cards = Vec::new();
        for index in 0..app.board.notes().len() {
            let (note, excerpt) = app.card(index);
            let title = if note.title.is_empty() {
                strings::UNTITLED
            } else {
                note.title.as_str()
            };
            cards.push(CardRow {
                title: title.into(),
                excerpt: excerpt.into(),
                date: strings::date_time(&note.updated_at, &zone).into(),
                selected: selected == Some(note.id),
                from_claude: note.from_mcp,
            });
        }
        if let Some(model) = rows_if_changed(window.get_notebooks(), notebooks) {
            window.set_notebooks(model);
        }
        if let Some(model) = rows_if_changed(window.get_cards(), cards) {
            window.set_cards(model);
        }
        window.set_heading(heading.into());
        if window.get_query() != app.query.as_str() {
            window.set_query(app.query.as_str().into());
        }
        window.set_preview(app.tab == Tab::Preview);
        let unsaved = app.editor.as_ref().is_some_and(|e| e.unsaved.is_some());
        self.close_refused.set(self.close_refused.get() && unsaved);
        window.set_close_refused(self.close_refused.get());
        match app.editor.as_ref() {
            Some(editor) => {
                window.set_note_open(true);
                if window.get_note_title() != editor.title.as_str() {
                    window.set_note_title(editor.title.as_str().into());
                }
                if window.get_note_body() != editor.body.as_str() {
                    window.set_note_body(editor.body.as_str().into());
                }
                if app.tab == Tab::Preview {
                    let mut shown = self.preview_of.borrow_mut();
                    if shown.as_deref() != Some(editor.body.as_str()) {
                        window.set_preview_text(markdown(&editor.body));
                        *shown = Some(editor.body.clone());
                    }
                }
            }
            None => window.set_note_open(false),
        }
    }
}

fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_select_notebook(move |index| {
        this.change(|app| {
            if let Some(id) = app.notebooks.get(index as usize).map(|n| n.id) {
                app.select_notebook(id);
            }
        });
    });
    let this = view.clone();
    window.on_open_card(move |index| {
        this.change(|app| {
            if let Some(id) = app.board.notes().get(index as usize).map(|n| n.id) {
                app.open(id);
            }
        });
    });
    let this = view.clone();
    window.on_new_note(move || this.change(App::new_note));
    let this = view.clone();
    window.on_query_edited(move |text| {
        this.change(|app| {
            app.query = text.to_string();
            app.search_changed();
        });
    });
    let this = view.clone();
    window.on_title_edited(move |text| {
        this.typed(|editor| editor.title = text.chars().take(MAX_TITLE_CHARS).collect());
    });
    let this = view.clone();
    window.on_body_edited(move |text| {
        if text.len() <= MAX_BODY_BYTES {
            this.typed(|editor| editor.body = text.to_string());
        } else {
            // What does not fit is not taken: the field shows the note again.
            this.render();
        }
    });
    let this = view.clone();
    window.on_show_preview(move |on| {
        this.change(|app| app.tab = if on { Tab::Preview } else { Tab::Edit });
    });
    let this = view.clone();
    window.window().on_close_requested(move || {
        // The dialogs that would answer the close guard are not drawn here yet:
        // what can be saved is saved. A note that cannot be written keeps the
        // window open once, with a warning; closing again gives it up. A capture
        // draft stays in the store for the next start.
        if this.app.borrow_mut().flush() || this.close_refused.replace(true) {
            return slint::CloseRequestResponse::HideWindow;
        }
        // Minimised, the warning would not be seen.
        if this.clock.minimised() == Some(true) {
            this.clock.set_minimised(false);
        }
        this.render();
        slint::CloseRequestResponse::KeepWindowShown
    });
}

/// A model with `rows`, or nothing if what is shown already is those.
fn rows_if_changed<T: Clone + PartialEq + 'static>(
    shown: ModelRc<T>,
    rows: Vec<T>,
) -> Option<ModelRc<T>> {
    let unchanged = shown.row_count() == rows.len()
        && rows
            .iter()
            .enumerate()
            .all(|(i, row)| shown.row_data(i).as_ref() == Some(row));
    (!unchanged).then(|| ModelRc::new(VecModel::from(rows)))
}

/// `#RRGGBB`.
fn colour(hex: &str) -> Option<slint::Color> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(slint::Color::from_rgb_u8(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ))
}

/// The Markdown of a note. Slint has no headings, so they are made bold.
fn markdown(body: &str) -> slint::StyledText {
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

fn labels() -> Labels {
    Labels {
        window_title: strings::WINDOW_TITLE.into(),
        brand: strings::WINDOW_TITLE.into(),
        search: strings::SEARCH.into(),
        new_note: strings::NEW_NOTE.into(),
        new_notebook: strings::NEW_NOTEBOOK.into(),
        edit: strings::EDIT.into(),
        preview: strings::PREVIEW.into(),
        select_a_note: strings::SELECT_A_NOTE.into(),
        title_field: strings::TITLE_FIELD.into(),
        body_field: strings::BODY_FIELD.into(),
        claude: strings::FROM_CLAUDE_BADGE.into(),
        empty_board: SharedString::new(),
        close_unsaved: strings::CLOSE_UNSAVED.into(),
    }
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
