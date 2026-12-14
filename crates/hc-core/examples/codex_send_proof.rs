//! Live Codex send proof.
//!
//! Creates a disposable thread through the app-server, starts one real turn
//! (`turn/start`), polls the thread items until the user message and model reply
//! are both visible, then archives the thread.

use std::time::{Duration, Instant};

use hc_core::CodexClient;
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cwd = std::env::var("CODEX_PROOF_CWD").unwrap_or_else(|_| {
        "C:/Users/jwchu/AppData/Local/hermes/cache/scratch/hc-send-proof".to_string()
    });
    let text = std::env::var("TEXT").expect("TEXT is required");
    let expect = std::env::var("EXPECT").expect("EXPECT is required");
    let timeout_secs: u64 = std::env::var("TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(150);
    let keep = std::env::var("KEEP_THREAD").is_ok();

    let mut client = CodexClient::spawn().await?;
    client.initialize().await?;
    let thread_id = client.thread_start(&cwd).await?;
    let turn = client.turn_start(&thread_id, &text).await?;

    let started = Instant::now();
    let mut arrived = false;
    let mut replied = false;
    let mut last_rows = Vec::new();
    while started.elapsed() < Duration::from_secs(timeout_secs) {
        let rows = client.thread_items(&thread_id, 20).await?;
        arrived = arrived
            || rows
                .iter()
                .any(|r| r.role == "user" && r.text.contains(&expect));
        replied = replied
            || rows
                .iter()
                .any(|r| r.role == "assistant" && r.text.contains(&expect));
        last_rows = rows;
        if arrived && replied {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    if !keep {
        let _ = client.archive_thread(&thread_id).await;
    }
    client.shutdown().await;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "thread_id": thread_id,
            "cwd": cwd,
            "turn": turn,
            "arrived_user_row": arrived,
            "assistant_replied": replied,
            "waited_secs": started.elapsed().as_secs(),
            "archived": !keep,
            "tail": last_rows.iter().take(4).collect::<Vec<_>>(),
        }))?
    );
    Ok(())
}
