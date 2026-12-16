// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/tmux/detect/.
// AC uses the screen-only subset for built-in terminal rules.
// See third-party/agent-of-empires/LICENSE and THIRD_PARTY.md.

//! Named slices of a pane capture that manifest rules match against, so a
//! shape cannot drift onto unrelated text.

use std::sync::OnceLock;

pub(super) struct Screen<'a> {
    recent: Vec<&'a str>,
    blank_before: Vec<bool>,
    prompt_marker: &'a [regex::Regex],
    from_marker: OnceLock<String>,
    unstacked: OnceLock<String>,
    joined: OnceLock<String>,
    collapsed: OnceLock<String>,
}

const RECENT_LINES: usize = 30;

/// A landmark line (a turn divider, an input box rule, a banner) that regions
/// like `after(<name>)` resolve through.
pub(super) struct Marker {
    pub(super) line_regex: Vec<regex::Regex>,
    pub(super) contains: Vec<String>,
    /// Which candidate, counting from the bottom.
    pub(super) occurrence: usize,
    /// Deeper candidates belong to earlier transcript content.
    pub(super) max_depth: Option<usize>,
    /// Join up to this many lines, for a banner a narrow pane wraps.
    pub(super) wrap: usize,
    /// Stripped from each line's front before matching.
    pub(super) strip_prefix: Option<String>,
    /// `after(<marker>)` with the marker absent: empty for a meaningful landmark,
    /// the whole window for one that only bounds a region.
    pub(super) absent_is_whole: bool,
}

impl Marker {
    /// Index of the marker line, or `None`. A wrapped marker resolves to the line
    /// where the phrase completes, growing forward from each candidate start.
    fn resolve(&self, lines: &[&str]) -> Option<usize> {
        let body = |line: &str| -> String {
            let trimmed = line.trim_start();
            match &self.strip_prefix {
                Some(p) => trimmed
                    .strip_prefix(p.as_str())
                    .unwrap_or(trimmed)
                    .trim_start(),
                None => trimmed,
            }
            .to_string()
        };
        let hit = |joined: &str| {
            let collapsed = collapse_ascii_whitespace(joined);
            let lower = collapsed.to_lowercase();
            (self.line_regex.is_empty() || self.line_regex.iter().any(|r| r.is_match(&collapsed)))
                && self.contains.iter().all(|c| lower.contains(c.as_str()))
        };
        let mut seen = 0;
        for start in (0..lines.len()).rev() {
            let last = (start + self.wrap).min(lines.len());
            let mut joined = String::new();
            for (end, line) in lines.iter().enumerate().take(last).skip(start) {
                if !joined.is_empty() {
                    joined.push(' ');
                }
                joined.push_str(&body(line));
                if !hit(&joined) {
                    continue;
                }
                seen += 1;
                if seen < self.occurrence {
                    break;
                }
                let depth = lines.len() - end;
                return match self.max_depth {
                    Some(max) if depth > max => None,
                    _ => Some(end),
                };
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Region {
    WholeRecent,
    /// Recent lines with whitespace runs collapsed, so a wrapped hint reads whole.
    CollapsedRecent,
    BottomLines(usize),
    AboveMarker(String, usize),
    FromPromptMarker,
    UnstackedRecent,
    /// Below a named marker (exclusive), optionally its last `n` lines; empty when
    /// the marker is absent.
    AfterMarker(String, Option<usize>),
}

impl Region {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        if let Some(rest) = raw.strip_prefix("after(").and_then(|r| r.strip_suffix(')')) {
            let (name, limit) = match rest.split_once(',') {
                Some((name, n)) => (name, Some(n.trim().parse().ok()?)),
                None => (rest, None),
            };
            return Some(Region::AfterMarker(name.trim().to_string(), limit));
        }
        if let Some(rest) = raw.strip_prefix("above(").and_then(|r| r.strip_suffix(')')) {
            let (name, n) = rest.split_once(',')?;
            return Some(Region::AboveMarker(
                name.trim().to_string(),
                n.trim().parse().ok()?,
            ));
        }
        if let Some(n) = raw
            .strip_prefix("bottom_non_empty_lines(")
            .and_then(|r| r.strip_suffix(')'))
        {
            // A zero-line region cannot match.
            return n
                .trim()
                .parse()
                .ok()
                .filter(|n| *n > 0)
                .map(Region::BottomLines);
        }
        Some(match raw {
            "whole_recent" => Region::WholeRecent,
            "collapsed_recent" => Region::CollapsedRecent,
            "from_prompt_marker" => Region::FromPromptMarker,
            "unstacked_recent" => Region::UnstackedRecent,
            _ => return None,
        })
    }
}

impl<'a> Screen<'a> {
    pub(super) fn new(capture: &'a str, prompt_marker: &'a [regex::Regex]) -> Self {
        let mut non_empty = Vec::new();
        let mut blank_before = Vec::new();
        let mut after_blank = false;
        for line in capture.lines() {
            if line.trim().is_empty() {
                after_blank = true;
                continue;
            }
            non_empty.push(line);
            blank_before.push(std::mem::take(&mut after_blank));
        }
        let start = non_empty.len().saturating_sub(RECENT_LINES);
        non_empty.drain(..start);
        blank_before.drain(..start);
        Self {
            recent: non_empty,
            blank_before,
            prompt_marker,
            from_marker: OnceLock::new(),
            unstacked: OnceLock::new(),
            joined: OnceLock::new(),
            collapsed: OnceLock::new(),
        }
    }

    /// `""` when the pane has no such slice; an empty region matches nothing.
    pub(super) fn region_text(
        &self,
        region: &Region,
        markers: &std::collections::HashMap<String, Marker>,
    ) -> std::borrow::Cow<'_, str> {
        std::borrow::Cow::Borrowed(match region {
            Region::WholeRecent => self.joined(),
            Region::CollapsedRecent => self
                .collapsed
                .get_or_init(|| collapse_ascii_whitespace(self.joined())),
            Region::BottomLines(n) => {
                let start = self.recent.len().saturating_sub(*n);
                if start == 0 {
                    return std::borrow::Cow::Borrowed(self.joined());
                }
                let skipped: usize = self.recent[..start].iter().map(|l| l.len() + 1).sum();
                &self.joined()[skipped..]
            }
            Region::UnstackedRecent => self
                .unstacked
                .get_or_init(|| unstack(&self.recent, &self.blank_before)),
            Region::FromPromptMarker => {
                self.from_marker
                    .get_or_init(|| match self.marker_index(self.prompt_marker) {
                        Some(idx) => self.recent[idx..].join("\n"),
                        None => self.joined().to_string(),
                    })
            }
            Region::AboveMarker(name, n) => {
                let marker = markers.get(name);
                return std::borrow::Cow::Owned(
                    match marker.and_then(|m| m.resolve(&self.recent)) {
                        Some(idx) => self.recent[idx.saturating_sub(*n)..idx].join("\n"),
                        None => {
                            let window = marker.and_then(|m| m.max_depth).unwrap_or(*n);
                            self.recent[self.recent.len().saturating_sub(window)..].join("\n")
                        }
                    },
                );
            }
            Region::AfterMarker(name, limit) => {
                return std::borrow::Cow::Owned(match markers.get(name) {
                    Some(marker) => match marker.resolve(&self.recent) {
                        Some(idx) => {
                            let after = &self.recent[idx + 1..];
                            let start = limit.map_or(0, |n| after.len().saturating_sub(n));
                            after[start..].join("\n")
                        }
                        None if marker.absent_is_whole => {
                            let start = limit.map_or(0, |n| self.recent.len().saturating_sub(n));
                            self.recent[start..].join("\n")
                        }
                        None => String::new(),
                    },
                    None => String::new(),
                });
            }
        })
    }

    fn marker_index(&self, prompt_marker: &[regex::Regex]) -> Option<usize> {
        self.recent
            .iter()
            .rposition(|line| prompt_marker.iter().any(|re| re.is_match(line)))
    }

    fn joined(&self) -> &str {
        self.joined.get_or_init(|| self.recent.join("\n"))
    }
}

/// Glue runs of single-character lines (a narrow Textual pane stacking a word);
/// wider lines and blank rows end a run.
fn unstack(lines: &[&str], blank_before: &[bool]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut run = String::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let stacked = trimmed.chars().count() == 1;
        if (!stacked || blank_before[i]) && !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
        if stacked {
            run.push_str(trimmed);
        } else {
            out.push((*line).to_string());
        }
    }
    if !run.is_empty() {
        out.push(run);
    }
    out.join("\n")
}

pub(super) fn collapse_ascii_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for c in text.chars() {
        if c.is_ascii_whitespace() {
            in_ws = true;
            continue;
        }
        if in_ws && !out.is_empty() {
            out.push(' ');
        }
        in_ws = false;
        out.push(c);
    }
    out
}
