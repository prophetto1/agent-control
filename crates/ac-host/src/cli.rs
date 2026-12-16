//! One request per client invocation. Reads and writes are explicit.
use crate::{Change, ControllerKey, Endpoint, PermissionDecision, Reply, Request};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    io::Read,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr::null,
    time::Duration,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_TIMEOUT},
    System::Threading::{
        CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject,
    },
};

const USAGE: &str = "ac-host start | serve | list
ac-host launch HOST PROFILE ABSOLUTE_DIRECTORY
ac-host screen HOST SESSION
ac-host output HOST SESSION BYTE_CURSOR
ac-host keys HOST SESSION      (literal UTF-8 from stdin)
ac-host resize HOST SESSION ROWS COLUMNS
ac-host stop HOST SESSION
ac-host chat-new HOST PROFILE ABSOLUTE_DIRECTORY
ac-host chat-list HOST
ac-host chat-read HOST SESSION EVENT_CURSOR
ac-host chat-send HOST SESSION (one UTF-8 turn from stdin)
ac-host chat-send-interactive HOST SESSION (JSON with text and controller_key from stdin)
ac-host chat-permissions HOST
ac-host chat-tools HOST SESSION TURN (controller key from stdin)
ac-host chat-permission HOST SESSION TURN PERMISSION (controller key from stdin)
ac-host chat-decide HOST SESSION TURN PERMISSION select OPTION_ID (controller key from stdin)
ac-host chat-decide HOST SESSION TURN PERMISSION cancel (controller key from stdin)
ac-host chat-cancel HOST SESSION TURN
ac-host chat-close HOST SESSION (only when idle)
ac-host shutdown HOST          (only when empty)
Use the UUIDs returned by start/list and launch. Clients detach on exit.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InteractivePrompt {
    text: String,
    controller_key: ControllerKey,
}

fn input(limit: usize) -> Result<String> {
    let mut text = String::new();
    std::io::stdin()
        .take(limit as u64 + 1)
        .read_to_string(&mut text)?;
    ensure!(
        !text.is_empty() && text.len() <= limit,
        "expected 1 to {limit} UTF-8 bytes"
    );
    Ok(text)
}

fn controller_key() -> Result<ControllerKey> {
    let raw = input(64)?;
    let key = ControllerKey(
        raw.trim()
            .parse()
            .context("expected a controller UUID on stdin")?,
    );
    ensure!(key.is_valid(), "expected a UUIDv4 controller key");
    Ok(key)
}

pub async fn run(ep: Endpoint, args: Vec<String>) -> Result<()> {
    let parts: Vec<_> = args.iter().map(String::as_str).collect();
    let result = match parts.as_slice() {
        [] | ["--help"] | ["-h"] => {
            println!("{USAGE}");
            return Ok(());
        }
        ["serve"] => return ep.serve().await,
        ["start"] => start(&ep).await?,
        ["list"] => ep.request(Request::List {}).await?,
        ["chat-list", h] => {
            ep.request(Request::Conversations { host: h.parse()? })
                .await?
        }
        ["chat-read", h, s, c] => {
            ep.request(Request::Transcript {
                host: h.parse()?,
                session: s.parse()?,
                cursor: c.parse()?,
            })
            .await?
        }
        ["chat-permissions", h] => {
            ep.request(Request::Permissions { host: h.parse()? })
                .await?
        }
        ["chat-tools", h, s, turn] => {
            ep.request(Request::Tools {
                host: h.parse()?,
                session: s.parse()?,
                turn: turn.parse()?,
                controller_key: controller_key()?,
            })
            .await?
        }
        ["chat-permission", h, s, turn, p] => {
            ep.request(Request::Permission {
                host: h.parse()?,
                session: s.parse()?,
                turn: turn.parse()?,
                permission: p.parse()?,
                controller_key: controller_key()?,
            })
            .await?
        }
        ["screen", h, s] => {
            ep.request(Request::Screen {
                host: h.parse()?,
                session: s.parse()?,
            })
            .await?
        }
        ["output", h, s, c] => {
            ep.request(Request::Output {
                host: h.parse()?,
                session: s.parse()?,
                cursor: c.parse()?,
            })
            .await?
        }
        [op, h, rest @ ..] => {
            let host = h.parse()?;
            let change = match (*op, rest) {
                ("launch", [profile, path]) => Change::Launch {
                    profile: profile.to_string(),
                    cwd: path.into(),
                },
                ("chat-new", [profile, path]) => Change::OpenConversation {
                    profile: profile.to_string(),
                    cwd: path.into(),
                },
                ("chat-cancel", [s, turn]) => Change::CancelTurn {
                    session: s.parse()?,
                    turn: turn.parse()?,
                },
                ("chat-close", [s]) => Change::CloseConversation {
                    session: s.parse()?,
                },
                ("chat-send-interactive", [s]) => {
                    let prompt: InteractivePrompt = serde_json::from_str(&input(112 * 1024)?)
                        .map_err(|_| {
                            anyhow::anyhow!("expected JSON with text and controller_key on stdin")
                        })?;
                    Change::PromptInteractive {
                        session: s.parse()?,
                        text: prompt.text,
                        controller_key: prompt.controller_key,
                    }
                }
                ("chat-decide", [s, t, p, decision @ ..]) => {
                    let decision = match decision {
                        ["select", option_id] => PermissionDecision::Select {
                            option_id: option_id.to_string(),
                        },
                        ["cancel"] => PermissionDecision::Cancel {},
                        _ => bail!("{USAGE}"),
                    };
                    Change::ResolvePermission {
                        session: s.parse()?,
                        turn: t.parse()?,
                        permission: p.parse()?,
                        controller_key: controller_key()?,
                        decision,
                    }
                }
                ("keys" | "chat-send", [s]) => {
                    let session = s.parse()?;
                    let text = input(16384)?;
                    if *op == "chat-send" {
                        Change::Prompt { session, text }
                    } else {
                        Change::Keys {
                            session,
                            text,
                            lease: None,
                        }
                    }
                }
                ("resize", [s, r, c]) => Change::Resize {
                    lease: None,
                    session: s.parse()?,
                    rows: r.parse()?,
                    columns: c.parse()?,
                },
                ("stop", [s]) => Change::Stop {
                    lease: None,
                    session: s.parse()?,
                },
                ("shutdown", []) => Change::Shutdown {},
                _ => bail!("{USAGE}"),
            };
            ep.request(Request::Apply {
                host,
                operation: Uuid::new_v4(),
                change,
            })
            .await?
        }
        _ => bail!("{USAGE}"),
    };
    println!("{}", serde_json::to_string(&result)?);
    ensure!(
        !matches!(result, Reply::Failed { .. } | Reply::Pending),
        "host operation did not complete"
    );
    Ok(())
}

// Redirecting a Rust Command's three standard streams still allows other
// inheritable handles into the detached process. In particular a CLI caller
// capturing stdout would wait for EOF until the *host* exited.
fn spawn_host() -> Result<OwnedHandle> {
    let exe = std::env::current_exe()?;
    let path: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut args = std::ffi::OsString::from("\"");
    args.push(&exe);
    args.push("\" serve");
    let mut command: Vec<_> = args.encode_wide().chain([0]).collect();
    let dir: Vec<_> = exe
        .parent()
        .unwrap()
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: all strings are NUL-terminated and the command buffer is writable.
    // Inherit no handles. The OS returns fresh thread and process handles.
    unsafe {
        if CreateProcessW(
            path.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW,
            null(),
            dir.as_ptr(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        CloseHandle(process.hThread);
        Ok(OwnedHandle::from_raw_handle(process.hProcess))
    }
}

/// The embedding executable must dispatch `serve` before desktop initialization.
pub async fn start(ep: &Endpoint) -> Result<Reply> {
    if let Ok(reply @ Reply::Running { .. }) = ep.request(Request::List {}).await {
        return Ok(reply);
    }
    let child = spawn_host()?;
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Ok(reply @ Reply::Running { .. }) = ep.request(Request::List {}).await {
            return Ok(reply);
        }
        // SAFETY: this process handle is owned for the entire zero-time wait.
        if unsafe { WaitForSingleObject(child.as_raw_handle(), 0) } != WAIT_TIMEOUT {
            bail!("session host failed to start")
        }
    }
    bail!("host startup unconfirmed, check ac-host list")
}
