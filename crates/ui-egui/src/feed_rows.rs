//! The conversation as rows for craft-ui's `RichList` (R2.15): what each item of the feed shows, as
//! a [`RowPlan`], and the rows of a whole [`Feed`] in order. The page still draws the feed with
//! `feed_view` and `project`; nothing of the running app uses this yet.
//!
//! A plan holds only what decides a row's height. Whether a message is starred, ticked, located or
//! holds a find match is paint, so it is neither in a plan nor in a row's content, and none of it
//! measures a row again.
//!
//! A row's content comes from its item's own words, read once when [`Feed::unchanged_since`] says
//! the item may have changed, and from how it is shown ([`Shown`]). It doesn't need the plan, so
//! Markdown is read and the glossary searched only for the rows a list asks to see or measure.

use crate::i18n::{language, tr, trf};
use crate::project::{check_title, command_in, is_fresh_conversation_note};
use crate::state::{Feed, FeedItem};
use crate::theme::{ControlSize, icon, leading, pad, space};
use crate::{chat, feed_view, glossary, message_actions, needs_you, theme};
use craft_anything_ai::rebuild::feed::FeedId;
use craft_anything_engine::feed::FeedStamp;
use craft_anything_engine::inbox::{Request, RequestKind};
use craft_anything_engine::workspace::{CheckResult, rounds};
use craft_behavior::{ContentHash, DisplayOrder, FixedPart, FlowItem, Insets, PartRef, PlanBlock, RowPlan, TextSpan, TextSpec};
use craft_theme::TypeRole;
use craft_ui::list::{CardKind, CardPaint, PlanRow, RichRows};
use craft_ui::primitives::{HAlign, PlanRecipe, SpanPaint};
use egui::{Margin, Vec2};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

/// What a stretch of text is, as its [`TextSpan::paint`] number.
pub mod ink {
    pub const TEXT: u32 = 0;
    pub const DIM: u32 = 1;
    pub const FAINT: u32 = 2;
    /// The mark before a list entry.
    pub const BULLET: u32 = 3;
    /// `code` within a sentence.
    pub const CODE: u32 = 4;
    /// A requirement that isn't met.
    pub const WARNING: u32 = 5;
    /// A word of the glossary: this number and up, by its place in [`crate::glossary::GLOSSARY`].
    pub const GLOSSARY: u32 = 1000;
}

/// What a frame is, as the paint number of its [`PlanBlock::Card`].
///
/// [`PlanBlock::Card`]: craft_behavior::PlanBlock::Card
pub mod frame {
    /// No frame: it only keeps its content off the edges.
    pub const ROOM: u32 = 0;
    /// The person's message.
    pub const BUBBLE: u32 = 1;
    pub const CODE: u32 = 2;
    pub const CARD: u32 = 3;
    /// A question or an approval, whole or as one row.
    pub const ASK: u32 = 4;
    pub const FAILURE: u32 = 5;
}

/// The parts of a row the app draws itself, in the room the plan keeps for them.
pub mod part {
    use craft_behavior::PartKey;
    /// Who said the message, and in a narrow column its actions.
    pub const SPEAKER: PartKey = PartKey::new("speaker");
    /// The line a run of work folds into.
    pub const WORK: PartKey = PartKey::new("work");
    /// One tool call, by its place.
    pub const TOOL: PartKey = PartKey::new("tool");
    /// A line that opens or folds what is under it.
    pub const FOLD: PartKey = PartKey::new("fold");
    /// "Show more" or "Show less", at the foot of its room.
    pub const MORE: PartKey = PartKey::new("more");
    /// The builder is still writing.
    pub const THINKING: PartKey = PartKey::new("thinking");
    /// A button, by its place.
    pub const BUTTON: PartKey = PartKey::new("button");
    /// The field a question is answered in, with its Send.
    pub const FIELD: PartKey = PartKey::new("field");
    /// A page that was compared, by its place.
    pub const PAGE: PartKey = PartKey::new("page");
    /// The names over the two pictures of a check, and the pictures.
    pub const SHOT_NAMES: PartKey = PartKey::new("shot-names");
    pub const SHOTS: PartKey = PartKey::new("shots");
}

/// How high a line of text is for its size. Figtree's own is 1.2 of it.
const LINE: f32 = 1.2;
/// Between two things under each other, as egui's layouts have it here.
const BETWEEN: f32 = space::SM;
/// What a paragraph's first line, and a line beside an icon, have over their words to be as tall as
/// a small control.
const PARAGRAPH_LEAD: f32 = ControlSize::Small.height() - theme::BODY * LINE;
/// The widest line of the person's message.
const BUBBLE_TEXT: f32 = 560.0;
/// The tallest a check's pictures show.
const SHOT_MAX: f32 = 320.0;
/// The room for them until their sizes are known.
const SHOT_LOADING: f32 = 120.0;
const CARD_LINE: f32 = 1.0;
const ASK_LINE: f32 = 1.5;

/// A row of the conversation. It stays the same while its item is there, as words are added to it,
/// and as the run it is in folds and opens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    /// An item of the feed.
    Item(FeedId),
    /// The line of a run of work, by the run's first item. The items are rows of their own while the
    /// run is open.
    Run(FeedId),
}

/// The width of a button: its words (untranslated), whether it has an icon, and its size.
pub type ButtonWidth<'a> = &'a dyn Fn(&str, bool, ControlSize) -> f32;

/// The pictures of a check, once it is known that it has both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shots {
    Loading,
    /// The sizes of the original's and of the build's.
    Ready([Vec2; 2]),
}

/// How all of the conversation is shown, where that changes a height.
pub struct Look<'a> {
    /// Advanced mode: tool calls show, and the glossary doesn't.
    pub advanced: bool,
    /// How wide the conversation is.
    pub width: f32,
    /// A build is going on.
    pub running: bool,
    /// The positions a question about the build is shown before ([`feed_view::blocks`]).
    pub breaks: &'a [usize],
    /// The requests "Needs you" shows, by id, with the title each has there ([`needs_you::title`]).
    pub in_region: &'a HashMap<String, String>,
    /// The requests whose answer is on its way, by id.
    pub sending: &'a [String],
    /// The last failure offers what to do next, with these words on the last run.
    pub retry: Option<Option<String>>,
    /// The pictures of the checks.
    pub shots: &'a HashMap<FeedId, Shots>,
    pub button: ButtonWidth<'a>,
}

impl Look<'_> {
    /// All that changes many rows at once. The width counts only by where the messages' actions go.
    fn hash(&self, toggles: u64) -> u128 {
        let mut hash = Hash::new();
        let Look { advanced, width, running, breaks, in_region, sending, retry, shots, button } = self;
        let beside = message_actions::beside(*width);
        // One label stands for the fonts all of them are drawn in.
        let sample = button("Allow once", false, ControlSize::Medium).to_bits();
        // These have no order.
        let shots = shots.iter().fold(0, |all, shot| all ^ Hash::of(&shot));
        let in_region = in_region.iter().fold(0, |all, request| all ^ Hash::of(&request));
        let _ = write!(hash, "{advanced}{beside}{running}{breaks:?}{in_region}{sending:?}{retry:?}{shots}{sample}{toggles}{}", language());
        hash.0
    }
}

/// How one item is shown, where that changes its height.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub advanced: bool,
    /// A message's actions are beside it, not over it.
    pub beside: bool,
    /// The builder is named over it.
    pub named: bool,
    /// The person changed what is folded: a long message is whole, an approval's details and the
    /// requirements that are met show, the tool calls of a piece of work don't.
    pub toggled: bool,
    pub request: Waiting,
    /// A failure offers what to do next, with these words on the last run.
    pub retry: Option<Option<String>>,
    pub shots: Option<Shots>,
}

/// How a request that has no answer is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Waiting {
    /// With its choices.
    #[default]
    Card,
    /// As one row with this title that leads to "Needs you".
    Elsewhere(String),
    /// As a card whose answer is on its way.
    Sending,
}

/// A 128-bit FNV-1a hash of what is written to it.
struct Hash(u128);

impl Hash {
    const fn new() -> Self {
        Hash(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d)
    }

    fn of(what: &impl std::fmt::Debug) -> u128 {
        let mut hash = Hash::new();
        let _ = write!(hash, "{what:?}");
        hash.0
    }
}

impl std::fmt::Write for Hash {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        for byte in text.bytes() {
            self.0 = (self.0 ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
        }
        Ok(())
    }
}

// ---- plans --------------------------------------------------------------------------------------

/// The plan of `item`; `None` for one that shows nothing here (the plan is pinned over the prompt
/// box, and Simple mode hides tool calls).
pub fn item_plan(item: &FeedItem, shown: &Shown, button: ButtonWidth<'_>) -> Option<RowPlan> {
    let mut blocks = Blocks::default();
    match item {
        FeedItem::Plan(_) | FeedItem::PlanDismissed => return None,
        FeedItem::Work { .. } if !shown.advanced => return None,
        FeedItem::User(user) => person(&mut blocks, user.text(), shown),
        FeedItem::Agent { text, streaming } => builder(&mut blocks, text, *streaming, shown),
        FeedItem::Step { text, .. } => blocks.text(activity(text)),
        FeedItem::Paused => blocks.text(activity(&tr("Paused."))),
        FeedItem::Work { tools, notes } => work(&mut blocks, tools, notes, shown.toggled),
        FeedItem::Ask { request, answer, .. } => match &shown.request {
            Waiting::Elsewhere(title) if answer.is_none() => asked_elsewhere(&mut blocks, title),
            _ => ask(&mut blocks, request, answer.as_deref(), shown, button),
        },
        FeedItem::Check(check) => check_card(&mut blocks, check, shown),
        FeedItem::Error { message, remediation, log } => failure(&mut blocks, message, remediation.as_deref(), log.is_some(), shown, button),
    }
    Some(blocks.row())
}

/// The line a run of finished work folds into, under the builder's name where its answer starts.
fn run_plan(named: bool) -> RowPlan {
    let mut blocks = Blocks::default();
    if named {
        blocks.fixed(icon::MD, part::SPEAKER);
        blocks.gap(BETWEEN);
    }
    blocks.fixed(ControlSize::Small.height(), part::WORK);
    blocks.row()
}

fn person(blocks: &mut Blocks, text: &str, shown: &Shown) {
    blocks.fixed(if shown.beside { icon::MD } else { ControlSize::Small.height() }, part::SPEAKER);
    blocks.gap(BETWEEN);
    let bubble = card(frame::BUBBLE, insets(pad::ROW, 0.0), Some(BUBBLE_TEXT + pad::ROW.sum().x), |blocks| {
        blocks.text(TextSpec::new(text));
    });
    // The bubble keeps clear of the actions beside it.
    let actions = if shown.beside { message_actions::width() } else { 0.0 };
    blocks.0.push(card(frame::ROOM, beside(space::XS + actions, 0.0), None, |blocks| blocks.0.push(bubble)));
}

/// Room at the sides only.
fn beside(start: f32, end: f32) -> Insets {
    let mut room = Insets::default();
    (room.start, room.end) = (start, end);
    room
}

fn builder(blocks: &mut Blocks, text: &str, streaming: bool, shown: &Shown) {
    let line = ControlSize::Small.height();
    if shown.named || !shown.beside {
        blocks.fixed(if shown.beside { icon::MD } else { line }, part::SPEAKER);
        blocks.gap(BETWEEN);
    }
    let words = if streaming { rounds::shown_streaming(text) } else { rounds::shown_reply(text) };
    let end = if shown.beside { message_actions::width() + space::SM } else { 0.0 };
    blocks.0.push(card(frame::ROOM, beside(feed_view::GUTTER, end), None, |blocks| {
        let words = prose(words.trim(), !shown.advanced);
        let more = FixedPart { extent: BETWEEN + line, part: part::MORE.into() };
        if streaming {
            blocks.0.extend(words);
            blocks.gap(BETWEEN);
            blocks.fixed(THINKING, part::THINKING);
        } else if shown.toggled {
            blocks.0.extend(words);
            blocks.fixed(more.extent, more.part);
        } else {
            let most = (feed_view::PROSE_LINES * theme::BODY * LINE).round() + more.extent;
            blocks.0.push(PlanBlock::Clamp { max_extent: most, more, blocks: words.into() });
        }
    }));
}

/// The height of [`crate::widgets::thinking`].
const THINKING: f32 = 14.0;

/// The builder's light Markdown, read as [`chat::rich_text`] does: headings, bullets, code fences,
/// **bold** and `code`, with the glossary's words marked when `with_glossary`.
pub fn prose(text: &str, with_glossary: bool) -> Vec<PlanBlock> {
    #[cfg(test)]
    counts::add(&counts::PARSED);
    let mut blocks = Blocks::default();
    let mut code: Option<String> = None;
    // The room before the next block: what lies between two, and an empty line's.
    let mut gap = 0.0;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            code = match code {
                Some(code) => {
                    code_block(&mut blocks, &mut gap, &code);
                    None
                }
                None => Some(String::new()),
            };
            continue;
        }
        if let Some(code) = &mut code {
            code.push_str(line);
            code.push('\n');
            continue;
        }
        let line = line.trim_start();
        if line.is_empty() {
            gap += space::XS;
            continue;
        }
        if let Some(heading) = ["### ", "## ", "# "].iter().find_map(|mark| line.strip_prefix(mark)) {
            blocks.gap(std::mem::replace(&mut gap, BETWEEN));
            let mut words = span(heading, ink::TEXT);
            words.strong = true;
            blocks.text(sized(vec![words], theme::BODY + 2.0));
            continue;
        }
        let entry = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
        blocks.gap(std::mem::replace(&mut gap, BETWEEN) + PARAGRAPH_LEAD);
        blocks.text(TextSpec::spans(paragraph(entry.unwrap_or(line), entry.is_some(), with_glossary)));
    }
    if let Some(code) = code.filter(|code| !code.is_empty()) {
        code_block(&mut blocks, &mut gap, &code);
    }
    blocks.0
}

fn code_block(blocks: &mut Blocks, gap: &mut f32, code: &str) {
    blocks.gap(std::mem::replace(gap, BETWEEN));
    blocks.0.push(card(frame::CODE, insets(pad::PANEL, 0.0), None, |blocks| {
        blocks.text(mono(code.trim_end(), theme::CAPTION, ink::TEXT));
    }));
}

fn paragraph(text: &str, bullet: bool, with_glossary: bool) -> Vec<TextSpan> {
    let mut spans = Vec::new();
    if bullet {
        spans.push(span("  •  ", ink::BULLET));
    }
    for (bold, part) in text.split("**").enumerate().map(|(at, part)| (at % 2 == 1, part)) {
        for (code, piece) in part.split('`').enumerate().map(|(at, piece)| (at % 2 == 1, piece)) {
            if piece.is_empty() {
                continue;
            }
            let from = spans.len();
            if code {
                let mut words = span(piece, ink::CODE);
                words.mono = true;
                spans.push(words);
                continue;
            }
            if with_glossary {
                #[cfg(test)]
                counts::add(&counts::SEARCHED);
                spans.extend(glossary::segments(piece).iter().map(|(run, meaning)| span(run, meaning.map_or(ink::TEXT, glossary_ink))));
            } else {
                spans.push(span(piece, ink::TEXT));
            }
            spans.iter_mut().skip(from).for_each(|span| span.strong = bold);
        }
    }
    spans
}

fn glossary_ink(meaning: &str) -> u32 {
    let at = glossary::GLOSSARY.iter().position(|(_, of)| *of == meaning).and_then(|at| u32::try_from(at).ok());
    at.map_or(ink::TEXT, |at| ink::GLOSSARY + at)
}

/// The meaning of the glossary's word that `ink` marks.
pub fn meaning(ink: u32) -> Option<&'static str> {
    let at = usize::try_from(ink.checked_sub(ink::GLOSSARY)?).ok()?;
    glossary::GLOSSARY.get(at).map(|(_, meaning)| *meaning)
}

/// A step's words, in line with the messages'.
fn activity(text: &str) -> TextSpec {
    let mut spec = sized(vec![span(text, ink::DIM)], theme::SMALL);
    spec.indent = feed_view::GUTTER;
    spec
}

fn work(blocks: &mut Blocks, tools: &[(String, Option<bool>)], notes: &[String], folded: bool) {
    blocks.fixed(fold_line(theme::CAPTION), part::FOLD);
    if folded {
        return;
    }
    let mut gap = BETWEEN;
    for at in 0..tools.len() {
        blocks.gap(std::mem::replace(&mut gap, space::XS));
        blocks.fixed(leading(theme::CODE), part::TOOL.at(at as u64));
    }
    let mut line = |blocks: &mut Blocks, text: &str, italic: bool| {
        blocks.gap(std::mem::replace(&mut gap, space::XS));
        let mut words = span(text, ink::FAINT);
        words.italic = italic;
        let mut spec = sized(vec![words], theme::CAPTION);
        spec.indent = feed_view::GUTTER;
        blocks.text(spec);
    };
    for note in notes {
        line(blocks, note, true);
    }
    let failed = tools.iter().filter(|(_, done)| *done == Some(false)).count();
    if failed > 0 {
        line(blocks, &trf("{n} step(s) didn't work and were retried or skipped.", &[("n", &failed.to_string())]), false);
    }
}

fn asked_elsewhere(blocks: &mut Blocks, title: &str) {
    blocks.0.push(card(frame::ASK, Insets::uniform(space::SM), None, |blocks| {
        let mut title = span(title, ink::TEXT);
        title.strong = true;
        let mut spec = TextSpec::spans(vec![title, span("  ", ink::DIM), span(&tr("waiting for your answer below"), ink::DIM)]);
        spec.indent = icon::MD + space::SM;
        blocks.text(spec);
    }));
}

fn ask(blocks: &mut Blocks, request: &Request, answer: Option<&str>, shown: &Shown, button: ButtonWidth<'_>) {
    let approval = request.kind == RequestKind::Approval;
    blocks.0.push(card(frame::ASK, insets(pad::CARD, ASK_LINE), None, |blocks| {
        title(blocks, &needs_you::heading(request));
        if !request.detail.is_empty() {
            blocks.gap(BETWEEN);
            if approval {
                blocks.fixed(fold_line(theme::CAPTION), part::FOLD);
                if shown.toggled {
                    blocks.gap(BETWEEN);
                    let mut detail = mono(&request.detail, theme::CODE, ink::DIM);
                    detail.indent = feed_view::GUTTER;
                    blocks.text(detail);
                }
            } else {
                blocks.text(TextSpec::spans(vec![span(&request.detail, ink::DIM)]));
            }
        }
        blocks.gap(BETWEEN + space::SM);
        if let Some(answer) = answer {
            blocks.text(TextSpec::spans(vec![span(&trf("You answered: {a}", &[("a", answer)]), ink::FAINT)]));
            return;
        }
        if shown.request == Waiting::Sending {
            blocks.text(TextSpec::new(tr("Sending your answer…")));
            blocks.gap(BETWEEN);
        }
        if approval {
            let why = tr("This is outside what the builder may do on its own. Nothing happens until you say so.");
            blocks.text(sized(vec![span(&why, ink::FAINT)], theme::CAPTION));
            blocks.gap(BETWEEN + space::XS);
            let always = request.action.is_some().then_some("Always for this project");
            let choices = ["Allow once"].into_iter().chain(always).chain(["Don't allow"]);
            blocks.buttons(choices.map(|label| (label, false)), button);
            return;
        }
        blocks.buttons(request.choices.iter().map(|choice| (choice.as_str(), false)), button);
        if request.allow_text {
            if !request.choices.is_empty() {
                blocks.gap(BETWEEN);
            }
            blocks.gap(space::XS);
            blocks.fixed(ControlSize::Medium.height(), part::FIELD);
        }
    }));
}

fn check_card(blocks: &mut Blocks, check: &CheckResult, shown: &Shown) {
    blocks.0.push(card(frame::CARD, insets(pad::CARD, CARD_LINE), None, |blocks| {
        title(blocks, &check_title(check));
        if shown.advanced || check.similarity.is_none() {
            blocks.gap(BETWEEN);
            blocks.text(spaced(vec![span(&check.note, ink::DIM)], theme::CAPTION));
        }
        claims(blocks, check, shown.toggled);
        for at in 0..if check.pages.len() > 1 { check.pages.len() } else { 0 } {
            blocks.gap(if at == 0 { BETWEEN + space::SM } else { BETWEEN });
            blocks.fixed(ControlSize::Medium.height(), part::PAGE.at(at as u64));
        }
        let Some(shots) = shown.shots.filter(|_| check.similarity.is_some()) else { return };
        blocks.gap(BETWEEN + space::SM);
        blocks.fixed((theme::LABEL * LINE).round(), part::SHOT_NAMES);
        blocks.gap(BETWEEN);
        match shots {
            Shots::Loading => blocks.fixed(SHOT_LOADING, part::SHOTS),
            // Both as one picture with the gap between them, cut at the height each is cut at.
            Shots::Ready([original, built]) => {
                let height = |of: Vec2| if of.x > 0.0 { of.y / of.x * original.x } else { 0.0 };
                let size = Vec2::new(original.x * 2.0 + space::MD, height(original).max(height(built)));
                let both = PlanBlock::Media { size, max: Vec2::INFINITY, part: part::SHOTS.into() };
                let none = FixedPart { extent: 0.0, part: part::SHOTS.into() };
                blocks.0.push(PlanBlock::Clamp { max_extent: SHOT_MAX, more: none, blocks: vec![both].into() });
            }
        }
    }));
}

/// What the build must do: how many hold, those that don't, what wasn't compared, and those that
/// hold behind a line that opens.
fn claims(blocks: &mut Blocks, check: &CheckResult, open: bool) {
    if check.claims.is_empty() && check.unknowns.is_empty() {
        return;
    }
    blocks.gap(space::SM);
    let line = |blocks: &mut Blocks, text: &str, ink: u32| {
        let mut spec = spaced(vec![span(text, ink)], theme::SMALL);
        spec.indent = icon::SM + space::SM;
        let lead = (ControlSize::Small.height() - leading(theme::SMALL)) / 2.0;
        blocks.gap(BETWEEN + lead);
        blocks.text(spec);
        blocks.gap(lead);
    };
    let held = check.claims.iter().filter(|claim| claim.passed).count();
    if !check.claims.is_empty() {
        let words = trf("{held} of {n} requirements met", &[("held", &held.to_string()), ("n", &check.claims.len().to_string())]);
        blocks.gap(BETWEEN);
        blocks.text(sized(vec![span(&words, ink::DIM)], theme::SMALL));
    }
    for claim in check.claims.iter().filter(|claim| !claim.passed) {
        line(blocks, &claim.words(), ink::WARNING);
    }
    for unknown in &check.unknowns {
        line(blocks, &trf("Not compared yet: {what}", &[("what", unknown)]), ink::DIM);
    }
    if held > 0 {
        blocks.gap(BETWEEN);
        blocks.fixed(fold_line(theme::SMALL), part::FOLD);
        for claim in check.claims.iter().filter(|claim| open && claim.passed) {
            line(blocks, &claim.title, ink::DIM);
        }
    }
}

fn failure(blocks: &mut Blocks, message: &str, remediation: Option<&str>, log: bool, shown: &Shown, button: ButtonWidth<'_>) {
    let mut inset = insets(pad::TIGHT, 0.0);
    inset.start += icon::MD + space::SM;
    blocks.0.push(card(frame::FAILURE, inset, None, |blocks| {
        blocks.text(spaced(vec![span(message, ink::TEXT)], theme::SMALL));
        if let Some(fix) = remediation {
            blocks.gap(BETWEEN);
            blocks.text(spaced(vec![span(fix, ink::DIM)], theme::SMALL));
        }
        if log {
            blocks.gap(BETWEEN + space::XS);
            blocks.fixed(ControlSize::Small.height(), part::BUTTON);
        }
        let Some(last_run) = &shown.retry else { return };
        blocks.gap(BETWEEN + space::SM);
        let copy = remediation.and_then(command_in).map(|_| "Copy the command");
        blocks.buttons(["Try again", "It's done"].into_iter().chain(copy).map(|label| (label, true)), button);
        if let Some(words) = last_run {
            blocks.gap(BETWEEN);
            blocks.text(sized(vec![span(words, ink::DIM)], theme::SMALL));
        }
    }));
}

/// A card's title, in line with what its icon leaves.
fn title(blocks: &mut Blocks, text: &str) {
    let mut words = span(text, ink::TEXT);
    words.strong = true;
    let mut spec = TextSpec::spans(vec![words]);
    spec.indent = icon::LG + space::SM;
    blocks.gap(PARAGRAPH_LEAD / 2.0);
    blocks.text(spec);
    blocks.gap(PARAGRAPH_LEAD / 2.0);
}

/// The height of a section's line that opens it, with its label at `size`: egui's own, which has a
/// button's padding.
fn fold_line(size: f32) -> f32 {
    (size * LINE).round() + ControlSize::Medium.height() - theme::BODY * LINE
}

fn span(text: &str, ink: u32) -> TextSpan {
    let mut span = TextSpan::new(text);
    span.paint = ink;
    span
}

fn sized(spans: Vec<TextSpan>, size: f32) -> TextSpec {
    let mut spec = TextSpec::spans(spans);
    spec.scale = size / theme::BODY;
    spec
}

/// Text at `size` with the air between its lines that [`leading`] gives.
fn spaced(spans: Vec<TextSpan>, size: f32) -> TextSpec {
    let mut spec = sized(spans, size);
    // Of the font's row, which craft-ui takes up to a whole point.
    spec.line_spacing = Some(leading(size) / (size * LINE).ceil());
    spec
}

/// Code, which reads left to right in every language.
fn mono(text: &str, size: f32, ink: u32) -> TextSpec {
    let mut spec = TextSpec::spans(vec![span(text, ink)]).role(TypeRole::Mono);
    // The app's look has the role at this size.
    spec.scale = size / theme::LABEL;
    spec.ltr = true;
    spec
}

fn insets(margin: Margin, line: f32) -> Insets {
    let side = |of: i8| f32::from(of) + line;
    let mut insets = beside(side(margin.left), side(margin.right));
    (insets.top, insets.bottom) = (side(margin.top), side(margin.bottom));
    insets
}

fn card(paint: u32, inset: Insets, max_width: Option<f32>, fill: impl FnOnce(&mut Blocks)) -> PlanBlock {
    let mut blocks = Blocks::default();
    fill(&mut blocks);
    PlanBlock::Card { inset, max_width, paint, blocks: blocks.0.into() }
}

#[derive(Default)]
struct Blocks(Vec<PlanBlock>);

impl Blocks {
    fn text(&mut self, spec: TextSpec) {
        self.0.push(PlanBlock::Text(spec));
    }

    fn gap(&mut self, height: f32) {
        if height > 0.0 {
            self.0.push(PlanBlock::Gap(height));
        }
    }

    fn fixed(&mut self, extent: f32, part: impl Into<PartRef>) {
        self.0.push(PlanBlock::Fixed(FixedPart { extent, part: part.into() }));
    }

    /// Buttons side by side, by their words and whether they have an icon.
    fn buttons<'b>(&mut self, labels: impl IntoIterator<Item = (&'b str, bool)>, width: ButtonWidth<'_>) {
        let size = ControlSize::Medium;
        let item = |(at, (label, icon)): (usize, (&str, bool))| {
            let size = Vec2::new(width(label, icon, size), size.height());
            FlowItem { size, part: part::BUTTON.at(at as u64) }
        };
        let items: Vec<_> = labels.into_iter().enumerate().map(item).collect();
        if !items.is_empty() {
            self.0.push(PlanBlock::Flow { items, gap: BETWEEN, line_gap: BETWEEN });
        }
    }

    /// A row of these, with the room before the next.
    fn row(mut self) -> RowPlan {
        self.gap(chat::MESSAGE_GAP + BETWEEN);
        RowPlan::new(self.0)
    }
}

/// The looks of a row's texts and frames. What the app draws in the parts, and what lies behind a
/// row, are its caller's.
pub fn dress(row: PlanRow<'_>) -> PlanRow<'_> {
    row.spans(|ink| match ink {
        ink::DIM | ink::FAINT => SpanPaint::new().muted(),
        ink::GLOSSARY.. => SpanPaint::new().underline(),
        _ => SpanPaint::new(),
    })
    .cards(|frame| match frame {
        frame::BUBBLE => CardPaint::new(CardKind::Accent).align(HAlign::End),
        frame::CODE => CardPaint::new(CardKind::Sunken).wide(),
        frame::CARD | frame::ASK | frame::FAILURE => CardPaint::new(CardKind::Raised).wide(),
        _ => CardPaint::default().wide(),
    })
}

// ---- rows ---------------------------------------------------------------------------------------

/// One row: the feed's items it stands for, how it is shown, and what its height comes from.
struct Row {
    key: RowKey,
    items: Range<usize>,
    shown: Shown,
    /// After this row, the builder has been named since the person last spoke.
    named: bool,
    content: ContentHash,
}

/// The rows of a conversation, kept from frame to frame and brought up to date with
/// [`refresh`](Self::refresh).
#[derive(Default)]
pub struct FeedRows {
    /// The feed and the look the rows were made from.
    made_from: Option<(FeedStamp, u128)>,
    /// What each item holds, as a hash.
    prints: Vec<u128>,
    rows: Vec<Row>,
    places: HashMap<RowKey, usize>,
    /// The rows the person folded or opened, and how often.
    toggled: HashSet<RowKey>,
    toggles: u64,
    revision: u64,
    plans: RefCell<Plans>,
}

/// The plans of the rows shown or measured last.
#[derive(Default)]
struct Plans {
    kept: HashMap<RowKey, Plan>,
    uses: u64,
}

struct Plan {
    content: ContentHash,
    plan: Arc<RowPlan>,
    used: u64,
}

/// The plans kept at once: more than a list builds or places around its view.
const PLANS_KEPT: usize = 1024;

impl FeedRows {
    /// Opens or folds a row: a run of work, a long message, an approval's details, the requirements
    /// that are met, a piece of work's tool calls.
    pub fn toggle(&mut self, key: &RowKey) {
        if !self.toggled.remove(key) {
            self.toggled.insert(key.clone());
        }
        self.toggles += 1;
    }

    pub fn is_toggled(&self, key: &RowKey) -> bool {
        self.toggled.contains(key)
    }

    /// Brings the rows up to date with `feed` and `look`, at the cost of the items since the first
    /// that changed. A look that changed goes through all rows, but reads no item again.
    pub fn refresh(&mut self, feed: &Feed, look: &Look<'_>) {
        let now = (feed.stamp(), look.hash(self.toggles));
        if self.made_from == Some(now) {
            return;
        }
        let same = self.made_from.map_or(0, |(stamp, _)| feed.unchanged_since(stamp));
        self.prints.truncate(same);
        self.prints.extend(feed.iter().skip(self.prints.len()).map(fingerprint));
        // A run of work reaches from one other item to the next, so the rows after the last of those
        // before the change are made again; so is a failure there, which shows more while it is last.
        let looks_same = self.made_from.is_some_and(|(_, look)| look == now.1);
        let before = feed.get(..if looks_same { same } else { 0 }).unwrap_or_default();
        let after_last = |of: &dyn Fn(&FeedItem) -> bool, items: &[FeedItem]| items.iter().rposition(of).map_or(0, |at| at + 1);
        let from = after_last(&|item| feed_view::breaks_work(item, look.advanced), before);
        let from = after_last(&|item| !matches!(item, FeedItem::Error { .. }) && !is_fresh_conversation_note(item), before.get(..from).unwrap_or_default());
        let kept = self.rows.partition_point(|row| row.items.start < from);
        for row in self.rows.drain(kept..) {
            self.places.remove(&row.key);
        }
        self.made_from = Some(now);
        self.revision += 1;
        let breaks: Vec<usize> = look.breaks.iter().filter_map(|at| at.checked_sub(from)).collect();
        for block in feed_view::blocks(feed.get(from..).unwrap_or_default(), look.advanced, &breaks, look.running) {
            match block {
                feed_view::Block::Item(at) => self.item(feed, look, from + at),
                feed_view::Block::Run(run) => self.run(feed, look, from + run.start..from + run.end),
            }
        }
    }

    fn named(&self) -> bool {
        self.rows.last().is_some_and(|row| row.named)
    }

    fn push(&mut self, row: Row) {
        self.places.insert(row.key.clone(), self.rows.len());
        self.rows.push(row);
    }

    fn run(&mut self, feed: &Feed, look: &Look<'_>, run: Range<usize>) {
        let Some(first) = feed.id(run.start) else { return };
        let key = RowKey::Run(first);
        let shown = Shown { named: !self.named(), ..Shown::default() };
        let is_open = self.is_toggled(&key);
        self.push(Row { key, items: run.clone(), content: ContentHash(Hash::of(&("run", shown.named))), shown, named: true });
        if is_open {
            run.for_each(|at| self.item(feed, look, at));
        }
    }

    fn item(&mut self, feed: &Feed, look: &Look<'_>, at: usize) {
        let (Some(item), Some(id), Some(print)) = (feed.get(at), feed.id(at), self.prints.get(at).copied()) else { return };
        let was_named = self.named();
        let mut shown = Shown { advanced: look.advanced, beside: message_actions::beside(look.width), ..Shown::default() };
        let mut named = was_named;
        match item {
            FeedItem::Plan(_) | FeedItem::PlanDismissed => return,
            FeedItem::Work { .. } if !look.advanced => return,
            FeedItem::User(_) => named = false,
            FeedItem::Agent { .. } => {
                shown.named = !was_named;
                named = true;
            }
            FeedItem::Ask { request, answer: None, .. } => {
                shown.request = match look.in_region.get(&request.id) {
                    Some(title) => Waiting::Elsewhere(title.clone()),
                    None if look.sending.contains(&request.id) => Waiting::Sending,
                    None => Waiting::Card,
                };
            }
            FeedItem::Check(_) => shown.shots = look.shots.get(&id).copied(),
            FeedItem::Error { .. } if feed.iter().skip(at + 1).all(is_fresh_conversation_note) => {
                shown.retry.clone_from(&look.retry);
            }
            FeedItem::Ask { .. } | FeedItem::Error { .. } | FeedItem::Step { .. } | FeedItem::Paused | FeedItem::Work { .. } => {}
        }
        let key = RowKey::Item(id);
        shown.toggled = self.is_toggled(&key);
        let content = ContentHash(Hash::of(&(print, &shown, language(), button_print(item, look))));
        self.push(Row { key, items: at..at + 1, shown, named, content });
    }

    fn row(&self, at: usize) -> Option<&Row> {
        self.rows.get(at)
    }

    /// The feed's items that row `at` stands for: one, or a whole run of work.
    pub fn items(&self, at: usize) -> Range<usize> {
        self.row(at).map_or(0..0, |row| row.items.clone())
    }

    fn kept(&self, row: &Row) -> Option<Arc<RowPlan>> {
        let mut plans = self.plans.borrow_mut();
        plans.uses += 1;
        let uses = plans.uses;
        let found = plans.kept.get_mut(&row.key).filter(|found| found.content == row.content)?;
        found.used = uses;
        Some(Arc::clone(&found.plan))
    }

    fn keep(&self, row: &Row, plan: &Arc<RowPlan>) {
        let mut plans = self.plans.borrow_mut();
        if plans.kept.len() >= PLANS_KEPT {
            // The half used longest ago goes.
            let mut used: Vec<u64> = plans.kept.values().map(|plan| plan.used).collect();
            let (_, middle, _) = used.select_nth_unstable(PLANS_KEPT / 2);
            let middle = *middle;
            plans.kept.retain(|_, plan| plan.used > middle);
        }
        let used = plans.uses;
        plans.kept.insert(row.key.clone(), Plan { content: row.content, plan: Arc::clone(plan), used });
    }
}

/// What an item holds. All of it counts: what changes no height costs one more measuring of a row,
/// and nothing that does can be forgotten.
fn fingerprint(item: &FeedItem) -> u128 {
    #[cfg(test)]
    counts::add(&counts::READ);
    Hash::of(item)
}

/// The fonts of an item's buttons, for the kinds that have some.
fn button_print(item: &FeedItem, look: &Look<'_>) -> Option<u32> {
    matches!(item, FeedItem::Ask { .. } | FeedItem::Error { .. }).then(|| (look.button)("Allow once", false, ControlSize::Medium).to_bits())
}

/// [`FeedRows`] with the feed and the look they were last refreshed with, for a `RichList`.
pub struct Rows<'a> {
    pub rows: &'a FeedRows,
    pub feed: &'a Feed,
    pub button: ButtonWidth<'a>,
}

impl DisplayOrder<RowKey> for Rows<'_> {
    fn len(&self) -> usize {
        self.rows.rows.len()
    }

    fn key(&self, at: usize) -> RowKey {
        #[cfg(test)]
        counts::add(&counts::KEYS);
        // A list asks only for rows there are.
        self.rows.rows[at].key.clone()
    }

    fn index_of(&self, key: &RowKey) -> Option<usize> {
        self.rows.places.get(key).copied()
    }

    fn revision(&self) -> Option<u64> {
        Some(self.rows.revision)
    }
}

impl RichRows<RowKey> for Rows<'_> {
    fn plan(&self, at: usize) -> Arc<RowPlan> {
        let Some(row) = self.rows.row(at) else { return Arc::default() };
        if let Some(plan) = self.rows.kept(row) {
            return plan;
        }
        let plan = match (&row.key, self.feed.get(row.items.start)) {
            (RowKey::Item(_), Some(item)) => item_plan(item, &row.shown, self.button).unwrap_or_default(),
            _ => run_plan(row.shown.named),
        };
        let plan = Arc::new(plan);
        self.rows.keep(row, &plan);
        plan
    }

    fn content(&self, at: usize) -> ContentHash {
        self.rows.row(at).map_or_else(|| RowPlan::default().content_hash(), |row| row.content)
    }

    fn recipe(&self, at: usize) -> PlanRecipe {
        // A message is read where it is measured. The rest is quick to plan, and may have buttons.
        let message = self.rows.row(at).filter(|row| self.rows.kept(row).is_none()).and_then(|row| {
            let item = self.feed.get(row.items.start).filter(|item| matches!(item, FeedItem::Agent { .. } | FeedItem::User(_)))?;
            Some((item.clone(), row.shown.clone()))
        });
        match message {
            Some((item, shown)) => PlanRecipe::Make(Box::new(move || Arc::new(item_plan(&item, &shown, &|_, _, _| 0.0).unwrap_or_default()))),
            None => PlanRecipe::Ready(self.plan(at)),
        }
    }

    fn guess(&self, at: usize, width: f32) -> f32 {
        let words = self.rows.row(at).and_then(|row| self.feed.get(row.items.start)).map_or(0, |item| match item {
            FeedItem::User(user) => user.text().len(),
            FeedItem::Agent { text, .. } => text.len(),
            _ => 0,
        });
        // Letters are about half as wide as they are high.
        let lines = words as f32 * theme::BODY / 2.0 / width.max(1.0);
        ControlSize::Small.height() * (2.0 + lines.min(feed_view::PROSE_LINES))
    }
}

/// How much work was done on this thread.
#[cfg(test)]
mod counts {
    use std::cell::Cell;
    use std::thread::LocalKey;

    thread_local! {
        /// Items whose words were read for their hash.
        pub static READ: Cell<usize> = const { Cell::new(0) };
        /// Messages whose Markdown was read.
        pub static PARSED: Cell<usize> = const { Cell::new(0) };
        /// Pieces of text the glossary was searched for.
        pub static SEARCHED: Cell<usize> = const { Cell::new(0) };
        /// Rows whose key was asked for.
        pub static KEYS: Cell<usize> = const { Cell::new(0) };
    }

    pub fn add(count: &'static LocalKey<Cell<usize>>) {
        count.with(|n| n.set(n.get() + 1));
    }

    pub fn of<R>(count: &'static LocalKey<Cell<usize>>, run: impl FnOnce() -> R) -> usize {
        let before = count.with(Cell::get);
        run();
        count.with(Cell::get) - before
    }
}

#[cfg(test)]
mod tests;
