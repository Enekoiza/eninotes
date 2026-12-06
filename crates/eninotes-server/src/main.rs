use std::{error::Error, process::ExitCode};

use eninotes_server::{
    cli::{Options, USAGE},
    startup,
};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt().init();
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(problem) => {
            eprintln!("{problem}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(options).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "the server stopped");
            ExitCode::FAILURE
        }
    }
}

/// systemd stops the service with SIGINT (`KillSignal` in the unit file).
async fn stop_signal() {
    if tokio::signal::ctrl_c().await.is_err() {
        // Without a handler there is no way to be asked to stop: keep serving.
        std::future::pending::<()>().await;
    }
}

async fn run(options: Options) -> Result<(), Box<dyn Error>> {
    let token = std::env::var("VAULT_TOKEN").map_err(|_| "VAULT_TOKEN is not set")?;
    let app = startup::prepare(&options, token).await?;
    let listener = TcpListener::bind(options.listen).await?;
    tracing::info!(address = %options.listen, "listening");
    eninotes_server::serve_until(listener, app, stop_signal()).await?;
    tracing::info!("the server stopped");
    Ok(())
}
