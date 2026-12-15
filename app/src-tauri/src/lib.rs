//! Agent Control — Tauri shell.
//!
//! The window is a view over `hc-core`: two background pollers keep a cached
//! board of Hermes sessions and Codex threads, and the webview reads the cache
//! through one command. Closing hides to tray; Quit is tray-only.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hc_core::{CodexClient, HermesClient, SessionRow, TranscriptRow, attach_with};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State, WindowEvent};

mod inbox;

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

/// Persisted preferences. The webview owns the shape; Rust owns the file.
#[derive(Clone, Serialize, Deserialize)]
struct PromptSlot {
    id: String,
    text: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    families: Option<Vec<String>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct AppSettings {
    version: u32,
    #[serde(default)]
    prompts: Vec<PromptSlot>,
    #[serde(default)]
    coordinator: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: 1,
            prompts: Vec::new(),
            coordinator: None,
        }
    }
}

static SETTINGS_LOCK: Mutex<()> = Mutex::new(());

fn state_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("agent-control")
}

fn state_path() -> PathBuf {
    state_dir().join("state.json")
}

fn validate_settings(settings: &AppSettings) -> Result<(), String> {
    if settings.version != 1 {
        return Err(format!("unsupported state version {}", settings.version));
    }
    if settings.prompts.len() > 64 {
        return Err("too many prompt slots".into());
    }
    if let Some(key) = &settings.coordinator {
        let valid = (key.starts_with("hermes:") || key.starts_with("codex:")) && key.len() > 7;
        if !valid {
            return Err("coordinator must be a hermes:<id> or codex:<id> key".into());
        }
    }
    for slot in &settings.prompts {
        if slot.id.is_empty() || slot.id.len() > 128 {
            return Err("prompt id must be 1..128 characters".into());
        }
        if slot.text.len() > 8192 {
            return Err("prompt text exceeds 8192 bytes".into());
        }
        if let Some(label) = &slot.label
            && label.len() > 128
        {
            return Err("prompt label exceeds 128 bytes".into());
        }
        if let Some(families) = &slot.families {
            if families.len() > 2 {
                return Err("prompt family list is too long".into());
            }
            if families.iter().any(|family| family != "hermes" && family != "codex") {
                return Err("prompt family must be hermes or codex".into());
            }
        }
    }
    Ok(())
}

fn parse_settings(text: &str) -> Result<AppSettings, String> {
    let settings: AppSettings = serde_json::from_str(text).map_err(|error| error.to_string())?;
    validate_settings(&settings)?;
    Ok(settings)
}

/// Preserve a readable-but-invalid state file before falling back to defaults.
/// The first bad file is `state.json.bad`; later ones carry a timestamp and
/// counter so a previous forensic copy is never overwritten.
fn quarantine_settings(path: &Path) -> Option<PathBuf> {
    let mut target = path.with_file_name("state.json.bad");
    if target.exists() {
        let stamp = now_secs();
        target = path.with_file_name(format!("state.json.bad.{stamp}"));
        let mut suffix = 1;
        while target.exists() {
            suffix += 1;
            target = path.with_file_name(format!("state.json.bad.{stamp}.{suffix}"));
        }
    }
    match fs::rename(path, &target) {
        Ok(()) => Some(target),
        Err(error) => {
            eprintln!(
                "agent-control: could not preserve invalid settings at {}: {error}",
                path.display()
            );
            None
        }
    }
}

fn load_app_settings_from(path: &Path) -> AppSettings {
    let Ok(text) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    match parse_settings(&text) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!(
                "agent-control: ignoring invalid settings at {}: {error}",
                path.display()
            );
            if let Some(quarantined) = quarantine_settings(path) {
                eprintln!(
                    "agent-control: preserved invalid settings at {}",
                    quarantined.display()
                );
            }
            AppSettings::default()
        }
    }
}

fn load_app_settings() -> AppSettings {
    load_app_settings_from(&state_path())
}

fn save_app_settings(settings: &AppSettings) -> Result<(), String> {
    validate_settings(settings)?;
    let dir = state_dir();
    fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let path = state_path();
    let tmp = dir.join("state.json.tmp");
    let json = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(&tmp, json).map_err(|error| format!("write {}: {error}", tmp.display()))?;
    if let Err(first) = fs::rename(&tmp, &path) {
        // Windows can refuse a replace while another handle is open; retry once.
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path)
            .map_err(|error| format!("replace {} ({first}; {error})", path.display()))?;
    }
    Ok(())
}

#[tauri::command]
fn get_app_state() -> AppSettings {
    let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    load_app_settings()
}

#[tauri::command]
fn set_app_state(state: AppSettings) -> Result<(), String> {
    let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    save_app_settings(&state)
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
            let _ = window.emit("inbox-reopened", ());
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
    let pilot = inbox::Pilot::start();
    let pilot_enabled = pilot.enabled();
    let mut builder = tauri::Builder::default();
    let mut window_state = tauri_plugin_window_state::Builder::default();
    if pilot_enabled {
        window_state = window_state.with_filename(".inbox-pilot-window-state.json");
    } else {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            toggle_window(app);
        }));
    }

    builder
        .plugin(window_state.build())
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
        .manage(pilot)
        .setup(move |app| {
            use tauri_plugin_global_shortcut::GlobalShortcutExt;
            // The renamed app has its own instance ID. An older copy may still
            // own the shortcut, so the tray must remain available.
            board.lock().unwrap().shortcut_available =
                !pilot_enabled && app.global_shortcut().register("ctrl+alt+h").is_ok();

            if pilot_enabled && let Some(window) = app.get_webview_window("main") {
                window.set_title("Agent Control · Inbox pilot")?;
            }

            let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
            let hide = MenuItem::with_id(app, "hide", "Hide", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &hide, &separator, &quit])?;

            let mut builder = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip(if pilot_enabled { "Agent Control · Inbox pilot" } else { "Agent Control" })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                            let _ = window.emit("inbox-reopened", ());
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
            send_message,
            get_app_state,
            set_app_state,
            inbox::inbox_pilot,
            inbox::inbox_pending_confirmations,
            inbox::inbox_confirmation,
            inbox::inbox_decide,
            inbox::inbox_messages,
            inbox::inbox_trail
        ])
        .on_window_event(move |window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } if !pilot_enabled => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                WindowEvent::Focused(true) if pilot_enabled => {
                    let _ = window.emit("inbox-reopened", ());
                }
                _ => {}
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

    #[test]
    fn settings_validate_and_round_trip() {
        let settings = AppSettings {
            version: 1,
            prompts: vec![PromptSlot {
                id: "slot-1".into(),
                text: "brief the board".into(),
                label: Some("Brief".into()),
                families: Some(vec!["hermes".into(), "codex".into()]),
            }],
            coordinator: Some("codex:c1".into()),
        };
        assert!(validate_settings(&settings).is_ok());

        let json = serde_json::to_string(&settings).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.prompts.len(), 1);
        assert_eq!(back.prompts[0].text, "brief the board");
        assert_eq!(back.coordinator.as_deref(), Some("codex:c1"));

        let mut invalid = settings.clone();
        invalid.coordinator = Some("bogus".into());
        assert!(validate_settings(&invalid).is_err());

        invalid.coordinator = None;
        invalid.version = 2;
        assert!(validate_settings(&invalid).is_err());

        invalid.version = 1;
        invalid.prompts[0].families = Some(vec!["other".into()]);
        assert!(validate_settings(&invalid).is_err());
    }

    fn temp_state_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "agent-control-state-test-{tag}-{}",
            std::process::id()
        ))
    }

    #[test]
    fn invalid_settings_are_quarantined_and_defaulted() {
        let dir = temp_state_dir("invalid");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        fs::write(&path, r#"{"version":2,"prompts":[],"coordinator":null}"#).unwrap();

        let settings = load_app_settings_from(&path);

        assert_eq!(settings.version, 1);
        assert!(settings.prompts.is_empty());
        assert!(settings.coordinator.is_none());
        assert!(!path.exists());
        let bad = dir.join("state.json.bad");
        assert!(bad.exists());
        assert!(fs::read_to_string(&bad).unwrap().contains("\"version\":2"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_coordinator_is_quarantined_and_defaulted() {
        let dir = temp_state_dir("invalid-coordinator");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        fs::write(
            &path,
            r#"{"version":1,"prompts":[],"coordinator":"bogus"}"#,
        )
        .unwrap();

        let settings = load_app_settings_from(&path);

        assert_eq!(settings.version, 1);
        assert!(settings.coordinator.is_none());
        assert!(!path.exists());
        assert!(dir.join("state.json.bad").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_settings_load_without_quarantine() {
        let dir = temp_state_dir("valid");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let settings = AppSettings {
            version: 1,
            prompts: vec![PromptSlot {
                id: "slot-1".into(),
                text: "brief the board".into(),
                label: None,
                families: None,
            }],
            coordinator: Some("hermes:h1".into()),
        };
        fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();

        let loaded = load_app_settings_from(&path);

        assert_eq!(loaded.prompts.len(), 1);
        assert_eq!(loaded.prompts[0].text, "brief the board");
        assert_eq!(loaded.coordinator.as_deref(), Some("hermes:h1"));
        assert!(path.exists());
        assert!(!dir.join("state.json.bad").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
