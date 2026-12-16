//! Agent Control core: transport adapters for Hermes sessions and Codex threads.
//!
//! The crate is deliberately a **view and remote control**, not a scheduler:
//! it reads live transcripts and sends one turn at a time through each runtime's
//! own protocol. It never owns session state and never stores transcripts.

pub mod codex;
pub mod hermes;
pub mod model;

pub use codex::{CodexClient, queue_message_cli};
pub use hermes::{
    AttachInfo, HermesClient, attach, attach_with, attach_with_timeout, send_message,
    send_message_with_bin,
};
pub use model::{
    Family, Receipt, ReceiptStatus, SessionRow, SessionStatus, StatusSource, TranscriptRow,
};

/// Ordinary native clients do not inherit an inbox pilot's session capability.
fn native_command(bin: &str) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(bin);
    command
        .env_remove("AC_INBOX_TICKET")
        .env_remove("AC_INBOX_PORT");
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
}

/// Errors shared by both adapters.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("websocket: {0}")]
    Ws(String),
    #[error("http: {0}")]
    Http(String),
    #[error("rpc {method}: {message} (code {code:?})")]
    Rpc {
        method: String,
        code: Option<i64>,
        message: String,
    },
    #[error("protocol: {0}")]
    Protocol(String),
    #[error("timeout waiting for {0}")]
    Timeout(&'static str),
    #[error("process {command} failed: {stderr}")]
    Process { command: String, stderr: String },
}

impl From<tokio_tungstenite::tungstenite::Error> for Error {
    fn from(value: tokio_tungstenite::tungstenite::Error) -> Self {
        Error::Ws(value.to_string())
    }
}
