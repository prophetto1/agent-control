//! Read-only live snapshot of both families.
//!
//! Run: `cargo run -p hc-core --example live_snapshot`
//! Env: HERMES_BIN, HERMES_SESSIONS, CODEX_THREADS

use hc_core::{CodexClient, HermesClient, attach_with};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let hermes_bin = std::env::var("HERMES_BIN").unwrap_or_else(|_| "hermes".to_string());
    let hermes_limit: usize = std::env::var("HERMES_SESSIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6);
    let codex_limit: u32 = std::env::var("CODEX_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6);

    let info = attach_with(&hermes_bin).await?;
    let mut hermes = HermesClient::connect(&info).await?;
    let sessions = hermes.list_sessions().await?;
    let mut hermes_out = Vec::new();
    for session in sessions.iter().take(hermes_limit) {
        let rows = hermes.transcript(&session.id, 3).await.unwrap_or_default();
        hermes_out.push(json!({ "session": session, "rows": rows }));
    }
    hermes.close().await?;

    let mut codex = CodexClient::spawn().await?;
    codex.initialize().await?;
    let threads = codex.thread_list(codex_limit).await?;
    let mut codex_out = Vec::new();
    for thread in threads {
        let rows = codex.thread_items(&thread.id, 3).await.unwrap_or_default();
        codex_out.push(json!({ "thread": thread, "rows": rows }));
    }
    codex.shutdown().await;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "hermes": hermes_out,
            "codex": codex_out,
        }))?
    );
    Ok(())
}
