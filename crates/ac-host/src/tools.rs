// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapts Agent of Empires cabc21ce9c28, src/acp/acp_client/update_events.rs.
// AC keeps only the tool identifier and reported state for one interactive turn.
use crate::{ControllerKey, Failure};
use ac_adapters::acp::{SessionUpdate, ToolCallStatus};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MAX_TOOLS: usize = 128;
const MAX_ID_BYTES: usize = 256;

pub(super) fn valid_tool_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES && !id.trim().is_empty() && !id.chars().any(char::is_control)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
    Conflicting,
}

impl ToolStatus {
    fn merge(self, observed: Self) -> Self {
        use ToolStatus::*;
        match (self, observed) {
            (Failed, Completed) | (Completed, Failed) => Conflicting,
            (Completed | Failed | Conflicting, _) | (InProgress, Pending) => self,
            _ => observed,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolReport {
    pub tool_call_id: String,
    pub status: ToolStatus,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingTool {
    pub permission: u64,
    pub tool_call_id: String,
}

impl std::fmt::Debug for WaitingTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaitingTool")
            .field("permission", &self.permission)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ToolReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolReport")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

pub(super) struct TurnTools {
    turn: Uuid,
    proof: [u8; 32],
    pub truncated: bool,
    pub reports: Vec<ToolReport>,
}

impl TurnTools {
    pub fn new(turn: Uuid, key: ControllerKey) -> Self {
        Self {
            turn,
            proof: Sha256::digest(key.0.as_bytes()).into(),
            truncated: false,
            reports: Vec::new(),
        }
    }

    pub fn verify(&self, turn: Uuid, key: ControllerKey) -> Result<(), Failure> {
        if self.turn != turn {
            return Err(Failure::WrongTurn);
        }
        if self.proof != <[u8; 32]>::from(Sha256::digest(key.0.as_bytes())) {
            return Err(Failure::NotController);
        }
        Ok(())
    }

    pub fn observe(&mut self, update: &SessionUpdate) {
        // Some adapters report a final result on the first call. Others send
        // partial updates that don't change the status at all.
        let (id, status) = match update {
            SessionUpdate::ToolCall(call) => (&call.tool_call_id, &call.status),
            SessionUpdate::ToolCallUpdate(update) => {
                let Some(status) = &update.fields.status else {
                    return;
                };
                (&update.tool_call_id, status)
            }
            _ => return,
        };
        let next = match status {
            ToolCallStatus::Pending => ToolStatus::Pending,
            ToolCallStatus::InProgress => ToolStatus::InProgress,
            ToolCallStatus::Completed => ToolStatus::Completed,
            ToolCallStatus::Failed => ToolStatus::Failed,
            _ => {
                self.truncated = true;
                return;
            }
        };
        let id = id.0.as_ref();
        if !valid_tool_id(id) {
            self.truncated = true;
        } else if let Some(existing) = self.reports.iter_mut().find(|row| row.tool_call_id == id) {
            existing.status = existing.status.merge(next);
        } else if self.reports.len() == MAX_TOOLS {
            self.truncated = true;
        } else {
            self.reports.push(ToolReport {
                tool_call_id: id.into(),
                status: next,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update(id: &str, status: &str) -> SessionUpdate {
        serde_json::from_value(json!({
            "sessionUpdate":"tool_call_update","toolCallId":id,"status":status,
            "rawOutput":"excluded"
        }))
        .unwrap()
    }

    #[test]
    fn preserves_terminal_states_and_marks_conflicting_reports() {
        let mut tools = TurnTools::new(Uuid::new_v4(), ControllerKey::generate());
        tools.observe(
            &serde_json::from_value(json!({
                "sessionUpdate":"tool_call","toolCallId":"a","title":"private","status":"completed"
            }))
            .unwrap(),
        );
        tools.observe(
            &serde_json::from_value(json!({
                "sessionUpdate":"tool_call_update","toolCallId":"b","title":"private"
            }))
            .unwrap(),
        );
        assert_eq!(tools.reports.len(), 1);
        tools.observe(&update("a", "in_progress"));
        assert_eq!(tools.reports[0].status, ToolStatus::Completed);
        tools.observe(&update("a", "failed"));
        tools.observe(&update("a", "completed"));
        tools.observe(&update("b", "in_progress"));
        tools.observe(&update("b", "pending"));
        tools.observe(&update("b", "in_progress"));
        assert_eq!(tools.reports.len(), 2);
        assert_eq!(tools.reports[0].status, ToolStatus::Conflicting);
        assert_eq!(tools.reports[1].status, ToolStatus::InProgress);
        assert!(!tools.truncated);
    }

    #[test]
    fn cap_still_accepts_results_for_known_tools() {
        let mut tools = TurnTools::new(Uuid::new_v4(), ControllerKey::generate());
        for i in 0..=MAX_TOOLS {
            tools.observe(&update(&i.to_string(), "pending"));
        }
        tools.observe(&update("0", "failed"));
        assert!(tools.truncated);
        assert_eq!(tools.reports.len(), MAX_TOOLS);
        assert_eq!(tools.reports[0].status, ToolStatus::Failed);
        let mut other = TurnTools::new(Uuid::new_v4(), ControllerKey::generate());
        other.observe(&update(&"x".repeat(MAX_ID_BYTES + 1), "completed"));
        assert!(other.truncated && other.reports.is_empty());
    }
}
