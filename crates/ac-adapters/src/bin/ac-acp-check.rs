//! Initialize one installed adapter. Never submit a prompt or open a session.
use ac_adapters::acp::{configured_agents, probe_agent};
use ac_core::Transport;
use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match (args.next(), args.next()) {
        (Some(arg), None) if arg == "--list" => {
            println!("Configured ACP transports (installation and handshake unchecked)");
            for agent in configured_agents() {
                let spec = agent.launch(Transport::Acp).unwrap();
                let command = std::iter::once(spec.command.as_str())
                    .chain(spec.args.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join(" ");
                println!("{:<16} {command}", agent.id);
            }
            ExitCode::SUCCESS
        }
        (Some(name), None) => match probe_agent(&name).await {
            Ok(c) => {
                println!(
                    "{name} initialized ACP v1. Advertised load={} list={} close={} auth_methods={}",
                    c.load_session, c.list_sessions, c.close_session, c.auth_methods
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ACP check failed: {error:#}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: ac-acp-check --list | <agent-id-or-alias>");
            ExitCode::from(2)
        }
    }
}
