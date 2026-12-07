//! The "Claude integration" screen (SRS 8.3).

use std::path::Path;

use eframe::egui::{ComboBox, Response, ScrollArea, TextEdit, Ui};
use eninotes_core::notebook::Notebook;
use eninotes_proto::McpTool;
use jiff::tz::TimeZone;

use super::dialog::Dialog;
use crate::{
    app::App,
    mcp::{Draft, Screen, View},
    strings,
    sync::McpRequest,
};

enum Action {
    Request(McpRequest),
    AskToDisable,
    AskToRevokeRemote,
    Paste,
    Save,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let signed_in = app.sync.as_ref().is_some_and(|sync| sync.is_signed_in());
    let (Some(setup), Some(screen)) = (&app.mcp_setup, app.mcp.as_mut()) else {
        return;
    };
    ui.heading(strings::MCP_HEADING);
    if !signed_in {
        ui.label(strings::MCP_SIGN_IN_FIRST);
        return;
    }
    let mut action = None;
    let waiting = setup.waiting;
    let server_url = app.sync.as_ref().and_then(|sync| sync.server_url());
    if let Some(error) = &screen.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if waiting {
        ui.label(strings::MCP_LOADING);
    } else if ui.button(strings::MCP_RELOAD).clicked() {
        action = Some(Action::Request(McpRequest::Load));
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_enabled_ui(!waiting, |ui| {
            sections(
                ui,
                screen,
                &app.notebooks,
                &setup.server_binary,
                server_url.as_deref(),
                &app.time_zone,
                &mut action,
            );
        });
    });
    match action {
        Some(Action::Request(request)) => app.mcp_request(request),
        Some(Action::AskToDisable) => app.dialog = Some(Dialog::DisableMcp),
        Some(Action::AskToRevokeRemote) => app.dialog = Some(Dialog::RevokeRemoteMcp),
        Some(Action::Paste) => app.paste_mcp_key(),
        Some(Action::Save) => app.save_mcp_settings(),
        None => return,
    }
    ui.ctx().request_repaint();
}

fn sections(
    ui: &mut Ui,
    screen: &mut Screen,
    notebooks: &[Notebook],
    server_binary: &Path,
    server_url: Option<&str>,
    zone: &TimeZone,
    action: &mut Option<Action>,
) {
    let Screen {
        view,
        new_key,
        new_remote_key,
        pasted,
        ..
    } = screen;
    let Some(view) = view else {
        return;
    };
    key_section(ui, view, new_key.as_deref(), pasted, action);
    ui.separator();
    notebook_section(ui, &mut view.draft, notebooks);
    ui.separator();
    tool_section(ui, &mut view.draft);
    limit_section(ui, &mut view.draft);
    if ui.button(strings::MCP_SAVE).clicked() {
        *action = Some(Action::Save);
    }
    ui.separator();
    connect_section(ui, server_binary);
    ui.separator();
    remote_section(ui, view, new_remote_key.as_deref(), server_url, action);
    ui.separator();
    activity_section(ui, view, zone);
}

fn key_section(
    ui: &mut Ui,
    view: &View,
    new_key: Option<&str>,
    pasted: &mut String,
    action: &mut Option<Action>,
) {
    let hint = view.status.key_hint.as_deref().unwrap_or_default();
    if !view.status.enabled {
        ui.label(strings::MCP_OFF);
        if ui.button(strings::MCP_ENABLE).clicked() {
            *action = Some(Action::Request(McpRequest::NewKey));
        }
        return;
    }
    ui.label(strings::mcp_enabled(hint));
    ui.horizontal(|ui| {
        let rotate = ui
            .button(strings::MCP_ROTATE)
            .on_hover_text(strings::MCP_ROTATE_HINT);
        if rotate.clicked() {
            *action = Some(Action::Request(McpRequest::NewKey));
        }
        if ui.button(strings::MCP_DISABLE).clicked() {
            *action = Some(Action::AskToDisable);
        }
    });
    if let Some(key) = new_key {
        shown_once(ui, strings::MCP_KEY_SHOWN, key, strings::MCP_COPY_KEY);
    } else if !view.here {
        ui.label(strings::MCP_PASTE_HINT);
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(pasted)
                    .password(true)
                    .hint_text(strings::MCP_PASTE_FIELD),
            );
            name(ui, &field, strings::MCP_PASTE_FIELD);
            if ui.button(strings::MCP_PASTE).clicked() {
                *action = Some(Action::Paste);
            }
        });
    }
}

/// A key just generated, which will not be shown again.
fn shown_once(ui: &mut Ui, explanation: &str, key: &str, copy: &str) {
    ui.label(explanation);
    ui.monospace(key);
    if ui.button(copy).clicked() {
        ui.ctx().copy_text(key.to_owned());
    }
}

/// The access of claude.ai, with a key of its own that this PC never keeps.
fn remote_section(
    ui: &mut Ui,
    view: &View,
    new_key: Option<&str>,
    server_url: Option<&str>,
    action: &mut Option<Action>,
) {
    ui.strong(strings::MCP_REMOTE);
    let Some(hint) = view.status.remote_key_hint.as_deref() else {
        ui.label(strings::MCP_REMOTE_OFF);
        if ui.button(strings::MCP_REMOTE_ENABLE).clicked() {
            *action = Some(Action::Request(McpRequest::NewRemoteKey));
        }
        return;
    };
    ui.label(strings::mcp_remote_enabled(hint));
    ui.horizontal_wrapped(|ui| {
        if let Some(server_url) = server_url
            && ui.button(strings::MCP_COPY_REMOTE_URL).clicked()
        {
            ui.ctx()
                .copy_text(format!("{}/mcp", server_url.trim_end_matches('/')));
        }
        let rotate = ui
            .button(strings::MCP_REMOTE_ROTATE)
            .on_hover_text(strings::MCP_REMOTE_ROTATE_HINT);
        if rotate.clicked() {
            *action = Some(Action::Request(McpRequest::NewRemoteKey));
        }
        if ui.button(strings::MCP_REMOTE_REVOKE).clicked() {
            *action = Some(Action::AskToRevokeRemote);
        }
    });
    if let Some(key) = new_key {
        shown_once(
            ui,
            strings::MCP_REMOTE_KEY_SHOWN,
            key,
            strings::MCP_COPY_REMOTE_KEY,
        );
    }
}

/// Gives a widget the accessible name its visible text does not.
fn name(ui: &Ui, widget: &Response, label: impl Into<String>) {
    let label = label.into();
    ui.ctx()
        .accesskit_node_builder(widget.id, |node| node.set_label(label));
}

fn notebook_section(ui: &mut Ui, draft: &mut Draft, notebooks: &[Notebook]) {
    ui.strong(strings::MCP_NOTEBOOKS);
    for notebook in notebooks {
        let id = notebook.id.to_string();
        let (mut read, mut write) = draft.access(&id);
        ui.horizontal(|ui| {
            let reads = ui.checkbox(&mut read, strings::MCP_READ);
            name(ui, &reads, strings::mcp_may_read(&notebook.name));
            let writes = ui.checkbox(&mut write, strings::MCP_WRITE);
            name(ui, &writes, strings::mcp_may_write(&notebook.name));
            ui.weak(&notebook.name);
            if reads.changed() || writes.changed() {
                draft.set_access(&id, read, write);
            }
        });
    }
    // The Inbox is what no choice means.
    let value = |n: &Notebook| (!n.is_default).then(|| n.id.to_string());
    let chosen = &mut draft.settings.default_notebook_id;
    let shown = notebooks
        .iter()
        .find(|n| value(n) == *chosen)
        .or_else(|| notebooks.iter().find(|n| n.is_default))
        .map_or(strings::INBOX, |n| n.name.as_str());
    ui.horizontal(|ui| {
        ui.label(format!("{}:", strings::MCP_DEFAULT_NOTEBOOK));
        let combo = ComboBox::from_id_salt("mcp-default")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for notebook in notebooks {
                    ui.selectable_value(chosen, value(notebook), &notebook.name);
                }
            });
        name(ui, &combo.response, strings::MCP_DEFAULT_NOTEBOOK);
    });
}

fn tool_section(ui: &mut Ui, draft: &mut Draft) {
    ui.strong(strings::MCP_TOOLS);
    let tools = &mut draft.settings.tools;
    ui.horizontal_wrapped(|ui| {
        for tool in McpTool::ALL {
            let mut on = tools.contains(&tool);
            if ui.checkbox(&mut on, strings::mcp_tool(tool)).changed() {
                if on {
                    tools.push(tool);
                } else {
                    tools.retain(|t| *t != tool);
                }
            }
        }
    });
}

fn limit_section(ui: &mut Ui, draft: &mut Draft) {
    for (label, text) in [
        (strings::MCP_MAX_KB, &mut draft.max_kb),
        (strings::MCP_PER_MINUTE, &mut draft.per_minute),
    ] {
        ui.horizontal(|ui| {
            ui.label(label);
            let field = ui.add(TextEdit::singleline(text).desired_width(60.0));
            name(ui, &field, label);
        });
    }
}

/// The ready-made configuration (FR-MCP-06). It names the server only: the key
/// stays in the Credential Manager.
fn connect_section(ui: &mut Ui, server_binary: &Path) {
    ui.strong(strings::MCP_CONNECT);
    let path = server_binary.display().to_string();
    ui.horizontal_wrapped(|ui| {
        if ui.button(strings::MCP_COPY_DESKTOP).clicked() {
            ui.ctx().copy_text(desktop_config(&path));
        }
        if ui.button(strings::MCP_COPY_CODE).clicked() {
            ui.ctx().copy_text(format!(
                "claude mcp add --scope user eninotes -- \"{path}\""
            ));
        }
    });
}

fn desktop_config(path: &str) -> String {
    let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "{{\n  \"mcpServers\": {{\n    \"eninotes\": {{\n      \"command\": \"{escaped}\"\n    }}\n  }}\n}}"
    )
}

fn activity_section(ui: &mut Ui, view: &View, zone: &TimeZone) {
    ui.strong(strings::MCP_ACTIVITY);
    if view.activity.is_empty() {
        ui.label(strings::MCP_NO_ACTIVITY);
    }
    for entry in &view.activity {
        ui.label(strings::mcp_activity(
            entry.at,
            entry.remote,
            entry.tool,
            &entry.title,
            zone,
        ));
    }
}
