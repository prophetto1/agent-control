//! Agent Control — Tauri shell.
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
    shortcut_available: bool,
    /// `hermes:<id>` or `codex:<id>`
    selected: Option<String>,
    transcript: Vec<TranscriptRow>,
    latest_assistant: Option<String>,
}

impl Board {
    fn select(&mut self, selected: Option<String>) {
        if self.selected != selected {
            self.selected = selected;
            self.transcript.clear();
            self.latest_assistant = None;
        }
    }

    fn update_transcript(
        &mut self,
        key: &str,
        rows: Vec<TranscriptRow>,
        latest_assistant: Option<String>,
    ) {
        // The user can change selection while either runtime is returning rows.
        if self.selected.as_deref() == Some(key) {
            self.transcript = rows;
            self.latest_assistant = latest_assistant;
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            hermes: self.hermes.clone(),
            codex: self.codex.clone(),
            hermes_error: self.hermes_error.clone(),
            codex_error: self.codex_error.clone(),
            updated_at: self.updated_at,
            shortcut_available: self.shortcut_available,
            selected: self.selected.clone(),
            transcript: self.transcript.clone(),
            latest_assistant: self.latest_assistant.clone(),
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
    shortcut_available: bool,
    selected: Option<String>,
    transcript: Vec<TranscriptRow>,
    latest_assistant: Option<String>,
}

struct BoardHandle(Arc<Mutex<Board>>);

#[tauri::command]
fn snapshot(board: State<'_, BoardHandle>) -> Snapshot {
    board.0.lock().unwrap().snapshot()
}

#[tauri::command]
fn select_session(board: State<'_, BoardHandle>, key: String) {
    board.0.lock().unwrap().select((!key.is_empty()).then_some(key));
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
                            if let Some(key) = selected.as_deref()
                                && let Some(id) = key.strip_prefix("hermes:")
                            {
                                match client.transcript(id, 40).await {
                                    Ok(rows) => {
                                        let latest = rows
                                            .iter()
                                            .filter(|row| row.role == "assistant")
                                            .max_by_key(|row| row.at_ms)
                                            .map(|row| row.text.clone());
                                        board.lock().unwrap().update_transcript(key, rows, latest);
                                    }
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
                            if let Some(key) = selected.as_deref()
                                && let Some(id) = key.strip_prefix("codex:")
                            {
                                match client.thread_transcript(id, 40).await {
                                    Ok(transcript) => board.lock().unwrap().update_transcript(
                                        key,
                                        transcript.rows,
                                        transcript.latest_assistant,
                                    ),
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
            // The renamed app has its own instance ID. An older copy may still
            // own the shortcut, so the tray must remain available.
            board.lock().unwrap().shortcut_available =
                app.global_shortcut().register("ctrl+alt+h").is_ok();

            let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let hide = MenuItem::with_id(app, "hide", "Hide", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &hide, &separator, &quit])?;

            let mut builder = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("Agent Control")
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
        .expect("error while running Agent Control");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_families_rejects_a_late_transcript() {
        let mut board = Board::default();
        board.select(Some("hermes:h1".into()));
        board.update_transcript("hermes:h1", Vec::new(), Some("from Hermes".into()));
        assert_eq!(board.snapshot().latest_assistant.as_deref(), Some("from Hermes"));

        board.select(Some("codex:c1".into()));
        board.update_transcript("hermes:h1", Vec::new(), Some("late Hermes reply".into()));
        assert!(board.snapshot().latest_assistant.is_none());

        board.update_transcript("codex:c1", Vec::new(), Some("from Codex".into()));
        assert_eq!(board.snapshot().latest_assistant.as_deref(), Some("from Codex"));
    }
}
