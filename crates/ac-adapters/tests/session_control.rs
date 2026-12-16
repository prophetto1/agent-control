//! End-to-end test with the real public resolver and disposable child processes.
//! This test executable also impersonates the local commands. The child running
//! the assertions sees only the fixture directory on PATH, never the user's CLIs.
use ac_adapters::acp::{CancellationToken, StopReason};
use ac_adapters::control::{Input, Outcome, Profile, SessionKey, Target, Transport};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let name = std::env::args()
        .next()
        .as_deref()
        .map(Path::new)
        .and_then(Path::file_stem)
        .and_then(|s| s.to_str())
        .map(str::to_owned);
    if matches!(name.as_deref(), Some("codex" | "grok")) {
        assert!(std::env::var_os("AC_INBOX_PORT").is_none());
        assert!(std::env::var_os("AC_INBOX_TICKET").is_none());
        assert!(std::env::var_os("AC_FIXTURE_WORKDIR").is_some());
    }
    match name.as_deref() {
        Some("codex") if args.first().map(String::as_str) == Some("queue") => {
            assert_eq!(
                args,
                [
                    "queue",
                    "--thread",
                    "t:1",
                    "--message",
                    "literal $x & %test%"
                ]
            );
            println!("Queued message queued-42 for thread t:1.");
        }
        Some("codex") => {
            assert_eq!(args, ["app-server"]);
            peer(false);
        }
        Some("grok") if args.is_empty() => {
            println!("fixture-ready");
            std::io::stdout().flush().unwrap();
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            if line.trim() == "ping" {
                println!("pong-ok");
            }
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_line(&mut line).unwrap();
        }
        Some("grok") => {
            assert_eq!(args, ["agent", "--no-leader", "stdio"]);
            peer(true);
        }
        _ if args == ["--run-fixtures"] => {
            let root = std::env::current_dir().unwrap();
            assert_eq!(
                Path::new(&std::env::var_os("PATH").unwrap())
                    .canonicalize()
                    .unwrap(),
                root.canonicalize().unwrap()
            );
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(run(&root));
        }
        _ => {
            let tmp = tempfile::Builder::new()
                .prefix("ac-control-test-")
                .tempdir()
                .unwrap();
            let root = tmp.path().to_owned();
            for name in ["codex", "grok"] {
                let dst = root.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
                std::fs::hard_link(&exe, &dst)
                    .or_else(|_| std::fs::copy(&exe, &dst).map(|_| ()))
                    .unwrap();
            }
            let child = Command::new(&exe)
                .arg("--run-fixtures")
                .current_dir(&root)
                .env("PATH", &root)
                .env("AC_FIXTURE_WORKDIR", &root)
                .env("AC_INBOX_TICKET", "fixture")
                .env("AC_INBOX_PORT", "7")
                .status()
                .unwrap();
            assert!(child.success(), "session fixture subprocess failed");
            assert_eq!(
                std::fs::read_to_string(root.join("read-methods"))
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                ["initialize", "thread/list", "thread/items/list"]
            );
            tmp.close().unwrap();
            println!(
                "Session control PASS: native read-only log, bound queue, ACP list/load/turn, PTY I/O and shutdown"
            );
        }
    }
}

fn peer(acp: bool) {
    let mut out = std::io::stdout().lock();
    let mut log = (!acp).then(|| std::fs::File::create("read-methods").unwrap());
    for line in std::io::stdin().lock().lines() {
        let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let method = req["method"].as_str().unwrap();
        if let Some(log) = &mut log {
            writeln!(log, "{method}").unwrap();
            // An unrelated server request with the same numeric ID as a reply.
            writeln!(
                out,
                "{}",
                json!({"jsonrpc":"2.0","id":req["id"],"method":"server/request","params":{}})
            )
            .unwrap();
        }
        let result = match (acp, method) {
            (false, "initialize") => json!({"userAgent":"fixture"}),
            (false, "thread/list") => json!({"data":[{"id":"t:1","name":"fixture","updatedAt":1}]}),
            (false, "thread/items/list") => {
                assert_eq!(req["params"]["threadId"], "t:1");
                json!({"data":[{"turnId":"1","item":{"type":"agentMessage","text":"test reply","id":"r1"}}]})
            }
            (true, "initialize") => {
                json!({"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"list":{},"close":{}}}})
            }
            (true, "session/list") => {
                let root = std::env::var("AC_FIXTURE_WORKDIR").unwrap();
                assert_ne!(std::env::current_dir().unwrap(), Path::new(&root));
                json!({"sessions":[{"sessionId":"t:1","cwd":root,"title":"test"}]})
            }
            (true, "session/load") => {
                assert_eq!(req["params"]["sessionId"], "t:1");
                json!({})
            }
            (true, "session/prompt") => {
                assert_eq!(req["params"]["sessionId"], "t:1");
                assert_eq!(req["params"]["prompt"][0]["text"], "local test");
                json!({"stopReason":"end_turn"})
            }
            (true, "session/close") => json!({}),
            _ => panic!("unexpected method {method}"),
        };
        writeln!(
            out,
            "{}",
            json!({"jsonrpc":"2.0","id":req["id"],"result":result})
        )
        .unwrap();
        out.flush().unwrap();
    }
}

async fn run(cwd: &Path) {
    assert!(std::env::var_os("AC_INBOX_TICKET").is_some());
    assert!(std::env::var_os("AC_INBOX_PORT").is_some());
    let codex = Profile::resolve("codex-cli").unwrap();
    let grok = Profile::resolve("grok").unwrap();
    let mut reader = codex.reader().await.unwrap();
    let rows = reader.list().await.unwrap();
    assert_eq!(rows[0].id, "t:1");
    let target = SessionKey::from_board("codex:t:1").unwrap();
    let other = SessionKey::from_board("hermes:t:1").unwrap();
    assert!(reader.transcript(&other, 40).await.is_err());
    let transcript = reader.transcript(&target, 40).await.unwrap();
    assert_eq!(transcript.latest_assistant.as_deref(), Some("test reply"));
    reader.close().await;
    let mut native = codex.open(Target::Existing("t:1")).await.unwrap();
    assert_eq!(native.key(), &target);
    assert!(native.submit(Input::Keys("do not write")).await.is_err());
    let out = native
        .submit(Input::Queue("literal $x & %test%"))
        .await
        .unwrap();
    let Outcome::Queued(receipt) = out else {
        panic!("expected a queue admission")
    };
    assert_eq!(receipt.submission_id, "queued-42");
    native.close().await.unwrap();
    let list = grok.list_structured().await.unwrap();
    assert!(list.can_load && !list.truncated);
    let entry = &list.sessions[0];
    assert_eq!(entry.key().profile(), "grok-build");
    assert_eq!(entry.reported_directory(), cwd);
    assert!(entry.load_in(cwd.parent().unwrap()).await.is_err());
    let mut session = entry.load_in(cwd).await.unwrap();
    assert_eq!(session.key(), entry.key());
    assert_ne!(session.key(), &target);
    assert_eq!(session.key().transport(), Transport::Acp);
    assert_eq!(session.key().id(), "t:1");
    assert!(session.submit(Input::Queue("do not queue")).await.is_err());
    let _updates = session.take_updates().unwrap();
    assert!(session.take_updates().is_err());
    let outcome = session
        .submit(Input::Turn {
            text: "local test",
            cancel: CancellationToken::new(),
            budget: Duration::from_secs(5),
        })
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::TurnEnded(StopReason::EndTurn)));
    session.close().await.unwrap();
    let mut terminal = grok.open(Target::Terminal(cwd)).await.unwrap();
    assert_eq!(terminal.key().profile(), "grok-build");
    assert_eq!(terminal.key().transport(), Transport::Pty);
    assert!(terminal.submit(Input::Queue("not a queue")).await.is_err());
    for text in ["fixture-ready", "pong-ok"] {
        tokio::time::timeout(Duration::from_secs(6), async {
            while !terminal.screen().unwrap().contains(text) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        if text == "fixture-ready" {
            assert!(terminal.resize(0, 80).is_err());
            terminal.resize(35, 100).unwrap();
            let outcome = terminal.submit(Input::Keys("ping\r")).await.unwrap();
            assert!(matches!(outcome, Outcome::KeysWritten));
        }
    }
    terminal.close().await.unwrap();
}
