// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapts parked responders and exact advertised option selection from Agent of
// Empires cabc21ce9c28, src/acp/acp_client/{permission_handlers,pending}.rs.
// AC exposes only one-time choices within its one active local prompt.
use agent_client_protocol::{
    Error,
    v1::{
        Responder,
        schema::{
            PermissionOptionKind, RequestPermissionOutcome, RequestPermissionRequest,
            RequestPermissionResponse, SelectedPermissionOutcome, SessionId, ToolKind,
        },
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::oneshot,
    time::{Instant, sleep_until},
};
use tokio_util::sync::CancellationToken;

const MAX_PENDING: usize = 4;
const MAX_OPTIONS: usize = 16;
const MAX_DETAIL_BYTES: usize = 16 * 1024;
const LIFETIME: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    AllowOnce,
    RejectOnce,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub option_id: String,
    pub label: String,
    pub kind: PermissionKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionLocation {
    pub path: PathBuf,
    pub line: Option<u32>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionDetails {
    pub tool_call_id: String,
    pub title: String,
    pub kind: Option<ToolKind>,
    pub locations: Vec<PermissionLocation>,
    pub raw_input: Option<serde_json::Value>,
    pub options: Vec<PermissionOption>,
}

impl std::fmt::Debug for PermissionDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PermissionDetails").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "selection", rename_all = "snake_case", deny_unknown_fields)]
pub enum PermissionDecision {
    Select { option_id: String },
    Cancel {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingPermission {
    pub request: u64,
    pub remaining_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionError {
    Unavailable,
    InvalidOption,
}

struct Pending {
    detail: PermissionDetails,
    expires: Instant,
    answer: oneshot::Sender<RequestPermissionOutcome>,
}

impl Pending {
    fn remaining(&self, now: Instant) -> Option<u64> {
        (self.expires > now && !self.answer.is_closed())
            .then(|| self.expires.duration_since(now).as_millis().max(1) as u64)
    }
}

struct Active {
    session: SessionId,
    closed: CancellationToken,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    pending: BTreeMap<u64, Pending>,
    last_id: u64,
}

/// Scoped to one ACP connection. The host decides which callers may use it.
#[derive(Clone, Default)]
pub struct PermissionInbox(Arc<Mutex<State>>);

impl PermissionInbox {
    pub(super) fn begin(&self, session: SessionId, cancel: &CancellationToken) -> Turn {
        let mut state = self.0.lock().unwrap();
        debug_assert!(state.active.is_none());
        state.active = Some(Active {
            session,
            closed: cancel.child_token(),
        });
        Turn {
            inbox: self.clone(),
        }
    }

    pub(super) fn park(&self, request: RequestPermissionRequest) -> Option<Waiting> {
        let mut state = self.0.lock().unwrap();
        let closed = state
            .active
            .as_ref()
            .filter(|active| active.session == request.session_id && !active.closed.is_cancelled())?
            .closed
            .clone();
        let now = Instant::now();
        state
            .pending
            .retain(|_, value| value.remaining(now).is_some());
        if state.pending.len() >= MAX_PENDING {
            return None;
        }
        let detail = details(request)?;
        let id = state.last_id.checked_add(1)?;
        state.last_id = id;
        let expires = now + LIFETIME;
        let (answer, receiver) = oneshot::channel();
        state.pending.insert(
            id,
            Pending {
                detail,
                expires,
                answer,
            },
        );
        Some(Waiting {
            inbox: self.clone(),
            id,
            expires,
            closed,
            receiver,
        })
    }

    pub fn list(&self) -> Vec<PendingPermission> {
        self.pending(|request, remaining_ms, _| PendingPermission {
            request,
            remaining_ms,
        })
    }

    /// For the controller's status view only. A request can precede any tool update.
    pub fn pending_tools(&self) -> Vec<(u64, String)> {
        self.pending(|request, _, detail| (request, detail.tool_call_id.clone()))
    }

    fn pending<T>(&self, map: impl Fn(u64, u64, &PermissionDetails) -> T) -> Vec<T> {
        let state = self.0.lock().unwrap();
        if !active(&state) {
            return Vec::new();
        }
        let now = Instant::now();
        state
            .pending
            .iter()
            .filter_map(|(&request, item)| Some(map(request, item.remaining(now)?, &item.detail)))
            .collect()
    }

    pub fn inspect(&self, request: u64) -> Option<(PendingPermission, PermissionDetails)> {
        let state = self.0.lock().unwrap();
        if !active(&state) {
            return None;
        }
        let item = state.pending.get(&request)?;
        let remaining_ms = item.remaining(Instant::now())?;
        Some((
            PendingPermission {
                request,
                remaining_ms,
            },
            item.detail.clone(),
        ))
    }

    pub fn resolve(
        &self,
        request: u64,
        decision: PermissionDecision,
    ) -> Result<(), PermissionError> {
        let mut state = self.0.lock().unwrap();
        if !active(&state) {
            return Err(PermissionError::Unavailable);
        }
        let item = state
            .pending
            .get(&request)
            .ok_or(PermissionError::Unavailable)?;
        item.remaining(Instant::now())
            .ok_or(PermissionError::Unavailable)?;
        let outcome = match decision {
            PermissionDecision::Select { option_id } => {
                if !item
                    .detail
                    .options
                    .iter()
                    .any(|option| option.option_id == option_id)
                {
                    return Err(PermissionError::InvalidOption);
                }
                RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option_id))
            }
            PermissionDecision::Cancel {} => RequestPermissionOutcome::Cancelled,
        };
        let item = state.pending.remove(&request).unwrap();
        item.answer
            .send(outcome)
            .map_err(|_| PermissionError::Unavailable)
    }
}

fn active(state: &State) -> bool {
    state
        .active
        .as_ref()
        .is_some_and(|turn| !turn.closed.is_cancelled())
}

fn details(request: RequestPermissionRequest) -> Option<PermissionDetails> {
    if request.options.len() > MAX_OPTIONS || request.tool_call.tool_call_id.0.trim().is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut options = Vec::new();
    for option in &request.options {
        let id = option.option_id.0.as_ref();
        if id.trim().is_empty()
            || id.len() > 256
            || id.chars().any(char::is_control)
            || !seen.insert(id)
        {
            return None;
        }
        let kind = match option.kind {
            PermissionOptionKind::AllowOnce => PermissionKind::AllowOnce,
            PermissionOptionKind::RejectOnce => PermissionKind::RejectOnce,
            _ => continue,
        };
        options.push(PermissionOption {
            option_id: id.into(),
            label: option.name.clone(),
            kind,
        });
    }
    if options.is_empty() {
        return None;
    }
    let call = request.tool_call;
    let fields = call.fields;
    let detail = PermissionDetails {
        tool_call_id: call.tool_call_id.0.to_string(),
        title: fields
            .title
            .or(fields.name)
            .unwrap_or_else(|| "Tool request".into()),
        kind: fields.kind,
        locations: fields
            .locations
            .unwrap_or_default()
            .into_iter()
            .map(|location| PermissionLocation {
                path: location.path,
                line: location.line,
            })
            .collect(),
        raw_input: fields.raw_input,
        options,
    };
    (serde_json::to_vec(&detail).ok()?.len() <= MAX_DETAIL_BYTES).then_some(detail)
}

pub(super) struct Turn {
    inbox: PermissionInbox,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.inbox.0.lock().unwrap();
        if let Some(active) = state.active.take() {
            active.closed.cancel();
        }
        state.pending.clear();
    }
}

pub(super) struct Waiting {
    inbox: PermissionInbox,
    id: u64,
    expires: Instant,
    closed: CancellationToken,
    receiver: oneshot::Receiver<RequestPermissionOutcome>,
}

impl Waiting {
    pub(super) async fn respond(
        mut self,
        responder: Responder<RequestPermissionResponse>,
    ) -> Result<(), Error> {
        let outcome = tokio::select! {
            biased;
            _ = self.closed.cancelled() => RequestPermissionOutcome::Cancelled,
            _ = sleep_until(self.expires) => RequestPermissionOutcome::Cancelled,
            result = &mut self.receiver => result.unwrap_or(RequestPermissionOutcome::Cancelled),
        };
        // Send the response while the turn cannot end under the inbox lock.
        let _state = self.inbox.0.lock().unwrap();
        let outcome = if self.closed.is_cancelled() || Instant::now() >= self.expires {
            RequestPermissionOutcome::Cancelled
        } else {
            outcome
        };
        responder.respond(RequestPermissionResponse::new(outcome))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.inbox.0.lock().unwrap().pending.remove(&self.id);
    }
}
