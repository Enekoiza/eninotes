//! `eninotes-mcp`: the MCP server on stdio, launched by Claude (SRS 8.1).
//! Standard output carries the protocol, so anything else goes to standard error.

use std::process::ExitCode;

use eninotes_mcp::{Connection, Server};
use rmcp::{ServiceExt, transport::stdio};

#[cfg(windows)]
fn connection() -> Result<Option<Connection>, String> {
    use eninotes_sync::{MCP_KEY_SERVICE, McpKeyStore, WindowsMcpKeys};

    let stored = WindowsMcpKeys::new(MCP_KEY_SERVICE)
        .load()
        .map_err(|error| error.to_string())?;
    Ok(stored.map(|stored| Connection {
        server_url: stored.server_url,
        api_key: stored.api_key,
    }))
}

#[cfg(not(windows))]
fn connection() -> Result<Option<Connection>, String> {
    Err("The key is kept in the Windows Credential Manager".to_owned())
}

#[tokio::main]
async fn main() -> ExitCode {
    let running = match Server::new(connection).serve(stdio()).await {
        Ok(running) => running,
        Err(error) => {
            eprintln!("eninotes-mcp could not start: {error}");
            return ExitCode::FAILURE;
        }
    };
    match running.waiting().await {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("eninotes-mcp stopped: {error}");
            ExitCode::FAILURE
        }
    }
}
