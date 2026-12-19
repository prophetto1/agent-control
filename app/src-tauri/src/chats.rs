//! Live managed conversations for the main desktop. Keep the host protocol private.
use super::{
    inbox::Pilot,
    terminals::{desktop_profile, terminals_available},
};
use ac_host::{Change, Reply, Request};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

#[derive(Serialize)]
pub(super) struct ChatProfile {
    id: String,
    name: String,
}

fn catalog() -> Vec<ChatProfile> {
    ac_adapters::acp::configured_agents()
        .filter(|a| desktop_profile(&a.id) == Some(a.id.as_str()))
        .map(|a| ChatProfile {
            id: a.id.clone(),
            name: a.display_name.clone(),
        })
        .collect()
}

#[tauri::command]
pub(super) fn chat_profiles(
    window: WebviewWindow,
    pilot: State<'_, Pilot>,
) -> Result<Vec<ChatProfile>, &'static str> {
    if !terminals_available(window, pilot) {
        return Err("disabled");
    }
    Ok(catalog())
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    List {},
    Read { session: Uuid, cursor: u64 },
    Open { profile: String, cwd: PathBuf },
    Prompt { session: Uuid, text: String },
    Cancel { session: Uuid, turn: Uuid },
    Close { session: Uuid },
}

fn request(host: Uuid, action: Action) -> Result<Request, &'static str> {
    let change = match action {
        Action::List {} => return Ok(Request::Conversations { host }),
        Action::Read { session, cursor } => {
            return Ok(Request::Transcript {
                host,
                session,
                cursor,
            });
        }
        Action::Open { profile, cwd } => {
            let profile = desktop_profile(&profile)
                .filter(|id| ac_adapters::acp::configured_agents().any(|a| a.id == *id))
                .ok_or("unsupported_profile")?;
            if !cwd.is_absolute() || !cwd.is_dir() {
                return Err("invalid_directory");
            }
            Change::OpenConversation {
                profile: profile.to_string(),
                cwd,
            }
        }
        Action::Prompt { session, text } => {
            if text.trim().is_empty() || text.contains('\0') || text.len() > 16384 {
                return Err("invalid_prompt");
            }
            Change::Prompt { session, text }
        }
        Action::Cancel { session, turn } => Change::CancelTurn { session, turn },
        Action::Close { session } => Change::CloseConversation { session },
    };
    Ok(Request::Apply {
        host,
        operation: Uuid::new_v4(),
        change,
    })
}

#[tauri::command]
pub(super) async fn chat_call(
    window: WebviewWindow,
    pilot: State<'_, Pilot>,
    host: Uuid,
    action: Action,
) -> Result<Reply, &'static str> {
    if !terminals_available(window, pilot) {
        return Err("disabled");
    }
    let request = request(host, action)?;
    let endpoint = super::desktop_endpoint()?;
    endpoint.request(request).await.map_err(|_| "transport")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn excludes_controller_operations_and_extra_arguments() {
        let id = Uuid::new_v4();
        for value in [
            json!({"op":"shutdown"}),
            json!({"op":"prompt_interactive","session":id,"text":"hello"}),
            json!({"op":"prompt","session":id,"text":"hello","controller_key":id}),
            json!({"op":"open","cwd":"C:\\","profile":"hermes","args":[]}),
            json!({"op":"cancel","session":id}),
            json!({"op":"read","session":"adapter-name","cursor":0}),
        ] {
            assert!(from_value::<Action>(value).is_err());
        }
    }

    #[test]
    fn only_desktop_acp_launchers_and_existing_absolute_folders() {
        let profiles = catalog();
        assert!(profiles.iter().any(|p| p.id == "hermes"));
        for p in profiles {
            assert_eq!(desktop_profile(&p.id), Some(p.id.as_str()));
            assert!(
                ac_adapters::control::Profile::resolve(&p.id)
                    .unwrap()
                    .surfaces()
                    .structured
                    .is_some()
            );
        }
        for name in ["omp", "oh-my-pi", "unspecified"] {
            let a = Action::Open {
                profile: name.into(),
                cwd: std::env::temp_dir(),
            };
            assert_eq!(
                request(Uuid::new_v4(), a).unwrap_err(),
                "unsupported_profile"
            );
        }
        for cwd in [
            PathBuf::from("."),
            std::env::temp_dir().join(Uuid::new_v4().to_string()),
        ] {
            let a = Action::Open {
                profile: "hermes".into(),
                cwd,
            };
            assert_eq!(request(Uuid::new_v4(), a).unwrap_err(), "invalid_directory");
        }
    }

    #[test]
    fn exact_targets_unique_operations_and_prompt_limits() {
        let host = Uuid::new_v4();
        let session = Uuid::new_v4();
        let turn = Uuid::new_v4();
        let cancel = || request(host, Action::Cancel { session, turn }).unwrap();
        let Request::Apply {
            host: h,
            operation,
            change:
                Change::CancelTurn {
                    session: s,
                    turn: t,
                },
        } = cancel()
        else {
            panic!()
        };
        assert_eq!((h, s, t), (host, session, turn));
        assert!(matches!(cancel(),Request::Apply{operation:other,..} if other!=operation));
        let prompt = |text| request(host, Action::Prompt { session, text });
        for text in ["  ".to_string(), "a\0b".to_string(), "é".repeat(8193)] {
            assert!(prompt(text).is_err());
        }
        assert!(
            matches!(prompt("é".repeat(8192)),Ok(Request::Apply{change:Change::Prompt{session:s,..},..}) if s==session)
        );
        assert!(
            matches!(request(host,Action::Read{session,cursor:17}),Ok(Request::Transcript{host:h,session:s,cursor:17}) if h==host&&s==session)
        );
    }
}
