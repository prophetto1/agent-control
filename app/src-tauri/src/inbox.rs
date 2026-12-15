use std::{
    io::{BufRead, Read},
    sync::Arc,
    sync::OnceLock,
};

use amsd::{
    client::{ApiError, Client},
    wire::{Address, Choice, Decision, DesktopStartup, EnrolledSession},
};
use serde_json::Value;
use tauri::State;

struct Desktop {
    owner: Client,
    sessions: Vec<EnrolledSession>,
}

#[derive(Default)]
pub(super) struct Pilot {
    startup: Option<Arc<OnceLock<Result<Desktop, &'static str>>>>,
}

impl Pilot {
    pub(super) fn start() -> Self {
        if !std::env::args_os().any(|arg| arg == "--inbox-pilot") {
            return Self::default();
        }
        let startup = Arc::new(OnceLock::new());
        let ready = startup.clone();
        std::thread::spawn(move || {
            let _ = ready.set(read_supervisor());
        });
        Self {
            startup: Some(startup),
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.startup.is_some()
    }

    fn current(&self) -> Result<Option<&Desktop>, String> {
        match self.startup.as_deref().map(OnceLock::get) {
            None => Ok(None),
            Some(None) => Err("pilot_starting".into()),
            Some(Some(Ok(desktop))) => Ok(Some(desktop)),
            Some(Some(Err(error))) => Err((*error).into()),
        }
    }

    fn desktop(&self) -> Result<&Desktop, String> {
        self.current()?.ok_or_else(|| "pilot_disabled".into())
    }
}

fn read_supervisor() -> Result<Desktop, &'static str> {
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(16 * 1024)
        .read_line(&mut line)
        .map_err(|_| "pilot_startup_unavailable")?;
    let frame: DesktopStartup =
        serde_json::from_str(&line).map_err(|_| "pilot_startup_unavailable")?;
    let has_codex = frame
        .sessions
        .iter()
        .any(|item| item.address.family == amsd::wire::Family::Codex);
    let has_hermes = frame
        .sessions
        .iter()
        .any(|item| item.address.family == amsd::wire::Family::Hermes);
    if frame.sessions.len() != 2 || !has_codex || !has_hermes || frame.owner.len() < 32 {
        return Err("pilot_startup_unavailable");
    }
    Ok(Desktop {
        owner: Client::new(frame.port, frame.owner).map_err(|_| "pilot_startup_unavailable")?,
        sessions: frame.sessions,
    })
}

fn assert_record_id(id: &str) -> Result<(), String> {
    if id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("invalid_record_id".into())
    }
}

fn public_error(error: ApiError) -> String {
    error.code
}

#[tauri::command]
pub(super) fn inbox_pilot(pilot: State<'_, Pilot>) -> Result<Option<Vec<EnrolledSession>>, String> {
    Ok(pilot.current()?.map(|desktop| desktop.sessions.clone()))
}

#[tauri::command]
pub(super) async fn inbox_pending_confirmations(
    pilot: State<'_, Pilot>,
    cursor: Option<i64>,
) -> Result<Value, String> {
    let cursor = cursor.map(|value| value.to_string());
    let mut query = vec![("state", "pending")];
    if let Some(cursor) = &cursor {
        query.push(("cursor", cursor));
    }
    pilot
        .desktop()?
        .owner
        .get("/v1/confirmations", &query)
        .await
        .map_err(public_error)
}

#[tauri::command]
pub(super) async fn inbox_confirmation(
    pilot: State<'_, Pilot>,
    id: String,
) -> Result<Value, String> {
    assert_record_id(&id)?;
    pilot
        .desktop()?
        .owner
        .get(&format!("/v1/confirmations/{id}"), &[])
        .await
        .map_err(public_error)
}

#[tauri::command]
pub(super) async fn inbox_decide(
    pilot: State<'_, Pilot>,
    id: String,
    decision: Choice,
    payload_digest: String,
    operation_id: String,
) -> Result<Value, String> {
    assert_record_id(&id)?;
    pilot
        .desktop()?
        .owner
        .post(
            &format!("/v1/confirmations/{id}/decision"),
            &Decision {
                decision,
                payload_digest,
                operation_id,
            },
        )
        .await
        .map_err(public_error)
}

#[tauri::command]
pub(super) async fn inbox_messages(
    pilot: State<'_, Pilot>,
    address: Address,
    cursor: Option<i64>,
) -> Result<Value, String> {
    let desktop = pilot.desktop()?;
    if !desktop.sessions.iter().any(|item| item.address == address) {
        return Err("wrong_inbox".into());
    }
    let cursor = cursor.map(|value| value.to_string());
    let mut query = vec![
        ("family", address.family.as_str()),
        ("session_ref", address.session_ref.as_str()),
    ];
    if let Some(cursor) = &cursor {
        query.push(("cursor", cursor));
    }
    desktop
        .owner
        .get("/v1/inbox", &query)
        .await
        .map_err(public_error)
}

#[tauri::command]
pub(super) async fn inbox_trail(pilot: State<'_, Pilot>, id: String) -> Result<Value, String> {
    assert_record_id(&id)?;
    pilot
        .desktop()?
        .owner
        .get(&format!("/v1/messages/{id}/trail"), &[])
        .await
        .map_err(public_error)
}
