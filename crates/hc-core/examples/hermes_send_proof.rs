//! Live Hermes send proof.
//!
//! 1. attach and find a session by title substring (a disposable session)
//! 2. send one real user turn through the short-lived send connection
//! 3. poll `session.transcript` until the message row appears and the model replies
//!
//! Run with TITLE_SUBSTR, TEXT and EXPECT set in the environment.

use std::time::{Duration, Instant};

use hc_core::{HermesClient, attach_with, send_message_with_bin};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let title_sub = std::env::var("TITLE_SUBSTR").unwrap_or_else(|_| "HC send proof".to_string());
    let text = std::env::var("TEXT").expect("TEXT is required");
    let expect = std::env::var("EXPECT").expect("EXPECT is required");
    let timeout_secs: u64 = std::env::var("TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120);

    let info = attach_with("hermes").await?;
    let mut reader = HermesClient::connect(&info).await?;
    let sessions = reader.list_sessions().await?;
    let target = sessions
        .iter()
        .find(|s| {
            s.title
                .as_deref()
                .map(|t| t.contains(&title_sub))
                .unwrap_or(false)
        })
        .ok_or_else(|| format!("no session title contains {title_sub:?}"))?
        .clone();

    let receipt = send_message_with_bin("hermes", &target.id, &text).await?;

    let started = Instant::now();
    let mut arrived = false;
    let mut replied = false;
    let mut last_rows = Vec::new();
    while started.elapsed() < Duration::from_secs(timeout_secs) {
        let rows = reader.transcript(&target.id, 20).await?;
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
    reader.close().await?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "target": { "id": target.id, "title": target.title, "status": target.status },
            "receipt": receipt,
            "arrived_user_row": arrived,
            "assistant_replied": replied,
            "waited_secs": started.elapsed().as_secs(),
            "tail": last_rows.iter().rev().take(4).collect::<Vec<_>>(),
        }))?
    );
    Ok(())
}
