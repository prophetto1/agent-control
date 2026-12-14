//! Test-only stand-in for `codex app-server`.
//!
//! Speaks newline-delimited JSON-RPC 2.0 on stdio with canned thread data so the
//! Codex adapter can be tested without a real Codex install or account.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "userAgent": "fake-app-server/0.0.0",
                    "codexHome": "C:\\fake\\.codex",
                    "platformFamily": "windows",
                    "platformOs": "windows",
                }
            }),
            "thread/list" => {
                let now = now_secs();
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "data": [
                            {
                                "id": "t1",
                                "name": "Fake active thread",
                                "cwd": "C:\\fake",
                                "updatedAt": now - 5,
                                "model": "fake-model",
                                "status": { "type": "notLoaded" }
                            },
                            {
                                "id": "t2",
                                "name": "Fake idle thread",
                                "cwd": "C:\\fake",
                                "updatedAt": now - 3600,
                                "model": "fake-model",
                                "status": { "type": "notLoaded" }
                            },
                            {
                                "id": "t3",
                                "name": "Fake legacy thread",
                                "cwd": "C:\\fake",
                                "updatedAt": now - 7200,
                                "model": "fake-model",
                                "status": { "type": "notLoaded" }
                            }
                        ],
                        "nextCursor": null,
                        "backwardsCursor": null
                    }
                })
            }
            "thread/items/list" => {
                if request["params"]["threadId"].as_str() == Some("t3") {
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": "thread/items/list is not supported yet (code Some(-32601))"
                        }
                    })
                } else {
                    json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "data": [
                            {
                                "turnId": "turn-1",
                                "item": {
                                    "type": "userMessage",
                                    "id": "item-1",
                                    "content": [{ "type": "text", "text": "hello codex" }],
                                    "startedAtMs": 1_700_000_000_000i64,
                                    "completedAtMs": 1_700_000_000_000i64
                                }
                            },
                            {
                                "turnId": "turn-1",
                                "item": {
                                    "type": "reasoning",
                                    "id": "item-2",
                                    "summary": [],
                                    "content": []
                                }
                            },
                            {
                                "turnId": "turn-1",
                                "item": {
                                    "type": "agentMessage",
                                    "id": "item-3",
                                    "text": "hello from the fake",
                                    "phase": "final_answer"
                                }
                            },
                            {
                                "turnId": "turn-1",
                                "item": {
                                    "type": "commandExecution",
                                    "id": "item-4",
                                    "command": "echo hi"
                                }
                            },
                            {
                                "turnId": "older-turn",
                                "item": {
                                    "type": "agentMessage",
                                    "id": "older-reply",
                                    "text": "earlier reply"
                                }
                            }
                        ],
                        "nextCursor": null,
                        "backwardsCursor": null
                    }
                        })
                }
            }
            "thread/read" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "thread": {
                        "id": request["params"]["threadId"].as_str().unwrap_or("t3"),
                        "turns": [
                            {
                                "id": "older-legacy-turn",
                                "items": [{
                                    "type": "agentMessage",
                                    "id": "older-legacy-reply",
                                    "text": "earlier legacy reply"
                                }]
                            },
                            {
                                "id": "turn-legacy",
                                "items": [
                                    {
                                        "type": "userMessage",
                                        "id": "legacy-1",
                                        "content": [{ "type": "text", "text": "legacy hello" }]
                                    },
                                    {
                                        "type": "agentMessage",
                                        "id": "legacy-2",
                                        "text": "legacy reply"
                                    }
                                ]
                            }
                        ]
                    },
                    "readState": null
                }
            }),
            "thread/queue/add" => {
                let client_id = request["params"]["clientUserMessageId"]
                    .as_str()
                    .unwrap_or("client-1")
                    .to_string();
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "queuedSubmission": {
                            "id": "queued-1",
                            "clientUserMessageId": client_id,
                            "input": request["params"]["input"].clone()
                        }
                    }
                })
            }
            other => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {other}") }
            }),
        };

        let _ = writeln!(stdout, "{response}");
        let _ = stdout.flush();
        if method == "thread/queue/add" {
            // Keep serving; tests close stdin when done.
        }
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}
