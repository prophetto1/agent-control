//! A local ACP peer. No account, network or installed agent required.
use crate::windows::{client, client_input, request};
use ac_host::{
    Change, ControllerKey, Endpoint, Event, Failure, Line, PermissionDecision, PermissionKind,
    Reply, Request, ToolReport, ToolStatus, WaitingTool,
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    path::Path,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub fn serve() {
    let mut out = std::io::stdout().lock();
    let mut pending = None;
    let mut permission = None;
    let mut turn_cancelled = false;
    let session_id = format!("fixture-{}", std::process::id());
    for line in std::io::stdin().lock().lines() {
        let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let mut id = req["id"].clone();
        if id == "fixture-question" && req.get("method").is_none() {
            let mode: String = permission.take().unwrap();
            let expected = match mode.as_str() {
                "permission select" | "permission fails" => {
                    json!({"outcome":"selected","optionId":"fixture-read"})
                }
                "permission reject" => json!({"outcome":"selected","optionId":"fixture-deny"}),
                _ => json!({"outcome":"cancelled"}),
            };
            assert_eq!(req["result"]["outcome"], expected);
            if matches!(mode.as_str(), "permission select" | "permission fails") {
                let result = if mode == "permission fails" {
                    "failed"
                } else {
                    "completed"
                };
                for status in ["in_progress", result] {
                    writeln!(out, "{}", json!({"jsonrpc":"2.0","method":"session/update",
                        "params":{"sessionId":session_id,"update":{"sessionUpdate":"tool_call_update",
                        "toolCallId":"test-tool","status":status,"rawOutput":"private-fixture-output"}}})).unwrap();
                }
            }
            writeln!(
                out,
                "{}",
                json!({"jsonrpc":"2.0","method":"session/update",
                "params":{"sessionId":session_id,"update":{"sessionUpdate":"agent_message_chunk",
                "content":{"type":"text","text":expected["outcome"]}}}})
            )
            .unwrap();
            out.flush().unwrap();
            // The permission reply and the cancel notification can arrive in either order.
            if mode == "permission stop" && !turn_cancelled {
                continue;
            }
            let reason = if turn_cancelled {
                "cancelled"
            } else {
                "end_turn"
            };
            turn_cancelled = false;
            writeln!(
                out,
                "{}",
                json!({"jsonrpc":"2.0","id":pending.take().unwrap(),
                "result":{"stopReason":reason}})
            )
            .unwrap();
            out.flush().unwrap();
            continue;
        }
        let reply = match req["method"].as_str().unwrap() {
            "initialize" => {
                json!({"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"close":{}}}})
            }
            "session/new" => json!({"sessionId":session_id}),
            "session/prompt" => {
                assert!(pending.is_none());
                assert_eq!(req["params"]["sessionId"], session_id);
                let prompt = req["params"]["prompt"][0]["text"].as_str().unwrap();
                if prompt == "disconnect" {
                    return;
                }
                for (target, kind, text) in [
                    ("foreign", "agent_message_chunk", "foreign"),
                    (&session_id, "agent_thought_chunk", "hidden"),
                    (&session_id, "agent_message_chunk", "reply "),
                    (&session_id, "agent_message_chunk", prompt),
                ] {
                    writeln!(
                        out,
                        "{}",
                        json!({"jsonrpc":"2.0","method":"session/update",
                        "params":{"sessionId":target,"update":{"sessionUpdate":kind,
                        "content":{"type":"text","text":text}}}})
                    )
                    .unwrap();
                }
                out.flush().unwrap();
                if prompt.starts_with("wait") {
                    pending = Some(id);
                    continue;
                }
                if prompt.starts_with("permission ") {
                    pending = Some(id);
                    permission = Some(prompt.to_owned());
                    for (target, status) in [("foreign", "completed"), (&session_id[..], "pending")]
                    {
                        if prompt == "permission cancel" {
                            break; // an adapter may ask without sending any tool update
                        }
                        writeln!(out, "{}", json!({"jsonrpc":"2.0","method":"session/update",
                            "params":{"sessionId":target,"update":{"sessionUpdate":"tool_call",
                            "toolCallId":"test-tool","title":"private-fixture-title","status":status,
                            "rawInput":{"path":"private-fixture.txt"}}}})).unwrap();
                    }
                    writeln!(out, "{}", json!({"jsonrpc":"2.0","id":"fixture-question",
                        "method":"session/request_permission","params":{"sessionId":session_id,
                        "toolCall":{"toolCallId":"test-tool","kind":"read","title":"Fixture request",
                            "rawInput":{"path":"private-fixture.txt"}},
                        "options":[
                            {"optionId":"fixture-read","kind":"allow_once","name":"Read once"},
                            {"optionId":"fixture-deny","kind":"reject_once","name":"Decline"},
                            {"optionId":"permanent","kind":"allow_always","name":"Remember"}
                        ]}})).unwrap();
                    out.flush().unwrap();
                    continue;
                }
                json!({"stopReason":"end_turn"})
            }
            "session/cancel" => {
                assert_eq!(req["params"]["sessionId"], session_id);
                if permission.is_some() {
                    turn_cancelled = true;
                    continue;
                }
                id = pending.take().unwrap();
                json!({"stopReason":"cancelled"})
            }
            "session/close" => json!({}),
            method => panic!("unexpected {method}"),
        };
        writeln!(out, "{}", json!({"jsonrpc":"2.0","id":id,"result":reply})).unwrap();
        out.flush().unwrap();
    }
}

async fn read(ep: &Endpoint, host: Uuid, session: Uuid, count: usize) -> Vec<Line> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let Reply::Transcript {
            events, gap, end, ..
        } = ep
            .request(Request::Transcript {
                host,
                session,
                cursor: 0,
            })
            .await
            .unwrap()
        else {
            panic!()
        };
        assert!(!gap);
        assert_eq!(end, events.len() as u64);
        if events.len() >= count {
            return events;
        }
        assert!(Instant::now() < deadline, "missing events: {events:?}");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

pub async fn exercise(ep: &Endpoint, host: Uuid, ns: Uuid, dir: &Path, terminal: Uuid) {
    let h = host.to_string();
    let Reply::ConversationOpened { conversation, .. } =
        client(ns, &["chat-new", &h, "hermes", dir.to_str().unwrap()])
    else {
        panic!()
    };
    let session = conversation.session;
    let s = session.to_string();
    assert_ne!(terminal, session);
    let prompt = |text: &str| {
        request(
            host,
            Change::Prompt {
                session,
                text: text.into(),
            },
        )
    };
    let first = prompt("wait");
    let Reply::TurnAccepted { turn } = ep.request(first.clone()).await.unwrap() else {
        panic!()
    };
    assert_eq!(
        ep.request(first).await.unwrap(),
        Reply::TurnAccepted { turn }
    );
    assert_eq!(
        ep.request(prompt("overlap")).await.unwrap(),
        Failure::Busy.into()
    );
    let attempted_close = request(host, Change::CloseConversation { session });
    assert_eq!(
        ep.request(attempted_close.clone()).await.unwrap(),
        Failure::Busy.into()
    );
    let events = read(ep, host, session, 3).await;
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|e| e.turn == turn));
    assert_eq!(
        events[1].event,
        Event::Assistant {
            text: "reply ".into()
        }
    );
    assert_eq!(
        events[2].event,
        Event::Assistant {
            text: "wait".into()
        }
    );
    let Reply::Conversations { conversations, .. } = client(ns, &["chat-list", &h]) else {
        panic!()
    };
    assert_eq!(conversations[0].remote_id, conversation.remote_id);
    assert_eq!(conversations[0].active, Some(turn));
    assert_eq!(
        client(ns, &["chat-cancel", &h, &s, &turn.to_string()]),
        Reply::CancellationRequested { turn }
    );
    assert_eq!(
        read(ep, host, session, 4).await[3].event,
        Event::End {
            reason: "cancelled".into()
        }
    );
    let Reply::TurnAccepted { turn: later } = ep.request(prompt("wait again")).await.unwrap()
    else {
        panic!()
    };
    read(ep, host, session, 7).await;
    assert_eq!(
        ep.request(request(host, Change::CancelTurn { session, turn }))
            .await
            .unwrap(),
        Failure::WrongTurn.into()
    );
    assert_eq!(
        client(ns, &["chat-cancel", &h, &s, &later.to_string()]),
        Reply::CancellationRequested { turn: later }
    );
    read(ep, host, session, 8).await;
    assert!(matches!(
        ep.request(prompt("follow up")).await.unwrap(),
        Reply::TurnAccepted { .. }
    ));
    let after = read(ep, host, session, 12).await;
    assert_eq!(
        after[10].event,
        Event::Assistant {
            text: "follow up".into()
        }
    );
    assert_eq!(
        after[11].event,
        Event::End {
            reason: "end_turn".into()
        }
    );
    let Reply::Transcript {
        events, end, gap, ..
    } = client(ns, &["chat-read", &h, &s, "8"])
    else {
        panic!()
    };
    assert_eq!((events.len(), end, gap), (4, 12, false));
    assert_eq!(
        ep.request(attempted_close).await.unwrap(),
        Failure::Busy.into()
    );
    assert_eq!(client(ns, &["chat-close", &h, &s]), Reply::Stopped);
    assert_eq!(
        ep.request(prompt("old activation")).await.unwrap(),
        Failure::UnknownConversation.into()
    );
    let Reply::ConversationOpened { conversation, .. } =
        client(ns, &["chat-new", &h, "hermes", dir.to_str().unwrap()])
    else {
        panic!()
    };
    let lost = conversation.session;
    let controller_key = ControllerKey::generate();
    let Reply::TurnAccepted { turn } = ep
        .request(request(
            host,
            Change::PromptInteractive {
                session: lost,
                text: "disconnect".into(),
                controller_key,
            },
        ))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(read(ep, host, lost, 2).await[1].event, Event::Interrupted);
    assert_eq!(
        ep.request(Request::Tools {
            host,
            session: lost,
            turn,
            controller_key
        })
        .await
        .unwrap(),
        Reply::ToolActivity {
            session: lost,
            turn,
            active: false,
            interrupted: true,
            truncated: false,
            tools: vec![],
            waiting: vec![],
        }
    );
    assert_eq!(
        ep.request(request(host, Change::CloseConversation { session: lost }))
            .await
            .unwrap(),
        Failure::Interrupted.into()
    );
    assert!(matches!(
        ep.request(Request::Screen {
            host,
            session: terminal
        })
        .await
        .unwrap(),
        Reply::Screen { .. }
    ));
    exercise_permissions(ep, host, ns, dir).await;
    exercise_same_tool_id(ep, host, ns, dir, terminal).await;
    println!(
        "PASS: live conversation alongside PTY, prompt deduplication, reconnect, precise cancellation, follow-up, selective close and loss"
    );
}

async fn waiting(ep: &Endpoint, host: Uuid, session: Uuid, turn: Uuid) -> u64 {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        let Reply::PendingPermissions { permissions } =
            ep.request(Request::Permissions { host }).await.unwrap()
        else {
            panic!()
        };
        if let Some(item) = permissions.first() {
            assert_eq!(permissions.len(), 1);
            assert_eq!((item.session, item.turn), (session, turn));
            assert!((1..=120_000).contains(&item.remaining_ms));
            return item.permission;
        }
        assert!(Instant::now() < until, "permission did not reach the host");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

async fn exercise_permissions(ep: &Endpoint, host: Uuid, ns: Uuid, dir: &Path) {
    let h = host.to_string();
    let Reply::ConversationOpened { conversation, .. } =
        client(ns, &["chat-new", &h, "hermes", dir.to_str().unwrap()])
    else {
        panic!()
    };
    let session = conversation.session;
    let s = session.to_string();
    let mut previous = None;
    let activity = |host, turn, controller_key| Request::Tools {
        host,
        session,
        turn,
        controller_key,
    };
    for (index, mode) in ["select", "fails", "cancel", "stop", "automatic"]
        .into_iter()
        .enumerate()
    {
        let key = ControllerKey::generate();
        let secret = serde_json::to_value(key).unwrap();
        let stdin = secret.as_str().unwrap();
        let prompt = format!("permission {mode}");
        let response = if mode == "automatic" {
            client_input(ns, &["chat-send", &h, &s], &prompt)
        } else {
            client_input(
                ns,
                &["chat-send-interactive", &h, &s],
                &json!({"text":prompt,"controller_key":key}).to_string(),
            )
        };
        let Reply::TurnAccepted { turn } = response else {
            panic!("{response:?}")
        };
        if let Some((old_turn, _, old_key)) = previous {
            assert_eq!(
                ep.request(activity(host, old_turn, old_key)).await.unwrap(),
                Failure::WrongTurn.into()
            );
        }
        if mode != "automatic" {
            // The sending client has exited. Other clients can discover only a reference.
            let permission = waiting(ep, host, session, turn).await;
            let t = turn.to_string();
            let p = permission.to_string();
            let list = client(ns, &["chat-permissions", &h]);
            let encoded = serde_json::to_string(&list).unwrap();
            assert!(!encoded.contains(stdin) && !encoded.contains("private-fixture"));
            assert!(
                matches!(list, Reply::PendingPermissions { permissions } if permissions.len() == 1)
            );
            assert_eq!(
                read(ep, host, session, index * 5 + 3).await.len(),
                index * 5 + 3
            );
            assert_eq!(
                ep.request(activity(Uuid::new_v4(), turn, key))
                    .await
                    .unwrap(),
                Failure::StaleHost.into()
            );
            assert_eq!(
                ep.request(activity(host, turn, ControllerKey::generate()))
                    .await
                    .unwrap(),
                Failure::NotController.into()
            );
            assert_eq!(
                ep.request(activity(host, turn, key)).await.unwrap(),
                Reply::ToolActivity {
                    session,
                    turn,
                    active: true,
                    interrupted: false,
                    truncated: false,
                    waiting: vec![WaitingTool {
                        permission,
                        tool_call_id: "test-tool".into()
                    }],
                    tools: if mode == "cancel" {
                        vec![]
                    } else {
                        vec![ToolReport {
                            tool_call_id: "test-tool".into(),
                            status: ToolStatus::Pending,
                        }]
                    },
                }
            );
            let inspect = |host, session, turn, controller_key| Request::Permission {
                host,
                session,
                turn,
                permission,
                controller_key,
            };
            assert!(!format!("{:?}", inspect(host, session, turn, key)).contains(stdin));
            for (req, reason) in [
                (
                    inspect(Uuid::new_v4(), session, turn, key),
                    Failure::StaleHost,
                ),
                (
                    inspect(host, Uuid::new_v4(), turn, key),
                    Failure::UnknownConversation,
                ),
                (
                    inspect(host, session, Uuid::new_v4(), key),
                    Failure::WrongTurn,
                ),
                (
                    inspect(host, session, turn, ControllerKey::generate()),
                    Failure::NotController,
                ),
            ] {
                assert_eq!(ep.request(req).await.unwrap(), reason.into());
            }
            let select = |turn, permission, controller_key, option_id: &str| {
                request(
                    host,
                    Change::ResolvePermission {
                        session,
                        turn,
                        permission,
                        controller_key,
                        decision: PermissionDecision::Select {
                            option_id: option_id.into(),
                        },
                    },
                )
            };
            if let Some((old_turn, old_id, old_key)) = previous {
                assert_eq!(
                    ep.request(select(old_turn, old_id, old_key, "fixture-read"))
                        .await
                        .unwrap(),
                    Failure::WrongTurn.into()
                );
                assert_eq!(
                    ep.request(select(turn, old_id, key, "fixture-read"))
                        .await
                        .unwrap(),
                    Failure::UnknownPermission.into()
                );
            }
            assert_eq!(
                ep.request(select(
                    turn,
                    permission,
                    ControllerKey::generate(),
                    "fixture-read"
                ))
                .await
                .unwrap(),
                Failure::NotController.into()
            );
            assert_eq!(
                ep.request(select(turn, permission, key, "permanent"))
                    .await
                    .unwrap(),
                Failure::InvalidPermissionOption.into()
            );
            let card = client_input(ns, &["chat-permission", &h, &s, &t, &p], stdin);
            assert!(!format!("{card:?}").contains("private-fixture"));
            let Reply::PermissionDetails { request, details } = card else {
                panic!()
            };
            assert_eq!(
                (request.session, request.turn, request.permission),
                (session, turn, permission)
            );
            assert_eq!(details.tool_call_id, "test-tool");
            assert_eq!(
                details.raw_input,
                Some(json!({"path":"private-fixture.txt"}))
            );
            assert_eq!(details.options.len(), 2);
            assert_eq!(details.options[0].kind, PermissionKind::AllowOnce);
            let accepted = Reply::PermissionAccepted { permission };
            match mode {
                "select" | "fails" => {
                    let action = select(turn, permission, key, &details.options[0].option_id);
                    assert_eq!(ep.request(action.clone()).await.unwrap(), accepted);
                    assert_eq!(ep.request(action).await.unwrap(), accepted);
                }
                "cancel" => assert_eq!(
                    client_input(ns, &["chat-decide", &h, &s, &t, &p, "cancel"], stdin),
                    accepted
                ),
                "stop" => assert_eq!(
                    client(ns, &["chat-cancel", &h, &s, &t]),
                    Reply::CancellationRequested { turn }
                ),
                _ => unreachable!(),
            }
            previous = Some((turn, permission, key));
        }
        let lines = read(ep, host, session, (index + 1) * 5).await;
        let serialized = serde_json::to_string(&lines).unwrap();
        assert!(!serialized.contains(stdin) && !serialized.contains("private-fixture"));
        let tail = &lines[index * 5..];
        assert_eq!(tail.len(), 5);
        assert!(tail.iter().all(|line| line.turn == turn));
        let text = if matches!(mode, "select" | "fails") {
            "selected"
        } else {
            "cancelled"
        };
        assert_eq!(tail[3].event, Event::Assistant { text: text.into() });
        let reason = if mode == "stop" {
            "cancelled"
        } else {
            "end_turn"
        };
        assert_eq!(
            tail[4].event,
            Event::End {
                reason: reason.into()
            }
        );
        if mode == "automatic" {
            assert_eq!(
                ep.request(activity(host, turn, key)).await.unwrap(),
                Failure::WrongTurn.into()
            );
        } else {
            let status = match mode {
                "select" => ToolStatus::Completed,
                "fails" => ToolStatus::Failed,
                _ => ToolStatus::Pending, // no final report on a cancelled question
            };
            let snapshot = client_input(ns, &["chat-tools", &h, &s, &turn.to_string()], stdin);
            let encoded = serde_json::to_string(&snapshot).unwrap();
            assert!(!encoded.contains(stdin) && !encoded.contains("private-fixture"));
            assert_eq!(
                snapshot,
                Reply::ToolActivity {
                    session,
                    turn,
                    active: false,
                    interrupted: false,
                    truncated: false,
                    waiting: vec![],
                    tools: if mode == "cancel" {
                        vec![]
                    } else {
                        vec![ToolReport {
                            tool_call_id: "test-tool".into(),
                            status,
                        }]
                    },
                }
            );
            assert_eq!(
                ep.request(activity(host, turn, ControllerKey::generate()))
                    .await
                    .unwrap(),
                Failure::NotController.into()
            );
        }
        assert_eq!(
            ep.request(Request::Permissions { host }).await.unwrap(),
            Reply::PendingPermissions {
                permissions: vec![]
            }
        );
    }
    assert_eq!(client(ns, &["chat-close", &h, &s]), Reply::Stopped);
    println!(
        "PASS: private one-time ACP decision, replay, reconnect, completed, failed and unconfirmed tool results, cancellation and ordinary prompt"
    );
}

async fn exercise_same_tool_id(ep: &Endpoint, host: Uuid, ns: Uuid, dir: &Path, terminal: Uuid) {
    let h = host.to_string();
    let mut targets = Vec::new();
    for mode in ["select", "reject"] {
        let Reply::ConversationOpened { conversation, .. } =
            client(ns, &["chat-new", &h, "hermes", dir.to_str().unwrap()])
        else {
            panic!()
        };
        let session = conversation.session;
        let key = ControllerKey::generate();
        let Reply::TurnAccepted { turn } = ep
            .request(request(
                host,
                Change::PromptInteractive {
                    session,
                    text: format!("permission {mode}"),
                    controller_key: key,
                },
            ))
            .await
            .unwrap()
        else {
            panic!()
        };
        targets.push((session, turn, key));
    }
    let until = Instant::now() + Duration::from_secs(6);
    let permission = loop {
        let Reply::PendingPermissions { permissions } =
            ep.request(Request::Permissions { host }).await.unwrap()
        else {
            panic!()
        };
        if permissions.len() == 2 {
            // The two peers deliberately reuse the same tool, request and option IDs.
            assert_eq!(permissions[0].permission, permissions[1].permission);
            break permissions[0].permission;
        }
        assert!(Instant::now() < until);
        tokio::time::sleep(Duration::from_millis(30)).await;
    };
    let (a, turn, key) = targets[0];
    let (b, other_turn, other_key) = targets[1];
    let decide = |session, turn, controller_key| {
        request(
            host,
            Change::ResolvePermission {
                session,
                turn,
                permission,
                controller_key,
                decision: PermissionDecision::Select {
                    option_id: "fixture-read".into(),
                },
            },
        )
    };
    for (req, reason) in [
        (decide(terminal, turn, key), Failure::UnknownConversation),
        (decide(b, turn, key), Failure::WrongTurn),
        (decide(b, other_turn, key), Failure::NotController),
        (decide(a, turn, other_key), Failure::NotController),
    ] {
        assert_eq!(ep.request(req).await.unwrap(), reason.into());
    }
    for ((session, turn, key), option) in targets.into_iter().zip(["fixture-read", "fixture-deny"])
    {
        let secret = serde_json::to_value(key).unwrap();
        let accepted = client_input(
            ns,
            &[
                "chat-decide",
                &h,
                &session.to_string(),
                &turn.to_string(),
                &permission.to_string(),
                "select",
                option,
            ],
            secret.as_str().unwrap(),
        );
        assert_eq!(accepted, Reply::PermissionAccepted { permission });
        assert_eq!(
            read(ep, host, session, 5).await[4].event,
            Event::End {
                reason: "end_turn".into()
            }
        );
        assert_eq!(
            client(ns, &["chat-close", &h, &session.to_string()]),
            Reply::Stopped
        );
    }
    println!(
        "PASS: two ACP peers with identical tool and request IDs received independent allow and reject options"
    );
}
