// SPDX-License-Identifier: Apache-2.0
// Adapted from CCCC 1080769930c8, cccc-runtime/src/process_tree{.rs,/resource.rs}.
// AC keeps the Job in the session, creates it before spawn and bounds error cleanup.
// See third-party/cccc/LICENSE and THIRD_PARTY.md.

use std::io;
use std::time::{Duration, Instant};

use portable_pty::Child;

/// One non-inheritable handle per AC-created terminal. Closing its last copy
/// terminates all assigned processes, including descendants of an exited root.
pub(super) struct ProcessTree {
    job: Option<win32job::Job>,
}

impl ProcessTree {
    pub(super) fn new() -> io::Result<Self> {
        let mut limits = win32job::ExtendedLimitInfo::new();
        limits.limit_kill_on_job_close();
        let job = win32job::Job::create_with_limit_info(&limits)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self { job: Some(job) })
    }

    /// portable-pty returns a running child. Assign immediately by handle to
    /// avoid PID reuse. Children created before assignment may escape this Job.
    pub(super) fn assign(&self, child: &mut dyn Child) -> io::Result<()> {
        let handle = child
            .as_raw_handle()
            .ok_or_else(|| io::Error::other("PTY child has no handle"));
        let result = handle.and_then(|handle| {
            let job = self
                .job
                .as_ref()
                .ok_or_else(|| io::Error::other("PTY job closed"))?;
            job.assign_process(handle as isize)
                .map_err(|e| io::Error::other(e.to_string()))
        });
        if let Err(error) = result {
            // Never hand the caller an unsupervised session or retry a launch.
            // A successful kill request alone does not prove termination.
            let _ = child.kill();
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        return Err(io::Error::other(format!(
                            "PTY job assignment failed, child stopped: {error}"
                        )));
                    }
                    Ok(None) => std::thread::sleep(super::POLL),
                    Err(_) => break,
                }
            }
            return Err(io::Error::other(format!(
                "PTY job assignment failed, child exit unconfirmed: {error}"
            )));
        }
        Ok(())
    }

    pub(super) fn terminate(&mut self) {
        self.job.take();
    }
}
