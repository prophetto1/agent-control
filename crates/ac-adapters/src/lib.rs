//! Session adapters. Route applications through [control]. A terminal screen
//! provides hints about activity and never proves delivery.
pub mod acp;
pub mod control;
mod detect;

use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use ac_core::{AgentManifest, Registry, Transport};
use ac_pty::{PtyConfig, PtyError, PtySession};
use anyhow::{Context, Result, ensure};
use detect::Detector;
pub use detect::{ScreenHint, Status};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    Unknown,
    Screen(ScreenHint),
    Exited(u32),
}

static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::builtin);

/// Configured launch capabilities only. No process, filesystem or identity probes.
pub fn configured_terminals() -> impl Iterator<Item = &'static AgentManifest> {
    REGISTRY
        .agents()
        .iter()
        .filter(|agent| agent.launch(Transport::Pty).is_some())
}

fn terminal_spec(name: &str) -> Result<(&'static AgentManifest, Option<&'static Detector>)> {
    let agent = REGISTRY.get(name).context("unknown agent")?;
    agent
        .launch(Transport::Pty)
        .context("agent has no PTY transport")?;
    let detector = agent
        .terminal
        .screen_rules
        .as_deref()
        .map(Detector::for_agent)
        .transpose()?;
    Ok((agent, detector))
}

/// Native programs only. An absolute executable prevents running an unrelated
/// command from the chosen workspace or interpreting an npm shell shim.
#[cfg(windows)]
fn windows_executable(command: &str, fallback: Option<&str>) -> Result<String> {
    ensure!(
        !command.contains(['/', '\\', ':']) && !matches!(command, "" | "." | ".."),
        "expected a native CLI name"
    );
    let path = std::env::var_os("PATH").context("PATH is missing")?;
    let roots: Vec<_> = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    let exe = Path::new(command).with_extension("exe");
    std::iter::once(exe.as_path())
        .chain(fallback.map(Path::new))
        .flat_map(|relative| roots.iter().map(move |dir| dir.join(relative)))
        .find(|path| path.is_file())
        .with_context(|| format!("no native Windows executable found for {command}"))?
        .into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("non-Unicode executable path"))
}

/// Check launch resolution in the host's environment without running a harness.
#[cfg(windows)]
pub fn terminal_available(agent: &AgentManifest) -> bool {
    config_for(agent).is_ok()
}

fn config_for(agent: &AgentManifest) -> Result<PtyConfig> {
    let launch = agent
        .launch(Transport::Pty)
        .context("agent has no PTY transport")?;
    #[cfg(windows)]
    let command = windows_executable(
        &launch.command,
        agent.terminal.windows_exe_fallback.as_deref(),
    )?;
    #[cfg(not(windows))]
    let command = &launch.command;
    let mut config = PtyConfig::new(command).args(&launch.args);
    config.env.clone_from(&launch.env);
    Ok(config)
}

fn version_pattern(agent: &AgentManifest) -> Result<regex::Regex> {
    let pattern = agent
        .terminal
        .version_pattern
        .as_deref()
        .context("this terminal has no configured version check")?;
    let pattern = regex::Regex::new(pattern).context("invalid terminal version pattern")?;
    ensure!(!pattern.is_match(""), "version pattern must require output");
    Ok(pattern)
}

/// A fresh, locally owned PTY. There is no implicit inbox or identity binding.
pub struct AgentTerminal {
    detector: Option<&'static Detector>,
    session: PtySession,
}

impl AgentTerminal {
    /// Start a new interactive agent with no initial prompt.
    pub fn launch(agent: &str, cwd: &Path) -> Result<Self> {
        let (spec, detector) = terminal_spec(agent)?;
        Self::start(detector, config_for(spec)?.cwd(cwd))
    }

    fn start(detector: Option<&'static Detector>, config: PtyConfig) -> Result<Self> {
        Ok(Self {
            detector,
            session: PtySession::spawn(&config)?,
        })
    }

    /// Access this session's existing input, resize and stop controls.
    pub fn terminal(&mut self) -> &mut PtySession {
        &mut self.session
    }

    /// A confirmed exit overrides any leftover prompt. The returned hint
    /// contains only a static rule ID and classification, never the screen.
    pub fn observe(&mut self) -> Result<Observation, PtyError> {
        let hint = self
            .detector
            .and_then(|d| d.read(&self.session.screen_text()));
        if let Some(status) = self.session.try_wait()? {
            return Ok(Observation::Exited(status.exit_code()));
        }
        Ok(hint.map_or(Observation::Unknown, Observation::Screen))
    }

    /// Exercise the same registry and terminal host without sending a prompt.
    /// Require successful exit and printed output, including late PTY bytes.
    pub fn check_version(agent: &str) -> Result<()> {
        let (spec, detector) = terminal_spec(agent)?;
        let pattern = version_pattern(spec)?;
        let mut config = config_for(spec)?;
        // A version probe runs at the executable root, never inside a chat subcommand.
        config.args = vec!["--version".to_owned()];
        let mut probe = Self::start(detector, config)?;
        let result = probe
            .session
            .wait_exit(Duration::from_secs(15))
            .context("terminal version check did not finish")?;
        ensure!(
            result.success(),
            "version command exited with code {}",
            result.exit_code()
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !pattern.is_match(&probe.session.screen_text()) {
            ensure!(
                std::time::Instant::now() < deadline,
                "expected agent version banner missing from terminal"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_wires_every_declared_rule_and_alias_without_launching() {
        for agent in configured_terminals() {
            let (selected, detector) = terminal_spec(&agent.id).unwrap();
            assert_eq!(detector.is_some(), selected.terminal.screen_rules.is_some());
            if selected.terminal.version_pattern.is_some() {
                version_pattern(selected).unwrap();
            }
            for alias in &agent.aliases {
                assert!(std::ptr::eq(selected, terminal_spec(alias).unwrap().0));
            }
        }
        assert!(terminal_spec("cmd.exe").is_err());
        assert!(terminal_spec("agent").is_err());
        assert!(terminal_spec("oh-my-pi").unwrap().1.is_none());
        assert!(terminal_spec("claude").unwrap().1.is_some());
    }

    #[test]
    fn version_checks_are_explicit_and_match_only_the_declared_banner() {
        let banner = |id| version_pattern(terminal_spec(id).unwrap().0).unwrap();
        assert!(banner("codex-cli").is_match("codex-cli 0.177.4"));
        assert!(banner("hermes-agent").is_match("Hermes Agent v1.0.3 · stable"));
        assert!(banner("grok").is_match("grok 1.0.106"));
        assert!(banner("omp").is_match("omp/19.4.9"));
        assert!(banner("claude").is_match("2.1.337 (Claude Code)"));
        assert!(!banner("codex").is_match("Hermes Agent v1.0.3"));
        assert!(!banner("hermes").is_match("Command failed with exit code 1"));
        assert!(!banner("codex").is_match("codex-cli 0.17"));
        assert!(version_pattern(terminal_spec("opencode").unwrap().0).is_err());
    }

    #[test]
    fn real_terminal_output_is_classified_and_exit_supersedes_the_screen() {
        let (_, detector) = terminal_spec("codex-cli").unwrap();
        #[cfg(windows)]
        let config = PtyConfig::new("cmd.exe").args(["/D", "/Q", "/K", "echo Esc to interrupt"]);
        #[cfg(not(windows))]
        let config = PtyConfig::new("sh").args(["-c", "echo 'Esc to interrupt'; read line"]);
        let mut agent = AgentTerminal::start(detector, config).unwrap();
        let timeout = Duration::from_secs(10);
        assert!(agent.terminal().wait_for("Esc to interrupt", timeout));
        assert_eq!(
            agent.observe().unwrap(),
            Observation::Screen(ScreenHint {
                status: Status::Running,
                rule: "interrupt_hint",
                visible: true,
            })
        );
        agent.terminal().send_line("exit").unwrap();
        assert!(agent.terminal().wait_exit(timeout).unwrap().success());
        assert_eq!(agent.observe().unwrap(), Observation::Exited(0));
    }
}
