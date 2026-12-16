//! Print the rendered PTY screen of a command after it exits.
//!
//! Usage: cargo run -p ac-pty --example spike -- cmd.exe /C "echo hello"
//! With no arguments it runs an interactive shell, types one probe line and
//! prints the screen.

use std::time::Duration;

use ac_pty::{PtyConfig, PtySession};

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    let (config, probe) = match first {
        Some(command) => (PtyConfig::new(command).args(args), None),
        None => {
            #[cfg(windows)]
            let config = PtyConfig::new("cmd.exe").args(["/Q", "/K"]);
            #[cfg(not(windows))]
            let config = PtyConfig::new("sh");
            (config, Some(if cfg!(windows) { "set /A 40+2" } else { "echo $((40+2))" }))
        }
    };

    let mut session = match PtySession::spawn(&config) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("spawn failed: {error}");
            std::process::exit(1);
        }
    };

    if let Some(probe) = probe {
        let matched = session
            .send_and_wait(probe, "42", Duration::from_secs(10))
            .expect("probe");
        println!("probe matched: {matched}");
    } else {
        let _ = session.wait_exit(Duration::from_secs(10));
    }

    println!("--- screen ---");
    println!("{}", session.screen_text());
    println!("exit: {:?}", session.try_wait());
}
