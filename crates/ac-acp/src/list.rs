// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/acp/acp_client/list.rs.
// AC owns the connection and keeps list and load capabilities separate.
// See THIRD_PARTY.md.

use crate::{AcpClient, AcpError, Result, valid_id};
use agent_client_protocol::v1::schema::ListSessionsRequest;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;
use tokio::time::timeout;

const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_PAGES: usize = 16;
const MAX_SESSIONS: usize = 256;

/// Private display metadata, never launch parameters or authorization.
pub struct ListedSession {
    pub id: String,
    pub cwd: PathBuf,
    pub title: Option<String>,
    pub updated_at: Option<String>,
}

pub struct SessionListing {
    pub sessions: Vec<ListedSession>,
    pub truncated: bool,
    pub can_load: bool,
}

impl AcpClient {
    /// Consume an initialized, unbound connection. No session is opened or closed.
    pub async fn list_sessions(self) -> Result<SessionListing> {
        let result = timeout(LIST_TIMEOUT, self.list_pages()).await;
        self.shutdown().await?;
        result.map_err(|_| AcpError::Timeout("session/list"))?
    }

    async fn list_pages(&self) -> Result<SessionListing> {
        if !self.capabilities.list_sessions {
            return Err(AcpError::ListUnsupported);
        }

        let mut listing = SessionListing {
            sessions: Vec::new(),
            truncated: false,
            can_load: self.capabilities.load_session,
        };
        let mut cursor = None;
        let mut cursors = HashSet::new();
        let mut seen = HashMap::<String, usize>::new();
        for _ in 0..MAX_PAGES {
            let page = timeout(
                PAGE_TIMEOUT,
                self.connection
                    .send_request(ListSessionsRequest::new().cursor(cursor.take()))
                    .block_task(),
            )
            .await
            .map_err(|_| AcpError::Timeout("session/list"))??;
            for info in page.sessions {
                let id = info.session_id.0.to_string();
                if !valid_id(&id) {
                    return Err(AcpError::MissingId);
                }
                if let Some(&index) = seen.get(&id) {
                    if listing.sessions[index].cwd != info.cwd {
                        return Err(AcpError::AmbiguousSession);
                    }
                    continue;
                }
                if listing.sessions.len() == MAX_SESSIONS {
                    listing.truncated = true;
                    return Ok(listing);
                }
                seen.insert(id.clone(), listing.sessions.len());
                listing.sessions.push(ListedSession {
                    id,
                    cwd: info.cwd,
                    title: info.title,
                    updated_at: info.updated_at,
                });
            }
            let Some(next) = page.next_cursor else {
                return Ok(listing);
            };
            if !cursors.insert(next.clone()) {
                return Err(AcpError::CursorLoop);
            }
            if listing.sessions.len() == MAX_SESSIONS {
                break;
            }
            cursor = Some(next);
        }
        listing.truncated = true;
        Ok(listing)
    }
}
