//! How long a build like the one about to start takes, and what it costs, told before Start
//! (R2.14). The only source is this computer's own history: the rounds each project recorded in
//! its `rounds.json` ([`super::rounds`]). There are no built-in averages and no price tables, so
//! with no history there is no estimate, and the result says why.
//!
//! A build is the rounds of one project's first build summed ([`first_build`]): the time they
//! took, and the cost of the rounds whose builder reported one. A follow-up request's rounds are
//! left out, so asking for more afterwards doesn't make a new build look longer and dearer; rounds
//! saved before a round kept its request can't be told apart and count together, as the result
//! says. A round's time includes any wait for the person's answers or approvals: the records
//! don't tell it apart, and the result says that too ([`Estimate::limits`]). Only a build with at
//! least one round that ran to its check counts. The
//! estimate rests on the most specific history there is: builds of the same kind with the same
//! builder, else of the same kind with any builder, else any build at all; it says which.
//!
//! [`History::gather`] reads at most [`MAX_PROJECTS`] projects (the most recently updated first)
//! with `rounds.json`'s own size limit; a project whose record can't be read is skipped and
//! counted, never a reason to give no answer. [`History::estimate`] is pure over what was read.

use super::rounds::{self, RoundEnd, RoundRecord};
use super::{Manifest, TargetRef, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The most projects one estimate reads, the most recently updated first.
pub const MAX_PROJECTS: usize = 50;
/// From this many builds up, the range is the middle half (25th to 75th percentile) instead of
/// the lowest to the highest.
pub const QUARTILES_FROM: usize = 5;

/// What kind of thing is made, as Make offers it. A past project's kind is read from what it
/// recorded ([`MadeKind::of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MadeKind {
    /// A copy of a website.
    Website,
    /// A copy of an app on this computer.
    App,
    /// A game, built with a game engine.
    Game,
    /// Something new, with no original.
    Fresh,
    /// A project the person already has, edited in place.
    Own,
}

impl MadeKind {
    /// A project's kind from its manifest: a game when its stack is a game engine's, then the
    /// person's own project edited in place, then by what it recreates. A game built with a stack
    /// other than an engine's (a Python game) reads as what it recreates.
    pub fn of(m: &Manifest) -> MadeKind {
        if craft_anything_engines::game::Builder::from_stack(&m.stack).is_some() {
            return MadeKind::Game;
        }
        if m.app_in_root {
            return MadeKind::Own;
        }
        match m.target {
            TargetRef::Website { .. } => MadeKind::Website,
            TargetRef::Local { .. } => MadeKind::App,
            TargetRef::None => MadeKind::Fresh,
        }
    }
}

/// One project's build, summed over its rounds.
#[derive(Debug, Clone, PartialEq)]
pub struct PastBuild {
    pub kind: MadeKind,
    /// The AI that built it ([`PastBuild::builder_of`], else the project's choice); none when
    /// neither says, so it matches no builder.
    pub builder: Option<String>,
    /// Time from each round's start to its end, added up.
    pub time_ms: u64,
    /// What the rounds that reported a cost cost, added up; none when no round reported one.
    pub cost_usd: Option<f64>,
    /// The part of `cost_usd` charged to an API key; the rest is the coding agent's own estimate.
    pub billed_usd: f64,
    /// Its rounds were saved before a round kept its request ([`first_build`]), so they may
    /// include follow-up requests' rounds as well as the first build's.
    pub unsplit: bool,
}

/// The rounds of a project's first build: those of the request its first kept round worked on
/// (`request_started_ms`), so a follow-up request's rounds don't make a new build look longer and
/// dearer. Rounds saved before a round kept its request can't be told apart: all of those count,
/// up to the first round that names its request. With more than [`rounds::MAX_ROUNDS_KEPT`]
/// rounds the oldest are gone, and the first kept request stands in for the first build.
pub fn first_build(rounds: &[RoundRecord]) -> &[RoundRecord] {
    let first = rounds.first().map(|r| r.request_started_ms);
    let n = rounds.iter().take_while(|r| Some(r.request_started_ms) == first).count();
    &rounds[..n]
}

impl PastBuild {
    /// A project's first build ([`first_build`]), or none when none of its rounds ran to its
    /// check. `chosen` is the builder the project recorded (`craft.json`'s `builder`), used only
    /// when no round says.
    pub fn of(kind: MadeKind, chosen: Option<&str>, rounds: &[RoundRecord]) -> Option<PastBuild> {
        let rounds = first_build(rounds);
        if !rounds.iter().any(|r| r.ended == RoundEnd::Checked) {
            return None;
        }
        let unsplit = rounds.first().is_some_and(|r| r.request_started_ms.is_none());
        let time_ms = rounds.iter().map(|r| r.ended_ms.saturating_sub(r.started_ms)).fold(0_u64, u64::saturating_add);
        let costs: Vec<&RoundRecord> = rounds.iter().filter(|r| r.usage.cost_usd.is_some()).collect();
        let cost_usd = (!costs.is_empty()).then(|| costs.iter().filter_map(|r| r.usage.cost_usd).sum());
        let billed_usd = costs.iter().map(|r| r.usage.api_billed_usd).sum();
        let builder = PastBuild::builder_of(rounds).or_else(|| chosen.map(str::trim).filter(|b| !b.is_empty()).map(str::to_string));
        Some(PastBuild { kind, builder, time_ms, cost_usd, billed_usd, unsplit })
    }

    /// The builder that ran the most of `rounds` (rounds record it from now on); with a tie, the
    /// one that ran the latest of them. None when no round records one: a project built before
    /// rounds kept it.
    pub fn builder_of(rounds: &[RoundRecord]) -> Option<String> {
        let mut counts: Vec<(&str, usize, usize)> = Vec::new();
        for (at, name) in rounds.iter().enumerate().filter_map(|(at, r)| Some((at, r.builder.as_deref()?.trim()))) {
            if name.is_empty() {
                continue;
            }
            match counts.iter_mut().find(|(n, ..)| *n == name) {
                Some((_, count, last)) => {
                    *count += 1;
                    *last = at;
                }
                None => counts.push((name, 1, at)),
            }
        }
        counts.into_iter().max_by_key(|&(_, count, last)| (count, last)).map(|(name, ..)| name.to_string())
    }
}

/// Which past builds an estimate rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// Builds of the same kind, by the same builder.
    KindAndBuilder,
    /// Builds of the same kind, by any builder (none of them by this one, or no builder asked).
    Kind,
    /// Any build: none of this kind was finished here.
    Any,
}

/// What a past build's cost is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostKind {
    /// Charged to an API key.
    Billed,
    /// The coding agent's own estimate at API prices, not a bill (a subscription isn't charged it).
    Estimate,
    /// Some charged to an API key, the rest a coding agent's estimate.
    PartEstimate,
}

/// The shortest and longest a build like this took, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeSpan {
    pub low_ms: u64,
    pub high_ms: u64,
}

/// The least and most a build like this cost, in US dollars.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CostSpan {
    pub low_usd: f64,
    pub high_usd: f64,
}

/// An estimate that rests on past builds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Found {
    pub basis: Basis,
    /// How many builds it rests on.
    pub builds: usize,
    pub time: TimeSpan,
    /// How many of those builds reported a cost; the cost range rests on them alone.
    pub cost_builds: usize,
    /// None when none of them reported a cost.
    pub cost: Option<CostSpan>,
    /// What the cost is; none when there is no cost.
    pub cost_kind: Option<CostKind>,
    /// How many of the builds were recorded before a round kept its request, so their time and
    /// cost may include follow-up requests' rounds.
    #[serde(default)]
    pub unsplit_builds: usize,
}

/// What every estimate's time can't leave out, said in its result (`limits`).
pub const WAITING_LIMIT: &str = "A build's time runs from each round's start to its end, so it includes any time the build waited for the person's answers or approvals: the records don't tell waiting apart from work.";
/// Said when some builds may include follow-up requests ([`Found::unsplit_builds`]).
pub const UNSPLIT_LIMIT: &str =
    "Some of these builds were recorded before a round kept its request, so their time and cost may include follow-up requests' rounds as well as the first build's.";

/// Why there is no estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NoneReason {
    /// No project is known on this computer.
    NoProjects,
    /// Projects are known, but none has a round that ran to its check.
    NoFinishedBuilds,
}

/// The answer to "how long, and what does it cost?", with what it was read from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Estimate {
    /// None when there is no usable history (`none_reason` says why).
    pub found: Option<Found>,
    pub none_reason: Option<NoneReason>,
    /// Projects whose rounds were read.
    pub projects_read: usize,
    /// Projects whose `rounds.json` couldn't be read (damaged, too big, or from a newer Craft
    /// Anything), left out.
    pub skipped: usize,
    /// Projects past [`MAX_PROJECTS`], not read.
    pub left_out: usize,
    /// What the estimate can't account for, in plain words ([`WAITING_LIMIT`], [`UNSPLIT_LIMIT`]);
    /// empty when there is no estimate.
    #[serde(default)]
    pub limits: Vec<String>,
}

/// The builds read from the projects this computer knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    pub builds: Vec<PastBuild>,
    pub projects_read: usize,
    pub skipped: usize,
    pub left_out: usize,
}

impl History {
    /// Read the builds of `projects` (most recently updated first, as [`Workspace::list_in`]
    /// gives them), at most [`MAX_PROJECTS`] of them.
    pub fn gather(projects: &[Workspace]) -> History {
        let mut h = History { left_out: projects.len().saturating_sub(MAX_PROJECTS), ..History::default() };
        for ws in projects.iter().take(MAX_PROJECTS) {
            match rounds::read(&ws.root) {
                Ok(all) => {
                    h.projects_read += 1;
                    h.builds.extend(PastBuild::of(MadeKind::of(&ws.manifest), ws.manifest.builder.as_deref(), &all));
                }
                Err(_) => h.skipped += 1,
            }
        }
        h
    }

    /// The estimate for a build of `kind` by `builder` (none: not said), from the most specific
    /// history there is.
    pub fn estimate(&self, kind: MadeKind, builder: Option<&str>) -> Estimate {
        let builder = builder.map(str::trim).filter(|b| !b.is_empty());
        let same_kind = |b: &&PastBuild| b.kind == kind;
        let mut tiers: Vec<(Basis, Vec<&PastBuild>)> = Vec::with_capacity(3);
        if let Some(name) = builder {
            tiers.push((Basis::KindAndBuilder, self.builds.iter().filter(same_kind).filter(|b| b.builder.as_deref() == Some(name)).collect()));
        }
        tiers.push((Basis::Kind, self.builds.iter().filter(same_kind).collect()));
        tiers.push((Basis::Any, self.builds.iter().collect()));
        let found = tiers.into_iter().find(|(_, builds)| !builds.is_empty()).and_then(|(basis, builds)| found(basis, &builds));
        let none_reason = match (&found, self.projects_read + self.skipped) {
            (Some(_), _) => None,
            (None, 0) => Some(NoneReason::NoProjects),
            (None, _) => Some(NoneReason::NoFinishedBuilds),
        };
        let mut limits = Vec::new();
        if let Some(f) = &found {
            limits.push(WAITING_LIMIT.to_string());
            if f.unsplit_builds > 0 {
                limits.push(UNSPLIT_LIMIT.to_string());
            }
        }
        Estimate { found, none_reason, projects_read: self.projects_read, skipped: self.skipped, left_out: self.left_out, limits }
    }
}

fn found(basis: Basis, builds: &[&PastBuild]) -> Option<Found> {
    let (low, high) = spread(builds.iter().map(|b| b.time_ms as f64).collect())?;
    let time = TimeSpan { low_ms: low.round() as u64, high_ms: high.round() as u64 };
    let priced: Vec<&&PastBuild> = builds.iter().filter(|b| b.cost_usd.is_some()).collect();
    let cost = spread(priced.iter().filter_map(|b| b.cost_usd).collect()).map(|(low_usd, high_usd)| CostSpan { low_usd, high_usd });
    let total: f64 = priced.iter().filter_map(|b| b.cost_usd).sum();
    let billed: f64 = priced.iter().map(|b| b.billed_usd).sum();
    // Below a cent, a difference is rounding, not money.
    let cost_kind = cost.map(|_| match (billed < 0.005, total - billed < 0.005) {
        (_, true) => CostKind::Billed,
        (true, false) => CostKind::Estimate,
        (false, false) => CostKind::PartEstimate,
    });
    let unsplit_builds = builds.iter().filter(|b| b.unsplit).count();
    Some(Found { basis, builds: builds.len(), time, cost_builds: priced.len(), cost, cost_kind, unsplit_builds })
}

/// The range of `values`: with one, that one (low = high); with fewer than [`QUARTILES_FROM`],
/// the lowest and the highest; from [`QUARTILES_FROM`] up, the 25th and 75th percentiles
/// (interpolated between the nearest values), so one unusual build doesn't move it. None when
/// there are no values.
pub fn spread(mut values: Vec<f64>) -> Option<(f64, f64)> {
    values.retain(|v| v.is_finite());
    values.sort_by(f64::total_cmp);
    let (first, last) = (*values.first()?, *values.last()?);
    if values.len() < QUARTILES_FROM {
        return Some((first, last));
    }
    Some((percentile(&values, 0.25)?, percentile(&values, 0.75)?))
}

/// The `p` percentile of sorted `values`, interpolated between the two nearest; none when empty.
fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    let at = p * sorted.len().checked_sub(1)? as f64;
    let below = at.floor() as usize;
    let (a, b) = (*sorted.get(below)?, *sorted.get(at.ceil() as usize)?);
    Some(a + (b - a) * (at - below as f64))
}

#[cfg(test)]
#[path = "estimate_tests.rs"]
mod tests;
