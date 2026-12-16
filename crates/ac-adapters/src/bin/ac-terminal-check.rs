//! Inspect the built-in catalog or check a single CLI without sending a prompt.
use ac_adapters::{AgentTerminal, configured_terminals};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match (args.next(), args.next()) {
        (Some(arg), None) if arg == "--list" => {
            println!("Configured terminal profiles (installation not checked)");
            println!(
                "{:<16} {:<16} {:<16} Version check",
                "Agent", "Command", "Screen rules"
            );
            for agent in configured_terminals() {
                let profile = &agent.terminal;
                println!(
                    "{:<16} {:<16} {:<16} {}",
                    agent.id,
                    agent.launch(ac_core::Transport::Pty).unwrap().command,
                    profile.screen_rules.as_deref().unwrap_or("-"),
                    if profile.version_pattern.is_some() {
                        "yes"
                    } else {
                        "-"
                    }
                );
            }
            ExitCode::SUCCESS
        }
        (Some(agent), None) => match AgentTerminal::check_version(&agent) {
            Ok(()) => {
                println!("{agent} passed the local PTY version check");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("terminal check failed: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: ac-terminal-check --list | <agent-id-or-alias>");
            ExitCode::from(2)
        }
    }
}
