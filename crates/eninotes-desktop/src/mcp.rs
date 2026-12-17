//! The state of the "Claude integration" screen and the actions on it
//! (SRS 8.3). The view is in `ui::mcp`.

use std::path::PathBuf;

use eninotes_core::note::MAX_BODY_BYTES;
use eninotes_proto::{McpActivity, McpSettings, McpStatus, NotebookAccess};
use eninotes_sync::{McpConnection, McpKeyStore};

use crate::{
    app::App,
    strings,
    sync::{McpError, McpReply, McpRequest},
};

const KEY_PREFIX: &str = "enk_";
const MAX_WRITES_PER_MINUTE: i64 = 600;

/// What the app needs to offer the integration.
pub(crate) struct Setup {
    /// Where `eninotes-mcp` looks for the key.
    keys: Box<dyn McpKeyStore>,
    pub server_binary: PathBuf,
    /// A request is on its way: another one would lose its answer, which may
    /// be the only sight of a new key.
    pub waiting: bool,
    /// A key that arrived while the screen was closed, kept until the screen
    /// shows it.
    unseen_key: Option<String>,
    /// The same for a key of the claude.ai connector.
    unseen_remote_key: Option<String>,
    parked: Option<Parked>,
}

/// The key put aside while signing in to another account or server: given back
/// if the attempt changes nothing.
struct Parked {
    /// The server and account before the attempt; `None` if unreadable.
    before: Option<(Option<String>, Option<String>)>,
    connection: Option<McpConnection>,
    unseen_key: Option<String>,
    unseen_remote_key: Option<String>,
}

/// The screen, while it is on show.
#[derive(Default)]
pub(crate) struct Screen {
    /// What the server said, once it has.
    pub view: Option<View>,
    /// A key just generated: shown until the screen is left after showing it.
    pub new_key: Option<String>,
    /// The same for the claude.ai connector. Never stored on this PC.
    pub new_remote_key: Option<String>,
    /// What is typed in the field for an existing key.
    pub pasted: String,
    pub error: Option<String>,
}

pub(crate) struct View {
    pub status: McpStatus,
    pub activity: Vec<McpActivity>,
    /// Whether this PC holds the current key.
    pub here: bool,
    pub draft: Draft,
}

/// The settings as they are being edited.
pub(crate) struct Draft {
    pub settings: McpSettings,
    pub max_kb: String,
    pub per_minute: String,
}

fn kilobytes(bytes: i64) -> String {
    (bytes / 1024).max(1).to_string()
}

impl Draft {
    fn new(settings: McpSettings) -> Self {
        Self {
            max_kb: kilobytes(settings.max_note_bytes),
            per_minute: settings.writes_per_minute.to_string(),
            settings,
        }
    }

    /// Whether the notebook can be read and written.
    pub fn access(&self, notebook: &str) -> (bool, bool) {
        let restriction = self
            .settings
            .restrictions
            .iter()
            .find(|a| a.notebook_id == notebook);
        restriction.map_or((true, true), |a| (a.read, a.write))
    }

    pub fn set_access(&mut self, notebook: &str, read: bool, write: bool) {
        let restrictions = &mut self.settings.restrictions;
        restrictions.retain(|a| a.notebook_id != notebook);
        // Full access is the absence of a restriction.
        if !(read && write) {
            restrictions.push(NotebookAccess {
                notebook_id: notebook.to_owned(),
                read,
                write,
            });
        }
    }

    /// The settings to save, or `None` if a limit is out of range.
    fn checked(&self) -> Option<McpSettings> {
        let mut settings = self.settings.clone();
        // Left as it was, a size that is not whole kilobytes stays.
        if self.max_kb != kilobytes(settings.max_note_bytes) {
            let kb: i64 = self.max_kb.trim().parse().ok()?;
            if !(1..=MAX_BODY_BYTES as i64 / 1024).contains(&kb) {
                return None;
            }
            settings.max_note_bytes = kb * 1024;
        }
        settings.writes_per_minute = self.per_minute.trim().parse().ok()?;
        (1..=MAX_WRITES_PER_MINUTE)
            .contains(&settings.writes_per_minute)
            .then_some(settings)
    }
}

/// The configuration for Claude Desktop (FR-MCP-06). It names the server only:
/// the key stays in the Credential Manager.
pub(crate) fn desktop_config(path: &str) -> String {
    let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "{{\n  \"mcpServers\": {{\n    \"eninotes\": {{\n      \"command\": \"{escaped}\"\n    }}\n  }}\n}}"
    )
}

/// The command that adds the server to Claude Code.
pub(crate) fn code_command(path: &str) -> String {
    format!("claude mcp add --scope user eninotes -- \"{path}\"")
}

/// Where the claude.ai connector points.
pub(crate) fn connector_url(server_url: &str) -> String {
    format!("{}/mcp", server_url.trim_end_matches('/'))
}

impl App {
    /// Offers the "Claude integration" screen. `keys` is where `server_binary`,
    /// the MCP server installed with the app, looks for its key.
    pub fn with_mcp(mut self, keys: Box<dyn McpKeyStore>, server_binary: PathBuf) -> Self {
        self.mcp_setup = Some(Setup {
            keys,
            server_binary,
            waiting: false,
            unseen_key: None,
            unseen_remote_key: None,
            parked: None,
        });
        self
    }

    pub(crate) fn show_mcp(&mut self) {
        self.query.clear();
        self.trash = None;
        let (new_key, new_remote_key) = self.mcp_setup.as_mut().map_or((None, None), |setup| {
            (setup.unseen_key.take(), setup.unseen_remote_key.take())
        });
        self.mcp = Some(Screen {
            new_key,
            new_remote_key,
            ..Screen::default()
        });
        self.mcp_request(McpRequest::Load);
    }

    /// Signing out ends the integration on this PC: the key leaves the
    /// Credential Manager, and an answer still on its way is ignored.
    pub(crate) fn forget_mcp(&mut self) {
        if let Some(setup) = &mut self.mcp_setup {
            setup.waiting = false;
            setup.unseen_key = None;
            setup.unseen_remote_key = None;
            setup.parked = None;
            if let Err(error) = setup.keys.clear() {
                tracing::error!("cannot forget the MCP key: {error}");
            }
        }
        if let Some(screen) = &mut self.mcp {
            *screen = Screen::default();
        }
    }

    /// The server and account this PC is signed in to, or `None` if they
    /// cannot be read.
    fn signed_in_as(&self) -> Option<(Option<String>, Option<String>)> {
        let read = || {
            Ok::<_, crate::store::Error>((
                self.store.sync_value("server_url")?,
                self.store.sync_value("account")?,
            ))
        };
        read()
            .map_err(|error| tracing::error!("cannot read the account: {error}"))
            .ok()
    }

    /// Signing in to another account or server ends the integration on this PC
    /// before the attempt starts, so that a key of the old account never
    /// survives the switch, even if the app closes meanwhile.
    pub(crate) fn set_mcp_aside_for(&mut self, server_url: &str, email: &str) {
        let free = self
            .mcp_setup
            .as_ref()
            .is_some_and(|setup| setup.parked.is_none());
        if !free {
            return;
        }
        let target = (
            Some(server_url.to_owned()),
            Some(email.trim().to_lowercase()),
        );
        let before = self.signed_in_as();
        if before.as_ref() == Some(&target) {
            return;
        }
        let Some(setup) = &mut self.mcp_setup else {
            return;
        };
        let connection = setup.keys.load().ok().flatten();
        let unseen_key = setup.unseen_key.take();
        let unseen_remote_key = setup.unseen_remote_key.take();
        self.forget_mcp();
        if let Some(setup) = &mut self.mcp_setup {
            setup.parked = Some(Parked {
                before,
                connection,
                unseen_key,
                unseen_remote_key,
            });
        }
    }

    /// Once the sign-in is over, gives the key back if the account and server
    /// are still the ones it belongs to.
    pub(crate) fn settle_mcp_after_sign_in(&mut self) {
        let Some(parked) = self
            .mcp_setup
            .as_mut()
            .and_then(|setup| setup.parked.take())
        else {
            return;
        };
        let now = self.signed_in_as();
        if parked.before.is_none() || now != parked.before {
            self.forget_mcp();
            return;
        }
        let Some(setup) = &mut self.mcp_setup else {
            return;
        };
        if setup.unseen_key.is_none() {
            setup.unseen_key = parked.unseen_key;
        }
        if setup.unseen_remote_key.is_none() {
            setup.unseen_remote_key = parked.unseen_remote_key;
        }
        if let Some(connection) = parked.connection
            && matches!(setup.keys.load(), Ok(None))
            && let Err(error) = setup.keys.save(&connection)
        {
            tracing::error!("cannot keep the MCP key: {error}");
        }
    }

    pub(crate) fn mcp_request(&mut self, request: McpRequest) {
        let (Some(setup), Some(sync)) = (self.mcp_setup.as_mut(), self.sync.as_mut()) else {
            return;
        };
        if setup.waiting || !sync.is_signed_in() {
            return;
        }
        if let Some(screen) = &mut self.mcp {
            screen.error = None;
        }
        setup.waiting = true;
        sync.manage(request);
    }

    /// Deals with the answer, whether the screen is still open or not.
    pub(crate) fn poll_mcp(&mut self) {
        let waiting = self.mcp_setup.as_ref().is_some_and(|setup| setup.waiting);
        if !waiting {
            return;
        }
        let Some(result) = self.sync.as_mut().and_then(|sync| sync.poll_manage()) else {
            return;
        };
        if let Some(setup) = &mut self.mcp_setup {
            setup.waiting = false;
        }
        self.changed();
        match result {
            Ok(reply) => self.mcp_answered(reply),
            Err(error) => {
                if let Some(screen) = &mut self.mcp {
                    screen.error = Some(match error {
                        McpError::SignedOut => strings::MCP_SIGN_IN_FIRST.to_owned(),
                        McpError::Offline => strings::SIGN_IN_OFFLINE.to_owned(),
                        McpError::Failed(failure) => strings::mcp_failed(failure),
                    });
                }
            }
        }
    }

    fn mcp_answered(&mut self, reply: McpReply) {
        let McpReply {
            new_key,
            new_remote_key,
            status,
            activity,
        } = reply;
        let server_url = self.sync.as_ref().and_then(|sync| sync.server_url());
        let Some(setup) = &self.mcp_setup else {
            return;
        };
        let saved = match (&new_key, server_url) {
            (Some(api_key), Some(server_url)) => setup.keys.save(&McpConnection {
                server_url,
                api_key: api_key.clone(),
            }),
            // A key that no longer opens anything is not kept.
            _ if !status.enabled => setup.keys.clear(),
            _ => Ok(()),
        };
        let here = self.holds_current_key(&status);
        let Some(screen) = &mut self.mcp else {
            if let Some(setup) = &mut self.mcp_setup {
                if !status.enabled {
                    setup.unseen_key = None;
                }
                // The only sight of the key: kept until the screen shows it.
                if new_key.is_some() {
                    setup.unseen_key = new_key;
                }
                if status.remote_key_hint.is_none() {
                    setup.unseen_remote_key = None;
                }
                if new_remote_key.is_some() {
                    setup.unseen_remote_key = new_remote_key;
                }
            }
            return;
        };
        if !status.enabled {
            screen.new_key = None;
        }
        if new_key.is_some() {
            screen.new_key = new_key;
        }
        if status.remote_key_hint.is_none() {
            screen.new_remote_key = None;
        }
        if new_remote_key.is_some() {
            screen.new_remote_key = new_remote_key;
        }
        screen.error = saved.err().map(|error| {
            tracing::error!("cannot keep the MCP key: {error}");
            strings::mcp_failed(error.failure())
        });
        screen.view = Some(View {
            draft: Draft::new(status.settings.clone()),
            status,
            activity,
            here,
        });
    }

    fn holds_current_key(&self, status: &McpStatus) -> bool {
        let Some(setup) = &self.mcp_setup else {
            return false;
        };
        match (setup.keys.load(), &status.key_hint) {
            (Ok(Some(connection)), Some(hint)) => connection.api_key.ends_with(hint),
            _ => false,
        }
    }

    /// Keeps on this PC a key generated on another one.
    pub(crate) fn paste_mcp_key(&mut self) {
        let server_url = self.sync.as_ref().and_then(|sync| sync.server_url());
        let (Some(setup), Some(screen), Some(server_url)) =
            (&self.mcp_setup, self.mcp.as_mut(), server_url)
        else {
            return;
        };
        let Some(view) = screen.view.as_mut() else {
            return;
        };
        let api_key = screen.pasted.trim().to_owned();
        let current = view
            .status
            .key_hint
            .as_deref()
            .is_some_and(|hint| api_key.starts_with(KEY_PREFIX) && api_key.ends_with(hint));
        if !current {
            screen.error = Some(strings::MCP_WRONG_KEY.to_owned());
            return;
        }
        match setup.keys.save(&McpConnection {
            server_url,
            api_key,
        }) {
            Ok(()) => {
                view.here = true;
                screen.pasted.clear();
                screen.error = None;
            }
            Err(error) => {
                tracing::error!("cannot keep the MCP key: {error}");
                screen.error = Some(strings::mcp_failed(error.failure()));
            }
        }
    }

    pub(crate) fn save_mcp_settings(&mut self) {
        let Some(screen) = &mut self.mcp else {
            return;
        };
        let Some(view) = &screen.view else {
            return;
        };
        match view.draft.checked() {
            Some(settings) => self.mcp_request(McpRequest::Save(settings)),
            None => screen.error = Some(strings::MCP_BAD_LIMITS.to_owned()),
        }
    }
}
