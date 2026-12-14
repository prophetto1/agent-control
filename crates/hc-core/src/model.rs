//! Shared row model for the Hermes Control board.
//!
//! One shape covers both agent families. The only asymmetry the UI must render
//! is `status_source`: Hermes reports `working`/`idle` authoritatively, while a
//! Codex app-server can only report `notLoaded` for threads it does not own, so
//! its status is inferred from recency.

use serde::{Deserialize, Serialize};

/// Which runtime owns the session/thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Hermes,
    Codex,
}

/// Normalized activity state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Working,
    Idle,
    Unknown,
}

/// Whether the status came from the runtime or was inferred by the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusSource {
    Authoritative,
    Inferred,
}

/// One row in the session board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRow {
    pub family: Family,
    pub id: String,
    pub title: Option<String>,
    pub status: SessionStatus,
    pub status_source: StatusSource,
    pub model: Option<String>,
    /// Epoch seconds, normalized from either transport.
    pub last_active: Option<i64>,
    pub message_count: Option<u64>,
    pub cwd: Option<String>,
}

/// One transcript row, normalized from either transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptRow {
    /// `user`, `assistant`, `tool`, `reasoning`, `other`.
    pub role: String,
    pub text: String,
    /// Epoch milliseconds, normalized from either transport.
    pub at_ms: Option<i64>,
    /// `row_id` when the runtime has one, otherwise a stable synthetic key.
    pub key: String,
}

/// Outcome of a send. `Queued` is admission, not an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReceiptStatus {
    Queued,
    Failed,
}

/// Per-target send receipt. Fan-out produces one of these per target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub family: Family,
    pub target_id: String,
    pub submission_id: String,
    pub status: ReceiptStatus,
    pub error: Option<String>,
}

impl Receipt {
    pub fn failed(family: Family, target_id: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            family,
            target_id: target_id.into(),
            submission_id: String::new(),
            status: ReceiptStatus::Failed,
            error: Some(error.into()),
        }
    }
}
