//! Local terminal controls for the regular desktop only. The inbox pilot has
//! a separate authority boundary. Never return host errors containing paths.
use super::inbox::Pilot;
use ac_host::{Change, Endpoint, Reply, Request, cli};
use serde::Deserialize;
use std::path::PathBuf;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

// Standalone evaluation menu. A new adapter must be picked explicitly here.
// Cloud products decide their own offerings and permissions independently.
const DESKTOP_PROFILES: &[&str] = &[
    "antigravity",
    "claude-code",
    "codex",
    "copilot",
    "cursor",
    "droid",
    "gemini",
    "grok-build",
    "hermes",
    "kimi",
    "kiro",
    "opencode",
    "pi",
    "prime-agent",
    "qwen",
    "vibe",
];

fn desktop_profile(name: &str) -> Option<&'static str> {
    let id = ac_adapters::control::Profile::resolve(name).ok()?.id();
    DESKTOP_PROFILES.contains(&id).then_some(id)
}

fn desktop_catalog(reply: Reply) -> Reply {
    match reply {
        Reply::Catalog { mut profiles } => {
            profiles.retain(|p| desktop_profile(&p.id) == Some(p.id.as_str()));
            Reply::Catalog { profiles }
        }
        // Existing workers remain reachable even after an option is withdrawn.
        other => other,
    }
}

#[tauri::command]
pub(super) fn terminals_available(window: WebviewWindow, pilot: State<'_, Pilot>) -> bool {
    window.label() == "main" && !pilot.enabled()
}

// A desktop cannot submit arbitrary commands, unleased input, or host shutdown.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Connect {},
    List {},
    Catalog {
        host: Uuid,
    },
    Launch {
        host: Uuid,
        profile: String,
        cwd: PathBuf,
    },
    Watch {
        host: Uuid,
        session: Uuid,
        lease: Option<Uuid>,
        cursor: Option<u64>,
        viewport: Option<(u16, u16)>,
    },
    Acquire {
        host: Uuid,
        session: Uuid,
    },
    Release {
        host: Uuid,
        session: Uuid,
        lease: Uuid,
    },
    Keys {
        host: Uuid,
        session: Uuid,
        lease: Uuid,
        text: String,
    },
    Resize {
        host: Uuid,
        session: Uuid,
        lease: Uuid,
        rows: u16,
        columns: u16,
    },
    Stop {
        host: Uuid,
        session: Uuid,
        lease: Uuid,
    },
}

#[tauri::command]
pub(super) async fn terminal_call(
    window: WebviewWindow,
    pilot: State<'_, Pilot>,
    action: Action,
) -> Result<Reply, &'static str> {
    if !terminals_available(window, pilot) {
        return Err("disabled");
    }
    let ep = Endpoint::current().map_err(|_| "unavailable")?;
    let apply = |host, change| Request::Apply {
        host,
        operation: Uuid::new_v4(),
        change,
    };
    let request = match action {
        Action::Connect {} => return cli::start(&ep).await.map_err(|_| "unavailable"),
        Action::List {} => Request::List {},
        Action::Catalog { host } => Request::Catalog { host },
        Action::Watch {
            host,
            session,
            lease,
            cursor,
            viewport,
        } => Request::Watch {
            host,
            session,
            lease,
            cursor,
            viewport,
        },
        Action::Launch { host, profile, cwd } => {
            let profile = desktop_profile(&profile)
                .ok_or("unsupported_profile")?
                .to_owned();
            if !cwd.is_absolute() || !cwd.is_dir() {
                return Err("invalid_directory");
            }
            apply(host, Change::Launch { profile, cwd })
        }
        Action::Acquire { host, session } => apply(host, Change::Acquire { session }),
        Action::Release {
            host,
            session,
            lease,
        } => apply(host, Change::Release { session, lease }),
        Action::Keys {
            host,
            session,
            lease,
            text,
        } => apply(
            host,
            Change::Keys {
                session,
                lease: Some(lease),
                text,
            },
        ),
        Action::Resize {
            host,
            session,
            lease,
            rows,
            columns,
        } => apply(
            host,
            Change::Resize {
                session,
                lease: Some(lease),
                rows,
                columns,
            },
        ),
        Action::Stop {
            host,
            session,
            lease,
        } => apply(
            host,
            Change::Stop {
                session,
                lease: Some(lease),
            },
        ),
    };
    ep.request(request)
        .await
        .map(desktop_catalog)
        .map_err(|_| "interrupted")
}

#[tauri::command]
pub(super) async fn terminal_folder(
    window: WebviewWindow,
    pilot: State<'_, Pilot>,
) -> Result<Option<String>, &'static str> {
    if !terminals_available(window.clone(), pilot) {
        return Err("disabled");
    }
    let parent = window.hwnd().map_err(|_| "picker")?.0 as usize;
    tauri::async_runtime::spawn_blocking(move || choose_folder(parent))
        .await
        .map_err(|_| "picker")?
        .map_err(|_| "picker")
}

fn choose_folder(parent: usize) -> windows::core::Result<Option<String>> {
    use windows::Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST,
            FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: constructed only after successful initialization on this thread.
            unsafe { CoUninitialize() }
        }
    }

    // SAFETY: the dialog and all COM references stay on this thread. The
    // window owns the parent HWND. Shell strings are freed on conversion errors too.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_DONTADDTORECENT,
        )?;
        if let Err(error) = dialog.Show(Some(HWND(parent as _))) {
            if error.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(None);
            }
            return Err(error);
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let result = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(result?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn standalone_menu_is_separate_from_the_adapter_registry() {
        let profiles: Vec<_> = ac_adapters::configured_terminals()
            .map(|p| ac_host::Harness {
                id: p.id.clone(),
                name: p.display_name.clone(),
                available: true,
            })
            .collect();
        assert!(profiles.iter().any(|p| p.id == "omp"));
        let Reply::Catalog { profiles } = desktop_catalog(Reply::Catalog { profiles }) else {
            panic!()
        };
        assert_eq!(profiles.len(), DESKTOP_PROFILES.len());
        assert!(profiles.iter().all(|p| p.id != "omp"));
        for denied in ["omp", "oh-my-pi", "unknown-profile"] {
            assert_eq!(desktop_profile(denied), None);
        }
        assert_eq!(desktop_profile("pi"), Some("pi"));
        assert_eq!(desktop_profile("grok"), Some("grok-build"));
        let running = Reply::Running {
            host: Uuid::new_v4(),
            terminals: vec![ac_host::Terminal {
                session: Uuid::new_v4(),
                profile: "omp".into(),
                transport: "pty".into(),
            }],
        };
        assert_eq!(desktop_catalog(running.clone()), running);
    }

    #[test]
    fn rejects_unleased_control_and_unexposed_commands() {
        let id = Uuid::new_v4();
        for op in ["stop", "keys", "resize", "shutdown", "serve"] {
            assert!(from_value::<Action>(json!({"op": op, "host": id, "session": id})).is_err());
        }
        assert!(
            from_value::<Action>(
                json!({"op":"launch","host":id,"profile":"grok","cwd":"C:\\","args":["unsafe"]})
            )
            .is_err()
        );
        assert!(
            from_value::<Action>(json!({"op":"stop","host":id,"session":id,"lease":id})).is_ok()
        );
    }
}
