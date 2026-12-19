//! Agent Control — Tauri shell.
//!
//! The window is a view over `ac-adapters`: two background pollers keep a cached
//! board of Hermes sessions and Codex threads, and the webview reads the cache
//! through one command. Closing hides to tray; Quit is tray-only.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ac_adapters::control::{
    Input, Native, Outcome, Profile, Reader, SessionKey, SessionRow, Target, TranscriptRow,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State, WindowEvent};

#[cfg(windows)]
mod chats;
mod inbox;
#[cfg(windows)]
mod terminals;

#[cfg(all(test, windows))]
mod chat_smoke;

// Tests must never attach to the user's Windows session host.
#[cfg(windows)]
fn desktop_endpoint() -> Result<ac_host::Endpoint, &'static str> {
    #[cfg(test)]
    let endpoint = ac_host::Endpoint::isolated(
        std::env::var("AC_CHAT_TEST_PIPE")
            .ok()
            .and_then(|id| id.parse().ok())
            .ok_or("disabled")?,
    );
    #[cfg(not(test))]
    let endpoint = ac_host::Endpoint::current();
    endpoint.map_err(|_| "unavailable")
}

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
    selection_version: u64,
    transcript: Vec<TranscriptRow>,
    latest_assistant: Option<String>,
}

impl Board {
    fn select(&mut self, selected: Option<String>) {
        if self.selected != selected {
            self.selection_version = self.selection_version.wrapping_add(1);
            self.selected = selected;
            self.transcript.clear();
            self.latest_assistant = None;
        }
    }

    fn selection(&self, native: Native) -> Option<(String, u64, SessionKey)> {
        let key = self.selected.as_deref()?;
        let target = SessionKey::from_board(key).ok()?;
        (target.profile() == native.profile()).then(|| (key.to_owned(), self.selection_version, target))
    }

    fn set_error(&mut self, native: Native, error: Option<String>) {
        match native {
            Native::Hermes => self.hermes_error = error,
            Native::Codex => self.codex_error = error,
        }
    }

    fn update_transcript(
        &mut self,
        key: &str,
        version: u64,
        rows: Vec<TranscriptRow>,
        latest_assistant: Option<String>,
    ) {
        // The user can change selection while either runtime is returning rows.
        if self.selection_version == version && self.selected.as_deref() == Some(key) {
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
    if key.is_empty() || SessionKey::from_board(&key).is_ok() {
        board.0.lock().unwrap().select((!key.is_empty()).then_some(key));
    }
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
    let result = async {
        let profile = Profile::resolve(&family).map_err(|e| e.to_string())?;
        if profile.id() != family {
            return Err("desktop sends require the canonical family".to_string());
        }
        let mut session = profile.open(Target::Existing(&id)).await.map_err(|e| e.to_string())?;
        match session.submit(Input::Queue(&text)).await.map_err(|e| e.to_string())? {
            Outcome::Queued(receipt) => Ok(receipt),
            _ => Err("unexpected transport outcome".to_string()),
        }
    }.await;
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

/// Separate tasks share the polling logic, never the transport or error state.
async fn refresh(
    board: &Mutex<Board>,
    native: Native,
    reader: &mut Reader,
) -> Result<(), String> {
    let rows = reader.list().await.map_err(|e| e.to_string())?;
    let selection = {
        let mut b = board.lock().unwrap();
        match native {
            Native::Hermes => b.hermes = rows,
            Native::Codex => b.codex = rows,
        }
        b.set_error(native, None);
        b.updated_at = Some(now_secs());
        b.selection(native)
    };
    if let Some((key, version, target)) = selection {
        let transcript = reader.transcript(&target, 40).await.map_err(|e| e.to_string())?;
        board.lock().unwrap().update_transcript(
            &key,
            version,
            transcript.rows,
            transcript.latest_assistant,
        );
    }
    Ok(())
}

async fn native_loop(board: Arc<Mutex<Board>>, native: Native) {
    let interval = match native {
        Native::Hermes => Duration::from_secs(2),
        Native::Codex => Duration::from_secs(3),
    };
    let profile = match Profile::resolve(native.profile()) {
        Ok(profile) => profile,
        Err(error) => {
            board.lock().unwrap().set_error(native, Some(error.to_string()));
            return;
        }
    };
    loop {
        match profile.reader().await {
            Ok(mut reader) => {
                loop {
                    if let Err(error) = refresh(&board, native, &mut reader).await {
                        board.lock().unwrap().set_error(native, Some(error));
                        break;
                    }
                    tokio::time::sleep(interval).await;
                }
                reader.close().await;
            }
            Err(error) => board.lock().unwrap().set_error(native, Some(error.to_string())),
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

            for native in [Native::Hermes, Native::Codex] {
                tauri::async_runtime::spawn(native_loop(board.clone(), native));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(windows)]
            chats::chat_profiles,
            #[cfg(windows)]
            chats::chat_call,
            #[cfg(windows)]
            terminals::terminals_available,
            #[cfg(windows)]
            terminals::terminal_call,
            #[cfg(windows)]
            terminals::terminal_folder,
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
        let (_, initial, _) = board.selection(Native::Hermes).unwrap();
        assert!(board.selection(Native::Codex).is_none());
        board.update_transcript("hermes:h1", initial, Vec::new(), Some("from Hermes".into()));
        assert_eq!(board.snapshot().latest_assistant.as_deref(), Some("from Hermes"));

        board.select(Some("codex:c1".into()));
        board.update_transcript("hermes:h1", initial, Vec::new(), Some("late Hermes reply".into()));
        assert!(board.snapshot().latest_assistant.is_none());

        board.update_transcript("codex:c1", board.selection_version, Vec::new(), Some("from Codex".into()));
        assert_eq!(board.snapshot().latest_assistant.as_deref(), Some("from Codex"));
    }

    #[test]
    fn reselecting_a_session_invalidates_the_first_request() {
        let mut board = Board::default();
        board.select(Some("hermes:h:1".into()));
        let (key, initial, target) = board.selection(Native::Hermes).unwrap();
        assert_eq!(target.id(), "h:1");
        board.select(None);
        board.select(Some(key.clone()));
        board.update_transcript(&key, initial, Vec::new(), Some("stale".into()));
        assert!(board.latest_assistant.is_none());
        board.set_error(Native::Hermes, Some("offline".into()));
        board.set_error(Native::Codex, None);
        assert_eq!(board.hermes_error.as_deref(), Some("offline"));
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
