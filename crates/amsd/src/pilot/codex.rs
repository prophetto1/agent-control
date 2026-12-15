use std::{
    fs::{self, File},
    io::{BufRead, BufReader as FileReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use amsd::wire::{EnrolledSession, Family};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

use super::{CODEX_LAUNCH, Daemon, Result, Settings, TURN_BUDGET, TURN_PROMPT, Turn, field};

fn rollout(home: &Path, thread: &str) -> Result<PathBuf> {
    let suffix = format!("-{thread}.jsonl");
    let mut folders = vec![home.join("sessions")];
    let mut found = None;
    while let Some(folder) = folders.pop() {
        let entries = fs::read_dir(folder).map_err(|_| "codex_rollout_unavailable")?;
        for entry in entries {
            let entry = entry.map_err(|_| "codex_rollout_unavailable")?;
            let kind = entry.file_type().map_err(|_| "codex_rollout_unavailable")?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() && entry.file_name().to_string_lossy().ends_with(&suffix) {
                if found.is_some() {
                    return Err("codex_rollout_ambiguous");
                }
                found = Some(entry.path());
            }
        }
    }
    found.ok_or("codex_rollout_unavailable")
}

async fn wait_for_native_turn(path: &Path, offset: u64, marker: &str) -> Result<String> {
    let mut file = File::open(path).map_err(|_| "codex_rollout_unavailable")?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| "codex_rollout_unavailable")?;
    let mut reader = FileReader::new(file);
    tokio::time::timeout(Duration::from_secs(25), async {
        let mut complete = offset;
        let mut line = Vec::new();
        let mut started: Option<String> = None;
        let mut context_matches = false;
        loop {
            line.clear();
            let bytes = reader
                .read_until(b'\n', &mut line)
                .map_err(|_| "codex_rollout_unavailable")?;
            if bytes == 0 || !line.ends_with(b"\n") {
                reader
                    .seek(SeekFrom::Start(complete))
                    .map_err(|_| "codex_rollout_unavailable")?;
                tokio::time::sleep(Duration::from_millis(40)).await;
                continue;
            }
            complete += bytes as u64;
            let Ok(row) = serde_json::from_slice::<Value>(&line) else {
                continue;
            };
            if row["type"] == "event_msg"
                && matches!(
                    row["payload"]["type"].as_str(),
                    Some("task_started" | "turn_started")
                )
            {
                if started.is_some() {
                    return Err("codex_native_turn_ambiguous");
                }
                started = Some(field(&row["payload"], "turn_id")?.into());
            } else if row["type"] == "turn_context" {
                context_matches =
                    started.is_some() && row["payload"]["turn_id"].as_str() == started.as_deref();
            } else if context_matches
                && row["type"] == "response_item"
                && row["payload"]["role"] == "user"
                && row["payload"]["content"].as_array().is_some_and(|parts| {
                    parts.iter().any(|part| {
                        part["type"] == "input_text"
                            && part["text"]
                                .as_str()
                                .is_some_and(|text| text.ends_with(marker))
                    })
                })
            {
                return started.ok_or("codex_native_turn_unavailable");
            }
        }
    })
    .await
    .map_err(|_| "codex_native_turn_unavailable")?
}

pub(super) async fn prompt(
    config: &Settings,
    daemon: &Daemon,
    sessions: &[EnrolledSession],
    prompt: &str,
) -> Result<usize> {
    let peer = sessions
        .iter()
        .find(|s| s.address.family == Family::Hermes)
        .ok_or("missing_hermes_session")?;
    let thread = &config.codex_thread;
    let path = rollout(&config.codex_home, thread)?;
    let offset = fs::metadata(&path)
        .map_err(|_| "codex_rollout_unavailable")?
        .len();
    let binding = daemon
        .prepare(
            CODEX_LAUNCH,
            Family::Codex,
            Some(thread.clone()),
            peer.address.clone(),
        )
        .await?;
    let mcp_path = serde_json::to_string(&daemon.shim).map_err(|_| "mcp_shim_path_invalid")?;
    let mut args = vec![
        "exec".to_owned(),
        "--json".into(),
        "--skip-git-repo-check".into(),
        "--ignore-rules".into(),
        "--trust".into(),
        "--sandbox".into(),
        "read-only".into(),
    ];
    for entry in [
        format!("mcp_servers.ac_inbox.command={mcp_path}"),
        "mcp_servers.ac_inbox.env_vars=[\"AC_INBOX_PORT\",\"AC_INBOX_TICKET\"]".into(),
        "mcp_servers.ac_inbox.enabled_tools=[\"ams_inbox\",\"ams_read\",\"ams_send\"]".into(),
        "mcp_servers.ac_inbox.tools.ams_inbox.approval_mode=\"approve\"".into(),
        "mcp_servers.ac_inbox.tools.ams_read.approval_mode=\"approve\"".into(),
        "mcp_servers.ac_inbox.tools.ams_send.approval_mode=\"approve\"".into(),
        "shell_environment_policy.exclude=[\"AC_INBOX_PORT\",\"AC_INBOX_TICKET\"]".into(),
    ] {
        args.push("-c".into());
        args.push(entry);
    }
    args.extend(["resume".into(), thread.clone(), "-".into()]);
    let mut child = Command::new(&config.codex)
        .args(args)
        .current_dir(&config.working_dir)
        .env("CODEX_HOME", &config.codex_home)
        .env("AC_INBOX_PORT", daemon.port.to_string())
        .env("AC_INBOX_TICKET", &binding.ticket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "codex_start_failed")?;
    let mut stdin = child.stdin.take().ok_or("codex_pipe_unavailable")?;
    let marker = format!("[ac-inbox-turn:{}]", uuid::Uuid::new_v4());
    stdin
        .write_all(format!("{prompt}{TURN_PROMPT}\n\n{marker}").as_bytes())
        .await
        .map_err(|_| "codex_pipe_unavailable")?;
    stdin
        .shutdown()
        .await
        .map_err(|_| "codex_pipe_unavailable")?;
    drop(stdin);
    let mut lines = BufReader::new(child.stdout.take().ok_or("codex_pipe_unavailable")?).lines();
    let mut observed = false;
    let mut turn: Option<Turn> = None;
    let mut last_reply = String::new();
    let result = tokio::time::timeout(TURN_BUDGET, async {
        while let Some(line) = lines
            .next_line()
            .await
            .map_err(|_| "codex_event_stream_failed")?
        {
            let Ok(event) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            match event["type"].as_str() {
                Some("thread.started") => {
                    if event["thread_id"] != *thread || observed {
                        return Err("native_session_mismatch");
                    }
                    observed = true;
                }
                Some("turn.started") if observed && turn.is_none() => {
                    let turn_id = wait_for_native_turn(&path, offset, &marker).await?;
                    daemon.activate(&binding, thread).await?;
                    turn = Some(daemon.observe(&binding, thread, &turn_id).await?);
                }
                Some("item.completed") => {
                    let item = &event["item"];
                    if item["type"] == "agent_message" {
                        last_reply = item["text"].as_str().unwrap_or_default().into();
                    } else if item["type"] == "mcp_tool_call"
                        && item["server"] == "ac_inbox"
                        && item["tool"] == "ams_read"
                        && item["status"] == "completed"
                        && let Some(turn) = &mut turn
                    {
                        turn.read_result(field(item, "id")?, &item["result"]);
                    }
                }
                Some("turn.completed") => {
                    return turn
                        .take()
                        .ok_or("codex_native_turn_unavailable")?
                        .finish(daemon, &last_reply)
                        .await;
                }
                Some("turn.failed") => return Err("codex_turn_failed"),
                _ => {}
            }
        }
        Err("codex_event_stream_closed")
    })
    .await
    .unwrap_or(Err("codex_turn_timeout"));
    if let Some(turn) = turn {
        let _ = turn.finish(daemon, "").await;
    }
    if result.is_err() {
        let _ = child.kill().await;
        return result;
    }
    let status = tokio::time::timeout(Duration::from_secs(8), child.wait())
        .await
        .map_err(|_| "codex_shutdown_timeout")?
        .map_err(|_| "codex_shutdown_failed")?;
    if !status.success() {
        return Err("codex_turn_failed");
    }
    result
}
