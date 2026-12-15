use std::{collections::HashSet, process::Stdio, time::Duration};

use amsd::{
    new_capability,
    wire::{EnrolledSession, Family},
};
use hc_core::{AttachInfo, HermesClient};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
};

use super::{
    Binding, Daemon, HERMES_LAUNCH, Result, Settings, TURN_BUDGET, TURN_PROMPT, field, write_frame,
};

const ACP_RPC_BUDGET: Duration = Duration::from_secs(60);

pub(super) struct Acp {
    child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    sequence: u64,
    pub session_ref: String,
}

impl Acp {
    pub async fn open(config: &Settings, daemon: &Daemon, binding: &Binding) -> Result<Self> {
        let mut child = Command::new(&config.hermes)
            .current_dir(&config.working_dir)
            .arg("acp")
            .env("HERMES_HOME", &config.hermes_home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "hermes_acp_start_failed")?;
        let input = child.stdin.take().ok_or("hermes_acp_pipe_unavailable")?;
        let output =
            BufReader::new(child.stdout.take().ok_or("hermes_acp_pipe_unavailable")?).lines();
        let mut acp = Acp {
            child,
            input,
            output,
            sequence: 0,
            session_ref: String::new(),
        };
        acp.call(
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{}}),
        )
        .await?;
        let servers = json!([{
            "type": "stdio", "name": "ac_inbox", "command": daemon.shim, "args": [],
            "env": [
                {"name":"AC_INBOX_PORT","value":daemon.port.to_string()},
                {"name":"AC_INBOX_TICKET","value":binding.ticket},
            ],
        }]);
        let cwd = &config.working_dir;
        if let Some(id) = &binding.expected {
            acp.call(
                "session/load",
                json!({"cwd":cwd,"sessionId":id,"mcpServers":servers}),
            )
            .await?;
            acp.session_ref = id.clone();
        } else {
            let result = acp
                .call("session/new", json!({"cwd":cwd,"mcpServers":servers}))
                .await?;
            acp.session_ref = field(&result, "sessionId")?.into();
        }
        Ok(acp)
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.sequence += 1;
        let request = json!({"jsonrpc":"2.0","id":self.sequence,"method":method,"params":params});
        write_frame(&mut self.input, &request).await?;
        tokio::time::timeout(ACP_RPC_BUDGET, async {
            while let Some(line) = self
                .output
                .next_line()
                .await
                .map_err(|_| "hermes_acp_pipe_unavailable")?
            {
                let Ok(row) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if row["id"].as_u64() == Some(self.sequence) && row.get("method").is_none() {
                    if row.get("error").is_some() {
                        return Err("hermes_acp_request_failed");
                    }
                    return Ok(row["result"].clone());
                }
                self.reply_to_server(&row).await?;
            }
            Err("hermes_acp_pipe_unavailable")
        })
        .await
        .map_err(|_| "hermes_acp_timeout")?
    }

    async fn reply_to_server(&mut self, row: &Value) -> Result<()> {
        if let (Some(id), Some(method)) = (row.get("id"), row["method"].as_str()) {
            let result = if method == "session/request_permission" {
                json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}})
            } else {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported by the pilot"}})
            };
            write_frame(&mut self.input, &result).await?;
        }
        Ok(())
    }

    async fn drain(mut self) -> Result<()> {
        while let Some(line) = self
            .output
            .next_line()
            .await
            .map_err(|_| "hermes_acp_pipe_unavailable")?
        {
            if let Ok(row) = serde_json::from_str::<Value>(&line) {
                self.reply_to_server(&row).await?;
            }
        }
        self.child
            .wait()
            .await
            .map_err(|_| "hermes_acp_shutdown_failed")?;
        Ok(())
    }
}

async fn connect(config: &Settings) -> Result<HermesClient> {
    let attach = tokio::time::timeout(
        Duration::from_secs(30),
        Command::new(&config.hermes)
            .current_dir(&config.working_dir)
            .env("HERMES_HOME", &config.hermes_home)
            .args(["gateway", "attach", "--json"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "hermes_gateway_timeout")?
    .map_err(|_| "hermes_gateway_unavailable")?;
    if !attach.status.success() {
        return Err("hermes_gateway_unavailable");
    }
    let ticket: AttachInfo =
        serde_json::from_slice(&attach.stdout).map_err(|_| "hermes_attach_invalid")?;
    let url = reqwest::Url::parse(&ticket.url).map_err(|_| "hermes_attach_invalid")?;
    if url.scheme() != "ws" || url.host_str() != Some("127.0.0.1") || !url.username().is_empty() {
        return Err("hermes_gateway_not_loopback");
    }
    HermesClient::connect(&ticket)
        .await
        .map_err(|_| "hermes_gateway_unavailable")
}

pub(super) async fn prompt(
    config: &Settings,
    daemon: &Daemon,
    sessions: &[EnrolledSession],
    prompt: &str,
) -> Result<usize> {
    let peer = sessions
        .iter()
        .find(|row| row.address.family == Family::Codex)
        .ok_or("missing_codex_thread")?;
    let selected = sessions
        .iter()
        .find(|row| row.address.family == Family::Hermes)
        .ok_or("missing_hermes_session")?;
    let binding = daemon
        .prepare(
            HERMES_LAUNCH,
            Family::Hermes,
            Some(selected.address.session_ref.clone()),
            peer.address.clone(),
        )
        .await?;
    let acp = Acp::open(config, daemon, &binding).await?;
    let session = acp.session_ref.clone();
    let drain = tokio::spawn(acp.drain());
    let result = run_turn(config, daemon, &binding, &session, prompt).await;
    drain.abort();
    let _ = drain.await;
    result
}

async fn run_turn(
    config: &Settings,
    daemon: &Daemon,
    binding: &Binding,
    session: &str,
    prompt: &str,
) -> Result<usize> {
    let mut gateway = connect(config).await?;
    gateway
        .rpc("client.capabilities", json!({"server_requests":true}))
        .await
        .map_err(|_| "hermes_gateway_unavailable")?;
    gateway
        .rpc("session.resume", json!({"session_id":session}))
        .await
        .map_err(|_| "hermes_native_session_unavailable")?;
    gateway.capture_turn_events();
    let accepted = gateway.rpc("prompt.submit", json!({
        "session_id":session,"submission_id":new_capability(),"text":format!("{prompt}{TURN_PROMPT}"),
    })).await.map_err(|_| "hermes_turn_admission_failed")?;
    let turn_id = field(&accepted, "admission_id")?;
    let receipt_input = json!({"session_id":session,"admission_id":turn_id});
    tokio::time::timeout(Duration::from_secs(25), async {
        loop {
            let receipt = gateway
                .rpc("prompt.receipt", receipt_input.clone())
                .await
                .map_err(|_| "hermes_native_turn_unavailable")?;
            match receipt["status"].as_str() {
                Some("started") => return Ok(()),
                Some("terminal" | "unknown") => return Err("hermes_native_turn_finished_early"),
                _ => tokio::time::sleep(Duration::from_millis(75)).await,
            }
        }
    })
    .await
    .map_err(|_| "hermes_native_turn_unavailable")??;
    daemon.activate(binding, session).await?;
    let mut turn = daemon.observe(binding, session, turn_id).await?;
    let mut reads = HashSet::new();
    let outcome = tokio::time::timeout(TURN_BUDGET, async {
        loop {
            let Some(event) = gateway
                .next_turn_event(Duration::from_secs(7))
                .await
                .map_err(|_| "hermes_turn_stream_unavailable")?
            else {
                continue;
            };
            if event["session_id"] != session {
                continue;
            }
            if event["type"] == "session.replay_gap" {
                return Err("hermes_turn_stream_gap");
            }
            if event["admission_id"] != turn_id {
                continue;
            }
            let payload = &event["payload"];
            match event["type"].as_str() {
                Some("tool.start") => {
                    let name = payload["tool_name"]
                        .as_str()
                        .or_else(|| payload["name"].as_str());
                    if name.is_some_and(|name| {
                        name.starts_with("mcp__editor_ac_inbox_") && name.ends_with("__ams_read")
                    }) {
                        reads.insert(field(payload, "tool_call_id")?.to_owned());
                    }
                }
                Some("tool.complete") => {
                    let call = field(payload, "tool_call_id")?;
                    if reads.remove(call)
                        && payload["is_error"] == false
                        && let Some(text) = payload["result"].as_str()
                        && let Ok(result) = serde_json::from_str::<Value>(text)
                        && let Some(inner) = result["result"].as_str()
                    {
                        // The gateway wraps MCP text in `result`. Truncated previews have
                        // `output` and `truncated` fields and cannot supply receipt evidence.
                        turn.read_payload(call, inner);
                    }
                }
                Some("message.complete") => {
                    if payload["outcome"] == "failed" || payload["outcome"] == "cancelled" {
                        return Err("hermes_turn_failed");
                    }
                    return Ok(payload["text"].as_str().unwrap_or_default().to_owned());
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap_or(Err("hermes_turn_timeout"));
    let _ = gateway.close().await;
    match outcome {
        Ok(text) => turn.finish(daemon, &text).await,
        Err(code) => {
            let _ = turn.finish(daemon, "").await;
            Err(code)
        }
    }
}
