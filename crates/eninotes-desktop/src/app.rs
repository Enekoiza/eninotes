//! The state of the app and the actions on it. The views are in `ui`.

use std::collections::HashMap;

use eframe::egui::Ui;
use egui_commonmark::CommonMarkCache;
use eninotes_core::{
    board::Board,
    note::{Note, excerpt},
    notebook::Notebook,
};
use jiff::tz::TimeZone;
use uuid::Uuid;

use crate::{
    store::{Error, Result, Store},
    strings,
    ui::dialog::Dialog,
};

const EXCERPT_LINES: usize = 4;

pub struct App {
    pub(crate) store: Store,
    pub(crate) notebooks: Vec<Notebook>,
    /// Notes per notebook, for the sidebar.
    pub(crate) counts: HashMap<Uuid, usize>,
    pub(crate) dialog: Option<Dialog>,
    /// The notebook on the board.
    pub(crate) notebook: Uuid,
    pub(crate) board: Board,
    pub(crate) selected: Option<Uuid>,
    pub(crate) time_zone: TimeZone,
    pub(crate) markdown: CommonMarkCache,
    /// Card excerpts, worked out when a card is first drawn.
    excerpts: HashMap<Uuid, String>,
    /// The last thing that went wrong, shown until dismissed.
    pub(crate) error: Option<String>,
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
        Ok(Self {
            store,
            notebooks,
            counts,
            dialog: None,
            notebook: inbox,
            board,
            selected: None,
            time_zone: TimeZone::system(),
            markdown: CommonMarkCache::default(),
            excerpts: HashMap::new(),
            error: None,
        })
    }

    /// The zone dates are shown in.
    pub fn with_time_zone(mut self, time_zone: TimeZone) -> Self {
        self.time_zone = time_zone;
        self
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn selected(&self) -> Option<Uuid> {
        self.selected
    }

    pub fn show(&mut self, ui: &mut Ui) {
        crate::ui::show(self, ui);
    }

    /// Keeps an error to show it instead of losing it.
    pub(crate) fn report<T>(&mut self, result: Result<T>) -> Option<T> {
        result
            .map_err(|e| self.error = Some(format!("{}: {e}", strings::ERROR)))
            .ok()
    }

    /// Reads the notebooks and the current board again.
    pub(crate) fn reload(&mut self) {
        let notebooks = self.store.notebooks();
        if let Some(notebooks) = self.report(notebooks) {
            self.notebooks = notebooks;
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
    }

    pub(crate) fn new_note(&mut self) {
        let created = self.store.create_note(self.notebook);
        if let Some(note) = self.report(created) {
            self.selected = Some(note.id);
            *self.counts.entry(self.notebook).or_default() += 1;
            self.board.insert(note);
        }
    }

    /// Drops a note into a gap of the board and saves the new order.
    pub(crate) fn move_note(&mut self, id: Uuid, gap: usize) {
        let changed = self.board.move_note(id, gap);
        if changed.is_empty() {
            return;
        }
        let saved = self.store.save_positions(&self.board, &changed);
        if self.report(saved).is_none() {
            // The screen must not show an order that was not saved.
            self.reload();
        }
    }

    pub(crate) fn select_notebook(&mut self, id: Uuid) {
        if id != self.notebook {
            self.notebook = id;
            self.selected = None;
            self.reload();
        }
    }

    pub(crate) fn create_notebook(&mut self, name: &str) {
        let created = self.store.create_notebook(name);
        if let Some(notebook) = self.report(created) {
            self.select_notebook(notebook.id);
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
        let deleted = self.store.delete_notebook(id);
        if self.report(deleted).is_none() {
            return;
        }
        if self.notebook == id
            && let Some(inbox) = self.notebooks.iter().find(|n| n.is_default)
        {
            self.notebook = inbox.id;
            self.selected = None;
        }
        self.reload();
    }

    pub(crate) fn move_to_notebook(&mut self, note: Uuid, notebook: Uuid) {
        let moved = self.store.move_note_to_notebook(note, notebook);
        self.report(moved);
        if self.selected == Some(note) && notebook != self.notebook {
            self.selected = None;
        }
        self.reload();
    }

    pub(crate) fn note(&self, id: Uuid) -> Option<&Note> {
        self.board.notes().iter().find(|n| n.id == id)
    }

    pub(crate) fn excerpt_of(&mut self, note: &Note) -> &str {
        self.excerpts
            .entry(note.id)
            .or_insert_with(|| excerpt(&note.body, EXCERPT_LINES))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
