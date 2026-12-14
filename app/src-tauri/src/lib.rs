//! Hermes Control — Tauri shell.
//!
//! The window is a view over `hc-core`: two background pollers keep a cached
//! board of Hermes sessions and Codex threads, and the webview reads the cache
//! through one command. Closing hides to tray; Quit is tray-only.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hc_core::{CodexClient, HermesClient, SessionRow, TranscriptRow, attach_with};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State, WindowEvent};

#[derive(Default)]
struct Board {
    hermes: Vec<SessionRow>,
    codex: Vec<SessionRow>,
    hermes_error: Option<String>,
    codex_error: Option<String>,
    updated_at: Option<i64>,
    /// `hermes:<id>` or `codex:<id>`
    selected: Option<String>,
    transcript: Vec<TranscriptRow>,
}

impl Board {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            hermes: self.hermes.clone(),
            codex: self.codex.clone(),
            hermes_error: self.hermes_error.clone(),
            codex_error: self.codex_error.clone(),
            updated_at: self.updated_at,
            selected: self.selected.clone(),
            transcript: self.transcript.clone(),
        }
    }
}

#[derive(Clone, Serialize)]
struct Snapshot {
    hermes: Vec<SessionRow>,
    codex: Vec<SessionRow>,
    hermes_error: Option<String>,
    codex_error: Option<String>,
    updated_at: Option<i64>,
    selected: Option<String>,
    transcript: Vec<TranscriptRow>,
}

struct BoardHandle(Arc<Mutex<Board>>);

#[tauri::command]
fn snapshot(board: State<'_, BoardHandle>) -> Snapshot {
    board.0.lock().unwrap().snapshot()
}

#[tauri::command]
fn select_session(board: State<'_, BoardHandle>, key: String) {
    let mut board = board.0.lock().unwrap();
    board.selected = if key.is_empty() { None } else { Some(key) };
}

#[tauri::command]
fn set_always_on_top(window: tauri::WebviewWindow, enabled: bool) -> bool {
    let _ = window.set_always_on_top(enabled);
    enabled
}

#[derive(Clone, Serialize)]
struct SendOutcome {
    key: String,
    ok: bool,
    submission_id: String,
    error: Option<String>,
}

/// One send attempt. Hermes mints a fresh attach per send; Codex uses the
/// daemon queue path (`codex queue`).
#[tauri::command]
async fn send_message(family: String, id: String, text: String) -> SendOutcome {
    let key = format!("{family}:{id}");
    let result = match family.as_str() {
        "hermes" => hc_core::send_message_with_bin("hermes", &id, &text).await,
        "codex" => hc_core::queue_message_cli("codex", &id, &text).await,
        other => Err(hc_core::Error::Protocol(format!("unknown family {other}"))),
    };
    match result {
        Ok(receipt) => SendOutcome {
            key,
            ok: true,
            submission_id: receipt.submission_id,
            error: None,
        },
        Err(error) => SendOutcome {
            key,
            ok: false,
            submission_id: String::new(),
            error: Some(error.to_string()),
        },
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

fn toggle_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        if visible {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

async fn hermes_loop(board: Arc<Mutex<Board>>) {
    loop {
        let attached = attach_with("hermes").await;
        if let Ok(info) = attached {
            if let Ok(mut client) = HermesClient::connect(&info).await {
                loop {
                    match client.list_sessions().await {
                        Ok(rows) => {
                            let selected = {
                                let mut b = board.lock().unwrap();
                                b.hermes = rows;
                                b.hermes_error = None;
                                b.updated_at = Some(now_secs());
                                b.selected.clone()
                            };
                            if let Some(id) = selected
                                .as_deref()
                                .and_then(|key| key.strip_prefix("hermes:"))
                            {
                                match client.transcript(id, 40).await {
                                    Ok(rows) => board.lock().unwrap().transcript = rows,
                                    Err(error) => {
                                        board.lock().unwrap().hermes_error = Some(error.to_string());
                                        break;
                                    }
                                }
                            }
                            tokio::time::sleep(Duration::from_secs(2)).await;
                        }
                        Err(error) => {
                            board.lock().unwrap().hermes_error = Some(error.to_string());
                            break;
                        }
                    }
                }
                let _ = client.close().await;
            } else {
                board.lock().unwrap().hermes_error =
                    Some("gateway connect failed".to_string());
            }
        } else if let Err(error) = attached {
            board.lock().unwrap().hermes_error = Some(error.to_string());
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn codex_loop(board: Arc<Mutex<Board>>) {
    loop {
        let spawned = CodexClient::spawn().await;
        if let Ok(mut client) = spawned {
            if client.initialize().await.is_ok() {
                loop {
                    match client.thread_list(30).await {
                        Ok(rows) => {
                            let selected = {
                                let mut b = board.lock().unwrap();
                                b.codex = rows;
                                b.codex_error = None;
                                b.updated_at = Some(now_secs());
                                b.selected.clone()
                            };
                            if let Some(id) = selected
                                .as_deref()
                                .and_then(|key| key.strip_prefix("codex:"))
                            {
                                match client.thread_items(id, 40).await {
                                    Ok(rows) => board.lock().unwrap().transcript = rows,
                                    Err(error) => {
                                        board.lock().unwrap().codex_error = Some(error.to_string());
                                        break;
                                    }
                                }
                            }
                            tokio::time::sleep(Duration::from_secs(3)).await;
                        }
                        Err(error) => {
                            board.lock().unwrap().codex_error = Some(error.to_string());
                            break;
                        }
                    }
                }
            } else {
                board.lock().unwrap().codex_error =
                    Some("app-server initialize failed".to_string());
            }
            client.shutdown().await;
        } else if let Err(error) = spawned {
            board.lock().unwrap().codex_error = Some(error.to_string());
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let board = Arc::new(Mutex::new(Board::default()));

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            toggle_window(app);
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        toggle_window(app);
                    }
                })
                .build(),
        )
        .manage(BoardHandle(board.clone()))
        .setup(move |app| {
            use tauri_plugin_global_shortcut::GlobalShortcutExt;
            app.global_shortcut().register("ctrl+alt+h")?;

            let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let hide = MenuItem::with_id(app, "hide", "Hide", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &hide, &separator, &quit])?;

            let mut builder = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("Hermes Control")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                builder = builder.icon(icon);
            }
            builder.build(app)?;

            tauri::async_runtime::spawn(hermes_loop(board.clone()));
            tauri::async_runtime::spawn(codex_loop(board.clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            select_session,
            set_always_on_top,
            send_message
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Hermes Control");
}
