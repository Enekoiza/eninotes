//! The state of the app and the actions on it. The views are in `ui`.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use eframe::egui::{Context, Ui};
use egui_commonmark::CommonMarkCache;
use eninotes_core::{
    board::Board,
    note::{Note, excerpt},
    notebook::Notebook,
    position::Position,
};
use eninotes_sync::Status;
use global_hotkey::GlobalHotKeyManager;
use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};
use uuid::Uuid;

use crate::{
    hotkey, mcp,
    store::{Error, Result, SearchHit, Store, Trash},
    strings,
    sync::{DeviceRequest, SignIn, SignInError, SyncService},
    theme::Theme,
    transfer,
    ui::{
        capture::{self, Capture},
        dialog::{self, Dialog},
        editor::{self, Editor, Tab},
        settings,
    },
    update::{UpdateService, UpdateState},
    window::{Repaint, Window},
};

const EXCERPT_LINES: usize = 4;
const THEME_KEY: &str = "theme";

pub struct App {
    pub(crate) store: Store,
    pub(crate) notebooks: Vec<Notebook>,
    /// Notes per notebook, for the sidebar.
    pub(crate) counts: HashMap<Uuid, usize>,
    pub(crate) dialog: Option<Dialog>,
    /// The user chose to close although the open note could not be saved.
    pub(crate) close_anyway: bool,
    /// What is typed in the search box; results replace the board while set.
    pub(crate) query: String,
    pub(crate) only_current: bool,
    pub(crate) hits: Vec<SearchHit>,
    /// Loaded while the trash is on screen.
    pub(crate) trash: Option<Trash>,
    pub(crate) theme: Theme,
    /// Asks for a folder; the system dialog unless a test replaces it.
    folder_picker: Box<dyn Fn() -> Option<PathBuf>>,
    /// The outcome of the last export or import.
    pub(crate) notice: Option<String>,
    pub(crate) capture: Option<Capture>,
    pub(crate) capture_requested: Arc<AtomicBool>,
    /// Dropping it would unregister the hotkey.
    hotkey: Option<GlobalHotKeyManager>,
    /// The notebook on the board.
    pub(crate) notebook: Uuid,
    pub(crate) board: Board,
    /// The note open in the right panel.
    pub(crate) editor: Option<Editor>,
    pub(crate) tab: Tab,
    /// Where the notes of the last move were, for Ctrl+Z (FR-RO-06).
    undo: Option<Vec<(Uuid, Position)>>,
    pub(crate) time_zone: TimeZone,
    pub(crate) markdown: CommonMarkCache,
    /// Card excerpts, worked out when a card is first drawn.
    excerpts: HashMap<Uuid, String>,
    /// Goes up whenever saved notes or what the store holds are read in again,
    /// so a view knows when to redraw outside its own callbacks.
    revision: u64,
    /// The last thing that went wrong, shown until dismissed.
    pub(crate) error: Option<String>,
    /// Absent where there is nothing to sync with, as in most tests.
    pub(crate) sync: Option<Box<dyn SyncService>>,
    /// Whether the window had the focus, the last time it said.
    focused: Option<bool>,
    /// Absent where no copies are wanted, as in most tests.
    backups: Option<Backups>,
    /// Absent where there is nothing to update, as in most tests.
    updates: Option<Updates>,
    /// Absent where the MCP integration is not offered, as in most tests.
    pub(crate) mcp_setup: Option<mcp::Setup>,
    /// The "Claude integration" screen, while on show.
    pub(crate) mcp: Option<mcp::Screen>,
}

/// The longest the app waits, while closing, for the last changes to go out.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

/// How often the app looks for a newer version.
const UPDATE_CHECK_EVERY: SignedDuration = SignedDuration::from_hours(24);

/// What the sync bar says, in either window.
pub(crate) struct SyncBar {
    pub(crate) signed_in: bool,
    pub(crate) text: String,
    /// The text tells of something that went wrong.
    pub(crate) problem: bool,
    pub(crate) can_sync: bool,
    /// The session ran out, so it offers to sign in again.
    pub(crate) expired: bool,
}

/// What the update bar says, in either window.
pub(crate) struct UpdateBar {
    pub(crate) text: String,
    /// The button that installs, where there is something to press.
    pub(crate) action: Option<&'static str>,
    pub(crate) problem: bool,
}

struct Updates {
    service: Box<dyn UpdateService>,
    now: Box<dyn Fn() -> Timestamp>,
    last_check: Option<Timestamp>,
}

/// Where the daily copies go, and the last day one was tried for.
struct Backups {
    folder: PathBuf,
    today: Box<dyn Fn() -> Date>,
    last_tried: Option<Date>,
}

impl App {
    pub fn new(store: Store) -> Result<Self> {
        let notebooks = store.notebooks()?;
        let inbox = notebooks
            .iter()
            .find(|n| n.is_default)
            .ok_or(Error::NotFound)?
            .id;
        let board = Board::new(store.notes(inbox)?);
        let counts = store.note_counts()?;
        let theme = Theme::from_stored(store.setting(THEME_KEY)?.as_deref());
        let capture = Capture::restored(&store)?;
        Ok(Self {
            store,
            notebooks,
            counts,
            dialog: None,
            close_anyway: false,
            query: String::new(),
            only_current: false,
            hits: Vec::new(),
            trash: None,
            theme,
            folder_picker: Box::new(|| rfd::FileDialog::new().pick_folder()),
            notice: None,
            capture,
            capture_requested: Arc::default(),
            hotkey: None,
            notebook: inbox,
            board,
            editor: None,
            tab: Tab::default(),
            undo: None,
            time_zone: TimeZone::system(),
            markdown: CommonMarkCache::default(),
            excerpts: HashMap::new(),
            revision: 0,
            error: None,
            sync: None,
            focused: None,
            backups: None,
            updates: None,
            mcp_setup: None,
            mcp: None,
        })
    }

    /// The app on the database at `path`. If it cannot be opened, `tell`
    /// explains it to the user; the detail goes to the log.
    pub fn open_at(path: &Path, tell: impl FnOnce(&str)) -> Option<Self> {
        match Store::open(path).and_then(Self::new) {
            Ok(app) => Some(app),
            Err(e) => {
                tracing::error!("cannot open {}: {e}", path.display());
                let folder = path.parent().unwrap_or(path);
                tell(&strings::startup_failed(&folder.display().to_string()));
                None
            }
        }
    }

    /// Keeps a daily copy of the database in `folder` (NFR-06): one now, and
    /// another whenever `today` turns a new day while the app is open. A copy
    /// that cannot be made is reported on the error output and tried again
    /// the next day; it never stops the app.
    pub fn with_backups(mut self, folder: PathBuf, today: Box<dyn Fn() -> Date>) -> Self {
        self.backups = Some(Backups {
            folder,
            today,
            last_tried: None,
        });
        self.back_up();
        self
    }

    fn back_up(&mut self) {
        let Some(backups) = self.backups.as_mut() else {
            return;
        };
        let today = (backups.today)();
        if backups.last_tried == Some(today) {
            return;
        }
        backups.last_tried = Some(today);
        if let Err(e) = self.store.backup_daily(&backups.folder, today) {
            tracing::error!("cannot back up the database: {e}");
        }
    }

    /// Looks for a newer version now and every 24 hours, and offers it in
    /// the status bar. `now` tells the time.
    pub fn with_updates(
        mut self,
        service: Box<dyn UpdateService>,
        now: Box<dyn Fn() -> Timestamp>,
    ) -> Self {
        self.updates = Some(Updates {
            service,
            now,
            last_check: None,
        });
        self.check_for_updates();
        self
    }

    fn check_for_updates(&mut self) {
        let Some(updates) = self.updates.as_mut() else {
            return;
        };
        let now = (updates.now)();
        let due = updates
            .last_check
            .is_none_or(|last| now.duration_since(last) >= UPDATE_CHECK_EVERY);
        if due {
            updates.last_check = Some(now);
            updates.service.check();
        }
    }

    pub(crate) fn update_state(&self) -> Option<UpdateState> {
        self.updates.as_ref().map(|u| u.service.state())
    }

    /// Absent while there is nothing to tell about.
    pub(crate) fn update_bar(&self) -> Option<UpdateBar> {
        let (text, action, problem) = match self.update_state()? {
            UpdateState::Idle => return None,
            UpdateState::Available { version } => (
                strings::update_available(&version),
                Some(strings::UPDATE_INSTALL),
                false,
            ),
            UpdateState::Installing | UpdateState::ReadyToInstall => {
                (strings::UPDATE_INSTALLING.to_owned(), None, false)
            }
            UpdateState::Failed => (
                strings::UPDATE_FAILED.to_owned(),
                Some(strings::UPDATE_RETRY),
                true,
            ),
        };
        Some(UpdateBar {
            text,
            action,
            problem,
        })
    }

    /// Downloads the new version, after saving what is open. Nothing is
    /// downloaded if that cannot be saved: the app is about to restart.
    /// `finish_update` saves again right before installing.
    pub(crate) fn install_update(&mut self) {
        if !self.flush() {
            // Not `error`: the failing autosave rewrites that every frame.
            self.notice = Some(strings::UPDATE_UNSAVED.to_owned());
            return;
        }
        self.clear_update_notice();
        if let Some(updates) = &self.updates {
            updates.service.install();
        }
    }

    /// Takes away the notice that an install waits for a save, and no other.
    fn clear_update_notice(&mut self) {
        if self.notice.as_deref() == Some(strings::UPDATE_UNSAVED) {
            self.notice = None;
        }
    }

    /// The notice that an install waits for a save goes once nothing is
    /// unsaved, or once no install can be waiting for one.
    fn drop_stale_update_notice(&mut self) {
        let unsaved = self.editor.as_ref().is_some_and(|e| e.unsaved.is_some());
        let waiting = matches!(
            self.update_state(),
            Some(UpdateState::Available { .. } | UpdateState::Failed | UpdateState::ReadyToInstall)
        );
        if !unsaved || !waiting {
            self.clear_update_notice();
        }
    }

    /// Installs a downloaded version once what is open is saved and no quick
    /// capture holds text; the app ends there. Until then, the install waits.
    fn finish_update(&mut self) {
        if self.update_state() != Some(UpdateState::ReadyToInstall) {
            return;
        }
        // Closing now would lose what the capture holds; it ends with Save or Cancel.
        if self.capture.as_ref().is_some_and(Capture::has_text) {
            return;
        }
        if !self.flush() {
            self.notice = Some(strings::UPDATE_UNSAVED.to_owned());
            return;
        }
        self.clear_update_notice();
        if let Some(updates) = &self.updates {
            updates.service.finish_install();
        }
    }

    /// The zone dates are shown in.
    pub fn with_time_zone(mut self, time_zone: TimeZone) -> Self {
        self.time_zone = time_zone;
        self
    }

    /// Connects the app to a sync (SRS 6).
    pub fn with_sync(mut self, sync: Box<dyn SyncService>) -> Self {
        self.sync = Some(sync);
        self
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub fn selected(&self) -> Option<Uuid> {
        self.editor.as_ref().map(|e| e.id)
    }

    /// Writes anything still unsaved and sends what is queued; called when
    /// the app closes. Without a connection it goes out on the next start.
    /// Returns whether nothing was left unsaved.
    pub fn close(&mut self) -> bool {
        let saved = self.flush();
        self.send_queued();
        saved
    }

    /// Whether closing has something to send: signed in, with changes queued.
    fn has_queued(&mut self) -> bool {
        if !self.sync.as_ref().is_some_and(|sync| sync.is_signed_in()) {
            return false;
        }
        let queued = self.store.has_pending_changes();
        self.report(queued).unwrap_or(false)
    }

    fn send_queued(&mut self) {
        if self.has_queued()
            && let Some(sync) = &self.sync
        {
            sync.flush(CLOSE_WAIT);
        }
    }

    /// What eframe runs before every frame, and alone while minimised:
    /// due saves, the capture hotkey and the close guard.
    pub fn tick(&mut self, window: &dyn Window) {
        editor::autosave(self, window);
        self.back_up();
        self.check_for_updates();
        self.finish_update();
        self.drop_stale_update_notice();
        capture::poll(self, window);
        self.guard_close(window);
        self.notice_focus(window);
        self.poll_mcp();
        dialog::poll(self);
        if self.sync.as_ref().is_some_and(|sync| sync.take_updates()) {
            // What arrived is not a local change: it must not trigger a round.
            self.refresh();
        }
    }

    /// Tells the sync when the window gets the focus back.
    fn notice_focus(&mut self, window: &dyn Window) {
        let Some(focused) = window.focused() else {
            return;
        };
        if self.focused.replace(focused) == Some(false)
            && focused
            && let Some(sync) = &self.sync
        {
            sync.window_focused();
        }
    }

    /// Keeps the window open while closing would lose text; otherwise hides it
    /// at once if closing will wait for the sync.
    pub(crate) fn guard_close(&mut self, window: &dyn Window) {
        if !window.close_requested() {
            return;
        }
        let capturing = self.capture.as_ref().is_some_and(Capture::has_text);
        // Closing anyway gives up the note's text, not a capture typed since.
        let saved = self.close_anyway || self.flush();
        if saved && !capturing {
            // `on_exit` waits for the sync to send what is queued; the window goes
            // first so that it does not hang on screen meanwhile.
            if self.has_queued() {
                window.set_visible(false);
            }
            return;
        }
        window.cancel_close();
        if let Some(capture) = self.capture.as_mut().filter(|c| c.has_text()) {
            capture.highlight_buttons();
        }
        // The capture is shown on top; the editor is dealt with on the next try.
        if !saved && !capturing && self.dialog.is_none() {
            self.dialog = Some(Dialog::CloseUnsaved);
        }
        // Minimised, nothing would be drawn to answer.
        if window.minimised() == Some(true) {
            window.set_minimised(false);
        }
        window.focus();
        window.request_repaint();
    }

    pub(crate) fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        let saved = self.store.set_setting(THEME_KEY, theme.stored());
        self.report(saved);
    }

    /// Replaces the folder dialog.
    pub fn set_folder_picker(&mut self, picker: Box<dyn Fn() -> Option<PathBuf>>) {
        self.folder_picker = picker;
    }

    /// Exports one notebook, or all, to a folder the user picks.
    pub(crate) fn export(&mut self, notebook: Option<Uuid>) {
        self.flush();
        let Some(folder) = (self.folder_picker)() else {
            return;
        };
        let written = transfer::export(&self.store, notebook, &folder);
        self.notice = self.report(written).map(strings::exported);
    }

    pub(crate) fn import(&mut self, notebook: Uuid) {
        self.flush();
        let Some(folder) = (self.folder_picker)() else {
            return;
        };
        if notebook == self.notebook {
            self.undo = None;
        }
        let done = transfer::import(&self.store, notebook, &folder);
        self.notice = self
            .report(done)
            .map(|r| strings::imported(r.imported, &r.skipped));
        self.reload();
    }

    /// Set to ask for the quick capture, as the global hotkey does.
    pub fn capture_signal(&self) -> Arc<AtomicBool> {
        self.capture_requested.clone()
    }

    /// Shows that the quick capture hotkey could not be registered.
    pub fn hotkey_failed(&mut self) {
        self.error = Some(strings::HOTKEY_UNAVAILABLE.to_owned());
    }

    /// Listens for Ctrl+Shift+Alt+N for as long as the app lives.
    pub fn enable_hotkey(&mut self, repaint: Repaint) {
        match hotkey::register(repaint, self.capture_signal()) {
            Ok(manager) => self.hotkey = Some(manager),
            Err(e) => {
                // The detail is for whoever reads the error output.
                tracing::error!("hotkey registration failed: {e}");
                self.hotkey_failed();
            }
        }
    }

    /// Keeps what the quick capture holds; empty text forgets it.
    pub(crate) fn keep_draft(&mut self, title: &str, body: &str) {
        let kept = capture::keep(&self.store, title, body);
        self.report(kept);
    }

    /// Saves a quick capture to the Inbox; an empty one is just dropped.
    /// Returns whether the text is safe.
    pub(crate) fn save_capture(&mut self, title: &str, body: &str) -> bool {
        if title.is_empty() && body.is_empty() {
            return true;
        }
        let Some(inbox) = self.notebooks.iter().find(|n| n.is_default).map(|n| n.id) else {
            return false;
        };
        if inbox == self.notebook {
            self.undo = None;
        }
        self.flush();
        let saved = self.store.create_note_with(inbox, title, body).map(drop);
        let saved = self.report(saved).is_some();
        self.reload();
        saved
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let theme = settings::preference(self.theme);
        if ui.ctx().options(|o| o.theme_preference) != theme {
            ui.ctx().set_theme(theme);
        }
        crate::ui::show(self, ui);
    }

    /// Tells a view that something it shows changed outside its callbacks.
    pub(crate) fn changed(&mut self) {
        self.revision += 1;
    }

    /// Keeps an error to show it instead of losing it.
    pub(crate) fn report<T>(&mut self, result: Result<T>) -> Option<T> {
        result
            .map_err(|e| {
                tracing::error!("operation failed: {e}");
                self.error = Some(strings::error(&e));
            })
            .ok()
    }

    /// Reads the notebooks and the current board again, after a local change.
    pub(crate) fn reload(&mut self) {
        self.refresh();
        self.sync_changed();
    }

    /// Lets the sync know something changed here (FR-SY-02).
    fn sync_changed(&self) {
        if let Some(sync) = &self.sync {
            sync.local_change();
        }
    }

    /// Absent where there is nothing to sync with.
    pub(crate) fn sync_bar(&self) -> Option<SyncBar> {
        let sync = self.sync.as_ref()?;
        let status = sync.status();
        let text = match &status {
            Status::Synced => strings::SYNC_SYNCED.to_owned(),
            Status::Syncing => sync
                .downloading()
                .map_or_else(|| strings::SYNC_SYNCING.to_owned(), strings::downloading),
            Status::Offline => strings::SYNC_OFFLINE.to_owned(),
            Status::SignedOut => strings::SYNC_SIGNED_OUT.to_owned(),
            Status::Error(failure) => strings::sync_error(*failure),
        };
        Some(SyncBar {
            signed_in: sync.is_signed_in(),
            text,
            problem: matches!(status, Status::Error(_) | Status::SignedOut),
            can_sync: !matches!(status, Status::Syncing | Status::SignedOut),
            expired: status == Status::SignedOut,
        })
    }

    pub(crate) fn sync_now(&self) {
        if let Some(sync) = &self.sync {
            sync.sync_now();
        }
    }

    /// Opens the list of devices and asks the server for it.
    pub(crate) fn show_devices(&mut self) {
        if let Some(sync) = self.sync.as_mut() {
            sync.devices(DeviceRequest::Load);
            self.dialog = Some(Dialog::devices());
        }
    }

    /// Starts signing in; `poll_sign_in` tells how it went.
    pub(crate) fn sign_in(&mut self, request: &SignIn) -> std::result::Result<(), SignInError> {
        let Some(server_url) = eninotes_sync::server_url(&request.server_url) else {
            return Err(SignInError::InsecureUrl);
        };
        if self.sync.is_some() {
            self.set_mcp_aside_for(&server_url, &request.email);
        }
        match self.sync.as_mut() {
            Some(sync) => {
                sync.sign_in(&SignIn {
                    server_url,
                    ..request.clone()
                });
                Ok(())
            }
            None => Err(SignInError::Failed(eninotes_sync::Failure::Unexpected)),
        }
    }

    /// The outcome of the sign-in that was started, once there is one.
    pub(crate) fn poll_sign_in(&mut self) -> Option<std::result::Result<(), SignInError>> {
        let outcome = self.sync.as_mut()?.poll_sign_in();
        if outcome.is_some() {
            self.settle_mcp_after_sign_in();
        }
        outcome
    }

    pub(crate) fn sign_out(&mut self) {
        if let Some(sync) = self.sync.as_mut() {
            sync.sign_out();
        }
        self.forget_mcp();
    }

    /// Reads the notebooks and the current board again.
    fn refresh(&mut self) {
        let notebooks = self.store.notebooks();
        if let Some(notebooks) = self.report(notebooks) {
            self.notebooks = notebooks;
            // The server's Inbox may have replaced the one that was shown.
            if !self.notebooks.iter().any(|n| n.id == self.notebook)
                && let Some(inbox) = self.notebooks.iter().find(|n| n.is_default)
            {
                self.notebook = inbox.id;
                self.undo = None;
            }
        }
        let counts = self.store.note_counts();
        if let Some(counts) = self.report(counts) {
            self.counts = counts;
        }
        let notes = self.store.notes(self.notebook);
        if let Some(notes) = self.report(notes) {
            self.board = Board::new(notes);
            self.excerpts.clear();
        }
        self.follow_pulled_edit();
        self.run_search();
        if self.trash.is_some() {
            self.load_trash();
        }
        self.revision += 1;
    }

    /// The open note was changed by a pull: without unsaved typing it shows
    /// the new text, comparing against the revision the stored text comes
    /// from; with some, the text stays and is saved from the revision it
    /// started from.
    fn follow_pulled_edit(&mut self) {
        let Some(editor) = self.editor.as_ref().filter(|e| e.unsaved.is_none()) else {
            return;
        };
        let Ok(rev) = self.store.note_seen_rev(editor.id) else {
            return;
        };
        if rev == editor.rev {
            return;
        }
        let id = editor.id;
        let Some(note) = self.board.notes().iter().find(|n| n.id == id) else {
            return;
        };
        let (title, body) = (note.title.clone(), note.body.clone());
        if let Some(editor) = self.editor.as_mut() {
            editor.title = title;
            editor.body = body;
            editor.rev = rev;
        }
    }

    fn run_search(&mut self) {
        let notebook = self.only_current.then_some(self.notebook);
        let hits = self.store.search(&self.query, notebook);
        self.hits = self.report(hits).unwrap_or_default();
    }

    /// The query or its scope changed.
    pub(crate) fn search_changed(&mut self) {
        self.mcp = None;
        // What was just typed must be findable.
        self.flush();
        self.trash = None;
        self.run_search();
    }

    pub(crate) fn open_result(&mut self, notebook: Uuid, note: Uuid) {
        self.mcp = None;
        // Leaving the results with text that cannot be saved would lose both.
        if !self.flush() {
            return;
        }
        self.select_notebook(notebook);
        self.open(note);
    }

    pub(crate) fn show_trash(&mut self) {
        self.mcp = None;
        if !self.close_note() {
            return;
        }
        self.query.clear();
        let purged = self.store.purge_expired();
        self.report(purged);
        self.load_trash();
    }

    fn load_trash(&mut self) {
        let trash = self.store.trash();
        self.trash = self.report(trash);
    }

    pub(crate) fn delete_note(&mut self, id: Uuid) {
        if !self.flush() {
            return;
        }
        self.undo = None;
        let deleted = self.store.delete_note(id);
        if self.report(deleted).is_some() && self.selected() == Some(id) {
            self.editor = None;
        }
        self.reload();
    }

    pub(crate) fn restore_note(&mut self, id: Uuid) {
        self.undo = None;
        let restored = self.store.restore_note(id);
        self.report(restored);
        self.reload();
    }

    pub(crate) fn restore_notebook(&mut self, id: Uuid) {
        let restored = self.store.restore_notebook(id);
        self.report(restored);
        self.reload();
    }

    pub(crate) fn empty_trash(&mut self) {
        let emptied = self.store.empty_trash();
        self.report(emptied);
        self.reload();
    }

    pub(crate) fn new_note(&mut self) {
        if !self.flush() {
            return;
        }
        self.undo = None;
        let created = self.store.create_note(self.notebook);
        if let Some(note) = self.report(created) {
            let mut editor = Editor::new(&note, None);
            editor.focus_title = true;
            self.editor = Some(editor);
            self.tab = Tab::Edit;
            *self.counts.entry(self.notebook).or_default() += 1;
            self.board.insert(note);
            self.sync_changed();
        }
    }

    /// Opens a note of the current board, saving the one that was open.
    pub(crate) fn open(&mut self, id: Uuid) {
        if self.selected() == Some(id) || !self.flush() {
            return;
        }
        let seen = self.store.note_seen_rev(id);
        let Some(rev) = self.report(seen) else {
            return;
        };
        if let Some(editor) = self.note(id).map(|note| Editor::new(note, rev)) {
            self.editor = Some(editor);
        }
    }

    /// Whether it closed: a note that cannot be saved stays open.
    pub(crate) fn close_note(&mut self) -> bool {
        let saved = self.flush();
        if saved {
            self.editor = None;
        }
        saved
    }

    /// Saves the open note if it has unsaved changes, and returns whether
    /// nothing is left unsaved. What could not be written is kept.
    pub(crate) fn flush(&mut self) -> bool {
        let Some(editor) = self.editor.as_ref().filter(|e| e.unsaved.is_some()) else {
            return true;
        };
        let saved = self
            .store
            .update_note_from(editor.id, &editor.title, &editor.body, editor.rev);
        let (id, title, body) = (editor.id, editor.title.clone(), editor.body.clone());
        let Some(updated_at) = self.report(saved) else {
            return false;
        };
        self.board.set_text(id, title, body, updated_at);
        self.revision += 1;
        self.excerpts.remove(&id);
        if let Some(editor) = self.editor.as_mut() {
            editor.unsaved = None;
        }
        if !self.query.is_empty() {
            self.run_search();
        }
        self.sync_changed();
        true
    }

    /// Drops a note into a gap of the board and saves the new order.
    pub(crate) fn move_note(&mut self, id: Uuid, gap: usize) {
        let before: Vec<_> = self
            .board
            .notes()
            .iter()
            .map(|n| (n.id, n.position.clone()))
            .collect();
        let changed = self.board.move_note(id, gap);
        if changed.is_empty() {
            return;
        }
        self.undo = Some(
            before
                .into_iter()
                .filter(|(id, _)| changed.contains(id))
                .collect(),
        );
        let saved = self.store.save_positions(&self.board, &changed);
        if self.report(saved).is_none() {
            // The screen must not show an order that was not saved.
            self.reload();
        } else {
            self.sync_changed();
        }
    }

    /// Moves a note one place up or down (FR-RO-05).
    pub(crate) fn step_note(&mut self, id: Uuid, down: bool) {
        if let Some(index) = self.board.notes().iter().position(|n| n.id == id) {
            // Gaps are counted with the note still in place.
            let gap = if down {
                index + 2
            } else {
                index.saturating_sub(1)
            };
            self.move_note(id, gap);
        }
    }

    pub(crate) fn undo_move(&mut self) {
        if let Some(positions) = self.undo.take() {
            let restored = self.store.set_positions(&positions);
            self.report(restored);
            self.reload();
        }
    }

    pub(crate) fn set_pinned(&mut self, id: Uuid, pinned: bool) {
        self.undo = None;
        self.flush();
        let saved = self.store.set_pinned(id, pinned);
        self.report(saved);
        self.reload();
    }

    pub(crate) fn duplicate_note(&mut self, id: Uuid) {
        self.undo = None;
        self.flush();
        let copied = self.store.duplicate_note(id);
        self.report(copied);
        self.reload();
    }

    pub(crate) fn select_notebook(&mut self, id: Uuid) {
        self.mcp = None;
        self.trash = None;
        self.query.clear();
        if id != self.notebook {
            if !self.close_note() {
                return;
            }
            self.undo = None;
            self.notebook = id;
            self.reload();
        }
    }

    pub(crate) fn create_notebook(&mut self, name: &str) {
        let created = self.store.create_notebook(name);
        if let Some(notebook) = self.report(created) {
            self.select_notebook(notebook.id);
            self.sync_changed();
        }
    }

    pub(crate) fn rename_notebook(&mut self, id: Uuid, name: &str) {
        let renamed = self.store.rename_notebook(id, name);
        self.report(renamed);
        self.reload();
    }

    pub(crate) fn set_notebook_colour(&mut self, id: Uuid, colour: Option<&str>) {
        let saved = self.store.set_notebook_color(id, colour);
        self.report(saved);
        self.reload();
    }

    pub(crate) fn move_notebook(&mut self, id: Uuid, gap: usize) {
        let moved = self.store.move_notebook(id, gap);
        self.report(moved);
        self.reload();
    }

    pub(crate) fn delete_notebook(&mut self, id: Uuid) {
        if !self.flush() {
            return;
        }
        let deleted = self.store.delete_notebook(id);
        if self.report(deleted).is_none() {
            return;
        }
        if self.notebook == id
            && let Some(inbox) = self.notebooks.iter().find(|n| n.is_default)
        {
            self.notebook = inbox.id;
            self.editor = None;
            self.undo = None;
        }
        self.reload();
    }

    pub(crate) fn move_to_notebook(&mut self, note: Uuid, notebook: Uuid) {
        if !self.flush() {
            return;
        }
        self.undo = None;
        let moved = self.store.move_note_to_notebook(note, notebook);
        if self.report(moved).is_some()
            && self.selected() == Some(note)
            && notebook != self.notebook
        {
            self.editor = None;
        }
        self.reload();
    }

    pub(crate) fn note(&self, id: Uuid) -> Option<&Note> {
        self.board.notes().iter().find(|n| n.id == id)
    }

    /// A note of the board and its excerpt, worked out the first time.
    pub(crate) fn card(&mut self, index: usize) -> (&Note, &str) {
        let note = &self.board.notes()[index];
        let excerpt = self
            .excerpts
            .entry(note.id)
            .or_insert_with(|| excerpt(&note.body, EXCERPT_LINES));
        (note, excerpt)
    }
}

impl eframe::App for App {
    // Runs even while the window is minimised, so nothing waits to be saved.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.close();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
