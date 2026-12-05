//! The modal questions: notebook names and confirmations.

use eframe::egui::{Context, Id, Key, Modal, TextEdit, Ui, ViewportCommand};
use eninotes_core::notebook::{MAX_NAME_CHARS, Notebook, validate_name};
use uuid::Uuid;

use crate::{app::App, strings};

pub enum Dialog {
    /// Creates a notebook, or renames the one with the id.
    Name {
        id: Option<Uuid>,
        name: String,
        focus: bool,
    },
    DeleteNotebook {
        id: Uuid,
        name: String,
    },
    EmptyTrash,
    /// Asks before closing the window with text that could not be saved.
    CloseUnsaved,
}

impl Dialog {
    pub fn new_notebook() -> Self {
        Self::Name {
            id: None,
            name: String::new(),
            focus: true,
        }
    }

    pub fn rename(notebook: &Notebook) -> Self {
        Self::Name {
            id: Some(notebook.id),
            name: notebook.name.clone(),
            focus: true,
        }
    }

    pub fn delete_notebook(notebook: &Notebook) -> Self {
        Self::DeleteNotebook {
            id: notebook.id,
            name: notebook.name.clone(),
        }
    }
}

enum Answer {
    Waiting,
    Cancelled,
    Confirmed,
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut dialog) = app.dialog.take() else {
        return;
    };
    let modal = Modal::new(Id::unique("dialog")).show(ctx, |ui| match &mut dialog {
        Dialog::Name { name, focus, .. } => name_field(ui, name, focus),
        Dialog::DeleteNotebook { name, .. } => {
            ui.label(strings::confirm_delete_notebook(name));
            buttons(ui, strings::CONFIRM_DELETE, true)
        }
        Dialog::EmptyTrash => {
            ui.label(strings::CONFIRM_EMPTY_TRASH);
            buttons(ui, strings::DELETE_FOR_GOOD, true)
        }
        Dialog::CloseUnsaved => {
            ui.label(strings::CLOSE_UNSAVED);
            buttons(ui, strings::CLOSE_ANYWAY, true)
        }
    });
    let answer = if modal.should_close() {
        Answer::Cancelled
    } else {
        modal.inner
    };
    if !matches!(answer, Answer::Waiting) {
        // What the answer changes is drawn on the next frame.
        ctx.request_repaint();
    }
    match answer {
        Answer::Waiting => app.dialog = Some(dialog),
        Answer::Cancelled => {}
        Answer::Confirmed => match dialog {
            Dialog::Name { id: None, name, .. } => app.create_notebook(&name),
            Dialog::Name {
                id: Some(id), name, ..
            } => app.rename_notebook(id, &name),
            Dialog::DeleteNotebook { id, .. } => app.delete_notebook(id),
            Dialog::EmptyTrash => app.empty_trash(),
            Dialog::CloseUnsaved => {
                app.close_anyway = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        },
    }
}

fn name_field(ui: &mut Ui, name: &mut String, focus: &mut bool) -> Answer {
    let field = ui.add(
        TextEdit::singleline(name)
            .char_limit(MAX_NAME_CHARS)
            .hint_text(strings::NOTEBOOK_NAME),
    );
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(strings::NOTEBOOK_NAME));
    if std::mem::take(focus) {
        field.request_focus();
    }
    let valid = validate_name(name).is_ok();
    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    match buttons(ui, strings::SAVE, valid) {
        Answer::Waiting if entered && valid => Answer::Confirmed,
        answer => answer,
    }
}

fn buttons(ui: &mut Ui, confirm: &str, enabled: bool) -> Answer {
    ui.horizontal(|ui| {
        if ui
            .add_enabled(enabled, eframe::egui::Button::new(confirm))
            .clicked()
        {
            Answer::Confirmed
        } else if ui.button(strings::CANCEL).clicked() {
            Answer::Cancelled
        } else {
            Answer::Waiting
        }
    })
    .inner
}
