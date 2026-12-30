//! Make's estimate, under Start (R2.14): roughly how long a build like this takes and what it
//! costs, from this computer's own earlier builds only (`project_build_estimate`, which the CLI and
//! MCP ask too), and the limits a new build stops at, with a way to change them.
//!
//! The estimate is asked on a worker whenever the kind of thing or the builder changes, and again
//! when the project list is read again (a build may have recorded rounds since). Until the answer
//! comes the line keeps its height, empty, so nothing below it jumps; an answer for an older
//! choice is dropped.

use crate::i18n::{tr, trf};
use crate::icons::Meaning;
use crate::state::MakeDraft;
use crate::theme::{self, ControlSize, Tokens};
use crate::tooltip::Hover as _;
use crate::{CraftApp, icons, make, usage, widgets};
use craft_anything_engine::evidence::ToolError;
use craft_anything_engine::tools::project_rounds::ESTIMATE_TOOL;
use craft_anything_engine::workspace::TargetRef;
use craft_anything_engine::workspace::estimate::{Basis, CostKind, Estimate, Found, MadeKind};
use egui::{RichText, Ui};
use serde_json::{Value, json};
use std::time::Duration;

/// What the shown estimate was asked for: the kind of thing and the builder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub kind: MadeKind,
    pub builder: Option<String>,
}

/// Make's estimate: what it was asked for, the worker asking, and the answer.
#[derive(Debug, Default)]
pub struct MakeEstimate {
    asked: Option<Asked>,
    job: Option<u64>,
    /// The answer for `asked`; `Err` when it couldn't be read.
    answer: Option<Result<Estimate, ()>>,
    /// The projects were read again since the answer: ask again, keeping the answer meanwhile.
    stale: bool,
}

impl MakeEstimate {
    /// The project list was read again: the next frame that shows the line asks again.
    pub fn stale(&mut self) {
        self.stale = true;
    }

    /// `project_build_estimate` answered. Only the newest request's answer is kept.
    pub fn done(&mut self, job: u64, result: Result<Value, ToolError>) {
        if self.job != Some(job) {
            return;
        }
        self.job = None;
        self.answer = Some(result.ok().and_then(|v| serde_json::from_value(v).ok()).ok_or(()));
    }

    /// The answer, when it is for `asked`.
    pub fn answer_for(&self, asked: &Asked) -> Option<&Result<Estimate, ()>> {
        self.answer.as_ref().filter(|_| self.asked.as_ref() == Some(asked))
    }

    /// Still waiting for an answer.
    pub fn asking(&self) -> bool {
        self.job.is_some()
    }
}

/// The kind of thing a draft makes, as a past project's kind is read (`MadeKind::of`): a game
/// first, then the person's own project, then what it recreates.
pub fn draft_kind(kinds: &craft_anything_ai::rebuild::KindRegistry, d: &MakeDraft) -> MadeKind {
    if make::is_game(kinds, d) {
        return MadeKind::Game;
    }
    if d.mine {
        return MadeKind::Own;
    }
    match make::resolve_target(d) {
        TargetRef::Local { .. } => MadeKind::App,
        TargetRef::Website { .. } => MadeKind::Website,
        TargetRef::None if d.editing_url => MadeKind::Website,
        TargetRef::None => MadeKind::Fresh,
    }
}

/// What Make would build now: its kind, and the AI chosen or, on Automatic, the one Automatic
/// builds with (shown in brackets), which past rounds record by the same name.
pub fn asked(app: &CraftApp) -> Asked {
    let d = &app.state.make;
    Asked { kind: draft_kind(&app.kinds, d), builder: d.ai.clone().filter(|a| !a.is_empty()).or_else(|| app.default_builder()) }
}

/// Ask for the estimate when the choice changed or the projects were read again.
fn request(app: &mut CraftApp, asked: &Asked) {
    let me = &app.make_estimate;
    let same = me.asked.as_ref() == Some(asked);
    if same && (!me.stale || me.job.is_some()) {
        return;
    }
    let params = json!({"kind": asked.kind, "builder": asked.builder});
    let job = app.act(ESTIMATE_TOOL, params, tr("Estimate a build"));
    let me = &mut app.make_estimate;
    if !same {
        // Another choice's numbers aren't shown for this one, not even for a frame.
        me.answer = None;
    }
    (me.asked, me.job, me.stale) = (Some(asked.clone()), Some(job), false);
}

/// The words of an estimate, worked out apart from drawing so they can be tested.
#[derive(Debug, Clone, PartialEq)]
pub enum Words {
    /// "Usually 40m – 1h 20m", the cost (or why it isn't known), and what it rests on.
    Found { time: String, cost: Cost, basis: String, notes: Vec<String> },
    /// Nothing to go on: one line, no numbers.
    None(String),
}

/// The cost part of [`Words::Found`].
#[derive(Debug, Clone, PartialEq)]
pub enum Cost {
    /// "about $1.50 – $3.00", maybe "(estimate)", with what it means on hover.
    Known { words: String, hover: Option<String> },
    /// No build it rests on reported a price.
    Unknown(String),
}

/// The words for `e`, the estimate of a build of `kind` by `builder`.
pub fn words(e: &Estimate, kind: MadeKind, builder: Option<&str>) -> Words {
    let Some(f) = &e.found else { return Words::None(tr("No estimate yet: no build like this has been recorded on this computer.")) };
    let span = |ms: u64| Duration::from_millis(ms);
    let range = usage::duration_range_words(span(f.time.low_ms), span(f.time.high_ms));
    let time = if f.builds == 1 { trf("Took {time} last time", &[("time", &range)]) } else { trf("Usually {time}", &[("time", &range)]) };
    // What the records can't tell apart, said rather than hidden in the numbers.
    // Built with `Vec::from`, not `vec!`: the translation check doesn't read inside macros.
    let mut notes = Vec::from([tr("The time includes any wait for your answers or approvals during those builds.")]);
    if f.unsplit_builds > 0 {
        notes.push(trf(
            "{n} of these builds were recorded before later requests were kept apart, so their time and cost may include those requests too.",
            &[("n", &f.unsplit_builds.to_string())],
        ));
    }
    if e.skipped > 0 {
        notes.push(trf("{n} projects' records of their rounds couldn't be read, so they were left out.", &[("n", &e.skipped.to_string())]));
    }
    if e.left_out > 0 {
        notes.push(trf("Only the {n} most recently changed projects were read.", &[("n", &e.projects_read.saturating_add(e.skipped).to_string())]));
    }
    Words::Found { time, cost: cost(f), basis: basis(f, kind, builder), notes }
}

fn cost(f: &Found) -> Cost {
    let Some(c) = f.cost else { return Cost::Unknown(tr("Cost not known: these builds didn't report a price.")) };
    let estimate = matches!(f.cost_kind, Some(CostKind::Estimate | CostKind::PartEstimate));
    // Called an estimate, it doesn't also say "about".
    let words = if estimate {
        trf("{cost} (estimate)", &[("cost", &usage::estimate_range_words(c.low_usd, c.high_usd))])
    } else {
        usage::cost_range_words(c.low_usd, c.high_usd)
    };
    let mut hover = Vec::new();
    if estimate {
        hover.push(tr(usage::ESTIMATE_NOTE));
    }
    if f.cost_builds < f.builds {
        hover.push(trf("The cost is from {n} of these builds; the others didn't report a price.", &[("n", &f.cost_builds.to_string())]));
    }
    Cost::Known { words, hover: (!hover.is_empty()).then(|| hover.join("\n")) }
}

/// "website", "app"…, for "From your 4 earlier website builds".
fn kind_words(kind: MadeKind) -> String {
    match kind {
        MadeKind::Website => tr("website"),
        MadeKind::App => tr("app"),
        MadeKind::Game => tr("game"),
        MadeKind::Fresh => tr("from-scratch"),
        MadeKind::Own => tr("own-project"),
    }
}

fn basis(f: &Found, kind: MadeKind, builder: Option<&str>) -> String {
    let (n, kind) = (f.builds.to_string(), kind_words(kind));
    let one = f.builds == 1;
    match (f.basis, builder) {
        (Basis::KindAndBuilder, Some(b)) if one => trf("From your one earlier {kind} build with {builder}.", &[("kind", &kind), ("builder", b)]),
        (Basis::KindAndBuilder, Some(b)) => trf("From your {n} earlier {kind} builds with {builder}.", &[("n", &n), ("kind", &kind), ("builder", b)]),
        (Basis::KindAndBuilder | Basis::Kind, _) if one => trf("From your one earlier {kind} build.", &[("kind", &kind)]),
        (Basis::KindAndBuilder | Basis::Kind, _) => trf("From your {n} earlier {kind} builds.", &[("n", &n), ("kind", &kind)]),
        (Basis::Any, _) if one => tr("From your one earlier build of another kind: nothing like this was built here yet."),
        (Basis::Any, _) => trf("From your {n} earlier builds of other kinds: nothing like this was built here yet.", &[("n", &n)]),
    }
}

/// The limits a new project's build starts with (Settings → Builds), in words.
pub fn limits_words(rounds: u32, spending: Option<f64>) -> String {
    let rounds = if rounds <= 1 { tr("one round") } else { trf("up to {n} rounds", &[("n", &rounds.to_string())]) };
    match spending {
        Some(usd) => trf("Limits: {rounds}; it stops to ask once API keys are billed {amount}.", &[("rounds", &rounds), ("amount", &format!("${usd:.2}"))]),
        None => trf("Limits: {rounds}; no spending limit.", &[("rounds", &rounds)]),
    }
}

/// The estimate's lines under Start, and with `limits` the limits a new build stops at. Each line
/// is text named by its words; the way to change the limits is a button.
pub fn show(app: &mut CraftApp, ui: &mut Ui, limits: bool) {
    let asked = asked(app);
    request(app, &asked);
    let t = Tokens::get(ui.ctx());
    let font = egui::FontId::proportional(theme::SMALL);
    let row = theme::icon::SM.max(ui.fonts_mut(|f| f.row_height(&font)));
    let top = ui.cursor().min.y;
    match app.make_estimate.answer_for(&asked) {
        None => {}
        Some(Err(())) => {
            faint(ui, tr("No estimate: the earlier builds on this computer couldn't be read."), &t);
        }
        Some(Ok(e)) => match words(e, asked.kind, asked.builder.as_deref()) {
            Words::None(line) => {
                faint(ui, line, &t);
            }
            Words::Found { time, cost, basis, notes } => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::space::XS;
                    icons::show(ui, Meaning::Time.icon(), theme::icon::SM, t.icon);
                    ui.label(RichText::new(time).size(theme::SMALL).color(t.text_dim));
                    ui.add_space(theme::space::SM);
                    icons::show(ui, Meaning::Cost.icon(), theme::icon::SM, t.icon);
                    match cost {
                        Cost::Known { words, hover } => {
                            let r = ui.label(RichText::new(words).size(theme::SMALL).color(t.text_dim));
                            if let Some(h) = hover {
                                r.tip(h);
                            }
                        }
                        Cost::Unknown(words) => {
                            ui.label(RichText::new(words).size(theme::SMALL).color(t.text_faint));
                        }
                    }
                });
                let r = faint(ui, basis, &t);
                if !notes.is_empty() {
                    r.tip(notes.join("\n"));
                }
            }
        },
    }
    // Until the answer comes, the line keeps its room.
    let drawn = ui.cursor().min.y - top;
    if drawn < row {
        ui.add_space(row - drawn);
    }
    if limits {
        let build = &app.settings.build;
        let line = limits_words(build.max_rounds.saturating_add(1), build.spending_limit());
        let mut change = false;
        ui.add_space(theme::space::XS);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(line).size(theme::SMALL).color(t.text_dim));
            change = ui.add(widgets::Button::new(widgets::ButtonKind::Ghost, "Change limits").size(ControlSize::Small)).clicked();
        });
        if change {
            app.state.settings_open = true;
            app.state.settings_tab = crate::state::SettingsTab::Builds;
        }
    }
}

/// A quieter line that wraps.
fn faint(ui: &mut Ui, text: String, t: &Tokens) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(theme::SMALL).color(t.text_faint)).wrap())
}

#[cfg(test)]
#[path = "make_estimate_tests.rs"]
mod tests;
