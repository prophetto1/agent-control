// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/tmux/detect/.
// AC uses the screen-only subset for built-in terminal rules.
// See third-party/agent-of-empires/LICENSE and THIRD_PARTY.md.

//! Visible-screen signals only. Missing evidence never means idle.

mod manifest;
mod region;

use include_dir::{Dir, include_dir};
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use anyhow::{Context, Result, ensure};
use manifest::Manifest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Waiting,
    Idle,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenHint {
    pub status: Status,
    pub rule: &'static str,
    /// True when a rule targets live UI elements. False for a weaker text
    /// match. Neither kind proves agent availability or message receipt.
    pub visible: bool,
}

pub(super) struct Detector(Manifest);

impl Detector {
    pub(super) fn for_agent(id: &str) -> Result<&'static Self> {
        static FILES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/detect/manifests");
        // A broken rule file affects only the harness that declared it.
        type Slots = HashMap<&'static str, OnceLock<Result<Detector>>>;
        static SLOTS: LazyLock<Slots> = LazyLock::new(|| {
            FILES
                .files()
                .filter_map(|file| file.path().file_name()?.to_str()?.strip_suffix(".toml"))
                .filter(|name| *name != "shared")
                .map(|name| (name, OnceLock::new()))
                .collect()
        });
        let slot = SLOTS
            .get(id)
            .with_context(|| format!("no embedded terminal rules for {id}"))?;
        let loaded = slot.get_or_init(|| {
            let text = FILES
                .get_file(format!("{id}.toml"))
                .and_then(|f| f.contents_utf8())
                .context("missing embedded terminal rules")?;
            Manifest::parse(text).map(Detector)
        });
        let detector = loaded
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e:#}"))
            .context("invalid embedded terminal rules")?;
        ensure!(
            detector.0.id == id,
            "terminal rules have the wrong agent ID"
        );
        Ok(detector)
    }

    pub(super) fn read(&'static self, capture: &str) -> Option<ScreenHint> {
        let rule = self.0.evaluate(capture)?;
        Some(ScreenHint {
            status: rule.state,
            rule: rule.id.as_str(),
            visible: rule.visible,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additional_harnesses_use_their_own_embedded_regions() {
        for (id, text, expected) in [
            (
                "claude",
                "Would you like to proceed?\n❯ 1. Yes",
                Status::Waiting,
            ),
            ("opencode", "Allow once    Allow always", Status::Waiting),
            ("copilot", "Thinking", Status::Running),
            ("gemini", "esc to interrupt", Status::Running),
            ("qwen", "› 1. Allow", Status::Waiting),
            ("droid", "Executing", Status::Running),
            ("antigravity", "Not signed in", Status::Waiting),
            (
                "pi",
                "Ctrl+C to interrupt\n────\ntext\n────",
                Status::Running,
            ),
            ("vibe", "↑↓ navigate", Status::Waiting),
            ("cursor", "→ Add a follow-up", Status::Idle),
        ] {
            let d = Detector::for_agent(id).unwrap();
            assert_eq!(d.read(text).map(|s| s.status), Some(expected), "{id}");
        }
    }

    #[test]
    fn hermes_live_prompt_outweighs_old_activity_and_interrupt_beats_prompt() {
        let d = Detector::for_agent("hermes").unwrap();
        for (screen, status, rule) in [
            ("◜ pondering...", Status::Running, "spinner"),
            (
                "┊ some response\n❯ Ctrl+C to interrupt…",
                Status::Running,
                "interrupt_hint",
            ),
            (
                "pondering the question\ntask complete\n❯",
                Status::Idle,
                "ready_prompt",
            ),
            ("some output\n⚡", Status::Idle, "ready_prompt"),
            (
                "Dangerous command (y/n)",
                Status::Waiting,
                "dangerous_command_prompt",
            ),
        ] {
            assert_eq!(
                d.read(screen),
                Some(ScreenHint {
                    status,
                    rule,
                    visible: true
                })
            );
        }
        assert!(!d.read("analyzing the codebase").unwrap().visible);
    }

    #[test]
    fn codex_handles_dialogs_and_stale_activity_above_the_last_turn() {
        let d = Detector::for_agent("codex").unwrap();
        for (screen, status, rule) in [
            (
                "• Working (esc to interrupt)",
                Status::Running,
                "activity_with_interrupt",
            ),
            ("1. Yes, allow once", Status::Waiting, "approval_choice"),
            (
                "Question 1 unanswered\n› 1. Blue\nEnter to submit answer",
                Status::Waiting,
                "plan_radio_prompt",
            ),
            (
                "• Working (esc to interrupt)\n──── Worked for 10s\n› Summarize commits",
                Status::Idle,
                "completed_turn_prompt",
            ),
            (
                "› 1. Blue\n• Esc to interrupt",
                Status::Running,
                "interrupt_hint",
            ),
        ] {
            let hint = d
                .read(screen)
                .unwrap_or_else(|| panic!("no hint for {screen}"));
            assert_eq!((hint.status, hint.rule), (status, rule), "{screen}");
        }
    }

    #[test]
    fn unmatched_or_old_output_supplies_no_state_or_receipt() {
        let old = format!("(y/n)\n{}", "output\n".repeat(30));
        for id in ["hermes", "codex"] {
            let d = Detector::for_agent(id).unwrap();
            for screen in ["", "file written", "[ams:some-id] message fetched", &old] {
                assert_eq!(d.read(screen), None);
            }
        }
        assert!(Detector::for_agent("unknown").is_err());
    }

    #[test]
    fn rejects_unsupported_region_or_broken_rule() {
        for region in ["osc_title", "hook", "bottom_non_empty_lines(0)"] {
            let source = format!(
                r#"id = "test"
[[rules]]
id = "example"
state = "idle"
region = "{region}"
"#
            );
            assert!(Manifest::parse(&source).is_err());
        }
        assert!(
            Manifest::parse(
                r#"id = "test"
[[rules]]
id = "example"
state = "running"
region = "whole_recent"
regex = ["("]
"#
            )
            .is_err()
        );
    }
}
