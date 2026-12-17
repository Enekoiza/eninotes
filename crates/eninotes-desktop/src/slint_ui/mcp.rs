//! The "Claude integration" screen (SRS 8.3).

use std::rc::Rc;

use eninotes_proto::McpTool;
use slint::SharedString;

use super::{MainWindow, McpNotebookRow, McpState, McpToolRow, View, rows_if_changed};
use crate::{
    app::App,
    mcp::{Draft, code_command, connector_url, desktop_config},
    strings,
    sync::McpRequest,
    ui::dialog::Dialog,
};

pub(super) fn state(app: &App) -> McpState {
    let mut state = McpState {
        offered: app.mcp_setup.is_some(),
        ..McpState::default()
    };
    let (Some(setup), Some(screen)) = (&app.mcp_setup, &app.mcp) else {
        return state;
    };
    state.open = true;
    state.signed_in = app.sync.as_ref().is_some_and(|sync| sync.is_signed_in());
    state.waiting = setup.waiting;
    state.error = screen.error.as_deref().unwrap_or_default().into();
    let Some(view) = &screen.view else {
        return state;
    };
    state.loaded = true;
    state.enabled = view.status.enabled;
    let hint = view.status.key_hint.as_deref().unwrap_or_default();
    state.enabled_text = strings::mcp_enabled(hint).into();
    state.new_key = screen.new_key.as_deref().unwrap_or_default().into();
    state.needs_key = screen.new_key.is_none() && !view.here;
    let server = setup.server_binary.display().to_string();
    state.desktop_config = desktop_config(&server).into();
    state.code_command = code_command(&server).into();
    if let Some(hint) = view.status.remote_key_hint.as_deref() {
        state.remote_enabled = true;
        state.remote_text = strings::mcp_remote_enabled(hint).into();
    }
    if let Some(url) = app.sync.as_ref().and_then(|sync| sync.server_url()) {
        state.remote_url = connector_url(&url).into();
    }
    state.new_remote_key = screen.new_remote_key.as_deref().unwrap_or_default().into();
    state
}

pub(super) fn render(window: &MainWindow, app: &App) {
    window.set_mcp(state(app));
    let pasted = app.mcp.as_ref().map_or("", |screen| screen.pasted.as_str());
    if window.get_mcp_pasted() != pasted {
        window.set_mcp_pasted(pasted.into());
    }
    let view = app.mcp.as_ref().and_then(|screen| screen.view.as_ref());
    let (max_kb, per_minute) = view.map_or(("", ""), |view| {
        (view.draft.max_kb.as_str(), view.draft.per_minute.as_str())
    });
    if window.get_mcp_max_kb() != max_kb {
        window.set_mcp_max_kb(max_kb.into());
    }
    if window.get_mcp_per_minute() != per_minute {
        window.set_mcp_per_minute(per_minute.into());
    }
    let notebooks = view.map_or_else(Vec::new, |view| notebook_rows(app, &view.draft));
    if let Some(model) = rows_if_changed(window.get_mcp_notebooks(), notebooks) {
        window.set_mcp_notebooks(model);
    }
    let tools: Vec<McpToolRow> = view.map_or_else(Vec::new, |view| {
        McpTool::ALL
            .into_iter()
            .map(|tool| McpToolRow {
                label: strings::mcp_tool(tool).into(),
                on: view.draft.settings.tools.contains(&tool),
            })
            .collect()
    });
    if let Some(model) = rows_if_changed(window.get_mcp_tools(), tools) {
        window.set_mcp_tools(model);
    }
    let activity: Vec<SharedString> = view.map_or_else(Vec::new, |view| {
        view.activity
            .iter()
            .map(|entry| {
                strings::mcp_activity(
                    entry.at,
                    entry.remote,
                    entry.tool,
                    &entry.title,
                    &app.time_zone,
                )
                .into()
            })
            .collect()
    });
    if let Some(model) = rows_if_changed(window.get_mcp_activity(), activity) {
        window.set_mcp_activity(model);
    }
}

fn notebook_rows(app: &App, draft: &Draft) -> Vec<McpNotebookRow> {
    let chosen = draft.settings.default_notebook_id.as_deref();
    // The Inbox is what no choice, or one of a notebook not here, means.
    let known = app
        .notebooks
        .iter()
        .any(|n| Some(n.id.to_string().as_str()) == chosen);
    app.notebooks
        .iter()
        .map(|notebook| {
            let id = notebook.id.to_string();
            let (read, write) = draft.access(&id);
            McpNotebookRow {
                name: notebook.name.as_str().into(),
                read,
                write,
                chosen: if known {
                    Some(id.as_str()) == chosen
                } else {
                    notebook.is_default
                },
                read_label: strings::mcp_may_read(&notebook.name).into(),
                write_label: strings::mcp_may_write(&notebook.name).into(),
                default_label: format!("{}: {}", strings::MCP_DEFAULT_NOTEBOOK, notebook.name)
                    .into(),
            }
        })
        .collect()
}

/// Changes the settings as they are being edited.
fn edit(view: &View, change: impl FnOnce(&mut Draft)) {
    view.change(|app| {
        if let Some(view) = app.mcp.as_mut().and_then(|screen| screen.view.as_mut()) {
            change(&mut view.draft);
        }
    });
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_show_mcp(move || this.change(App::show_mcp));
    let this = view.clone();
    window.on_mcp_reload(move || this.change(|app| app.mcp_request(McpRequest::Load)));
    let this = view.clone();
    window.on_mcp_new_key(move || this.change(|app| app.mcp_request(McpRequest::NewKey)));
    let this = view.clone();
    window.on_mcp_ask_disable(move || {
        this.change(|app| app.dialog = Some(Dialog::DisableMcp));
    });
    let this = view.clone();
    window.on_mcp_paste_edited(move |text| {
        this.change(|app| {
            if let Some(screen) = app.mcp.as_mut() {
                screen.pasted = text.into();
            }
        });
    });
    let this = view.clone();
    window.on_mcp_paste(move || this.change(App::paste_mcp_key));
    let this = view.clone();
    window.on_mcp_access(move |index, read, write| {
        this.change(|app| {
            let notebook = usize::try_from(index)
                .ok()
                .and_then(|index| app.notebooks.get(index))
                .map(|notebook| notebook.id.to_string());
            let view = app.mcp.as_mut().and_then(|screen| screen.view.as_mut());
            if let (Some(notebook), Some(view)) = (notebook, view) {
                view.draft.set_access(&notebook, read, write);
            }
        });
    });
    let this = view.clone();
    window.on_mcp_default_chosen(move |index| {
        this.change(|app| {
            let notebook = usize::try_from(index)
                .ok()
                .and_then(|index| app.notebooks.get(index));
            // The Inbox is what no choice means.
            let chosen = notebook.map(|n| (!n.is_default).then(|| n.id.to_string()));
            let view = app.mcp.as_mut().and_then(|screen| screen.view.as_mut());
            if let (Some(chosen), Some(view)) = (chosen, view) {
                view.draft.settings.default_notebook_id = chosen;
            }
        });
    });
    let this = view.clone();
    window.on_mcp_tool(move |index, on| {
        let tool = usize::try_from(index)
            .ok()
            .and_then(|index| McpTool::ALL.into_iter().nth(index));
        edit(&this, |draft| {
            if let Some(tool) = tool {
                let tools = &mut draft.settings.tools;
                tools.retain(|t| *t != tool);
                if on {
                    tools.push(tool);
                }
            }
        });
    });
    let this = view.clone();
    window.on_mcp_max_kb_edited(move |text| edit(&this, |draft| draft.max_kb = text.into()));
    let this = view.clone();
    window.on_mcp_per_minute_edited(move |text| {
        edit(&this, |draft| draft.per_minute = text.into());
    });
    let this = view.clone();
    window.on_mcp_save(move || this.change(App::save_mcp_settings));
    let this = view.clone();
    window.on_mcp_new_remote_key(move || {
        this.change(|app| app.mcp_request(McpRequest::NewRemoteKey));
    });
    let this = view.clone();
    window.on_mcp_ask_revoke_remote(move || {
        this.change(|app| app.dialog = Some(Dialog::RevokeRemoteMcp));
    });
}
