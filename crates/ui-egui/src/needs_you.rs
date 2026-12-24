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
//! prompt box is never pushed out of the window. Nothing in it takes the keyboard by itself: what
//! arrives is announced through a live region and reached with Tab, or with "Go to what needs
//! you" in the command palette, and a choice acts only on a click, or on Enter or Space while the
//! choice itself has focus. No key typed in a text field grants an approval.

use crate::i18n::{tr, trf};
use crate::icons::Meaning;
use crate::motion::{self, Motion};
use crate::state::{Feed, FeedItem, PlanStatus, PlanStep};
use crate::theme::{self, Tokens};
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
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        if widgets::primary(ui, "Allow once").clicked() {
            out = Some((r.id.clone(), Answer { allow: Some(true), ..Default::default() }, tr("Allowed once")));
        }
        // An approval with no kind of action (going past a spending limit) has nothing to
        // remember for the project, so it's only allowed once.
        if r.action.is_some() && widgets::secondary(ui, None, "Always for this project").clicked() {
            out = Some((r.id.clone(), Answer { allow: Some(true), always: true, ..Default::default() }, tr("Allowed for this project")));
        }
        if widgets::secondary(ui, None, "Don't allow").clicked() {
            out = Some((r.id.clone(), Answer { allow: Some(false), ..Default::default() }, tr("Not allowed")));
        }
    });
    out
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
/// (`queued`: some wait), else the first suggested next request (`try_next`: some are shown).
/// Answers whether there was anything to go to.
pub fn ask_focus(ctx: &egui::Context, root: &std::path::Path, feed: &Feed, open_questions: &[String], queued: bool, try_next: bool) -> bool {
    let to = pending(feed)
        .into_iter()
        .next()
        .map(|p| Focus::Entry(p.id))
        .or_else(|| (!open_questions.is_empty()).then_some(Focus::Unknowns))
        .or_else(|| queued.then_some(Focus::Queued))
        .or_else(|| try_next.then_some(Focus::TryNext));
    let any = to.is_some();
    if any {
        ctx.data_mut(|d| d.insert_temp(key(root, "focus"), to));
    }
    any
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
    text: String,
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
        said.text = if fresh.len() == 1 {
            trf("Needs you: {what}", &[("what", &heading(&first.request))])
        } else {
            trf("Needs you: {n} requests are waiting.", &[("n", &fresh.len().to_string())])
        };
    } else if gone {
        said.text = if ids.is_empty() {
            tr("Answered. Nothing else needs you.")
        } else {
            trf("Answered. Still waiting on you: {n}.", &[("n", &ids.len().to_string())])
        };
    }
    let arrived = said.ids.is_empty() && !ids.is_empty();
    said.ids = ids;
    let node = ui.interact(Rect::from_min_size(ui.cursor().min, Vec2::ZERO), id, Sense::hover());
    node.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said.text));
    ui.ctx().accesskit_node_builder(node.id, |n| n.set_live(egui::accesskit::Live::Polite));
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
    /// The height the region took, frame and all.
    pub height: f32,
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
    /// Send now: the first one starts.
    pub send_now: bool,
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
    /// Whether an answer (by request id) is on its way.
    pub sending: &'a dyn Fn(&str) -> bool,
    /// A registered tool's declared effects, by id.
    pub effects: &'a dyn Fn(&str) -> Option<Effects>,
    /// Words typed to answer a question, by request id (the same ones its card keeps).
    pub drafts: &'a mut std::collections::BTreeMap<String, String>,
}

/// The region, as tall as what it holds and at most `max_height`. With a request waiting it's a
/// framed box whose content slides up once when it arrives ([`Motion::Tray`]); with only open
/// questions it is one quiet line, which opens in place.
pub fn region(ui: &mut Ui, r: Region) -> Out {
    let Region { root, pending, open_questions, suggestions, queued, plan, max_height, sending, effects, drafts } = r;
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
        inner.set_clip_rect(ui.clip_rect().intersect(Rect::from_min_size(top, Vec2::new(width, max_height))));
        let quiet = egui::Frame::new()
            .fill(t.raised)
            .stroke(egui::Stroke::new(1.0, t.card_border))
            .corner_radius(t.r_lg())
            // Slim: still about one row tall.
            .inner_margin(egui::Margin::symmetric(theme::space::SM as i8, theme::space::XXS as i8));
        let room = (max_height - quiet.total_margin().sum().y).max(0.0);
        quiet.show(&mut inner, |ui| {
            ui.set_width(ui.available_width());
            scroll(room).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !open_questions.is_empty() {
                    out.draft = unknowns(ui, root, open_questions, focus == Some(Focus::Unknowns), &mut Vec::new(), &t);
                }
                if let Some(q) = &queued {
                    if !open_questions.is_empty() {
                        ui.add_space(theme::space::XS);
                        widgets::divider(ui);
                        ui.add_space(theme::space::XS);
                    }
                    out.queued = queued_requests(ui, root, q, focus == Some(Focus::Queued), &mut Vec::new(), &t);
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
                bring_focus_into_view(ui);
            });
        });
        out.height = place(ui, &inner, top, width, max_height, root);
        return out;
    }
    // Arrival: when the region showed up, for its slide. Gone, it starts over.
    let arrived_id = key(root, "arrived");
    let now = ctx.input(|i| i.time);
    let arrived = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(arrived_id, || now));
    let length = motion::duration(&ctx, Motion::Tray);
    let shown = if length <= 0.0 { 1.0 } else { ((now - arrived) as f32 / length).clamp(0.0, 1.0) };
    if shown < 1.0 {
        ctx.request_repaint();
    }
    let frame =
        egui::Frame::new().fill(t.raised).stroke(egui::Stroke::new(1.5, t.accent)).corner_radius(t.r_lg()).inner_margin(theme::pad::ROW).shadow(t.shadow_md);
    let margins = frame.total_margin().sum().y;
    // The slide moves the drawing, never the layout: the region takes its whole height from the
    // first frame, and what's drawn eases up into it from below.
    let last = ctx.data(|d| d.get_temp::<f32>(key(root, "height"))).unwrap_or(max_height);
    let lift = (1.0 - ease_out(shown)) * last;
    let mut inner = ui.new_child(group(lift));
    inner.set_clip_rect(ui.clip_rect().intersect(Rect::from_min_size(top, Vec2::new(width, max_height))));
    // When it doesn't all fit, it ends on a whole row at rest (measured on the frame before), and
    // what's under scrolls.
    let room = (max_height - margins).max(0.0);
    let snap_id = key(root, "snap");
    let shown_room = ctx.data(|d| d.get_temp::<f32>(snap_id)).filter(|s| *s <= room).unwrap_or(room);
    let mut cuts: Vec<f32> = Vec::new();
    frame.show(&mut inner, |ui| {
        ui.set_width(ui.available_width());
        let shown = scroll(shown_room).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if pending.len() > 1 {
                widgets::caption(ui, &trf("Needs you: {n} waiting, the oldest first", &[("n", &pending.len().to_string())]));
                ui.add_space(theme::space::XS);
                cuts.push(ui.min_rect().bottom());
            }
            if let Some(p) = plan {
                out.fold_plan = plan_line(ui, root, &p, &t);
                cuts.push(ui.min_rect().bottom());
                ui.add_space(theme::space::SM);
            }
            for (i, p) in pending.iter().enumerate() {
                if i > 0 {
                    ui.add_space(theme::space::SM);
                    widgets::divider(ui);
                }
                ui.push_id(("needs-you entry", &p.id), |ui| {
                    let asked = Asked::of(&p.request, effects);
                    let state = EntryState {
                        first: i == 0,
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
            // Less urgent: one line under the requests, which opens in place.
            if !open_questions.is_empty() {
                ui.add_space(theme::space::SM);
                widgets::divider(ui);
                out.draft = unknowns(ui, root, open_questions, focus == Some(Focus::Unknowns), &mut cuts, &t);
                cuts.push(ui.min_rect().bottom());
            }
            // What the person already asked to come next, under what needs them now.
            if let Some(q) = &queued {
                ui.add_space(theme::space::SM);
                widgets::divider(ui);
                out.queued = queued_requests(ui, root, q, focus == Some(Focus::Queued), &mut cuts, &t);
                cuts.push(ui.min_rect().bottom());
            }
            bring_focus_into_view(ui);
        });
        // Measured from the top of what shows, wherever it is scrolled to.
        let view_top = shown.inner_rect.top();
        let whole =
            if shown.content_size.y > room + 0.5 { cuts.iter().map(|y| y - view_top).filter(|h| *h > 0.0 && *h <= room).fold(0.0_f32, f32::max) } else { room };
        let whole = if whole > 0.0 { whole } else { room };
        if (whole - shown_room).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(snap_id, whole));
            ctx.request_discard("the region ends on a whole row");
        }
    });
    out.height = place(ui, &inner, top, width, max_height, root);
    out
}

/// A control in the region that the keyboard just reached is brought into view; Tab alone
/// doesn't scroll an area.
fn bring_focus_into_view(ui: &mut Ui) {
    if let Some(f) = ui.memory(|m| m.focused())
        && let Some(r) = ui.ctx().read_response(f).filter(egui::Response::gained_focus)
        && ui.min_rect().contains_rect(r.rect)
    {
        ui.scroll_to_rect(r.rect, None);
    }
}

/// Takes the drawn region's height in `ui`, gives its group node that size, and remembers it.
fn place(ui: &mut Ui, inner: &Ui, top: egui::Pos2, width: f32, max_height: f32, root: &std::path::Path) -> f32 {
    let height = inner.min_rect().height().min(max_height);
    ui.ctx().accesskit_node_builder(inner.unique_id(), |n| {
        n.set_bounds(egui::accesskit::Rect { x0: top.x.into(), y0: top.y.into(), x1: (top.x + width).into(), y1: (top.y + height).into() })
    });
    ui.advance_cursor_after_rect(Rect::from_min_size(top, Vec2::new(width, height)));
    ui.data_mut(|d| d.insert_temp(key(root, "height"), height));
    height
}

/// Forget the arrival, so the next thing that needs the person slides up again.
pub fn gone(ctx: &egui::Context, root: &std::path::Path) {
    ctx.data_mut(|d| {
        d.remove::<f64>(key(root, "arrived"));
        d.remove::<f32>(key(root, "height"));
    });
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

/// How one entry is drawn this frame.
struct EntryState<'a> {
    /// It's the first: open unless folded.
    first: bool,
    /// The keyboard was asked to come to it: it opens, and its line takes the keyboard.
    focus: bool,
    /// Its answer is on its way.
    sending: bool,
    /// The words typed to answer a question.
    draft: &'a mut String,
    /// Where each of its rows ends, so the region can end on a whole row.
    cuts: &'a mut Vec<f32>,
}

/// One request: a disclosure with its title (the first is open). Under an approval, what exactly
/// is asked (once), the rest of what the request says ([`body`]), what it does, its risk and the
/// three choices; under a question, its details and its answers.
fn entry(ui: &mut Ui, root: &std::path::Path, p: &Pending, asked: Asked, e: EntryState, t: &Tokens) -> Option<(String, Answer, String)> {
    let EntryState { first, focus, sending, draft, cuts } = e;
    let r = &p.request;
    let approval = r.kind == RequestKind::Approval;
    let open_id = key(root, "open").with(&p.id);
    if focus {
        ui.data_mut(|d| d.insert_temp(open_id, true));
    }
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(first);
    let title = if approval { title(r, asked) } else { r.title.clone() };
    let head = disclosure(ui, &title, open, None, t);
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
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), open_id.with("fold"), open);
    state.set_open(open);
    let mut out = None;
    state.show_body_unindented(ui, |ui| {
        if !approval {
            if !r.detail.is_empty() {
                ui.add(egui::Label::new(RichText::new(&r.detail).color(t.text_dim)).wrap());
                ui.add_space(theme::space::XS);
            }
            if sending {
                ui.label(RichText::new(tr("Sending your answer…")).color(t.text_dim));
                ui.disable();
            }
            out = question_controls(ui, r, draft);
            cuts.push(ui.min_rect().bottom());
            return;
        }
        if let Some(what) = what {
            ui.add_space(theme::space::XS);
            egui::Frame::new().fill(t.code_bg).stroke(egui::Stroke::new(1.0, t.card_border)).corner_radius(t.r_sm()).inner_margin(theme::pad::CHIP).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(what).font(theme::mono(theme::CODE)).color(t.text)).wrap());
                },
            );
        }
        // Everything else the request says, so nothing is allowed on less than its card shows:
        // plain words as they are, an action's whole input under Details.
        match body(r) {
            Body::Nothing => {}
            Body::Words(words) => {
                ui.add_space(theme::space::XS);
                ui.add(egui::Label::new(RichText::new(words).color(t.text)).wrap());
            }
            Body::Details(input) => {
                ui.add_space(theme::space::XS);
                let header = egui::CollapsingHeader::new(RichText::new(tr("Details")).color(t.text_dim).size(theme::SMALL))
                    .id_salt(("needs-you details", &p.id))
                    .icon(widgets::disclosure_icon)
                    .show_unindented(ui, |ui| {
                        egui::Frame::new()
                            .fill(t.code_bg)
                            .stroke(egui::Stroke::new(1.0, t.card_border))
                            .corner_radius(t.r_sm())
                            .inner_margin(theme::pad::CHIP)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(input).font(theme::mono(theme::CODE)).color(t.text)).wrap());
                            });
                    });
                // egui's header shows no keyboard focus of its own; named with the request, so
                // each approval's Details can be told apart.
                widgets::focus_ring(ui, &header.header_response, header.header_response.rect);
                let name = trf("Details: {request}", &[("request", &title)]);
                ui.ctx().accesskit_node_builder(header.header_response.id, |n| n.set_label(name));
            }
        }
        ui.add_space(theme::space::XS);
        cuts.push(ui.min_rect().bottom());
        ui.add(egui::Label::new(RichText::new(asked.sentence()).color(t.text)).wrap());
        cuts.push(ui.min_rect().bottom());
        ui.add_space(theme::space::XS);
        risk_line(ui, asked.risk(), t);
        cuts.push(ui.min_rect().bottom());
        ui.add_space(theme::space::SM);
        if sending {
            ui.label(RichText::new(tr("Sending your answer…")).color(t.text_dim));
            ui.disable();
        }
        out = choices(ui, r);
        cuts.push(ui.min_rect().bottom());
    });
    out
}

/// A question's answers, the same wherever it's answered: its choices, and the words it asks for
/// when it takes them (Enter in the field, or Send, sends them; nothing else is answered).
pub fn question_controls(ui: &mut Ui, r: &Request, text: &mut String) -> Option<(String, Answer, String)> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        for c in &r.choices {
            if widgets::secondary(ui, None, c).clicked() {
                out = Some((r.id.clone(), Answer { choice: Some(c.clone()), ..Default::default() }, c.clone()));
            }
        }
    });
    if r.allow_text {
        ui.add_space(theme::space::XS);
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
    }
    out
}

/// A waiting request's place in the feed while "Needs you" holds it: one row with its icon, its
/// title and that it waits for an answer below, so its choices are on screen only once.
/// Activating it (click, Enter, Space) is the caller's to act on: the keyboard goes to its entry.
pub fn feed_row(ui: &mut Ui, title: &str, approval: bool) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let colour = if approval { t.warning } else { t.accent };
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
    let h = widgets::hover_t(ui, &resp);
    ui.painter().rect_filled(rect, t.r_lg(), theme::mix(t.card, t.hover, h));
    ui.painter().rect_stroke(rect, t.r_lg(), egui::Stroke::new(1.0, colour), egui::StrokeKind::Inside);
    let first_row = galley.rows.first().map_or(icon, |r| r.height());
    let at = egui::pos2(rect.left() + pad, rect.top() + pad + (first_row - icon).max(0.0) / 2.0);
    icons::paint(ui, Rect::from_min_size(at, Vec2::splat(icon)), if approval { Meaning::Approval.icon() } else { Meaning::Question.icon() }, icon, colour);
    ui.painter().galley(egui::pos2(rect.left() + pad + icon + gap, rect.top() + pad), galley, t.text);
    widgets::focus_ring(ui, &resp, rect);
    let name = format!("{title}: {waiting}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The builder's open questions as one quiet line ("3 open questions") that opens in place
/// ([`Motion::Fold`]) to the list: the first few, the rest behind "Show n more", each with
/// "Answer" and "You decide", which write a note into the prompt box for the person to send.
/// `focus`: the keyboard was asked to come to the line. Returns the words to add.
fn unknowns(ui: &mut Ui, root: &std::path::Path, questions: &[String], focus: bool, cuts: &mut Vec<f32>, t: &Tokens) -> Option<String> {
    let open_id = key(root, "unknowns-open");
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let words = if questions.len() == 1 { tr("1 open question") } else { trf("{n} open questions", &[("n", &questions.len().to_string())]) };
    let head = disclosure(ui, &words, open, Some(Meaning::Question.icon()), t);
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
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), open_id.with("fold"), open);
    state.set_open(open);
    let mut out = None;
    cuts.push(head.rect.bottom());
    state.show_body_unindented(ui, |ui| out = unknown_list(ui, root, questions, cuts, t));
    out
}

/// The open questions themselves, each with "Answer" and "You decide". `cuts`: where each row
/// ends, so the region can end on a whole row.
fn unknown_list(ui: &mut Ui, root: &std::path::Path, questions: &[String], cuts: &mut Vec<f32>, t: &Tokens) -> Option<String> {
    const SHOWN: usize = 5;
    let mut out = None;
    ui.add_space(theme::space::XS);
    let mut row = |ui: &mut Ui, i: usize, q: &String| {
        ui.push_id(("open question", i), |ui| {
            ui.horizontal_top(|ui| {
                icons::show(ui, Meaning::Question.icon(), theme::icon::SM, t.text_dim);
                ui.add(egui::Label::new(RichText::new(q).line_height(Some(theme::leading(theme::BODY))).color(t.text)).wrap());
            });
            ui.horizontal_wrapped(|ui| {
                // Named by the question too, so each one's buttons can be told apart.
                let answer = widgets::secondary(ui, Some("pencil"), "Answer");
                ui.ctx().accesskit_node_builder(answer.id, |n| n.set_label(trf("Answer: {q}", &[("q", q)])));
                if answer.clicked() {
                    // Ends in a space, so the answer is typed after it.
                    out = Some(format!("{} ", trf("About the open question “{q}”:", &[("q", q)])));
                }
                // The engine has no command to leave one question to the builder: this writes the
                // note asking it to, for the person to send, and says so.
                let hint = tr("Writes a note to the builder in the box below; send it when ready.");
                let decide = widgets::secondary(ui, Some(Meaning::BuilderDecides.icon()), "You decide");
                ui.ctx().accesskit_node_builder(decide.id, |n| {
                    n.set_label(trf("You decide: {q}", &[("q", q)]));
                    n.set_description(hint.clone());
                });
                if decide.on_hover_text(&hint).clicked() {
                    out = Some(trf("About the open question “{q}”: decide it yourself, and tell me what you chose.", &[("q", q)]));
                }
            });
            ui.add_space(theme::space::XS);
        });
        cuts.push(ui.min_rect().bottom());
    };
    let (first, rest) = questions.split_at(questions.len().min(SHOWN));
    for (i, q) in first.iter().enumerate() {
        row(ui, i, q);
    }
    if !rest.is_empty() {
        // The rest unfold in place (#3104), each project's on its own. A disclosure, so screen
        // readers hear whether it is open; its words say what a click does next. Kept here rather
        // than read from egui's header, so the words can follow it.
        let id = key(root, "open-questions");
        let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let label = if open { tr("Show fewer") } else { trf("Show {n} more", &[("n", &rest.len().to_string())]) };
        let header = egui::CollapsingHeader::new(RichText::new(label).size(theme::SMALL).color(t.text_dim))
            .id_salt(id)
            .open(Some(open))
            .icon(widgets::disclosure_icon)
            .show_unindented(ui, |ui| {
                for (i, q) in rest.iter().enumerate() {
                    row(ui, SHOWN + i, q);
                }
            });
        // egui's header shows no keyboard focus of its own.
        widgets::focus_ring(ui, &header.header_response, header.header_response.rect);
        if header.header_response.clicked() {
            ui.data_mut(|d| d.insert_temp(id, !open));
            ui.ctx().request_repaint();
        }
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
/// and Remove. When they wait for the person, why, and "Send now", stay under the line, open or
/// not. `focus`: the keyboard was asked to come to the line.
fn queued_requests(ui: &mut Ui, root: &std::path::Path, q: &Queued, focus: bool, cuts: &mut Vec<f32>, t: &Tokens) -> QueuedOut {
    let mut out = QueuedOut::default();
    let open_id = key(root, "queued-open");
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let words = trf("Queued ({n})", &[("n", &q.items.len().to_string())]);
    let head = disclosure(ui, &words, open, Some(Meaning::Queue.icon()), t);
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
    if let (Some(why), Some(first)) = (&q.held, q.items.first()) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(why).size(theme::SMALL).color(t.text_dim));
            let send = ui.add_enabled(
                !q.changing,
                widgets::Button::new(widgets::ButtonKind::Secondary, "Send now").icon(Some(Meaning::Continue.icon())).size(theme::ControlSize::Small),
            );
            let what = crate::follow_ups::first_line(&first.text).to_string();
            let hint = trf("Starts “{request}” now, as your next request.", &[("request", &what)]);
            ui.ctx().accesskit_node_builder(send.id, |n| n.set_description(hint.clone()));
            if send.on_hover_text(&hint).clicked() {
                out.send_now = true;
            }
        });
        cuts.push(ui.min_rect().bottom());
    }
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), open_id.with("fold"), open);
    state.set_open(open);
    state.show_body_unindented(ui, |ui| {
        ui.add_space(theme::space::XS);
        if q.held.is_none() {
            ui.add(
                egui::Label::new(RichText::new(tr("They run one at a time, the first when this build finishes.")).size(theme::SMALL).color(t.text_dim)).wrap(),
            );
            ui.add_space(theme::space::XS);
        }
        for item in q.items {
            ui.push_id(("queued request", item.id), |ui| queued_row(ui, item, q, &mut out, t));
            cuts.push(ui.min_rect().bottom());
        }
    });
    out
}

/// One queued request: its first line, cut to the room left of its buttons, then Edit and Remove.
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
                ui.add(
                    egui::Label::new(RichText::new(if more { format!("{first} …") } else { first.to_string() }).color(t.text)).truncate().sense(Sense::hover()),
                )
            })
            .inner;
        // The whole request, as written: in the tooltip and in its name.
        let whole = item.text.clone();
        ui.ctx().accesskit_node_builder(words.id, |n| n.set_label(whole.clone()));
        words.on_hover_text(&item.text);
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
        let edit = edit.on_hover_text(hint);
        if edit.clicked() && edit_ready {
            out.edit = Some(item.id);
        }
        let remove = ui.add(remove);
        let name = trf("Remove: {request}", &[("request", first)]);
        ui.ctx().accesskit_node_builder(remove.id, |n| n.set_label(name));
        if remove.on_hover_text(tr("Takes it off the queue; it won't run.")).clicked() && !q.changing {
            out.remove = Some(item.id);
        }
    });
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

/// A wrapping disclosure: a chevron and the words, the whole row one control that says whether
/// it is open (egui's own header never wraps its title). `quiet`: smaller, dimmer words after this
/// icon, for what isn't urgent (the open questions, the queued requests).
fn disclosure(ui: &mut Ui, text: &str, open: bool, quiet: Option<&str>, t: &Tokens) -> egui::Response {
    let icon = theme::icon::SM;
    let gap = theme::space::SM;
    let lead = if quiet.is_some() { icon + gap } else { 0.0 };
    let wrap = (ui.available_width() - icon - gap - lead).max(0.0);
    let (font, colour) = if quiet.is_some() { (egui::FontId::proportional(theme::SMALL), t.text_dim) } else { (theme::semibold(theme::BODY), t.text) };
    let galley = egui::WidgetText::from(RichText::new(text).font(font)).into_galley(ui, Some(egui::TextWrapMode::Wrap), wrap, egui::TextStyle::Body);
    let height = galley.size().y.max(icon) + theme::space::XS * 2.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let h = widgets::hover_t(ui, &resp);
    if h > 0.0 {
        ui.painter().rect_filled(rect, t.r_sm(), theme::mix(Color32::TRANSPARENT, t.hover, h));
    }
    let chevron = Rect::from_min_size(
        egui::pos2(rect.left(), rect.top() + theme::space::XS + (galley.rows.first().map_or(icon, |r| r.height()) - icon) / 2.0),
        Vec2::splat(icon),
    );
    icons::paint(ui, chevron, if open { "chevron-down" } else { "chevron-right" }, icon, t.text_dim);
    if let Some(lead) = quiet {
        icons::paint(ui, chevron.translate(Vec2::new(icon + gap, 0.0)), lead, icon, t.text_dim);
    }
    ui.painter().galley(egui::pos2(rect.left() + icon + gap + lead, rect.top() + theme::space::XS), galley, colour);
    widgets::focus_ring(ui, &resp, rect);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, ui.is_enabled(), text));
    ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The step the plan is on: the one it's doing, else the first not done.
fn current(steps: &[PlanStep], running: bool) -> Option<&PlanStep> {
    let status = |s: &PlanStep| crate::project::plan_status_shown(s.status, running);
    steps.iter().find(|s| status(s) == PlanStatus::Doing).or_else(|| steps.iter().find(|s| status(s) != PlanStatus::Done))
}

/// The plan as one line: its steps as segments, how many are done and the words of the one it's
/// on; the line opens the whole plan and closes it again. Returns whether its fold control (shown
/// between builds) was pressed.
fn plan_line(ui: &mut Ui, root: &std::path::Path, p: &Plan, t: &Tokens) -> bool {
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
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), open_id.with("fold"), open);
    state.set_open(open);
    state.show_body_unindented(ui, |ui| {
        ui.add_space(theme::space::XS);
        crate::project::plan_steps(ui, p.steps, t, p.running);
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
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if open { tr("Hide the plan") } else { tr("Show the whole plan") })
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
mod page_tests {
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

    fn request(id: &str, title: &str, command: &str, at: u64) -> Request {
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

    fn ask(r: Request) -> FeedItem {
        FeedItem::Ask { request: r, answer: None, submission: None }
    }

    /// Nothing waits: every request in the feed answered, as the engine's write-back does, and the
    /// builder's open questions settled.
    fn answer_all(a: &mut CraftApp) {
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
                    let send = h.get_by_label("Send (Enter)").rect();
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

    fn with_plan(a: &mut CraftApp) {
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

    /// Open questions are one quiet line: under an approval, and alone. It opens in place by
    /// keyboard and says so. Alone, it is about one row tall, in a slim box of the region's, and
    /// the plan stays the pinned card.
    #[test]
    fn open_questions_are_one_line_that_opens_in_place() {
        // Under an approval.
        let mut h = page((1280.0, 820.0), 1.0, Mode::Beginner, |_| {});
        let line = h.get_by_role_and_label(Role::DisclosureTriangle, "1 open question");
        assert_eq!(line.accesskit_node().data().is_expanded(), Some(false));
        assert!(h.query_by_label(OPEN).is_none(), "folded: the question isn't shown");
        open_the_open_questions(&mut h);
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
