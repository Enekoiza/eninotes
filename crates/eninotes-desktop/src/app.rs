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
};

const EXCERPT_LINES: usize = 4;

pub struct App {
    pub(crate) store: Store,
    pub(crate) notebooks: Vec<Notebook>,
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
        Ok(Self {
            store,
            notebooks,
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
