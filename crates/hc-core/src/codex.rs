//! Codex App Server transport.
//!
//! Spawns `codex app-server` and speaks newline-delimited JSON-RPC 2.0 on
//! stdio. The read path is `initialize` -> `thread/list` -> `thread/items/list`;
//! the send path is `thread/queue/add`.
//!
//! A fresh app-server reports stored threads as `status: {type: "notLoaded"}`,
//! because only the process that owns a thread knows whether it is running.
//! Status from this adapter is therefore `Inferred` from `updatedAt` recency.

use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::time::Instant;

use crate::Error;
use crate::model::{
    Family, Receipt, ReceiptStatus, SessionRow, SessionStatus, StatusSource, TranscriptRow,
};

const RPC_TIMEOUT: Duration = Duration::from_secs(20);
/// Freshness window for the inferred "working" label.
pub const ACTIVE_WINDOW_SECS: i64 = 90;

/// A live `codex app-server` child process.
pub struct CodexClient {
    child: Child,
    stdin: ChildStdin,
    lines: BufReader<ChildStdout>,
    next_id: u64,
}

pub struct CodexTranscript {
    pub rows: Vec<TranscriptRow>,
    pub latest_assistant: Option<String>,
}

impl CodexClient {
    /// Spawn `codex app-server`.
    pub async fn spawn() -> Result<Self, Error> {
        Self::spawn_with("codex", &["app-server"]).await
    }

    /// Spawn an arbitrary app-server-compatible command (tests use a fake).
    pub async fn spawn_with(bin: &str, args: &[&str]) -> Result<Self, Error> {
        let mut child = crate::native_command(bin)
            .args(args)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Protocol("app-server stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Protocol("app-server stdout unavailable".into()))?;
        Ok(Self {
            child,
            stdin,
            lines: BufReader::new(stdout),
            next_id: 0,
        })
    }

    /// `initialize` handshake. Declares `experimentalApi` because
    /// `thread/queue/add` is gated behind it.
    pub async fn initialize(&mut self) -> Result<Value, Error> {
        self.request(
            "initialize",
            json!({
                "clientInfo": {
                    "name": "agent-control",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "experimentalApi": true }
            }),
        )
        .await
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut line = payload.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;

        let deadline = Instant::now() + RPC_TIMEOUT;
        let mut buf = String::new();
        loop {
            buf.clear();
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout("app-server reply"));
            }
            let read = tokio::time::timeout(remaining, self.lines.read_line(&mut buf)).await;
            let n = match read {
                Err(_) => return Err(Error::Timeout("app-server reply")),
                Ok(Ok(n)) => n,
                Ok(Err(e)) => return Err(Error::Io(e)),
            };
            if n == 0 {
                return Err(Error::Protocol("app-server closed stdout".into()));
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let value: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if value.get("method").is_some()
                || value.get("id").and_then(Value::as_i64) != Some(id as i64)
            {
                // Notification or an unrelated reply.
                continue;
            }
            if let Some(err) = value.get("error") {
                return Err(Error::Rpc {
                    method: method.to_string(),
                    code: err.get("code").and_then(Value::as_i64),
                    message: err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown rpc error")
                        .to_string(),
                });
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    /// Stored thread list, newest first, normalized to board rows.
    pub async fn thread_list(&mut self, limit: u32) -> Result<Vec<SessionRow>, Error> {
        let result = self
            .request(
                "thread/list",
                json!({ "limit": limit, "sortDirection": "desc" }),
            )
            .await?;
        Ok(normalize_threads(&result))
    }

    /// Normalized transcript rows for one thread.
    ///
    /// `thread/items/list` is unavailable for older threads
    /// (`historyMode: "legacy"`); those fall back to the deprecated full
    /// hydration through `thread/read {includeTurns:true}`.
    pub async fn thread_items(
        &mut self,
        thread_id: &str,
        limit: u32,
    ) -> Result<Vec<TranscriptRow>, Error> {
        Ok(self.thread_transcript(thread_id, limit).await?.rows)
    }

    /// Return the same rows with the most recent assistant reply for display.
    pub async fn thread_transcript(
        &mut self,
        thread_id: &str,
        limit: u32,
    ) -> Result<CodexTranscript, Error> {
        let listed = self
            .request(
                "thread/items/list",
                json!({
                    "threadId": thread_id,
                    "limit": limit,
                    "sortDirection": "desc",
                }),
            )
            .await;
        let (rows, newest_first) = match listed {
            Ok(result) => {
                check_thread(&result, thread_id)?;
                (normalize_items(&result), true)
            }
            Err(Error::Rpc {
                code: Some(-32601),
                ref message,
                ..
            }) if message.contains("not supported") => {
                let result = self
                    .request(
                        "thread/read",
                        json!({ "threadId": thread_id, "includeTurns": true }),
                    )
                    .await?;
                check_thread(&result, thread_id)?;
                (normalize_turns(&result), false)
            }
            Err(error) => return Err(error),
        };
        let is_assistant = |row: &&TranscriptRow| row.role == "assistant";
        let latest_assistant = if newest_first {
            rows.iter().find(is_assistant)
        } else {
            rows.iter().rfind(is_assistant)
        }
        .map(|row| row.text.clone());
        Ok(CodexTranscript {
            rows,
            latest_assistant,
        })
    }

    /// Create a disposable thread and return its id (no turn is run).
    pub async fn thread_start(&mut self, cwd: &str) -> Result<String, Error> {
        let result = self.request("thread/start", json!({ "cwd": cwd })).await?;
        result["thread"]["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| Error::Protocol("thread/start returned no thread id".into()))
    }

    /// Start a turn on a thread this client owns (one-shot external send).
    pub async fn turn_start(&mut self, thread_id: &str, text: &str) -> Result<Value, Error> {
        self.request(
            "turn/start",
            json!({
                "threadId": thread_id,
                "input": [{ "type": "text", "text": text }],
            }),
        )
        .await
    }

    /// Queued submissions for a thread, oldest first.
    pub async fn queue_list(&mut self, thread_id: &str) -> Result<Vec<Value>, Error> {
        let result = self
            .request("thread/queue/list", json!({ "threadId": thread_id }))
            .await?;
        Ok(result["data"].as_array().cloned().unwrap_or_default())
    }

    /// Archive a thread (reversible; keeps the sidebar clean).
    pub async fn archive_thread(&mut self, thread_id: &str) -> Result<(), Error> {
        self.request("thread/archive", json!({ "threadId": thread_id }))
            .await?;
        Ok(())
    }

    /// Queue a real user turn. `Queued` is admission, not an answer.
    pub async fn queue_add(&mut self, thread_id: &str, text: &str) -> Result<Receipt, Error> {
        let client_user_message_id = uuid::Uuid::new_v4().to_string();
        let result = self
            .request(
                "thread/queue/add",
                json!({
                    "threadId": thread_id,
                    "clientUserMessageId": client_user_message_id,
                    "input": [{ "type": "text", "text": text }],
                }),
            )
            .await?;
        check_thread(&result, thread_id)?;
        let queued = &result["queuedSubmission"];
        if let Some(echo) = queued.get("clientUserMessageId")
            && echo.as_str() != Some(&client_user_message_id)
        {
            return Err(unconfirmed());
        }
        let submission_id = queued["id"]
            .as_str()
            .filter(|id| valid_receipt_id(id))
            .ok_or_else(unconfirmed)?
            .to_string();
        Ok(Receipt {
            family: Family::Codex,
            target_id: thread_id.to_string(),
            submission_id,
            status: ReceiptStatus::Queued,
            error: None,
        })
    }

    /// Close stdin and reap the child.
    pub async fn shutdown(mut self) {
        let _ = self.stdin.shutdown().await;
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }
}

fn normalize_threads(result: &Value) -> Vec<SessionRow> {
    let now = now_secs();
    let threads = result
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    threads
        .iter()
        .filter_map(|t| {
            let id = t.get("id").and_then(Value::as_str)?.to_string();
            let status_type = t["status"]["type"]
                .as_str()
                .unwrap_or("unknown")
                .to_string();
            let updated_at = t.get("updatedAt").and_then(Value::as_i64);
            let status = match status_type.as_str() {
                "idle" => SessionStatus::Idle,
                "active" => SessionStatus::Working,
                "notLoaded" | "unknown" => {
                    // Only recency is available outside the owning process.
                    match updated_at {
                        Some(ts) if now - ts <= ACTIVE_WINDOW_SECS => SessionStatus::Working,
                        Some(_) => SessionStatus::Idle,
                        None => SessionStatus::Unknown,
                    }
                }
                _ => SessionStatus::Unknown,
            };
            Some(SessionRow {
                family: Family::Codex,
                id,
                title: t.get("name").and_then(Value::as_str).map(str::to_string),
                status,
                status_source: StatusSource::Inferred,
                model: t.get("model").and_then(Value::as_str).map(str::to_string),
                last_active: updated_at,
                message_count: None,
                cwd: t.get("cwd").and_then(Value::as_str).map(str::to_string),
            })
        })
        .collect()
}

fn normalize_items(result: &Value) -> Vec<TranscriptRow> {
    let entries = result
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let item = entry.get("item")?;
            let turn = entry.get("turnId").and_then(Value::as_str).unwrap_or("-");
            normalize_item(item, turn, index)
        })
        .collect()
}

/// Full-hydration fallback for threads whose `thread/items/list` is unavailable.
fn normalize_turns(result: &Value) -> Vec<TranscriptRow> {
    let turns = result["thread"]["turns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut rows = Vec::new();
    for (turn_index, turn) in turns.iter().enumerate() {
        let turn_id = turn["id"].as_str().unwrap_or("-");
        if let Some(items) = turn["items"].as_array() {
            for (item_index, item) in items.iter().enumerate() {
                if let Some(row) = normalize_item(item, turn_id, turn_index * 1000 + item_index) {
                    rows.push(row);
                }
            }
        }
    }
    rows
}

fn normalize_item(item: &Value, turn_id: &str, index: usize) -> Option<TranscriptRow> {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("other");
    let (role, text) = match item_type {
        "userMessage" => {
            let text = item
                .get("content")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            ("user", text)
        }
        "agentMessage" => (
            "assistant",
            item.get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        "reasoning" => {
            let text = item
                .get("summary")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            ("reasoning", text)
        }
        "commandExecution" => (
            "tool",
            item.get("command")
                .and_then(Value::as_str)
                .map(|c| format!("exec: {c}"))
                .unwrap_or_default(),
        ),
        _ => ("other", String::new()),
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let at_ms = item
        .get("completedAtMs")
        .or_else(|| item.get("startedAtMs"))
        .and_then(Value::as_i64);
    let key = item
        .get("id")
        .and_then(Value::as_str)
        .map(|id| format!("item:{id}"))
        .unwrap_or_else(|| format!("syn:{turn_id}:{index}"));
    Some(TranscriptRow {
        role: role.to_string(),
        text,
        at_ms,
        key,
    })
}

/// Queue a message into a stored or live Codex thread through the CLI daemon
/// path (`codex queue --thread <id> --message <text>`).
///
/// Verified 2026-12-13: works for a thread that has a rollout; the queued
/// submission is readable with `thread/queue/list`. A thread that never ran has
/// no rollout and is refused with `no rollout found for thread id`.
pub async fn queue_message_cli(bin: &str, thread_id: &str, text: &str) -> Result<Receipt, Error> {
    let out = tokio::time::timeout(
        Duration::from_secs(30),
        crate::native_command(bin)
            .args(["queue", "--thread", thread_id, "--message", text])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| Error::Timeout("codex queue (admission unknown, check before retrying)"))??;
    if !out.status.success() {
        return Err(Error::Process {
            command: format!("{bin} queue --thread {thread_id}"),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    let stdout = std::str::from_utf8(&out.stdout).map_err(|_| unconfirmed())?;
    let queued_id = queue_admission(stdout, thread_id)?;
    Ok(Receipt {
        family: Family::Codex,
        target_id: thread_id.to_string(),
        submission_id: queued_id.to_owned(),
        status: ReceiptStatus::Queued,
        error: None,
    })
}

fn check_thread(result: &Value, expected: &str) -> Result<(), Error> {
    for id in [
        result.get("threadId"),
        result["thread"].get("id"),
        result["queuedSubmission"].get("threadId"),
    ]
    .into_iter()
    .flatten()
    {
        if id.as_str() != Some(expected) {
            return Err(Error::Protocol(
                "app-server thread identity mismatch".into(),
            ));
        }
    }
    Ok(())
}

fn unconfirmed() -> Error {
    Error::Protocol("Codex admission unconfirmed. Check the thread before retrying".into())
}

fn valid_receipt_id(id: &str) -> bool {
    !id.is_empty() && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn queue_admission<'a>(stdout: &'a str, thread_id: &str) -> Result<&'a str, Error> {
    let mut confirmations = stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Queued message "));
    let id = confirmations
        .next()
        .and_then(|line| line.strip_suffix(&format!(" for thread {thread_id}.")))
        .filter(|id| valid_receipt_id(id))
        .ok_or_else(unconfirmed)?;
    if confirmations.next().is_some() {
        return Err(unconfirmed());
    }
    Ok(id)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn requires_one_queue_confirmation_for_the_exact_target() {
        let line = "Queued message m1 for thread t:1.\r\n";
        assert_eq!(queue_admission(line, "t:1").unwrap(), "m1");
        assert!(queue_admission(line, "t:12").is_err());
        assert!(queue_admission(&line.repeat(2), "t:1").is_err());
        for invalid in [
            "",
            "Queued message  for thread t:1.",
            "Queued message m1 m2 for thread t:1.",
        ] {
            assert!(queue_admission(invalid, "t:1").is_err());
        }
    }

    #[test]
    fn rejects_a_conflicting_app_server_thread() {
        assert!(check_thread(&json!({"thread":{"id":"t1"}}), "t1").is_ok());
        assert!(check_thread(&json!({"thread":{"id":"t2"}}), "t1").is_err());
        assert!(check_thread(&json!({"queuedSubmission":{"threadId":"t2"}}), "t1").is_err());
    }
}
