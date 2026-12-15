use std::{path::PathBuf, process::ExitCode};

use amsd::{
    Store,
    client::{Ready, Startup},
    http::router,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

#[path = "../pilot/mod.rs"]
mod pilot;

#[tokio::main]
async fn main() -> ExitCode {
    if let Err(code) = run().await {
        eprintln!(
            "{}",
            serde_json::json!({"event": "inbox.store_error", "outcome": code})
        );
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

async fn run() -> Result<(), &'static str> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    if mode.as_deref() == Some("pilot".as_ref()) {
        let config = args
            .next()
            .map(PathBuf::from)
            .ok_or("expected_pilot_config")?;
        if args.next().is_some() {
            return Err("unexpected_argument");
        }
        return pilot::run(&config).await;
    }
    if mode.as_deref() != Some("--data-dir".as_ref()) {
        return Err("expected_data_dir");
    }
    let path = args.next().map(PathBuf::from).ok_or("expected_data_dir")?;
    if args.next().is_some() {
        return Err("unexpected_argument");
    }
    let mut control = BufReader::new(tokio::io::stdin());
    let mut handshake = String::new();
    control
        .read_line(&mut handshake)
        .await
        .map_err(|_| "startup_pipe_unavailable")?;
    let startup: Startup = serde_json::from_str(&handshake).map_err(|_| "invalid_startup_frame")?;
    let store =
        Store::open(&path, &startup.owner, &startup.supervisor).map_err(|error| error.code())?;
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| "loopback_bind_failed")?;
    let address = listener.local_addr().map_err(|_| "loopback_bind_failed")?;
    let mut notice = serde_json::to_vec(&Ready {
        port: address.port(),
    })
    .map_err(|_| "startup_frame_failed")?;
    notice.push(b'\n');
    let mut stdout = tokio::io::stdout();
    stdout
        .write_all(&notice)
        .await
        .map_err(|_| "startup_pipe_unavailable")?;
    stdout
        .flush()
        .await
        .map_err(|_| "startup_pipe_unavailable")?;
    axum::serve(listener, router(store, address))
        .with_graceful_shutdown(async move {
            let mut line = String::new();
            let _ = control.read_line(&mut line).await;
        })
        .await
        .map_err(|_| "loopback_listener_failed")
}
