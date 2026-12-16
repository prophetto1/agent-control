// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/acp/acp_client/
// handshake.rs, connection/{mod,establish}.rs and session_identity.rs.
// AC limits each connection to one local session. See THIRD_PARTY.md.

//! Local, opt-in ACP v1 over stdio. No implicit session or authentication request.
//! Success at initialization establishes a protocol connection only.

mod list;
mod permissions;
mod process;
mod session;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use acp::schema::ProtocolVersion;
use acp::v1::ConnectionTo;
use acp::v1::schema::{
    ClientCapabilities, Implementation, InitializeRequest, InitializeResponse, LoadSessionRequest,
    NewSessionRequest, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SessionId, SessionNotification,
};
use acp::{Agent, ByteStreams, Client};
use agent_client_protocol as acp;
use process::Worker;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};
use tokio_util::task::AbortOnDropHandle;

pub use acp::v1::schema::{ContentBlock, SessionUpdate, StopReason, ToolCallStatus};
pub use list::{ListedSession, SessionListing};
pub use permissions::{
    PendingPermission, PermissionDecision, PermissionDetails, PermissionError, PermissionInbox,
    PermissionKind, PermissionLocation, PermissionOption,
};
pub use session::{AcpSession, SessionUpdates};
pub use tokio_util::sync::CancellationToken;

const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
type Result<T> = std::result::Result<T, AcpError>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AcpError {
    #[error("ACP requires an existing absolute working directory")]
    WorkingDirectory,
    #[error("ACP requires an installed, absolute executable")]
    Executable,
    #[error("could not start the local ACP adapter")]
    Spawn,
    #[error("failed to supervise the ACP process")]
    Job,
    #[error("ACP adapter exit unconfirmed")]
    Shutdown,
    #[error("ACP connection closed")]
    Disconnected,
    #[error("ACP timed out during {0}")]
    Timeout(&'static str),
    #[error("invalid or incompatible ACP v1 handshake")]
    InvalidHandshake,
    #[error("session/load unavailable on this connection")]
    LoadUnsupported,
    #[error("session/list unavailable on this connection")]
    ListUnsupported,
    #[error("session/list repeated a cursor")]
    CursorLoop,
    #[error("session/list returned conflicting directories for one ID")]
    AmbiguousSession,
    #[error("missing ACP session ID")]
    MissingId,
    #[error("ACP authentication required")]
    AuthenticationRequired,
    #[error("ACP request failed with code {0}")]
    Request(i32),
    #[error("turn cancelled before submission")]
    Cancelled,
    #[error("empty prompt or zero turn budget")]
    InvalidPrompt,
}

// Never echo agent-controlled errors, stderr, authentication data or paths.
impl From<acp::Error> for AcpError {
    fn from(error: acp::Error) -> Self {
        if error.code == acp::ErrorCode::AUTH_REQUIRED {
            Self::AuthenticationRequired
        } else if acp::is_connection_terminated(&error) || acp::is_incoming_transport_closed(&error)
        {
            Self::Disconnected
        } else {
            Self::Request(error.code.into())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub load_session: bool,
    pub close_session: bool,
    pub list_sessions: bool,
    pub auth_methods: usize,
}

fn build_initialize_request() -> InitializeRequest {
    // Only offer implemented capabilities. No host file access, terminals,
    // elicitation, or autonomous approvals.
    InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(ClientCapabilities::new())
        .client_info(
            Implementation::new("agent-control", env!("CARGO_PKG_VERSION")).title("Agent Control"),
        )
}

fn vet_initialize(init: InitializeResponse) -> Result<Capabilities> {
    if init.protocol_version != ProtocolVersion::V1 {
        return Err(AcpError::InvalidHandshake);
    }
    let session = init.agent_capabilities.session_capabilities;
    Ok(Capabilities {
        load_session: init.agent_capabilities.load_session,
        close_session: session.close.is_some(),
        list_sessions: session.list.is_some(),
        auth_methods: init.auth_methods.len(),
    })
}

/// An initialized adapter without a selected session. Consumed on new or load.
pub struct AcpClient {
    connection: ConnectionTo<Agent>,
    capabilities: Capabilities,
    cwd: PathBuf,
    driver: AbortOnDropHandle<()>,
    worker: Option<Worker>,
    route: watch::Sender<Route>,
    updates: Option<mpsc::Receiver<SessionNotification>>,
    permissions: PermissionInbox,
}

enum Route {
    Unassigned,
    Creating,
    Selected(SessionId),
}

impl Route {
    fn admits(&self, notification: &SessionNotification) -> bool {
        if matches!(notification.update, SessionUpdate::AgentThoughtChunk(_)) {
            return false;
        }
        match self {
            Self::Unassigned => false,
            // The new ID is not known yet. SessionUpdates checks the queue
            // against the actual ID before releasing any buffered messages.
            Self::Creating => true,
            Self::Selected(id) => id == &notification.session_id,
        }
    }
}

impl AcpClient {
    /// The host resolves trusted, local launch specs. No shell or implicit prompt.
    pub async fn launch(
        executable: &Path,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: &Path,
    ) -> Result<Self> {
        let (worker, write, read) = Worker::spawn(executable, args, env, cwd)?;
        let mut client = match Self::connect(write, read, cwd.to_owned()).await {
            Ok(client) => client,
            Err(error) => {
                worker.stop().await?;
                return Err(error);
            }
        };
        client.worker = Some(worker);
        Ok(client)
    }

    async fn connect(
        write: impl AsyncWrite + Send + Unpin + 'static,
        read: impl AsyncRead + Send + Unpin + 'static,
        cwd: PathBuf,
    ) -> Result<Self> {
        let transport = ByteStreams::new(write.compat_write(), read.compat());
        let (ready_tx, ready_rx) = oneshot::channel();
        let (route, current) = watch::channel(Route::Unassigned);
        // Buffer setup notifications, including replay during session/load.
        // Overflow fails the connection rather than dropping part of a turn.
        let (updates_tx, updates) = mpsc::channel(512);
        let permissions = PermissionInbox::default();
        let request_permissions = permissions.clone();
        let driver = AbortOnDropHandle::new(tokio::spawn(async move {
            let _ = Client
                .v1()
                .on_receive_notification(
                    move |notification: SessionNotification, _cx| {
                        let result = if !current.borrow().admits(&notification) {
                            Ok(())
                        } else {
                            match updates_tx.try_send(notification) {
                                Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => Ok(()),
                                Err(mpsc::error::TrySendError::Full(_)) => {
                                    Err(acp::Error::internal_error())
                                }
                            }
                        };
                        async move { result }
                    },
                    acp::on_receive_notification!(),
                )
                .on_receive_request(
                    async move |request: RequestPermissionRequest, responder, connection| {
                        if let Some(waiting) = request_permissions.park(request) {
                            // Like Empire, keep the human wait out of ACP dispatch.
                            connection.spawn(waiting.respond(responder))?;
                            Ok(())
                        } else {
                            responder.respond(RequestPermissionResponse::new(
                                RequestPermissionOutcome::Cancelled,
                            ))
                        }
                    },
                    acp::on_receive_request!(),
                )
                .connect_with(
                    transport,
                    move |connection: ConnectionTo<Agent>| async move {
                        let init = connection
                            .send_request(build_initialize_request())
                            .block_task()
                            .await
                            // The SDK can reject an incompatible response before
                            // it constructs the typed InitializeResponse.
                            .map_err(|err| match err.code {
                                acp::ErrorCode::INVALID_REQUEST => AcpError::InvalidHandshake,
                                _ => err.into(),
                            })
                            .and_then(vet_initialize);
                        if ready_tx
                            .send(init.map(|caps| (connection.clone(), caps)))
                            .is_ok()
                        {
                            connection.incoming_closed().await;
                        }
                        Ok(())
                    },
                )
                .await;
        }));
        let (connection, capabilities) = timeout(SETUP_TIMEOUT, ready_rx)
            .await
            .map_err(|_| AcpError::Timeout("initialize"))?
            .map_err(|_| AcpError::Disconnected)??;
        Ok(Self {
            connection,
            capabilities,
            cwd,
            driver,
            worker: None,
            route,
            updates: Some(updates),
            permissions,
        })
    }

    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    pub async fn new_session(self) -> Result<(AcpSession, SessionUpdates)> {
        let req = NewSessionRequest::new(self.cwd.clone());
        self.route.send_replace(Route::Creating);
        let response = timeout(
            SETUP_TIMEOUT,
            self.connection.send_request(req).block_task(),
        )
        .await
        .map_err(|_| AcpError::Timeout("session/new"))??;
        self.bind(response.session_id)
    }

    /// Never switch to a fresh session if the requested identity is unavailable.
    pub async fn load_session(self, id: &str) -> Result<(AcpSession, SessionUpdates)> {
        if !self.capabilities.load_session {
            return Err(AcpError::LoadUnsupported);
        }
        if !valid_id(id) {
            return Err(AcpError::MissingId);
        }
        // session/load can replay history before replying.
        let id = SessionId::from(id.to_owned());
        self.route.send_replace(Route::Selected(id.clone()));
        let req = LoadSessionRequest::new(id.clone(), self.cwd.clone());
        timeout(
            SETUP_TIMEOUT,
            self.connection.send_request(req).block_task(),
        )
        .await
        .map_err(|_| AcpError::Timeout("session/load"))??;
        self.bind(id)
    }

    fn bind(mut self, id: SessionId) -> Result<(AcpSession, SessionUpdates)> {
        if !valid_id(&id.0) {
            return Err(AcpError::MissingId);
        }
        self.route.send_replace(Route::Selected(id.clone()));
        let receiver = self.updates.take().ok_or(AcpError::Disconnected)?;
        Ok((
            AcpSession {
                id: id.clone(),
                client: Some(self),
            },
            SessionUpdates { id, receiver },
        ))
    }

    /// Stop a probe or release the local adapter after a session.
    pub async fn shutdown(self) -> Result<()> {
        self.driver.abort();
        let _ = self.driver.await;
        if let Some(worker) = self.worker {
            worker.stop().await?;
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.trim() == id && !id.chars().any(char::is_control)
}
