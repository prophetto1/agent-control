mod codex;
mod hermes;

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use amsd::{
    client::{Client, Ready, Startup},
    new_capability, sha256,
    wire::{
        Activate, Address, Basis, CloseObserver, DesktopStartup, EnrolledSession, Family,
        OpenObserver, Receipt, Recover, Reserve,
    },
};
use serde::Deserialize;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
};

type Result<T> = std::result::Result<T, &'static str>;

const CODEX_LAUNCH: &str = "pilot-codex";
const HERMES_LAUNCH: &str = "pilot-hermes";
const TURN_BUDGET: Duration = Duration::from_secs(180);
const TURN_PROMPT: &str = "\nWhen you read an AC inbox message, include its receipt_nonce in your reply so the local inbox can verify that this turn received it.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    data_dir: PathBuf,
    desktop: PathBuf,
    codex: PathBuf,
    codex_home: PathBuf,
    codex_thread: String,
    hermes: PathBuf,
    hermes_home: PathBuf,
    hermes_session: Option<String>,
    working_dir: PathBuf,
}

impl Settings {
    fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path).map_err(|_| "pilot_config_unreadable")?;
        let config: Self = serde_json::from_str(&content).map_err(|_| "pilot_config_invalid")?;
        for dir in [
            &config.data_dir,
            &config.codex_home,
            &config.hermes_home,
            &config.working_dir,
        ] {
            if !dir.is_absolute() {
                return Err("pilot_paths_must_be_absolute");
            }
            std::fs::create_dir_all(dir).map_err(|_| "pilot_directory_unavailable")?;
        }
        let codex_home = config
            .codex_home
            .canonicalize()
            .map_err(|_| "codex_home_unavailable")?;
        let hermes_home = config
            .hermes_home
            .canonicalize()
            .map_err(|_| "hermes_home_unavailable")?;
        let temp = std::env::temp_dir()
            .canonicalize()
            .map_err(|_| "temp_path_unavailable")?;
        let normal_codex = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|p| p.join(".codex"));
        let normal_hermes = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("hermes"));
        if codex_home.starts_with(temp)
            || codex_home == hermes_home
            || normal_codex.and_then(|p| p.canonicalize().ok()).as_ref() == Some(&codex_home)
            || normal_hermes.and_then(|p| p.canonicalize().ok()).as_ref() == Some(&hermes_home)
        {
            return Err("controlled_profiles_required");
        }
        if uuid::Uuid::parse_str(&config.codex_thread).is_err() {
            return Err("codex_thread_invalid");
        }
        for binary in [&config.desktop, &config.codex, &config.hermes] {
            if !binary.is_absolute() {
                return Err("pilot_binary_paths_must_be_absolute");
            }
        }
        Ok(config)
    }
}

struct Daemon {
    child: Child,
    stdin: ChildStdin,
    control: Client,
    owner: String,
    port: u16,
    shim: PathBuf,
}

impl Daemon {
    async fn start(config: &Settings) -> Result<Self> {
        let executable = std::env::current_exe().map_err(|_| "pilot_launcher_unavailable")?;
        let shim = executable.with_file_name(if cfg!(windows) {
            "ams-mcp.exe"
        } else {
            "ams-mcp"
        });
        if !shim.is_file() {
            return Err("mcp_shim_missing");
        }
        let mut child = Command::new(executable)
            .arg("--data-dir")
            .arg(&config.data_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "daemon_start_failed")?;
        let mut stdin = child.stdin.take().ok_or("daemon_pipe_missing")?;
        let mut stdout = BufReader::new(child.stdout.take().ok_or("daemon_pipe_missing")?).lines();
        let owner = new_capability();
        let supervisor = new_capability();
        write_frame(
            &mut stdin,
            &Startup {
                owner: owner.clone(),
                supervisor: supervisor.clone(),
            },
        )
        .await?;
        let line = tokio::time::timeout(Duration::from_secs(10), stdout.next_line())
            .await
            .map_err(|_| "daemon_start_timeout")?
            .map_err(|_| "daemon_pipe_missing")?
            .ok_or("daemon_start_failed")?;
        let Ready { port } = serde_json::from_str(&line).map_err(|_| "daemon_ready_invalid")?;
        let control = Client::new(port, supervisor).map_err(|_| "daemon_start_failed")?;
        Ok(Self {
            child,
            stdin,
            control,
            owner,
            port,
            shim,
        })
    }

    async fn stop(mut self) -> Result<()> {
        self.stdin
            .shutdown()
            .await
            .map_err(|_| "daemon_stop_failed")?;
        drop(self.stdin);
        tokio::time::timeout(Duration::from_secs(10), self.child.wait())
            .await
            .map_err(|_| "daemon_stop_timeout")?
            .map_err(|_| "daemon_stop_failed")?;
        Ok(())
    }

    async fn prepare(
        &self,
        launch: &str,
        family: Family,
        selected: Option<String>,
        peer: Address,
    ) -> Result<Binding> {
        let metadata_path = format!("/v1/bindings/by-launch/{launch}");
        let metadata = self.control.get(&metadata_path, &[]).await;
        let mut expected = selected.clone();
        let response = match metadata {
            Ok(state) => {
                if let Some(session) = state["session_ref"].as_str() {
                    if selected.as_deref().is_some_and(|chosen| chosen != session) {
                        return Err("pilot_pair_changed");
                    }
                    expected = Some(session.into());
                }
                self.recover(launch, state).await?
            }
            Err(error) if error.status == Some(404) => {
                let request = Reserve {
                    family,
                    session_ref: selected,
                    peer_ref: peer,
                    launch_ref: launch.into(),
                };
                self.reserve(&request, &metadata_path).await?
            }
            Err(_) => return Err("binding_lookup_failed"),
        };
        Ok(Binding {
            id: field(&response, "binding_id")?.into(),
            generation: generations(&response)?,
            ticket: field(&response, "ticket")?.into(),
            launch: launch.into(),
            expected,
        })
    }

    async fn reserve(&self, request: &Reserve, metadata_path: &str) -> Result<Value> {
        for _ in 0..3 {
            match self.control.post("/v1/bindings", request).await {
                Ok(ticket) => return Ok(ticket),
                Err(error)
                    if error.status.is_none() || error.code == "bootstrap_recovery_required" =>
                {
                    match self.control.get(metadata_path, &[]).await {
                        Ok(committed) => return self.recover(&request.launch_ref, committed).await,
                        Err(error) if error.status == Some(404) => continue,
                        Err(_) => return Err("binding_reservation_unavailable"),
                    }
                }
                Err(_) => return Err("binding_reservation_rejected"),
            }
        }
        Err("binding_reservation_unavailable")
    }

    async fn recover(&self, launch: &str, mut metadata: Value) -> Result<Value> {
        let path = format!("/v1/bindings/{}/recover", field(&metadata, "binding_id")?);
        for _ in 0..2 {
            let expected_generation = generations(&metadata)?;
            let body = Recover {
                launch_ref: launch.into(),
                expected_generation,
                operation_id: new_capability(),
            };
            match self.control.post(&path, &body).await {
                Ok(ticket) => return Ok(ticket),
                Err(error)
                    if error.status.is_none() || error.code == "bootstrap_recovery_required" =>
                {
                    metadata = self
                        .control
                        .get(&format!("/v1/bindings/by-launch/{launch}"), &[])
                        .await
                        .map_err(|_| "binding_recovery_unavailable")?;
                    if generations(&metadata)? == expected_generation {
                        return self
                            .control
                            .post(&path, &body)
                            .await
                            .map_err(|_| "binding_recovery_unavailable");
                    }
                }
                Err(_) => return Err("binding_recovery_rejected"),
            }
        }
        Err("binding_recovery_unavailable")
    }

    async fn activate(&self, binding: &Binding, session: &str) -> Result<()> {
        if binding
            .expected
            .as_deref()
            .is_some_and(|expected| expected != session)
        {
            return Err("native_session_mismatch");
        }
        self.control
            .post(
                &format!("/v1/bindings/{}/activate", binding.id),
                &Activate {
                    generation: binding.generation,
                    launch_ref: binding.launch.clone(),
                    observed_session_ref: session.into(),
                },
            )
            .await
            .map_err(|_| "binding_activation_failed")?;
        Ok(())
    }

    async fn revoke_pair(&self) -> Result<()> {
        for launch in [CODEX_LAUNCH, HERMES_LAUNCH] {
            let path = format!("/v1/bindings/by-launch/{launch}");
            match self.control.get(&path, &[]).await {
                Ok(binding) if binding["phase"] != "revoked" => {
                    let id = field(&binding, "binding_id")?;
                    self.control
                        .post(
                            &format!("/v1/bindings/{id}/revoke"),
                            &amsd::wire::Revoke {
                                generation: generations(&binding)?,
                                operation_id: new_capability(),
                            },
                        )
                        .await
                        .map_err(|_| "binding_revocation_unavailable")?;
                }
                Ok(_) => {}
                Err(error) if error.status == Some(404) => {}
                Err(_) => return Err("binding_revocation_unavailable"),
            }
        }
        Ok(())
    }

    async fn observe(&self, binding: &Binding, session: &str, turn: &str) -> Result<Turn> {
        let result = self
            .control
            .post(
                &format!("/v1/bindings/{}/receipt-observers", binding.id),
                &OpenObserver {
                    generation: binding.generation,
                    launch_ref: binding.launch.clone(),
                    observed_session_ref: session.into(),
                    native_turn_ref: turn.into(),
                },
            )
            .await
            .map_err(|_| "receipt_observer_unavailable")?;
        let observer = field(&result, "observer_id")?.into();
        let client = Client::new(self.port, field(&result, "observer_grant")?.into())
            .map_err(|_| "receipt_observer_unavailable")?;
        Ok(Turn {
            observer,
            client,
            native: turn.into(),
            generation: binding.generation,
            evidence: Vec::new(),
        })
    }

    async fn open_desktop(&self, config: &Settings, sessions: &[EnrolledSession]) -> Result<Child> {
        let mut command = Command::new(&config.desktop);
        command
            .arg("--inbox-pilot")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
            .env("CODEX_HOME", &config.codex_home)
            .env("HERMES_HOME", &config.hermes_home);
        let mut child = command.spawn().map_err(|_| "desktop_start_failed")?;
        let mut stdin = child.stdin.take().ok_or("desktop_pipe_missing")?;
        write_frame(
            &mut stdin,
            &DesktopStartup {
                port: self.port,
                owner: self.owner.clone(),
                sessions: sessions.to_vec(),
            },
        )
        .await?;
        stdin.shutdown().await.map_err(|_| "desktop_pipe_missing")?;
        Ok(child)
    }
}

struct Binding {
    id: String,
    generation: i64,
    ticket: String,
    launch: String,
    expected: Option<String>,
}

struct Turn {
    observer: String,
    client: Client,
    native: String,
    generation: i64,
    evidence: Vec<ReadEvidence>,
}

struct ReadEvidence {
    call: String,
    attempt: String,
    nonce: String,
}

impl Turn {
    fn read_result(&mut self, call: &str, result: &Value) {
        // Only complete, native read-tool results reach this method. Ignore truncated JSON.
        let contents = result.get("content").unwrap_or(result);
        let Some(parts) = contents.as_array() else {
            return;
        };
        for part in parts {
            if let Some(text) = part["text"].as_str() {
                self.read_payload(call, text);
            }
        }
    }

    fn read_payload(&mut self, call: &str, text: &str) {
        let Ok(payload) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let (Some(attempt), Some(nonce), Some(_body)) = (
            payload["attempt_id"].as_str(),
            payload["receipt_nonce"].as_str(),
            payload["text"].as_str(),
        ) else {
            return;
        };
        if nonce.len() == 64 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            self.evidence.push(ReadEvidence {
                call: call.into(),
                attempt: attempt.into(),
                nonce: nonce.into(),
            });
        }
    }

    async fn finish(self, daemon: &Daemon, final_text: &str) -> Result<usize> {
        let mut recorded = 0;
        let mut rejected = false;
        for evidence in self.evidence {
            if !final_text.contains(&evidence.nonce) {
                continue;
            }
            let receipt = Receipt {
                attempt_id: evidence.attempt,
                call_ref: evidence.call,
                native_turn_ref: self.native.clone(),
                basis: Basis::TurnEvidence,
                evidence_digest: sha256(&evidence.nonce),
            };
            if self.client.post("/v1/receipts", &receipt).await.is_ok() {
                recorded += 1;
            } else {
                rejected = true;
            }
        }
        daemon
            .control
            .post(
                &format!("/v1/receipt-observers/{}/close", self.observer),
                &CloseObserver {
                    generation: self.generation,
                    native_turn_ref: self.native,
                    operation_id: new_capability(),
                },
            )
            .await
            .map_err(|_| "receipt_observer_close_failed")?;
        if rejected {
            return Err("receipt_evidence_rejected");
        }
        Ok(recorded)
    }
}

async fn write_frame(pipe: &mut ChildStdin, value: &impl serde::Serialize) -> Result<()> {
    let mut frame = serde_json::to_vec(value).map_err(|_| "pilot_frame_invalid")?;
    frame.push(b'\n');
    pipe.write_all(&frame)
        .await
        .map_err(|_| "pilot_pipe_closed")?;
    pipe.flush().await.map_err(|_| "pilot_pipe_closed")
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or("pilot_response_invalid")
}

fn generations(value: &Value) -> Result<i64> {
    value["generation"]
        .as_i64()
        .filter(|number| *number > 0)
        .ok_or("pilot_generation_invalid")
}

async fn establish(daemon: &Daemon, config: &Settings) -> Result<Vec<EnrolledSession>> {
    let codex = Address {
        family: Family::Codex,
        session_ref: config.codex_thread.clone(),
    };
    let binding = daemon
        .prepare(
            HERMES_LAUNCH,
            Family::Hermes,
            config.hermes_session.clone(),
            codex.clone(),
        )
        .await?;
    let hermes = hermes::Acp::open(config, daemon, &binding).await?;
    daemon.activate(&binding, &hermes.session_ref).await?;
    let hermes = Address {
        family: Family::Hermes,
        session_ref: hermes.session_ref.clone(),
    };
    Ok(vec![
        EnrolledSession {
            address: hermes,
            label: "Hermes · Controlled session".into(),
        },
        EnrolledSession {
            address: codex,
            label: "Codex · Controlled thread".into(),
        },
    ])
}

pub(super) async fn run(path: &Path) -> Result<()> {
    let config = Settings::load(path)?;
    let mut daemon = Daemon::start(&config).await?;
    let sessions = establish(&daemon, &config).await?;
    let mut desktop = Some(daemon.open_desktop(&config, &sessions).await?);
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    println!("Inbox pilot ready. Commands: codex <prompt>, hermes <prompt>, open, restart, quit.");
    std::io::stdout().flush().ok();
    while let Some(line) = stdin
        .next_line()
        .await
        .map_err(|_| "supervisor_input_failed")?
    {
        let (command, prompt) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        match command {
            "codex" | "hermes" if !prompt.is_empty() => {
                let outcome = if command == "codex" {
                    codex::prompt(&config, &daemon, &sessions, prompt).await
                } else {
                    hermes::prompt(&config, &daemon, &sessions, prompt).await
                };
                match outcome {
                    Ok(received) => {
                        println!("{command} turn finished. Verified receipts: {received}.")
                    }
                    Err(code) => println!("{command} pilot error: {code}"),
                }
            }
            "open" | "restart" => {
                if let Some(child) = &mut desktop {
                    match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
                        Ok(Ok(_)) => {}
                        Ok(Err(_)) => return Err("desktop_status_unavailable"),
                        Err(_) => {
                            println!("Close the pilot desktop before reopening it.");
                            std::io::stdout().flush().ok();
                            continue;
                        }
                    }
                }
                if command == "restart" {
                    daemon.stop().await?;
                    daemon = Daemon::start(&config).await?;
                }
                desktop = Some(daemon.open_desktop(&config, &sessions).await?);
                println!("Inbox pilot desktop opened.");
            }
            "quit" => break,
            "" => {}
            _ => println!("Use codex <prompt>, hermes <prompt>, open, restart or quit."),
        }
        std::io::stdout().flush().ok();
    }
    let revoked = daemon.revoke_pair().await;
    let stopped = daemon.stop().await;
    revoked.and(stopped)
}
