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

mod input;
mod output;

/// Visible screen and exclusive byte offset taken at the same read boundary.
pub struct TerminalSnapshot {
    pub rows: u16,
    pub columns: u16,
    pub alternate: bool,
    pub data: String,
    pub end: u64,
}
pub use output::OutputWindow;
#[cfg(windows)]
mod windows_job;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

const RAW_LIMIT: usize = 64 * 1024;
const POLL: Duration = Duration::from_millis(25);

#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    #[error("pty io: {0}")]
    Io(#[from] std::io::Error),
    #[error("pty: {0}")]
    Pty(String),
    #[error(
        "terminal input unconfirmed ({written} bytes confirmed). Check the screen before closing"
    )]
    InputUnconfirmed { written: usize },
    #[error("terminal input unavailable after a closed, overloaded or uncertain write")]
    InputUnavailable,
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
    writer: input::InputWriter,
    child: Box<dyn Child + Send + Sync>,
    #[cfg(windows)]
    tree: windows_job::ProcessTree,
    screen: Arc<Mutex<vt100::Parser<CursorReplies>>>,
    raw: Arc<Mutex<output::Output>>,
    eof: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

impl PtySession {
    pub fn spawn(config: &PtyConfig) -> Result<Self, PtyError> {
        Self::spawn_with_writer(config, std::convert::identity)
    }

    fn spawn_with_writer(
        config: &PtyConfig,
        wrap: impl FnOnce(Box<dyn Write + Send>) -> Box<dyn Write + Send>,
    ) -> Result<Self, PtyError> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: config.rows,
                cols: config.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| PtyError::Pty(error.to_string()))?;

        let mut command = CommandBuilder::new(&config.command);
        configure_environment(&mut command, &config.env);
        command.args(&config.args);
        if let Some(cwd) = &config.cwd {
            command.cwd(cwd);
        }
        // Acquire both ends before launch so setup errors cannot strand a child.
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| PtyError::Pty(error.to_string()))?;
        let sink = pair
            .master
            .take_writer()
            .map_err(|error| PtyError::Pty(error.to_string()))?;
        let (writer, responses) = input::InputWriter::start(wrap(sink))?;

        let screen = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            nonzero(config.rows),
            nonzero(config.cols),
            0,
            CursorReplies::default(),
        )));
        let raw = Arc::new(Mutex::new(output::Output::default()));
        let eof = Arc::new(AtomicBool::new(false));

        let thread_screen = Arc::clone(&screen);
        let thread_raw = Arc::clone(&raw);
        let thread_eof = Arc::clone(&eof);
        // CCCC's spawn_pty ownership pattern, scoped to this terminal.
        #[cfg(windows)]
        let tree = windows_job::ProcessTree::new()?;
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| PtyError::Pty(error.to_string()))?;
        #[cfg(windows)]
        tree.assign(&mut *child)?;
        drop(pair.slave);

        let handle = thread::Builder::new()
            .name("ac-pty-reader".into())
            .spawn(move || {
                let mut buffer = [0u8; 8192];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            let chunk = &buffer[..read];
                            let replies = {
                                let mut parser = thread_screen.lock().unwrap();
                                parser.process(chunk);
                                // Commit the bytes before allowing a new viewer to snapshot.
                                thread_raw.lock().unwrap().append(chunk);
                                std::mem::take(&mut parser.callbacks_mut().0)
                            };
                            // Keep draining output even while the input pipe is full.
                            if !replies.is_empty() {
                                responses.enqueue(replies);
                            }
                        }
                    }
                }
                thread_eof.store(true, Ordering::SeqCst);
            })
            .map_err(|error| {
                // On Windows the local Job also closes on this return path.
                let _ = child.kill();
                PtyError::Io(error)
            })?;

        Ok(PtySession {
            master: pair.master,
            writer,
            child,
            #[cfg(windows)]
            tree,
            screen,
            raw,
            eof,
            reader: Some(handle),
        })
    }

    /// Write raw bytes as if typed; callers sending a command line should use
    /// `send_line`, which appends the carriage return ConPTY expects.
    pub fn write_raw(&mut self, data: &str) -> Result<(), PtyError> {
        self.writer.write(data)
    }

    /// Never perform a blocking OS write on the async host.
    pub async fn write_raw_async(&mut self, data: &str) -> Result<(), PtyError> {
        self.writer.write_async(data).await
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

    pub fn snapshot(&self) -> TerminalSnapshot {
        let parser = self.screen.lock().unwrap();
        let screen = parser.screen();
        let (rows, columns) = screen.size();
        TerminalSnapshot {
            rows: rows.get(),
            columns: columns.get(),
            alternate: screen.alternate_screen(),
            data: screen.state_formatted(),
            end: self.raw.lock().unwrap().end,
        }
    }

    /// Raw stream tail as lossy UTF-8, for diagnostics only.
    pub fn raw_text(&self) -> String {
        String::from_utf8_lossy(&self.output_since(0).bytes).into_owned()
    }

    /// Read retained terminal bytes without advancing any other reader.
    pub fn output_since(&self, cursor: u64) -> OutputWindow {
        self.raw.lock().unwrap().since(cursor)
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
        let status = self.child.try_wait()?;
        #[cfg(windows)]
        if status.is_some() {
            self.tree.terminate();
        }
        Ok(status)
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

    /// Request termination. On Windows this covers the entire assigned job.
    /// Safe to call again. Use wait_exit to confirm the root has exited.
    pub fn kill(&mut self) -> Result<(), PtyError> {
        self.writer.stop();
        #[cfg(windows)]
        self.tree.terminate();
        #[cfg(not(windows))]
        self.child.kill()?;
        Ok(())
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        let _ = self.kill();
        // The reader thread ends on PTY EOF once the child is gone; detach it
        // rather than blocking a drop that may run inside an async context.
        self.reader.take();
    }
}

// Adapted from CCCC 1080769930c8, cccc-runtime/src/group_terminal.rs
// (Apache-2.0). AC respects an intentionally restricted launcher environment.
fn configure_environment(command: &mut CommandBuilder, overrides: &BTreeMap<String, String>) {
    #[cfg(windows)]
    {
        // portable-pty 0.9 imports machine and user registry values at
        // construction, even if a test host explicitly cleared its environment.
        command.env_clear();
        for (key, value) in std::env::vars_os() {
            command.env(key, value);
        }
    }
    for (key, value) in overrides {
        command.env(key, value);
    }
    // Only the pilot can issue a session-bound MCP capability.
    command.env_remove("AC_INBOX_TICKET");
    command.env_remove("AC_INBOX_PORT");
}

fn nonzero(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).unwrap_or(NonZeroU16::MIN)
}

/// Windows ConPTY talks to its client like a terminal emulator: it asks for
/// the cursor position with DSR (`ESC[6n`) and waits for the reply before the
/// child keeps rendering. A headless supervisor has to answer, or `cmd.exe`
/// and full-screen TUIs stall after the first frame.
#[derive(Default)]
struct CursorReplies(Vec<u8>);

impl vt100::Callbacks for CursorReplies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        prefix: Option<u8>,
        intermediate: Option<u8>,
        params: &[&[u16]],
        action: char,
    ) {
        // Let the VT parser handle split reads and report the position at
        // each query, even when later bytes in this batch move the cursor.
        if prefix.is_none() && intermediate.is_none() && action == 'n' && matches!(params, &[&[6]])
        {
            let (row, col) = screen.cursor_position();
            let col = col.saturating_add(1).min(screen.size().1.get());
            write!(self.0, "\x1b[{};{}R", row + 1, col).expect("write to Vec");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn launch_does_not_restore_out_of_process_values_or_inbox_grants() {
        let mut command = CommandBuilder::new("cmd.exe");
        command.env("AC_FAKE_REGISTRY_ONLY_72319", "external");
        let overrides = BTreeMap::from([
            ("AC_TEST_MARKER".into(), "explicit".into()),
            ("ac_inbox_ticket".into(), "fixture".into()),
            ("AC_INBOX_PORT".into(), "7".into()),
        ]);
        configure_environment(&mut command, &overrides);
        assert!(command.get_env("AC_FAKE_REGISTRY_ONLY_72319").is_none());
        assert!(command.get_env("AC_INBOX_TICKET").is_none());
        assert!(command.get_env("AC_INBOX_PORT").is_none());
        assert!(
            command
                .get_env("AC_TEST_MARKER")
                .is_some_and(|v| v == "explicit")
        );
        assert!(command.get_env("PATH") == std::env::var_os("PATH").as_deref());
    }

    #[test]
    fn cursor_queries_survive_split_reads_and_report_the_current_position() {
        let mut p = vt100::Parser::new_with_callbacks(
            nonzero(10),
            nonzero(20),
            0,
            CursorReplies::default(),
        );
        p.process(b"\x1b[6");
        assert!(p.callbacks().0.is_empty());
        p.process(b"n\x1b[3;4H\x1b[6n\x1b[5n\x1b[?6n");
        assert_eq!(p.callbacks().0, b"\x1b[1;1R\x1b[3;4R");
    }

    #[test]
    fn resize_keeps_interactive_input_and_parser_in_sync() {
        let mut session = PtySession::spawn(&interactive()).unwrap();
        session.resize(24, 82).unwrap();
        let parser_size = session.screen.lock().unwrap().screen().size();
        assert_eq!(parser_size, (nonzero(24), nonzero(82)));
        let size = session.master.get_size().unwrap();
        assert_eq!((size.rows, size.cols), (24, 82));
        let cmd = if cfg!(windows) {
            "set /A 199+27"
        } else {
            "echo $((199+27))"
        };
        assert!(
            session
                .send_and_wait(cmd, "226", Duration::from_secs(10))
                .unwrap()
        );
    }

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

    #[cfg(windows)]
    #[tokio::test]
    async fn stalled_flush_leaves_conpty_readable_and_stoppable() {
        use std::sync::mpsc;
        const INPUT: &str = "set /A 199+27\r";
        struct HoldFlush {
            sink: Box<dyn Write + Send>,
            hold: bool,
            entered: Option<tokio::sync::oneshot::Sender<()>>,
            release: mpsc::Receiver<()>,
        }
        impl Write for HoldFlush {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.hold |= data == INPUT.as_bytes();
                self.sink.write(data)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.sink.flush()?;
                if self.hold
                    && let Some(entered) = self.entered.take()
                {
                    let _ = entered.send(());
                    let _ = self.release.recv_timeout(Duration::from_secs(15));
                }
                Ok(())
            }
        }

        let (entered, waiting) = tokio::sync::oneshot::channel();
        let (release, gate) = mpsc::channel();
        let mut session = PtySession::spawn_with_writer(&interactive(), move |sink| {
            Box::new(HoldFlush {
                sink,
                hold: false,
                entered: Some(entered),
                release: gate,
            })
        })
        .unwrap();
        assert!(session.wait_for(">", Duration::from_secs(5)));
        tokio::select! {
            result = session.write_raw_async(INPUT) => panic!("unexpected confirmation {result:?}"),
            result = waiting => result.unwrap(),
        }
        // The shell received the command, but its write never acknowledged.
        assert!(session.wait_for("226", Duration::from_secs(4)));
        assert!(matches!(
            session.write_raw_async(INPUT).await,
            Err(PtyError::InputUnavailable)
        ));
        session.kill().unwrap();
        assert!(session.wait_exit(Duration::from_secs(3)).is_some());
        release.send(()).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn failed_assignment_stops_the_new_child_and_returns_an_error() {
        // A deliberately closed Job makes registration fail deterministically.
        // The original Job still guards the test process if this assertion fails.
        let mut session = PtySession::spawn(&interactive()).unwrap();
        let mut closed = windows_job::ProcessTree::new().unwrap();
        closed.terminate();
        let err = closed.assign(&mut *session.child).unwrap_err();
        assert!(err.to_string().contains("child stopped"), "{err}");
        assert!(session.try_wait().unwrap().is_some());
    }
}
