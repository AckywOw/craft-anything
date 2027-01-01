//! "Needs you": one region docked between a project's feed and its prompt box, which never
//! scrolls away. It holds what waits on the person, the most urgent first: each approval the build
//! is held on, with what exactly is asked, one plain sentence on what it does, a risk level and the
//! same three choices as its card in the feed; each question in the feed, with the way to its card;
//! then the builder's open questions, each with "Answer" and "You decide"; then the requests the
//! person queued for after the build (`crate::follow_ups`), one line that opens to the list. A plan
//! above them folds to one line. With nothing waiting or queued, once a build has finished, it
//! holds the suggested next requests instead (`crate::try_next`). With none of these it takes no
//! space, and the plan is drawn above the prompt box as before.
//!
//! Its height is capped at [`SHARE`] of the centre pane; past that its own content scrolls, so the
//! prompt box is never pushed out of the window. An open approval's choices don't scroll away: only
//! what it asks does, between its title and its choices, and in the smallest window the prompt box
//! and the entry's own margins give way for them ([`Need`]), as they do for a row of the open
//! questions or the queued requests ([`quiet_need`]); the plan is a line in it then too.
//!
//! Nothing in it takes the keyboard by itself: what arrives is announced through a live region and
//! reached with Tab, or with "Go to what needs you" in the command palette, and a choice acts only
//! on a click, or on Enter or Space while the choice itself has focus. No key typed in a text
//! field grants an approval.

use crate::i18n::{tr, trf};
use crate::icons::Meaning;
use crate::motion::{self, Motion};
use crate::state::{Feed, FeedItem, PlanStatus, PlanStep};
use crate::theme::{self, Tokens};
use crate::tooltip::{CutLabel, Hover as _, Tip};
use crate::widgets::NamedScroll as _;
use crate::{icons, widgets};
use craft_anything_engine::Effects;
use craft_anything_engine::feed::FeedId;
use craft_anything_engine::inbox::{Answer, Request, RequestKind};
use craft_anything_engine::workspace::ActionKind;
use egui::{Color32, Rect, RichText, Sense, Ui, Vec2};

/// The most of the centre pane the region takes; past it, its content scrolls.
pub const SHARE: f32 = 0.4;

/// The least it keeps when the window is small, within its share: room for a question and a row
/// of choices, the rest reached by scrolling it. The feed gives way first.
pub fn floor() -> f32 {
    widgets::control_height() * 3.0
}

/// How risky an approval is, judged only from what the engine says about the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// Reads, and the engine allows it unasked unless the project chose otherwise.
    Low,
    /// Reads outside the project or changes this computer in a way Auto mode allows.
    Medium,
    /// Auto mode never allows it without the person, or the tool runs foreign code or changes a
    /// device (it always needs consent).
    High,
}

impl Risk {
    /// Its name, translated, as shown beside its icon (never colour alone).
    pub fn words(self) -> String {
        match self {
            Risk::Low => tr("Low risk"),
            Risk::Medium => tr("Medium risk"),
            Risk::High => tr("High risk"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Risk::Low => "shield-check",
            Risk::Medium => Meaning::Approval.icon(),
            Risk::High => Meaning::Warning.icon(),
        }
    }

    fn colour(self, t: &Tokens) -> Color32 {
        match self {
            Risk::Low => t.success,
            Risk::Medium => t.warning,
            Risk::High => t.danger,
        }
    }
}

/// What an approval asks for, read from the facts the engine posts with it: the request's
/// `action` (the kind "always for this project" keeps) and, for a tool that needs consent, the
/// tool's declared effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// `web`: reading a page or searching the web.
    ReadWeb,
    /// `Read`, `Glob`, `Grep`, `LS`: reading outside the project folder.
    ReadOutside,
    /// `bash:<program>` or `commands`: a command outside the usual build commands.
    Command,
    /// `edit-outside` or `outside_files`: changing a file outside the project.
    ChangeOutside,
    /// `publish`: pushing or publishing anywhere.
    Publish,
    /// `delete_outside`: deleting outside the project or the temp folder.
    DeleteOutside,
    /// `system`: changing the system, its settings or users, or Craft Anything's own records.
    System,
    /// `tool:<id>` for a tool that runs code from the target or a script.
    ForeignCode,
    /// `tool:<id>` for a tool that changes a connected device.
    Device,
    /// No action: going on past the project's spending limit.
    Spending,
    /// `assets:over-budget`: generating assets past the project's budget.
    AssetBudget,
    /// Anything else (a tool with no approval rule of its own, a kind this app doesn't know).
    Other,
}

impl Asked {
    /// Read from a request. `effects` gives a registered tool's declared effects by id.
    pub fn of(r: &Request, effects: impl Fn(&str) -> Option<Effects>) -> Asked {
        let Some(tag) = r.action.as_deref() else { return Asked::Spending };
        if tag.starts_with("bash:") {
            return Asked::Command;
        }
        if let Some(tool) = tag.strip_prefix("tool:") {
            return match effects(tool) {
                Some(e) if e.contains(Effects::EXECUTES_FOREIGN_CODE) => Asked::ForeignCode,
                Some(e) if e.contains(Effects::MUTATES_DEVICE) => Asked::Device,
                _ => Asked::Other,
            };
        }
        match tag {
            "edit-outside" => return Asked::ChangeOutside,
            "Read" | "Glob" | "Grep" | "LS" => return Asked::ReadOutside,
            "assets:over-budget" => return Asked::AssetBudget,
            _ => {}
        }
        match ActionKind::named(tag) {
            Some(ActionKind::Web) => Asked::ReadWeb,
            Some(ActionKind::Commands) => Asked::Command,
            Some(ActionKind::OutsideFiles) => Asked::ChangeOutside,
            Some(ActionKind::Publish) => Asked::Publish,
            Some(ActionKind::DeleteOutside) => Asked::DeleteOutside,
            Some(ActionKind::System) => Asked::System,
            Some(ActionKind::OtherTools) | None => Asked::Other,
        }
    }

    /// Its risk level; `None` where the facts don't support one.
    pub fn risk(self) -> Option<Risk> {
        match self {
            Asked::ReadWeb => Some(Risk::Low),
            Asked::ReadOutside | Asked::Command | Asked::ChangeOutside => Some(Risk::Medium),
            Asked::Publish | Asked::DeleteOutside | Asked::System | Asked::ForeignCode | Asked::Device => Some(Risk::High),
            Asked::Spending | Asked::AssetBudget | Asked::Other => None,
        }
    }

    /// What it does, in one plain sentence, translated.
    pub fn sentence(self) -> String {
        match self {
            Asked::ReadWeb => tr("Reads from the web; nothing on this computer changes."),
            Asked::ReadOutside => tr("Reads files outside the project folder, which may hold private things; nothing is changed."),
            Asked::Command => tr("Runs a program on this computer that isn't one of the usual build commands."),
            Asked::ChangeOutside => tr("Changes a file outside the project folder."),
            Asked::Publish => tr("Pushes or publishes something beyond this computer, where others can see it."),
            Asked::DeleteOutside => tr("Deletes something outside the project and the temp folder."),
            Asked::System => tr("Changes the system, its settings or users, system files, or Craft Anything's own records."),
            Asked::ForeignCode => tr("Runs code from the original or a script on this computer."),
            Asked::Device => tr("Changes a connected device."),
            Asked::Spending => tr("Lets the build go on spending on its AI."),
            Asked::AssetBudget => tr("Lets the builder spend more on generated pictures and models."),
            Asked::Other => tr("Uses a tool that has no approval rule of its own."),
        }
    }
}

impl Asked {
    /// A short title for an approval, said from what is asked; the exact command, file or address
    /// goes under it. `None` where there's no short way to say it.
    pub fn short_title(self) -> Option<String> {
        match self {
            Asked::ReadWeb => Some(tr("Read from the web?")),
            Asked::ReadOutside => Some(tr("Read files outside the project?")),
            Asked::Command => Some(tr("Run a command?")),
            Asked::ChangeOutside => Some(tr("Change a file outside the project?")),
            Asked::Publish => Some(tr("Publish or push something?")),
            Asked::DeleteOutside => Some(tr("Delete something outside the project?")),
            Asked::System => Some(tr("Change the system?")),
            Asked::ForeignCode => Some(tr("Run code from the original?")),
            Asked::Device => Some(tr("Change a connected device?")),
            Asked::Spending | Asked::AssetBudget | Asked::Other => None,
        }
    }
}

/// An approval's title in "Needs you" and on its row in the feed: the short one when its kind has
/// one and the exact thing asked can be shown under it, else the full question its record keeps.
pub fn title(r: &Request, asked: Asked) -> String {
    asked.short_title().filter(|_| subject(r).is_some()).unwrap_or_else(|| question(r))
}

/// What exactly is asked: the command, file, address or search, from the request's details (the
/// action's input, as the engine posts it); `None` when there's nothing to show apart from its title.
pub fn subject(r: &Request) -> Option<String> {
    let input: serde_json::Value = serde_json::from_str(&r.detail).ok()?;
    ["command", "file_path", "notebook_path", "url", "query", "path", "pattern"]
        .iter()
        .find_map(|k| input.get(k).and_then(serde_json::Value::as_str).map(str::trim).filter(|v| !v.is_empty()))
        .map(str::to_string)
}

/// What an approval's details add to its title and [`subject`], as its entry shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body<'a> {
    /// Nothing: no details, or only the one field the subject already shows.
    Nothing,
    /// Plain words (the spending limit's sum and what Allow does, a tool's reason for consent):
    /// shown as they are, with nothing to open.
    Words(&'a str),
    /// The action's whole input (a file's content, an edit's old and new text, a command's
    /// options): under a "Details" disclosure, as the feed's card has it.
    Details(&'a str),
}

/// What an approval's details add to its title and [`subject`]. Nothing the engine posts is left
/// out: an approval is never allowed on less than its card in the feed shows.
pub fn body(r: &Request) -> Body<'_> {
    let detail = r.detail.trim();
    if detail.is_empty() {
        return Body::Nothing;
    }
    match serde_json::from_str::<serde_json::Value>(detail) {
        Ok(serde_json::Value::Object(input)) => {
            let what = subject(r);
            let only_the_subject =
                input.len() == 1 && what.is_some() && input.values().next().and_then(serde_json::Value::as_str).map(str::trim) == what.as_deref();
            if only_the_subject { Body::Nothing } else { Body::Details(detail) }
        }
        // Words that happen to read as JSON (a number, a quoted line) are still words.
        _ => Body::Words(detail),
    }
}

/// An approval the build waits on.
#[derive(Debug, Clone)]
pub struct Pending {
    pub id: FeedId,
    pub request: Request,
}

/// The approvals and questions in the feed that wait for an answer, the most urgent first:
/// approvals (the build is held on them) before questions, each the oldest first.
pub fn pending(feed: &Feed) -> Vec<Pending> {
    let mut out: Vec<Pending> = feed
        .entries()
        .filter_map(|e| match e.item {
            FeedItem::Ask { request, answer: None, .. } => Some(Pending { id: e.id, request: request.clone() }),
            _ => None,
        })
        .collect();
    // Stable: the feed's order settles a tie.
    out.sort_by_key(|p| (p.request.kind != RequestKind::Approval, p.request.created_ms));
    out
}

/// What a waiting request asks, in a line: an approval's question, or a question's own title.
pub fn heading(r: &Request) -> String {
    if r.kind == RequestKind::Approval { question(r) } else { r.title.clone() }
}

/// The question an approval asks, as its card asks it.
pub fn question(r: &Request) -> String {
    trf("May I {action}?", &[("action", &lower_first(&r.title))])
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// The three choices of an approval, the same on its card and in the region: the answer and what
/// the feed then says. They wrap onto more lines when a language's words don't fit on one.
pub fn choices(ui: &mut Ui, r: &Request) -> Option<(String, Answer, String)> {
    choices_sized(ui, r, theme::ControlSize::Medium, false)
}

/// [`choices`] in small controls. Where a language's words don't fit on two lines, "Always for this
/// project" shows its first word, and keeps the whole of it as its name and tooltip.
fn small_choices(ui: &mut Ui, r: &Request) -> Option<(String, Answer, String)> {
    let size = theme::ControlSize::Small;
    let width = |label: &'static str| widgets::Button::new(widgets::ButtonKind::Secondary, label).size(size).width(ui);
    let (once, whole, no, gap) = (width("Allow once"), width("Always for this project"), width("Don't allow"), ui.spacing().item_spacing.x);
    let two_lines = (once + gap + whole).min(whole + gap + no) <= ui.available_width();
    choices_sized(ui, r, size, !two_lines)
}

/// `short`: "Always for this project" shows its first word.
fn choices_sized(ui: &mut Ui, r: &Request, size: theme::ControlSize, short: bool) -> Option<(String, Answer, String)> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        for choice in approval_choices(r) {
            out = approval_button(ui, r, choice, size, short).or(out.take());
        }
    });
    out
}

/// A way to answer an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Once,
    Always,
    No,
}

impl Choice {
    /// What its button says, not translated yet.
    pub const fn label(self) -> &'static str {
        match self {
            Choice::Once => "Allow once",
            Choice::Always => "Always for this project",
            Choice::No => "Don't allow",
        }
    }
}

/// The ways to answer the approval `r`, in the order of their buttons. One with no kind of action
/// (going past a spending limit) has nothing to remember for the project, so it's only allowed once.
pub fn approval_choices(r: &Request) -> impl Iterator<Item = Choice> {
    let always = r.action.is_some();
    [Choice::Once, Choice::Always, Choice::No].into_iter().filter(move |choice| always || *choice != Choice::Always)
}

/// The button of one of them, and the answer when it was pressed; `short` as in [`choices_sized`].
pub(crate) fn approval_button(ui: &mut Ui, r: &Request, choice: Choice, size: theme::ControlSize, short: bool) -> Option<(String, Answer, String)> {
    let kind = if choice == Choice::Once { widgets::ButtonKind::Primary } else { widgets::ButtonKind::Secondary };
    let button = if short && choice == Choice::Always {
        let whole = tr("Always for this project");
        let button = ui.add(widgets::Button::new(kind, "Always").size(size));
        ui.ctx().accesskit_node_builder(button.id, |n| n.set_label(whole.clone()));
        button.tip(Tip::titled(whole))
    } else {
        ui.add(widgets::Button::new(kind, choice.label()).size(size))
    };
    button.clicked().then(|| {
        let (answer, said) = match choice {
            Choice::Once => (Answer { allow: Some(true), ..Default::default() }, tr("Allowed once")),
            Choice::Always => (Answer { allow: Some(true), always: true, ..Default::default() }, tr("Allowed for this project")),
            Choice::No => (Answer { allow: Some(false), ..Default::default() }, tr("Not allowed")),
        };
        (r.id.clone(), answer, said)
    })
}

/// The height the region needs, frame and all, to show the most urgent thing it holds and what
/// answers it: with less than `tight`, nothing useful would show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    /// An approval's title, three lines of what it asks, its risk and its choices.
    pub usual: f32,
    /// The same with small controls and slim margins, one line of what it asks and its risk
    /// further down with the rest.
    pub tight: f32,
}

/// What [`Need`] is for the first of `pending`, in a region `width` wide.
pub fn need(ctx: &egui::Context, root: &std::path::Path, pending: &[Pending], width: f32) -> Need {
    let of = |p: &Pending, tight: bool| {
        let fixed = ctx.data(|d| d.get_temp::<f32>(fixed_key(root, &p.id, tight, width))).unwrap_or_else(|| first_guess(tight));
        margins(tight) + fixed + least_body(tight)
    };
    match pending.first() {
        // One quiet line.
        None => Need { usual: widgets::control_height(), tight: widgets::control_height() },
        Some(p) if p.request.kind == RequestKind::Approval => Need { usual: of(p, false), tight: of(p, true) },
        // A question's own controls can be many: they scroll.
        Some(_) => Need { usual: floor(), tight: margins(true) + first_guess(true) },
    }
}

/// What [`Need`] is with no request waiting: the quiet line and, with a list open under it (or
/// `held` requests, whose "Send now" is under theirs), one row of it: a line of words and the
/// buttons under it. `tight` is that in small controls; a longer row is reached by scrolling.
pub fn quiet_need(
    ctx: &egui::Context,
    root: &std::path::Path,
    open_questions: &[String],
    queued: &[craft_anything_engine::workspace::follow_ups::FollowUp],
    held: bool,
) -> Need {
    let listing = (!open_questions.is_empty() && unknowns_open(ctx, root)) || (!queued.is_empty() && (held || queue_open(ctx, root, queued)));
    let line = quiet_margins() + quiet_line();
    if !listing {
        return Need { usual: line, tight: line };
    }
    let words = line + theme::leading(theme::BODY);
    Need {
        usual: words + widgets::control_height() + theme::space::SM + theme::space::XS * 2.0,
        tight: words + theme::ControlSize::Small.height() + theme::space::XXS * 2.0,
    }
}

/// The room in the quiet box, over and under its content.
fn quiet_pad() -> egui::Margin {
    // Slim: still about one row tall.
    egui::Margin::symmetric(theme::space::SM as i8, theme::space::XXS as i8)
}

const QUIET_EDGE: f32 = 1.0;

fn quiet_margins() -> f32 {
    quiet_pad().sum().y + QUIET_EDGE * 2.0
}

/// The height of a quiet [`disclosure`] whose words fit on one line.
fn quiet_line() -> f32 {
    theme::leading(theme::SMALL).max(theme::icon::SM) + theme::space::XS * 2.0
}

/// How much of what an approval asks shows over its choices, at the least.
fn least_body(tight: bool) -> f32 {
    if tight { theme::leading(theme::SMALL) } else { theme::leading(theme::BODY) * 3.0 }
}

/// An entry's height without the part that scrolls, before it was first drawn.
fn first_guess(tight: bool) -> f32 {
    let (size, text) = if tight { (theme::ControlSize::Small, theme::SMALL) } else { (theme::ControlSize::Medium, theme::BODY) };
    // The title, the choices and, with room, the risk between them.
    theme::leading(text) + size.height() + if tight { theme::space::SM } else { theme::leading(theme::SMALL) + theme::space::XXL }
}

/// Where an entry's height without the part that scrolls is kept, measured as it was drawn.
fn fixed_key(root: &std::path::Path, id: &FeedId, tight: bool, width: f32) -> egui::Id {
    key(root, "fixed").with((id, tight, width.round() as i32))
}

/// The room inside the region's frame, over and under its content.
fn frame(tight: bool, t: &Tokens) -> egui::Frame {
    let pad = if tight { theme::pad::CHIP } else { theme::pad::ROW };
    egui::Frame::new().fill(t.raised).stroke(egui::Stroke::new(FRAME_EDGE, t.accent)).corner_radius(t.r_lg()).inner_margin(pad).shadow(t.shadow_md)
}

const FRAME_EDGE: f32 = 1.5;

/// The height [`frame`] takes over and under what is in it.
fn margins(tight: bool) -> f32 {
    let pad = if tight { theme::pad::CHIP } else { theme::pad::ROW };
    pad.sum().y + FRAME_EDGE * 2.0
}

/// Where the region's state is kept, per project.
fn key(root: &std::path::Path, what: &str) -> egui::Id {
    egui::Id::unique(("needs-you", root, what))
}

/// Where the keyboard is asked to go in the region on its next frame.
#[derive(Clone, PartialEq)]
enum Focus {
    /// A waiting request's entry: its line, never one of its choices.
    Entry(FeedId),
    /// The open questions' line.
    Unknowns,
    /// The queued requests' line.
    Queued,
    /// The first suggested next request.
    TryNext,
}

/// Asks the region to put the keyboard on its first entry on its next frame ("Go to what needs
/// you"): the most urgent request, else the open questions' line, else the queued requests' line
/// (`queued`: some wait), else the first suggested next request (`try_next`: some are shown). Only
/// when the region is drawn this frame: a request kept for later would take the keyboard then.
pub fn ask_focus(ctx: &egui::Context, root: &std::path::Path, feed: &Feed, open_questions: &[String], queued: bool, try_next: bool) {
    let to = pending(feed)
        .into_iter()
        .next()
        .map(|p| Focus::Entry(p.id))
        .or_else(|| (!open_questions.is_empty()).then_some(Focus::Unknowns))
        .or_else(|| queued.then_some(Focus::Queued))
        .or_else(|| try_next.then_some(Focus::TryNext));
    if to.is_some() {
        ctx.data_mut(|d| d.insert_temp(key(root, "focus"), to));
    }
}

/// Asks the region to open a waiting request's entry and put the keyboard on its line, as the
/// request's row in the feed does. The region is drawn after the feed, so it happens this frame.
pub fn focus_entry(ctx: &egui::Context, root: &std::path::Path, id: FeedId) {
    ctx.data_mut(|d| d.insert_temp(key(root, "focus"), Some(Focus::Entry(id))));
}

/// What the region said last, and the requests it knew of then.
#[derive(Clone, Default)]
struct Said {
    ids: Vec<FeedId>,
    text: crate::keys::Said,
}

/// Says through a live region when something starts needing the person and when it is answered,
/// without moving the keyboard. Drawn on every frame of the project, also when the region is
/// gone, so its last words ("Nothing else needs you") are still heard. Returns whether something
/// arrived this frame (nothing was pending before).
pub fn announce(ui: &mut Ui, root: &std::path::Path, pending: &[Pending]) -> bool {
    let id = key(root, "said");
    let before: Option<Said> = ui.data(|d| d.get_temp(id));
    let ids: Vec<FeedId> = pending.iter().map(|p| p.id.clone()).collect();
    let mut said = before.clone().unwrap_or_default();
    let fresh: Vec<&Pending> = pending.iter().filter(|p| !said.ids.contains(&p.id)).collect();
    let gone = said.ids.iter().any(|i| !ids.contains(i));
    if let Some(first) = fresh.first() {
        said.text.say(if fresh.len() == 1 {
            trf("Needs you: {what}", &[("what", &heading(&first.request))])
        } else {
            trf("Needs you: {n} requests are waiting.", &[("n", &fresh.len().to_string())])
        });
    } else if gone {
        said.text.say(if ids.is_empty() {
            tr("Answered. Nothing else needs you.")
        } else {
            trf("Answered. Still waiting on you: {n}.", &[("n", &ids.len().to_string())])
        });
    }
    let arrived = said.ids.is_empty() && !ids.is_empty();
    said.ids = ids;
    said.text.node(ui, Rect::from_min_size(ui.cursor().min, Vec2::ZERO), id);
    ui.data_mut(|d| d.insert_temp(id, said));
    arrived
}

/// What the region shows, besides the approvals.
pub struct Plan<'a> {
    pub steps: &'a [PlanStep],
    /// The build is running: stopped steps read as to do, and the plan can't be folded away.
    pub running: bool,
}

/// What the person did in the region this frame.
#[derive(Default)]
pub struct Out {
    /// A request's answer, sent as its card sends it.
    pub answer: Option<(String, Answer, String)>,
    /// Words to add to the prompt box, which then takes the keyboard ("Answer", "You decide", a
    /// suggested next request).
    pub draft: Option<String>,
    /// The suggested next requests were put away.
    pub put_away: bool,
    /// The plan's fold control was pressed (between builds).
    pub fold_plan: bool,
    /// What was pressed on the queued requests.
    pub queued: QueuedOut,
    /// The height the region needs once nothing in it moves, frame and all.
    pub height: f32,
    /// It is arriving: it takes that height at once, and what is drawn slides up into it.
    pub arriving: bool,
}

/// The requests lined up for after the build (`crate::follow_ups`), as the region shows them.
pub struct Queued<'a> {
    /// The next first.
    pub items: &'a [craft_anything_engine::workspace::follow_ups::FollowUp],
    /// Why they wait, in a few words, when no build runs; `None` while one does.
    pub held: Option<String>,
    /// The prompt box holds something, which Edit would mix them with.
    pub box_full: bool,
    /// A change is on its way: the buttons wait for it.
    pub changing: bool,
    /// Why the list couldn't be read, if it couldn't.
    pub error: Option<&'a str>,
}

/// What the person pressed on the queued requests this frame.
#[derive(Default)]
pub struct QueuedOut {
    /// Edit: this one's words go back into the prompt box.
    pub edit: Option<u32>,
    /// Remove this one.
    pub remove: Option<u32>,
    /// Send now: this one starts.
    pub send_now: Option<u32>,
}

/// What the region is drawn from.
pub struct Region<'a> {
    pub root: &'a std::path::Path,
    /// The requests waiting in the feed, the most urgent first ([`pending`]).
    pub pending: &'a [Pending],
    /// What the builder couldn't find out about the original, for the person to settle.
    pub open_questions: &'a [String],
    /// The suggested next requests, shown only when nothing is pending (`crate::try_next::shown`).
    pub suggestions: &'a [craft_anything_engine::workspace::rounds::Suggestion],
    /// The requests lined up for after the build, when there are any (or the list is unreadable).
    pub queued: Option<Queued<'a>>,
    /// Shown as one line while a request waits; without one the plan stays pinned as before.
    pub plan: Option<Plan<'a>>,
    /// The most it may take, frame and all.
    pub max_height: f32,
    /// What it takes on this frame, frame and all: on its way to [`Out::height`] while something in
    /// it opens or folds.
    pub height: f32,
    /// Whether an answer (by request id) is on its way.
    pub sending: &'a dyn Fn(&str) -> bool,
    /// A registered tool's declared effects, by id.
    pub effects: &'a dyn Fn(&str) -> Option<Effects>,
    /// Words typed to answer a question, by request id (the same ones its card keeps).
    pub drafts: &'a mut std::collections::BTreeMap<String, String>,
}

/// Where what the region holds ends whole, once nothing in it moves. What opens or folds in it is
/// measured on its first frame at the height it will have, so the page is laid out for that once
/// and not again on every frame of the way there.
#[derive(Default)]
struct Ends {
    at: Vec<f32>,
    /// How much further down what comes next will be than it is drawn now.
    grow: f32,
}

impl Ends {
    /// A row ends at `y`, as drawn now.
    fn push(&mut self, y: f32) {
        self.at.push(y + self.grow);
    }

    /// Shows `add` as far as `id` is open ([`openness`]): laid out whole and cut where it has got
    /// to, with its ends as they will be, none of one that folds.
    fn fold(&mut self, ui: &mut Ui, id: egui::Id, open: bool, add: impl FnOnce(&mut Ui, &mut Ends)) {
        let t = openness(ui.ctx(), id, open);
        if t <= 0.0 {
            return;
        }
        let (grow, known) = (self.grow, self.at.len());
        // The gap over it opens with it.
        let (above, room) = (ui.min_rect().bottom(), ui.available_rect_before_wrap());
        let reached = |height: f32| egui::emath::GuiRounding::round_ui(above + (room.top() - above + height) * t);
        // How tall it is, from the frame before: what is under it isn't drawn over.
        let kept = id.with("height");
        let height = ui.data(|d| d.get_temp::<f32>(kept)).unwrap_or(0.0);
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)));
        if t < 1.0 {
            body.set_clip_rect(ui.clip_rect().intersect(Rect::everything_above(reached(height))));
        }
        add(&mut body, self);
        let height = body.min_rect().height();
        ui.data_mut(|d| d.insert_temp(kept, height));
        let now = reached(height);
        ui.advance_cursor_after_rect(Rect::from_min_max(egui::pos2(room.left(), above.min(now)), egui::pos2(room.right(), now)));
        let end = if open {
            body.min_rect().bottom() + self.grow
        } else {
            self.at.truncate(known);
            above + grow
        };
        self.grow = end - ui.min_rect().bottom();
    }
}

/// How far open what `id` opens and folds in the region is, from 0 to 1.
fn openness(ctx: &egui::Context, id: egui::Id, open: bool) -> f32 {
    motion::ease(ctx, id.with("fold"), open, Motion::Fold)
}

/// Draws `add`, a part of the region that scrolls by itself, with `height` for it wherever it is.
/// Inside another scroll area egui gives it what is left of that one's view, so it would change
/// height as the region does.
fn with_height<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let place = ui.available_rect_before_wrap();
    let place = Rect::from_min_size(place.min, Vec2::new(place.width(), height));
    ui.scope_builder(egui::UiBuilder::new().max_rect(place), add).inner
}

/// The end of the last whole row that `room` holds, one of `ends`, for content `full` tall; `room`
/// when all of it fits. Never a line alone when more is under it: a row taller than the room shows
/// in part instead.
fn whole_rows(ends: impl Iterator<Item = f32>, full: f32, room: f32) -> f32 {
    let least = theme::ControlSize::Small.height() * 2.0;
    let last = if full > room + 0.5 { ends.filter(|h| *h >= least && *h <= room + 0.5).fold(0.0_f32, f32::max).min(room) } else { 0.0 };
    if last > 0.0 { last } else { room }
}

/// The region, as tall as what it holds and at most `max_height`. With a request waiting it's a
/// framed box whose content slides up once when it arrives ([`Motion::Tray`]); with only open
/// questions it is one quiet line, which opens in place. While something in it opens or folds, what
/// it holds is laid out in all the room it will have, and only what is drawn is cut at the height
/// it takes on that frame.
pub fn region(ui: &mut Ui, r: Region) -> Out {
    let Region { root, pending, open_questions, suggestions, queued, plan, max_height, height, sending, effects, drafts } = r;
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let mut out = Out::default();
    let focus: Option<Focus> = ctx.data_mut(|d| d.remove_temp::<Option<Focus>>(key(root, "focus"))).flatten();
    let top = ui.cursor().min;
    let width = ui.available_width();
    let group = |lift: f32| {
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(top + Vec2::new(0.0, lift), Vec2::new(width, max_height)))
            .layout(egui::Layout::top_down(egui::Align::Min))
            // What scrolls in it fades into this, the fill that [`cut_at`] paints under it.
            .ui_stack_info(egui::UiStackInfo::new(egui::UiKind::Frame).with_frame(egui::Frame::new().fill(t.raised)))
            .accessibility_role(egui::accesskit::Role::Group)
            .accessibility_label(tr("Needs you"))
    };
    let scroll = |max: f32| {
        egui::ScrollArea::vertical()
            .named(tr("Needs you"))
            .id_salt(key(root, "scroll"))
            .min_scrolled_height(0.0)
            .max_height(max.max(0.0))
            .auto_shrink([false, true])
    };
    if pending.is_empty() {
        // Only open questions or suggested next requests: nothing is urgent, so no slide, no plan
        // and no accent; but the same box as when something waits, so the line reads as part of
        // this region and not of the plan under it.
        let mut inner = ui.new_child(group(0.0));
        let quiet = egui::Frame::new().fill(t.raised).stroke(egui::Stroke::new(QUIET_EDGE, t.card_border)).corner_radius(t.r_lg()).inner_margin(quiet_pad());
        cut_at(&mut inner, &quiet, Rect::from_min_size(top, Vec2::new(width, height)), 0.0);
        let room = (max_height - quiet_margins()).max(0.0);
        // With too little height for a list as it usually is, small controls and slim gaps.
        let (items, held) = queued.as_ref().map_or((&[][..], false), |q| (q.items, q.held.is_some()));
        let tight = max_height + 0.5 < quiet_need(&ctx, root, open_questions, items, held).usual;
        // It ends on a whole row, as it does with a request waiting.
        let snap_id = key(root, "quiet-snap");
        let shown_room = ctx.data(|d| d.get_temp::<f32>(snap_id)).filter(|s| *s <= room).unwrap_or(room);
        let mut cuts = Ends::default();
        let drawn = clear(quiet).show(&mut inner, |ui| {
            ui.set_width(ui.available_width());
            if tight {
                ui.spacing_mut().item_spacing.y = theme::space::XXS;
                // A fade would dim the only rows that show; the bar says there is more.
                ui.spacing_mut().scroll.fade.strength = 0.0;
            }
            let shown = scroll(shown_room).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !open_questions.is_empty() {
                    out.draft = unknowns(ui, root, open_questions, focus == Some(Focus::Unknowns), tight, &mut cuts, &t);
                }
                if let Some(q) = &queued {
                    if !open_questions.is_empty() {
                        ui.add_space(theme::space::XS);
                        widgets::divider(ui);
                        ui.add_space(theme::space::XS);
                    }
                    out.queued = queued_requests(ui, root, q, focus == Some(Focus::Queued), tight, &mut cuts, &t);
                }
                if !suggestions.is_empty() {
                    if !open_questions.is_empty() || queued.is_some() {
                        ui.add_space(theme::space::XS);
                        widgets::divider(ui);
                        ui.add_space(theme::space::XS);
                    }
                    let picked = crate::try_next::line(ui, suggestions, focus == Some(Focus::TryNext), &t);
                    out.draft = picked.request.or(out.draft.take());
                    out.put_away = picked.put_away;
                }
                // Where there's no height for it over the prompt box, as while a request waits.
                if let Some(p) = &plan {
                    if !open_questions.is_empty() || queued.is_some() || !suggestions.is_empty() {
                        ui.add_space(theme::space::XS);
                        widgets::divider(ui);
                    }
                    out.fold_plan = plan_line(ui, root, p, f32::INFINITY, &mut cuts, &t);
                }
                bring_focus_into_view(ui);
                ui.min_rect().top()
            });
            // Measured from the top of its content, so scrolling doesn't change its height.
            let full = shown.content_size.y + cuts.grow;
            let whole = whole_rows(cuts.at.iter().map(|y| y - shown.inner), full, room);
            if (whole - shown_room).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(snap_id, whole));
                // Moving, it goes there with the frames to come.
                if motion::reduced(&ctx) {
                    ctx.request_discard("the open questions or queued requests end on a whole row");
                }
            }
            Viewport { now: shown.content_size.y.min(shown.inner_rect.height()), to_be: full.min(whole) }
        });
        out.height = place(ui, &inner, top, Vec2::new(width, height), drawn.inner.outer(drawn.response.rect.height()).min(max_height), root);
        return out;
    }
    // Arrival: when the region showed up, for its slide. Gone, it starts over.
    let arrived_id = key(root, "arrived");
    let now = ctx.input(|i| i.time);
    let arrived = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(arrived_id, || now));
    let length = motion::duration(&ctx, Motion::Tray);
    let shown = if length <= 0.0 { 1.0 } else { ((now - arrived) as f32 / length).clamp(0.0, 1.0) };
    out.arriving = shown < 1.0;
    if out.arriving {
        motion::next_frame(&ctx);
    }
    // With too little height for the usual entry, a tighter one, so its choices still show.
    let need = need(&ctx, root, pending, width);
    let tight = max_height + 0.5 < need.usual;
    let margins = margins(tight);
    // The slide moves the drawing, never the layout: the region takes its whole height from the
    // first frame, and what's drawn eases up into it from below.
    let last = ctx.data(|d| d.get_temp::<f32>(key(root, "height"))).unwrap_or(max_height);
    let lift = (1.0 - Motion::Tray.eased(shown)) * last;
    let mut inner = ui.new_child(group(lift));
    cut_at(&mut inner, &frame(tight, &t), Rect::from_min_size(top, Vec2::new(width, height)), lift);
    // When it doesn't all fit, it ends on a whole row at rest (measured on the frame before), and
    // what's under scrolls.
    let room = (max_height - margins).max(0.0);
    let snap_id = key(root, "snap");
    let shown_room = ctx.data(|d| d.get_temp::<f32>(snap_id)).filter(|s| *s <= room).unwrap_or(room);
    let mut cuts = Ends::default();
    // How many wait, and the plan's line, go over the first request where that leaves it the height
    // it needs (and an opened plan a few of its steps), else under the requests.
    let mut lead_h = 0.0;
    if pending.len() > 1 {
        lead_h += theme::leading(theme::LABEL) + theme::space::MD;
    }
    if plan.is_some() {
        lead_h += widgets::control_height() + theme::space::LG;
    }
    let steps_room = room - lead_h - (need.usual - margins);
    let lead_first = !tight && steps_room >= if plan.is_some() { theme::leading(theme::BODY) * 2.0 } else { 0.0 };
    let lead = |ui: &mut Ui, steps_room: f32, cuts: &mut Ends| -> bool {
        if pending.len() > 1 {
            widgets::caption(ui, &trf("Needs you: {n} waiting, the oldest first", &[("n", &pending.len().to_string())]));
            ui.add_space(theme::space::XS);
            cuts.push(ui.min_rect().bottom());
        }
        let Some(p) = &plan else { return false };
        let fold = plan_line(ui, root, p, steps_room, cuts, &t);
        cuts.push(ui.min_rect().bottom());
        fold
    };
    let drawn = clear(frame(tight, &t)).show(&mut inner, |ui| {
        ui.set_width(ui.available_width());
        let shown = scroll(shown_room).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Where the keyboard went inside an entry's own scrolling part.
            let mut reached: Option<Rect> = None;
            if lead_first {
                out.fold_plan = lead(ui, steps_room, &mut cuts);
                if plan.is_some() {
                    ui.add_space(theme::space::SM);
                }
            }
            for (i, p) in pending.iter().enumerate() {
                if i > 0 {
                    ui.add_space(theme::space::SM);
                    widgets::divider(ui);
                }
                // The first shows whole under what is over it; a later one, once scrolled to.
                let above = if i == 0 { ui.cursor().top() - ui.min_rect().top() } else { 0.0 };
                ui.push_id(("needs-you entry", &p.id), |ui| {
                    let asked = Asked::of(&p.request, effects);
                    let state = EntryState {
                        room: (room - above).max(0.0),
                        tight,
                        width,
                        reached: &mut reached,
                        place: i,
                        focus: focus.as_ref() == Some(&Focus::Entry(p.id.clone())),
                        sending: sending(&p.request.id),
                        draft: drafts.entry(p.request.id.clone()).or_default(),
                        cuts: &mut cuts,
                    };
                    if let Some(a) = entry(ui, root, p, asked, state, &t) {
                        out.answer = Some(a);
                    }
                });
            }
            if !lead_first && (pending.len() > 1 || plan.is_some()) {
                ui.add_space(theme::space::SM);
                widgets::divider(ui);
                out.fold_plan = lead(ui, f32::INFINITY, &mut cuts);
            }
            // Less urgent: one line under the requests, which opens in place.
            if !open_questions.is_empty() {
                ui.add_space(theme::space::SM);
                widgets::divider(ui);
                out.draft = unknowns(ui, root, open_questions, focus == Some(Focus::Unknowns), false, &mut cuts, &t);
                cuts.push(ui.min_rect().bottom());
            }
            // What the person already asked to come next, under what needs them now.
            if let Some(q) = &queued {
                ui.add_space(theme::space::SM);
                widgets::divider(ui);
                out.queued = queued_requests(ui, root, q, focus == Some(Focus::Queued), false, &mut cuts, &t);
                cuts.push(ui.min_rect().bottom());
            }
            match reached {
                Some(r) => ui.scroll_to_rect(r, None),
                None => {
                    bring_focus_into_view(ui);
                }
            }
            ui.min_rect().top()
        });
        // Measured from the top of what shows, wherever it is scrolled to, once it is there: on the
        // way every row in turn would be the last. Scrolled to its end, that would move with the
        // height chosen here, so it counts as scrolled no further than all the room lets it.
        let full = shown.content_size.y + cuts.grow;
        let (offset, offset_id) = (shown.state.clamped_offset().y, key(root, "scrolled"));
        let scrolling = ctx.data(|d| d.get_temp::<f32>(offset_id)).is_some_and(|before| (before - offset).abs() > 0.1);
        ctx.data_mut(|d| d.insert_temp(offset_id, offset));
        let view_top = shown.inner + offset.min(full - room).max(0.0);
        let whole = if scrolling && full > room + 0.5 {
            motion::next_frame(&ctx);
            shown_room
        } else {
            whole_rows(cuts.at.iter().map(|y| y - view_top), full, room)
        };
        if (whole - shown_room).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(snap_id, whole));
            // Moving, it goes there with the frames to come.
            if out.arriving || motion::reduced(&ctx) {
                ctx.request_discard("the region ends on a whole row");
            }
        }
        Viewport { now: shown.content_size.y.min(shown.inner_rect.height()), to_be: full.min(whole) }
    });
    out.height = place(ui, &inner, top, Vec2::new(width, height), drawn.inner.outer(drawn.response.rect.height()).min(max_height), root);
    out
}

/// The heights of the part of the region that scrolls: as drawn, and once nothing in it moves.
struct Viewport {
    now: f32,
    to_be: f32,
}

impl Viewport {
    /// The height to be of the region that is `drawn` tall around it.
    fn outer(&self, drawn: f32) -> f32 {
        drawn - self.now + self.to_be
    }
}

/// `frame` without its paint, which [`cut_at`] gives the region.
fn clear(frame: egui::Frame) -> egui::Frame {
    let width = frame.stroke.width;
    egui::Frame { fill: Color32::TRANSPARENT, stroke: egui::Stroke::new(width, Color32::TRANSPARENT), shadow: egui::Shadow::NONE, ..frame }
}

/// Paints `frame` as tall as `area`, what the region takes on this frame, `lift` under its place,
/// and cuts what `ui` draws on it at its lower edge. Its shadow falls under the region.
fn cut_at(ui: &mut Ui, frame: &egui::Frame, area: Rect, lift: f32) {
    let content = area.translate(Vec2::new(0.0, lift)) - frame.total_margin();
    let shadowed = area.with_max_y(area.bottom() + frame.shadow.margin().bottom.max(0.0));
    ui.painter().with_clip_rect(ui.clip_rect().intersect(shadowed)).add(frame.paint(content));
    ui.set_clip_rect(ui.clip_rect().intersect(area));
    let bottom = area.bottom() + lift - frame.stroke.width;
    ui.set_clip_rect(ui.clip_rect().intersect(Rect::everything_above(bottom)));
}

/// A control in the region that the keyboard just reached is brought into view; Tab alone
/// doesn't scroll an area. Whether one was.
fn bring_focus_into_view(ui: &mut Ui) -> bool {
    let gained = ui.memory(|m| m.focused()).and_then(|f| ui.ctx().read_response(f)).filter(egui::Response::gained_focus).map(|r| r.rect);
    let here = gained.filter(|r| ui.min_rect().contains_rect(*r));
    if let Some(r) = here {
        ui.scroll_to_rect(r, None);
    }
    here.is_some()
}

/// Keeps `head` at the top of the area it scrolls in while what it opened unfolds under it, so the
/// person sees what they opened. `open`: whether it is, and how far; `pressed`: on this frame, which
/// opened it if it is open. `gap`: the item gap of what scrolls.
fn follow_unfolding(ui: &Ui, head: Rect, id: egui::Id, open: (bool, f32), pressed: bool, gap: f32) {
    let id = id.with("unfolding");
    let (open, openness) = open;
    if !open {
        // Also when it is folded again on its way.
        ui.data_mut(|d| d.remove::<bool>(id));
        return;
    }
    if pressed {
        ui.data_mut(|d| d.insert_temp(id, true));
    }
    if ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        // At the very top: egui keeps that gap over it, which an entry as tall as the region's room
        // has none of.
        ui.scroll_to_rect(head.translate(Vec2::new(0.0, gap)), Some(egui::Align::TOP));
        if !pressed && openness >= 1.0 {
            ui.data_mut(|d| d.remove::<bool>(id));
        }
    }
}

/// Takes the region's `size` on this frame in `ui`, gives its group node that size, and remembers
/// the height it is going to, `to_be`, which it gives back.
fn place(ui: &mut Ui, inner: &Ui, top: egui::Pos2, size: Vec2, to_be: f32, root: &std::path::Path) -> f32 {
    let area = Rect::from_min_size(top, size);
    ui.ctx().accesskit_node_builder(inner.unique_id(), |n| {
        n.set_bounds(egui::accesskit::Rect { x0: top.x.into(), y0: top.y.into(), x1: area.right().into(), y1: area.bottom().into() })
    });
    ui.advance_cursor_after_rect(area);
    ui.data_mut(|d| d.insert_temp(key(root, "height"), to_be));
    to_be
}

/// Forget the arrival, so the next thing that needs the person slides up again.
pub fn gone(ctx: &egui::Context, root: &std::path::Path) {
    ctx.data_mut(|d| {
        d.remove::<f64>(key(root, "arrived"));
        d.remove::<f32>(key(root, "height"));
    });
}

/// How one entry is drawn this frame.
struct EntryState<'a> {
    /// Its place among the waiting requests. The first is open unless folded.
    place: usize,
    /// The keyboard was asked to come to it: it opens, and its line takes the keyboard.
    focus: bool,
    /// Its answer is on its way.
    sending: bool,
    /// The words typed to answer a question.
    draft: &'a mut String,
    /// Where it can end whole, so the region can end there.
    cuts: &'a mut Ends,
    /// The height the region can show of it at once.
    room: f32,
    /// Small controls and slim margins: there is no height for the usual ones ([`Need`]).
    tight: bool,
    /// The region's width, which its measured height is kept by.
    width: f32,
    /// Set to the part to bring into view when the keyboard went inside an approval's own
    /// scrolling part.
    reached: &'a mut Option<Rect>,
}

/// One request: a disclosure with its title (the first is open). Under an approval, what exactly
/// is asked and does ([`what_is_asked`]), which scrolls by itself when it is long, so the risk and
/// the three choices under it stay in view; under a question, its details and its answers.
fn entry(ui: &mut Ui, root: &std::path::Path, p: &Pending, asked: Asked, e: EntryState, t: &Tokens) -> Option<(String, Answer, String)> {
    let EntryState { place, focus, sending, draft, cuts, room, tight, width, reached } = e;
    let first = place == 0;
    let grown = cuts.grow;
    // The region's, which scrolls it: its own is slimmer when it is tight.
    let gap = ui.spacing().item_spacing.y;
    if tight {
        ui.spacing_mut().item_spacing.y = theme::space::XXS;
    }
    let r = &p.request;
    let approval = r.kind == RequestKind::Approval;
    let open_id = key(root, "open").with(&p.id);
    if focus {
        ui.data_mut(|d| d.insert_temp(open_id, true));
    }
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(first);
    let title = if approval { title(r, asked) } else { r.title.clone() };
    let (head, cut) = disclosure(ui, &title, open, if tight { Line::Tight } else { Line::Title }, t);
    cuts.push(head.rect.bottom());
    // The exact command, file or address, once: under the title, unless the title says it.
    let what = subject(r).filter(|what| approval && !title.contains(what.as_str()));
    // Heard with its title, so approvals of one kind can be told apart.
    if let Some(what) = &what {
        ui.ctx().accesskit_node_builder(head.id, |n| n.set_label(format!("{title} {what}")));
    }
    if focus {
        head.request_focus();
        head.scroll_to_me(Some(egui::Align::TOP));
    }
    if head.clicked() {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
    }
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(first);
    follow_unfolding(ui, head.rect, open_id, (open, openness(ui.ctx(), open_id, open)), head.clicked() || focus, gap);
    let mut out = None;
    // The height the part that scrolls has once nothing moves.
    let mut scrolling: Option<f32> = None;
    let fixed_id = fixed_key(root, &p.id, tight, width);
    let fixed = ui.data(|d| d.get_temp::<f32>(fixed_id));
    cuts.fold(ui, open_id, open, |ui, cuts| {
        if !approval {
            if !r.detail.is_empty() {
                ui.add(egui::Label::new(RichText::new(&r.detail).color(t.text_dim)).wrap());
                ui.add_space(theme::space::XS);
            }
            if sending {
                ui.label(RichText::new(tr("Sending your answer…")).color(t.text_dim));
                ui.disable();
            }
            // Its place doesn't count: moving up must not take the keyboard from words being typed.
            if just_shown(ui, open_id.with("choices"), 0) {
                ui.disable();
            }
            out = question_controls(ui, r, draft);
            cuts.push(ui.min_rect().bottom());
            return;
        }
        // What is asked scrolls in what the title, the risk and the choices leave.
        let most = (room - fixed.unwrap_or_else(|| first_guess(tight))).max(least_body(tight));
        let long_id = open_id.with("long");
        let details_id = open_id.with("details");
        let long = ui.data(|d| d.get_temp::<bool>(long_id)).unwrap_or(false);
        // The keyboard on its title or on Details scrolls it with the arrow keys: nothing else in
        // it takes the keyboard.
        let on = ui.data(|d| d.get_temp::<egui::Id>(details_id)).into_iter().chain([head.id]).find(|id| long && ui.memory(|m| m.has_focus(*id)));
        let by = on.map_or(0.0, |id| scroll_keys(ui, id, most));
        let area = with_height(ui, most, |ui| {
            // Room beside it for its bar only when it has one, so short ones keep their width.
            if !long {
                ui.spacing_mut().scroll.floating_allocated_width = 0.0;
            }
            // Over a line or two, a thumb as long as elsewhere would run past their end.
            let thumb = &mut ui.spacing_mut().scroll.handle_min_length;
            *thumb = thumb.min(most / 2.0);
            // A fade as tall as the only line would dim its words; the bar says there is more.
            if tight {
                ui.spacing_mut().scroll.fade.strength = 0.0;
            }
            egui::ScrollArea::vertical()
                .named(tr("What is asked"))
                .id_salt("what is asked")
                .min_scrolled_height(0.0)
                .max_height(most)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if by != 0.0 {
                        ui.scroll_with_delta(Vec2::new(0.0, by));
                    }
                    let details = what_is_asked(ui, p, asked, Words { title: &title, cut, subject: what.as_deref(), tight }, t);
                    if let Some((id, _)) = details {
                        ui.data_mut(|d| d.insert_temp(details_id, id));
                    }
                    (bring_focus_into_view(ui), details.map_or(0.0, |(_, grow)| grow))
                })
        });
        let (focused, grow) = area.inner;
        // egui gives the viewport from before it shrank to a shorter content.
        let full = area.content_size.y + grow;
        scrolling = Some(full.min(most));
        cuts.grow += full.min(most) - area.content_size.y.min(area.inner_rect.height());
        if focused {
            *reached = Some(area.inner_rect);
        }
        let now_long = full > most + 0.5;
        if now_long != long {
            ui.data_mut(|d| d.insert_temp(long_id, now_long));
            ui.ctx().request_discard("what an approval asks no longer fits, or fits again");
        }
        if !tight {
            ui.add_space(theme::space::XS);
            risk_line(ui, asked.risk(), t);
            ui.add_space(theme::space::SM);
        }
        if sending {
            ui.label(RichText::new(tr("Sending your answer…")).color(t.text_dim));
            ui.disable();
        }
        if just_shown(ui, open_id.with("choices"), place) {
            ui.disable();
        }
        out = if tight { small_choices(ui, r) } else { choices(ui, r) };
        cuts.push(ui.min_rect().bottom());
    });
    // What the entry takes besides the part that scrolls, for the next frame's share of the room.
    if let Some(body) = scrolling.filter(|_| open) {
        let now = ui.min_rect().height() + cuts.grow - grown - body;
        if fixed.is_none_or(|f| (f - now).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(fixed_id, now));
            ui.ctx().request_discard("an approval's title, risk and choices changed height");
        }
    }
    out
}

/// How long a request's choices stay off once they show, or move to another place in the list, in
/// seconds: the second click of a double click, or one aimed at the request that was there a moment
/// before, falls on them within it and answers nothing.
const CHOICE_GUARD: f64 = 0.5;

/// Whether the choices kept under `id`, at `place` in the list, have shown there for less than
/// [`CHOICE_GUARD`]. Call on every frame they are drawn.
fn just_shown(ui: &Ui, id: egui::Id, place: usize) -> bool {
    let (now, frame) = (ui.input(|i| i.time), ui.ctx().cumulative_frame_nr());
    let before: Option<(f64, u64, usize)> = ui.data(|d| d.get_temp(id));
    let since = before.filter(|(_, drawn, at)| *at == place && frame <= drawn + 1).map_or(now, |(since, ..)| since);
    ui.data_mut(|d| d.insert_temp(id, (since, frame, place)));
    let left = CHOICE_GUARD - (now - since);
    if left > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left > 0.0
}

/// How far Up, Down, Page Up and Page Down move what scrolls `page` high while `id` has the
/// keyboard, which keeps those keys to itself then; Tab goes on as usual.
fn scroll_keys(ui: &Ui, id: egui::Id, page: f32) -> f32 {
    ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
    let pressed = |back, on| ui.input(|i| f32::from(i8::from(i.key_pressed(back)) - i8::from(i.key_pressed(on))));
    pressed(egui::Key::ArrowUp, egui::Key::ArrowDown) * theme::leading(theme::BODY) + pressed(egui::Key::PageUp, egui::Key::PageDown) * page * 0.9
}

/// What [`what_is_asked`] shows besides the request itself.
struct Words<'a> {
    title: &'a str,
    /// The title was cut short over it, so it is said whole here.
    cut: bool,
    /// The exact command, file or address.
    subject: Option<&'a str>,
    tight: bool,
}

/// What an approval asks, whole: what exactly, everything else the request says, what it does, and
/// where there is no height for it under this, its risk. Returns its Details disclosure, if any, and
/// how much taller all of it will be once that has opened or folded.
fn what_is_asked(ui: &mut Ui, p: &Pending, asked: Asked, w: Words, t: &Tokens) -> Option<(egui::Id, f32)> {
    ui.set_width(ui.available_width());
    let code = |ui: &mut Ui, text: &str| {
        egui::Frame::new().fill(t.code_bg).stroke(egui::Stroke::new(1.0, t.card_border)).corner_radius(t.r_sm()).inner_margin(theme::pad::CHIP).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(text).font(theme::mono(theme::CODE)).color(t.text)).wrap());
            },
        );
    };
    if w.cut {
        ui.add(egui::Label::new(RichText::new(w.title).color(t.text)).wrap());
    }
    if let Some(what) = w.subject {
        if w.tight {
            // One line of height: the words, without a box around them.
            ui.add(egui::Label::new(RichText::new(what).font(theme::mono(theme::CODE)).color(t.text)).wrap());
        } else {
            ui.add_space(theme::space::XS);
            code(ui, what);
        }
    }
    // Everything else the request says, so nothing is allowed on less than its card shows: plain
    // words as they are, an action's whole input under Details.
    let mut details = None;
    match body(&p.request) {
        Body::Nothing => {}
        Body::Words(words) => {
            ui.add_space(theme::space::XS);
            ui.add(egui::Label::new(RichText::new(words).color(t.text)).wrap());
        }
        Body::Details(input) => {
            if w.tight {
                // As tall as the line there is room for.
                ui.spacing_mut().interact_size.y = least_body(true);
                ui.spacing_mut().button_padding.y = 0.0;
            } else {
                ui.add_space(theme::space::XS);
            }
            let header = egui::CollapsingHeader::new(RichText::new(tr("Details")).color(t.text_dim).size(theme::SMALL))
                .id_salt(("needs-you details", &p.id))
                .icon(widgets::disclosure_icon)
                .show_unindented(ui, |ui| {
                    code(ui, input);
                    ui.min_rect().height()
                });
            let head = &header.header_response;
            let folded = head.rect.bottom();
            let opened = header.body_returned.map_or(folded, |body| folded + ui.spacing().item_spacing.y + body);
            let open = egui::collapsing_header::CollapsingState::load(ui.ctx(), head.id).is_some_and(|s| s.is_open());
            let grow = if open { opened } else { folded } - ui.min_rect().bottom();
            // egui's header shows no keyboard focus of its own; named with the request, so
            // each approval's Details can be told apart.
            widgets::focus_ring(ui, head, head.rect);
            let name = trf("Details: {request}", &[("request", w.title)]);
            ui.ctx().accesskit_node_builder(head.id, |n| n.set_label(name));
            follow_unfolding(ui, head.rect, head.id, (open, header.openness), head.clicked(), ui.spacing().item_spacing.y);
            details = Some((head.id, grow));
        }
    }
    ui.add_space(theme::space::XS);
    ui.add(egui::Label::new(RichText::new(asked.sentence()).color(t.text)).wrap());
    if w.tight {
        risk_line(ui, asked.risk(), t);
    }
    details
}

/// A question's answers, the same wherever it's answered: its choices, and the words it asks for
/// when it takes them (Enter in the field, or Send, sends them; nothing else is answered).
pub fn question_controls(ui: &mut Ui, r: &Request, text: &mut String) -> Option<(String, Answer, String)> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        for c in &r.choices {
            out = answer_button(ui, r, c).or(out.take());
        }
    });
    if r.allow_text {
        ui.add_space(theme::space::XS);
        out = answer_field(ui, r, text).or(out);
    }
    out
}

/// The button of the choice `c` of a question, and the answer when it was pressed.
pub(crate) fn answer_button(ui: &mut Ui, r: &Request, c: &str) -> Option<(String, Answer, String)> {
    let pressed = widgets::secondary(ui, None, c).clicked();
    pressed.then(|| (r.id.clone(), Answer { choice: Some(c.to_string()), ..Default::default() }, c.to_string()))
}

/// The field a question is answered in with the person's own `text`, and its Send; the answer when it
/// was sent.
pub(crate) fn answer_field(ui: &mut Ui, r: &Request, text: &mut String) -> Option<(String, Answer, String)> {
    let mut out = None;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 120.0;
        let resp = ui.add(widgets::field(ui, text, "Or type your answer…").desired_width(w));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !text.trim().is_empty();
        if (widgets::primary_icon(ui, Some(crate::icons::Meaning::Send.icon()), "Send", ready).clicked() || enter) && ready {
            let v = text.trim().to_string();
            out = Some((r.id.clone(), Answer { text: Some(v.clone()), ..Default::default() }, v));
        }
    });
    out
}

/// A waiting request's place in the feed while "Needs you" holds it: one row with its icon, its
/// title and that it waits for an answer below, so its choices are on screen only once.
/// Activating it (click, Enter, Space) is the caller's to act on: the keyboard goes to its entry.
pub fn feed_row(ui: &mut Ui, title: &str, approval: bool) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let icon = theme::icon::MD;
    let gap = theme::space::SM;
    let pad = theme::space::SM;
    let waiting = tr("waiting for your answer below");
    let mut job = egui::text::LayoutJob::default();
    job.append(title, 0.0, egui::TextFormat { font_id: theme::semibold(theme::BODY), color: t.text, ..Default::default() });
    job.append(
        &waiting,
        gap,
        egui::TextFormat { font_id: egui::FontId::proportional(theme::SMALL), color: t.text_dim, valign: egui::Align::Center, ..Default::default() },
    );
    job.wrap.max_width = (ui.available_width() - icon - gap - pad * 2.0).max(0.0);
    let galley = ui.painter().layout_job(job);
    let height = galley.size().y.max(icon) + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let first_row = galley.rows.first().map_or(icon, |r| r.height());
    let resp = feed_row_frame(ui, resp, rect, first_row, title, approval);
    ui.painter().galley(egui::pos2(rect.left() + pad + icon + gap, rect.top() + pad), galley, t.text);
    resp
}

/// Everything of [`feed_row`] but its words, whose first line is `first_row` high.
pub(crate) fn feed_row_frame(ui: &Ui, resp: egui::Response, rect: Rect, first_row: f32, title: &str, approval: bool) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let colour = if approval { t.warning } else { t.accent };
    let (icon, pad) = (theme::icon::MD, theme::space::SM);
    let h = widgets::hover_t(ui, &resp);
    ui.painter().rect_filled(rect, t.r_lg(), theme::mix(t.card, t.hover, h));
    ui.painter().rect_stroke(rect, t.r_lg(), egui::Stroke::new(1.0, colour), egui::StrokeKind::Inside);
    let at = egui::pos2(rect.left() + pad, rect.top() + pad + (first_row - icon).max(0.0) / 2.0);
    icons::paint(ui, Rect::from_min_size(at, Vec2::splat(icon)), if approval { Meaning::Approval.icon() } else { Meaning::Question.icon() }, icon, colour);
    widgets::focus_ring(ui, &resp, rect);
    let name = format!("{title}: {}", tr("waiting for your answer below"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The builder's open questions as one quiet line ("3 open questions") that opens in place
/// ([`Motion::Fold`]) to the list: the first few, the rest behind "Show n more", each with
/// "Answer" and "You decide", which write a note into the prompt box for the person to send.
/// `focus`: the keyboard was asked to come to the line. `tight`: small controls and slim gaps.
/// Returns the words to add.
fn unknowns(ui: &mut Ui, root: &std::path::Path, questions: &[String], focus: bool, tight: bool, cuts: &mut Ends, t: &Tokens) -> Option<String> {
    let open_id = unknowns_open_id(root);
    let open = unknowns_open(ui.ctx(), root);
    let words = if questions.len() == 1 { tr("1 open question") } else { trf("{n} open questions", &[("n", &questions.len().to_string())]) };
    let (head, _) = disclosure(ui, &words, open, Line::Quiet(Some(Meaning::Question.icon())), t);
    if focus {
        head.request_focus();
        head.scroll_to_me(None);
    }
    if head.clicked() {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
        // Opened where it doesn't all fit: the list comes into view under its line, and what
        // was above scrolls up.
        if !open {
            head.scroll_to_me(Some(egui::Align::TOP));
        }
    }
    let open = unknowns_open(ui.ctx(), root);
    let mut out = None;
    cuts.push(head.rect.bottom());
    cuts.fold(ui, open_id, open, |ui, cuts| out = unknown_list(ui, root, questions, tight, cuts, t));
    out
}

fn unknowns_open_id(root: &std::path::Path) -> egui::Id {
    key(root, "unknowns-open")
}

/// Whether the open questions' line is open.
fn unknowns_open(ctx: &egui::Context, root: &std::path::Path) -> bool {
    ctx.data(|d| d.get_temp::<bool>(unknowns_open_id(root))).unwrap_or(false)
}

/// The open questions themselves, each with "Answer" and "You decide": their numbers in a column of
/// their own, right-aligned, and everything else on one edge beside it, the edge of the words of
/// the line above. `cuts`: where each row ends, so the region can end on a whole row.
fn unknown_list(ui: &mut Ui, root: &std::path::Path, questions: &[String], tight: bool, cuts: &mut Ends, t: &Tokens) -> Option<String> {
    if !tight {
        ui.add_space(theme::space::XS);
    }
    let widest = (1..=questions.len()).map(|n| number(ui, n, t).size().x).fold(0.0, f32::max);
    let gap = theme::space::SM;
    let mut column = ui.available_rect_before_wrap();
    column.min.x += (widest + gap).max(QUIET_LEAD);
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
        ui.spacing_mut().item_spacing.y = if tight { theme::space::XXS } else { theme::space::XS };
        numbered_questions(ui, root, questions, column.left() - gap, tight, cuts, t)
    })
    .inner
}

/// An open question's number, on the same line height as its words.
fn number(ui: &Ui, n: usize, t: &Tokens) -> std::sync::Arc<egui::Galley> {
    let words = RichText::new(format!("{n}.")).line_height(Some(theme::leading(theme::BODY))).color(t.text_dim);
    egui::WidgetText::from(words).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body)
}

/// [`unknown_list`]'s rows, in `ui`'s column; their numbers end at `numbers_right`, left of it.
fn numbered_questions(
    ui: &mut Ui,
    root: &std::path::Path,
    questions: &[String],
    numbers_right: f32,
    tight: bool,
    cuts: &mut Ends,
    t: &Tokens,
) -> Option<String> {
    const SHOWN: usize = 5;
    let mut out = None;
    let size = if tight { theme::ControlSize::Small } else { theme::ControlSize::Medium };
    // Without their icons where the two don't fit on one line with them.
    let answer_button = |icon| widgets::Button::new(widgets::ButtonKind::Secondary, "Answer").icon(icon).size(size);
    let decide_button = |icon| widgets::Button::new(widgets::ButtonKind::Secondary, "You decide").icon(icon).size(size);
    let (pencil, builder) = (Some("pencil"), Some(Meaning::BuilderDecides.icon()));
    let both = answer_button(pencil).width(ui) + ui.spacing().item_spacing.x + decide_button(builder).width(ui);
    let (pencil, builder) = if tight && both > ui.available_width() { (None, None) } else { (pencil, builder) };
    let mut row = |ui: &mut Ui, i: usize, q: &String, cuts: &mut Ends| {
        // More room over a question than between it and its buttons, so they read as its own.
        if i > 0 {
            ui.add_space(theme::space::MD);
        }
        ui.push_id(("open question", i), |ui| {
            let words = ui.add(egui::Label::new(RichText::new(q).line_height(Some(theme::leading(theme::BODY))).color(t.text)).wrap());
            // With no height for the whole first question, the region ends on a line of its words.
            if i == 0 {
                let line = theme::leading(theme::BODY);
                for n in 1..=(words.rect.height() / line).round() as usize {
                    cuts.push(words.rect.top() + n as f32 * line);
                }
            }
            let number = number(ui, i + 1, t);
            ui.painter().galley(egui::pos2(numbers_right - number.size().x, words.rect.top()), number, t.text_dim);
            // The number is only painted, so it is said with the question. Screen readers name plain
            // text by its value.
            let name = trf("Question {i} of {n}: {q}", &[("i", &(i + 1).to_string()), ("n", &questions.len().to_string()), ("q", q)]);
            ui.ctx().accesskit_node_builder(words.id, |n| {
                n.set_label(name.clone());
                n.set_value(name);
            });
            ui.horizontal_wrapped(|ui| {
                // Named by the question too, so each one's buttons can be told apart.
                let answer = ui.add(answer_button(pencil));
                ui.ctx().accesskit_node_builder(answer.id, |n| n.set_label(trf("Answer: {q}", &[("q", q)])));
                if answer.clicked() {
                    // Ends in a space, so the answer is typed after it.
                    out = Some(format!("{} ", trf("About the open question “{q}”:", &[("q", q)])));
                }
                // The engine has no command to leave one question to the builder: this writes the
                // note asking it to, for the person to send, and says so.
                let hint = tr("Writes a note to the builder in the box below; send it when ready.");
                let decide = ui.add(decide_button(builder));
                ui.ctx().accesskit_node_builder(decide.id, |n| {
                    n.set_label(trf("You decide: {q}", &[("q", q)]));
                    n.set_description(hint.clone());
                });
                if decide.tip(&hint).clicked() {
                    out = Some(trf("About the open question “{q}”: decide it yourself, and tell me what you chose.", &[("q", q)]));
                }
            });
        });
        cuts.push(ui.min_rect().bottom());
    };
    let (first, rest) = questions.split_at(questions.len().min(SHOWN));
    for (i, q) in first.iter().enumerate() {
        row(ui, i, q, cuts);
    }
    ui.add_space(theme::space::SM);
    if !rest.is_empty() {
        // The rest unfold in place (#3104), each project's on its own. A disclosure, so screen
        // readers hear whether it is open; its words say what a click does next.
        let id = key(root, "open-questions");
        let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let label = if open { tr("Show fewer") } else { trf("Show {n} more", &[("n", &rest.len().to_string())]) };
        let (head, _) = disclosure(ui, &label, open, Line::Quiet(None), t);
        cuts.push(head.rect.bottom());
        if head.clicked() {
            ui.data_mut(|d| d.insert_temp(id, !open));
            ui.ctx().request_repaint();
        }
        cuts.fold(ui, id, open, |ui, cuts| {
            for (i, q) in rest.iter().enumerate() {
                row(ui, SHOWN + i, q, cuts);
            }
            ui.add_space(theme::space::SM);
        });
    }
    ui.add(
        egui::Label::new(
            RichText::new(tr("Answer and You decide write into your message; nothing is sent until you send it.")).size(theme::SMALL).color(t.text_dim),
        )
        .wrap(),
    );
    out
}

/// The requests lined up for after the build as one quiet line, "Queued (n)", that opens in place
/// to the list: each one's first line (the whole request in its tooltip and its name), with Edit
/// and Remove. When the person's wait for them, why, and "Send now", stay under the line, open or
/// not. One an AI added is a suggestion: the line counts it, its row says so and has its own "Send
/// now", and with nothing else queued the list starts open, so its words are read before it is
/// sent. `focus`: the keyboard was asked to come to the line. `tight`: when they run is said under
/// the list, so the line and a row show together.
fn queued_requests(ui: &mut Ui, root: &std::path::Path, q: &Queued, focus: bool, tight: bool, cuts: &mut Ends, t: &Tokens) -> QueuedOut {
    let mut out = QueuedOut::default();
    let open_id = queue_open_id(root);
    let own = craft_anything_engine::workspace::follow_ups::first_of_person(q.items);
    let suggested = q.items.iter().filter(|f| !f.added_by.is_person()).count();
    let open = queue_open(ui.ctx(), root, q.items);
    let n = q.items.len().to_string();
    let words = if suggested == 0 {
        trf("Queued ({n})", &[("n", &n)])
    } else {
        trf("Queued ({n}), suggested by an AI: {suggested}", &[("n", &n), ("suggested", &suggested.to_string())])
    };
    let (head, _) = disclosure(ui, &words, open, Line::Quiet(Some(Meaning::Queue.icon())), t);
    if focus {
        head.request_focus();
        head.scroll_to_me(None);
    }
    if head.clicked() {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
        if !open {
            head.scroll_to_me(Some(egui::Align::TOP));
        }
    }
    cuts.push(head.rect.bottom());
    if let Some(why) = q.error {
        ui.add(egui::Label::new(RichText::new(trf("The queued requests couldn't be read: {why}", &[("why", why)])).size(theme::SMALL).color(t.text)).wrap());
        cuts.push(ui.min_rect().bottom());
    }
    if let (Some(why), Some(first)) = (&q.held, own) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(why).size(theme::SMALL).color(t.text_dim));
            if send_now(ui, first, q) {
                out.send_now = Some(first.id);
            }
        });
        cuts.push(ui.min_rect().bottom());
    }
    let open = queue_open(ui.ctx(), root, q.items);
    let when_they_run = |ui: &mut Ui| {
        if q.held.is_none() && own.is_some() {
            let when = if suggested == 0 {
                tr("They run one at a time, the first when this build finishes.")
            } else {
                tr("Yours run one at a time, the first when this build finishes.")
            };
            ui.add(egui::Label::new(RichText::new(when).size(theme::SMALL).color(t.text_dim)).wrap());
            ui.add_space(theme::space::XS);
        }
    };
    cuts.fold(ui, open_id, open, |ui, cuts| {
        if !tight {
            ui.add_space(theme::space::XS);
            when_they_run(ui);
        }
        for item in q.items {
            ui.push_id(("queued request", item.id), |ui| queued_row(ui, item, q, &mut out, t));
            cuts.push(ui.min_rect().bottom());
        }
        if tight {
            when_they_run(ui);
        }
    });
    out
}

fn queue_open_id(root: &std::path::Path) -> egui::Id {
    key(root, "queued-open")
}

/// Whether the queued requests' line is open: from the start when an AI added all of them.
fn queue_open(ctx: &egui::Context, root: &std::path::Path, items: &[craft_anything_engine::workspace::follow_ups::FollowUp]) -> bool {
    let only_suggested = !items.is_empty() && items.iter().all(|f| !f.added_by.is_person());
    ctx.data(|d| d.get_temp::<bool>(queue_open_id(root))).unwrap_or(only_suggested)
}

/// "Send now" for a queued request, saying which one it starts. Whether it was pressed.
fn send_now(ui: &mut Ui, item: &craft_anything_engine::workspace::follow_ups::FollowUp, q: &Queued) -> bool {
    let send = ui.add_enabled(
        !q.changing,
        widgets::Button::new(widgets::ButtonKind::Secondary, "Send now").icon(Some(Meaning::Continue.icon())).size(theme::ControlSize::Small),
    );
    let request = [("request", crate::follow_ups::first_line(&item.text))];
    let hint = trf("Starts “{request}” now, as your next request.", &request);
    ui.ctx().accesskit_node_builder(send.id, |n| {
        // Each suggestion has its own, told apart by its request.
        if !item.added_by.is_person() {
            n.set_label(trf("Send now: {request}", &request));
        }
        n.set_description(hint.clone());
    });
    send.tip(&hint).clicked()
}

/// One queued request: its first line, cut to the room left of its buttons, then Edit and Remove.
/// One an AI added says so under them, with "Send now" once nothing is building.
fn queued_row(ui: &mut Ui, item: &craft_anything_engine::workspace::follow_ups::FollowUp, q: &Queued, out: &mut QueuedOut, t: &Tokens) {
    let size = theme::ControlSize::Small;
    let button = |label: &'static str| widgets::Button::new(widgets::ButtonKind::Secondary, label).size(size);
    let edit_ready = !q.box_full && !q.changing;
    let edit = button("Edit").icon(Some(Meaning::TakeBack.icon())).enabled(edit_ready);
    let remove = button("Remove").icon(Some(Meaning::Delete.icon())).enabled(!q.changing);
    let gap = ui.spacing().item_spacing.x;
    let first = crate::follow_ups::first_line(&item.text);
    let more = first.len() < item.text.trim().len();
    ui.horizontal(|ui| {
        let room = (ui.available_width() - edit.width(ui) - remove.width(ui) - gap * 3.0).max(0.0);
        let words = ui
            .allocate_ui_with_layout(Vec2::new(room, size.height()), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_width(room);
                let words = if more { format!("{first} …") } else { first.to_string() };
                ui.add(CutLabel::new(RichText::new(words).color(t.text)).sense(Sense::hover()).bare())
            })
            .inner;
        // The whole request, as written: in the tooltip and in its name, which says who added it
        // when that wasn't the person.
        let whole = if item.added_by.is_person() { item.text.clone() } else { trf("Suggested by an AI: {request}", &[("request", &item.text)]) };
        // Screen readers name plain text by its value, so the whole request goes there too.
        ui.ctx().accesskit_node_builder(words.id, |n| {
            n.set_label(whole.clone());
            n.set_value(whole);
        });
        words.tip(&item.text);
        let edit = ui.add(edit);
        let name = trf("Edit: {request}", &[("request", first)]);
        let hint = if q.box_full {
            tr("Empty the prompt box first, so nothing in it is lost.")
        } else {
            tr("Puts it back in the prompt box to change, and takes it off the queue.")
        };
        let described = hint.clone();
        ui.ctx().accesskit_node_builder(edit.id, |n| {
            n.set_label(name);
            n.set_description(described);
        });
        let edit = edit.tip(hint);
        if edit.clicked() && edit_ready {
            out.edit = Some(item.id);
        }
        let remove = ui.add(remove);
        let name = trf("Remove: {request}", &[("request", first)]);
        ui.ctx().accesskit_node_builder(remove.id, |n| n.set_label(name));
        if remove.tip(tr("Takes it off the queue; it won't run.")).clicked() && !q.changing {
            out.remove = Some(item.id);
        }
    });
    if !item.added_by.is_person() {
        ui.horizontal_wrapped(|ui| {
            icons::show(ui, Meaning::Suggestion.icon(), theme::icon::SM, t.text_dim);
            let who = tr("Suggested by the builder or another program. It runs only if you send it.");
            ui.label(RichText::new(who).size(theme::SMALL).color(t.text_dim));
            if q.held.is_some() && send_now(ui, item, q) {
                out.send_now = Some(item.id);
            }
        });
    }
}

/// The risk as an icon and its words, or that there is none to give.
fn risk_line(ui: &mut Ui, risk: Option<Risk>, t: &Tokens) {
    ui.horizontal_wrapped(|ui| match risk {
        Some(r) => {
            icons::show(ui, r.icon(), theme::icon::MD, r.colour(t));
            ui.label(RichText::new(r.words()).font(theme::semibold(theme::SMALL)).color(t.text));
        }
        None => {
            icons::show(ui, Meaning::Question.icon(), theme::icon::MD, t.text_dim);
            ui.add(
                egui::Label::new(
                    RichText::new(tr("No risk level: Craft Anything has no rule to judge this kind of request by.")).size(theme::SMALL).color(t.text_dim),
                )
                .wrap(),
            );
        }
    });
}

/// How a [`disclosure`]'s words look.
#[derive(Clone, Copy)]
enum Line<'a> {
    /// A request's title.
    Title,
    /// The same on one line, cut short where it is too long, with slim room around it.
    Tight,
    /// Smaller, dimmer words after this icon, if any, for what isn't urgent (the open questions,
    /// the queued requests).
    Quiet(Option<&'a str>),
}

/// Where a quiet [`disclosure`]'s words start, past its chevron and its icon.
const QUIET_LEAD: f32 = (theme::icon::SM + theme::space::SM) * 2.0;

/// A wrapping disclosure: a chevron and the words, the whole row one control that says whether
/// it is open (egui's own header never wraps its title). Also returns whether its words were cut
/// short; its name and tooltip then have them whole.
fn disclosure(ui: &mut Ui, text: &str, open: bool, line: Line, t: &Tokens) -> (egui::Response, bool) {
    let icon = theme::icon::SM;
    let gap = theme::space::SM;
    let quiet = if let Line::Quiet(icon) = line { icon } else { None };
    let lead = if quiet.is_some() { icon + gap } else { 0.0 };
    let wrap = (ui.available_width() - icon - gap - lead).max(0.0);
    let (font, colour, mode, pad) = match line {
        Line::Title => (theme::semibold(theme::BODY), t.text, egui::TextWrapMode::Wrap, theme::space::XS),
        Line::Tight => (theme::semibold(theme::SMALL), t.text, egui::TextWrapMode::Truncate, theme::space::XXS),
        Line::Quiet(_) => (egui::FontId::proportional(theme::SMALL), t.text_dim, egui::TextWrapMode::Wrap, theme::space::XS),
    };
    let galley = egui::WidgetText::from(RichText::new(text).font(font)).into_galley(ui, Some(mode), wrap, egui::TextStyle::Body);
    let cut = galley.elided;
    let height = galley.size().y.max(icon) + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let h = widgets::hover_t(ui, &resp);
    if h > 0.0 {
        ui.painter().rect_filled(rect, t.r_sm(), theme::mix(Color32::TRANSPARENT, t.hover, h));
    }
    let chevron =
        Rect::from_min_size(egui::pos2(rect.left(), rect.top() + pad + (galley.rows.first().map_or(icon, |r| r.height()) - icon) / 2.0), Vec2::splat(icon));
    icons::paint(ui, chevron, if open { "chevron-down" } else { "chevron-right" }, icon, t.text_dim);
    if let Some(lead) = quiet {
        icons::paint(ui, chevron.translate(Vec2::new(icon + gap, 0.0)), lead, icon, t.text_dim);
    }
    ui.painter().galley(egui::pos2(rect.left() + icon + gap + lead, rect.top() + pad), galley, colour);
    widgets::focus_ring(ui, &resp, rect);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, ui.is_enabled(), text));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    (if cut { resp.tip(text) } else { resp }, cut)
}

/// The step the plan is on: the one it's doing, else the first not done.
fn current(steps: &[PlanStep], running: bool) -> Option<&PlanStep> {
    let status = |s: &PlanStep| crate::project::plan_status_shown(s.status, running);
    steps.iter().find(|s| status(s) == PlanStatus::Doing).or_else(|| steps.iter().find(|s| status(s) != PlanStatus::Done))
}

/// The plan as one line: its steps as segments, how many are done and the words of the one it's
/// on; the line opens the whole plan, which scrolls past `most` points, and closes it again.
/// Returns whether its fold control (shown between builds) was pressed.
fn plan_line(ui: &mut Ui, root: &std::path::Path, p: &Plan, most: f32, cuts: &mut Ends, t: &Tokens) -> bool {
    let open_id = key(root, "plan-open");
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let mut fold = false;
    let line = ui.horizontal(|ui| {
        // The fold control goes first, from the right, so the line takes what's left.
        let fold_w = if p.running { 0.0 } else { theme::ControlSize::Small.height() + ui.spacing().item_spacing.x };
        let width = (ui.available_width() - fold_w).max(0.0);
        let resp = plan_row(ui, width, open, p, t);
        if !p.running && icons::button(ui, Meaning::Fold.icon(), theme::ControlSize::Small, false, &tr("Fold the plan")).clicked() {
            fold = true;
        }
        resp
    });
    if line.inner.clicked() {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
    }
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    cuts.push(line.response.rect.bottom());
    if most.is_infinite() {
        let how = (open, openness(ui.ctx(), open_id, open));
        follow_unfolding(ui, line.response.rect, open_id, how, line.inner.clicked(), ui.spacing().item_spacing.y);
    }
    cuts.fold(ui, open_id, open, |ui, cuts| {
        ui.add_space(theme::space::XS);
        // With no height of their own they scroll with the rest of the region.
        if most.is_infinite() {
            for step in p.steps {
                crate::project::plan_steps(ui, std::slice::from_ref(step), t, p.running);
                cuts.push(ui.min_rect().bottom());
            }
            return;
        }
        let most = (most - theme::space::MD).max(0.0);
        with_height(ui, most, |ui| {
            egui::ScrollArea::vertical()
                .named(tr("Plan"))
                .id_salt("plan steps")
                .min_scrolled_height(0.0)
                .max_height(most)
                .auto_shrink([false, true])
                .show(ui, |ui| crate::project::plan_steps(ui, p.steps, t, p.running));
        });
    });
    fold
}

/// The plan's one line, drawn as one control `width` wide.
fn plan_row(ui: &mut Ui, width: f32, open: bool, p: &Plan, t: &Tokens) -> egui::Response {
    let done = p.steps.iter().filter(|s| s.status == PlanStatus::Done).count();
    let count = trf("{done} of {all} done", &[("done", &done.to_string()), ("all", &p.steps.len().to_string())]);
    let now = current(p.steps, p.running).map(|s| if s.doing.is_empty() { s.text.as_str() } else { s.doing.as_str() }).unwrap_or_default();
    let name = if now.is_empty() { trf("Plan: {count}", &[("count", &count)]) } else { trf("Plan: {count}. {now}", &[("count", &count), ("now", now)]) };
    let icon = theme::icon::SM;
    let gap = theme::space::SM;
    let font = egui::FontId::proportional(theme::SMALL);
    let label = widgets::label_galley(ui, &tr("Plan"), theme::SMALL, t.text_dim);
    let counted = ui.painter().layout_no_wrap(count, theme::mono(theme::CODE), t.text_dim);
    let segment = Vec2::new(theme::space::LG, theme::space::XS);
    let bar = (segment.x + theme::space::XXS) * p.steps.len() as f32;
    let height = label.size().y.max(icon).max(widgets::control_height() - theme::space::SM);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let h = widgets::hover_t(ui, &resp);
    if h > 0.0 {
        ui.painter().rect_filled(rect, t.r_sm(), theme::mix(Color32::TRANSPARENT, t.hover, h));
    }
    let mid = rect.center().y;
    let mut x = rect.left();
    icons::paint(
        ui,
        Rect::from_min_size(egui::pos2(x, mid - icon / 2.0), Vec2::splat(icon)),
        if open { "chevron-down" } else { "chevron-right" },
        icon,
        t.text_dim,
    );
    x += icon + gap;
    let label_w = label.size().x;
    ui.painter().galley(egui::pos2(x, mid - label.size().y / 2.0), label, t.text_dim);
    x += label_w + gap;
    // The segments, as many as fit; then the count at the right end and the step's words between.
    let room = (rect.right() - x - counted.size().x - gap * 2.0).max(0.0);
    let bar = bar.min(room / 2.0);
    let each = (bar / p.steps.len().max(1) as f32 - theme::space::XXS).max(theme::space::XXS);
    for s in p.steps {
        let fill = match crate::project::plan_status_shown(s.status, p.running) {
            PlanStatus::Done => t.success,
            PlanStatus::Doing => t.accent,
            PlanStatus::Stopped => t.warning,
            PlanStatus::Todo => t.field_border,
        };
        if x + each > rect.right() - counted.size().x - gap {
            break;
        }
        ui.painter().rect_filled(Rect::from_min_size(egui::pos2(x, mid - segment.y / 2.0), Vec2::new(each, segment.y)), t.r_sm(), fill);
        x += each + theme::space::XXS;
    }
    x += gap;
    let words_w = (rect.right() - counted.size().x - gap - x).max(0.0);
    if !now.is_empty() && words_w > 0.0 {
        let words = egui::WidgetText::from(RichText::new(now).font(font).color(t.text)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            words_w,
            egui::TextStyle::Body,
        );
        ui.painter().galley(egui::pos2(x, mid - words.size().y / 2.0), words, t.text);
    }
    ui.painter().galley(egui::pos2(rect.right() - counted.size().x, mid - counted.size().y / 2.0), counted, t.text_dim);
    widgets::focus_ring(ui, &resp, rect);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, &name));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).tip(Tip::titled(if open { tr("Hide the plan") } else { tr("Show the whole plan") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approval(action: Option<&str>) -> Request {
        Request {
            id: "1".into(),
            kind: RequestKind::Approval,
            title: "T".into(),
            detail: String::new(),
            choices: vec![],
            allow_text: false,
            action: action.map(Into::into),
            created_ms: 0,
        }
    }

    /// Each kind with a short way to say it gets its short title; one without (the spending
    /// limit, a tool with no rule), or with nothing exact to show under it, keeps the full question.
    #[test]
    fn an_approval_has_a_short_title_by_kind_and_its_full_question_otherwise() {
        let none = |_: &str| None;
        let consent = |id: &str| (id == "adb_install").then_some(Effects::MUTATES_DEVICE);
        let with = |action: Option<&str>, detail: &str| Request { detail: detail.into(), title: "Run a command: `curl x`".into(), ..approval(action) };
        let input = serde_json::json!({ "command": "curl x" }).to_string();
        let cases: &[(Option<&str>, &str)] = &[
            (Some("web"), "Read from the web?"),
            (Some("Read"), "Read files outside the project?"),
            (Some("bash:curl"), "Run a command?"),
            (Some("edit-outside"), "Change a file outside the project?"),
            (Some("publish"), "Publish or push something?"),
            (Some("delete_outside"), "Delete something outside the project?"),
            (Some("system"), "Change the system?"),
            (Some("tool:adb_install"), "Change a connected device?"),
        ];
        for (action, short) in cases {
            let r = with(*action, &input);
            assert_eq!(title(&r, Asked::of(&r, consent)), *short, "{action:?}");
        }
        for r in [with(None, &input), with(Some("other_tools"), &input), with(Some("assets:over-budget"), &input), with(Some("bash:curl"), "")] {
            assert_eq!(title(&r, Asked::of(&r, none)), question(&r), "{:?} keeps its question", r.action);
        }
    }

    /// Every kind of approval the engine posts gets the level its facts support, and one it
    /// doesn't know gets none.
    #[test]
    fn each_kind_of_request_maps_to_its_stated_risk_and_an_unknown_one_to_none() {
        let consent = |id: &str| match id {
            "process_capture" => Some(Effects::EXECUTES_FOREIGN_CODE | Effects::LAUNCHES_PROCESS),
            "adb_install" => Some(Effects::MUTATES_DEVICE),
            "plain_read" => Some(Effects::READ_ONLY),
            _ => None,
        };
        let cases: &[(Option<&str>, Asked, Option<Risk>)] = &[
            (Some("web"), Asked::ReadWeb, Some(Risk::Low)),
            (Some("Read"), Asked::ReadOutside, Some(Risk::Medium)),
            (Some("Grep"), Asked::ReadOutside, Some(Risk::Medium)),
            (Some("bash:curl"), Asked::Command, Some(Risk::Medium)),
            (Some("commands"), Asked::Command, Some(Risk::Medium)),
            (Some("edit-outside"), Asked::ChangeOutside, Some(Risk::Medium)),
            (Some("outside_files"), Asked::ChangeOutside, Some(Risk::Medium)),
            (Some("publish"), Asked::Publish, Some(Risk::High)),
            (Some("delete_outside"), Asked::DeleteOutside, Some(Risk::High)),
            (Some("system"), Asked::System, Some(Risk::High)),
            (Some("tool:process_capture"), Asked::ForeignCode, Some(Risk::High)),
            (Some("tool:adb_install"), Asked::Device, Some(Risk::High)),
            (None, Asked::Spending, None),
            (Some("assets:over-budget"), Asked::AssetBudget, None),
            (Some("other_tools"), Asked::Other, None),
            (Some("tool:plain_read"), Asked::Other, None),
            (Some("tool:gone"), Asked::Other, None),
            (Some("Use NotebookRead"), Asked::Other, None),
            (Some("something-new"), Asked::Other, None),
        ];
        for (action, asked, risk) in cases {
            let got = Asked::of(&approval(*action), consent);
            assert_eq!((got, got.risk()), (*asked, *risk), "{action:?}");
        }
        // Every kind of action the engine has is read as one of ours, and only "no rule" has no level.
        for row in craft_anything_engine::workspace::ACTION_KINDS {
            let got = Asked::of(&approval(Some(row.name)), consent);
            assert_eq!(got.risk().is_none(), row.kind == ActionKind::OtherTools, "{}", row.name);
        }
    }

    /// The command, file or address asked about is read from the action's input, whichever it is.
    #[test]
    fn what_is_asked_comes_from_the_actions_input() {
        let with = |detail: &str| Request { detail: detail.into(), ..approval(Some("bash:curl")) };
        assert_eq!(subject(&with("{\n  \"command\": \"curl https://example.com\"\n}")).as_deref(), Some("curl https://example.com"));
        assert_eq!(subject(&with(r#"{"file_path": "/etc/hosts", "content": "x"}"#)).as_deref(), Some("/etc/hosts"));
        assert_eq!(subject(&with(r#"{"url": "https://example.com/a"}"#)).as_deref(), Some("https://example.com/a"));
        assert_eq!(subject(&with("The builder wants to keep spending.")), None, "plain words are no input");
        assert_eq!(subject(&with(r#"{"command": "  "}"#)), None);
    }

    /// What the details add to the subject: plain words as words, an input with more than its
    /// subject as Details, and nothing only when the subject already says it all.
    #[test]
    fn an_approvals_details_are_shown_unless_the_subject_says_them_all() {
        let with = |detail: &str| Request { detail: detail.into(), ..approval(None) };
        let words = "API keys have been billed $5.12. Allow to raise the limit to $10.00.";
        assert_eq!(body(&with(words)), Body::Words(words));
        assert_eq!(body(&with("42")), Body::Words("42"), "words that parse as a number are words");
        let write = serde_json::to_string_pretty(&serde_json::json!({ "file_path": "/etc/hosts", "content": "1.2.3.4 x" })).unwrap_or_default();
        assert_eq!(body(&with(&write)), Body::Details(write.as_str()));
        let edit = r#"{"file_path": "/etc/hosts", "old_string": "a", "new_string": "b"}"#;
        assert_eq!(body(&with(edit)), Body::Details(edit));
        assert_eq!(body(&with("{\n  \"command\": \"curl x\"\n}")), Body::Nothing, "the command alone is its subject");
        assert_eq!(body(&with("")), Body::Nothing);
    }

    /// The oldest approval comes first, an answered one or a question isn't pending.
    #[test]
    fn what_waits_is_the_unanswered_approvals_then_questions_each_oldest_first() {
        let ask = |id: &str, kind, at, answer: Option<&str>| FeedItem::Ask {
            request: Request { id: id.into(), kind, created_ms: at, ..approval(Some("web")) },
            answer: answer.map(Into::into),
            submission: None,
        };
        let feed: Feed = vec![
            ask("late", RequestKind::Approval, 20, None),
            ask("done", RequestKind::Approval, 5, Some("Allowed once")),
            ask("question", RequestKind::Question, 1, None),
            ask("answered question", RequestKind::Question, 0, Some("Blue")),
            ask("early", RequestKind::Approval, 10, None),
            ask("later question", RequestKind::Question, 30, None),
        ]
        .into();
        let ids: Vec<String> = pending(&feed).into_iter().map(|p| p.request.id).collect();
        // An approval holds the build, so it comes before an older question.
        assert_eq!(ids, ["early", "late", "question", "later question"]);
    }
}

/// The region on the project page, driven as a person drives it: by keyboard, at the smallest
/// window and 200%, in both modes and themes. In the crate, to see which answers were sent.
#[cfg(test)]
pub(crate) mod page_tests {
    use super::*;
    use crate::CraftApp;
    use craft_anything_engine::Mode;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    const NAME: &str = "Needs you";

    /// The demo project: a finished build whose last item is an approval of `curl`, still open.
    fn page(size: (f32, f32), zoom: f32, mode: Mode, setup: impl FnOnce(&mut CraftApp) + 'static) -> Harness<'static, CraftApp> {
        let mut h = Harness::builder().with_size(egui::vec2(size.0, size.1)).with_max_steps(32).build_eframe(move |cc| {
            CraftApp::setup_context(&cc.egui_ctx);
            let mut a = crate::demo::app(crate::demo::engine(mode, true));
            crate::demo::fill_project(&mut a);
            setup(&mut a);
            a
        });
        h.ctx.set_zoom_factor(zoom);
        h.run_steps(8);
        h
    }

    pub(crate) fn request(id: &str, title: &str, command: &str, at: u64) -> Request {
        Request {
            id: id.into(),
            kind: RequestKind::Approval,
            title: title.into(),
            detail: serde_json::json!({ "command": command }).to_string(),
            choices: vec![],
            allow_text: false,
            action: Some("bash:x".into()),
            created_ms: at,
        }
    }

    pub(crate) fn ask(r: Request) -> FeedItem {
        FeedItem::Ask { request: r, answer: None, submission: None }
    }

    /// Nothing waits: every request in the feed answered, as the engine's write-back does, and the
    /// builder's open questions settled.
    pub(crate) fn answer_all(a: &mut CraftApp) {
        for item in a.state.feed.iter_mut() {
            if let FeedItem::Ask { answer: answer @ None, .. } = item {
                *answer = Some("Allowed once".into());
            }
        }
        a.facts.open_questions.clear();
        // The demo's last check left a requirement unmet: its suggested fix would hold the region.
        if let Some(root) = a.workspace.as_ref().map(|w| w.root.clone()) {
            crate::try_next::put_away(a, &root);
        }
    }

    /// Approvals still waiting in the feed, by request id.
    fn waiting(a: &CraftApp) -> Vec<String> {
        pending(&a.state.feed).into_iter().filter(|p| p.request.kind == RequestKind::Approval).map(|p| p.request.id).collect()
    }

    fn sent(a: &CraftApp) -> usize {
        a.jobs.started(&crate::i18n::tr("Send the answer"))
    }

    fn focused_label(h: &Harness<'static, CraftApp>) -> Option<String> {
        h.query_all_by(|n| n.is_focused()).next().and_then(|n| n.accesskit_node().label())
    }

    fn composer_clip(h: &Harness<'static, CraftApp>) -> egui::Rect {
        h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("project-composer-clip"))).expect("the composer viewport was recorded")
    }

    /// With an approval open, the region is whole inside the window and above the prompt box,
    /// which stays whole inside its own viewport; once it's answered the region takes no space
    /// and the feed gets it back. At the smallest window, at 200% and a usual size, in both modes
    /// and both themes.
    #[test]
    fn the_region_sits_whole_above_a_visible_prompt_box_and_goes_when_nothing_is_pending() {
        for (size, zoom) in [((760.0, 520.0), 1.0), ((760.0, 520.0), 2.0), ((1280.0, 820.0), 1.0)] {
            for mode in [Mode::Beginner, Mode::Experienced] {
                for light in [false, true] {
                    let case = format!("{size:?} at {zoom}x, {mode:?}, light {light}");
                    let mut h = page(size, zoom, mode, move |a| {
                        if light {
                            a.settings.theme = "studio-light".into();
                        }
                    });
                    let window = h.ctx.content_rect();
                    let region = h.get_by_role_and_label(Role::Group, NAME).rect();
                    // The field, not its scroll bar, which has its name too.
                    let field = h.get_by_role_and_label(Role::MultilineTextInput, "Ask for a change").rect();
                    let send = h.get_by_label("Send").rect();
                    let clip = composer_clip(&h);
                    assert!(region.height() > 0.0 && window.contains_rect(region), "region {region:?} in {window:?}, {case}");
                    assert!(region.bottom() <= field.top(), "region {region:?} above the prompt box {field:?}, {case}");
                    for (what, r) in [("field", field), ("Send", send)] {
                        assert!(clip.contains_rect(r) && window.contains_rect(r), "{what} {r:?} is cut off by {clip:?} or {window:?}, {case}");
                    }
                    let head = h.get_by_role_and_label(Role::DisclosureTriangle, "Run a command? curl https://example.com/robots.txt").rect();
                    // 380 x 260 points (the smallest window at 200%) has no room for all of it: there it starts
                    // in view and the rest scrolls inside the region; anywhere else it shows whole.
                    let tiny = zoom > 1.0 && size.1 < 600.0;
                    let shown = if tiny { region.contains(head.left_top()) } else { region.contains_rect(head) };
                    assert!(shown, "the question {head:?} shows in {region:?}, {case}");
                    // Where it fits (all but 380 x 260 points), nothing in it is cut: every control that
                    // reaches into it is whole.
                    if !tiny {
                        for n in h.query_all_by(|n| matches!(n.role(), Role::Button | Role::DisclosureTriangle | Role::Link)) {
                            let r = n.rect();
                            assert!(!r.intersects(region) || region.contains_rect(r), "{r:?} is cut by {region:?}, {case}");
                        }
                    }
                    let feed = |h: &Harness<'static, CraftApp>| h.ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("project-feed-height"))).unwrap_or_default();
                    let squeezed = feed(&h);
                    answer_all(h.state_mut());
                    h.run_steps(6);
                    assert!(h.query_by_role_and_label(Role::Group, NAME).is_none(), "nothing pending, no region, {case}");
                    assert!(feed(&h) > squeezed, "the feed gets the room back: {} after {squeezed}, {case}", feed(&h));
                }
            }
        }
    }

    /// A second click right after the first approval is answered lands where the next one's "Allow
    /// once" now is and answers nothing; a moment later the same click does.
    #[test]
    fn a_click_meant_for_the_last_approval_doesnt_answer_the_next() {
        let mut h = Harness::builder().with_size(egui::vec2(1280.0, 820.0)).with_max_steps(32).with_step_dt(0.02).build_eframe(|cc| {
            CraftApp::setup_context(&cc.egui_ctx);
            let mut a = crate::demo::app(crate::demo::engine(Mode::Beginner, true));
            crate::demo::fill_project(&mut a);
            answer_all(&mut a);
            for (id, command) in [("first", "step one"), ("second", "step two")] {
                a.state.feed.push(ask(request(id, &format!("Run a command: `{command}`"), command, 10)));
            }
            a
        });
        h.run_steps(80);
        assert_eq!(waiting(h.state()), ["first", "second"]);
        let click = |h: &mut Harness<'static, CraftApp>| {
            let at = h.get_by_role_and_label(Role::Button, "Allow once").rect().center();
            h.event(egui::Event::PointerMoved(at));
            h.run_steps(1);
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
                h.run_steps(1);
            }
        };
        for item in h.state_mut().state.feed.iter_mut() {
            if let FeedItem::Ask { request, answer, .. } = item
                && request.id == "first"
            {
                *answer = Some("Allowed once".into());
            }
        }
        // The next one unfolds in its place.
        h.run_steps(3);
        assert_eq!(waiting(h.state()), ["second"]);
        assert!(h.get_by_role_and_label(Role::Button, "Allow once").accesskit_node().is_disabled(), "and says it isn't ready");
        click(&mut h);
        assert_eq!(sent(h.state()), 0, "the click was meant for the first");
        h.run_steps(60);
        click(&mut h);
        assert_eq!(sent(h.state()), 1, "it answers once it has been there a moment");
    }

    /// With no room for the region, "Go to what needs you" goes to the request's whole card in the
    /// feed and leaves nothing behind: the region doesn't take the keyboard when it shows later.
    #[test]
    fn go_to_what_needs_you_with_no_room_goes_to_the_card_and_is_not_kept_for_later() {
        let mut h = page((420.0, 210.0), 1.0, Mode::Beginner, |_| {});
        assert!(h.query_by_role_and_label(Role::Group, NAME).is_none(), "no room for the region");
        h.state_mut().state.focus_needs_you = true;
        h.run_steps(2);
        let root = h.state().workspace.as_ref().unwrap().root.clone();
        assert!(h.ctx.data(|d| d.get_temp::<Option<Focus>>(key(&root, "focus"))).is_none(), "nothing is kept for later");
        let first = pending(&h.state().state.feed)[0].id.clone();
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(crate::project::item_anchor(&root, &first)), "the keyboard is on its card");
    }

    /// The same words said twice are two live nodes, one after the other, so they are heard twice.
    #[test]
    fn the_same_words_said_again_are_a_new_live_node() {
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |_| {});
        let mut node = || {
            crate::keys::say(h.state_mut(), "Starred.".into());
            h.run_steps(2);
            let n = h.get_by(|n| n.value().as_deref() == Some("Starred.") && n.live() == egui::accesskit::Live::Polite);
            n.accesskit_node().id()
        };
        assert_ne!(node(), node());
    }

    /// Many approvals at once: the region stays within its share of the pane and scrolls, and the
    /// keyboard still reaches the last of them and its choices, each brought into view.
    #[test]
    fn many_approvals_stay_within_the_cap_and_are_reached_by_keyboard() {
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |a| {
            for i in 1..=6 {
                a.state.feed.push(ask(request(
                    &format!("more-{i}"),
                    &format!("Run a command: `step {i}`"),
                    &format!("step {i} --with a long list of arguments"),
                    10 + i,
                )));
            }
            a.state.focus_needs_you = true;
        });
        let window = h.ctx.content_rect();
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        assert!(region.height() <= SHARE * window.height() + 0.5, "{region:?} takes more than its share of {window:?}");
        assert!(focused_label(&h).is_some_and(|l| l.starts_with("Run a command? curl")), "the oldest comes first and has the keyboard");
        let last = "Run a command? step 6 --with a long list of arguments";
        for _ in 0..12 {
            if focused_label(&h).as_deref() == Some(last) {
                break;
            }
            h.key_press(egui::Key::Tab);
            h.run_steps(3);
        }
        assert_eq!(focused_label(&h).as_deref(), Some(last), "Tab reaches the last approval");
        let head = h.get_by_role_and_label(Role::DisclosureTriangle, last);
        assert_eq!(head.accesskit_node().data().is_expanded(), Some(false), "a later one starts folded");
        assert!(region.contains_rect(head.rect()), "scrolled into view: {:?} in {region:?}", head.rect());
        h.key_press(egui::Key::Enter);
        h.run_steps(6);
        assert_eq!(h.get_by_role_and_label(Role::DisclosureTriangle, last).accesskit_node().data().is_expanded(), Some(true));
        h.key_press(egui::Key::Tab);
        h.run_steps(4);
        assert_eq!(focused_label(&h).as_deref(), Some("Allow once"));
        let allow = h.query_all_by(|n| n.is_focused()).next().map(|n| n.rect()).unwrap_or(egui::Rect::NOTHING);
        assert!(region.contains_rect(allow), "its choice is in view: {allow:?} in {region:?}");
        assert_eq!(sent(h.state()), 0, "going through them answers nothing");
    }

    /// Nothing typed into the prompt box grants an approval, Enter, Space and Ctrl+Enter included:
    /// they type and send as they always did. The same for a question's answer field.
    #[test]
    fn no_key_typed_in_a_text_field_grants_an_approval() {
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |a| {
            a.state.feed.push(FeedItem::Ask {
                request: Request { id: "q".into(), kind: RequestKind::Question, title: "Which colour?".into(), allow_text: true, ..request("q", "", "", 1) },
                answer: None,
                submission: None,
            });
        });
        let before = waiting(h.state());
        assert_eq!(before.len(), 1);
        h.get_by_label("Ask for a change").focus();
        h.run_steps(2);
        h.event(egui::Event::Text("yes allow".into()));
        h.key_press(egui::Key::Space);
        h.event(egui::Event::Text(" ".into()));
        h.run_steps(2);
        assert_eq!(h.state().state.project_input, "yes allow ", "typing types");
        for (mods, key) in [(egui::Modifiers::NONE, egui::Key::Enter), (egui::Modifiers::COMMAND, egui::Key::Enter), (egui::Modifiers::NONE, egui::Key::Space)]
        {
            h.key_press_modifiers(mods, key);
            h.run_steps(3);
            assert_eq!(waiting(h.state()), before, "{mods:?} {key:?} in the prompt box");
            assert_eq!(sent(h.state()), 0, "{mods:?} {key:?} sent no answer");
        }
        assert!(h.state().state.project_input.is_empty(), "Enter sent the message, as it does today");
        // A question's answer field, in Needs you, reached from its row in the feed: Enter sends that
        // answer, and only that one.
        h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Which colour?: waiting"))).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(6);
        h.query_all_by(|n| n.role() == Role::MultilineTextInput || n.role() == Role::TextInput)
            .find(|n| n.accesskit_node().label().as_deref() != Some("Ask for a change"))
            .expect("the question's answer field")
            .focus();
        h.run_steps(2);
        h.event(egui::Event::Text("Blue".into()));
        h.key_press(egui::Key::Space);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(waiting(h.state()), before, "the approval is still waiting");
        h.key_press(egui::Key::Enter);
        h.step();
        assert_eq!(waiting(h.state()), before, "the approval is still waiting");
        assert_eq!(sent(h.state()), 1, "Enter in the answer field sent one answer");
    }

    /// An approval arriving while the person types leaves the keyboard where it is and is said
    /// through a live region; Tab then reaches the region and its choices in order, and a choice
    /// pressed by keyboard sends the answer, as its card does; the card and the region both follow
    /// the feed once the answer is in.
    #[test]
    fn an_arriving_approval_is_announced_without_taking_the_keyboard_and_answered_by_it() {
        for (key, label) in [(egui::Key::Enter, "Allow once"), (egui::Key::Space, "Don't allow")] {
            let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, answer_all);
            assert!(h.query_by_role_and_label(Role::Group, NAME).is_none());
            h.get_by_label("Ask for a change").focus();
            h.run_steps(2);
            h.event(egui::Event::Text("half a thou".into()));
            h.state_mut().state.feed.push(ask(request("new", "Run a command: `npm publish`", "npm publish", 99)));
            h.run_steps(6);
            h.get_by_role_and_label(Role::Group, NAME);
            assert!(h.get_by_label("Ask for a change").is_focused(), "the keyboard stays in the prompt box");
            h.event(egui::Event::Text("th".into()));
            h.run_steps(2);
            assert_eq!(h.state().state.project_input, "half a thouth", "and typing goes on there");
            let said = h
                .query_all_by(|n| n.live() == egui::accesskit::Live::Polite)
                .filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()))
                .collect::<Vec<_>>();
            assert!(said.iter().any(|s| s == "Needs you: May I run a command: `npm publish`?"), "announced: {said:?}");
            // From the region's first stop, Tab goes through the choices in the order shown.
            let ctx = h.ctx.clone();
            crate::palette::run_app_command(h.state_mut(), &ctx, crate::palette::AppCommand::NeedsYou);
            h.run_steps(4);
            assert_eq!(focused_label(&h).as_deref(), Some("Run a command? npm publish"), "the command goes to the question, not a choice");
            for next in ["Allow once", "Always for this project", "Don't allow"] {
                h.key_press(egui::Key::Tab);
                h.run_steps(2);
                assert_eq!(focused_label(&h).as_deref(), Some(next));
                if next == label {
                    break;
                }
            }
            assert_eq!(sent(h.state()), 0, "Tab chose nothing");
            h.key_press(key);
            h.step();
            assert_eq!(sent(h.state()), 1, "{key:?} on {label} sent its answer");
            // The engine writes the answer back into the feed, and the region goes with it.
            answer_all(h.state_mut());
            h.run_steps(6);
            assert!(h.query_by_role_and_label(Role::Group, NAME).is_none(), "answered, the region goes");
            let said = h
                .query_all_by(|n| n.live() == egui::accesskit::Live::Polite)
                .filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()))
                .collect::<Vec<_>>();
            assert!(said.iter().any(|s| s == "Answered. Nothing else needs you."), "the answer is said too: {said:?}");
        }
    }

    pub(crate) fn with_plan(a: &mut CraftApp) {
        let step = |text: &str, status| PlanStep { text: text.into(), doing: text.into(), status };
        a.state.feed.push(FeedItem::Plan(vec![
            step("Study the page", PlanStatus::Done),
            step("Build the card", PlanStatus::Done),
            step("Add the contact form", PlanStatus::Doing),
            step("Match the spacing on phones", PlanStatus::Todo),
        ]));
    }

    /// While an approval waits the plan is one line that opens by keyboard and says whether it's
    /// open; with nothing pending it's the whole plan as before.
    #[test]
    fn the_plan_is_one_line_while_something_waits_and_whole_otherwise() {
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, with_plan);
        let is_line = |n: &egui_kittest::kittest::AccessKitNode<'_>| {
            n.role() == Role::DisclosureTriangle && n.label().is_some_and(|l| l.starts_with("Plan: 2 of 4 done"))
        };
        let expanded = |h: &Harness<'static, CraftApp>| h.query_by(is_line).map(|n| n.accesskit_node().data().is_expanded());
        assert_eq!(expanded(&h), Some(Some(false)), "the plan's line, folded");
        let node = h.get_by(is_line);
        assert!(node.accesskit_node().label().is_some_and(|l| l.contains("Add the contact form")), "it names the step it's on");
        assert!(h.query_by_label("Match the spacing on phones").is_none(), "one line");
        node.focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(8);
        assert_eq!(expanded(&h), Some(Some(true)));
        h.get_by_label("Match the spacing on phones");
        h.key_press(egui::Key::Enter);
        h.run_steps(8);
        assert!(h.query_by_label("Match the spacing on phones").is_none(), "closed again");
        answer_all(h.state_mut());
        h.run_steps(6);
        assert_eq!(expanded(&h), None, "nothing waits: no line");
        h.get_by_label("Match the spacing on phones");
    }

    /// With Reduce motion on, the region's first frame is already its final layout; with motion
    /// allowed it slides up into that place.
    #[test]
    fn with_reduce_motion_the_first_frame_has_the_final_layout() {
        for reduced in [true, false] {
            let mut h = Harness::builder().with_size(egui::vec2(1280.0, 820.0)).with_max_steps(32).with_step_dt(1.0 / 60.0).build_eframe(move |cc| {
                CraftApp::setup_context(&cc.egui_ctx);
                let mut a = crate::demo::app(crate::demo::engine(Mode::Beginner, true));
                crate::demo::fill_project(&mut a);
                answer_all(&mut a);
                a.settings.reduce_motion =
                    if reduced { craft_anything_engine::settings::ReduceMotion::On } else { craft_anything_engine::settings::ReduceMotion::Off };
                a
            });
            h.run_steps(6);
            h.state_mut().state.feed.push(ask(request("new", "Run a command: `npm test`", "npm test", 99)));
            h.step();
            let title = "Run a command? npm test";
            let first = h.get_by_role_and_label(Role::DisclosureTriangle, title).rect();
            let region = h.get_by_role_and_label(Role::Group, NAME).rect();
            h.run_steps(20);
            let last = h.get_by_role_and_label(Role::DisclosureTriangle, title).rect();
            if reduced {
                assert!((first.min - last.min).length() < 0.5, "reduced: {first:?} then {last:?}");
                assert!(region.contains_rect(first), "reduced: drawn in its place, {first:?} in {region:?}");
            } else {
                assert!(first.top() > last.top() + 0.5, "it slides up: {first:?} then {last:?}");
            }
        }
    }

    /// The demo's approval answered: what waits is the builder's open question alone.
    fn only_the_open_question(a: &mut CraftApp) {
        let open = std::mem::take(&mut a.facts.open_questions);
        answer_all(a);
        a.facts.open_questions = open;
    }

    const OPEN: &str = "May the original's logo and text be reused, or must they be placeholders?";

    /// An open question's "Answer" and "You decide", by keyboard: each writes into the prompt box
    /// after what's there and gives it the keyboard; nothing is sent.
    #[test]
    fn answer_and_you_decide_write_into_the_prompt_box_and_send_nothing() {
        for (button, words) in [("Answer", OPEN), ("You decide", "decide it yourself")] {
            let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, only_the_open_question);
            h.state_mut().state.project_input = "Keep the blue header.".into();
            let feed = h.state().state.feed.len();
            let control = format!("{button}: {OPEN}");
            open_the_open_questions(&mut h);
            let region = h.get_by_role_and_label(Role::Group, NAME).rect();
            let b = h.get_by_role_and_label(Role::Button, &control);
            assert!(region.contains_rect(b.rect()), "{control} is in Needs you");
            b.focus();
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            h.run_steps(4);
            let input = h.state().state.project_input.clone();
            assert!(input.starts_with("Keep the blue header."), "what was typed stays first: {input:?}");
            assert!(input.contains(words), "{button} wrote {words:?}: {input:?}");
            assert!(h.get_by_label("Ask for a change").is_focused(), "the prompt box has the keyboard");
            assert_eq!(h.state().state.feed.len(), feed, "nothing was sent");
            assert_eq!(sent(h.state()), 0, "no answer either");
        }
    }

    /// Opens the open questions' line by keyboard.
    fn open_the_open_questions(h: &mut Harness<'static, CraftApp>) {
        h.get_by(|n| n.role() == Role::DisclosureTriangle && n.label().is_some_and(|l| l.ends_with("open question") || l.ends_with("open questions"))).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(8);
    }

    fn inside(h: &Harness<'static, CraftApp>, label: &str) -> usize {
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        h.query_all_by_label(label).filter(|n| region.contains_rect(n.rect())).count()
    }

    /// A waiting approval has one set of choices on screen, in "Needs you"; its item in the feed is
    /// one row that takes the keyboard to its entry there (to its line, not a choice). Answered, the
    /// feed shows the whole record and the entry goes.
    #[test]
    fn a_waiting_approval_has_one_set_of_choices_and_its_feed_row_leads_to_it() {
        for key in [egui::Key::Enter, egui::Key::Space] {
            let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |a| a.facts.open_questions.clear());
            for choice in ["Allow once", "Always for this project", "Don't allow"] {
                assert_eq!(h.query_all_by_label(choice).count(), 1, "{choice} once");
                assert_eq!(inside(&h, choice), 1, "{choice} in Needs you");
            }
            let line = "Run a command? curl https://example.com/robots.txt";
            // Away from it first, so the row has something to move the keyboard from.
            h.get_by_label("Ask for a change").focus();
            h.run_steps(2);
            let row = h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Run a command?: waiting for your answer below")));
            let region = h.get_by_role_and_label(Role::Group, NAME).rect();
            assert!(row.rect().bottom() <= region.top(), "the row is in the feed, above Needs you");
            row.focus();
            h.run_steps(2);
            h.key_press(key);
            h.run_steps(6);
            assert_eq!(focused_label(&h).as_deref(), Some(line), "{key:?} on the row: the keyboard is on its entry's line");
            assert_eq!(sent(h.state()), 0, "nothing answered");
            answer_all(h.state_mut());
            h.run_steps(6);
            assert!(h.query_by_role_and_label(Role::DisclosureTriangle, line).is_none(), "answered, its entry goes");
            h.get_by_label("May I run a command: `curl https://example.com/robots.txt`?");
            assert!(h.query_all_by_label_contains("You answered").next().is_some(), "the feed has the whole record");
        }
    }

    /// A question waiting in the feed is answered in "Needs you", under the approvals: its answer
    /// field is there and only there, and its row in the feed leads to it.
    #[test]
    fn a_waiting_question_is_answered_in_the_region_and_its_feed_row_leads_there() {
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |a| {
            a.state.feed.push(FeedItem::Ask {
                request: Request {
                    kind: RequestKind::Question,
                    title: "Which colour should the header be?".into(),
                    allow_text: true,
                    ..request("q", "", "", 1)
                },
                answer: None,
                submission: None,
            });
        });
        let entries: Vec<String> = h
            .query_all_by(|n| {
                n.role() == Role::DisclosureTriangle && n.label().is_some_and(|l| l.starts_with("Run a command?") || l.starts_with("Which colour"))
            })
            .filter_map(|n| n.accesskit_node().label())
            .collect();
        assert!(entries.len() == 2 && entries[0].starts_with("Run a command?"), "the approval first, then the question: {entries:?}");
        let fields = h
            .query_all_by(|n| (n.role() == Role::TextInput || n.role() == Role::MultilineTextInput) && n.label().as_deref() != Some("Ask for a change"))
            .count();
        assert_eq!(fields, 0, "the question is folded under the approval, and the feed has no field for it");
        h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Which colour should the header be?: waiting"))).focus();
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(8);
        assert_eq!(focused_label(&h).as_deref(), Some("Which colour should the header be?"));
        // Tab goes on to its answer field, which comes into view.
        for _ in 0..4 {
            h.key_press(egui::Key::Tab);
            h.run_steps(3);
            if h.query_all_by(|n| n.is_focused()).next().is_some_and(|n| matches!(n.accesskit_node().role(), Role::TextInput | Role::MultilineTextInput)) {
                break;
            }
        }
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        let fields: Vec<egui::Rect> = h
            .query_all_by(|n| (n.role() == Role::TextInput || n.role() == Role::MultilineTextInput) && n.label().as_deref() != Some("Ask for a change"))
            .map(|n| n.rect())
            .collect();
        assert!(fields.len() == 1 && region.contains_rect(fields[0]), "its one answer field is in Needs you: {fields:?} in {region:?}");
    }

    /// With no room for the region (a pane the prompt box alone fills), the feed keeps the whole
    /// card, so the approval can still be answered.
    #[test]
    fn with_no_room_for_the_region_the_feed_keeps_the_whole_card() {
        let h = page((760.0, 300.0), 2.0, Mode::Beginner, |a| a.facts.open_questions.clear());
        assert!(h.query_by_role_and_label(Role::Group, NAME).is_none(), "no room: no region");
        assert!(h.query_by(|n| n.label().is_some_and(|l| l.contains("waiting for your answer below"))).is_none(), "no compact row");
        h.get_by_label("May I run a command: `curl https://example.com/robots.txt`?");
    }

    /// The exact command is said once in its entry: under a short title, not in it as well.
    #[test]
    fn the_exact_command_is_said_once_in_its_entry() {
        let h = page((1280.0, 820.0), 1.0, Mode::Beginner, |a| a.facts.open_questions.clear());
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        // Its text, once: the label in the entry (not the live region's words, which name the whole
        // question, nor a label's own text run).
        let shown = h
            .query_all_by(|n| {
                n.role() == Role::Label
                    && n.live() != egui::accesskit::Live::Polite
                    && n.label().or_else(|| n.value()).is_some_and(|l| l.contains("curl https://example.com/robots.txt"))
            })
            .filter(|n| region.contains_rect(n.rect()))
            .count();
        assert_eq!(shown, 1, "the command, once");
        h.get_by_role_and_label(Role::DisclosureTriangle, "Run a command? curl https://example.com/robots.txt");
    }

    /// The demo's waiting approval, asking for something else.
    fn asking(a: &mut CraftApp, title: &str, detail: &str, action: Option<&str>) {
        a.facts.open_questions.clear();
        for item in a.state.feed.iter_mut() {
            if let FeedItem::Ask { request, answer: None, .. } = item {
                request.title = title.into();
                request.detail = detail.into();
                request.action = action.map(Into::into);
            }
        }
    }

    /// Labels inside the region whose words contain `text`.
    fn shown_in_region(h: &Harness<'static, CraftApp>, text: &str) -> usize {
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        h.query_all_by(|n| {
            n.role() == Role::Label && n.live() != egui::accesskit::Live::Polite && n.label().or_else(|| n.value()).is_some_and(|l| l.contains(text))
        })
        .filter(|n| region.contains_rect(n.rect()))
        .count()
    }

    /// Before anything is allowed, its entry shows all its request says, as the feed's card did:
    /// plain words (the spending limit's sum and what Allow does, a tool's reason for consent) with
    /// nothing to open, and an action's whole input (the content of a file written outside the
    /// project) under Details, which the keyboard reaches and opens. Nothing is answered on the way.
    #[test]
    fn an_approvals_entry_shows_all_its_request_says() {
        const BILLED: &str = "API keys have been billed $5.12 for this project's builds. Allow to raise the limit to $10.00 and carry on.";
        const WHY: &str = "To try the rebuilt app on the phone, the builder wants to install it there.";
        for (title, words, action) in [
            ("Keep building past this project's $5.00 spending limit", BILLED, None),
            ("Allow: Install an app on a connected phone", WHY, Some("tool:adb_install")),
        ] {
            for size in [(1280.0, 820.0), (760.0, 520.0)] {
                let h = page(size, 1.0, Mode::Beginner, move |a| asking(a, title, words, action));
                assert_eq!(shown_in_region(&h, words), 1, "{title}: its words show in Needs you at {size:?}, nothing to open");
            }
        }
        let input = serde_json::json!({ "file_path": "/srv/shop/settings.toml", "content": "[server]\nhost = \"shop.test\"\n" });
        let detail = serde_json::to_string_pretty(&input).unwrap_or_default();
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, move |a| asking(a, "Write /srv/shop/settings.toml", &detail, Some("edit-outside")));
        assert_eq!(shown_in_region(&h, "/srv/shop/settings.toml"), 1, "the file, under its title");
        assert_eq!(shown_in_region(&h, "shop.test"), 0, "its content waits under Details");
        let ctx = h.ctx.clone();
        crate::palette::run_app_command(h.state_mut(), &ctx, crate::palette::AppCommand::NeedsYou);
        h.run_steps(4);
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
        assert_eq!(focused_label(&h).as_deref(), Some("Details: Change a file outside the project?"), "Tab reaches Details before the choices");
        h.key_press(egui::Key::Enter);
        h.run_steps(8);
        assert_eq!(shown_in_region(&h, "shop.test"), 1, "opened, the content shows in Needs you");
        assert_eq!(sent(h.state()), 0, "nothing answered");
    }

    /// Three approvals that ask more than the region has room for: title, details, action.
    pub(crate) fn long_requests() -> [(&'static str, String, Option<&'static str>); 3] {
        let content: String = (1..=80).map(|i| format!("setting_{i} = \"value {i}\"\n")).collect();
        let write = serde_json::json!({ "file_path": "/srv/shop/settings.toml", "content": content });
        let packages: Vec<String> = (1..=60).map(|i| format!("package-{i}@1.{i}.0")).collect();
        let command = serde_json::json!({ "command": format!("winget install {}", packages.join(" ")) });
        [
            ("Write /srv/shop/settings.toml, outside the project", serde_json::to_string_pretty(&write).unwrap_or_default(), Some("edit-outside")),
            (
                "Keep building past this project's $5.00 spending limit",
                "API keys have been billed $5.12 for this project's builds. Allow to raise the limit to $10.00 and carry on; don't allow to stop the build here."
                    .into(),
                None,
            ),
            ("Run a command: `winget install`", command.to_string(), Some("bash:winget")),
        ]
    }

    /// However much an approval asks, its title, a line of what it asks and every choice are in the
    /// region without scrolling, its Details open or not: at the usual size and in the smallest
    /// window, at 100% and 200%, in both themes. The choices stay after Details for the keyboard,
    /// each in view as it takes it, and nothing on the way answers.
    #[test]
    fn an_approvals_choices_show_however_much_it_asks() {
        for (size, zoom) in [((1280.0, 820.0), 1.0), ((1280.0, 820.0), 2.0), ((760.0, 520.0), 1.0), ((760.0, 520.0), 2.0)] {
            for (title, detail, action) in long_requests() {
                for light in [false, true] {
                    let case = format!("{title}, {size:?} at {zoom}x, light {light}");
                    let choices: &[&str] =
                        if action.is_some() { &["Allow once", "Always for this project", "Don't allow"] } else { &["Allow once", "Don't allow"] };
                    let has_details = detail.contains("content");
                    let detail = detail.clone();
                    let mut h = page(size, zoom, Mode::Beginner, move |a| {
                        asking(a, title, &detail, action);
                        if light {
                            a.settings.theme = "studio-light".into();
                        }
                    });
                    let check = |h: &Harness<'static, CraftApp>, when: &str| {
                        let window = h.ctx.content_rect();
                        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
                        assert!(window.contains_rect(region), "{case}, {when}: the region {region:?} in {window:?}");
                        let whole = |r: egui::Rect| region.contains_rect(r);
                        let head = h.query_all_by(|n| n.role() == Role::DisclosureTriangle).map(|n| n.rect()).find(|r| region.intersects(*r));
                        assert!(head.is_some_and(whole), "{case}, {when}: its title {head:?} in {region:?}");
                        let mut tops = Vec::new();
                        for choice in choices {
                            let r = h.get_by_role_and_label(Role::Button, choice).rect();
                            assert!(whole(r), "{case}, {when}: {choice} at {r:?} in {region:?}");
                            tops.push(r.top());
                        }
                        // Something of what it asks shows between the two.
                        let between = tops.into_iter().fold(f32::INFINITY, f32::min) - head.unwrap_or(region).bottom();
                        assert!(between >= theme::leading(theme::SMALL) - 1.0, "{case}, {when}: {between} points of what it asks show");
                    };
                    check(&h, "as it arrives");
                    let ctx = h.ctx.clone();
                    crate::palette::run_app_command(h.state_mut(), &ctx, crate::palette::AppCommand::NeedsYou);
                    h.run_steps(8);
                    check(&h, "with the keyboard on its title");
                    if has_details {
                        h.key_press(egui::Key::Tab);
                        h.run_steps(8);
                        assert!(focused_label(&h).is_some_and(|l| l.starts_with("Details: ")), "{case}: Tab reaches Details first: {:?}", focused_label(&h));
                        h.key_press(egui::Key::Enter);
                        h.run_steps(20);
                        check(&h, "with Details open");
                    }
                    for choice in choices {
                        h.key_press(egui::Key::Tab);
                        h.run_steps(4);
                        assert_eq!(focused_label(&h).as_deref(), Some(*choice), "{case}: the choices come in order");
                        check(&h, "with the keyboard on a choice");
                    }
                    assert_eq!(sent(h.state()), 0, "{case}: nothing is answered on the way");
                }
            }
        }
    }

    /// Opened by keyboard, a later approval's title and choices are whole inside the region too,
    /// clear of its margins, at rest: in the smallest window, at 100% and 200%.
    #[test]
    fn a_later_approvals_choices_show_whole_once_it_is_open() {
        for zoom in [1.0, 2.0] {
            for (title, detail, action) in long_requests() {
                let case = format!("{title} at {zoom}x");
                let choices: &[&str] =
                    if action.is_some() { &["Allow once", "Always for this project", "Don't allow"] } else { &["Allow once", "Don't allow"] };
                let mut h = page((760.0, 520.0), zoom, Mode::Beginner, move |a| {
                    a.facts.open_questions.clear();
                    let mut later = request("later", title, "", u64::MAX);
                    (later.detail, later.action) = (detail, action.map(Into::into));
                    a.state.feed.push(ask(later));
                });
                // From the first one's title past its choices to the next title.
                h.get_by(|n| n.role() == Role::DisclosureTriangle && n.label().is_some_and(|l| l.starts_with("Run a command? curl"))).focus();
                h.run_steps(4);
                for _ in 0..12 {
                    h.key_press(egui::Key::Tab);
                    h.run_steps(4);
                    if h.query_all_by(|n| n.is_focused() && n.role() == Role::DisclosureTriangle).count() == 1 {
                        break;
                    }
                }
                let opened = focused_label(&h);
                h.key_press(egui::Key::Enter);
                h.run_steps(40);
                let region = h.get_by_role_and_label(Role::Group, NAME).rect().shrink2(egui::vec2(0.0, margins(true) / 2.0 - 0.5));
                let head = h.query_all_by(|n| n.is_focused()).next().map(|n| n.rect());
                assert!(head.is_some_and(|r| region.contains_rect(r)), "{case}: the title of {opened:?}, {head:?}, in {region:?}");
                for choice in choices {
                    // The first approval's are over it, scrolled away.
                    let last = h.query_all_by_label(choice).map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top()));
                    assert!(last.is_some_and(|r| region.contains_rect(r)), "{case}: {choice} of {opened:?} at {last:?} in {region:?}");
                }
            }
        }
    }

    /// Where more is under the region's edge its words fade into the region's own colour, not into
    /// the page behind it: with requests waiting, in what a long one asks, and with only open
    /// questions.
    #[test]
    fn what_scrolls_in_the_region_fades_into_its_own_colour() {
        type Setup = fn(&mut CraftApp);
        let cases: [(&str, (f32, f32), Setup); 3] = [
            ("more than fits", (760.0, 520.0), |_| {}),
            ("a long request", (1280.0, 820.0), |a| {
                let [_, _, (title, detail, action)] = long_requests();
                asking(a, title, &detail, action);
            }),
            ("only questions", (1280.0, 820.0), |a| {
                answer_all(a);
                a.facts.open_questions = (1..=11).map(|i| format!("Topic {i}?")).collect();
            }),
        ];
        for (name, size, setup) in cases {
            for light in [false, true] {
                let mut h = page(size, 1.0, Mode::Beginner, move |a| {
                    setup(a);
                    if light {
                        a.settings.theme = "studio-light".into();
                    }
                });
                if name == "only questions" {
                    open_the_open_questions(&mut h);
                }
                h.run_steps(20);
                let region = h.get_by_role_and_label(Role::Group, NAME).rect();
                let t = Tokens::get(&h.ctx);
                let fades: Vec<Color32> = h
                    .output()
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Mesh(m) if m.vertices.len() == 4 && region.contains_rect(m.calc_bounds()) => {
                            let strongest = m.vertices.iter().map(|v| v.color).max_by_key(Color32::a)?;
                            (m.vertices.iter().any(|v| v.color == Color32::TRANSPARENT) && strongest.a() > 60).then_some(strongest)
                        }
                        _ => None,
                    })
                    .collect();
                assert!(!fades.is_empty(), "{name}, light {light}: something fades in {region:?}");
                for fade in fades {
                    let off = |from: Color32| {
                        let at = from.gamma_multiply_u8(fade.a());
                        [(at.r(), fade.r()), (at.g(), fade.g()), (at.b(), fade.b())].map(|(a, b)| u32::from(a.abs_diff(b))).iter().sum::<u32>()
                    };
                    assert!(
                        off(t.raised) < off(t.canvas),
                        "{name}, light {light}: {fade:?} is nearer to the page {:?} than to the region {:?}",
                        t.canvas,
                        t.raised
                    );
                }
            }
        }
    }

    /// A long command's end is reached by keyboard: with it on the approval's title the arrow keys
    /// scroll what it asks, and the choices stay where they are.
    #[test]
    fn what_a_long_approval_asks_scrolls_by_keyboard() {
        let [_, _, (title, detail, action)] = long_requests();
        let mut h = page((760.0, 520.0), 2.0, Mode::Beginner, move |a| asking(a, title, &detail, action));
        let ctx = h.ctx.clone();
        crate::palette::run_app_command(h.state_mut(), &ctx, crate::palette::AppCommand::NeedsYou);
        h.run_steps(8);
        let command = |h: &Harness<'static, CraftApp>| {
            h.query_all_by(|n| n.role() == Role::Label && n.label().or_else(|| n.value()).is_some_and(|l| l.starts_with("winget install")))
                .map(|n| n.rect())
                .next()
                .unwrap_or(egui::Rect::NOTHING)
        };
        let (before, allow) = (command(&h), h.get_by_label("Allow once").rect());
        h.key_press(egui::Key::ArrowDown);
        h.run_steps(20);
        assert!(command(&h).top() < before.top(), "Down scrolls it: {:?} after {before:?}", command(&h));
        for _ in 0..80 {
            h.key_press(egui::Key::PageDown);
        }
        h.run_steps(20);
        assert!(command(&h).bottom() <= allow.top(), "its end is in view: {:?} over {allow:?}", command(&h));
        assert_eq!(h.get_by_label("Allow once").rect(), allow, "the choices stay");
        assert!(focused_label(&h).is_some_and(|l| l.starts_with("Run a command?")), "the keyboard stays on its title");
    }

    /// Open questions are one quiet line: under an approval, and alone. It opens in place by
    /// keyboard and says so. Alone, it is about one row tall, in a slim box of the region's, and
    /// the plan stays the pinned card.
    #[test]
    fn open_questions_are_one_line_that_opens_in_place() {
        // Under an approval.
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |_| {});
        let line = h.get_by_role_and_label(Role::DisclosureTriangle, "1 open question");
        assert_eq!(line.accesskit_node().data().is_expanded(), Some(false));
        let question = format!("Question 1 of 1: {OPEN}");
        assert!(h.query_by_label(&question).is_none(), "folded: the question isn't shown");
        open_the_open_questions(&mut h);
        h.get_by_label(&question);
        assert_eq!(h.get_by_role_and_label(Role::DisclosureTriangle, "1 open question").accesskit_node().data().is_expanded(), Some(true));
        h.get_by_role_and_label(Role::Button, &format!("Answer: {OPEN}"));
        // Alone, with a plan.
        let h = page((1280.0, 820.0), 1.0, Mode::Beginner, |a| {
            only_the_open_question(a);
            with_plan(a);
        });
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        let line = h.get_by_role_and_label(Role::DisclosureTriangle, "1 open question").rect();
        assert!(region.height() < line.height() * 1.5, "one slim line: {region:?} for a line {line:?}");
        assert!(h.query_by(|n| n.role() == Role::DisclosureTriangle && n.label().is_some_and(|l| l.starts_with("Plan:"))).is_none(), "no plan line");
        h.get_by_label("Match the spacing on phones");
    }

    /// The open questions have two edges: their numbers end on one, two digits included, and the
    /// questions, their buttons, "Show fewer" and the note under them start on the other, wrapped
    /// lines too. A question's buttons are nearer to it than to the next question. At a usual
    /// size, in the smallest window, and there at 200%.
    #[test]
    fn open_questions_are_numbered_in_their_own_column() {
        for (size, zoom) in [((1280.0, 820.0), 1.0), ((760.0, 520.0), 1.0), ((760.0, 520.0), 2.0)] {
            let case = format!("{size:?} at {zoom}x");
            let mut h = page(size, zoom, Mode::Beginner, |a| {
                answer_all(a);
                let long = "Should the wording of the sign-in page be kept as it is, or written again? ".repeat(3);
                a.facts.open_questions = (1..=11).map(|i| format!("{}Topic {i}?", if i == 10 { long.as_str() } else { "" })).collect();
            });
            open_the_open_questions(&mut h);
            h.get_by_label("Show 6 more").focus();
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            h.run_steps(10);
            let starting = |h: &Harness<'static, CraftApp>, start: &str| h.get_by(|n| n.label().is_some_and(|l| l.starts_with(start))).rect();
            let edge = starting(&h, "Question 1 of 11: ").left();
            let mut ends = Vec::new();
            for i in 1..=11 {
                let start = format!("Question {i} of 11: ");
                h.get_by(|n| n.label().is_some_and(|l| l.starts_with(&start))).scroll_to_me();
                h.run_steps(4);
                let question = starting(&h, &start);
                assert!((question.left() - edge).abs() < 0.5, "question {i} starts at {}, not {edge}, {case}", question.left());
                // What is painted: its number, whole, beside its first line.
                let number = format!("{i}.");
                let painted: Vec<egui::Rect> = h
                    .output()
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == number => {
                            let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                            assert!(s.clip_rect.left() <= r.left(), "number {i} {r:?} is cut by {:?}, {case}", s.clip_rect);
                            Some(r)
                        }
                        _ => None,
                    })
                    .collect();
                let [number] = painted[..] else { panic!("number {i} is painted {} times, {case}", painted.len()) };
                assert!((number.top() - question.top()).abs() < 1.0 && number.right() < edge, "number {number:?} beside {question:?}, {case}");
                ends.push(number.right());
                let button = h
                    .get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Answer: ") && l.ends_with(&format!("Topic {i}?"))))
                    .rect();
                assert!((button.left() - edge).abs() < 0.5, "Answer {i} starts at {}, not {edge}, {case}", button.left());
                if i < 11 && i != 5 {
                    let next = starting(&h, &format!("Question {} of 11: ", i + 1));
                    assert!(button.top() - question.bottom() < next.top() - button.bottom(), "question {i}'s buttons are nearest to it, {case}");
                }
            }
            assert!(ends.iter().all(|x| (x - ends[0]).abs() < 0.5), "the numbers end on one line: {ends:?}, {case}");
            for line in ["Show fewer", "Answer and You decide write into your message; nothing is sent until you send it."] {
                assert!((h.get_by_label(line).rect().left() - edge).abs() < 0.5, "{line} starts on the questions' edge, {case}");
            }
        }
    }

    /// Open questions alone, more than fit: the region ends under a question's buttons, never
    /// through them, and scrolling it doesn't change its height.
    #[test]
    fn open_questions_alone_end_on_a_whole_row() {
        for (size, zoom) in [((760.0, 520.0), 1.0), ((760.0, 560.0), 1.0), ((1280.0, 820.0), 2.0)] {
            let case = format!("{size:?} at {zoom}x");
            let mut h = page(size, zoom, Mode::Beginner, |a| {
                answer_all(a);
                a.facts.open_questions = (1..=5).map(|i| format!("Topic {i}?")).collect();
            });
            open_the_open_questions(&mut h);
            let region = h.get_by_role_and_label(Role::Group, NAME).rect();
            let ends: Vec<f32> = (1..=5).map(|i| h.get_by_label(&format!("Answer: Topic {i}?")).rect().bottom()).collect();
            assert!(ends[4] > region.bottom(), "{case}: they don't all fit: {ends:?} in {region:?}");
            let left = |end: &f32| region.bottom() - end;
            assert!(ends.iter().any(|e| left(e) >= 0.0 && left(e) <= quiet_margins()), "{case}: {region:?} ends on none of {ends:?}");
            h.get_by_label("Answer: Topic 5?").focus();
            h.run_steps(8);
            assert_eq!(h.get_by_role_and_label(Role::Group, NAME).rect(), region, "{case}: scrolled, it is as tall");
            assert_eq!(inside(&h, "Answer: Topic 5?"), 1, "{case}: the keyboard brings a later one in");
        }
    }

    /// In the smallest window at 200% the open questions' line shows whole, closed and open, with a
    /// short question and both its buttons under it; a long question's buttons come into view with
    /// the keyboard. A plan is a line there then. The prompt box stays in the window and a line of
    /// the feed shows.
    #[test]
    fn open_questions_are_answered_in_the_smallest_window_at_200_percent() {
        for planned in [false, true] {
            for long in [false, true] {
                let case = format!("long {long}, a plan {planned}");
                let question =
                    if long { "Should the wording of the sign-in page be kept as it is, or written again? ".repeat(3) } else { "Topic?".to_string() };
                let q = question.clone();
                let mut h = page((760.0, 520.0), 2.0, Mode::Beginner, move |a| {
                    answer_all(a);
                    if planned {
                        with_plan(a);
                    }
                    a.facts.open_questions = vec![q.clone(), "Another?".into()];
                });
                let check = |h: &Harness<'static, CraftApp>, when: &str| {
                    let window = h.ctx.content_rect();
                    let send = h.get_by_label("Send").rect();
                    assert!(window.contains_rect(send), "{case}, {when}: Send {send:?} in {window:?}");
                    let region = h.get_by_role_and_label(Role::Group, NAME).rect();
                    assert!(region.bottom() <= send.top(), "{case}, {when}: {region:?} over Send {send:?}");
                    let feed = h.get_by_role_and_label(Role::Group, "Conversation").rect();
                    assert!(feed.height() >= theme::leading(theme::BODY), "{case}, {when}: a line of the feed {feed:?}");
                };
                assert_eq!(inside(&h, "2 open questions"), 1, "{case}: its line, closed");
                check(&h, "closed");
                open_the_open_questions(&mut h);
                assert_eq!(inside(&h, "2 open questions"), 1, "{case}: its line, open");
                check(&h, "open");
                for button in ["Answer", "You decide"] {
                    let name = format!("{button}: {question}");
                    if !long {
                        let (at, region) = (h.get_by_label(&name).rect(), h.get_by_role_and_label(Role::Group, NAME).rect());
                        assert!(region.contains_rect(at), "{case}: {button} {at:?} shows under its question in {region:?}");
                    }
                    h.key_press(egui::Key::Tab);
                    h.run_steps(8);
                    assert_eq!(focused_label(&h), Some(name.clone()), "{case}: Tab reaches {button}");
                    assert_eq!(inside(&h, &name), 1, "{case}: {button} is in view with the keyboard on it");
                }
            }
        }
    }

    /// The region is as tall as what it holds: its last control ends at its frame, and it starts one
    /// item gap under the feed's last item.
    #[test]
    fn the_region_hugs_its_content_and_follows_the_feed_by_one_item_gap() {
        // With a plan, whose item the feed draws nothing for (it is the region's first line).
        let h = page((1280.0, 820.0), 1.0, Mode::Beginner, with_plan);
        let region = h.get_by_role_and_label(Role::Group, NAME).rect();
        assert!(region.height() < SHARE * h.ctx.content_rect().height() - 1.0, "it holds less than its cap: {region:?}");
        let last = h.get_by_role_and_label(Role::DisclosureTriangle, "1 open question").rect();
        let frame = theme::pad::ROW.bottom as f32 + theme::space::XS;
        assert!(region.bottom() - last.bottom() <= frame + 2.0, "no space left under its last line: {last:?} in {region:?}");
        let row = h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.contains("waiting for your answer below"))).rect();
        let gap = region.top() - row.bottom();
        let item_gap = crate::chat::MESSAGE_GAP + h.ctx.global_style().spacing.item_spacing.y;
        assert!(gap <= item_gap + 0.5, "the feed's last row ends {gap} above the region; items are {item_gap} apart");
    }
}
