//! A throwaway MySQL database per test.
//!
//! The connection string comes from Vault, as in production. `test-vault.json`
//! (not committed) says where, and `VAULT_TOKEN` opens it.

// Each test binary uses its own part of these helpers.
#![allow(dead_code)]

use std::{path::Path, str::FromStr, thread};

use eninotes_proto::TokenResponse;
use eninotes_server::{AppState, bootstrap, config::AccountSecret, db, vault};
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, Connection, MySqlConnection, MySqlPool,
    mysql::{MySqlConnectOptions, MySqlPoolOptions},
};
use uuid::Uuid;

pub const EMAIL: &str = "owner@example.com";
pub const PASSWORD: &str = "account password";
pub const JWT_SECRET: &str = "0123456789abcdef0123456789abcdef";

/// The server on a local port, with the account already created.
pub struct TestApp {
    pub db: TestDb,
    pub client: reqwest::Client,
    address: String,
}

impl TestApp {
    pub async fn start() -> Self {
        let (app, router, listener) = Self::prepare().await;
        tokio::spawn(async move { eninotes_server::serve(listener, router).await });
        app
    }

    /// Like `start`, but the server stops, after finishing the requests it is
    /// handling, when the returned sender is used.
    pub async fn start_stoppable() -> (
        Self,
        tokio::sync::oneshot::Sender<()>,
        tokio::task::JoinHandle<std::io::Result<()>>,
    ) {
        let (app, router, listener) = Self::prepare().await;
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            eninotes_server::serve_until(listener, router, async {
                stopped.await.ok();
            })
            .await
        });
        (app, stop, server)
    }

    async fn prepare() -> (Self, axum::Router, tokio::net::TcpListener) {
        let test_db = TestDb::empty().await;
        db::migrate(&test_db.pool).await.expect("migrate");
        let account = AccountSecret {
            email: EMAIL.to_owned(),
            password: PASSWORD.to_owned(),
        };
        bootstrap::ensure_account(&test_db.pool, Some(&account))
            .await
            .expect("create the account");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind a port");
        let listening = listener.local_addr().expect("address");
        let state = AppState::new(test_db.pool.clone(), JWT_SECRET).with_remote_mcp(listening);
        let router = eninotes_server::app(state);
        let address = format!("http://{listening}");
        let app = Self {
            db: test_db,
            client: reqwest::Client::new(),
            address,
        };
        (app, router, listener)
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.address)
    }

    pub async fn post(&self, path: &str, body: &Value) -> reqwest::Response {
        self.client
            .post(self.url(path))
            .json(body)
            .send()
            .await
            .expect("request")
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> reqwest::Response {
        let mut request = self.client.get(self.url(path));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request.send().await.expect("request")
    }

    pub async fn delete(&self, path: &str, token: &str) -> reqwest::Response {
        self.client
            .delete(self.url(path))
            .bearer_auth(token)
            .send()
            .await
            .expect("request")
    }

    /// Generates (or rotates) the MCP API key.
    pub async fn mcp_key(&self, token: &str) -> String {
        self.new_key("/v1/mcp/key", token).await
    }

    /// Generates (or rotates) the key of the claude.ai connector.
    pub async fn mcp_remote_key(&self, token: &str) -> String {
        self.new_key("/v1/mcp/remote-key", token).await
    }

    async fn new_key(&self, path: &str, token: &str) -> String {
        let response = self
            .client
            .post(self.url(path))
            .bearer_auth(token)
            .send()
            .await
            .expect("request");
        assert_eq!(response.status().as_u16(), 200, "no key");
        let body: Value = response.json().await.expect("key");
        body["api_key"].as_str().expect("api_key").to_owned()
    }

    pub async fn mcp_status(&self, token: &str) -> Value {
        let response = self.get("/v1/mcp", Some(token)).await;
        assert_eq!(response.status().as_u16(), 200, "no status");
        response.json().await.expect("status")
    }

    pub async fn put_settings(&self, token: &str, settings: &Value) -> reqwest::Response {
        self.client
            .put(self.url("/v1/mcp/settings"))
            .bearer_auth(token)
            .json(settings)
            .send()
            .await
            .expect("request")
    }

    /// The status of asking what a key may do.
    pub async fn capabilities(&self, key: &str) -> u16 {
        self.get("/v1/mcp/capabilities", Some(key))
            .await
            .status()
            .as_u16()
    }

    /// A device, a key and a few notes: two in the Inbox, one in "Trabajo" and
    /// one in the trash.
    pub async fn seed(&self) -> Seeded {
        let token = self.login("PC").await.access_token;
        let key = self.mcp_key(&token).await;
        let [inbox, work, shopping, ideas, report, trashed] = std::array::from_fn(|_| new_id());
        let mut inbox_change = notebook_change(&inbox, "Inbox", "80");
        inbox_change["is_default"] = json!(true);
        let long = format!(
            "{}el camión azul {}fin de la ruta",
            "a ".repeat(200),
            "b ".repeat(200)
        );
        let changes = [
            inbox_change,
            notebook_change(&work, "Trabajo", "8180"),
            note_change(&shopping, &inbox, "Compra", "leche y pan", "80"),
            note_change(&ideas, &inbox, "Ideas", "una idea", "8180"),
            note_change(&report, &work, "Informe", &long, "80"),
            note_change(&trashed, &inbox, "Borrada", "ya no está", "8280"),
        ];
        let pushed = self.push(&token, &changes).await;
        assert_eq!(pushed.status().as_u16(), 200, "seed");
        let pushed: Value = pushed.json().await.expect("results");
        let rev = pushed["results"][5]["rev"].as_i64().expect("rev");
        let delete = edit_change(
            "note",
            &trashed,
            rev,
            json!([{ "group": "lifecycle", "deleted_at": WHEN }]),
        );
        assert_eq!(self.push(&token, &[delete]).await.status().as_u16(), 200);
        Seeded {
            token,
            key,
            inbox,
            work,
            shopping,
            ideas,
            report,
            trashed,
        }
    }

    /// Changes some settings and keeps the rest.
    async fn change_settings(&self, token: &str, field: &str, value: Value) {
        let mut settings = self.mcp_status(token).await["settings"].clone();
        settings[field] = value;
        let saved = self.put_settings(token, &settings).await;
        assert_eq!(saved.status().as_u16(), 200, "{field}");
    }

    pub async fn restrict(&self, token: &str, notebook: &str, read: bool, write: bool) {
        let access = json!([{ "notebook_id": notebook, "read": read, "write": write }]);
        self.change_settings(token, "restrictions", access).await;
    }

    pub async fn set_tools(&self, token: &str, tools: &[&str]) {
        self.change_settings(token, "tools", json!(tools)).await;
    }

    pub async fn set_setting(&self, token: &str, field: &str, value: Value) {
        self.change_settings(token, field, value).await;
    }

    pub async fn mcp_post(&self, key: &str, path: &str, body: &Value) -> reqwest::Response {
        self.client
            .post(self.url(path))
            .bearer_auth(key)
            .json(body)
            .send()
            .await
            .expect("request")
    }

    pub async fn mcp_patch(&self, key: &str, path: &str, body: &Value) -> reqwest::Response {
        self.client
            .patch(self.url(path))
            .bearer_auth(key)
            .json(body)
            .send()
            .await
            .expect("request")
    }

    pub async fn login(&self, device: &str) -> TokenResponse {
        let body = json!({ "email": EMAIL, "password": PASSWORD, "device_name": device });
        let response = self.post("/v1/auth/login", &body).await;
        assert_eq!(response.status().as_u16(), 200, "login failed");
        response.json().await.expect("tokens")
    }

    pub async fn refresh(&self, token: &str) -> reqwest::Response {
        self.post("/v1/auth/refresh", &json!({ "refresh_token": token }))
            .await
    }

    pub async fn push(&self, token: &str, changes: &[Value]) -> reqwest::Response {
        self.client
            .post(self.url("/v1/sync/push"))
            .bearer_auth(token)
            .json(&json!({ "changes": changes }))
            .send()
            .await
            .expect("request")
    }

    /// `query` is the part after `?`, such as `since=0&limit=10`.
    pub async fn pull(&self, token: &str, query: &str) -> reqwest::Response {
        self.get(&format!("/v1/sync/pull?{query}"), Some(token))
            .await
    }
}

/// What [`TestApp::seed`] left behind.
pub struct Seeded {
    pub token: String,
    pub key: String,
    pub inbox: String,
    pub work: String,
    pub shopping: String,
    pub ideas: String,
    pub report: String,
    pub trashed: String,
}

pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

const WHEN: &str = "2026-12-06T10:00:00Z";

/// A new notebook, with the groups a first upload carries.
pub fn notebook_change(id: &str, name: &str, position: &str) -> Value {
    json!({
        "change_id": new_id(), "entity": "notebook", "id": id, "base_rev": null,
        "created_at": WHEN, "updated_at": WHEN, "is_default": false,
        "groups": [
            { "group": "name", "name": name },
            { "group": "position", "position": position },
            { "group": "color", "color": null },
        ],
    })
}

/// A new note, with the groups a first upload carries.
pub fn note_change(id: &str, notebook: &str, title: &str, body: &str, position: &str) -> Value {
    json!({
        "change_id": new_id(), "entity": "note", "id": id, "base_rev": null,
        "created_at": WHEN, "updated_at": WHEN,
        "groups": [
            { "group": "content", "title": title, "body": body },
            { "group": "placement", "notebook_id": notebook, "position": position },
            { "group": "flags", "pinned": false },
        ],
    })
}

/// An edit of existing rows: the groups to change, on top of the revision the
/// device last saw.
pub fn edit_change(entity: &str, id: &str, base_rev: i64, groups: Value) -> Value {
    json!({
        "change_id": new_id(), "entity": entity, "id": id, "base_rev": base_rev,
        "updated_at": WHEN, "groups": groups,
    })
}

pub struct TestDb {
    pub pool: MySqlPool,
    server: MySqlConnectOptions,
    server_url: String,
    name: String,
}

impl TestDb {
    /// An empty database: no tables yet.
    pub async fn empty() -> Self {
        let server_url = database_url().await;
        let server = MySqlConnectOptions::from_str(&server_url)
            .expect("`database_url` in the test secret is not a MySQL connection string");
        let name = format!("eninotes_test_{}", Uuid::now_v7().simple());
        execute(&server, format!("CREATE DATABASE `{name}`")).await;
        let pool = MySqlPoolOptions::new()
            .max_connections(5)
            .connect_with(server.clone().database(&name))
            .await
            .expect("connect to the test database");
        Self {
            pool,
            server,
            server_url,
            name,
        }
    }

    /// The connection string of this database.
    pub fn url(&self) -> String {
        let (base, query) = match self.server_url.split_once('?') {
            Some((base, query)) => (base, format!("?{query}")),
            None => (self.server_url.as_str(), String::new()),
        };
        // Replace any database the test secret names.
        let authority = base.find("://").map_or(0, |at| at + 3);
        let end = base[authority..]
            .find('/')
            .map_or(base.len(), |at| authority + at);
        format!("{}/{}{query}", &base[..end], self.name)
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let server = self.server.clone();
        let statement = format!("DROP DATABASE `{}`", self.name);
        // Its own runtime: the test's one cannot be blocked from inside itself.
        let dropped = thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("start a runtime")
                .block_on(execute(&server, statement));
        })
        .join();
        if dropped.is_err() && !thread::panicking() {
            panic!("could not drop the test database {}", self.name);
        }
    }
}

async fn execute(server: &MySqlConnectOptions, statement: String) {
    let mut connection = MySqlConnection::connect_with(server)
        .await
        .expect("connect to the test MySQL server");
    sqlx::raw_sql(AssertSqlSafe(statement))
        .execute(&mut connection)
        .await
        .expect("create or drop a test database");
}

async fn database_url() -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-vault.json");
    let text = std::fs::read_to_string(&file)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", file.display()));
    let settings: Value = serde_json::from_str(&text).expect("test-vault.json is not JSON");
    let setting = |key: &str| {
        settings[key]
            .as_str()
            .unwrap_or_else(|| panic!("test-vault.json has no `{key}`"))
    };
    let token = std::env::var("VAULT_TOKEN").expect("VAULT_TOKEN is not set");
    let client = vault::Client::new(setting("address"), token).expect("Vault address");
    let mut keys = client
        .read(setting("path"))
        .await
        .expect("read the test secret");
    match keys.remove("database_url") {
        Some(Value::String(url)) => url,
        _ => panic!("the test secret has no `database_url`"),
    }
}
