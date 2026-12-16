// SPDX-License-Identifier: Apache-2.0
// Adapted from CCCC 1080769930c8, process_tree/windows_tests.rs.
// Use real ConPTY sessions and handle-based exit checks instead of a pipe EOF.
#![cfg(windows)]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use ac_pty::{PtyConfig, PtySession};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

const WAIT: Duration = Duration::from_secs(10);

// Leave the descendant outside the console. Closing the pseudoconsole alone
// must be insufficient to pass this test. A stray descendant times out on its own.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Write-Output 'ac-parent-ready'
$null = [Console]::ReadLine()
$info = [Diagnostics.ProcessStartInfo]::new()
$info.FileName = "$PSHOME\powershell.exe"
$info.Arguments = '-NoLogo -NoProfile -NonInteractive -Command Start-Sleep -Seconds 30'
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$child = [Diagnostics.Process]::Start($info)
Write-Output ('ac-child-' + $child.Id + '-alive')
$null = [Console]::ReadLine()
exit 0
"#;

fn observe(pid: u32) -> OwnedHandle {
    // SAFETY: request wait rights only and own the returned handle exactly once.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(
        !handle.is_null(),
        "open PID {pid}: {}",
        std::io::Error::last_os_error()
    );
    unsafe { OwnedHandle::from_raw_handle(handle) }
}

fn assert_running(process: &OwnedHandle) {
    // SAFETY: process remains open for the entire call.
    assert_eq!(
        unsafe { WaitForSingleObject(process.as_raw_handle(), 0) },
        WAIT_TIMEOUT
    );
}

fn assert_exited(process: &OwnedHandle) {
    // SAFETY: wait on the original handle, independent of PID reuse or exit code.
    assert_eq!(
        unsafe { WaitForSingleObject(process.as_raw_handle(), 5000) },
        WAIT_OBJECT_0
    );
}

fn family() -> (PtySession, OwnedHandle, OwnedHandle) {
    let mut session = PtySession::spawn(&PtyConfig::new("powershell.exe").args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        SCRIPT,
    ]))
    .unwrap();
    assert!(
        session.wait_for("ac-parent-ready", WAIT),
        "{}",
        session.screen_text()
    );
    let root = observe(session.process_id().unwrap());
    session.send_line("start").unwrap();
    assert!(
        session.wait_for("-alive", WAIT),
        "{}",
        session.screen_text()
    );
    let text = session.screen_text();
    let pid = text
        .split_once("ac-child-")
        .unwrap()
        .1
        .split_once("-alive")
        .unwrap()
        .0;
    let descendant = observe(pid.parse().unwrap());
    assert_running(&root);
    assert_running(&descendant);
    (session, root, descendant)
}

#[test]
fn stop_is_idempotent_and_does_not_affect_a_sibling_terminal() {
    let mut other = PtySession::spawn(&PtyConfig::new("cmd.exe").args(["/D", "/Q", "/K"])).unwrap();
    let (mut session, root, descendant) = family();
    session.kill().unwrap();
    session.kill().unwrap();
    assert_exited(&root);
    assert_exited(&descendant);
    assert!(session.wait_exit(WAIT).is_some());
    assert!(other.send_and_wait("set /a 182+137", "319", WAIT).unwrap());
}

#[test]
fn drop_terminates_the_assigned_tree() {
    let (session, root, descendant) = family();
    drop(session);
    assert_exited(&root);
    assert_exited(&descendant);
}

#[test]
fn observing_a_normal_exit_cleans_up_surviving_descendants() {
    let (mut session, root, descendant) = family();
    session.send_line("return").unwrap();
    assert_exited(&root);
    assert_running(&descendant);
    assert!(session.wait_exit(WAIT).unwrap().success());
    assert_exited(&descendant);
    session.kill().unwrap();
}
