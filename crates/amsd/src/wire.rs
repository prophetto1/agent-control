use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Codex,
    Hermes,
}

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Hermes => "hermes",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Address {
    pub family: Family,
    pub session_ref: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnrolledSession {
    pub address: Address,
    pub label: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopStartup {
    pub port: u16,
    pub owner: String,
    pub sessions: Vec<EnrolledSession>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reserve {
    pub family: Family,
    pub session_ref: Option<String>,
    pub peer_ref: Address,
    pub launch_ref: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Activate {
    pub launch_ref: String,
    pub generation: i64,
    pub observed_session_ref: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recover {
    pub launch_ref: String,
    pub expected_generation: i64,
    pub operation_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Revoke {
    pub generation: i64,
    pub operation_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenObserver {
    pub generation: i64,
    pub launch_ref: String,
    pub observed_session_ref: String,
    pub native_turn_ref: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CloseObserver {
    pub generation: i64,
    pub native_turn_ref: String,
    pub operation_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Send {
    pub recipient_ref: Address,
    pub text: String,
    pub reason: String,
    pub operation_id: String,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Approve,
    Deny,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub decision: Choice,
    pub payload_digest: String,
    pub operation_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fetch {
    pub operation_id: String,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    RuntimeConfirm,
    TurnEvidence,
}

#[cfg(feature = "service")]
impl Basis {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::RuntimeConfirm => "runtime_confirm",
            Self::TurnEvidence => "turn_evidence",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub attempt_id: String,
    pub call_ref: String,
    pub native_turn_ref: String,
    pub basis: Basis,
    pub evidence_digest: String,
}

#[cfg(feature = "service")]
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Query {
    pub family: Option<Family>,
    pub session_ref: Option<String>,
    pub state: Option<String>,
    pub cursor: Option<i64>,
}
