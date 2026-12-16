//! Live ACP sessions share the Windows host with terminals. Client requests
//! never own the in-flight prompt or the single notification receiver.
use crate::{
    ControllerKey, Failure, PermissionDecision, Reply, WaitingTool,
    tools::{TurnTools, valid_tool_id},
};
use ac_adapters::{
    acp::{
        AcpError, CancellationToken, ContentBlock, PermissionError, PermissionInbox, SessionUpdate,
        SessionUpdates, StopReason,
    },
    control::{Input, Outcome, Session},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

const MAX_EVENTS: usize = 1024;
const MAX_TEXT: usize = 128 * 1024;
const TURN_LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    /// Address this live activation, never an adapter-supplied string or PID.
    pub session: Uuid,
    pub profile: String,
    pub remote_id: String,
    pub active: Option<Uuid>,
    pub interrupted: bool,
    pub closing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub session: Uuid,
    pub turn: Uuid,
    pub permission: u64,
    pub profile: String,
    pub remaining_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub sequence: u64,
    pub turn: Uuid,
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Prompt { text: String },
    Assistant { text: String },
    End { reason: String },
    Interrupted,
}

impl Event {
    fn bytes(&self) -> usize {
        match self {
            Self::Prompt { text } | Self::Assistant { text } => text.len(),
            _ => 0,
        }
    }
}

#[derive(Default)]
struct Log {
    lines: VecDeque<Line>,
    text: usize,
    next: u64,
}

impl Log {
    fn record(&mut self, turn: Uuid, event: Event) {
        self.text += event.bytes();
        self.lines.push_back(Line {
            sequence: self.next,
            turn,
            event,
        });
        self.next += 1;
        while self.lines.len() > MAX_EVENTS || self.text > MAX_TEXT {
            self.text -= self.lines.pop_front().unwrap().event.bytes();
        }
    }

    fn read(&self, conversation: Conversation, cursor: u64) -> Reply {
        let first = self.next - self.lines.len() as u64;
        let gap = !(first..=self.next).contains(&cursor);
        let start = if gap { 0 } else { (cursor - first) as usize };
        Reply::Transcript {
            conversation,
            events: self.lines.range(start..).cloned().collect(),
            end: self.next,
            gap,
        }
    }
}

struct State {
    info: Conversation,
    log: Log,
    cancel: Option<CancellationToken>,
    tools: Option<TurnTools>,
}

impl State {
    fn verify_controller(&self, turn: Uuid, key: ControllerKey) -> Result<(), Failure> {
        if self.info.active != Some(turn) {
            return Err(Failure::WrongTurn);
        }
        self.tools
            .as_ref()
            .ok_or(Failure::NotController)?
            .verify(turn, key)
    }

    fn permission(&self, turn: Uuid, permission: u64, remaining_ms: u64) -> PermissionRequest {
        PermissionRequest {
            session: self.info.session,
            turn,
            permission,
            profile: self.info.profile.clone(),
            remaining_ms,
        }
    }
}

enum Command {
    Prompt(Uuid, String, CancellationToken, bool),
    Close(oneshot::Sender<Reply>),
}

pub(super) struct Chat {
    state: Arc<Mutex<State>>,
    permissions: PermissionInbox,
    tx: mpsc::Sender<Command>,
}

impl Chat {
    pub fn spawn(mut session: Session) -> Result<Self, Failure> {
        // Keep the full 128-session listing inside the pipe's response bound.
        if session.key().id().len() > 1024 {
            return Err(Failure::LaunchFailed);
        }
        let updates = session.take_updates().map_err(|_| Failure::LaunchFailed)?;
        let permissions = session
            .permission_inbox()
            .map_err(|_| Failure::LaunchFailed)?;
        let info = Conversation {
            session: Uuid::new_v4(),
            profile: session.key().profile().to_string(),
            remote_id: session.key().id().to_string(),
            active: None,
            interrupted: false,
            closing: false,
        };
        let state = Arc::new(Mutex::new(State {
            info,
            log: Log::default(),
            cancel: None,
            tools: None,
        }));
        let (tx, rx) = mpsc::channel(1);
        let monitor = state.clone();
        tokio::spawn(async move {
            let closed = tokio::spawn(run(session, updates, rx, monitor.clone())).await;
            if !matches!(closed, Ok(true)) {
                let mut state = monitor.lock().unwrap();
                state.info.interrupted = true;
                if let Some(turn) = state.info.active.take() {
                    state.log.record(turn, Event::Interrupted);
                }
                state.cancel = None;
            }
        });
        Ok(Self {
            state,
            permissions,
            tx,
        })
    }

    pub fn info(&self) -> Conversation {
        self.state.lock().unwrap().info.clone()
    }

    pub fn read(&self, cursor: u64) -> Reply {
        let state = self.state.lock().unwrap();
        state.log.read(state.info.clone(), cursor)
    }

    pub fn prompt(&self, turn: Uuid, text: String, controller: Option<ControllerKey>) -> Reply {
        if text.trim().is_empty()
            || text.contains('\0')
            || text.len() > 16384
            || controller.is_some_and(|key| !key.is_valid())
        {
            return Failure::BadRequest.into();
        }
        let mut state = self.state.lock().unwrap();
        if state.info.interrupted {
            return Failure::Interrupted.into();
        }
        if state.info.closing || state.info.active.is_some() {
            return Failure::Busy.into();
        }
        let cancel = CancellationToken::new();
        if self
            .tx
            .try_send(Command::Prompt(
                turn,
                text.clone(),
                cancel.clone(),
                controller.is_some(),
            ))
            .is_err()
        {
            return Failure::Interrupted.into();
        }
        state.log.record(turn, Event::Prompt { text });
        state.info.active = Some(turn);
        state.cancel = Some(cancel);
        // Retain only a digest for this turn. The snapshot remains readable
        // after a fast reply, until the next accepted prompt replaces it.
        state.tools = controller.map(|key| TurnTools::new(turn, key));
        Reply::TurnAccepted { turn }
    }

    pub fn tools(&self, turn: Uuid, key: ControllerKey) -> Reply {
        let state = self.state.lock().unwrap();
        let Some(snapshot) = state.tools.as_ref() else {
            return Failure::WrongTurn.into();
        };
        if let Err(reason) = snapshot.verify(turn, key) {
            return reason.into();
        }
        // An adapter may report in_progress before it asks for permission.
        // Keep both facts and never infer that the action has executed.
        let mut truncated = snapshot.truncated;
        let mut waiting = Vec::new();
        for (permission, tool_call_id) in self.permissions.pending_tools() {
            if valid_tool_id(&tool_call_id) {
                waiting.push(WaitingTool {
                    permission,
                    tool_call_id,
                });
            } else {
                truncated = true;
            }
        }
        Reply::ToolActivity {
            session: state.info.session,
            turn,
            active: state.info.active == Some(turn),
            interrupted: state.info.interrupted,
            truncated,
            tools: snapshot.reports.clone(),
            waiting,
        }
    }

    pub fn pending_permissions(&self) -> Vec<PermissionRequest> {
        let state = self.state.lock().unwrap();
        let Some(turn) = state.info.active.filter(|_| state.tools.is_some()) else {
            return Vec::new();
        };
        self.permissions
            .list()
            .into_iter()
            .map(|item| state.permission(turn, item.request, item.remaining_ms))
            .collect()
    }

    pub fn inspect_permission(&self, turn: Uuid, permission: u64, key: ControllerKey) -> Reply {
        let state = self.state.lock().unwrap();
        if let Err(reason) = state.verify_controller(turn, key) {
            return reason.into();
        }
        let Some((item, details)) = self.permissions.inspect(permission) else {
            return Failure::UnknownPermission.into();
        };
        Reply::PermissionDetails {
            request: state.permission(turn, permission, item.remaining_ms),
            details: Box::new(details),
        }
    }

    pub fn resolve_permission(
        &self,
        turn: Uuid,
        permission: u64,
        key: ControllerKey,
        decision: PermissionDecision,
    ) -> Reply {
        let state = self.state.lock().unwrap();
        if let Err(reason) = state.verify_controller(turn, key) {
            return reason.into();
        }
        match self.permissions.resolve(permission, decision) {
            Ok(()) => Reply::PermissionAccepted { permission },
            Err(PermissionError::InvalidOption) => Failure::InvalidPermissionOption.into(),
            Err(PermissionError::Unavailable) => Failure::UnknownPermission.into(),
        }
    }

    pub fn cancel(&self, turn: Uuid) -> Reply {
        let state = self.state.lock().unwrap();
        if state.info.active != Some(turn) {
            return Failure::WrongTurn.into();
        }
        if let Some(token) = &state.cancel {
            token.cancel();
        }
        Reply::CancellationRequested { turn }
    }

    // Reserve the only close before the registry admits the operation.
    pub fn reserve_close(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.info.closing || state.info.active.is_some() {
            return false;
        }
        state.info.closing = true;
        true
    }

    pub fn close(&self) -> oneshot::Receiver<Reply> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.try_send(Command::Close(tx));
        rx
    }
}

async fn run(
    mut session: Session,
    mut updates: SessionUpdates,
    mut rx: mpsc::Receiver<Command>,
    state: Arc<Mutex<State>>,
) -> bool {
    loop {
        let command = tokio::select! {
            update = updates.next() => {
                // Idle notifications are never the next turn's reply.
                if update.is_none() { return false; }
                continue;
            }
            command = rx.recv() => command,
        };
        match command {
            Some(Command::Close(reply)) => {
                let result = match session.close().await {
                    Ok(()) => Reply::Stopped,
                    Err(_) => Failure::OutcomeUnknown.into(),
                };
                let _ = reply.send(result);
                return true;
            }
            Some(Command::Prompt(turn, text, cancel, interactive)) => {
                let input = if interactive {
                    Input::InteractiveTurn {
                        text: &text,
                        cancel,
                        budget: TURN_LIMIT,
                    }
                } else {
                    Input::Turn {
                        text: &text,
                        cancel,
                        budget: TURN_LIMIT,
                    }
                };
                let result = session.submit(input);
                tokio::pin!(result);
                let reason = loop {
                    tokio::select! {
                        biased;
                        update = updates.next() => match update {
                            Some(SessionUpdate::AgentMessageChunk(chunk)) => {
                                if let ContentBlock::Text(message) = chunk.content {
                                    state.lock().unwrap().log.record(turn, Event::Assistant { text: message.text });
                                }
                            }
                            Some(update @ (SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_))) if interactive => {
                                if let Some(tools) = &mut state.lock().unwrap().tools {
                                    tools.observe(&update);
                                }
                            }
                            Some(_) => {}
                            None => return false,
                        },
                        ended = &mut result => break match ended {
                            Ok(Outcome::TurnEnded(StopReason::EndTurn)) => "end_turn",
                            Ok(Outcome::TurnEnded(StopReason::Cancelled)) => "cancelled",
                            Ok(Outcome::TurnEnded(StopReason::MaxTokens)) => "max_tokens",
                            Ok(Outcome::TurnEnded(StopReason::MaxTurnRequests)) => "max_turn_requests",
                            Ok(Outcome::TurnEnded(StopReason::Refusal)) => "refusal",
                            Ok(Outcome::TurnEnded(_)) => "other",
                            Err(e) if matches!(e.downcast_ref::<AcpError>(), Some(AcpError::Cancelled)) => "cancelled_before_send",
                            _ => return false,
                        },
                    }
                };
                let mut view = state.lock().unwrap();
                view.log.record(
                    turn,
                    Event::End {
                        reason: reason.into(),
                    },
                );
                view.info.active = None;
                view.cancel = None;
            }
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_bounds_memory_and_marks_lost_output() {
        let mut log = Log::default();
        let turn = Uuid::new_v4();
        let info = Conversation {
            session: Uuid::new_v4(),
            profile: "test".into(),
            remote_id: "remote".into(),
            active: None,
            interrupted: false,
            closing: false,
        };
        log.record(
            turn,
            Event::Assistant {
                text: "x".repeat(MAX_TEXT),
            },
        );
        log.record(turn, Event::Assistant { text: "y".into() });
        let Reply::Transcript {
            events, end, gap, ..
        } = log.read(info.clone(), 0)
        else {
            panic!()
        };
        assert!(gap);
        assert_eq!((events.len(), end, events[0].sequence), (1, 2, 1));
        assert!(
            matches!(log.read(info.clone(),2),Reply::Transcript{gap:false,events,..} if events.is_empty())
        );
        assert!(matches!(
            log.read(info, 3),
            Reply::Transcript { gap: true, .. }
        ));
    }
}
