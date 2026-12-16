//! Agent Control v2 core: declarative agent manifests and a registry.
//!
//! Design follows the boundary adopted from agent-of-empires ADR 0008
//! ("agent integrations are plugins; core keeps only a pane fallback"): an
//! agent is *declared* in a manifest — launch commands per transport,
//! aliases, resume args, readiness patterns — instead of being coded into the
//! core with per-agent branches. Core owns only the generic contracts.

use std::collections::{BTreeMap, HashMap};

use include_dir::{Dir, include_dir};
use serde::{Deserialize, Serialize};

/// How AC speaks to a harness. A harness may offer more than one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Interactive CLI under a pseudo-terminal (portable-pty / ConPTY).
    Pty,
    /// Agent Client Protocol over stdio.
    Acp,
    /// Codex app-server JSON-RPC over stdio.
    AppServer,
    /// Harness-owned local gateway (Hermes gateway WebSocket, OpenClaw gateway).
    Gateway,
    /// Streaming JSON CLI (Claude Code `--input-format/--output-format stream-json`).
    StreamJson,
}

impl Transport {
    pub fn as_str(&self) -> &'static str {
        match self {
            Transport::Pty => "pty",
            Transport::Acp => "acp",
            Transport::AppServer => "app_server",
            Transport::Gateway => "gateway",
            Transport::StreamJson => "stream_json",
        }
    }
}

/// A launch command for one transport. Values are literal; no shell expansion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchSpec {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// Optional metadata for an explicitly selected terminal. None of this
/// data is a grant to automate input, attach, or dispatch work.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalProfile {
    /// Embedded screen rule set. Omit for terminals without reliable signals.
    pub screen_rules: Option<String>,
    /// An explicit opt-in to a --version probe with this expected banner.
    pub version_pattern: Option<String>,
    /// Optional path beneath a Windows PATH entry for a packaged native binary.
    pub windows_exe_fallback: Option<String>,
}

/// One agent's declaration. One manifest file per agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentManifest {
    /// Stable slug (`hermes`, `codex`, `claude-code`).
    pub id: String,
    pub display_name: String,
    /// Family recorded on sessions and receipts (kept separate from id so a
    /// manifest can be renamed without touching history).
    pub family: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Transport AC prefers when a session is created by AC itself.
    pub primary_transport: Transport,
    /// Launch specs for every transport this agent supports. Must contain the
    /// primary transport.
    #[serde(default)]
    pub transports: BTreeMap<Transport, LaunchSpec>,
    #[serde(default)]
    pub terminal: TerminalProfile,
    /// Args appended to the primary launch when resuming an existing session.
    /// `{session_id}` is replaced by the session id.
    #[serde(default)]
    pub resume_args: Vec<String>,
    /// Substrings (on rendered screen text) that indicate the agent is ready
    /// for input or waiting for the human.
    #[serde(default)]
    pub ready_patterns: Vec<String>,
    #[serde(default)]
    pub blocked_patterns: Vec<String>,
    /// Optional regex (as text) capturing the harness's session id from output.
    #[serde(default)]
    pub session_id_pattern: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("manifest parse error: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("agent {agent}: {message}")]
    Invalid { agent: String, message: String },
}

impl AgentManifest {
    /// Structural checks that do not depend on other manifests.
    pub fn validate(&self) -> Result<(), ManifestError> {
        let bad = |message: &str| ManifestError::Invalid {
            agent: if self.id.is_empty() {
                "<empty>".into()
            } else {
                self.id.clone()
            },
            message: message.to_string(),
        };
        if self.id.is_empty() || !is_slug(&self.id) {
            return Err(bad("id must be a non-empty lowercase slug (a-z, 0-9, -)"));
        }
        if self.display_name.trim().is_empty() {
            return Err(bad("display_name must not be empty"));
        }
        if self.family.trim().is_empty() {
            return Err(bad("family must not be empty"));
        }
        for alias in &self.aliases {
            if !is_slug(alias) {
                return Err(bad(&format!("alias '{alias}' is not a lowercase slug")));
            }
        }
        if !self.transports.contains_key(&self.primary_transport) {
            return Err(bad(&format!(
                "primary transport '{}' has no launch spec under [transports]",
                self.primary_transport.as_str()
            )));
        }
        for (transport, spec) in &self.transports {
            if spec.command.trim().is_empty() {
                return Err(bad(&format!(
                    "transport '{}' has an empty command",
                    transport.as_str()
                )));
            }
        }
        if self.terminal != TerminalProfile::default() && self.launch(Transport::Pty).is_none() {
            return Err(bad("terminal metadata requires a PTY transport"));
        }
        if self
            .terminal
            .screen_rules
            .as_ref()
            .is_some_and(|id| !is_slug(id))
        {
            return Err(bad("screen_rules must name a built-in rule set"));
        }
        if self
            .terminal
            .version_pattern
            .as_ref()
            .is_some_and(|pattern| pattern.trim().is_empty())
        {
            return Err(bad("empty terminal version pattern"));
        }
        if let Some(path) = &self.terminal.windows_exe_fallback
            && (!path.ends_with(".exe")
                || path.contains([':', '\\'])
                || path.split('/').any(|part| matches!(part, "" | "." | "..")))
        {
            return Err(bad("expected a relative Windows executable path"));
        }
        for pattern in self
            .ready_patterns
            .iter()
            .chain(self.blocked_patterns.iter())
        {
            if pattern.is_empty() {
                return Err(bad("patterns must not be empty strings"));
            }
        }
        Ok(())
    }

    pub fn launch(&self, transport: Transport) -> Option<&LaunchSpec> {
        self.transports.get(&transport)
    }

    pub fn primary_launch(&self) -> &LaunchSpec {
        self.transports
            .get(&self.primary_transport)
            .expect("validated: primary transport has a launch spec")
    }

    /// Command and args for resuming a session, with `{session_id}` substituted.
    /// Returns `None` when the manifest declares no resume args.
    pub fn resume_args_for(&self, session_id: &str) -> Option<Vec<String>> {
        if self.resume_args.is_empty() {
            return None;
        }
        Some(
            self.resume_args
                .iter()
                .map(|arg| arg.replace("{session_id}", session_id))
                .collect(),
        )
    }
}

fn is_slug(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A validated set of agent manifests with alias resolution.
#[derive(Debug, Clone, Default)]
pub struct Registry {
    agents: Vec<AgentManifest>,
    lookup: HashMap<String, usize>,
}

impl Registry {
    pub fn new(manifests: Vec<AgentManifest>) -> Result<Self, ManifestError> {
        let mut registry = Registry {
            agents: Vec::with_capacity(manifests.len()),
            lookup: HashMap::new(),
        };
        for manifest in manifests {
            manifest.validate()?;
            let index = registry.agents.len();
            if registry.lookup.contains_key(&manifest.id) {
                return Err(ManifestError::Invalid {
                    agent: manifest.id.clone(),
                    message: "duplicate agent id".into(),
                });
            }
            registry.lookup.insert(manifest.id.clone(), index);
            for alias in &manifest.aliases {
                if registry.lookup.contains_key(alias) {
                    return Err(ManifestError::Invalid {
                        agent: manifest.id.clone(),
                        message: format!("alias '{alias}' collides with another id or alias"),
                    });
                }
                registry.lookup.insert(alias.clone(), index);
            }
            registry.agents.push(manifest);
        }
        Ok(registry)
    }

    /// The manifests bundled with AC v2. Each is compiled into the binary so
    /// a fresh install has its agent declarations without a config file.
    pub fn builtin() -> Self {
        static SOURCES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/agents");
        let mut manifests: Vec<_> = SOURCES
            .files()
            .filter(|file| file.path().extension().is_some_and(|ext| ext == "toml"))
            .map(|file| {
                let manifest = parse_manifest(file.contents_utf8().expect("UTF-8 agent manifest"))
                    .unwrap_or_else(|error| panic!("invalid built-in {:?}: {error}", file.path()));
                assert_eq!(
                    file.path().file_stem().and_then(|s| s.to_str()),
                    Some(manifest.id.as_str())
                );
                manifest
            })
            .collect();
        manifests.sort_by(|left, right| left.id.cmp(&right.id));
        Registry::new(manifests).expect("builtin manifests must be unique")
    }

    pub fn get(&self, id_or_alias: &str) -> Option<&AgentManifest> {
        self.lookup
            .get(id_or_alias)
            .map(|&index| &self.agents[index])
    }

    pub fn agents(&self) -> &[AgentManifest] {
        &self.agents
    }

    pub fn is_empty(&self) -> bool {
        self.agents.is_empty()
    }

    pub fn len(&self) -> usize {
        self.agents.len()
    }
}

/// Parse one manifest from TOML text.
pub fn parse_manifest(source: &str) -> Result<AgentManifest, ManifestError> {
    let manifest: AgentManifest = toml::from_str(source)?;
    manifest.validate()?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_loads_and_resolves_aliases() {
        let registry = Registry::builtin();
        let ids: Vec<&str> = registry.agents().iter().map(|a| a.id.as_str()).collect();
        for required in ["hermes", "codex", "claude-code", "grok-build"] {
            assert!(ids.contains(&required));
        }
        assert_eq!(
            registry.get("hermes-agent").map(|a| a.id.as_str()),
            Some("hermes")
        );
        assert_eq!(
            registry.get("claude").map(|a| a.id.as_str()),
            Some("claude-code")
        );
        assert!(registry.get("unknown").is_none());
    }

    #[test]
    fn new_terminal_profiles_can_omit_screen_rules_and_reject_path_traversal() {
        let mut profile = parse_manifest(
            r#"
id = "another-tool"
display_name = "Another tool"
family = "another-tool"
primary_transport = "pty"
[transports.pty]
command = "another-cli"
"#,
        )
        .unwrap();
        assert_eq!(profile.primary_launch().command, "another-cli");
        assert!(profile.terminal.screen_rules.is_none());
        profile.terminal.windows_exe_fallback = Some("../other.exe".into());
        assert!(profile.validate().is_err());
    }

    #[test]
    fn hermes_declares_gateway_and_acp_and_primary_is_gateway() {
        let registry = Registry::builtin();
        let hermes = registry.get("hermes").unwrap();
        assert_eq!(hermes.primary_transport, Transport::Gateway);
        assert_eq!(
            hermes.launch(Transport::Gateway).unwrap().args,
            ["gateway", "attach", "--json"]
        );
        assert_eq!(hermes.launch(Transport::Acp).unwrap().args, ["acp"]);
    }

    #[test]
    fn codex_primary_is_app_server() {
        let registry = Registry::builtin();
        let codex = registry.get("codex").unwrap();
        assert_eq!(codex.primary_transport, Transport::AppServer);
        assert_eq!(codex.primary_launch().args, ["app-server"]);
        assert!(codex.launch(Transport::Acp).is_some());
    }

    #[test]
    fn resume_args_substitute_session_id() {
        let registry = Registry::builtin();
        let codex = registry.get("codex").unwrap();
        assert_eq!(
            codex.resume_args_for("thread-123"),
            Some(vec!["resume".to_string(), "thread-123".to_string()])
        );
        let grok = registry.get("grok-build").unwrap();
        assert_eq!(grok.resume_args_for("x"), None);
    }

    #[test]
    fn missing_primary_transport_is_rejected() {
        let source = r#"
id = "broken"
display_name = "Broken"
family = "broken"
primary_transport = "acp"

[transports.pty]
command = "broken"
"#;
        let err = parse_manifest(source).unwrap_err().to_string();
        assert!(err.contains("primary transport 'acp'"), "{err}");
    }

    #[test]
    fn duplicate_alias_is_rejected() {
        let make = |id: &str, alias: &str| AgentManifest {
            id: id.into(),
            display_name: id.into(),
            family: id.into(),
            aliases: vec![alias.into()],
            primary_transport: Transport::Pty,
            terminal: TerminalProfile::default(),
            transports: BTreeMap::from([(
                Transport::Pty,
                LaunchSpec {
                    command: id.into(),
                    args: vec![],
                    env: BTreeMap::new(),
                },
            )]),
            resume_args: vec![],
            ready_patterns: vec![],
            blocked_patterns: vec![],
            session_id_pattern: None,
            notes: String::new(),
        };
        let err = Registry::new(vec![make("one", "shared"), make("two", "shared")])
            .unwrap_err()
            .to_string();
        assert!(err.contains("alias 'shared' collides"), "{err}");
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let source = r#"
id = "x"
display_name = "X"
family = "x"
primary_transport = "pty"
mystery_field = true

[transports.pty]
command = "x"
"#;
        assert!(parse_manifest(source).is_err());
    }
}
