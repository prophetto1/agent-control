// SPDX-License-Identifier: MIT AND Apache-2.0
// Adapted from Agent of Empires cabc21ce9c28, src/acp/acp_client/spawn.rs
// (c) 2026 Nathan Brake, and CCCC 1080769930c8, process_tree/resource.rs.
// AC launches a dedicated stdio child and owns its Windows Job. See THIRD_PARTY.md.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

use crate::{AcpError, Result};

pub(super) struct Worker {
    child: Child,
    #[cfg(windows)]
    job: win32job::Job,
}

impl Worker {
    pub(super) fn spawn(
        executable: &Path,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: &Path,
    ) -> Result<(Self, ChildStdin, ChildStdout)> {
        if !cwd.is_absolute() || !cwd.is_dir() {
            return Err(AcpError::WorkingDirectory);
        }
        if !executable.is_absolute() || !executable.is_file() {
            return Err(AcpError::Executable);
        }

        let mut cmd = Command::new(executable);
        cmd.args(args)
            .current_dir(cwd)
            .envs(env)
            // A normal ACP child has no binding to the separate inbox pilot.
            .env_remove("AC_INBOX_TICKET")
            .env_remove("AC_INBOX_PORT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        let job = {
            if !executable
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                return Err(AcpError::Executable);
            }
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            let mut limits = win32job::ExtendedLimitInfo::new();
            limits.limit_kill_on_job_close();
            win32job::Job::create_with_limit_info(&limits).map_err(|_| AcpError::Job)?
        };
        let mut child = cmd.spawn().map_err(|_| AcpError::Spawn)?;
        // As in the terminal host, assignment begins after spawn. Failure drops
        // the kill-on-drop child, and no protocol input has been sent yet.
        #[cfg(windows)]
        job.assign_process(child.raw_handle().ok_or(AcpError::Job)? as isize)
            .map_err(|_| AcpError::Job)?;
        let input = child.stdin.take().ok_or(AcpError::Spawn)?;
        let output = child.stdout.take().ok_or(AcpError::Spawn)?;
        Ok((
            Self {
                child,
                #[cfg(windows)]
                job,
            },
            input,
            output,
        ))
    }

    /// The driver has released the pipes. Give the agent a chance to exit
    /// on EOF, then stop the owned tree and confirm the root exited.
    pub(super) async fn stop(mut self) -> Result<()> {
        let early = timeout(Duration::from_millis(500), self.child.wait()).await;
        #[cfg(windows)]
        drop(self.job);
        if matches!(early, Ok(Ok(_))) {
            return Ok(());
        }
        let _ = self.child.start_kill();
        timeout(Duration::from_secs(2), self.child.wait())
            .await
            .map_err(|_| AcpError::Timeout("process exit"))?
            .map_err(|_| AcpError::Shutdown)?;
        Ok(())
    }
}
