//! The "Claude integration" screen in the Slint window.

mod common;

use std::path::PathBuf;

use common::{
    TestStore,
    mcp_fake::{Fake, Keys, URL, key, release, stored},
    shell::{activate, pasted, retype, select, shell_with, shown, type_into},
};
use eninotes_desktop::{
    slint_ui::SlintApp,
    strings,
    sync::{McpError, McpRequest, SignInError},
};
use eninotes_proto::{McpActivity, McpTool, NotebookAccess};
use eninotes_sync::{McpConnection, McpKeyStore};
use slint::ComponentHandle;
use uuid::Uuid;

const SERVER_EXE: &str = r"C:\Program Files\Eninotes\eninotes-mcp.exe";

/// A window with the integration offered and a note open.
fn window_on(test: TestStore, fake: &Fake, keys: &Keys) -> (SlintApp, tempfile::TempDir) {
    let (service, keys) = (fake.clone(), keys.clone());
    test.note(test.inbox(), "Abierta", "");
    let (shell, dir) = shell_with(test, move |app| {
        app.with_sync(Box::new(service))
            .with_mcp(Box::new(keys), PathBuf::from(SERVER_EXE))
    });
    // The screen is long, and only what is in sight can be found.
    shell
        .window()
        .window()
        .set_size(slint::LogicalSize::new(1400., 2400.));
    select(&shell, "Abierta");
    (shell, dir)
}

/// The same, on the integration screen with the server's answer in.
fn open(fake: &Fake, keys: &Keys) -> (SlintApp, tempfile::TempDir) {
    let (shell, dir) = window_on(TestStore::new(), fake, keys);
    activate(&shell, strings::MCP);
    shell.tick();
    (shell, dir)
}

/// Presses a button and takes in what the server answers.
fn click(shell: &SlintApp, label: &str) {
    activate(shell, label);
    shell.tick();
}

#[test]
fn an_app_without_mcp_does_not_offer_it() {
    let (shell, _dir) = shell_with(TestStore::new(), |app| app);
    assert!(!shown(&shell, strings::MCP));
}

#[test]
fn the_sidebar_offers_mcp_when_set_up() {
    let (shell, _dir) = window_on(TestStore::new(), &Fake::default(), &Keys::default());
    assert!(shown(&shell, strings::MCP));
}

#[test]
fn enabling_shows_the_key_once_and_stores_it() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);
    assert!(shown(&shell, strings::MCP_OFF));

    click(&shell, strings::MCP_ENABLE);

    assert!(shown(&shell, &key("beef")));
    assert_eq!(
        keys.load().unwrap(),
        Some(McpConnection {
            server_url: URL.into(),
            api_key: key("beef"),
        })
    );
    click(&shell, strings::MCP_COPY_KEY);
    assert_eq!(pasted(&shell), key("beef"));

    // Leaving the screen and coming back does not show it again.
    click(&shell, strings::TRASH);
    click(&shell, strings::MCP);
    assert!(!shown(&shell, &key("beef")));
    assert!(shown(&shell, &strings::mcp_enabled("beef")));
}

#[test]
fn disabling_asks_first_and_forgets_the_key() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);
    click(&shell, strings::MCP_ENABLE);

    click(&shell, strings::MCP_DISABLE);
    assert!(fake.with(|s| s.hint.is_some()));
    click(&shell, strings::CANCEL);
    assert!(stored(&keys).is_some());

    click(&shell, strings::MCP_DISABLE);
    click(&shell, strings::MCP_DISABLE_CONFIRM);

    assert!(fake.with(|s| s.hint.is_none()));
    assert_eq!(stored(&keys), None);
    assert!(shown(&shell, strings::MCP_OFF));
    assert!(!shown(&shell, &key("beef")));
}

#[test]
fn an_existing_key_can_be_pasted() {
    let (fake, keys) = (Fake::enabled("cafe"), Keys::default());
    let (shell, _dir) = open(&fake, &keys);

    retype(&shell, strings::MCP_PASTE_FIELD, &key("beef"));
    click(&shell, strings::MCP_PASTE);
    // Not the key the server has now.
    assert_eq!(stored(&keys), None);
    assert!(shown(&shell, strings::MCP_WRONG_KEY));

    retype(&shell, strings::MCP_PASTE_FIELD, &key("cafe"));
    click(&shell, strings::MCP_PASTE);

    assert_eq!(stored(&keys), Some(key("cafe")));
    assert!(!shown(&shell, strings::MCP_PASTE_FIELD));
}

#[test]
fn access_tools_default_and_limits_are_saved() {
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
    let (shell, _dir) = window_on(test, &fake, &Keys::default());
    click(&shell, strings::MCP);

    click(&shell, &strings::mcp_may_write("Trabajo"));
    click(&shell, strings::mcp_tool(McpTool::UpdateNote));
    click(&shell, strings::mcp_tool(McpTool::CreateNote));
    click(&shell, &default_label("Trabajo"));
    retype(&shell, strings::MCP_MAX_KB, "50");
    retype(&shell, strings::MCP_PER_MINUTE, "10");
    click(&shell, strings::MCP_SAVE);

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

fn default_label(notebook: &str) -> String {
    format!("{}: {notebook}", strings::MCP_DEFAULT_NOTEBOOK)
}

#[test]
fn limits_out_of_range_are_not_sent() {
    let fake = Fake::enabled("cafe");
    let (shell, _dir) = open(&fake, &Keys::default());

    retype(&shell, strings::MCP_PER_MINUTE, "mil");
    click(&shell, strings::MCP_SAVE);

    assert!(shown(&shell, strings::MCP_BAD_LIMITS));
    assert!(fake.with(|s| s.requests.iter().all(|r| *r == McpRequest::Load)));
}

#[test]
fn lists_the_activity() {
    let fake = Fake::enabled("cafe");
    let entry = |tool, title: &str, remote| McpActivity {
        // 2026-12-05T10:00:00Z
        at: 1_796_464_800,
        tool,
        note_id: None,
        title: title.into(),
        remote,
    };
    fake.with(|s| {
        s.activity = vec![
            entry(McpTool::AppendToNote, "Compra", false),
            entry(McpTool::CreateNote, "Informe", true),
        ];
    });
    let (shell, _dir) = open(&fake, &Keys::default());

    let line = "5 dic 2026, 10:00 · Tus equipos · Añadir texto a una nota · Compra";
    assert!(shown(&shell, line));
    let remote = "5 dic 2026, 10:00 · claude.ai · Crear notas · Informe";
    assert!(shown(&shell, remote));
    assert!(!shown(&shell, strings::MCP_NO_ACTIVITY));
}

#[test]
fn explains_when_signed_out() {
    let fake = Fake::default();
    fake.with(|s| s.signed_out = true);
    let (shell, _dir) = open(&fake, &Keys::default());

    assert!(shown(&shell, strings::MCP_SIGN_IN_FIRST));
    assert!(!shown(&shell, strings::MCP_ENABLE));
    assert!(fake.with(|s| s.requests.is_empty()));
}

#[test]
fn explains_when_offline_and_reloads() {
    let fake = Fake::default();
    fake.with(|s| s.fails = Some(|| McpError::Offline));
    let (shell, _dir) = open(&fake, &Keys::default());

    assert!(shown(&shell, strings::SIGN_IN_OFFLINE));
    assert!(!shown(&shell, strings::MCP_ENABLE));
    fake.with(|s| s.fails = None);
    click(&shell, strings::MCP_RELOAD);
    assert!(shown(&shell, strings::MCP_ENABLE));
    assert!(!shown(&shell, strings::SIGN_IN_OFFLINE));
}

#[test]
fn copies_the_config_snippet() {
    let (shell, _dir) = open(&Fake::enabled("cafe"), &Keys::default());

    click(&shell, strings::MCP_COPY_DESKTOP);
    let desktop = pasted(&shell);
    click(&shell, strings::MCP_COPY_CODE);
    let code = pasted(&shell);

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
fn the_remote_key_is_shown_once_and_never_stored_here() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);
    assert!(shown(&shell, strings::MCP_REMOTE_OFF));

    click(&shell, strings::MCP_REMOTE_ENABLE);

    assert!(shown(&shell, &key("f00d")));
    assert!(shown(&shell, &strings::mcp_remote_enabled("f00d")));
    assert_eq!(stored(&keys), None);

    click(&shell, strings::TRASH);
    click(&shell, strings::MCP);
    assert!(!shown(&shell, &key("f00d")));
}

#[test]
fn revoking_the_remote_key_asks_first() {
    let fake = Fake::default();
    let (shell, _dir) = open(&fake, &Keys::default());
    click(&shell, strings::MCP_REMOTE_ENABLE);

    click(&shell, strings::MCP_REMOTE_REVOKE);
    click(&shell, strings::CANCEL);
    assert!(fake.with(|s| s.remote_hint.is_some()));

    click(&shell, strings::MCP_REMOTE_REVOKE);
    click(&shell, strings::MCP_REMOTE_REVOKE_CONFIRM);
    assert!(fake.with(|s| s.remote_hint.is_none()));
    assert!(shown(&shell, strings::MCP_REMOTE_OFF));
}

#[test]
fn copies_the_connector_url_and_key() {
    let (shell, _dir) = open(&Fake::default(), &Keys::default());
    click(&shell, strings::MCP_REMOTE_ENABLE);

    click(&shell, strings::MCP_COPY_REMOTE_URL);
    assert_eq!(pasted(&shell), format!("{URL}/mcp"));
    click(&shell, strings::MCP_COPY_REMOTE_KEY);
    assert_eq!(pasted(&shell), key("f00d"));
}

#[test]
fn a_key_made_while_away_is_shown_once_on_return() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&shell, strings::MCP_ENABLE);
    click(&shell, strings::TRASH);
    release(&fake);
    shell.tick();
    assert_eq!(stored(&keys), Some(key("beef")));

    click(&shell, strings::MCP);
    assert!(shown(&shell, &key("beef")));

    click(&shell, strings::TRASH);
    click(&shell, strings::MCP);
    assert!(!shown(&shell, &key("beef")));
}

#[test]
fn signing_out_forgets_the_key_on_this_pc() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);
    click(&shell, strings::MCP_ENABLE);
    assert!(stored(&keys).is_some());

    click(&shell, strings::SIGN_OUT);

    assert_eq!(stored(&keys), None);
}

#[test]
fn an_answer_arriving_after_sign_out_is_ignored() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&shell, strings::MCP_ENABLE);
    click(&shell, strings::SIGN_OUT);
    fake.with(|s| s.signed_out = false);
    release(&fake);
    shell.tick();

    assert_eq!(stored(&keys), None);
    click(&shell, strings::MCP);
    assert!(!shown(&shell, &key("beef")));
}

#[test]
fn an_unseen_key_is_dropped_on_sign_out() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&shell, strings::MCP_ENABLE);
    click(&shell, strings::TRASH);
    release(&fake);
    shell.tick();
    click(&shell, strings::SIGN_OUT);
    fake.with(|s| s.signed_out = false);
    click(&shell, strings::MCP);

    assert!(!shown(&shell, &key("beef")));
}

const EMAIL: &str = "yo@example.com";

/// The screen of a PC signed in as `EMAIL` on `URL`.
fn open_signed_in(fake: &Fake, keys: &Keys) -> (SlintApp, tempfile::TempDir) {
    let test = TestStore::new();
    test.store.begin_session(URL, EMAIL, "device-a").unwrap();
    let (shell, dir) = window_on(test, fake, keys);
    activate(&shell, strings::MCP);
    shell.tick();
    (shell, dir)
}

/// The session runs out, and the next sign-in waits to be released.
fn expire(shell: &SlintApp, fake: &Fake) {
    fake.with(|s| {
        s.expired = true;
        s.sign_in_hold = true;
    });
    shell.tick();
}

fn sign_in_as(shell: &SlintApp, url: &str, email: &str) {
    click(shell, strings::SIGN_IN);
    type_into(shell, strings::SERVER_URL, url);
    type_into(shell, strings::EMAIL, email);
    type_into(shell, strings::PASSWORD, "secreto");
    type_into(shell, strings::DEVICE_NAME, "Portátil");
    click(shell, strings::SIGN_IN_BUTTON);
}

/// What the sign-in thread records before it answers.
fn commit_sign_in(shell: &SlintApp, url: &str, email: &str) {
    let (url, email) = (url.to_owned(), email.to_owned());
    shell.change(move |app| {
        app.store().begin_session(&url, &email, "device-b").unwrap();
    });
}

fn finish_sign_in(shell: &SlintApp, fake: &Fake) {
    fake.with(|s| s.sign_in_hold = false);
    shell.tick();
}

/// One window per test: the testing backend starts once per thread.
fn signing_in_as_forgets_the_key(url: &str, email: &str) {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open_signed_in(&fake, &keys);
    click(&shell, strings::MCP_ENABLE);
    expire(&shell, &fake);

    sign_in_as(&shell, url, email);
    // Already gone while the attempt is running.
    assert_eq!(stored(&keys), None);
    commit_sign_in(&shell, url, email);
    finish_sign_in(&shell, &fake);

    assert_eq!(stored(&keys), None);
    click(&shell, strings::MCP);
    assert!(!shown(&shell, &key("beef")));
}

#[test]
fn signing_in_to_another_account_forgets_the_key() {
    signing_in_as_forgets_the_key(URL, "otra@example.com");
}

#[test]
fn signing_in_to_another_server_forgets_the_key() {
    signing_in_as_forgets_the_key("https://otro.example.com", EMAIL);
}

#[test]
fn signing_in_again_to_the_same_account_keeps_the_key() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open_signed_in(&fake, &keys);
    click(&shell, strings::MCP_ENABLE);
    expire(&shell, &fake);

    sign_in_as(&shell, "https://notas.example.com/", " YO@example.com ");
    assert_eq!(stored(&keys), Some(key("beef")));
    commit_sign_in(&shell, URL, "YO@example.com");
    finish_sign_in(&shell, &fake);

    assert_eq!(stored(&keys), Some(key("beef")));
}

#[test]
fn a_failed_sign_in_to_another_account_gives_the_key_back() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open_signed_in(&fake, &keys);
    click(&shell, strings::MCP_ENABLE);
    expire(&shell, &fake);
    fake.with(|s| s.sign_in_error = Some(|| SignInError::Rejected));

    sign_in_as(&shell, URL, "otra@example.com");
    assert_eq!(stored(&keys), None);
    finish_sign_in(&shell, &fake);

    assert_eq!(stored(&keys), Some(key("beef")));
}

#[test]
fn an_unseen_key_of_the_old_account_is_dropped_on_switch() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open_signed_in(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&shell, strings::MCP_ENABLE);
    click(&shell, strings::TRASH);
    release(&fake);
    shell.tick();
    expire(&shell, &fake);
    sign_in_as(&shell, URL, "otra@example.com");
    commit_sign_in(&shell, URL, "otra@example.com");
    finish_sign_in(&shell, &fake);
    click(&shell, strings::MCP);

    assert!(!shown(&shell, &key("beef")));
}

#[test]
fn revoking_the_remote_key_keeps_the_local_one() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);
    click(&shell, strings::MCP_ENABLE);
    click(&shell, strings::MCP_REMOTE_ENABLE);

    click(&shell, strings::MCP_REMOTE_REVOKE);
    click(&shell, strings::MCP_REMOTE_REVOKE_CONFIRM);

    assert!(fake.with(|s| s.remote_hint.is_none() && s.hint.is_some()));
    assert_eq!(stored(&keys), Some(key("beef")));
    assert!(!shown(&shell, &key("f00d")));
}

#[test]
fn the_remote_key_leaves_the_local_integration_alone() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);

    click(&shell, strings::MCP_REMOTE_ENABLE);

    assert!(shown(
        &shell,
        "claude.ai puede acceder con la clave que termina en «f00d»"
    ));
    assert!(shown(&shell, strings::MCP_OFF));
}

#[test]
fn a_remote_key_made_while_away_is_shown_on_return() {
    let (fake, keys) = (Fake::default(), Keys::default());
    let (shell, _dir) = open(&fake, &keys);

    fake.with(|s| s.hold = true);
    click(&shell, strings::MCP_REMOTE_ENABLE);
    click(&shell, strings::TRASH);
    release(&fake);
    shell.tick();

    click(&shell, strings::MCP);
    assert!(shown(&shell, &key("f00d")));

    click(&shell, strings::TRASH);
    click(&shell, strings::MCP);
    assert!(!shown(&shell, &key("f00d")));
}
