//! Agent Control v2 terminal layer: a small, Windows-first PTY supervisor.
//!
//! Architecture follows the split proven in CCCC / codeg: the harness runs
//! under a real pseudo-terminal (`portable-pty`; ConPTY on Windows), its
//! output is rendered through a vt100 screen so readiness and blocked
//! patterns can be matched against clean text instead of ANSI bytes, and
//! input is written to the same PTY the human would type into. There is no
//! tmux dependency.
//!
//! This crate owns only the generic contract: spawn, write, render, wait for
//! a screen pattern, resize, exit/kill. Agent-specific launch details live in
//! `ac-core` manifests.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use portable_pty::{
    Child, CommandBuilder, MasterPty, PtySize, native_pty_system,
};

const RAW_LIMIT: usize = 64 * 1024;
const POLL: Duration = Duration::from_millis(25);

#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    #[error("pty io: {0}")]
    Io(#[from] std::io::Error),
    #[error("pty: {0}")]
    Pty(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyConfig {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub rows: u16,
    pub cols: u16,
}

impl PtyConfig {
    pub fn new(command: impl Into<String>) -> Self {
        PtyConfig {
            command: command.into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            rows: 30,
            cols: 120,
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn size(mut self, rows: u16, cols: u16) -> Self {
        self.rows = rows;
        self.cols = cols;
        self
    }
}

/// A live process under a pseudo-terminal.
///
/// Output arrives on a background reader thread and is fed into a vt100
/// screen; `screen_text()` is the rendered view, `raw_text()` the raw stream
/// tail (ANSI included) for diagnostics.
pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn Child + Send + Sync>,
    screen: Arc<Mutex<vt100::Parser>>,
    raw: Arc<Mutex<VecDeque<u8>>>,
    eof: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

impl PtySession {
    pub fn spawn(config: &PtyConfig) -> Result<Self, PtyError> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: config.rows,
                cols: config.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| PtyError::Pty(error.to_string()))?;

        let mut command = CommandBuilder::new(&config.command);
        command.args(&config.args);
        if let Some(cwd) = &config.cwd {
            command.cwd(cwd);
        }
        for (key, value) in &config.env {
            command.env(key, value);
        }

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| PtyError::Pty(error.to_string()))?;
        // Close the slave handle here; the child owns the other end now. If
        // the slave stays open the reader never sees EOF after exit.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| PtyError::Pty(error.to_string()))?;
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(
            pair.master
                .take_writer()
                .map_err(|error| PtyError::Pty(error.to_string()))?,
        ));

        let screen = Arc::new(Mutex::new(vt100::Parser::new(
            nonzero(config.rows),
            nonzero(config.cols),
            0,
        )));
        let raw = Arc::new(Mutex::new(VecDeque::with_capacity(RAW_LIMIT)));
        let eof = Arc::new(AtomicBool::new(false));

        let thread_screen = Arc::clone(&screen);
        let thread_raw = Arc::clone(&raw);
        let thread_eof = Arc::clone(&eof);
        let thread_writer = Arc::clone(&writer);
        let handle = thread::Builder::new()
            .name("ac-pty-reader".into())
            .spawn(move || {
                let mut buffer = [0u8; 8192];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            let chunk = &buffer[..read];
                            thread_screen.lock().unwrap().process(chunk);
                            {
                                let mut raw = thread_raw.lock().unwrap();
                                for byte in chunk {
                                    if raw.len() == RAW_LIMIT {
                                        raw.pop_front();
                                    }
                                    raw.push_back(*byte);
                                }
                            }
                            answer_terminal_queries(chunk, &thread_writer);
                        }
                    }
                }
                thread_eof.store(true, Ordering::SeqCst);
            })
            .map_err(PtyError::Io)?;

        Ok(PtySession {
            master: pair.master,
            writer,
            child,
            screen,
            raw,
            eof,
            reader: Some(handle),
        })
    }

    /// Write raw bytes as if typed; callers sending a command line should use
    /// `send_line`, which appends the carriage return ConPTY expects.
    pub fn write_raw(&mut self, data: &str) -> Result<(), PtyError> {
        let mut writer = self.writer.lock().unwrap();
        writer.write_all(data.as_bytes())?;
        writer.flush()?;
        Ok(())
    }

    /// Type one line and submit it.
    pub fn send_line(&mut self, line: &str) -> Result<(), PtyError> {
        let mut payload = String::with_capacity(line.len() + 1);
        payload.push_str(line);
        payload.push('\r');
        self.write_raw(&payload)
    }

    /// Rendered screen text (trailing spaces preserved as vt100 reports them).
    pub fn screen_text(&self) -> String {
        self.screen.lock().unwrap().screen().contents()
    }

    /// Raw stream tail as lossy UTF-8, for diagnostics only.
    pub fn raw_text(&self) -> String {
        let raw = self.raw.lock().unwrap();
        let bytes: Vec<u8> = raw.iter().copied().collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Wait until the rendered screen contains `needle`. Returns false on
    /// timeout or once the process has exited without the needle appearing.
    pub fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
        self.wait_for_any(&[needle], timeout).is_some()
    }

    /// Wait until the rendered screen contains any of `needles`. Returns the
    /// index of the first match. A process exit cuts the wait short after one
    /// final screen check.
    pub fn wait_for_any(&self, needles: &[&str], timeout: Duration) -> Option<usize> {
        if needles.is_empty() {
            return None;
        }
        let deadline = Instant::now() + timeout;
        loop {
            {
                let parser = self.screen.lock().unwrap();
                let text = parser.screen().contents();
                if let Some(index) = needles.iter().position(|needle| text.contains(needle)) {
                    return Some(index);
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            if self.eof.load(Ordering::SeqCst) {
                // The reader may have delivered the final bytes before EOF.
                let text = self.screen_text();
                return needles.iter().position(|needle| text.contains(needle));
            }
            thread::sleep(POLL);
        }
    }

    /// Type a line and wait for its effect to appear on screen. Useful for
    /// smoke checks and for harnesses that expose no structured protocol.
    pub fn send_and_wait(
        &mut self,
        line: &str,
        expect: &str,
        timeout: Duration,
    ) -> Result<bool, PtyError> {
        self.send_line(line)?;
        Ok(self.wait_for(expect, timeout))
    }

    pub fn resize(&self, rows: u16, cols: u16) -> Result<(), PtyError> {
        self.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| PtyError::Pty(error.to_string()))?;
        self.screen
            .lock()
            .unwrap()
            .set_size(nonzero(rows), nonzero(cols));
        Ok(())
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    pub fn try_wait(&mut self) -> Result<Option<portable_pty::ExitStatus>, PtyError> {
        self.child
            .try_wait()
            .map_err(|error| PtyError::Pty(error.to_string()))
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> Option<portable_pty::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => {}
                Err(_) => return None,
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(POLL);
        }
    }

    /// Terminate the child. Safe to call after the child already exited.
    pub fn kill(&mut self) -> Result<(), PtyError> {
        self.child
            .kill()
            .map_err(|error| PtyError::Pty(error.to_string()))
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // The reader thread ends on PTY EOF once the child is gone; detach it
        // rather than blocking a drop that may run inside an async context.
        self.reader.take();
    }
}

fn nonzero(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).unwrap_or(NonZeroU16::MIN)
}

/// Windows ConPTY talks to its client like a terminal emulator: it asks for
/// the cursor position with DSR (`ESC[6n`) and waits for the reply before the
/// child keeps rendering. A headless supervisor has to answer, or `cmd.exe`
/// and full-screen TUIs stall after the first frame.
fn answer_terminal_queries(chunk: &[u8], writer: &Arc<Mutex<Box<dyn Write + Send>>>) {
    const DSR_CURSOR: &[u8] = b"\x1b[6n";
    const CPR: &[u8] = b"\x1b[1;1R";
    if chunk
        .windows(DSR_CURSOR.len())
        .any(|window| window == DSR_CURSOR)
    {
        if let Ok(mut writer) = writer.lock() {
            let _ = writer.write_all(CPR);
            let _ = writer.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_shot(script: &str) -> PtyConfig {
        #[cfg(windows)]
        {
            PtyConfig::new("cmd.exe").args(["/C", script])
        }
        #[cfg(not(windows))]
        {
            PtyConfig::new("sh").args(["-c", script])
        }
    }

    fn interactive() -> PtyConfig {
        #[cfg(windows)]
        {
            PtyConfig::new("cmd.exe").args(["/Q", "/K"])
        }
        #[cfg(not(windows))]
        {
            PtyConfig::new("sh")
        }
    }

    #[test]
    fn one_shot_output_is_rendered() {
        let session = PtySession::spawn(&one_shot("echo ac-pty-ok")).expect("spawn pty");
        assert!(
            session.wait_for("ac-pty-ok", Duration::from_secs(10)),
            "screen was:\n{}",
            session.screen_text()
        );
    }

    #[test]
    fn interactive_input_round_trips() {
        let mut session = PtySession::spawn(&interactive()).expect("spawn pty");
        let (command, expect) = if cfg!(windows) {
            ("set /A 40+2", "42")
        } else {
            ("echo $((40+2))", "42")
        };
        let matched = session
            .send_and_wait(command, expect, Duration::from_secs(10))
            .expect("send");
        assert!(matched, "screen was:\n{}", session.screen_text());
    }

    #[test]
    fn missing_pattern_times_out_and_reports_cleanly() {
        let session = PtySession::spawn(&one_shot("echo done-marker")).expect("spawn pty");
        assert!(session.wait_for("done-marker", Duration::from_secs(10)));
        let started = Instant::now();
        assert!(!session.wait_for("never-present-xyz", Duration::from_millis(300)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn kill_ends_the_child() {
        let mut session = PtySession::spawn(&interactive()).expect("spawn pty");
        assert!(session.process_id().is_some());
        session.kill().expect("kill");
        assert!(session.wait_exit(Duration::from_secs(5)).is_some());
    }
}
