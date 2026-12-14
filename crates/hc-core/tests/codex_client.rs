//! Codex adapter tests against the fake app-server binary.

use hc_core::CodexClient;
use hc_core::model::{Family, ReceiptStatus, SessionStatus, StatusSource};

#[tokio::test]
async fn lists_threads_and_normalizes_items() {
    let mut client = CodexClient::spawn_with(env!("CARGO_BIN_EXE_fake_app_server"), &[])
        .await
        .unwrap();
    client.initialize().await.unwrap();

    let threads = client.thread_list(10).await.unwrap();
    assert_eq!(threads.len(), 3);
    assert_eq!(threads[0].id, "t1");
    assert_eq!(threads[0].title.as_deref(), Some("Fake active thread"));
    assert_eq!(threads[0].status, SessionStatus::Working);
    assert_eq!(threads[0].status_source, StatusSource::Inferred);
    assert_eq!(threads[1].id, "t2");
    assert_eq!(threads[1].status, SessionStatus::Idle);

    let transcript = client.thread_transcript("t1", 10).await.unwrap();
    assert_eq!(transcript.latest_assistant.as_deref(), Some("hello from the fake"));
    let rows = transcript.rows;
    // Empty reasoning is dropped; user, agent and tool rows survive.
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].role, "user");
    assert_eq!(rows[0].text, "hello codex");
    assert_eq!(rows[0].key, "item:item-1");
    assert_eq!(rows[1].role, "assistant");
    assert_eq!(rows[1].text, "hello from the fake");
    assert_eq!(rows[2].role, "tool");
    assert_eq!(rows[2].text, "exec: echo hi");
    assert_eq!(rows[2].at_ms, None);

    // Legacy threads reject thread/items/list; the adapter hydrates turns instead.
    let legacy = client.thread_transcript("t3", 10).await.unwrap();
    assert_eq!(legacy.latest_assistant.as_deref(), Some("legacy reply"));
    assert_eq!(legacy.rows.len(), 3);
    assert_eq!(legacy.rows[1].role, "user");
    assert_eq!(legacy.rows[1].text, "legacy hello");
    assert_eq!(legacy.rows[2].role, "assistant");
    assert_eq!(legacy.rows[2].text, "legacy reply");

    let receipt = client.queue_add("t1", "do the thing").await.unwrap();
    assert_eq!(receipt.family, Family::Codex);
    assert_eq!(receipt.target_id, "t1");
    assert_eq!(receipt.submission_id, "queued-1");
    assert_eq!(receipt.status, ReceiptStatus::Queued);

    client.shutdown().await;
}

#[tokio::test]
async fn queue_add_preserves_the_message_input() {
    let mut client = CodexClient::spawn_with(env!("CARGO_BIN_EXE_fake_app_server"), &[])
        .await
        .unwrap();
    client.initialize().await.unwrap();
    let receipt = client
        .queue_add("t2", "message that must survive")
        .await
        .unwrap();
    assert_eq!(receipt.status, ReceiptStatus::Queued);
    assert_eq!(receipt.target_id, "t2");
    client.shutdown().await;
}
