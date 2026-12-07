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
    remote_hint: Option<String>,
    settings: McpSettings,
    activity: Vec<McpActivity>,
    requests: Vec<McpRequest>,
    pending: Option<Result<McpReply, McpError>>,
    /// While set, answers wait in `held` until released.
    hold: bool,
    held: Option<Result<McpReply, McpError>>,
    /// The session ran out: the status bar offers to sign in again.
    expired: bool,
    /// While set, a sign-in does not finish.
    sign_in_hold: bool,
    sign_in_error: Option<fn() -> SignInError>,
    sign_in_outcome: Option<Result<(), SignInError>>,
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
        if self.with(|s| s.expired) {
            Status::SignedOut
        } else {
            Status::Synced
        }
    }
    fn is_signed_in(&self) -> bool {
        self.with(|s| !s.signed_out)
    }
    fn sync_now(&self) {}
    fn local_change(&self) {}
    fn sign_in(&mut self, _request: &SignIn) {
        self.with(|s| {
            s.sign_in_outcome = Some(match s.sign_in_error {
                Some(error) => Err(error()),
                None => Ok(()),
            });
        });
    }
    fn poll_sign_in(&mut self) -> Option<Result<(), SignInError>> {
        self.with(|s| {
            if s.sign_in_hold {
                return None;
            }
            let outcome = s.sign_in_outcome.take();
            if matches!(outcome, Some(Ok(()))) {
                s.expired = false;
            }
            outcome
        })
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
            let (mut new_key, mut new_remote_key) = (None, None);
            match request {
                McpRequest::Load => {}
                McpRequest::NewKey => {
                    new_key = Some(key("beef"));
                    s.hint = Some("beef".into());
                }
                McpRequest::Revoke => s.hint = None,
                McpRequest::NewRemoteKey => {
                    new_remote_key = Some(key("f00d"));
                    s.remote_hint = Some("f00d".into());
                }
                McpRequest::RevokeRemoteKey => s.remote_hint = None,
                McpRequest::Save(settings) => s.settings = settings,
            }
            let reply = match s.fails {
                Some(error) => Err(error()),
                None => Ok(McpReply {
                    new_key,
                    new_remote_key,
                    status: McpStatus {
                        enabled: s.hint.is_some(),
                        key_hint: s.hint.clone(),
                        remote_key_hint: s.remote_hint.clone(),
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
        s.activity = vec![
            McpActivity {
                // 2026-12-05T10:00:00Z
                at: 1_796_464_800,
                tool: McpTool::AppendToNote,
                note_id: None,
                title: "Compra".into(),
                remote: false,
            },
            McpActivity {
                at: 1_796_464_800,
                tool: McpTool::CreateNote,
                note_id: None,
                title: "Informe".into(),
                remote: true,
            },
        ];
    });
    let ui = open(&fake, &Keys::default());

    let line = "5 dic 2026, 10:00 · Tus equipos · Añadir texto a una nota · Compra";
    assert!(ui.query_by_label(line).is_some());
    let remote = "5 dic 2026, 10:00 · claude.ai · Crear notas · Informe";
    assert!(ui.query_by_label(remote).is_some());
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

const EMAIL: &str = "yo@example.com";

/// The screen of a PC signed in as `EMAIL` on `URL`.
fn open_signed_in(fake: &Fake, keys: &Keys) -> UiTest {
    let test = TestStore::new();
    test.store.begin_session(URL, EMAIL, "device-a").unwrap();
    open_on(test, fake, keys)
}

/// The session runs out, and the next sign-in waits to be released.
fn expire(ui: &mut UiTest, fake: &Fake) {
    fake.with(|s| {
        s.expired = true;
        s.sign_in_hold = true;
    });
    ui.run();
}

/// The text box under a label: the label itself is shown above it.
fn type_into(ui: &mut UiTest, field: &str, text: &str) {
    ui.get_all_by_label(field).last().unwrap().focus();
    ui.run();
    ui.get_all_by_label(field).last().unwrap().type_text(text);
    ui.run();
}

fn sign_in_as(ui: &mut UiTest, url: &str, email: &str) {
    click(ui, strings::SIGN_IN);
    type_into(ui, strings::SERVER_URL, url);
    type_into(ui, strings::EMAIL, email);
    type_into(ui, strings::PASSWORD, "secreto");
    type_into(ui, strings::DEVICE_NAME, "Portátil");
    click(ui, strings::SIGN_IN_BUTTON);
}

/// What the sign-in thread records before it answers.
fn commit_sign_in(ui: &UiTest, url: &str, email: &str) {
    ui.state()
        .store()
        .begin_session(url, email, "device-b")
        .unwrap();
}

fn finish_sign_in(ui: &mut UiTest, fake: &Fake) {
    fake.with(|s| s.sign_in_hold = false);
    ui.run();
}

#[test]
fn signing_in_to_another_account_or_server_forgets_the_key() {
    for (url, email) in [
        (URL, "otra@example.com"),
        ("https://otro.example.com", EMAIL),
    ] {
        let (fake, keys) = (Fake::default(), Keys::default());
        let mut ui = open_signed_in(&fake, &keys);
        click(&mut ui, strings::MCP_ENABLE);
        expire(&mut ui, &fake);

        sign_in_as(&mut ui, url, email);
        // Already gone while the attempt is running.
        assert_eq!(stored(&keys), None, "{url} {email}");
        commit_sign_in(&ui, url, email);
        finish_sign_in(&mut ui, &fake);

        assert_eq!(stored(&keys), None, "{url} {email}");
        click(&mut ui, strings::MCP);
        assert!(ui.query_by_label(&key("beef")).is_none());
    }
}

#[test]
fn signing_in_again_to_the_same_account_keeps_the_key() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open_signed_in(&fake, &keys);
    click(&mut ui, strings::MCP_ENABLE);
    expire(&mut ui, &fake);

    sign_in_as(&mut ui, "https://notas.example.com/", " YO@example.com ");
    assert_eq!(stored(&keys), Some(key("beef")));
    commit_sign_in(&ui, URL, "YO@example.com");
    finish_sign_in(&mut ui, &fake);

    assert_eq!(stored(&keys), Some(key("beef")));
}

#[test]
fn a_failed_sign_in_to_another_account_gives_the_key_back() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open_signed_in(&fake, &keys);
    click(&mut ui, strings::MCP_ENABLE);
    expire(&mut ui, &fake);
    fake.with(|s| s.sign_in_error = Some(|| SignInError::Rejected));

    sign_in_as(&mut ui, URL, "otra@example.com");
    assert_eq!(stored(&keys), None);
    finish_sign_in(&mut ui, &fake);

    assert_eq!(stored(&keys), Some(key("beef")));
}

#[test]
fn an_unseen_key_of_the_old_account_is_dropped_on_switch() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open_signed_in(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&mut ui, strings::MCP_ENABLE);
    click(&mut ui, strings::TRASH);
    release(&fake);
    ui.run();
    expire(&mut ui, &fake);
    sign_in_as(&mut ui, URL, "otra@example.com");
    commit_sign_in(&ui, URL, "otra@example.com");
    finish_sign_in(&mut ui, &fake);
    click(&mut ui, strings::MCP);

    assert!(ui.query_by_label(&key("beef")).is_none());
}

#[test]
fn the_remote_key_is_shown_once_and_never_stored_on_this_pc() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);
    assert!(ui.query_by_label(strings::MCP_REMOTE_OFF).is_some());

    click(&mut ui, strings::MCP_REMOTE_ENABLE);

    assert!(ui.query_by_label(&key("f00d")).is_some());
    assert!(
        ui.query_by_label(&strings::mcp_remote_enabled("f00d"))
            .is_some()
    );
    assert!(
        ui.query_by_label("claude.ai puede acceder con la clave que termina en «f00d»")
            .is_some()
    );
    assert_eq!(stored(&keys), None);
    // The local integration is untouched.
    assert!(ui.query_by_label(strings::MCP_OFF).is_some());

    click(&mut ui, strings::TRASH);
    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("f00d")).is_none());
}

#[test]
fn revoking_the_remote_key_asks_first_and_keeps_the_local_one() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);
    click(&mut ui, strings::MCP_ENABLE);
    click(&mut ui, strings::MCP_REMOTE_ENABLE);

    click(&mut ui, strings::MCP_REMOTE_REVOKE);
    click(&mut ui, strings::CANCEL);
    assert!(fake.with(|s| s.remote_hint.is_some()));

    click(&mut ui, strings::MCP_REMOTE_REVOKE);
    click(&mut ui, strings::MCP_REMOTE_REVOKE_CONFIRM);

    assert!(fake.with(|s| s.remote_hint.is_none() && s.hint.is_some()));
    assert_eq!(stored(&keys), Some(key("beef")));
    assert!(ui.query_by_label(&key("f00d")).is_none());
    assert!(ui.query_by_label(strings::MCP_REMOTE_OFF).is_some());
}

#[test]
fn copies_the_connector_url_and_key() {
    let mut ui = open(&Fake::default(), &Keys::default());
    click(&mut ui, strings::MCP_REMOTE_ENABLE);

    let url = copied_by(&mut ui, strings::MCP_COPY_REMOTE_URL);
    let secret = copied_by(&mut ui, strings::MCP_COPY_REMOTE_KEY);

    assert_eq!(url, format!("{URL}/mcp"));
    assert_eq!(secret, key("f00d"));
}

#[test]
fn a_remote_key_made_while_away_is_shown_on_return() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&mut ui, strings::MCP_REMOTE_ENABLE);
    click(&mut ui, strings::TRASH);
    release(&fake);
    ui.run();

    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("f00d")).is_some());

    click(&mut ui, strings::TRASH);
    click(&mut ui, strings::MCP);
    assert!(ui.query_by_label(&key("f00d")).is_none());
}

#[test]
fn signing_out_drops_an_unseen_remote_key() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let mut ui = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&mut ui, strings::MCP_REMOTE_ENABLE);
    click(&mut ui, strings::TRASH);
    release(&fake);
    ui.run();
    click(&mut ui, strings::SIGN_OUT);
    fake.with(|s| s.signed_out = false);
    click(&mut ui, strings::MCP);

    assert!(ui.query_by_label(&key("f00d")).is_none());
}
