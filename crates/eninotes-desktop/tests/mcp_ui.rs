//! The "Claude integration" screen (SRS 8.3, FR-MCP-01 to 07 and 09).

mod common;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use common::{
    TestStore,
    ui::{UiTest, start_with},
};
use eframe::egui::OutputCommand;
use egui_kittest::kittest::Queryable;
use eninotes_desktop::{
    strings,
    sync::{McpError, McpReply, McpRequest, SignIn, SignInError, SyncService},
};
use eninotes_proto::{McpActivity, McpSettings, McpStatus, McpTool, NotebookAccess};
use eninotes_sync::{McpConnection, McpKeyStore, MemoryMcpKeys, Status};
use uuid::Uuid;

const URL: &str = "https://notas.example.com";
const SERVER_EXE: &str = r"C:\Program Files\Eninotes\eninotes-mcp.exe";

fn key(end: &str) -> String {
    format!("enk_{}{end}", "0".repeat(60))
}

#[derive(Default)]
struct Server {
    signed_out: bool,
    /// What every request answers while set.
    fails: Option<fn() -> McpError>,
    hint: Option<String>,
    settings: McpSettings,
    activity: Vec<McpActivity>,
    requests: Vec<McpRequest>,
    pending: Option<Result<McpReply, McpError>>,
    /// While set, answers wait in `held` until released.
    hold: bool,
    held: Option<Result<McpReply, McpError>>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Server>>);

impl Fake {
    fn with<T>(&self, read: impl FnOnce(&mut Server) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }

    fn enabled(end: &str) -> Self {
        let fake = Self::default();
        fake.with(|s| s.hint = Some(end.to_owned()));
        fake
    }
}

impl SyncService for Fake {
    fn status(&self) -> Status {
        Status::Synced
    }
    fn is_signed_in(&self) -> bool {
        self.with(|s| !s.signed_out)
    }
    fn sync_now(&self) {}
    fn local_change(&self) {}
    fn sign_in(&mut self, _request: &SignIn) {}
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        None
    }
    fn sign_out(&mut self) {
        self.with(|s| s.signed_out = true);
    }
    fn take_updates(&self) -> bool {
        false
    }
    fn server_url(&self) -> Option<String> {
        self.with(|s| (!s.signed_out).then(|| URL.to_owned()))
    }
    fn manage(&mut self, request: McpRequest) {
        self.with(|s| {
            s.requests.push(request.clone());
            let mut new_key = None;
            match request {
                McpRequest::Load => {}
                McpRequest::NewKey => {
                    new_key = Some(key("beef"));
                    s.hint = Some("beef".into());
                }
                McpRequest::Revoke => s.hint = None,
                McpRequest::Save(settings) => s.settings = settings,
            }
            let reply = match s.fails {
                Some(error) => Err(error()),
                None => Ok(McpReply {
                    new_key,
                    status: McpStatus {
                        enabled: s.hint.is_some(),
                        key_hint: s.hint.clone(),
                        settings: s.settings.clone(),
                    },
                    activity: s.activity.clone(),
                }),
            };
            if s.hold {
                s.held = Some(reply);
            } else {
                s.pending = Some(reply);
            }
        });
    }
    fn poll_manage(&mut self) -> Option<Result<McpReply, McpError>> {
        self.with(|s| s.pending.take())
    }
}

#[derive(Clone, Default)]
struct Keys(Arc<MemoryMcpKeys>);

impl McpKeyStore for Keys {
    fn load(&self) -> eninotes_sync::Result<Option<McpConnection>> {
        self.0.load()
    }
    fn save(&self, connection: &McpConnection) -> eninotes_sync::Result<()> {
        self.0.save(connection)
    }
    fn clear(&self) -> eninotes_sync::Result<()> {
        self.0.clear()
    }
}

/// Lets the answer that was held back arrive.
fn release(fake: &Fake) {
    fake.with(|s| {
        s.hold = false;
        s.pending = s.held.take();
    });
}

fn stored(keys: &Keys) -> Option<String> {
    keys.load().unwrap().map(|c| c.api_key)
}

fn open_on(test: TestStore, fake: &Fake, keys: &Keys) -> UiTest {
    let (service, keys) = (fake.clone(), keys.clone());
    let mut ui = start_with(test, move |app| {
        app.with_sync(Box::new(service))
            .with_mcp(Box::new(keys), PathBuf::from(SERVER_EXE))
    });
    ui.get_by_label(strings::MCP).click();
    ui.run();
    ui
}

fn open(fake: &Fake, keys: &Keys) -> UiTest {
    open_on(TestStore::new(), fake, keys)
}

fn click(ui: &mut UiTest, label: &str) {
    ui.get_by_label(label).click();
    ui.run();
}

/// Replaces what a field holds.
fn retype(ui: &mut UiTest, field: &str, text: &str) {
    ui.get_all_by_label(field).last().unwrap().focus();
    ui.run();
    ui.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::A);
    ui.run();
    ui.get_all_by_label(field).last().unwrap().type_text(text);
    ui.run();
}

/// What a click on `label` puts on the clipboard.
fn copied_by(ui: &mut UiTest, label: &str) -> String {
    ui.get_by_label(label).click();
    for _ in 0..4 {
        ui.step();
        for command in &ui.output().platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                return text.clone();
            }
        }
    }
    panic!("nothing was copied by {label}");
}

#[test]
fn enabling_shows_the_key_once_and_stores_it() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);

    click(&mut ui, strings::MCP_ENABLE);

    assert!(ui.query_by_label(&key("beef")).is_some());
    assert_eq!(
        keys.load().unwrap(),
        Some(McpConnection {
            server_url: URL.into(),
            api_key: key("beef"),
        })
    );
    assert_eq!(copied_by(&mut ui, strings::MCP_COPY_KEY), key("beef"));

    // Leaving the screen and coming back does not show it again.
    click(&mut ui, strings::TRASH);
    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("beef")).is_none());
    assert!(ui.query_by_label(&strings::mcp_enabled("beef")).is_some());
}

#[test]
fn disabling_asks_first_and_forgets_the_key() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);
    click(&mut ui, strings::MCP_ENABLE);

    click(&mut ui, strings::MCP_DISABLE);
    assert!(fake.with(|s| s.hint.is_some()));
    click(&mut ui, strings::CANCEL);
    assert!(stored(&keys).is_some());

    click(&mut ui, strings::MCP_DISABLE);
    click(&mut ui, strings::MCP_DISABLE_CONFIRM);

    assert!(fake.with(|s| s.hint.is_none()));
    assert_eq!(stored(&keys), None);
    assert!(ui.query_by_label(strings::MCP_OFF).is_some());
    assert!(ui.query_by_label(&key("beef")).is_none());
}

#[test]
fn an_existing_key_can_be_pasted() {
    let (fake, keys) = (Fake::enabled("cafe"), Keys::default());
    let mut ui = open(&fake, &keys);

    retype(&mut ui, strings::MCP_PASTE_FIELD, &key("beef"));
    click(&mut ui, strings::MCP_PASTE);
    // Not the key the server has now.
    assert_eq!(stored(&keys), None);
    assert!(ui.query_by_label(strings::MCP_WRONG_KEY).is_some());

    retype(&mut ui, strings::MCP_PASTE_FIELD, &key("cafe"));
    click(&mut ui, strings::MCP_PASTE);

    assert_eq!(stored(&keys), Some(key("cafe")));
    assert!(ui.query_by_label(strings::MCP_PASTE_FIELD).is_none());
}

#[test]
fn notebook_access_tools_default_and_limits_are_saved() {
    let test = TestStore::new();
    let work = test.store.create_notebook("Trabajo").unwrap().id;
    let fake = Fake::enabled("cafe");
    // A restriction on a notebook this PC does not have yet is kept.
    let elsewhere = NotebookAccess {
        notebook_id: Uuid::now_v7().to_string(),
        read: false,
        write: false,
    };
    fake.with(|s| s.settings.restrictions = vec![elsewhere.clone()]);
    let mut ui = open_on(test, &fake, &Keys::default());

    click(&mut ui, &strings::mcp_may_write("Trabajo"));
    click(&mut ui, strings::mcp_tool(McpTool::UpdateNote));
    click(&mut ui, strings::mcp_tool(McpTool::CreateNote));
    click(&mut ui, strings::MCP_DEFAULT_NOTEBOOK);
    ui.get_all_by_label("Trabajo").last().unwrap().click();
    ui.run();
    retype(&mut ui, strings::MCP_MAX_KB, "50");
    retype(&mut ui, strings::MCP_PER_MINUTE, "10");
    click(&mut ui, strings::MCP_SAVE);

    let saved = fake.with(|s| s.settings.clone());
    assert_eq!(
        saved.restrictions,
        [
            elsewhere,
            NotebookAccess {
                notebook_id: work.to_string(),
                read: true,
                write: false,
            }
        ]
    );
    assert!(saved.tools.contains(&McpTool::UpdateNote));
    assert!(!saved.tools.contains(&McpTool::CreateNote));
    assert_eq!(saved.default_notebook_id, Some(work.to_string()));
    assert_eq!(saved.max_note_bytes, 50 * 1024);
    assert_eq!(saved.writes_per_minute, 10);
}

#[test]
fn limits_out_of_range_are_not_sent() {
    let fake = Fake::enabled("cafe");
    let mut ui = open(&fake, &Keys::default());

    retype(&mut ui, strings::MCP_PER_MINUTE, "mil");
    click(&mut ui, strings::MCP_SAVE);

    assert!(ui.query_by_label(strings::MCP_BAD_LIMITS).is_some());
    assert!(fake.with(|s| s.requests.iter().all(|r| *r == McpRequest::Load)));
}

#[test]
fn copies_the_config_snippet() {
    let mut ui = open(&Fake::enabled("cafe"), &Keys::default());

    let desktop = copied_by(&mut ui, strings::MCP_COPY_DESKTOP);
    let code = copied_by(&mut ui, strings::MCP_COPY_CODE);

    assert!(
        desktop.contains(r#""command": "C:\\Program Files\\Eninotes\\eninotes-mcp.exe""#),
        "{desktop}"
    );
    assert!(desktop.contains("\"mcpServers\""));
    assert_eq!(
        code,
        format!("claude mcp add --scope user eninotes -- \"{SERVER_EXE}\"")
    );
    assert!(!desktop.contains("enk_") && !code.contains("enk_"));
}

#[test]
fn lists_the_activity() {
    let fake = Fake::enabled("cafe");
    fake.with(|s| {
        s.activity = vec![McpActivity {
            // 2026-12-05T10:00:00Z
            at: 1_796_464_800,
            tool: McpTool::AppendToNote,
            note_id: None,
            title: "Compra".into(),
        }];
    });
    let ui = open(&fake, &Keys::default());

    let line = "5 dic 2026, 10:00 · Añadir texto a una nota · Compra";
    assert!(ui.query_by_label(line).is_some());
    assert!(ui.query_by_label(strings::MCP_NO_ACTIVITY).is_none());
}

#[test]
fn explains_when_signed_out_or_offline() {
    let fake = Fake::default();
    fake.with(|s| s.signed_out = true);
    let ui = open(&fake, &Keys::default());

    assert!(ui.query_by_label(strings::MCP_SIGN_IN_FIRST).is_some());
    assert!(ui.query_by_label(strings::MCP_ENABLE).is_none());
    assert!(fake.with(|s| s.requests.is_empty()));
    drop(ui);

    let fake = Fake::default();
    fake.with(|s| s.fails = Some(|| McpError::Offline));
    let mut ui = open(&fake, &Keys::default());

    assert!(ui.query_by_label(strings::SIGN_IN_OFFLINE).is_some());
    assert!(ui.query_by_label(strings::MCP_ENABLE).is_none());
    fake.with(|s| s.fails = None);
    click(&mut ui, strings::MCP_RELOAD);
    assert!(ui.query_by_label(strings::MCP_ENABLE).is_some());
    assert!(ui.query_by_label(strings::SIGN_IN_OFFLINE).is_none());
}

#[test]
fn a_key_made_while_away_is_shown_once_on_return() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&mut ui, strings::MCP_ENABLE);
    click(&mut ui, strings::TRASH);
    release(&fake);
    ui.run();
    assert_eq!(stored(&keys), Some(key("beef")));

    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("beef")).is_some());

    click(&mut ui, strings::TRASH);
    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("beef")).is_none());
}

#[test]
fn signing_out_forgets_the_key_on_this_pc() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);
    click(&mut ui, strings::MCP_ENABLE);
    assert!(stored(&keys).is_some());

    click(&mut ui, strings::SIGN_OUT);

    assert_eq!(stored(&keys), None);
}

#[test]
fn an_answer_arriving_after_sign_out_is_ignored() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&mut ui, strings::MCP_ENABLE);
    click(&mut ui, strings::SIGN_OUT);
    fake.with(|s| s.signed_out = false);
    release(&fake);
    ui.run();

    assert_eq!(stored(&keys), None);
    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("beef")).is_none());
}

#[test]
fn an_unseen_key_is_dropped_on_sign_out() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&mut ui, strings::MCP_ENABLE);
    click(&mut ui, strings::TRASH);
    release(&fake);
    ui.run();
    click(&mut ui, strings::SIGN_OUT);
    fake.with(|s| s.signed_out = false);
    click(&mut ui, strings::MCP);

    assert!(ui.query_by_label(&key("beef")).is_none());
}
