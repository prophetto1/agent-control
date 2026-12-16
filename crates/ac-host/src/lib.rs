//! Live, per-user Windows terminal host. Client disconnection never closes a worker.
#![cfg(windows)]
pub mod cli;
mod conversation;
mod host;
mod pipe;
mod security;
mod tools;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

pub use ac_adapters::acp::{
    PermissionDecision, PermissionDetails, PermissionKind, PermissionLocation, PermissionOption,
};
pub use conversation::{Conversation, Event, Line, PermissionRequest};
pub use pipe::Endpoint;
pub use tools::{ToolReport, ToolStatus, WaitingTool};
pub const VERSION: u16 = 1;

/// Private controller credential for a single interactive prompt.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ControllerKey(Uuid);

impl ControllerKey {
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }

    fn is_valid(self) -> bool {
        self.0.get_version() == Some(uuid::Version::Random)
            && self.0.get_variant() == uuid::Variant::RFC4122
    }
}

impl std::fmt::Debug for ControllerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ControllerKey([redacted])")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Terminal {
    pub session: Uuid,
    pub profile: String,
    pub transport: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "request", deny_unknown_fields)]
pub enum Request {
    List {},
    Conversations {
        host: Uuid,
    },
    Transcript {
        host: Uuid,
        session: Uuid,
        cursor: u64,
    },
    Permissions {
        host: Uuid,
    },
    Tools {
        host: Uuid,
        session: Uuid,
        turn: Uuid,
        controller_key: ControllerKey,
    },
    Permission {
        host: Uuid,
        session: Uuid,
        turn: Uuid,
        permission: u64,
        controller_key: ControllerKey,
    },
    Catalog {
        host: Uuid,
    },
    Watch {
        host: Uuid,
        session: Uuid,
        cursor: Option<u64>,
        lease: Option<Uuid>,
        viewport: Option<(u16, u16)>,
    },
    Screen {
        host: Uuid,
        session: Uuid,
    },
    Output {
        host: Uuid,
        session: Uuid,
        cursor: u64,
    },
    Apply {
        host: Uuid,
        operation: Uuid,
        change: Change,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action", deny_unknown_fields)]
pub enum Change {
    OpenConversation {
        profile: String,
        cwd: PathBuf,
    },
    Prompt {
        session: Uuid,
        text: String,
    },
    PromptInteractive {
        session: Uuid,
        text: String,
        controller_key: ControllerKey,
    },
    ResolvePermission {
        session: Uuid,
        turn: Uuid,
        permission: u64,
        controller_key: ControllerKey,
        decision: PermissionDecision,
    },
    CancelTurn {
        session: Uuid,
        turn: Uuid,
    },
    CloseConversation {
        session: Uuid,
    },
    Acquire {
        session: Uuid,
    },
    Release {
        session: Uuid,
        lease: Uuid,
    },
    Launch {
        profile: String,
        cwd: PathBuf,
    },
    Keys {
        session: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lease: Option<Uuid>,
        text: String,
    },
    Resize {
        session: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lease: Option<Uuid>,
        rows: u16,
        columns: u16,
    },
    Stop {
        session: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lease: Option<Uuid>,
    },
    Shutdown {},
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Harness {
    pub id: String,
    pub name: String,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum Reply {
    Conversations {
        host: Uuid,
        conversations: Vec<Conversation>,
    },
    ConversationOpened {
        host: Uuid,
        conversation: Conversation,
    },
    Transcript {
        conversation: Conversation,
        events: Vec<Line>,
        end: u64,
        gap: bool,
    },
    PendingPermissions {
        permissions: Vec<PermissionRequest>,
    },
    ToolActivity {
        session: Uuid,
        turn: Uuid,
        active: bool,
        interrupted: bool,
        truncated: bool,
        tools: Vec<ToolReport>,
        waiting: Vec<WaitingTool>,
    },
    PermissionDetails {
        request: PermissionRequest,
        details: Box<PermissionDetails>,
    },
    PermissionAccepted {
        permission: u64,
    },
    TurnAccepted {
        turn: Uuid,
    },
    CancellationRequested {
        turn: Uuid,
    },
    Catalog {
        profiles: Vec<Harness>,
    },
    Granted {
        lease: Uuid,
    },
    Released,
    Snapshot {
        rows: u16,
        columns: u16,
        alternate: bool,
        data: String,
        end: u64,
    },
    Running {
        host: Uuid,
        terminals: Vec<Terminal>,
    },
    Started {
        host: Uuid,
        terminal: Terminal,
    },
    Screen {
        text: String,
    },
    Output {
        start: u64,
        end: u64,
        gap: bool,
        bytes: Vec<u8>,
    },
    KeysWritten,
    Resized,
    Stopped,
    ShuttingDown,
    Pending,
    Failed {
        reason: Failure,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    UnknownConversation,
    WrongTurn,
    NotController,
    UnknownPermission,
    InvalidPermissionOption,
    Interrupted,
    ControlBusy,
    ControlLost,
    BadRequest,
    IncompatibleVersion,
    StaleHost,
    UnknownTerminal,
    OperationConflict,
    Capacity,
    Busy,
    UnsupportedProfile,
    LaunchFailed,
    OutcomeUnknown,
    ReadFailed,
    ResizeFailed,
    ActiveSessions,
    ShuttingDown,
}
impl From<Failure> for Reply {
    fn from(reason: Failure) -> Self {
        Self::Failed { reason }
    }
}
