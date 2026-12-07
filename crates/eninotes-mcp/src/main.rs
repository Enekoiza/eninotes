//! `eninotes-mcp`: the MCP server on stdio, launched by Claude (SRS 8.1).
//! Standard output carries the protocol, so anything else goes to standard error.

use std::process::ExitCode;

use eninotes_mcp::Server;
use eninotes_sync::McpConnection;
use rmcp::{ServiceExt, transport::stdio};

#[cfg(windows)]
fn connection() -> Result<Option<McpConnection>, String> {
    use eninotes_sync::{MCP_KEY_SERVICE, McpKeyStore, WindowsMcpKeys};

    WindowsMcpKeys::new(MCP_KEY_SERVICE)
        .load()
        .map_err(|error| error.to_string())
}

#[cfg(not(windows))]
fn connection() -> Result<Option<McpConnection>, String> {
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
