// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Nathan Brake
// Adapted from Agent of Empires cabc21ce9c28, src/tmux/detect/.
// AC uses the screen-only subset for built-in terminal rules.
// See third-party/agent-of-empires/LICENSE and THIRD_PARTY.md.

//! Manifest schema, compilation, and evaluation.

use serde::Deserialize;

use super::Status;
use super::region::{Marker, Region, Screen};

#[derive(Debug, Clone, Deserialize)]
struct RawRule {
    /// Empty for a shared template, which is named by its table key.
    #[serde(default)]
    id: String,
    /// A `shared.toml` template: scalars here win, lists concatenate.
    #[serde(default)]
    extends: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    priority: i32,
    #[serde(default)]
    region: Option<String>,
    /// Whether the rule targets visible session chrome or a weaker text signal.
    #[serde(default)]
    visible: bool,
    #[serde(flatten)]
    matcher: RawMatcher,
}

/// Match forms; all that are set must hold.
#[derive(Debug, Default, Clone, Deserialize)]
struct RawMatcher {
    /// Case-insensitive substrings, all of which must appear.
    #[serde(default)]
    contains: Vec<String>,
    /// Case-insensitive substrings, at least one of which must appear.
    #[serde(default)]
    contains_any: Vec<String>,
    /// Regexes over the region text, all of which must match.
    #[serde(default)]
    regex: Vec<String>,
    /// Per-line regexes; each must match some line.
    #[serde(default)]
    line_regex: Vec<String>,
    /// One line matching every `regex` and no `not_regex`.
    #[serde(default)]
    line: Option<RawLineClause>,
    /// At least one clause must match.
    #[serde(default)]
    any: Vec<RawMatcher>,
    /// Every clause must match.
    #[serde(default)]
    all: Vec<RawMatcher>,
    /// No clause may match.
    #[serde(default)]
    not: Vec<RawMatcher>,
    /// Evaluate this clause against a different region than the rule's own.
    #[serde(default)]
    region: Option<String>,
    /// The `line_regex` patterns must match at least this many distinct lines.
    #[serde(default)]
    min_lines: Option<usize>,
}

#[derive(Debug, Default, Clone, Deserialize)]
struct RawLineClause {
    #[serde(default)]
    regex: Vec<String>,
    #[serde(default)]
    not_regex: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawMarker {
    #[serde(default)]
    line_regex: Vec<String>,
    #[serde(default)]
    contains: Vec<String>,
    #[serde(default = "one")]
    occurrence: usize,
    #[serde(default)]
    max_depth: Option<usize>,
    #[serde(default = "one")]
    wrap: usize,
    #[serde(default)]
    strip_prefix: Option<String>,
    #[serde(default)]
    absent_is_whole: bool,
}

fn one() -> usize {
    1
}

#[derive(Debug, Deserialize)]
struct RawManifest {
    id: String,
    #[serde(default)]
    prompt_marker: Vec<String>,
    #[serde(default)]
    markers: std::collections::HashMap<String, RawMarker>,
    rules: Vec<RawRule>,
}

/// A compiled matcher: regexes compiled once, substrings pre-lowered.
struct MatchContext<'a> {
    screen: &'a Screen<'a>,
    markers: &'a std::collections::HashMap<String, Marker>,
}

struct Matcher {
    region: Option<Region>,
    min_lines: Option<usize>,
    contains: Vec<String>,
    contains_any: Vec<String>,
    regex: Vec<regex::Regex>,
    line_regex: Vec<regex::Regex>,
    line: Option<(Vec<regex::Regex>, Vec<regex::Regex>)>,
    any: Vec<Matcher>,
    all: Vec<Matcher>,
    not: Vec<Matcher>,
}

pub(super) struct Rule {
    pub(super) id: String,
    pub(super) state: Status,
    priority: i32,
    region: Region,
    pub(super) visible: bool,
    matcher: Matcher,
}

pub(super) struct Manifest {
    pub(super) id: String,
    prompt_marker: Vec<regex::Regex>,
    markers: std::collections::HashMap<String, Marker>,
    /// Sorted by descending priority, so evaluation stops at the first match.
    rules: Vec<Rule>,
}

fn parse_status(raw: &str) -> Option<Status> {
    Some(match raw {
        "idle" => Status::Idle,
        "running" => Status::Running,
        "waiting" => Status::Waiting,
        "error" => Status::Error,
        _ => return None,
    })
}

impl Matcher {
    fn compile(raw: &RawMatcher, rule_id: &str) -> anyhow::Result<Self> {
        let compile_all = |patterns: &[String]| -> anyhow::Result<Vec<regex::Regex>> {
            patterns
                .iter()
                .map(|p| {
                    regex::Regex::new(p)
                        .map_err(|e| anyhow::anyhow!("rule {rule_id}: invalid regex {p:?}: {e}"))
                })
                .collect()
        };
        Ok(Self {
            region: match &raw.region {
                Some(r) => Some(Region::parse(r).ok_or_else(|| {
                    anyhow::anyhow!("rule {rule_id}: unknown clause region {r:?}")
                })?),
                None => None,
            },
            min_lines: raw.min_lines,
            contains: raw.contains.iter().map(|c| c.to_lowercase()).collect(),
            contains_any: raw.contains_any.iter().map(|c| c.to_lowercase()).collect(),
            regex: compile_all(&raw.regex)?,
            line_regex: compile_all(&raw.line_regex)?,
            line: match &raw.line {
                Some(clause) => {
                    Some((compile_all(&clause.regex)?, compile_all(&clause.not_regex)?))
                }
                None => None,
            },
            any: raw
                .any
                .iter()
                .map(|m| Matcher::compile(m, rule_id))
                .collect::<anyhow::Result<_>>()?,
            all: raw
                .all
                .iter()
                .map(|m| Matcher::compile(m, rule_id))
                .collect::<anyhow::Result<_>>()?,
            not: raw
                .not
                .iter()
                .map(|m| Matcher::compile(m, rule_id))
                .collect::<anyhow::Result<_>>()?,
        })
    }

    fn matches(&self, text: &str, lower: &str, ctx: &MatchContext) -> bool {
        match &self.region {
            Some(region) => {
                let sliced = ctx.screen.region_text(region, ctx.markers);
                let lowered = sliced.to_lowercase();
                self.matches_in(&sliced, &lowered, ctx)
            }
            None => self.matches_in(text, lower, ctx),
        }
    }

    fn matches_in(&self, text: &str, lower: &str, ctx: &MatchContext) -> bool {
        self.contains.iter().all(|c| lower.contains(c.as_str()))
            && (self.contains_any.is_empty()
                || self.contains_any.iter().any(|c| lower.contains(c.as_str())))
            && self.regex.iter().all(|r| r.is_match(text))
            && self.line_regex.iter().all(|r| {
                let hits = text.lines().filter(|line| r.is_match(line)).count();
                hits >= self.min_lines.unwrap_or(1)
            })
            && self.line.as_ref().is_none_or(|(want, reject)| {
                text.lines().any(|line| {
                    want.iter().all(|r| r.is_match(line))
                        && !reject.iter().any(|r| r.is_match(line))
                })
            })
            && (self.any.is_empty() || self.any.iter().any(|m| m.matches(text, lower, ctx)))
            && self.all.iter().all(|m| m.matches(text, lower, ctx))
            && !self.not.iter().any(|m| m.matches(text, lower, ctx))
    }
}

impl Rule {
    fn compile(raw: RawRule) -> anyhow::Result<Self> {
        let region_name = raw.region.clone().ok_or_else(|| {
            anyhow::anyhow!("rule {}: no region, and no template gave one", raw.id)
        })?;
        let region = Region::parse(&region_name)
            .ok_or_else(|| anyhow::anyhow!("rule {}: unknown region {:?}", raw.id, region_name))?;
        let state = raw
            .state
            .as_deref()
            .and_then(parse_status)
            .ok_or_else(|| anyhow::anyhow!("rule {}: missing or invalid state", raw.id))?;
        let matcher = Matcher::compile(&raw.matcher, &raw.id)?;
        Ok(Self {
            id: raw.id,
            state,
            priority: raw.priority,
            region,
            visible: raw.visible,
            matcher,
        })
    }

    fn matches(
        &self,
        screen: &Screen,
        markers: &std::collections::HashMap<String, Marker>,
    ) -> bool {
        let ctx = MatchContext { screen, markers };
        let text = screen.region_text(&self.region, markers);
        if text.is_empty() {
            return false;
        }
        let lower = text.to_lowercase();
        self.matcher.matches(&text, &lower, &ctx)
    }
}

const SHARED_TEMPLATES: &str = include_str!("manifests/shared.toml");

#[derive(Debug, Deserialize)]
struct RawTemplates {
    templates: std::collections::HashMap<String, RawRule>,
}

impl RawRule {
    /// Fold a template in: scalars set here win, lists concatenate.
    fn inherit(&mut self, base: &RawRule) {
        self.state = self.state.take().or_else(|| base.state.clone());
        self.region = self.region.take().or_else(|| base.region.clone());
        self.visible |= base.visible;
        self.matcher.inherit(&base.matcher);
    }
}

impl RawMatcher {
    fn inherit(&mut self, base: &RawMatcher) {
        self.contains.extend(base.contains.iter().cloned());
        self.contains_any.extend(base.contains_any.iter().cloned());
        self.regex.extend(base.regex.iter().cloned());
        self.line_regex.extend(base.line_regex.iter().cloned());
        self.not.extend(base.not.iter().cloned());
        self.all.extend(base.all.iter().cloned());
        self.any.extend(base.any.iter().cloned());
        if self.line.is_none() {
            self.line = base.line.clone();
        }
        self.min_lines = self.min_lines.or(base.min_lines);
    }
}

impl Manifest {
    pub(super) fn parse(source: &str) -> anyhow::Result<Self> {
        let mut raw: RawManifest = toml::from_str(source)?;
        let templates: RawTemplates = toml::from_str(SHARED_TEMPLATES)?;
        for rule in &mut raw.rules {
            let Some(name) = rule.extends.clone() else {
                continue;
            };
            let base = templates.templates.get(&name).ok_or_else(|| {
                anyhow::anyhow!("rule {}: no shared template named {name:?}", rule.id)
            })?;
            rule.inherit(base);
        }
        let mut rules = raw
            .rules
            .into_iter()
            .map(Rule::compile)
            .collect::<anyhow::Result<Vec<_>>>()?;
        rules.sort_by_key(|rule| std::cmp::Reverse(rule.priority));
        let prompt_marker = raw
            .prompt_marker
            .iter()
            .map(|p| {
                regex::Regex::new(p)
                    .map_err(|e| anyhow::anyhow!("prompt_marker {p:?} is not a valid regex: {e}"))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let markers = raw
            .markers
            .into_iter()
            .map(|(name, m)| {
                Ok((
                    name.clone(),
                    Marker {
                        line_regex: m
                            .line_regex
                            .iter()
                            .map(|p| {
                                regex::Regex::new(p).map_err(|e| {
                                    anyhow::anyhow!("marker {name}: invalid regex {p:?}: {e}")
                                })
                            })
                            .collect::<anyhow::Result<Vec<_>>>()?,
                        contains: m.contains.iter().map(|c| c.to_lowercase()).collect(),
                        occurrence: m.occurrence.max(1),
                        max_depth: m.max_depth,
                        wrap: m.wrap.max(1),
                        strip_prefix: m.strip_prefix,
                        absent_is_whole: m.absent_is_whole,
                    },
                ))
            })
            .collect::<anyhow::Result<std::collections::HashMap<_, _>>>()?;
        Ok(Self {
            id: raw.id,
            prompt_marker,
            markers,
            rules,
        })
    }

    /// The first matching rule wins after stable descending-priority sorting.
    pub(super) fn evaluate(&self, text: &str) -> Option<&Rule> {
        let screen = Screen::new(text, &self.prompt_marker);
        self.rules
            .iter()
            .find(|rule| rule.matches(&screen, &self.markers))
    }
}
