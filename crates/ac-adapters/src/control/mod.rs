// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/server/api/sessions/surfaces.rs
// and src/acp/resolved_agent.rs. AC uses a native reader, ACP or an owned PTY.
// See THIRD_PARTY.md.

//! Resolve the profile and requested operation before touching a runtime.
//! A handle holds one immutable route and cannot be retargeted.

mod native;

use crate::{AgentTerminal, Observation, REGISTRY, acp};
use ac_core::AgentManifest;
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use ac_core::Transport;
pub use hc_core::{Receipt, ReceiptStatus};
pub use native::{Family, Native, Reader, SessionRow, Transcript, TranscriptRow};

#[derive(Debug, Clone, Copy)]
pub struct Profile(&'static AgentManifest);

/// Published capabilities of the implemented transports. No installation check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surfaces {
    pub native: Option<Native>,
    pub structured: Option<StructuredSurface>,
    pub terminal: Option<TerminalSurface>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StructuredSurface {
    pub prompt: bool,
    /// AC can answer ACP permission requests on an opt-in interactive turn.
    /// A particular adapter may never request a decision.
    pub approvals: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSurface {
    pub keys: bool,
    pub screen_rules: bool,
    pub version_check: bool,
}

impl Profile {
    pub fn resolve(name: &str) -> Result<Self> {
        REGISTRY.get(name).map(Self).context("unknown agent")
    }

    pub fn all() -> impl Iterator<Item = Self> {
        REGISTRY.agents().iter().map(Self)
    }

    pub fn id(self) -> &'static str {
        &self.0.id
    }

    pub fn surfaces(self) -> Surfaces {
        Surfaces {
            native: Native::for_profile(self),
            structured: self.0.launch(Transport::Acp).map(|_| StructuredSurface {
                prompt: true,
                approvals: true,
            }),
            terminal: self.0.launch(Transport::Pty).map(|_| TerminalSurface {
                keys: true,
                screen_rules: self.0.terminal.screen_rules.is_some(),
                version_check: self.0.terminal.version_pattern.is_some(),
            }),
        }
    }

    fn native(self) -> Result<Native> {
        self.surfaces()
            .native
            .context("agent has no native board connection")
    }

    /// No resume or turn, even when a stored session is selected.
    pub async fn reader(self) -> Result<Reader> {
        self.native()?.connect().await
    }

    /// Discover stored ACP sessions without opening any of them.
    pub async fn list_structured(self) -> Result<StructuredListing> {
        ensure!(
            self.surfaces().structured.is_some(),
            "agent has no configured ACP adapter"
        );
        let listing = acp::list_agent(self.id()).await?;
        let sessions = listing
            .sessions
            .into_iter()
            .map(|row| {
                Ok(StructuredEntry {
                    key: SessionKey::new(self.id(), Transport::Acp, &row.id)?,
                    cwd: row.cwd,
                    title: row.title,
                    updated_at: row.updated_at,
                    can_load: listing.can_load,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(StructuredListing {
            sessions,
            truncated: listing.truncated,
            can_load: listing.can_load,
        })
    }

    pub fn existing_key(self, id: &str) -> Result<SessionKey> {
        SessionKey::new(self.id(), self.native()?.transport(), id)
    }

    // The request expresses the required interaction. In particular, list
    // and send to an existing session must never launch an ACP replacement.
    pub fn route(self, target: &Target<'_>) -> Result<Transport> {
        let surfaces = self.surfaces();
        match target {
            Target::Existing(id) => Ok(self.existing_key(id)?.transport),
            Target::Terminal(cwd) => {
                ensure!(surfaces.terminal.is_some(), "agent has no terminal");
                ensure!(
                    cwd.is_absolute() && cwd.is_dir(),
                    "terminal requires an absolute working directory"
                );
                Ok(Transport::Pty)
            }
            Target::Structured { cwd, load } => {
                ensure!(
                    surfaces.structured.is_some(),
                    "agent has no configured ACP adapter"
                );
                ensure!(
                    cwd.is_absolute() && cwd.is_dir(),
                    "ACP requires an absolute working directory"
                );
                if let Some(id) = load {
                    validate_id(id)?;
                }
                Ok(Transport::Acp)
            }
        }
    }

    pub async fn open(self, target: Target<'_>) -> Result<Session> {
        let transport = self.route(&target)?;
        let (key, backend) = match target {
            Target::Existing(id) => {
                let native = self.native()?;
                (
                    self.existing_key(id)?,
                    Backend::Existing(native, native.resolve()?),
                )
            }
            Target::Structured { cwd, load } => {
                let client = acp::launch(self.id(), cwd).await?;
                let (session, updates) = match load {
                    Some(id) => client.load_session(id).await?,
                    None => client.new_session().await?,
                };
                if let Some(id) = load {
                    ensure!(session.id() == id, "loaded session identity mismatch");
                }
                (
                    SessionKey::new(self.id(), transport, session.id())?,
                    Backend::Structured(Box::new(session), Some(updates)),
                )
            }
            Target::Terminal(cwd) => {
                let cwd = cwd.to_owned();
                let terminal =
                    tokio::task::spawn_blocking(move || AgentTerminal::launch(self.id(), &cwd))
                        .await??;
                // Never mistake an OS PID for a persistent conversation ID.
                let key = SessionKey::new(self.id(), transport, &uuid::Uuid::new_v4().to_string())?;
                (key, Backend::Terminal(Box::new(terminal)))
            }
        };
        Ok(Session { key, backend })
    }
}

pub enum Target<'a> {
    Existing(&'a str),
    Structured {
        cwd: &'a Path,
        load: Option<&'a str>,
    },
    Terminal(&'a Path),
}

fn validate_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty() && id.trim() == id && !id.chars().any(char::is_control),
        "invalid session identifier"
    );
    Ok(())
}

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct SessionKey {
    profile: &'static str,
    transport: Transport,
    id: String,
}

impl SessionKey {
    fn new(profile: &'static str, transport: Transport, id: &str) -> Result<Self> {
        validate_id(id)?;
        Ok(Self {
            profile,
            transport,
            id: id.to_owned(),
        })
    }

    /// The current desktop wire format names native sessions only. Split
    /// once so an opaque session ID can itself contain a colon.
    pub fn from_board(key: &str) -> Result<Self> {
        let (name, id) = key.split_once(':').context("missing session family")?;
        let profile = Profile::resolve(name)?;
        ensure!(
            profile.id() == name,
            "desktop sessions require the canonical family"
        );
        profile.existing_key(id)
    }

    pub fn profile(&self) -> &'static str {
        self.profile
    }
    pub fn transport(&self) -> Transport {
        self.transport
    }
    pub fn id(&self) -> &str {
        &self.id
    }
}

pub struct StructuredListing {
    pub sessions: Vec<StructuredEntry>,
    pub truncated: bool,
    pub can_load: bool,
}

/// The directory and title are agent-provided metadata. Never launch directly
/// from these values. An operator must independently choose the working directory.
pub struct StructuredEntry {
    key: SessionKey,
    cwd: PathBuf,
    pub title: Option<String>,
    pub updated_at: Option<String>,
    can_load: bool,
}

impl StructuredEntry {
    pub fn key(&self) -> &SessionKey {
        &self.key
    }

    pub fn reported_directory(&self) -> &Path {
        &self.cwd
    }

    /// An explicit load uses the original transport, profile and unmodified ID.
    pub async fn load_in(&self, trusted: &Path) -> Result<Session> {
        ensure!(self.can_load, "agent did not advertise session/load");
        ensure!(
            trusted == self.cwd,
            "selected directory differs from listed session"
        );
        Profile::resolve(self.key.profile())?
            .open(Target::Structured {
                cwd: trusted,
                load: Some(self.key.id()),
            })
            .await
    }
}

enum Backend {
    Existing(Native, String),
    Structured(Box<acp::AcpSession>, Option<acp::SessionUpdates>),
    Terminal(Box<AgentTerminal>),
}

pub struct Session {
    key: SessionKey,
    backend: Backend,
}

/// All submissions are explicit, authorized host actions. No bridge grants.
pub enum Input<'a> {
    Queue(&'a str),
    Turn {
        text: &'a str,
        cancel: acp::CancellationToken,
        budget: Duration,
    },
    InteractiveTurn {
        text: &'a str,
        cancel: acp::CancellationToken,
        budget: Duration,
    },
    /// Literal keys, including a carriage return only when explicitly intended.
    Keys(&'a str),
}

#[derive(Debug)]
pub enum Outcome {
    Queued(Receipt),
    TurnEnded(acp::StopReason),
    KeysWritten,
}

impl Session {
    pub fn key(&self) -> &SessionKey {
        &self.key
    }

    pub async fn submit(&mut self, input: Input<'_>) -> Result<Outcome> {
        match (&mut self.backend, input) {
            (Backend::Existing(native, bin), Input::Queue(text)) => {
                ensure!(
                    !text.trim().is_empty() && !text.contains('\0'),
                    "invalid native message"
                );
                Ok(Outcome::Queued(
                    native.send(bin, self.key.id(), text).await?,
                ))
            }
            (
                Backend::Structured(session, _),
                Input::Turn {
                    text,
                    cancel,
                    budget,
                },
            ) => Ok(Outcome::TurnEnded(
                session.prompt(text, cancel, budget).await?,
            )),
            (
                Backend::Structured(session, _),
                Input::InteractiveTurn {
                    text,
                    cancel,
                    budget,
                },
            ) => Ok(Outcome::TurnEnded(
                session.prompt_interactive(text, cancel, budget).await?,
            )),
            (Backend::Terminal(terminal), Input::Keys(keys)) => {
                ensure!(!keys.is_empty(), "empty terminal input");
                ensure!(
                    !matches!(terminal.observe()?, Observation::Exited(_)),
                    "terminal has exited"
                );
                terminal.terminal().write_raw_async(keys).await?;
                Ok(Outcome::KeysWritten)
            }
            _ => bail!("input incompatible with selected session"),
        }
    }

    pub fn take_updates(&mut self) -> Result<acp::SessionUpdates> {
        match &mut self.backend {
            Backend::Structured(_, updates) => updates.take().context("updates already taken"),
            _ => bail!("session has no ACP updates"),
        }
    }

    pub fn permission_inbox(&self) -> Result<acp::PermissionInbox> {
        match &self.backend {
            Backend::Structured(session, _) => Ok(session.permission_inbox()?),
            _ => bail!("session has no ACP permissions"),
        }
    }

    fn terminal(&mut self) -> Result<&mut AgentTerminal> {
        match &mut self.backend {
            Backend::Terminal(terminal) => Ok(terminal),
            _ => bail!("session has no interactive terminal"),
        }
    }

    pub fn screen(&mut self) -> Result<String> {
        Ok(self.terminal()?.terminal().screen_text())
    }

    pub fn terminal_snapshot(&mut self) -> Result<ac_pty::TerminalSnapshot> {
        Ok(self.terminal()?.terminal().snapshot())
    }

    /// Byte cursor scoped to this live terminal. An evicted cursor reports a gap.
    pub fn output_since(&mut self, cursor: u64) -> Result<ac_pty::OutputWindow> {
        Ok(self.terminal()?.terminal().output_since(cursor))
    }

    pub fn terminal_exit(&mut self) -> Result<Option<u32>> {
        Ok(self
            .terminal()?
            .terminal()
            .try_wait()?
            .map(|status| status.exit_code()))
    }

    pub fn observe(&mut self) -> Result<Observation> {
        Ok(self.terminal()?.observe()?)
    }

    pub fn resize(&mut self, rows: u16, columns: u16) -> Result<()> {
        ensure!(rows > 0 && columns > 0, "empty terminal dimensions");
        Ok(self.terminal()?.terminal().resize(rows, columns)?)
    }

    pub async fn close(self) -> Result<()> {
        match self.backend {
            // Native conversations belong to the other runtime.
            Backend::Existing(..) => Ok(()),
            Backend::Structured(session, _) => Ok(session.close().await?),
            Backend::Terminal(mut terminal) => {
                tokio::task::spawn_blocking(move || {
                    terminal.terminal().kill()?;
                    terminal
                        .terminal()
                        .wait_exit(Duration::from_secs(3))
                        .context("terminal exit unconfirmed")?;
                    Ok(())
                })
                .await?
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_surface_maps_to_a_real_handler_and_an_unambiguous_canonical_key() {
        let cwd = std::env::current_dir().unwrap();
        let mut actual = Vec::new();
        for p in Profile::all() {
            let s = p.surfaces();
            for alias in &p.0.aliases {
                let q = Profile::resolve(alias).unwrap();
                assert_eq!(p.id(), q.id());
                assert_eq!(s, q.surfaces());
            }
            assert_eq!(
                p.route(&Target::Existing("id")).ok(),
                s.native.map(Native::transport)
            );
            assert_eq!(
                p.route(&Target::Terminal(&cwd)).ok(),
                s.terminal.map(|_| Transport::Pty)
            );
            assert_eq!(
                p.route(&Target::Structured {
                    cwd: &cwd,
                    load: Some("id")
                })
                .ok(),
                s.structured.map(|_| Transport::Acp)
            );
            if let Some(native) = s.native {
                actual.push(native);
                let key = p.existing_key("same:id").unwrap();
                assert_eq!(
                    key,
                    SessionKey::from_board(&format!("{}:same:id", p.id())).unwrap()
                );
            }
        }
        assert_eq!(actual, [Native::Codex, Native::Hermes]);
        assert!(Profile::resolve("unknown").is_err());
        assert!(SessionKey::from_board("codex-cli:t1").is_err());
        assert_ne!(
            SessionKey::from_board("codex:t1").unwrap(),
            SessionKey::from_board("hermes:t1").unwrap()
        );
    }

    #[test]
    fn rejects_invalid_ids_and_never_substitutes_stream_json_or_terminal() {
        let cwd = std::env::current_dir().unwrap();
        let profile = Profile::resolve("claude").unwrap();
        assert_eq!(profile.0.primary_transport, Transport::StreamJson);
        assert!(profile.route(&Target::Existing("id")).is_err());
        let unsupported = Profile::resolve("cursor").unwrap();
        assert!(
            unsupported
                .route(&Target::Structured {
                    cwd: &cwd,
                    load: None
                })
                .is_err()
        );
        for bad in ["", " ", "t1\n", "\0", " t2"] {
            assert!(SessionKey::from_board(&format!("hermes:{bad}")).is_err());
            assert!(
                profile
                    .route(&Target::Structured {
                        cwd: &cwd,
                        load: Some(bad)
                    })
                    .is_err()
            );
        }
        assert!(profile.route(&Target::Terminal(Path::new("."))).is_err());
    }
}
