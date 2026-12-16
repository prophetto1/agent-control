//! Fake-gateway tests for the Hermes adapter.
//!
//! The server speaks the documented gateway seam: `gateway.ready`, JSON-RPC
//! replies, and the ticket as a WebSocket subprotocol. The tests assert the
//! safety rules from the plan: the read path never calls `session.resume`, and
//! the send path is a separate short-lived connection.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hc_core::hermes::{AttachInfo, HermesClient, send_message};
use hc_core::model::{ReceiptStatus, SessionStatus, StatusSource};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{WebSocketStream, accept_hdr_async};

type Ws = WebSocketStream<TcpStream>;

#[tokio::test]
async fn read_path_never_resumes_a_session() {
    let methods = Arc::new(Mutex::new(Vec::<String>::new()));
    let protocols = Arc::new(Mutex::new(String::new()));
    let (url, server) = spawn_gateway(methods.clone(), protocols.clone()).await;
    let info = attach_info(url);

    let mut client = HermesClient::connect(&info).await.unwrap();
    let sessions = client.list_sessions().await.unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, "sess-1");
    assert_eq!(sessions[0].status, SessionStatus::Working);
    assert_eq!(sessions[0].status_source, StatusSource::Authoritative);
    assert_eq!(sessions[0].message_count, Some(3));

    let rows = client.transcript("sess-1", 3).await.unwrap();
    // The empty assistant reasoning row is dropped; tool rows are kept.
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].role, "user");
    assert_eq!(rows[0].text, "hi");
    assert_eq!(rows[0].key, "row:7");
    assert_eq!(rows[1].role, "tool");
    assert!(rows[1].key.starts_with("syn:"));
    client.close().await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    let seen = methods.lock().unwrap().clone();
    assert_eq!(seen, vec!["session.active_list", "session.transcript"]);

    let header = protocols.lock().unwrap().clone();
    assert!(header.contains("hermes-gateway-v1"), "header: {header}");
    assert!(
        header.contains("hermes-gateway-ticket.test-ticket"),
        "header: {header}"
    );
}

#[tokio::test]
async fn send_path_is_a_short_lived_connection_with_a_receipt() {
    let methods = Arc::new(Mutex::new(Vec::<String>::new()));
    let protocols = Arc::new(Mutex::new(String::new()));
    let (url, server) = spawn_gateway(methods.clone(), protocols.clone()).await;
    let info = attach_info(url);

    let receipt = send_message(&info, "sess-1", "please continue")
        .await
        .unwrap();
    assert_eq!(receipt.status, ReceiptStatus::Queued);
    assert_eq!(receipt.submission_id, "adm-1");
    assert_eq!(receipt.target_id, "sess-1");

    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    let seen = methods.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec!["client.capabilities", "session.resume", "prompt.submit"]
    );
}

#[tokio::test]
async fn a_different_resumed_id_cannot_receive_the_prompt() {
    let methods = Arc::new(Mutex::new(Vec::<String>::new()));
    let (url, server) = spawn_gateway(methods.clone(), Arc::default()).await;
    let result = send_message(&attach_info(url), "some-other-session", "do not forward").await;
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("identity mismatch")
    );
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        *methods.lock().unwrap(),
        ["client.capabilities", "session.resume"]
    );
}

#[tokio::test]
async fn a_different_transcript_id_is_rejected() {
    let methods = Arc::new(Mutex::new(Vec::<String>::new()));
    let (url, server) = spawn_gateway(methods.clone(), Arc::default()).await;
    let mut client = HermesClient::connect(&attach_info(url)).await.unwrap();
    let result = client.transcript("some-other-session", 3).await;
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("identity mismatch")
    );
    client.close().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*methods.lock().unwrap(), ["session.transcript"]);
}

fn attach_info(url: String) -> AttachInfo {
    AttachInfo {
        url,
        protocols: vec![
            "hermes-gateway-v1".to_string(),
            "hermes-gateway-ticket.test-ticket".to_string(),
        ],
        ticket: Some("test-ticket".to_string()),
        state: Some("ready".to_string()),
    }
}

async fn spawn_gateway(
    methods: Arc<Mutex<Vec<String>>>,
    protocols: Arc<Mutex<String>>,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let ws = accept_hdr_async(stream, move |req: &Request, mut resp: Response| {
            if let Some(value) = req.headers().get("sec-websocket-protocol") {
                *protocols.lock().unwrap() = value.to_str().unwrap_or_default().trim().to_string();
            }
            // The real gateway echoes one accepted subprotocol.
            resp.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                HeaderValue::from_static("hermes-gateway-v1"),
            );
            Ok(resp)
        })
        .await
        .unwrap();
        serve(ws, methods).await;
    });
    (format!("ws://{addr}/api/ws"), handle)
}

async fn serve(mut ws: Ws, methods: Arc<Mutex<Vec<String>>>) {
    ws.send(Message::text(
        json!({"jsonrpc":"2.0","method":"event","params":{"type":"gateway.ready"}}).to_string(),
    ))
    .await
    .unwrap();

    while let Some(Ok(msg)) = ws.next().await {
        let Message::Text(text) = msg else {
            continue;
        };
        let Ok(request) = serde_json::from_str::<Value>(text.as_str()) else {
            continue;
        };
        let method = request["method"].as_str().unwrap_or_default().to_string();
        methods.lock().unwrap().push(method.clone());
        // Server requests and client requests have independent numeric ID spaces.
        ws.send(Message::text(
            json!({
                "jsonrpc":"2.0", "id":request["id"], "method":"server/request", "params":{}
            })
            .to_string(),
        ))
        .await
        .unwrap();
        let result = match method.as_str() {
            "session.active_list" => json!({
                "sessions": [{
                    "id": "sess-1",
                    "title": "Fake session",
                    "status": "working",
                    "model": "fake-model",
                    "last_active": 1_700_000_000.5,
                    "message_count": 3,
                    "current": false
                }]
            }),
            "session.transcript" => json!({
                "session_id": "sess-1",
                "rows": [
                    {"role": "user", "text": "hi", "row_id": 7, "timestamp": 1_700_000_000.1},
                    {"role": "tool", "name": "terminal", "context": "echo hi", "timestamp": 1_700_000_001.1},
                    {"role": "assistant", "text": "", "row_id": 8, "timestamp": 1_700_000_002.1}
                ],
                "next_cursor": null,
                "reset": false
            }),
            "client.capabilities" => json!({}),
            "session.resume" => json!({
                "session_id": "sess-1",
                "running": false,
                "status": "idle"
            }),
            "prompt.submit" => json!({
                "admission_id": "adm-1",
                "status": "queued",
                "sequence": 9
            }),
            _ => json!({}),
        };
        let reply = json!({
            "jsonrpc": "2.0",
            "id": request.get("id").cloned().unwrap_or(Value::Null),
            "result": result
        });
        ws.send(Message::text(reply.to_string())).await.unwrap();
    }
}
