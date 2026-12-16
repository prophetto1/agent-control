//! Inspect session routes or exercise one read-only connection. Do not emit
//! session IDs, titles, transcripts, runtime errors or credentials.
use ac_adapters::control::Profile;
use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match (args.next(), args.next(), args.next()) {
        (Some(flag), None, None) if flag == "--list" => {
            println!("Configured routes only. Installation is unchecked.");
            println!("{:<16} {:<14} {:<8} Terminal", "Profile", "Existing", "ACP");
            for profile in Profile::all() {
                let routes = profile.surfaces();
                println!(
                    "{:<16} {:<14} {:<8} {}",
                    profile.id(),
                    routes.native.map_or("-", |n| n.transport().as_str()),
                    if routes.structured.is_some() {
                        "yes"
                    } else {
                        "-"
                    },
                    if routes.terminal.is_some() {
                        "yes"
                    } else {
                        "-"
                    }
                );
            }
            ExitCode::SUCCESS
        }
        (Some(flag), Some(name), None) if flag == "--acp" => {
            let Ok(profile) = Profile::resolve(&name) else {
                eprintln!("Unknown profile");
                return ExitCode::FAILURE;
            };
            match profile.list_structured().await {
                Ok(list) => {
                    println!(
                        "{} ACP list passed. {} sessions returned. truncated={} load_advertised={}",
                        profile.id(),
                        list.sessions.len(),
                        list.truncated,
                        list.can_load
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    if let Some(protocol) = error.downcast_ref::<ac_adapters::acp::AcpError>() {
                        eprintln!("{} ACP list failed. {protocol}", profile.id());
                    } else {
                        eprintln!("{} ACP list unavailable", profile.id());
                    }
                    ExitCode::FAILURE
                }
            }
        }
        (Some(flag), Some(name), None) if flag == "--native" => {
            let Ok(profile) = Profile::resolve(&name) else {
                eprintln!("Unknown profile");
                return ExitCode::FAILURE;
            };
            if profile.surfaces().native.is_none() {
                eprintln!("Profile has no native reader");
                return ExitCode::FAILURE;
            }
            let Ok(mut reader) = profile.reader().await else {
                eprintln!("{} native connection failed", profile.id());
                return ExitCode::FAILURE;
            };
            let result = reader.list().await;
            reader.close().await;
            match result {
                Ok(rows) => {
                    println!(
                        "{} native read passed. {} sessions returned.",
                        profile.id(),
                        rows.len()
                    );
                    ExitCode::SUCCESS
                }
                Err(_) => {
                    eprintln!("{} native list failed", profile.id());
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: ac-session-check --list | --native <profile> | --acp <profile>");
            ExitCode::from(2)
        }
    }
}
