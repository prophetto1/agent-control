// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/acp/capability_probe.rs.
// The isolated list operation also adapts src/acp/session_listing.rs.
// AC uses built-ins and installed executables. The probe stops after initialize.

//! Explicit local ACP transport, independent of terminal support.
use super::REGISTRY;
use ac_core::{AgentManifest, LaunchSpec, Transport};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

pub use ac_acp::{
    AcpClient, AcpError, AcpSession, CancellationToken, Capabilities, ContentBlock,
    PendingPermission, PermissionDecision, PermissionDetails, PermissionError, PermissionInbox,
    PermissionKind, PermissionLocation, PermissionOption, SessionUpdate, SessionUpdates,
    StopReason, ToolCallStatus,
};

pub fn configured_agents() -> impl Iterator<Item = &'static AgentManifest> {
    REGISTRY
        .agents()
        .iter()
        .filter(|agent| agent.launch(Transport::Acp).is_some())
}

fn spec(name: &str) -> Result<&'static LaunchSpec> {
    let agent = REGISTRY.get(name).context("unknown agent")?;
    let spec = agent
        .launch(Transport::Acp)
        .context("agent has no configured ACP adapter")?;
    ensure!(
        spec.command
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
        "expected a built-in adapter name"
    );
    Ok(spec)
}

pub(crate) fn executable(command: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    {
        super::windows_executable(command, None).map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        let path = std::env::var_os("PATH").context("PATH is missing")?;
        std::env::split_paths(&path)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(command))
            .find(|path| path.is_file())
            .with_context(|| format!("no local executable found for {command}"))
    }
}

/// Select by configured ID or alias. The caller must choose a trusted working directory.
pub async fn launch(name: &str, cwd: &Path) -> Result<AcpClient> {
    let spec = spec(name)?;
    let program = executable(&spec.command)?;
    Ok(AcpClient::launch(&program, &spec.args, &spec.env, cwd).await?)
}

/// Negotiate capabilities without creating a session or submitting a turn.
pub async fn probe_agent(name: &str) -> Result<Capabilities> {
    inspect(name, |client| async move {
        let capabilities = client.capabilities();
        client.shutdown().await?;
        Ok(capabilities)
    })
    .await
}

pub(crate) async fn list_agent(name: &str) -> Result<ac_acp::SessionListing> {
    inspect(
        name,
        |client| async move { Ok(client.list_sessions().await?) },
    )
    .await
}

async fn inspect<T, F: Future<Output = Result<T>>>(
    name: &str,
    operation: impl FnOnce(AcpClient) -> F,
) -> Result<T> {
    let tmp = tempfile::Builder::new()
        .prefix("ac-acp-probe-")
        .tempdir()
        .context("cannot create probe directory")?;
    let result = async {
        let client = launch(name, tmp.path()).await?;
        operation(client).await
    }
    .await;
    cleanup_probe(tmp)
        .await
        .context("cannot remove probe directory")?;
    result
}

async fn cleanup_probe(tmp: tempfile::TempDir) -> std::io::Result<()> {
    #[cfg(windows)]
    let path = tmp.path().to_owned();
    let result = tmp.close();
    // TempDir wraps the Windows error with path context, losing raw_os_error.
    // Ask Windows directly about the empty directory before deciding to wait.
    // The launcher may release it just after the root process handle signals.
    // Never repeat the recursive cleanup or launch the harness again.
    #[cfg(windows)]
    if result.is_err() {
        for attempt in 0..=40 {
            match std::fs::remove_dir(&path) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) if attempt < 40 && matches!(e.raw_os_error(), Some(5 | 32 | 145)) => {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[tokio::test]
    async fn cleanup_retries_an_empty_probe_directory_held_after_exit() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let probe = tempfile::tempdir_in(root.path()).unwrap();
        let path = probe.path().to_owned();
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3) // Allow reads and writes, hold deletion.
            .custom_flags(0x02000000) // FILE_FLAG_BACKUP_SEMANTICS for a directory.
            .open(&path)
            .unwrap();
        assert!(std::fs::remove_dir(&path).is_err());
        let (removed, ()) = tokio::join!(cleanup_probe(probe), async {
            tokio::time::sleep(std::time::Duration::from_millis(125)).await;
            drop(handle);
        });
        removed.unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn acp_selection_is_explicit_alias_aware_and_independent_of_terminals() {
        for agent in configured_agents() {
            let selected = spec(&agent.id).unwrap();
            assert!(!matches!(
                selected.command.as_str(),
                "npx" | "npm" | "cmd" | "powershell"
            ));
            for alias in &agent.aliases {
                assert_eq!(selected, spec(alias).unwrap());
            }
        }
        assert_eq!(
            spec("grok").unwrap().args,
            ["agent", "--no-leader", "stdio"]
        );
        assert_eq!(spec("oh-my-pi").unwrap().args, ["acp"]);
        assert_eq!(spec("hermes").unwrap().args, ["acp"]);
        assert_eq!(spec("claude").unwrap().command, "claude-agent-acp");
        assert_eq!(spec("codex").unwrap().command, "codex-acp");
        assert!(spec("cursor").is_err());
        assert!(spec("cmd.exe").is_err());
    }
}
