//! A project's rounds as tools (R2.14): the record each build round leaves in `rounds.json`
//! (`workspace::rounds`), listed, and written out as a Markdown build report, so the app, the CLI
//! and an MCP agent read the same figures; and every project's rounds summed into an estimate of
//! a new build's time and cost (`workspace::estimate`), the one Make shows before Start.

use crate::tool::{Ctx, Effects, Requires, ToolOutput, ToolSpec, Toolset, parse_params, schema_of};
use crate::workspace::estimate::{History, MadeKind};
use crate::workspace::rounds::{self, ChangeList, FileChanges, ListVerdict, REPORT_FILE, RoundCheck, RoundEnd, RoundRecord, RoundUsage};
use crate::workspace::{Workspace, inside, normalized, real_path};
use craft_anything_evidence::{ErrorCode, ToolError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::PathBuf;

pub const ROUNDS_TOOL: &str = "project_rounds_list";
pub const REPORT_TOOL: &str = "project_report_export";
pub const ESTIMATE_TOOL: &str = "project_build_estimate";

/// Most rounds one call returns.
const MAX_LISTED: usize = 200;
/// Rounds returned when no limit is given: the newest.
const DEFAULT_LISTED: usize = 50;

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            id: ROUNDS_TOOL,
            title: "List a project's build rounds",
            summary: "What each round of a project's builds did, oldest first (the newest 50 by default; paged with offset/limit): its number, when it started and ended, how it ended (checked, failed with why, or stopped), the builder's turns, tokens and reported cost (null when no turn reported a price; `cost_incomplete` when some didn't), the app's files added, changed and removed with lines added and removed (a line counts when its text appears more or fewer times than before, so a moved line doesn't; binary files have no lines; dependency and build-output folders are left out; null with `files_not_counted` when they weren't counted), the check it ended with (each result's number, pass and likeness, and whether an earlier round's results were reused because nothing changed), and the builder's own list of what it changed (null when it gave none), checked against the files: `verdict` is `checked`, `unverified` (it claims changes but no files changed) or `not_checked` (files weren't counted), each item says whether the files it names changed, and `uncovered_files` counts changed files no item names. A round's `next` holds the next requests the builder proposed (its own words, untrusted; absent when none). A round's `builder` is the AI that ran its builder turns, by its name in Settings → AI, whether picked or the default (absent for a round without a builder turn and in rounds recorded before it was kept). A round's `request_started_ms` is when the request it worked on started, the same for every round of the project's first build or of one follow-up request, a run that carries it on included (absent in rounds recorded before it was kept). `suggested`, whatever the page, is up to 3 next requests for after the latest round, none twice: first `Make this true: ` and each requirement the last check found unmet, what should be true, with what the check found instead after it as `(now: …)` (`source: unmet_requirement`, the requirement in `requirement` and what was found in `finding`), then the builder's proposals (`source: builder`); empty when there are neither. Nothing is sent: they are for a person or agent to pick, edit and send.",
            beginner: "Shows what each round of a build changed, how long it took and what it cost.",
            toolset: Toolset::Projects,
            effects: Effects::READ_ONLY,
            requires: Requires::Nothing,
            input_schema: schema_of::<RoundsParams>,
            run: project_rounds_list,
        },
        ToolSpec {
            id: ESTIMATE_TOOL,
            title: "Estimate a build's time and cost",
            summary: "How long a build of this kind of thing takes and what it costs, from this computer's own history only: the rounds recorded in the projects `project_list` lists (at most the 50 most recently updated; `left_out` counts the rest). A build is the rounds of one project's first build summed: their time, and the cost of the rounds that reported one; only a build with a round that ran to its check counts. Rounds of follow-up requests sent after it are left out (each round's `request_started_ms` says which request it worked on); rounds recorded before rounds kept that can't be told apart and count together, and `found.unsplit_builds` counts the builds that may include follow-ups. `limits` says in plain words what the estimate can't account for: a build's time always includes any wait for the person's answers or approvals, which the records don't tell apart from work, and with `unsplit_builds` the follow-ups it may include. `kind` is what is made: `website`, `app` (a copy of a program), `game` (built with a game engine), `fresh` (nothing to copy) or `own` (the person's own project, edited in place); a project's kind is read from its target, stack and folder. `builder` is the AI that would build (a name from Settings → AI). The answer rests on the most specific history there is, named in `found.basis`: `kind_and_builder` (same kind, same builder; a project built with the default builder of its time doesn't record which, so it matches no builder), else `kind`, else `any`. `found.builds` is how many builds it rests on; `found.time` is in milliseconds and `found.cost` in US dollars, each a `low`–`high` range: one build is its own (low = high), fewer than 5 span the lowest to the highest, and from 5 up the 25th to 75th percentile. The cost rests only on the `cost_builds` that reported one (null when none did); `cost_kind` says whether it was `billed` to an API key, is the coding agent's own `estimate` at API prices (not a bill; a subscription isn't charged it) or a `part_estimate`. With no usable history `found` is null and `none_reason` says why (`no_projects`, `no_finished_builds`). A project whose rounds.json can't be read is left out and counted in `skipped`. Nothing is guessed: no built-in averages or prices.",
            beginner: "Says roughly how long a build like this takes and what it costs, from your earlier builds.",
            toolset: Toolset::Projects,
            effects: Effects::READ_ONLY,
            requires: Requires::Nothing,
            input_schema: schema_of::<EstimateParams>,
            run: project_build_estimate,
        },
        ToolSpec {
            id: REPORT_TOOL,
            title: "Export a build report",
            summary: "Write a project's build report as Markdown: per round, when it ran and for how long, the builder's tokens and reported cost, the files and lines it changed, its check's results and likeness, and the builder's list of what changed with what checking it against the files found. Written to craft-build-report.md in the project folder, or to `path` (a .md file inside the project folder; nothing outside it is written). The builder's words are escaped, so the report can't load anything when opened.",
            beginner: "Saves a report of every round of the build: time, cost and what changed.",
            toolset: Toolset::Projects,
            effects: Effects::WRITES_FILESYSTEM,
            requires: Requires::Nothing,
            input_schema: schema_of::<ReportParams>,
            run: project_report_export,
        },
    ]
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoundsParams {
    /// The project's folder.
    pub project: PathBuf,
    /// Skip this many rounds from the oldest kept.
    #[serde(default)]
    pub offset: Option<usize>,
    /// Return at most this many rounds (default 50, at most 200; the newest when no offset).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportParams {
    /// The project's folder.
    pub project: PathBuf,
    /// Where to write it: a .md file inside the project folder, relative to it or absolute
    /// (default craft-build-report.md in the project folder).
    #[serde(default)]
    pub path: Option<PathBuf>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EstimateParams {
    /// What is made: website, app, game, fresh or own.
    pub kind: MadeKind,
    /// The AI that would build it, by its name in Settings → AI; none: any builder.
    #[serde(default)]
    pub builder: Option<String>,
}

fn open(project: &std::path::Path) -> Result<Workspace, ToolError> {
    Workspace::open(project).map_err(|e| {
        ToolError::new(ErrorCode::NotFound, format!("{} isn't a project folder: {}", project.display(), e.message))
            .with_remediation("Pass a folder from project_list (it holds craft.json).")
    })
}

fn project_rounds_list(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: RoundsParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let all = rounds::read(&ws.root)?;
    let limit = p.limit.unwrap_or(DEFAULT_LISTED).clamp(1, MAX_LISTED);
    let offset = p.offset.unwrap_or_else(|| all.len().saturating_sub(limit)).min(all.len());
    let page: Vec<&RoundRecord> = all.iter().skip(offset).take(limit).collect();
    let suggested = rounds::suggested(all.last(), &ws.manifest.checks);
    Ok(ToolOutput::Value(json!({"project": ws.root, "total": all.len(), "offset": offset, "rounds": page, "suggested": suggested})))
}

fn project_build_estimate(ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: EstimateParams = parse_params(params)?;
    let projects = Workspace::list_in(&ctx.session.settings.project_locations());
    let estimate = History::gather(&projects).estimate(p.kind, p.builder.as_deref());
    serde_json::to_value(estimate).map(ToolOutput::Value).map_err(|e| ToolError::internal(e.to_string()))
}

fn project_report_export(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: ReportParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let path = report_path(&ws, p.path.as_deref())?;
    let all = rounds::read(&ws.root)?;
    let text = report(&ws, &all, crate::inbox::now_ms());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ToolError::io(parent.display(), e))?;
    }
    crate::project::write_atomic(&path, text.as_bytes())?;
    Ok(ToolOutput::Value(json!({"project": ws.root, "path": path, "rounds": all.len()})))
}

/// Where the report goes: `asked` (relative to the project folder, or absolute) when it is a .md
/// file inside the project folder, also where links really lead, and isn't one of Craft Anything's
/// own records; else the default in the project folder.
fn report_path(ws: &Workspace, asked: Option<&std::path::Path>) -> Result<PathBuf, ToolError> {
    let root = normalized(&ws.root);
    let Some(asked) = asked else { return Ok(root.join(REPORT_FILE)) };
    let path = normalized(&if asked.is_absolute() { asked.to_path_buf() } else { root.join(asked) });
    let outside = || {
        ToolError::new(ErrorCode::NoPermission, format!("{} is outside the project folder, so the report isn't written there.", asked.display()))
            .with_remediation(format!("Give a path inside {}, or none for {REPORT_FILE} there.", root.display()))
    };
    if path == root || !inside(&root, &path) {
        return Err(outside());
    }
    match (real_path(&root), real_path(&path)) {
        (Some(r), Some(p)) if inside(&r, &p) && p != r => {}
        _ => return Err(outside()),
    }
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) {
        return Err(ToolError::invalid(format!("{} isn't a .md file.", asked.display())).with_remediation("Name a file ending in .md."));
    }
    if ws.is_own_record(&path) && path != root.join(REPORT_FILE) {
        return Err(ToolError::new(
            ErrorCode::NoPermission,
            format!("{} is one of Craft Anything's own records, so the report isn't written over it.", asked.display()),
        )
        .with_remediation(format!("Give another name, or none for {REPORT_FILE}.")));
    }
    Ok(path)
}

/// The Markdown report of `all`, written at `now_ms`.
pub fn report(ws: &Workspace, all: &[RoundRecord], now_ms: u64) -> String {
    let m = &ws.manifest;
    let mut out = format!("# Build report: {}\n\n", md(&m.name));
    let request = m.request.lines().next().unwrap_or_default();
    if !request.trim().is_empty() {
        let _ = writeln!(out, "What was asked: {}\n", md(request));
    }
    let _ = writeln!(out, "Written {}. Rounds recorded: {}.\n", when(now_ms), all.len());
    out.push_str("A round is the builder's turn and the check after it. Files are compared with how they were before the round; dependency and build-output folders are left out. Lines are counted by their text, without a diff, so a line that only moved isn't counted. The list of what changed is the builder's own; each item is checked against the files that changed.\n");
    if all.is_empty() {
        out.push_str("\nNo rounds are recorded yet: they are recorded from the first build after this version of Craft Anything.\n");
    }
    for r in all {
        round_section(&mut out, r);
    }
    out
}

fn round_section(out: &mut String, r: &RoundRecord) {
    let how = match &r.ended {
        RoundEnd::Checked => "checked",
        RoundEnd::Failed { .. } => "stopped with a problem",
        RoundEnd::Stopped => "paused",
    };
    let _ = writeln!(out, "\n## Round {}: {how}\n", r.round);
    let _ = writeln!(out, "- When: {} to {} ({})", when(r.started_ms), when(r.ended_ms), duration(r.ended_ms.saturating_sub(r.started_ms)));
    let _ = writeln!(out, "- Builder: {}", builder_line(r));
    let _ = writeln!(out, "- Files: {}", files_line(r.files.as_ref(), r.files_not_counted.as_deref()));
    let _ = writeln!(out, "- Check: {}", check_line(r.check.as_ref()));
    match &r.ended {
        RoundEnd::Failed { why } => {
            let _ = writeln!(out, "- Why it stopped: {}", md(why));
        }
        RoundEnd::Stopped => out.push_str("- The person paused the build in this round.\n"),
        RoundEnd::Checked => {}
    }
    list_lines(out, r.changes.as_ref(), r.builder_worked);
}

fn builder_line(r: &RoundRecord) -> String {
    if !r.builder_worked {
        return "didn't work in this round (it checked a build an earlier run left unchecked).".into();
    }
    let u: &RoundUsage = &r.usage;
    let mut line = format!("{} turn(s), {} tokens in and {} out", u.turns, u.input_tokens, u.output_tokens);
    if u.tokens_incomplete {
        line.push_str(" (some turns didn't report tokens)");
    }
    match u.cost_usd {
        Some(cost) => {
            let _ = write!(line, "; cost ${cost:.2}");
            let estimated = (cost - u.api_billed_usd).max(0.0);
            if estimated > 0.004 {
                let _ = write!(line, ", ${estimated:.2} of it the coding agent's own estimate");
            }
            if u.cost_incomplete {
                line.push_str(", not the whole cost: a turn reported no price");
            }
        }
        None => line.push_str("; cost not reported"),
    }
    line.push('.');
    line
}

fn files_line(files: Option<&FileChanges>, why: Option<&str>) -> String {
    let Some(f) = files else { return format!("not counted. {}", md(why.unwrap_or_default())).trim().to_string() };
    if f.total() == 0 {
        return "none changed.".into();
    }
    let mut line = format!("{} added, {} changed, {} removed; {} lines added, {} removed", f.added, f.modified, f.removed, f.lines_added, f.lines_removed);
    if f.lines_not_counted > 0 {
        let _ = write!(line, " (lines not counted in {} binary or large file(s))", f.lines_not_counted);
    }
    line.push('.');
    for limit in &f.limits {
        let _ = write!(line, " {}", md(limit));
    }
    line
}

fn check_line(check: Option<&RoundCheck>) -> String {
    let Some(c) = check else { return "none: the round ended before its check.".into() };
    let results: Vec<String> = c
        .results
        .iter()
        .map(|l| {
            let verdict = if l.passed { "worked" } else { "didn't work" };
            match l.similarity {
                Some(s) => format!("#{} {} {verdict}, {s:.0}% alike", l.number, md(&l.check)),
                None => format!("#{} {} {verdict}", l.number, md(&l.check)),
            }
        })
        .collect();
    let mut line = results.join("; ");
    if c.reused {
        line.push_str(" (an earlier round's results, kept: nothing the check looks at had changed)");
    }
    line.push('.');
    line
}

fn list_lines(out: &mut String, list: Option<&ChangeList>, builder_worked: bool) {
    let Some(list) = list else {
        if builder_worked {
            out.push_str("- What changed: the builder gave no list.\n");
        }
        return;
    };
    match list.verdict {
        ListVerdict::Checked => out.push_str("- What changed, in the builder's words (checked against the files):\n"),
        ListVerdict::Unverified => {
            out.push_str("- What changed, in the builder's words: **unverified**, since no files changed in this round.\n");
        }
        ListVerdict::NotChecked => out.push_str("- What changed, in the builder's words (not checked: the files weren't counted):\n"),
    }
    if list.items.is_empty() {
        out.push_str("  - Nothing, it says.\n");
    }
    for item in &list.items {
        let checked = match item.matched {
            Some(true) => " (its files changed)",
            Some(false) => " (the files it names didn't change)",
            None => "",
        };
        let _ = writeln!(out, "  - {}{checked}", md(&item.text));
    }
    if list.cut {
        out.push_str("  - (The builder listed more; the rest were left out.)\n");
    }
    if list.verdict == ListVerdict::Checked && list.uncovered_files > 0 {
        let _ = writeln!(out, "  - Other changes: {} file(s) no item names.", list.uncovered_files);
    }
}

/// A moment as a date and time in UTC.
fn when(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::<chrono::Utc>::from_timestamp_millis)
        .map_or_else(|| "an unknown time".to_string(), |t| t.format("%Y-%m-%d %H:%M:%S UTC").to_string())
}

fn duration(ms: u64) -> String {
    let s = ms / 1000;
    match (s / 3600, (s % 3600) / 60, s % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// Untrusted words for Markdown: characters that would make a link, a picture, markup or a
/// heading are escaped, so opening the report never loads or runs anything.
fn md(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            out.push(' ');
            continue;
        }
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '<' | '>' | '!' | '#' | '|' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
#[path = "project_rounds_tests.rs"]
mod tests;
