// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Test transport adapted from Agent of Empires cabc21ce9c28,
// src/acp/acp_client/connection/tests.rs. AC uses a local JSON peer.
use super::*;
use acp::v1::schema::ContentBlock;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

struct Peer(BufReader<DuplexStream>);

fn permission_request(id: &str, session_id: &str) -> Value {
    json!({
        "jsonrpc":"2.0", "id":id, "method":"session/request_permission",
        "params":{
            "sessionId":session_id,
            "toolCall":{"toolCallId":"check", "title":"Read test fixture", "kind":"read",
                "rawInput":{"path":"fixture.txt"}},
            "options":[
                {"optionId":"one-read", "name":"Read once", "kind":"allow_once"},
                {"optionId":"deny-this", "name":"Decline", "kind":"reject_once"},
                {"optionId":"forever", "name":"Remember", "kind":"allow_always"}
            ]
        }
    })
}

#[test]
fn permission_queue_rejects_unsafe_inputs_and_never_reuses_a_dropped_ticket() {
    let inbox = PermissionInbox::default();
    let cancel = CancellationToken::new();
    let params = permission_request("ask", "ours")["params"].clone();
    let park = |params: &Value| inbox.park(serde_json::from_value(params.clone()).unwrap());
    assert!(park(&params).is_none());
    let turn = inbox.begin(SessionId::from("ours"), &cancel);
    let mut duplicate = params.clone();
    duplicate["options"][2]["optionId"] = json!("one-read");
    let mut persistent = params.clone();
    persistent["options"] = json!([params["options"][2]]);
    let mut large = params.clone();
    large["toolCall"]["rawInput"] = json!({"payload":"x".repeat(16384)});
    let mut blank = params.clone();
    blank["toolCall"]["toolCallId"] = json!(" ");
    for input in [duplicate, persistent, large, blank] {
        assert!(park(&input).is_none());
    }
    let mut held = (0..4).map(|_| park(&params).unwrap()).collect::<Vec<_>>();
    assert!(park(&params).is_none());
    let old = inbox.list()[0].request;
    held.remove(0);
    assert!(inbox.inspect(old).is_none());
    held.push(park(&params).unwrap());
    assert_eq!(inbox.list().len(), 4);
    drop(turn);
    assert!(inbox.list().is_empty());
    let _next = inbox.begin(SessionId::from("ours"), &cancel);
    let _ticket = park(&params).unwrap();
    drop(held);
    assert_eq!(inbox.list().len(), 1);
    assert!(inbox.inspect(old).is_none());
    cancel.cancel();
    assert!(inbox.list().is_empty());
    assert!(park(&params).is_none());
}

#[tokio::test]
async fn parked_permission_keeps_updates_live_and_returns_exact_reject_choice() {
    let (connect, mut peer) = pair();
    let (client, ()) = tokio::join!(connect, peer.initialize(json!({})));
    let (selected, ()) = tokio::join!(client.unwrap().new_session(), async {
        let request = peer.request("session/new").await;
        peer.reply(&request, json!({"sessionId":"ours"})).await;
    });
    let (mut session, mut updates) = selected.unwrap();
    let inbox = session.permission_inbox().unwrap();

    let (result, (), ()) = tokio::join!(
        session.prompt_interactive("check", CancellationToken::new(), Duration::from_secs(5)),
        async {
            let turn = peer.request("session/prompt").await;
            peer.write(permission_request("foreign", "other")).await;
            assert_eq!(
                peer.read().await,
                json!({
                    "jsonrpc":"2.0", "id":"foreign", "result":{"outcome":{"outcome":"cancelled"}}
                })
            );
            peer.write(permission_request("valid", "ours")).await;
            peer.update("ours", "agent_message_chunk", "still streaming")
                .await;
            assert_eq!(
                peer.read().await,
                json!({
                    "jsonrpc":"2.0", "id":"valid",
                    "result":{"outcome":{"outcome":"selected","optionId":"deny-this"}}
                })
            );
            peer.reply(&turn, json!({"stopReason":"end_turn"})).await;
        },
        async {
            expect_text(&mut updates, "still streaming").await;
            let waiting = inbox.list();
            assert_eq!(waiting.len(), 1);
            let id = waiting[0].request;
            let (_, details) = inbox.inspect(id).unwrap();
            assert_eq!(details.raw_input, Some(json!({"path":"fixture.txt"})));
            assert_eq!(
                details
                    .options
                    .iter()
                    .map(|option| option.kind)
                    .collect::<Vec<_>>(),
                [PermissionKind::AllowOnce, PermissionKind::RejectOnce]
            );
            assert_eq!(
                inbox.resolve(
                    id,
                    PermissionDecision::Select {
                        option_id: "forever".into()
                    }
                ),
                Err(PermissionError::InvalidOption)
            );
            inbox
                .resolve(
                    id,
                    PermissionDecision::Select {
                        option_id: "deny-this".into(),
                    },
                )
                .unwrap();
            assert_eq!(
                inbox.resolve(id, PermissionDecision::Cancel {}),
                Err(PermissionError::Unavailable)
            );
        }
    );
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    assert!(inbox.list().is_empty());
}

#[tokio::test(start_paused = true)]
async fn timed_out_permission_cancels_without_waiting_for_the_turn_budget() {
    let (connect, mut peer) = pair();
    let (client, ()) = tokio::join!(connect, peer.initialize(json!({})));
    let (selected, ()) = tokio::join!(client.unwrap().new_session(), async {
        let request = peer.request("session/new").await;
        peer.reply(&request, json!({"sessionId":"ours"})).await;
    });
    let (mut session, mut updates) = selected.unwrap();
    let inbox = session.permission_inbox().unwrap();

    let (result, (), ()) = tokio::join!(
        session.prompt_interactive("check", CancellationToken::new(), Duration::from_secs(180)),
        async {
            let turn = peer.request("session/prompt").await;
            peer.write(permission_request("expires", "ours")).await;
            peer.update("ours", "agent_message_chunk", "waiting").await;
            let mut response = String::new();
            let bytes = peer.0.read_line(&mut response).await.unwrap();
            assert!(bytes > 0);
            assert_eq!(
                serde_json::from_str::<Value>(&response).unwrap(),
                json!({
                    "jsonrpc":"2.0", "id":"expires", "result":{"outcome":{"outcome":"cancelled"}}
                })
            );
            peer.reply(&turn, json!({"stopReason":"end_turn"})).await;
        },
        async {
            expect_text(&mut updates, "waiting").await;
            let id = inbox.list()[0].request;
            tokio::time::advance(Duration::from_secs(121)).await;
            assert!(inbox.list().is_empty());
            assert_eq!(
                inbox.resolve(id, PermissionDecision::Cancel {}),
                Err(PermissionError::Unavailable)
            );
        }
    );
    assert_eq!(result.unwrap(), StopReason::EndTurn);
}

fn pair() -> (impl Future<Output = Result<AcpClient>>, Peer) {
    let (host, agent) = tokio::io::duplex(64 * 1024);
    let (read, write) = tokio::io::split(host);
    let cwd = std::env::current_dir().unwrap();
    (
        AcpClient::connect(write, read, cwd),
        Peer(BufReader::new(agent)),
    )
}

impl Peer {
    async fn read(&mut self) -> Value {
        let mut line = String::new();
        let bytes = timeout(Duration::from_secs(5), self.0.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        assert!(bytes > 0, "unexpected disconnect");
        serde_json::from_str(&line).unwrap()
    }

    async fn request(&mut self, method: &str) -> Value {
        let frame = self.read().await;
        assert_eq!(frame["jsonrpc"], "2.0");
        assert_eq!(frame["method"], method);
        frame
    }

    async fn write(&mut self, frame: Value) {
        let mut data = serde_json::to_vec(&frame).unwrap();
        data.push(b'\n');
        self.0.get_mut().write_all(&data).await.unwrap();
    }

    async fn reply(&mut self, request: &Value, result: Value) {
        self.write(json!({"jsonrpc":"2.0","id":request["id"], "result":result}))
            .await;
    }

    async fn initialize(&mut self, caps: Value) {
        let req = self.request("initialize").await;
        let params = &req["params"];
        assert_eq!(params["protocolVersion"], 1);
        assert_eq!(params["clientInfo"]["name"], "agent-control");
        assert!(!params["clientInfo"]["version"].as_str().unwrap().is_empty());
        assert_ne!(params["clientCapabilities"]["terminal"], true);
        assert_ne!(params["clientCapabilities"]["fs"]["readTextFile"], true);
        assert_ne!(params["clientCapabilities"]["fs"]["writeTextFile"], true);
        self.reply(&req, json!({"protocolVersion":1,"agentCapabilities":caps}))
            .await;
    }

    async fn new_session(&mut self) {
        self.initialize(json!({"sessionCapabilities":{"close":{}}}))
            .await;
        let req = self.request("session/new").await;
        assert!(Path::new(req["params"]["cwd"].as_str().unwrap()).is_absolute());
        self.reply(&req, json!({"sessionId":"ours"})).await;
    }

    async fn update(&mut self, id: &str, kind: &str, text: &str) {
        self.write(json!({"jsonrpc":"2.0","method":"session/update",
            "params":{"sessionId":id,"update":{"sessionUpdate":kind,
                "content":{"type":"text","text":text}}}}))
            .await;
    }

    async fn close(&mut self) {
        let req = self.request("session/close").await;
        assert_eq!(req["params"]["sessionId"], "ours");
        self.reply(&req, json!({})).await;
        self.eof().await;
    }

    async fn eof(&mut self) {
        let mut line = String::new();
        assert_eq!(
            timeout(Duration::from_secs(5), self.0.read_line(&mut line))
                .await
                .unwrap()
                .unwrap(),
            0,
            "unexpected extra request"
        );
    }
}

async fn expect_text(updates: &mut SessionUpdates, expected: &str) {
    let update = timeout(Duration::from_secs(3), updates.next())
        .await
        .unwrap()
        .unwrap();
    let SessionUpdate::AgentMessageChunk(chunk) = update else {
        panic!("unexpected update kind")
    };
    let ContentBlock::Text(text) = chunk.content else {
        panic!("unexpected content type")
    };
    assert_eq!(text.text, expected);
}

#[tokio::test]
async fn probe_stops_after_initialize() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            let client = connect.await.unwrap();
            assert!(client.capabilities().list_sessions);
            assert!(!client.capabilities().load_session);
            client.shutdown().await.unwrap();
        },
        async {
            peer.initialize(json!({"sessionCapabilities":{"list":{}}}))
                .await;
            peer.eof().await;
        }
    );
}

#[tokio::test]
async fn turn_scopes_updates_cancels_permissions_and_closes() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            let (mut session, mut updates) = connect.await.unwrap().new_session().await.unwrap();
            assert_eq!(session.id(), "ours");
            let result = session
                .prompt(
                    "local fixture",
                    CancellationToken::new(),
                    Duration::from_secs(5),
                )
                .await
                .unwrap();
            assert_eq!(result, StopReason::EndTurn);
            expect_text(&mut updates, "reply").await;
            session.close().await.unwrap();
            assert!(updates.next().await.is_none());
        },
        async {
            peer.new_session().await;
            let req = peer.request("session/prompt").await;
            assert_eq!(req["params"]["sessionId"], "ours");
            assert_eq!(req["params"]["prompt"][0]["text"], "local fixture");
            peer.update("foreign", "agent_message_chunk", "wrong").await;
            peer.update("ours", "agent_thought_chunk", "ignored").await;
            peer.write(
                json!({"jsonrpc":"2.0","method":"session/request_permission","id":"approval",
            "params":{"sessionId":"ours","toolCall":{"toolCallId":"test"},
                "options":[{"optionId":"allow","name":"allow","kind":"allow_once"}]}}),
            )
            .await;
            let answer = peer.read().await;
            assert_eq!(answer["id"], "approval");
            assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
            peer.update("ours", "agent_message_chunk", "reply").await;
            peer.reply(&req, json!({"stopReason":"end_turn"})).await;
            peer.close().await;
        }
    );
}

#[tokio::test]
async fn load_accepts_replay_for_only_the_requested_id_and_skips_unsupported_close() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            let (session, mut updates) = connect
                .await
                .unwrap()
                .load_session("existing")
                .await
                .unwrap();
            assert_eq!(session.id(), "existing");
            expect_text(&mut updates, "history").await;
            session.close().await.unwrap();
        },
        async {
            peer.initialize(json!({"loadSession":true})).await;
            let req = peer.request("session/load").await;
            assert_eq!(req["params"]["sessionId"], "existing");
            peer.update("foreign", "agent_message_chunk", "ignore")
                .await;
            peer.update("existing", "agent_message_chunk", "history")
                .await;
            peer.reply(&req, json!({})).await;
            peer.eof().await;
        }
    );
}

#[tokio::test]
async fn unsupported_or_failed_load_never_falls_back_to_new() {
    for supports_load in [false, true] {
        let (connect, mut peer) = pair();
        tokio::join!(
            async {
                let result = connect.await.unwrap().load_session("missing").await;
                assert_eq!(
                    result.err(),
                    Some(if supports_load {
                        AcpError::AuthenticationRequired
                    } else {
                        AcpError::LoadUnsupported
                    })
                );
            },
            async {
                peer.initialize(json!({"loadSession":supports_load})).await;
                if supports_load {
                    let req = peer.request("session/load").await;
                    peer.write(json!({"jsonrpc":"2.0","id":req["id"],
                    "error":{"code":-32000,"message":"private diagnostic"}}))
                        .await;
                }
                peer.eof().await;
            }
        );
    }
}

#[tokio::test]
async fn unsupported_protocol_is_rejected_before_opening_a_session() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            assert_eq!(connect.await.err(), Some(AcpError::InvalidHandshake));
        },
        async {
            let req = peer.request("initialize").await;
            peer.reply(&req, json!({"protocolVersion":2})).await;
            peer.eof().await;
        }
    );
}

#[tokio::test(start_paused = true)]
async fn stalled_handshake_is_bounded_and_releases_the_transport() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            assert_eq!(connect.await.err(), Some(AcpError::Timeout("initialize")));
        },
        async {
            peer.request("initialize").await;
            tokio::time::advance(SETUP_TIMEOUT).await;
            peer.eof().await;
        }
    );
}

#[tokio::test]
async fn cancellation_waits_for_the_original_response_and_permits_a_followup() {
    let (connect, mut peer) = pair();
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let budget = Duration::from_secs(5);
    tokio::join!(
        async {
            let (mut session, _) = connect.await.unwrap().new_session().await.unwrap();
            assert_eq!(
                session.prompt("one", cancel.clone(), budget).await.unwrap(),
                StopReason::Cancelled
            );
            assert_eq!(
                session
                    .prompt("do not send", cancel, budget)
                    .await
                    .unwrap_err(),
                AcpError::Cancelled
            );
            assert_eq!(
                session
                    .prompt("two", CancellationToken::new(), budget)
                    .await
                    .unwrap(),
                StopReason::EndTurn
            );
            session.close().await.unwrap();
        },
        async {
            peer.new_session().await;
            let req = peer.request("session/prompt").await;
            trigger.cancel();
            let notification = peer.request("session/cancel").await;
            assert_eq!(notification["params"]["sessionId"], "ours");
            assert!(notification.get("id").is_none());
            peer.reply(&req, json!({"stopReason":"cancelled"})).await;
            let second = peer.request("session/prompt").await;
            assert_eq!(second["params"]["prompt"][0]["text"], "two");
            peer.reply(&second, json!({"stopReason":"end_turn"})).await;
            peer.close().await;
        }
    );
}

#[tokio::test(start_paused = true)]
async fn unconfirmed_cancellation_releases_connection_and_blocks_reuse() {
    let (connect, mut peer) = pair();
    let budget = Duration::from_secs(1);
    tokio::join!(
        async {
            let (mut session, _) = connect.await.unwrap().new_session().await.unwrap();
            assert_eq!(
                session
                    .prompt("one", CancellationToken::new(), budget)
                    .await
                    .unwrap_err(),
                AcpError::Timeout("session/cancel")
            );
            assert_eq!(
                session
                    .prompt("two", CancellationToken::new(), budget)
                    .await
                    .unwrap_err(),
                AcpError::Disconnected
            );
        },
        async {
            peer.new_session().await;
            peer.request("session/prompt").await;
            peer.request("session/cancel").await;
            tokio::time::advance(Duration::from_secs(11)).await;
            peer.eof().await;
        }
    );
}

#[tokio::test]
async fn abandoning_a_prompt_cannot_leave_a_reusable_client() {
    let (connect, mut peer) = pair();
    let (sent, received) = oneshot::channel();
    tokio::join!(
        async {
            let (mut session, _) = connect.await.unwrap().new_session().await.unwrap();
            let budget = Duration::from_secs(5);
            tokio::select! {
                _=received=>{},
                _=session.prompt("one",CancellationToken::new(),budget)=>panic!("prompt returned early"),
            }
            assert_eq!(
                session
                    .prompt("two", CancellationToken::new(), budget)
                    .await
                    .unwrap_err(),
                AcpError::Disconnected
            );
        },
        async {
            peer.new_session().await;
            peer.request("session/prompt").await;
            sent.send(()).unwrap();
            peer.eof().await;
        }
    );
}

#[cfg(windows)]
#[tokio::test]
async fn windows_shutdown_confirms_a_child_that_ignores_eof_exits() {
    let root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let shell = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let tmp = tempfile::tempdir().unwrap();
    let args = [
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Start-Sleep -Seconds 30",
    ]
    .map(String::from);
    let (worker, input, output) =
        Worker::spawn(&shell, &args, &BTreeMap::new(), tmp.path()).unwrap();
    drop((input, output));
    worker.stop().await.unwrap();
    tmp.close().unwrap();
}

#[tokio::test]
async fn session_load_cannot_be_crowded_out_by_a_foreign_replay() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            let (session, mut updates) =
                connect.await.unwrap().load_session("right").await.unwrap();
            expect_text(&mut updates, "accepted").await;
            session.close().await.unwrap();
        },
        async {
            peer.initialize(json!({"loadSession":true})).await;
            let load = peer.request("session/load").await;
            for _ in 0..520 {
                peer.update("other", "agent_message_chunk", "discard").await;
            }
            peer.update("right", "agent_message_chunk", "accepted")
                .await;
            peer.reply(&load, json!({})).await;
            peer.eof().await;
        }
    );
}

#[tokio::test]
async fn rejects_empty_session_identity_and_redacts_untrusted_diagnostics() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            assert_eq!(
                connect.await.unwrap().new_session().await.err(),
                Some(AcpError::MissingId)
            );
        },
        async {
            peer.initialize(json!({})).await;
            let req = peer.request("session/new").await;
            peer.reply(&req, json!({"sessionId":"  "})).await;
            peer.eof().await;
        }
    );

    let err = AcpError::from(acp::Error::new(-32003, "sensitive diagnostic"));
    assert_eq!(err, AcpError::Request(-32003));
    assert!(!format!("{err:?} {err}").contains("sensitive"));
}

async fn list_fixture(caps: Value, pages: Vec<Value>) -> Result<SessionListing> {
    let (connect, mut peer) = pair();
    let (result, ()) = tokio::join!(
        async { connect.await.unwrap().list_sessions().await },
        async {
            peer.initialize(caps).await;
            let mut cursor = Value::Null;
            for page in pages {
                let request = peer.request("session/list").await;
                assert_eq!(request["params"]["cursor"], cursor);
                assert!(request["params"]["cwd"].is_null());
                cursor = page["nextCursor"].clone();
                peer.reply(&request, page).await;
            }
            peer.eof().await;
        }
    );
    result
}

fn list_caps() -> Value {
    json!({"sessionCapabilities":{"list":{}}})
}

#[tokio::test]
async fn list_requires_its_own_capability_and_does_not_load() {
    assert_eq!(
        list_fixture(json!({"loadSession":true}), vec![])
            .await
            .err(),
        Some(AcpError::ListUnsupported)
    );
    let cwd = std::env::current_dir().unwrap();
    let pages = vec![
        json!({"sessions":[{"sessionId":"a:1","cwd":cwd,"title":"first"}],"nextCursor":"token/+ ="}),
        json!({"sessions":[],"nextCursor":"after empty page"}),
        json!({"sessions":[{"sessionId":"a:1","cwd":cwd},{"sessionId":"a:2","cwd":cwd}]}),
    ];
    let list = list_fixture(list_caps(), pages).await.unwrap();
    assert!(!list.can_load && !list.truncated);
    assert_eq!(list.sessions.len(), 2);
    assert_eq!(list.sessions[0].id, "a:1");
    assert_eq!(list.sessions[0].title.as_deref(), Some("first"));
    assert_eq!(list.sessions[1].id, "a:2");
}

#[tokio::test]
async fn listing_refuses_cursor_cycles_and_ambiguous_session_ids() {
    let cycle = json!({"sessions":[],"nextCursor":"a"});
    assert_eq!(
        list_fixture(list_caps(), vec![cycle.clone(), cycle])
            .await
            .err(),
        Some(AcpError::CursorLoop)
    );
    let conflict = json!({"sessions":[
        {"sessionId":"opaque:id","cwd":"one"},
        {"sessionId":"opaque:id","cwd":"two"}
    ]});
    assert_eq!(
        list_fixture(list_caps(), vec![conflict]).await.err(),
        Some(AcpError::AmbiguousSession)
    );
    let invalid = json!({"sessions":[{"sessionId":" t1","cwd":"one"}]});
    assert_eq!(
        list_fixture(list_caps(), vec![invalid]).await.err(),
        Some(AcpError::MissingId)
    );
}

#[tokio::test]
async fn listing_exposes_both_page_and_item_limits() {
    let pages = (0..16)
        .map(|n| json!({"sessions":[],"nextCursor":n.to_string()}))
        .collect();
    let list = list_fixture(list_caps(), pages).await.unwrap();
    assert!(list.truncated && list.sessions.is_empty());

    let rows: Vec<_> = (0..257)
        .map(|n| json!({"sessionId":n.to_string(),"cwd":"test"}))
        .collect();
    let list = list_fixture(list_caps(), vec![json!({"sessions":rows})])
        .await
        .unwrap();
    assert!(list.truncated);
    assert_eq!(list.sessions.len(), 256);
}

#[tokio::test(start_paused = true)]
async fn stalled_list_page_releases_the_connection() {
    let (connect, mut peer) = pair();
    tokio::join!(
        async {
            let result = connect.await.unwrap().list_sessions().await;
            assert_eq!(result.err(), Some(AcpError::Timeout("session/list")));
        },
        async {
            peer.initialize(list_caps()).await;
            peer.request("session/list").await;
            tokio::time::advance(Duration::from_secs(11)).await;
            peer.eof().await;
        }
    );
}
