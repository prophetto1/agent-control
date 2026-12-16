//! Hermes Gateway WebSocket transport.
//!
//! Read path: `session.active_list` + `session.transcript` on one connection.
//! It never calls `session.resume`, so it never attaches a viewer.
//! Send path: a separate short-lived connection that advertises
//! `client.capabilities`, resumes the target, submits, and closes.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::Error;
use crate::model::{
    Family, Receipt, ReceiptStatus, SessionRow, SessionStatus, StatusSource, TranscriptRow,
};

const RPC_TIMEOUT: Duration = Duration::from_secs(20);
const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// A CLI that hangs must not stall the poller or a send forever.
const ATTACH_TIMEOUT: Duration = Duration::from_secs(30);

/// Parsed output of `hermes gateway attach --json`.
///
/// The ticket authorizes **one** WebSocket connection. Mint a fresh
/// `AttachInfo` for every connection (read connection, send connection,
/// reconnect). `ticket` is a credential: never log it or put it in a row.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AttachInfo {
    pub url: String,
    #[serde(default)]
    pub protocols: Vec<String>,
    #[serde(default)]
    pub ticket: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
}

impl AttachInfo {
    /// The ticket appears as the second WebSocket subprotocol.
    pub fn ticket_protocol(&self) -> Option<&str> {
        self.protocols
            .iter()
            .find(|p| p.starts_with("hermes-gateway-ticket."))
            .map(String::as_str)
    }
}

/// Mint attach information by running the Hermes CLI.
pub async fn attach_with(bin: &str) -> Result<AttachInfo, Error> {
    attach_with_timeout(bin, ATTACH_TIMEOUT).await
}

/// Mint attach information with an explicit timeout. The child is killed when
/// the timeout fires, so a hung CLI cannot stall the caller.
pub async fn attach_with_timeout(bin: &str, timeout: Duration) -> Result<AttachInfo, Error> {
    let out = tokio::time::timeout(
        timeout,
        crate::native_command(bin)
            .args(["gateway", "attach", "--json"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| Error::Timeout("hermes gateway attach"))??;
    if !out.status.success() {
        return Err(Error::Process {
            command: format!("{bin} gateway attach"),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    let info: AttachInfo = serde_json::from_slice(&out.stdout)?;
    if info.url.is_empty() {
        return Err(Error::Protocol(format!(
            "attach returned no url (state {:?})",
            info.state
        )));
    }
    Ok(info)
}

/// Convenience wrapper for the default `hermes` binary on PATH.
pub async fn attach() -> Result<AttachInfo, Error> {
    attach_with("hermes").await
}

/// A live gateway WebSocket.
pub struct HermesClient {
    ws: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    next_id: u64,
    notifications: Option<std::collections::VecDeque<Value>>,
}

impl HermesClient {
    /// Connect with the attached protocols and wait for `gateway.ready`.
    pub async fn connect(info: &AttachInfo) -> Result<Self, Error> {
        let mut request = info
            .url
            .clone()
            .into_client_request()
            .map_err(|e| Error::Http(e.to_string()))?;
        if !info.protocols.is_empty() {
            let joined = info.protocols.join(", ");
            request.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                HeaderValue::from_str(&joined).map_err(|e| Error::Http(e.to_string()))?,
            );
        }
        let (ws, _resp) = connect_async(request)
            .await
            .map_err(|e| Error::Ws(e.to_string()))?;
        let mut client = Self {
            ws,
            next_id: 0,
            notifications: None,
        };
        client.wait_ready().await?;
        Ok(client)
    }

    async fn wait_ready(&mut self) -> Result<(), Error> {
        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout("gateway.ready"));
            }
            match tokio::time::timeout(remaining, self.ws.next()).await {
                Err(_) => return Err(Error::Timeout("gateway.ready")),
                Ok(None) => {
                    return Err(Error::Protocol(
                        "gateway closed before gateway.ready".into(),
                    ));
                }
                Ok(Some(Err(e))) => return Err(Error::Ws(e.to_string())),
                Ok(Some(Ok(msg))) => {
                    if let Some(value) = message_json(&msg)
                        && value.get("method").and_then(Value::as_str) == Some("event")
                        && value["params"]["type"].as_str() == Some("gateway.ready")
                    {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// JSON-RPC request, ignoring interleaved events and server requests.
    pub async fn rpc(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.ws
            .send(Message::Text(payload.to_string().into()))
            .await
            .map_err(|e| Error::Ws(e.to_string()))?;

        let deadline = Instant::now() + RPC_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout("rpc reply"));
            }
            let msg = match tokio::time::timeout(remaining, self.ws.next()).await {
                Err(_) => return Err(Error::Timeout("rpc reply")),
                Ok(None) => return Err(Error::Protocol("gateway closed during rpc".into())),
                Ok(Some(Err(e))) => return Err(Error::Ws(e.to_string())),
                Ok(Some(Ok(msg))) => msg,
            };
            let Some(value) = message_json(&msg) else {
                continue;
            };
            if value.get("method").is_some()
                || value.get("id").and_then(Value::as_i64) != Some(id as i64)
            {
                if value["method"] == "event"
                    && let Some(events) = &mut self.notifications
                {
                    if events.len() >= 1024 {
                        return Err(Error::Protocol(
                            "controlled turn event buffer overflow".into(),
                        ));
                    }
                    events.push_back(value["params"].clone());
                }
                continue;
            }
            if let Some(err) = value.get("error") {
                return Err(Error::Rpc {
                    method: method.to_string(),
                    code: err.get("code").and_then(Value::as_i64),
                    message: err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown rpc error")
                        .to_string(),
                });
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    /// Enable buffering when this connection owns a bounded turn.
    pub fn capture_turn_events(&mut self) {
        self.notifications = Some(std::collections::VecDeque::new());
    }

    /// Return the next runtime event, including any that preceded an RPC reply.
    pub async fn next_turn_event(&mut self, wait: Duration) -> Result<Option<Value>, Error> {
        if let Some(event) = self
            .notifications
            .as_mut()
            .and_then(|events| events.pop_front())
        {
            return Ok(Some(event));
        }
        tokio::time::timeout(wait, async {
            while let Some(frame) = self.ws.next().await {
                let frame = frame.map_err(|error| Error::Ws(error.to_string()))?;
                if let Some(value) = message_json(&frame)
                    && value["method"] == "event"
                {
                    return Ok(Some(value["params"].clone()));
                }
            }
            Err(Error::Protocol(
                "gateway closed during the controlled turn".into(),
            ))
        })
        .await
        .unwrap_or(Ok(None))
    }

    /// Read-only live session list.
    pub async fn list_sessions(&mut self) -> Result<Vec<SessionRow>, Error> {
        let result = self.rpc("session.active_list", json!({})).await?;
        Ok(normalize_sessions(&result))
    }

    /// Read-only transcript tail. Never attaches a viewer.
    pub async fn transcript(
        &mut self,
        session_id: &str,
        limit: u32,
    ) -> Result<Vec<TranscriptRow>, Error> {
        let result = self
            .rpc(
                "session.transcript",
                json!({
                    "session_id": session_id,
                    "limit": limit,
                    "order": "latest",
                }),
            )
            .await?;
        check_session(&result, session_id)?;
        Ok(normalize_transcript(&result))
    }

    pub async fn close(mut self) -> Result<(), Error> {
        let _ = self.ws.close(None).await;
        Ok(())
    }
}

// Some Gateway versions omit the echo. A conflicting echo is never safe
// to display under the selected session or to follow with a submit.
fn check_session(result: &Value, expected: &str) -> Result<(), Error> {
    for actual in [
        result.get("session_id"),
        result["ref"].get("session_id"),
        result["handle"]["ref"].get("session_id"),
    ]
    .into_iter()
    .flatten()
    {
        if actual.as_str() != Some(expected) {
            return Err(Error::Protocol("gateway session identity mismatch".into()));
        }
    }
    Ok(())
}

/// Short-lived send: capabilities -> resume -> submit -> close.
///
/// `info` must be freshly minted for this connection; a ticket is single-use.
pub async fn send_message(
    info: &AttachInfo,
    session_id: &str,
    text: &str,
) -> Result<Receipt, Error> {
    let mut client = HermesClient::connect(info).await?;
    let submission_id = uuid::Uuid::new_v4().to_string();
    let outcome = async {
        client
            .rpc("client.capabilities", json!({ "server_requests": true }))
            .await?;
        let resumed = client
            .rpc("session.resume", json!({ "session_id": session_id }))
            .await?;
        check_session(&resumed, session_id)?;
        let result = client
            .rpc(
                "prompt.submit",
                json!({
                    "session_id": session_id,
                    "submission_id": submission_id,
                    "text": text,
                }),
            )
            .await?;
        Ok::<Value, Error>(result)
    }
    .await;
    let _ = client.close().await;

    admission(&outcome?, session_id)
}

fn admission(result: &Value, session_id: &str) -> Result<Receipt, Error> {
    check_session(result, session_id)?;
    // submission_id is only our correlation token. The gateway can also
    // acknowledge a voice stop without admitting any message.
    let unconfirmed = || {
        Error::Protocol("Hermes admission unconfirmed. Check the session before retrying".into())
    };
    if result["voice_stopped"] == true
        || !matches!(result["status"].as_str(), Some("queued" | "started"))
    {
        return Err(unconfirmed());
    }
    let id = result["admission_id"]
        .as_str()
        .filter(|id| !id.is_empty() && !id.chars().any(|c| c.is_control() || c.is_whitespace()))
        .ok_or_else(unconfirmed)?;
    Ok(Receipt {
        family: Family::Hermes,
        target_id: session_id.to_string(),
        submission_id: id.to_owned(),
        status: ReceiptStatus::Queued,
        error: None,
    })
}

/// Mint a fresh attach and send in one step. This is the normal call for the
/// companion: a send must not reuse the read connection's single-use ticket.
pub async fn send_message_with_bin(
    bin: &str,
    session_id: &str,
    text: &str,
) -> Result<Receipt, Error> {
    let info = attach_with(bin).await?;
    send_message(&info, session_id, text).await
}

fn message_json(msg: &Message) -> Option<Value> {
    match msg {
        Message::Text(text) => serde_json::from_str(text.as_str()).ok(),
        Message::Binary(bytes) => serde_json::from_slice(bytes).ok(),
        _ => None,
    }
}

fn normalize_sessions(result: &Value) -> Vec<SessionRow> {
    let sessions = result
        .get("sessions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    sessions
        .iter()
        .filter_map(|s| {
            let id = s
                .get("id")
                .or_else(|| s.get("session_id"))
                .and_then(Value::as_str)?
                .to_string();
            let status = match s.get("status").and_then(Value::as_str) {
                Some("working") => SessionStatus::Working,
                Some("idle") => SessionStatus::Idle,
                _ => SessionStatus::Unknown,
            };
            Some(SessionRow {
                family: Family::Hermes,
                id,
                title: s.get("title").and_then(Value::as_str).map(str::to_string),
                status,
                status_source: StatusSource::Authoritative,
                model: s.get("model").and_then(Value::as_str).map(str::to_string),
                last_active: s
                    .get("last_active")
                    .and_then(Value::as_f64)
                    .map(|v| v as i64),
                message_count: s.get("message_count").and_then(Value::as_u64),
                cwd: None,
            })
        })
        .collect()
}

fn normalize_transcript(result: &Value) -> Vec<TranscriptRow> {
    let rows = result
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let role = r.get("role").and_then(Value::as_str).unwrap_or("other");
            let raw = if role == "tool" {
                r.get("context")
                    .and_then(Value::as_str)
                    .or_else(|| r.get("text").and_then(Value::as_str))
                    .or_else(|| r.get("content").and_then(Value::as_str))
                    .unwrap_or_default()
            } else {
                r.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| r.get("content").and_then(Value::as_str))
                    .unwrap_or_default()
            };
            let text = raw.trim().to_string();
            // Assistant reasoning rows can carry empty text; drop them.
            if text.is_empty() && role != "tool" {
                return None;
            }
            let at_ms = r
                .get("timestamp")
                .and_then(Value::as_f64)
                .map(|t| (t * 1000.0) as i64);
            let key = row_key(r, role, at_ms, &text);
            Some(TranscriptRow {
                role: role.to_string(),
                text,
                at_ms,
                key,
            })
        })
        .collect()
}

fn row_key(row: &Value, role: &str, at_ms: Option<i64>, text: &str) -> String {
    if let Some(id) = row.get("row_id") {
        if let Some(s) = id.as_str() {
            return format!("row:{s}");
        }
        if let Some(n) = id.as_i64() {
            return format!("row:{n}");
        }
    }
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!(
        "syn:{role}:{}:{:x}",
        at_ms.unwrap_or_default(),
        hasher.finish()
    )
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn gateway_must_admit_a_turn_for_the_requested_session() {
        for status in ["queued", "started"] {
            let receipt = json!({"status":status,"admission_id":"a","ref":{"session_id":"s"}});
            assert_eq!(admission(&receipt, "s").unwrap().submission_id, "a");
            assert!(admission(&receipt, "other").is_err());
        }
        for invalid in [
            json!({"voice_stopped":true}),
            json!({"status":"queued","submission_id":"local"}),
            json!({"status":"queued","admission_id":" "}),
            json!({"status":"unknown","admission_id":"a"}),
            json!({"status":"terminal","outcome":"failed","admission_id":"a"}),
            json!({"status":"queued","admission_id":"a","session_id":"s","ref":{"session_id":"x"}}),
        ] {
            assert!(admission(&invalid, "s").is_err());
        }
        assert!(check_session(&json!({"handle":{"ref":{"session_id":"x"}}}), "s").is_err());
    }
}
