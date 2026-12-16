// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/acp/acp_client/
// connection/prompt.rs, session_identity.rs and close.rs. See THIRD_PARTY.md.
// AC scopes the stream to one exact ID and never retries an unknown turn.

use crate::{
    AcpClient, AcpError, CancellationToken, PermissionInbox, Result, SessionUpdate, StopReason,
};
use agent_client_protocol::v1::schema::{
    CancelNotification, CloseSessionRequest, ContentBlock, PromptRequest, SessionId,
    SessionNotification, TextContent,
};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::timeout;

const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const CANCEL_ESCALATION_GRACE: Duration = Duration::from_secs(10);

/// Drain concurrently while prompting, or drop explicitly for a headless caller.
pub struct SessionUpdates {
    pub(super) id: SessionId,
    pub(super) receiver: mpsc::Receiver<SessionNotification>,
}

impl SessionUpdates {
    /// A new session's ID is only known after the response. Check notifications
    /// held during establishment and those received afterwards the same way.
    pub async fn next(&mut self) -> Option<SessionUpdate> {
        while let Some(notification) = self.receiver.recv().await {
            if notification.session_id == self.id {
                return Some(notification.update);
            }
        }
        None
    }
}

pub struct AcpSession {
    pub(super) id: SessionId,
    pub(super) client: Option<AcpClient>,
}

impl AcpSession {
    pub fn id(&self) -> &str {
        &self.id.0
    }

    /// Submit one explicitly authorized turn. No retry, no implicit approval.
    /// If the caller abandons this future after submission, dropping the
    /// in-flight client also tears down its worker. A second send cannot race it.
    pub async fn prompt(
        &mut self,
        text: &str,
        cancel: CancellationToken,
        budget: Duration,
    ) -> Result<StopReason> {
        self.prompt_impl(text, cancel, budget, false).await
    }

    /// Opt in to operator decisions for this turn. Unattended prompts stay closed.
    pub async fn prompt_interactive(
        &mut self,
        text: &str,
        cancel: CancellationToken,
        budget: Duration,
    ) -> Result<StopReason> {
        self.prompt_impl(text, cancel, budget, true).await
    }

    pub fn permission_inbox(&self) -> Result<PermissionInbox> {
        self.client
            .as_ref()
            .map(|client| client.permissions.clone())
            .ok_or(AcpError::Disconnected)
    }

    async fn prompt_impl(
        &mut self,
        text: &str,
        cancel: CancellationToken,
        budget: Duration,
        interactive: bool,
    ) -> Result<StopReason> {
        if text.trim().is_empty() || budget.is_zero() {
            return Err(AcpError::InvalidPrompt);
        }
        if cancel.is_cancelled() {
            return Err(AcpError::Cancelled);
        }
        let client = self.client.take().ok_or(AcpError::Disconnected)?;
        let mut permissions =
            interactive.then(|| client.permissions.begin(self.id.clone(), &cancel));
        let blocks = vec![ContentBlock::Text(TextContent::new(text.to_owned()))];
        let request = PromptRequest::new(self.id.clone(), blocks);
        let reply = client.connection.send_request(request).block_task();
        tokio::pin!(reply);
        let response = tokio::select! {
            biased;
            result = &mut reply => result?,
            _ = async {
                let _ = timeout(budget, cancel.cancelled()).await;
            } => {
                drop(permissions.take());
                client.connection.send_notification(CancelNotification::new(self.id.clone()))?;
                // A cancellation request alone proves no outcome. Await the
                // original request's actual stop reason, even if it won the race.
                timeout(CANCEL_ESCALATION_GRACE, &mut reply).await
                    .map_err(|_| AcpError::Timeout("session/cancel"))??
            }
        };
        drop(permissions);
        self.client = Some(client);
        Ok(response.stop_reason)
    }

    /// Release a session when advertised. Never delete the agent's history.
    pub async fn close(mut self) -> Result<()> {
        let client = self.client.take().ok_or(AcpError::Disconnected)?;
        let result = if client.capabilities.close_session {
            let sent = client
                .connection
                .send_request(CloseSessionRequest::new(self.id));
            match timeout(CLOSE_TIMEOUT, sent.block_task()).await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) if e.code == agent_client_protocol::ErrorCode::METHOD_NOT_FOUND => {
                    Ok(())
                }
                Ok(Err(e)) => Err(e.into()),
                Err(_) => Err(AcpError::Timeout("session/close")),
            }
        } else {
            Ok(())
        };
        client.shutdown().await?;
        result
    }
}
