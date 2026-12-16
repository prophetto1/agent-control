//! Explicit interactive startup check. Runs installed programs in disposable
//! homes, reads only setup indicators, and never enters keys or saves screens.
#![cfg(windows)]

use ac_adapters::Observation;
use ac_adapters::control::{Profile, Target};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[test]
#[ignore = "requires locally installed Grok Build, Oh My Pi and Claude Code"]
fn isolated_terminal_startup() {
    if let Some(name) = std::env::var_os("AC_STARTUP_FIXTURE") {
        let name = name.to_str().unwrap();
        assert!(matches!(name, "grok-build" | "omp" | "claude-code"));
        let root = std::env::current_dir().unwrap();
        assert_eq!(std::env::var_os("USERPROFILE").unwrap(), root.join("home"));
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(check(name, &root.join("empty")));
        return;
    }

    let mut passed = true;
    for name in ["grok-build", "omp", "claude-code"] {
        let tmp = tempfile::Builder::new()
            .prefix("ac-setup-test-")
            .tempdir()
            .unwrap();
        let root = tmp.path();
        std::fs::create_dir(root.join("empty")).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--ignored",
                "--exact",
                "isolated_terminal_startup",
                "--nocapture",
            ])
            .creation_flags(0x08000000)
            .current_dir(root)
            .env_clear();
        for key in [
            "PATH",
            "PATHEXT",
            "SystemRoot",
            "SystemDrive",
            "WINDIR",
            "ComSpec",
            "OS",
            "NUMBER_OF_PROCESSORS",
            "PROCESSOR_ARCHITECTURE",
            "ProgramData",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "PUBLIC",
            "USERNAME",
            "USERDOMAIN",
        ] {
            if let Some(value) = std::env::var_os(key) {
                child.env(key, value);
            }
        }
        for (key, dir) in [
            ("HOME", "home"),
            ("USERPROFILE", "home"),
            ("APPDATA", "roaming"),
            ("LOCALAPPDATA", "local"),
            ("TEMP", "tmp"),
            ("TMP", "tmp"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_DATA_HOME", "data"),
            ("GROK_HOME", "grok"),
            ("CLAUDE_CONFIG_DIR", "claude"),
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            child.env(key, root.join(dir));
        }
        child
            .env("TERM", "xterm-256color")
            .env("DISABLE_AUTOUPDATER", "1")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("AC_STARTUP_FIXTURE", name);
        let status = child.status().unwrap();
        passed &= status.success();
        // Let Windows release the process handles before removing the test home.
        std::thread::sleep(Duration::from_millis(350));
        tmp.close().unwrap();
    }
    assert!(
        passed,
        "one or more installed harnesses failed the setup check"
    );
}

fn setup(name: &str, screen: &str) -> bool {
    let screen = screen.to_lowercase();
    match name {
        "grok-build" => screen.contains("finish signing in") || screen.contains("sign in to grok"),
        "omp" => {
            screen.contains("provider") && (screen.contains("select") || screen.contains("search"))
        }
        "claude-code" => screen.contains("theme") && screen.contains("text"),
        _ => false,
    }
}

async fn check(name: &str, cwd: &Path) {
    let mut session = Profile::resolve(name)
        .unwrap()
        .open(Target::Terminal(cwd))
        .await
        .unwrap();
    let mut reached = false;
    for _ in 0..60 {
        if matches!(session.observe().unwrap(), Observation::Exited(_)) {
            break;
        }
        if setup(name, &session.screen().unwrap()) {
            reached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let mut redraws = 0;
    if reached {
        for (rows, cols) in [(24, 76), (34, 110)] {
            session.resize(rows, cols).unwrap();
            // A local resize alone changes the frame. Require the application
            // to produce new bytes after resizing, too.
            let start = session.screen().unwrap();
            for _ in 0..20 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let now = session.screen().unwrap();
                if now != start && !now.trim().is_empty() && setup(name, &now) {
                    redraws += 1;
                    break;
                }
            }
        }
    }
    let alive = !matches!(session.observe().unwrap(), Observation::Exited(_));
    session.close().await.unwrap();
    println!("{name} setup={reached} redraws={redraws} alive_before_stop={alive} stopped=true");
    assert!(
        reached && alive && redraws == 2,
        "setup qualification failed for {name}"
    );
}
