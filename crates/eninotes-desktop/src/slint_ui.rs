//! The window drawn with Slint: a view of the state of [`App`], redrawn after
//! each change, and the callbacks that change it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use eninotes_core::note::MAX_TITLE_CHARS;
use slint::{
    ComponentHandle, Model, ModelRc, SharedString, VecModel,
    winit_030::{EventResult, WinitWindowAccessor, winit},
};

use crate::{
    app::App,
    editor::{Editor, Tab},
    store::SearchHit,
    strings,
    window::{Repaint, Window},
};

mod account;
mod board;
mod capture;
mod dialog;
mod drag;
mod foot;
mod markdown;
mod mcp;
mod search;
mod sidebar;
mod sync;
mod trash;
mod update;

use markdown::preview;

slint::include_modules!();

/// How often the app does what runs between frames: due saves, the hotkey...
const TICK: Duration = Duration::from_millis(100);

/// The clock and the window state the app asks about.
struct SlintWindow {
    started: Instant,
    window: slint::Weak<MainWindow>,
    /// As the windowing system last said; unknown until it does.
    focused: Cell<Option<bool>>,
    /// A request to close is being answered.
    closing: Cell<bool>,
    /// The close guard kept the window open.
    kept_open: Cell<bool>,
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

    fn focused(&self) -> Option<bool> {
        self.focused.get()
    }

    fn close_requested(&self) -> bool {
        self.closing.get()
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

    /// The close callback answers with this once the guard has run.
    fn cancel_close(&self) {
        self.kept_open.set(true);
    }

    fn focus(&self) {
        self.with_window(|window| {
            let _ = window.show();
            // Only there with the winit backend, not in the tests.
            window
                .window()
                .with_winit_window(|winit| winit.focus_window());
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

/// What the window shows that can change on a tick without the notes changing.
#[derive(PartialEq)]
struct Outside {
    sync: SyncState,
    mcp: McpState,
    update: UpdateNotice,
    error: Option<String>,
    notice: Option<String>,
}

impl Outside {
    fn of(app: &App) -> Self {
        Self {
            sync: sync::state(app),
            mcp: mcp::state(app),
            update: update::state(app),
            error: app.error.clone(),
            notice: app.notice.clone(),
        }
    }
}

/// What the callbacks hold on to. The window is weak: it owns the callbacks.
struct View {
    app: RefCell<App>,
    window: slint::Weak<MainWindow>,
    clock: SlintWindow,
    /// What the window last showed of what changes on its own.
    outside: RefCell<Option<Outside>>,
    /// The title and body the shown preview was built from.
    preview_of: RefCell<Option<(String, String)>>,
    /// The results the window shows.
    hits_shown: RefCell<Vec<SearchHit>>,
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
                focused: Cell::new(None),
                closing: Cell::new(false),
                kept_open: Cell::new(false),
            },
            outside: RefCell::new(None),
            preview_of: RefCell::new(None),
            hits_shown: RefCell::default(),
        });
        window.set_labels(labels());
        window.set_colour_names(sidebar::colour_names());
        window.set_theme_names(foot::theme_names());
        drag::connect(&window);
        connect(&window, &view);
        capture::connect(&window, &view);
        watch_focus(&window, &view);
        view.render();
        Ok(Self { window, view })
    }

    pub fn window(&self) -> &MainWindow {
        &self.window
    }

    /// What other threads (the sync, the hotkey) call when something changed; see the comment.
    pub fn repaint() -> Repaint {
        // Other threads need not wake the loop: the repeating timer in `run` polls
        // the sync and the hotkey every `TICK`, so what they bring shows within 100 ms.
        Repaint::new(|| {})
    }

    /// The window got or lost the focus; the next tick acts on it.
    pub fn focus_changed(&self, focused: bool) {
        self.view.clock.focused.set(Some(focused));
    }

    /// Writes and sends what is pending, as `run` does once the window has
    /// closed. False if the open note could not be written.
    pub fn close(&self) -> bool {
        self.view.app.borrow_mut().close()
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
        if !self.close() {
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
        // The timer keeps firing inside the folder dialog's own event loop,
        // while the callback that opened it still holds the app.
        let Ok(mut app) = self.app.try_borrow_mut() else {
            return;
        };
        let before = (app.revision(), app.capture.is_some());
        app.tick(&self.clock);
        // The draft is written while the capture is open.
        crate::capture::autosave(&mut app, &self.clock);
        // The capture opens and blinks without the board changing.
        let lit = app
            .capture
            .as_mut()
            .is_some_and(|capture| capture.highlighted(&self.clock));
        let shown_lit = self
            .window
            .upgrade()
            .is_some_and(|window| window.get_capture_highlight());
        let changed = (app.revision(), app.capture.is_some()) != before
            || lit != shown_lit
            || self.outside.borrow().as_ref() != Some(&Outside::of(&app));
        drop(app);
        if changed {
            self.render();
        }
    }

    /// A callback that arrives while another still holds the app (a nested event
    /// loop such as the folder dialog's) is dropped, and the user can do it again.
    fn change(&self, action: impl FnOnce(&mut App)) {
        let Ok(mut app) = self.app.try_borrow_mut() else {
            tracing::warn!("ignored an action while another was still running");
            return;
        };
        action(&mut app);
        drop(app);
        self.render();
    }

    /// Records that the open note was typed in, if the action took the text.
    fn typed(&self, action: impl FnOnce(&mut Editor) -> bool) {
        let now = self.clock.time();
        self.change(|app| {
            if let Some(editor) = app.editor.as_mut()
                && action(editor)
            {
                let since = editor.unsaved.map_or(now, |(since, _)| since);
                editor.unsaved = Some((since, now));
            }
        });
    }

    fn render(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        // The callback that holds the app renders when it finishes.
        let Ok(mut app) = self.app.try_borrow_mut() else {
            return;
        };
        let notebooks: Vec<NotebookRow> = app
            .notebooks
            .iter()
            .map(|notebook| NotebookRow {
                id: notebook.id.to_string().into(),
                is_default: notebook.is_default,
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
                id: note.id.to_string().into(),
                pinned: note.pinned,
                title: title.into(),
                excerpt: excerpt.into(),
                date: strings::date_time(&note.updated_at, &zone).into(),
                selected: selected == Some(note.id),
                from_claude: note.from_mcp,
            });
        }
        let targets: Vec<NotebookRow> = notebooks
            .iter()
            .filter(|row| !row.selected)
            .cloned()
            .collect();
        if let Some(model) = rows_if_changed(window.get_move_targets(), targets) {
            window.set_move_targets(model);
        }
        if let Some(model) = rows_if_changed(window.get_notebooks(), notebooks) {
            window.set_notebooks(model);
        }
        if let Some(model) = rows_if_changed(window.get_cards(), cards) {
            window.set_cards(model);
        }
        window.set_heading(heading.into());
        dialog::render(&window, app.dialog.as_ref());
        account::render(&window, app.dialog.as_ref(), &app.time_zone);
        capture::render(&window, app.capture.as_mut(), &self.clock);
        search::render(&window, &app, &mut self.hits_shown.borrow_mut());
        foot::render(&window, &app);
        trash::render(&window, &app);
        sync::render(&window, &app);
        mcp::render(&window, &app);
        update::render(&window, &app);
        *self.outside.borrow_mut() = Some(Outside::of(&app));
        if window.get_query() != app.query.as_str() {
            window.set_query(app.query.as_str().into());
        }
        window.set_preview(app.tab == Tab::Preview);
        let warning = app.editor.as_ref().and_then(Editor::body_warning);
        let (warning, full) = warning.unwrap_or(("", false));
        window.set_body_warning(warning.into());
        window.set_body_full(full);
        if let Some(editor) = app.editor.as_mut()
            && std::mem::take(&mut editor.focus_title)
        {
            window.set_focus_title(true);
        }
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
                    if shown
                        .as_ref()
                        .is_none_or(|(title, body)| *title != editor.title || *body != editor.body)
                    {
                        let rows = preview(&editor.title, &editor.body);
                        window.set_preview_blocks(ModelRc::new(VecModel::from(rows)));
                        *shown = Some((editor.title.clone(), editor.body.clone()));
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
    board::connect(window, view);
    sidebar::connect(window, view);
    dialog::connect(window, view);
    account::connect(window, view);
    foot::connect(window, view);
    search::connect(window, view);
    trash::connect(window, view);
    sync::connect(window, view);
    mcp::connect(window, view);
    update::connect(window, view);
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
        this.typed(|editor| {
            editor.title = text.chars().take(MAX_TITLE_CHARS).collect();
            true
        });
    });
    let this = view.clone();
    window.on_body_edited(move |text| {
        // What does not fit is not taken: the field shows the note again.
        this.typed(|editor| editor.take_body(&text));
    });
    let this = view.clone();
    window.on_show_preview(move |on| {
        this.change(|app| app.tab = if on { Tab::Preview } else { Tab::Edit });
    });
    let this = view.clone();
    window.window().on_close_requested(move || {
        // A close while the app is busy is refused; the next one goes through.
        let Ok(mut app) = this.app.try_borrow_mut() else {
            return slint::CloseRequestResponse::KeepWindowShown;
        };
        this.clock.closing.set(true);
        this.clock.kept_open.set(false);
        app.guard_close(&this.clock);
        this.clock.closing.set(false);
        drop(app);
        if !this.clock.kept_open.get() {
            return slint::CloseRequestResponse::HideWindow;
        }
        this.render();
        slint::CloseRequestResponse::KeepWindowShown
    });
}

/// What a winit event says of the focus of the window, if anything.
fn focus_in(event: &winit::event::WindowEvent) -> Option<bool> {
    match event {
        winit::event::WindowEvent::Focused(focused) => Some(*focused),
        _ => None,
    }
}

/// Slint has no callback of its own for the focus of the window, so it comes
/// from winit. Without that backend, as in the tests, nothing is heard.
fn watch_focus(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.window().on_winit_window_event(move |_, event| {
        if let Some(focused) = focus_in(event) {
            this.clock.focused.set(Some(focused));
        }
        EventResult::Propagate
    });
}

/// Puts `rows` in the model shown, row by row, so that only what changed is
/// drawn again. A new model is returned if there are more or fewer rows.
fn rows_if_changed<T: Clone + PartialEq + 'static>(
    shown: ModelRc<T>,
    rows: Vec<T>,
) -> Option<ModelRc<T>> {
    if shown.row_count() != rows.len() {
        return Some(ModelRc::new(VecModel::from(rows)));
    }
    for (index, row) in rows.into_iter().enumerate() {
        if shown.row_data(index).as_ref() != Some(&row) {
            shown.set_row_data(index, row);
        }
    }
    None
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
        notebook_name: strings::NOTEBOOK_NAME.into(),
        rename: strings::RENAME.into(),
        colour: strings::COLOUR.into(),
        no_colour: strings::NO_COLOUR.into(),
        delete: strings::DELETE.into(),
        cancel: strings::CANCEL.into(),
        save: strings::SAVE.into(),
        capture: strings::CAPTURE.into(),
        capture_title_field: strings::CAPTURE_TITLE_FIELD.into(),
        capture_body_field: strings::CAPTURE_BODY_FIELD.into(),
        capture_hint: strings::CAPTURE_HINT.into(),
        pin: strings::PIN.into(),
        unpin: strings::UNPIN.into(),
        pinned: strings::PINNED.into(),
        duplicate: strings::DUPLICATE.into(),
        move_to: strings::MOVE_TO.into(),
        drop_here: strings::DROP_HERE.into(),
        export: strings::EXPORT.into(),
        import: strings::IMPORT.into(),
        export_all: strings::EXPORT_ALL.into(),
        theme: strings::THEME.into(),
        about: strings::ABOUT.into(),
        about_notice: strings::ABOUT_NOTICE.into(),
        dismiss: strings::DISMISS.into(),
        only_this_notebook: strings::ONLY_THIS_NOTEBOOK.into(),
        no_results: strings::NO_RESULTS.into(),
        trash: strings::TRASH.into(),
        trash_hint: strings::TRASH_HINT.into(),
        trash_empty: strings::TRASH_EMPTY.into(),
        restore: strings::RESTORE.into(),
        server_url: strings::SERVER_URL.into(),
        email: strings::EMAIL.into(),
        password: strings::PASSWORD.into(),
        device_name: strings::DEVICE_NAME.into(),
        sign_in_button: strings::SIGN_IN_BUTTON.into(),
        signing_in: strings::SIGNING_IN.into(),
        devices_loading: strings::DEVICES_LOADING.into(),
        revoke_device: strings::REVOKE_DEVICE.into(),
        close: strings::CLOSE.into(),
        mcp: strings::MCP.into(),
        mcp_heading: strings::MCP_HEADING.into(),
        mcp_sign_in_first: strings::MCP_SIGN_IN_FIRST.into(),
        mcp_loading: strings::MCP_LOADING.into(),
        mcp_reload: strings::MCP_RELOAD.into(),
        mcp_off: strings::MCP_OFF.into(),
        mcp_enable: strings::MCP_ENABLE.into(),
        mcp_rotate: strings::MCP_ROTATE.into(),
        mcp_disable: strings::MCP_DISABLE.into(),
        mcp_key_shown: strings::MCP_KEY_SHOWN.into(),
        mcp_copy_key: strings::MCP_COPY_KEY.into(),
        mcp_paste_hint: strings::MCP_PASTE_HINT.into(),
        mcp_paste_field: strings::MCP_PASTE_FIELD.into(),
        mcp_paste: strings::MCP_PASTE.into(),
        mcp_rotate_hint: strings::MCP_ROTATE_HINT.into(),
        mcp_notebooks: strings::MCP_NOTEBOOKS.into(),
        mcp_read: strings::MCP_READ.into(),
        mcp_write: strings::MCP_WRITE.into(),
        mcp_default_notebook: strings::MCP_DEFAULT_NOTEBOOK.into(),
        mcp_tools: strings::MCP_TOOLS.into(),
        mcp_max_kb: strings::MCP_MAX_KB.into(),
        mcp_per_minute: strings::MCP_PER_MINUTE.into(),
        mcp_save: strings::MCP_SAVE.into(),
        mcp_activity: strings::MCP_ACTIVITY.into(),
        mcp_no_activity: strings::MCP_NO_ACTIVITY.into(),
        mcp_connect: strings::MCP_CONNECT.into(),
        mcp_copy_desktop: strings::MCP_COPY_DESKTOP.into(),
        mcp_copy_code: strings::MCP_COPY_CODE.into(),
        mcp_remote: strings::MCP_REMOTE.into(),
        mcp_remote_off: strings::MCP_REMOTE_OFF.into(),
        mcp_remote_enable: strings::MCP_REMOTE_ENABLE.into(),
        mcp_remote_rotate: strings::MCP_REMOTE_ROTATE.into(),
        mcp_remote_rotate_hint: strings::MCP_REMOTE_ROTATE_HINT.into(),
        mcp_remote_revoke: strings::MCP_REMOTE_REVOKE.into(),
        mcp_remote_key_shown: strings::MCP_REMOTE_KEY_SHOWN.into(),
        mcp_copy_remote_key: strings::MCP_COPY_REMOTE_KEY.into(),
        mcp_copy_remote_url: strings::MCP_COPY_REMOTE_URL.into(),
        sync_now: strings::SYNC_NOW.into(),
        sign_in: strings::SIGN_IN.into(),
        sign_out: strings::SIGN_OUT.into(),
        devices: strings::DEVICES.into(),
        empty_trash: strings::EMPTY_TRASH.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::WindowEvent;

    #[test]
    fn a_focus_event_says_whether_the_window_has_the_focus() {
        assert_eq!(focus_in(&WindowEvent::Focused(true)), Some(true));
        assert_eq!(focus_in(&WindowEvent::Focused(false)), Some(false));
    }

    #[test]
    fn other_events_say_nothing_of_the_focus() {
        assert_eq!(focus_in(&WindowEvent::CloseRequested), None);
        assert_eq!(focus_in(&WindowEvent::Occluded(true)), None);
    }
}
