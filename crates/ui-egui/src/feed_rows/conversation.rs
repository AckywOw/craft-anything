//! The conversation of the open project in craft-ui's `RichList`: the rows with the app's own
//! controls in the rooms their plans keep, what a press on one does, and the marks behind and beside
//! the rows. The page doesn't show it yet.
//!
//! A control is drawn by the function the page draws it with, and only says what was pressed
//! ([`Act`]); that is done once the list is drawn, by the calls the page makes. What opens or folds
//! changes what a row's plan is made from, and the row is as high as its plan on the next frame.

use super::around::{self, Around, Details, Finished, Wait};
use super::digest::Digest;
use super::position::{Hand, Position, Scroll};
use super::{FeedRows, Look, RowKey, Rows, SHOT_MAX, dress, part};
use crate::i18n::{language, tr, trf};
use crate::icons::{self, Meaning};
use crate::just_ask::Asked;
use crate::message_actions::{self, Action};
use crate::project::{self, Pressed, Thumb};
use crate::selecting::{self, Column};
use crate::state::{Feed, FeedItem};
use crate::theme::{self, ControlSize, Tokens, craft_look, pad, space};
use crate::widgets::{self, Button, ButtonKind};
use crate::{CraftApp, activity_box, chat, feed_view, just_ask, motion, needs_you, notice};
use craft_anything_ai::rebuild::{Note, feed::FeedId};
use craft_anything_engine::inbox::{Answer, Request, RequestKind};
use craft_anything_engine::workspace::Workspace;
use craft_behavior::{BlockExtent, ContentHash, DisplayOrder as _, Metrics, PartKey, PlanBlock, PlanExtent, PlanMemo, Reliance, RowPlan, SavedPosition, Sense};
use craft_ui::contract::{Common, Component, Container, ContainerProps, Cx, PaintUi, Role, ShownRow};
use craft_ui::list::{PlanMark, PlanSlot, RichList, RichRows};
use craft_ui::primitives::{FontsMeasure, MarkKind};
use craft_ui::style::{ComponentStyle, StyleCx};
use egui::{Align, Color32, Id, Layout, Pos2, Rect, Response, RichText, Ui, UiBuilder, Vec2, Vec2b, pos2};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The style of a [`Room`]: none.
#[derive(Clone, Debug, Default, PartialEq, ComponentStyle)]
#[style(closed = "the plan says where the room is and how large")]
pub struct RoomStyle {
    #[style(metrics)]
    metrics: Metrics,
}

/// The room of a part in a row, for controls that are egui's and the app's own. It has no look.
#[derive(craft_ui::contract::Component)]
#[component(container, unregistered)]
struct Room {
    #[common]
    common: Common,
    #[container]
    props: ContainerProps,
    /// The ways what is in it scrolls by itself: the wheel over it is not the list's.
    scrolls: Vec2b,
}

impl Component for Room {
    const ROLE: Role = Role::None;
    const PARTS: bool = false;
    const STOPS: bool = false;
    type Style = RoomStyle;
    type Output = Response;

    fn style(_: &StyleCx<'_>, _: RoomStyleKey) -> RoomStyle {
        RoomStyle::default()
    }

    fn sense(&self) -> Sense {
        // The library takes a container's word for the wheel up and down only along with sideways.
        match (self.scrolls.x, self.scrolls.y) {
            (_, true) => Sense::WHEEL_X | Sense::WHEEL_Y,
            (true, false) => Sense::WHEEL_X,
            (false, false) => Sense::empty(),
        }
    }

    fn finish(self, cx: Cx<'_, Self>) -> Response {
        cx.response.clone()
    }
}

impl Container for Room {}

/// What was pressed in a row.
#[derive(Debug)]
enum Act {
    /// The row opens or folds.
    Toggle(RowKey),
    ToggleAsked(usize),
    Answer((String, Answer, String)),
    /// The keyboard goes to the request in "Needs you".
    GoToRequest(FeedId),
    Message(FeedId, Pressed),
    TryAgain,
    Done,
    Copy(String),
    OpenLog(PathBuf),
    /// The pictures of a page of the check of a round.
    Page(u32, usize),
    Continue,
    ShowOutcome,
    TakeBack(u64),
    SendNow,
    PopOut,
}

/// What a project's conversation was like when another was opened.
#[derive(Default)]
struct Left {
    toggled: HashSet<RowKey>,
    place: Option<SavedPosition<RowKey>>,
}

/// The conversation of the open project, kept from frame to frame.
#[derive(Default)]
pub struct Conversation {
    root: PathBuf,
    rows: FeedRows,
    digest: Digest,
    position: Position,
    hand: Hand,
    left: HashMap<PathBuf, Left>,
    places: Places,
    /// How wide the rows were last, and where each was.
    width: f32,
    shown: Vec<ShownRow<RowKey>>,
    /// Drawing it panics.
    #[cfg(test)]
    pub(super) breaks: bool,
    /// A row that counts as one that still shows what it showed.
    #[cfg(test)]
    pub(super) waits: Option<RowKey>,
}

impl Conversation {
    /// Where it is scrolled to.
    pub fn position(&mut self) -> &mut Position {
        &mut self.position
    }

    /// Its rows.
    pub fn rows(&self) -> &FeedRows {
        &self.rows
    }

    /// The rows last shown, with where they were.
    pub fn shown(&self) -> &[ShownRow<RowKey>] {
        &self.shown
    }

    /// The conversation of `root` from now on, as it was when another was opened.
    fn open(&mut self, root: &Path) {
        if self.root == root {
            return;
        }
        let left = Left { toggled: self.rows.take_toggled(), place: self.position.place() };
        self.left.insert(std::mem::replace(&mut self.root, root.to_path_buf()), left);
        let Left { toggled, place } = self.left.remove(root).unwrap_or_default();
        self.rows = FeedRows::default();
        self.rows.set_toggled(toggled);
        self.digest = Digest::default();
        self.position = Position::at(place.as_ref());
        self.places = Places::default();
        self.shown.clear();
    }

    /// The conversation of `ws`, which is the open project, in all the room of `ui`, with the notes
    /// `waiting` for the builder.
    pub fn show(&mut self, app: &mut CraftApp, ui: &mut Ui, ws: &Workspace, waiting: &[Note]) {
        self.open(&ws.root);
        let ctx = ui.ctx().clone();
        let t = Tokens::get(&ctx);
        let view = ui.available_rect_before_wrap();
        if self.hand.scrolls(ui, view, &self.shown) {
            self.position.person_scrolls();
        }
        let checks = selecting::column(app, &ctx, &ws.root);
        let area = view.with_min_x((view.min.x + checks.width()).min(view.max.x));
        // None where the project's questions were not read yet.
        let mut kept = app.asked.remove(&ws.root);
        let asked = kept.as_deref_mut().unwrap_or_default();
        if let Some(nth) = asked.iter_mut().enumerate().filter_map(|(nth, asked)| asked.take_reveal().then_some(nth)).last() {
            self.position.show_chosen(RowKey::Asked(nth));
        }
        let asked = &*asked;
        let feed = std::mem::take(&mut app.state.feed);
        let drawn = crate::guard("conversation", || {
            #[cfg(test)]
            assert!(!self.breaks, "the conversation breaks");
            let words_ui = ui.new_child(UiBuilder::new());
            let button = |label: &str, icon: bool, size: ControlSize| {
                Button::new(ButtonKind::Secondary, label).icon(icon.then_some("check")).size(size).width(&words_ui)
            };
            self.digest.refresh(&feed);
            let page = Page::read(app, ui, ws, &self.rows, &feed, &self.digest);
            let look = page.look(view.width(), asked, &button);
            let around = page.around(waiting);
            self.rows.refresh(&feed, &look, &around);
            self.seek(app, ui, ws, &feed, &look, &around);
            self.position.begin();

            // Under the rows: washes and the marks of find matches, known once the rows are placed.
            let under = ui.painter().add(egui::Shape::Noop);
            let find = app.state.keys.find.clone();
            let looked_for = find.as_ref().map(crate::find::Find::looked_for);
            let earlier = self.places.earlier.clone();
            let stage = RefCell::new(Stage {
                builder: app.resolve_builder(ws.manifest.builder.as_deref()).unwrap_or_else(|| tr("The builder")),
                stars: crate::stars::of(app, &ws.root),
                beside: message_actions::beside(view.width()),
                app,
                ws,
                feed: &feed,
                asked,
                rows: &self.rows,
                places: &mut self.places,
                page: &page,
                waiting,
                checks: &checks,
                view,
                left: area.left(),
                style: Arc::clone(ui.style()),
                t,
                scrolls: activity_box::scrolls(&ctx, project::run_details_box(&ws.root)),
                name: Rect::NOTHING,
                acts: Vec::new(),
            });
            let source = Rows { rows: &self.rows, feed: &feed, asked, button: &button };
            let mut list_ui = ui.new_child(UiBuilder::new().max_rect(area));
            let list = craft_look(&mut list_ui, |ui| {
                RichList::new(tr("Messages"), self.position.list()).show_rows(ui, &source, |key, row| {
                    let (key, stage) = (key.clone(), &stage);
                    let is_new = !earlier.contains(&key);
                    let marks = looked_for.as_ref().filter(|_| is_new).zip(source.index_of(&key)).and_then(|(find, at)| {
                        let nth = find.within(self.rows.items(at).start)?;
                        Some(find_marks(&source.plan(at), find.query, nth))
                    });
                    dress(row).marks(marks.unwrap_or_default()).slots(move |ui, slot| stage.borrow_mut().slot(ui, &key, slot))
                })
            });
            self.hand.shown(list.response.id);
            let shown = list.shown;
            let Stage { mut acts, stars, .. } = stage.into_inner();
            // Which rows these are is known only now.
            let list = self.position.list();
            let earlier: HashSet<RowKey> = shown.iter().map(|row| &row.key).filter(|key| list.shows_earlier(key)).cloned().collect();
            #[cfg(test)]
            let earlier = earlier.into_iter().chain(self.waits.clone()).collect();
            if std::mem::replace(&mut self.places.earlier, earlier) != self.places.earlier {
                ctx.request_discard("a row goes on showing what it showed, or shows its new words");
            }
            self.width = shown.first().map_or(area.width(), |row| row.rect.width());
            let marks = Marks { ws, feed: &feed, rows: &self.rows, checks: &checks, view, stars: &stars, t };
            marks.show(app, ui, &shown, under, &mut acts);
            if let Some((key, again)) = self.position.arrived(&shown, view) {
                marks.give_keyboard(app, ui, &key, &shown);
                if again {
                    ctx.request_discard("what comes before the chosen message shows too");
                }
            }
            self.shown = shown;
            // These read the feed; the rest may change it.
            acts.retain_mut(|act| {
                if let Act::Message(id, pressed) = act {
                    project::act_on_message(app, &ctx, ws, &feed, id, *pressed);
                    return false;
                }
                true
            });
            acts
        });
        app.state.feed = feed;
        if let Some(kept) = kept {
            app.asked.insert(ws.root.clone(), kept);
        }
        if drawn.is_none() {
            crate::skipped_part(&mut ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min))));
        }
        for act in drawn.unwrap_or_default() {
            self.perform(app, &ctx, ws, act);
        }
        if let Some(pages) = self.hand.pages(ui, view) {
            self.scroll(&ctx, Scroll::Pages(pages));
        }
        if self.position.is_away() {
            let used = feed_view::jump_button(ui, view, Id::unique(("feed-jump", &ws.root)).with("button"));
            if used.clicked() {
                self.position.jump_to_latest();
                // The button goes, and the keyboard goes on in the prompt box.
                if used.has_focus() {
                    project::focus_prompt(&ctx);
                }
                motion::next_frame(&ctx);
            }
        }
    }

    /// Scrolls it, when the conversation as a whole has the keyboard.
    pub fn scroll(&mut self, ctx: &egui::Context, by: Scroll) {
        self.position.scroll(by);
        motion::next_frame(ctx);
    }

    /// Has what the person looks for brought into view: a find match, which opens what hides it, the
    /// row the outline chose, and a question that was just asked or answered.
    fn seek(&mut self, app: &mut CraftApp, ui: &mut Ui, ws: &Workspace, feed: &Feed, look: &Look<'_>, around: &Around<'_>) {
        if let Some((_, id)) = app.outline.goto.take_if(|(root, _)| *root == ws.root)
            && let Some(key) = feed.position(&id).and_then(|at| self.rows.row_of(at))
        {
            self.position.show_chosen(key);
        }
        let (target, _, reveal) = crate::find::targets(app);
        let Some(at) = target.filter(|_| reveal) else { return };
        let Some(key) = feed.id(at).map(RowKey::Item) else { return };
        if !self.rows.has(&key)
            && let Some(run) = self.rows.row_of(at)
        {
            self.rows.toggle(&run);
            self.rows.refresh(feed, look, around);
        }
        // The match may be past where a long message is cut.
        let source = Rows { rows: &self.rows, feed, asked: look.asked, button: look.button };
        let cut = matches!(feed.get(at), Some(FeedItem::Agent { .. }))
            && !self.rows.is_toggled(&key)
            && self.width > 0.0
            && craft_look(ui, |ui| self.places.of(ui, &source, &key, self.width)).is_some_and(|(_, placed)| placed.blocks.iter().any(is_cut));
        if cut {
            self.rows.toggle(&key);
            self.rows.refresh(feed, look, around);
        }
        self.position.show_match(key);
        if let Some(find) = app.state.keys.find.as_mut() {
            find.reveal = false;
        }
    }

    /// Does what a control in a row was pressed for, by the calls the page makes for it.
    fn perform(&mut self, app: &mut CraftApp, ctx: &egui::Context, ws: &Workspace, act: Act) {
        match act {
            Act::Toggle(key) => {
                if !self.rows.is_toggled(&key) {
                    self.position.opens(&key);
                }
                self.rows.toggle(&key);
            }
            Act::ToggleAsked(nth) => {
                if let Some(asked) = app.asked.get_mut(&ws.root).and_then(|asked| asked.get_mut(nth)) {
                    if asked.collapsed {
                        self.position.opens(&RowKey::Asked(nth));
                    }
                    asked.collapsed = !asked.collapsed;
                }
            }
            Act::Answer((id, answer, shown)) => app.answer_request(&id, answer, shown),
            Act::GoToRequest(id) => needs_you::focus_entry(ctx, &ws.root, id),
            // Done with the feed at hand.
            Act::Message(..) => {}
            Act::TryAgain => app.follow_up(None),
            Act::Done => project::finish_build(app, ws),
            Act::Copy(text) => ctx.copy_text(text),
            Act::OpenLog(log) => app.open_log(&log),
            Act::Page(round, page) => project::pick_page(ctx, round, page),
            Act::Continue => app.continue_build(),
            Act::ShowOutcome => project::show_outcome(app, ctx, ws),
            Act::TakeBack(id) => app.unsend(id),
            Act::SendNow => app.pause(),
            Act::PopOut => activity_box::pop_out(app, ws.root.clone(), ws.manifest.name.clone()),
        }
        motion::next_frame(ctx);
    }
}

/// Whether the block, or one in it, is cut off for its "Show more".
fn is_cut(block: &BlockExtent) -> bool {
    block.cut.is_some() || block.children.iter().any(is_cut)
}

/// Where `query` is in the texts of `plan`, ignoring case. `current` is the match the find bar is on,
/// by its place among them.
pub(super) fn find_marks(plan: &RowPlan, query: &str, current: Option<usize>) -> Vec<PlanMark> {
    let query: String = query.trim().chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Vec::new();
    }
    let mut marks: Vec<PlanMark> = Vec::new();
    for (nth, text) in plan.texts().into_iter().enumerate() {
        let (mut lower, mut from, mut at) = (String::new(), Vec::new(), 0);
        for c in text.spans.iter().flat_map(|span| span.text.chars()) {
            lower.extend(c.to_lowercase());
            // A letter can have another length in lower case.
            from.resize(lower.len(), at..at + c.len_utf8());
            at += c.len_utf8();
        }
        for (start, found) in lower.match_indices(&query) {
            let (Some(first), Some(last)) = (from.get(start), from.get(start + found.len() - 1)) else { continue };
            let kind = if current == Some(marks.len()) { MarkKind::CurrentMatch } else { MarkKind::Match };
            marks.push(PlanMark::new(nth, first.start..last.end, kind));
        }
    }
    marks
}

/// Where the blocks of the rows in view are, which what is drawn beside them goes by.
#[derive(Default)]
struct Places {
    kept: HashMap<RowKey, Place>,
    /// The rows that the list still shows as they were before they were written again, as the font
    /// of their new words is being read.
    earlier: HashSet<RowKey>,
}

struct Place {
    content: ContentHash,
    width: f32,
    plan: Arc<RowPlan>,
    placed: Arc<PlanExtent>,
}

/// More rows than are in view at once.
const PLACES: usize = 256;

impl Places {
    /// The plan of the row `key` and the places of its blocks in `width`.
    fn of(&mut self, ui: &Ui, rows: &Rows<'_>, key: &RowKey, width: f32) -> Option<(Arc<RowPlan>, Arc<PlanExtent>)> {
        let at = rows.rows.places.get(key).copied()?;
        let content = rows.content(at);
        let is_shown = |place: &&Place| place.width == width && (place.content == content || self.earlier.contains(key));
        if let Some(place) = self.kept.get(key).filter(is_shown) {
            return Some((Arc::clone(&place.plan), Arc::clone(&place.placed)));
        }
        let plan = rows.plan(at);
        let placed = Arc::new(plan.extent(width, &mut FontsMeasure::of(ui), &mut PlanMemo::default()));
        // A font that is still to come changes them. Until then those of before are kept, which the
        // list may still show.
        if placed.reliance != Reliance::Open {
            if self.kept.len() >= PLACES {
                self.kept.clear();
            }
            self.kept.insert(key.clone(), Place { content, width, plan: Arc::clone(&plan), placed: Arc::clone(&placed) });
        }
        Some((plan, placed))
    }
}

/// What of the app's state the rows show.
struct Page {
    advanced: bool,
    running: bool,
    in_region: HashMap<String, String>,
    sending: Vec<String>,
    retry: Option<Option<String>>,
    reading: Option<(Wait, u64)>,
    status: Option<(Wait, u64)>,
    carry_on: Option<(&'static str, &'static str)>,
    finished: Option<Finished>,
    note_controls: f32,
    /// The words of the line over the activity, and the height of its box while that is open.
    details: Option<(String, Option<f32>)>,
    language: String,
}

impl Page {
    /// What `app` says beside its conversation, which is `feed` with its `digest`.
    fn read(app: &CraftApp, ui: &Ui, ws: &Workspace, rows: &FeedRows, feed: &Feed, digest: &Digest) -> Page {
        let ctx = ui.ctx();
        let (advanced, running) = (!app.beginner(), app.running());
        let shown_there = ctx.data(|d| d.get_temp::<Vec<String>>(Id::unique(("needs-you-in-region", &ws.root)))).unwrap_or_default();
        let registry = app.engine.registry();
        let title = |request: &Request| match request.kind {
            RequestKind::Approval => needs_you::title(request, needs_you::Asked::of(request, |id| registry.get(id).map(|spec| spec.effects))),
            _ => request.title.clone(),
        };
        let in_region = if shown_there.is_empty() {
            HashMap::new()
        } else {
            digest.open(feed).rev().filter(|request| shown_there.contains(&request.id)).map(|request| (request.id.clone(), title(request))).collect()
        };
        let can_continue = project::can_continue(app, ws);
        let t = Tokens::get(ctx);
        let wait = |id: &str, title: &str, detail: Option<&str>, began, quiet| {
            let seconds = widgets::waited(ui, Id::unique((id, &ws.root)), began);
            (Wait { title: tr(title), words: widgets::wait_words(seconds, detail, quiet), clock: text_width(ui, widgets::wait_clock(seconds, &t)) }, seconds)
        };
        let status = project::shows_status(app, feed.last()).then(|| digest.told(feed)).and_then(|told| project::status_of(app, &told));
        let status = status.map(|s| wait("feed-status", &s.title, s.detail.as_deref(), s.began, s.quiet));
        let details = app.open_run().filter(|run| run.activity_len() > 0).map(|run| {
            let open = rows.is_toggled(&RowKey::Details);
            let height = open.then(|| activity_box::inline_height(ui, run, project::run_details_box(&ws.root)));
            (project::run_details_title(app, run, status.is_some(), || digest.open(feed).next()), height)
        });
        let finished = project::is_finished(app, ws).then(|| Finished {
            ready: project::outcome_words(&app.kinds, ws).ready,
            button: project::outcome_widget(app, ws, ControlSize::Large, ButtonKind::Secondary).width(ui),
        });
        Page {
            advanced,
            running,
            in_region,
            sending: project::answers_on_their_way(app, &ws.root),
            retry: (!running && !can_continue).then(|| project::last_run_words(app, &ws.root)),
            reading: project::reading_conversation(app, &ws.root).then(|| wait("feed-reading", "Reading the conversation", None, None, None)),
            status,
            carry_on: can_continue.then(|| project::continue_words(app, ws)),
            finished,
            note_controls: ControlSize::Small.height() + text_width(ui, RichText::new(tr("Send now")).size(theme::SMALL)) + space::SM * 2.0,
            details,
            language: language(),
        }
    }

    fn look<'a>(&'a self, width: f32, asked: &'a [Asked], button: super::ButtonWidth<'a>) -> Look<'a> {
        Look {
            advanced: self.advanced,
            width,
            running: self.running,
            asked,
            in_region: &self.in_region,
            sending: &self.sending,
            retry: self.retry.clone(),
            language: &self.language,
            button,
        }
    }

    fn around<'a>(&self, notes: &'a [Note]) -> Around<'a> {
        let wait = |wait: &Option<(Wait, u64)>| wait.as_ref().map(|(wait, _)| wait.clone());
        Around {
            reading: wait(&self.reading),
            carry_on: self.carry_on,
            finished: self.finished.clone(),
            notes,
            note_controls: self.note_controls,
            status: wait(&self.status),
            details: self.details.as_ref().map(|(_, open)| Details { open: *open }),
        }
    }
}

/// The rooms of a check's two pictures, side by side in `room`.
fn halves(room: Rect) -> [Rect; 2] {
    let wide = (room.width() - space::MD) / 2.0;
    [room.with_max_x(room.left() + wide), room.with_min_x(room.right() - wide)]
}

/// How wide the app shows `text` on one line.
fn text_width(ui: &Ui, text: RichText) -> f32 {
    egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::FontSelection::Default).size().x
}

/// One frame's drawing of the controls in the rows.
struct Stage<'a> {
    app: &'a mut CraftApp,
    ws: &'a Workspace,
    feed: &'a Feed,
    asked: &'a [Asked],
    rows: &'a FeedRows,
    places: &'a mut Places,
    page: &'a Page,
    waiting: &'a [Note],
    checks: &'a Column,
    stars: HashSet<u64>,
    /// A message's actions are beside it, not over it.
    beside: bool,
    builder: String,
    /// All that shows of the conversation, with the checkboxes; and where the rows start.
    view: Rect,
    left: f32,
    /// The app's look, which its controls are drawn in.
    style: Arc<egui::Style>,
    t: Tokens,
    /// The ways the box of the build's activity scrolls.
    scrolls: Vec2b,
    /// The name over the message whose row is being drawn.
    name: Rect,
    acts: Vec<Act>,
}

impl Stage<'_> {
    /// Draws what goes in `slot` of the row `key`.
    fn slot(&mut self, ui: &mut PaintUi<'_>, key: &RowKey, slot: PlanSlot) {
        let is_activity = *key == RowKey::Details && slot.part.key == part::ACTIVITY;
        let scrolls = if is_activity { self.scrolls } else { Vec2b::FALSE };
        let room = Room { common: Common::new(), props: ContainerProps::new(), scrolls };
        let _ = ui.container(slot.part, slot.rect, room, |ui, _| {
            ui.set_style(Arc::clone(&self.style));
            let mut ui = ui.new_child(UiBuilder::new().max_rect(slot.rect).layout(Layout::top_down(Align::Min)));
            // What has no height of its own goes beside the words; borders and the ring around what
            // has the keyboard reach a little over the edge.
            let reach = if slot.rect.height() <= 0.0 { self.view } else { slot.rect.expand(space::XS).intersect(self.view) };
            ui.set_clip_rect(reach);
            #[cfg(test)]
            let painted = fits::Painted::from(&ui);
            let act = self.draw(&mut ui, key, slot);
            self.acts.extend(act);
            #[cfg(test)]
            {
                fits::note(slot, ui.min_rect());
                painted.note(&ui, key, slot);
            }
        });
    }

    fn draw(&mut self, ui: &mut Ui, key: &RowKey, slot: PlanSlot) -> Option<Act> {
        let nth = slot.part.index.and_then(|nth| usize::try_from(nth).ok());
        let toggle = |pressed: bool| pressed.then(|| Act::Toggle(key.clone()));
        let t = self.t;
        if let Some((name, size, colour)) = self.icon(key, slot.part.key) {
            icons::paint(ui, slot.rect, name, size, colour);
            if slot.part.key == part::PROBLEM {
                let word = notice::Kind::Danger.word();
                ui.interact(slot.rect, ui.scope_id().with("problem"), egui::Sense::hover())
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &word));
            }
            return None;
        }
        // A button, a page or a tool by its number is that of the new content.
        if slot.part.index.is_some() && self.places.earlier.contains(key) {
            return None;
        }
        match key {
            RowKey::Run(first) => {
                if slot.part.key == part::SPEAKER {
                    feed_view::speaker(ui, feed_view::Speaker::Builder(&self.builder), None, 0.0);
                    return None;
                }
                let items = self.rows.places.get(key).map(|at| self.rows.items(*at))?;
                let facts = feed_view::parts(&feed_view::summary(self.feed, &items, self.page.advanced));
                let id = Id::unique(("feed-work", &self.ws.root, first));
                toggle(feed_view::work_row(ui, id, &facts, self.rows.is_toggled(key)).clicked())
            }
            RowKey::Item(id) => {
                let item = self.rows.places.get(key).and_then(|at| self.feed.get(self.rows.items(*at).start))?;
                self.item(ui, key, id, item, slot, nth)
            }
            RowKey::Asked(nth) => self.asked(ui, key, *nth, slot),
            RowKey::Reading => self.wait(ui, key, slot, self.page.reading.as_ref()?.1),
            RowKey::Status => self.wait(ui, key, slot, self.page.status.as_ref()?.1),
            RowKey::Continue => match nth {
                Some(0) => project::continue_button(ui).then_some(Act::Continue),
                _ => project::done_button(ui).then_some(Act::Done),
            },
            RowKey::Finished => {
                let height = self.inner(ui, key, 1)?;
                let line = Rect::from_min_size(slot.rect.min, Vec2::new(slot.rect.width(), height));
                let words = project::outcome_words(&self.app.kinds, self.ws);
                project::outcome_mark(&mut within(ui, line.with_max_x(line.left() + around::OUTCOME), Align::Min), words.icon, &t);
                let button = project::outcome_widget(self.app, self.ws, ControlSize::Large, ButtonKind::Secondary);
                within(ui, line, Align::Max).add(button).clicked().then_some(Act::ShowOutcome)
            }
            RowKey::Note(id) => self.note(ui, key, *id, slot),
            RowKey::Details => self.details(ui, key, slot),
        }
    }

    /// The icon that `part` of the row `key` is, its size and its colour, as the page has them.
    fn icon(&self, key: &RowKey, part: PartKey) -> Option<(&'static str, f32, Color32)> {
        let t = &self.t;
        let (name, size, colour) = match part {
            part::TITLE => {
                let item = self.rows.places.get(key).and_then(|at| self.feed.get(self.rows.items(*at).start));
                let (name, colour) = match item {
                    _ if *key == RowKey::Continue => ("history", t.accent),
                    Some(FeedItem::Ask { request, .. }) if request.kind == RequestKind::Approval => (Meaning::Approval.icon(), t.warning),
                    Some(FeedItem::Ask { .. }) => (Meaning::Question.icon(), t.accent),
                    _ => ("scan-search", t.accent_ink),
                };
                (name, theme::icon::LG, colour)
            }
            part::STEP => ("activity", theme::icon::SM, t.accent),
            part::PROBLEM => (Meaning::Problem.icon(), theme::icon::MD, t.danger),
            part::UNMET => (Meaning::Warning.icon(), theme::icon::SM, t.warning),
            part::UNKNOWN => (Meaning::Info.icon(), theme::icon::SM, t.text_dim),
            part::MET => (Meaning::Passed.icon(), theme::icon::SM, t.text_dim),
            _ => return None,
        };
        Some((name, size, colour))
    }

    /// The height of the block `nth` in the first card of the row.
    fn inner(&mut self, ui: &Ui, key: &RowKey, nth: usize) -> Option<f32> {
        let (_, placed) = self.placed(ui, key)?;
        placed.blocks.first().and_then(|card| card.children.get(nth)).map(|block| block.extent)
    }

    fn placed(&mut self, ui: &Ui, key: &RowKey) -> Option<(Arc<RowPlan>, Arc<PlanExtent>)> {
        let source = Rows { rows: self.rows, feed: self.feed, asked: self.asked, button: &|_, _, _| 0.0 };
        self.places.of(ui, &source, key, self.view.right() - self.left)
    }

    fn item(&mut self, ui: &mut Ui, key: &RowKey, id: &FeedId, item: &FeedItem, slot: PlanSlot, nth: Option<usize>) -> Option<Act> {
        let toggled = self.rows.is_toggled(key);
        let toggle = |pressed: bool| pressed.then(|| Act::Toggle(key.clone()));
        let t = self.t;
        let ctx = ui.ctx().clone();
        match (slot.part.key, item) {
            (part::SPEAKER, FeedItem::User(_)) => {
                self.name = feed_view::speaker(ui, feed_view::Speaker::You, None, self.over());
                None
            }
            (part::SPEAKER, _) => {
                let named = self.rows.places.get(key).and_then(|at| self.rows.row(*at)).is_some_and(|row| row.shown.named);
                // In a narrow column the line is there for the message's actions too.
                self.name = if named { feed_view::speaker(ui, feed_view::Speaker::Builder(&self.builder), None, self.over()) } else { slot.rect };
                None
            }
            (part::MESSAGE, _) => self.message(ui, key, id, item, slot.rect),
            (part::MORE, _) => {
                ui.add_space(super::BETWEEN);
                let more = Id::unique(("feed-prose", &self.ws.root, id)).with("more");
                toggle(feed_view::more_button(ui, more, toggled).clicked())
            }
            (part::THINKING, _) => {
                widgets::thinking(ui);
                None
            }
            (part::FOLD, FeedItem::Work { tools, notes }) => {
                ui.spacing_mut().indent = feed_view::GUTTER;
                toggle(header(ui, project::work_header(tools, notes, &t), !toggled))
            }
            (part::TOOL, FeedItem::Work { tools, .. }) => {
                let (tool, done) = tools.get(nth?)?;
                ui.spacing_mut().interact_size.y = theme::leading(theme::CODE);
                let mut line = ui.new_child(UiBuilder::new().max_rect(slot.rect.with_min_x(slot.rect.left() + feed_view::GUTTER)));
                project::tool_line(&mut line, tool, *done, &t);
                None
            }
            (part::ELSEWHERE, FeedItem::Ask { request, .. }) => {
                let (_, placed) = self.placed(ui, key)?;
                let rect = Rect::from_min_size(slot.rect.min, Vec2::new(slot.rect.width(), placed.blocks.get(1)?.extent));
                let title = self.page.in_region.get(&request.id)?;
                let pressed = ui.interact(rect, ui.scope_id().with("waiting"), egui::Sense::click());
                let first = ui.text_style_height(&egui::TextStyle::Body);
                let pressed = needs_you::feed_row_frame(ui, pressed, rect, first, title, request.kind == RequestKind::Approval);
                pressed.clicked().then(|| Act::GoToRequest(id.clone()))
            }
            (part::FOLD, FeedItem::Ask { request, .. }) => toggle(header(ui, project::details_header(request, &t), toggled)),
            (_, FeedItem::Ask { request, .. }) => {
                if self.page.sending.contains(&request.id) {
                    ui.disable();
                }
                let answer = match (slot.part.key, request.kind) {
                    (part::BUTTON, RequestKind::Approval) => {
                        needs_you::approval_button(ui, request, needs_you::approval_choices(request).nth(nth?)?, ControlSize::Medium, false)
                    }
                    (part::BUTTON, _) => needs_you::answer_button(ui, request, request.choices.get(nth?)?),
                    _ => needs_you::answer_field(ui, request, self.app.state.answers.entry(request.id.clone()).or_default()),
                };
                answer.map(Act::Answer)
            }
            (part::FOLD, FeedItem::Check(check)) => toggle(header(ui, project::met_header(check), toggled)),
            (part::PAGE, FeedItem::Check(check)) => {
                let page = nth?;
                let picked = project::picked_page(&ctx, check) == page;
                let pressed = project::page_row(ui, check.pages.get(page)?, picked, self.app.settings.build.good_enough, &t);
                pressed.then_some(Act::Page(check.round, page))
            }
            (part::SHOT_NAMES, FeedItem::Check(_)) => {
                for (name, room) in project::SHOT_NAMES.into_iter().zip(halves(slot.rect)) {
                    widgets::caption(&mut ui.new_child(UiBuilder::new().id_salt(name).max_rect(room).layout(Layout::top_down(Align::Min))), name);
                }
                None
            }
            (part::SHOTS, FeedItem::Check(check)) => {
                #[cfg(test)]
                super::counts::add(&super::counts::PICTURES);
                // Read only now that they show; their room is the same before, after and without them.
                let both = project::check_pictures(self.app, &ctx, self.ws, check, project::picked_page(&ctx, check));
                // The slot is as high as whole pictures; the row ends where they are cut.
                let cut = slot.rect.with_max_y(slot.rect.bottom().min(slot.rect.top() + SHOT_MAX));
                for (nth, (picture, room)) in both.iter().zip(halves(cut)).enumerate() {
                    let mut ui = ui.new_child(UiBuilder::new().id_salt(nth).max_rect(room).layout(Layout::top_down(Align::Min)));
                    if let Thumb::Ready(_) = picture {
                        project::shot(&mut ui, picture, room.width(), room.height(), &t);
                        continue;
                    }
                    ui.painter().rect_filled(room, t.r(), t.field);
                    if let Thumb::Missing = picture {
                        ui.put(room, egui::Label::new(project::no_shot(&t)).truncate());
                    }
                }
                None
            }
            (part::BUTTON, FeedItem::Error { remediation, log, .. }) => match nth {
                None => {
                    let log = log.as_ref()?;
                    notice::action_button(ui, None, "Open log", Some(&log.display().to_string())).then(|| Act::OpenLog(log.clone()))
                }
                Some(0) => project::retry_button(ui).then_some(Act::TryAgain),
                Some(1) => project::done_button(ui).then_some(Act::Done),
                Some(_) => {
                    let command = remediation.as_deref().and_then(project::command_in)?;
                    project::copy_command_button(ui, command).then(|| Act::Copy(command.to_owned()))
                }
            },
            _ => None,
        }
    }

    /// The room the line over a message keeps for the message's actions.
    fn over(&self) -> f32 {
        if self.beside { 0.0 } else { message_actions::width() + space::SM }
    }

    /// The actions and the checkbox of a message that starts at the top of `rect`.
    fn message(&mut self, ui: &mut Ui, key: &RowKey, id: &FeedId, item: &FeedItem, rect: Rect) -> Option<Act> {
        let (plan, placed) = self.placed(ui, key)?;
        let under = plan.blocks.iter().position(|block| matches!(block, PlanBlock::Fixed(fixed) if fixed.part.key == part::MESSAGE))?;
        let block = placed.blocks.get(under + 1)?;
        let inner = block.children.first();
        let over = if matches!(item, FeedItem::User(_)) {
            let width = inner.map_or(0.0, |bubble| bubble.width);
            Rect::from_min_max(pos2(rect.right() - width, rect.top()), pos2(rect.right(), rect.top() + block.extent))
        } else {
            // Without the button under them.
            let height = inner.and_then(|words| words.cut).unwrap_or(block.extent);
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), height))
        };
        // As `feed_view::message` has them.
        let (body, small) = (ui.text_style_height(&egui::TextStyle::Body), ControlSize::Small.height());
        let wide = message_actions::width();
        let (at, line) = if matches!(item, FeedItem::User(_)) {
            let first = over.top() + f32::from(pad::ROW.top) - 1.0;
            let at = if self.beside {
                pos2(over.left() - space::XS - wide, first)
            } else {
                pos2(self.name.left() - self.over(), self.name.center().y - small / 2.0)
            };
            (at, first + 1.0 + body / 2.0)
        } else {
            let top = if self.beside { over.top() } else { self.name.center().y - small / 2.0 };
            (pos2(over.right() - wide, top), over.top() + small - body / 2.0)
        };
        let star = message_actions::is_kept(item, id).then(|| id.number().is_some_and(|n| self.stars.contains(&n)));
        let range = ui.input(|i| i.modifiers.shift);
        let select = Act::Message(id.clone(), Pressed::Select { range });
        if star.is_some() && (self.checks.on || self.checks.open > 0.0) {
            let ticked = id.number().is_some_and(|n| self.checks.ticked.contains(&n));
            let words = message_actions::words(item).unwrap_or_default();
            let place: Pos2 = pos2(self.left, line);
            if project::selection_checkbox(ui, self.checks, place, message_actions::select_id(&self.ws.root, id), ticked, &words) {
                return Some(select);
            }
        }
        // Its name is out of view, so there is no place for them.
        if !at.is_finite() {
            return None;
        }
        match message_actions::row(ui, message_actions::row_id(&self.ws.root, id), over, at, star, self.checks.on)? {
            Action::Copy => message_actions::words(item).map(|words| Act::Copy(words.into_owned())),
            Action::Window => Some(Act::Message(id.clone(), Pressed::Window)),
            Action::Select => Some(select),
            Action::Star => Some(Act::Message(id.clone(), Pressed::Star(star != Some(true)))),
        }
    }

    fn asked(&mut self, ui: &mut Ui, key: &RowKey, nth: usize, slot: PlanSlot) -> Option<Act> {
        if slot.part.key == part::THINKING {
            widgets::thinking(ui);
            return None;
        }
        let collapsed = self.asked.get(nth)?.collapsed;
        let line = Rect::from_min_size(slot.rect.min, Vec2::new(slot.rect.width(), self.inner(ui, key, 1)?));
        // The question folds and opens it too, as its arrow does for the keyboard.
        let words = ui.interact(line, ui.scope_id().with("question"), egui::Sense::CLICK).on_hover_cursor(egui::CursorIcon::PointingHand);
        let first = line.with_max_y(line.top() + ControlSize::Small.height());
        let arrow = just_ask::fold_button(&mut within(ui, first, Align::Min), collapsed);
        (arrow || words.clicked()).then_some(Act::ToggleAsked(nth))
    }

    /// The spinner, the clock and the bar of something that goes on.
    fn wait(&mut self, ui: &mut Ui, key: &RowKey, slot: PlanSlot, seconds: u64) -> Option<Act> {
        if slot.part.key == part::WAIT_BAR {
            widgets::wait_bar(ui, &self.t);
            motion::endless_at(ui, slot.rect);
            return None;
        }
        let line = Rect::from_min_size(slot.rect.min, Vec2::new(slot.rect.width(), self.inner(ui, key, 1)?));
        widgets::wait_arc(&mut within(ui, line.with_max_y(line.top() + around::SPINNER), Align::Min), &self.t);
        within(ui, line, Align::Max).label(widgets::wait_clock(seconds, &self.t));
        None
    }

    fn note(&mut self, ui: &mut Ui, key: &RowKey, id: u64, slot: PlanSlot) -> Option<Act> {
        let nth = self.waiting.iter().position(|note| note.id == id)?;
        if slot.part.key == part::NOTE {
            let (_, placed) = self.placed(ui, key)?;
            let block = placed.blocks.get(1)?;
            let width = block.children.first()?.width;
            let over = Rect::from_min_size(slot.rect.right_top() - Vec2::new(width, 0.0), Vec2::new(width, block.extent));
            let at = pos2(over.left() - space::XS - chat::COPY, over.top() + f32::from(pad::ROW.top) - 1.0);
            chat::copy_button(ui, over, at, &self.waiting.get(nth)?.shown);
            return None;
        }
        let line = Rect::from_min_size(slot.rect.min, Vec2::new(slot.rect.width(), ControlSize::Small.height()));
        let ui = &mut within(ui, line, Align::Max);
        let back = project::take_back_button(ui);
        let now = nth + 1 == self.waiting.len() && project::send_now_link(ui);
        if back { Some(Act::TakeBack(id)) } else { now.then_some(Act::SendNow) }
    }

    fn details(&mut self, ui: &mut Ui, key: &RowKey, slot: PlanSlot) -> Option<Act> {
        let run = self.app.open_run()?;
        let mut inner =
            ui.new_child(UiBuilder::new().max_rect(slot.rect.with_min_x(slot.rect.left() + feed_view::GUTTER)).layout(Layout::top_down(Align::Min)));
        match slot.part.key {
            part::ACTIVITY => activity_box::inline(&mut inner, run, project::run_details_box(&self.ws.root)).then_some(Act::PopOut),
            part::ACTIVITY_FOOT => {
                let log = run.activity_log();
                let pressed = inner.horizontal(|ui| {
                    ui.label(RichText::new(tr("A command's output shows here when it finishes.")).color(self.t.text_faint).size(theme::CAPTION));
                    widgets::open_log_button(ui, &log)
                });
                pressed.inner.then_some(Act::OpenLog(log))
            }
            _ => {
                let (words, open) = self.page.details.clone()?;
                ui.spacing_mut().indent = feed_view::GUTTER;
                header(ui, project::run_details_header(words, &self.t), open.is_some()).then(|| Act::Toggle(key.clone()))
            }
        }
    }
}

/// The line of a section alone, which says whether what it opens is `open`. True when it was pressed.
fn header(ui: &mut Ui, section: egui::CollapsingHeader, open: bool) -> bool {
    // What it opens is the row's.
    let line = section.open(Some(open)).show(ui, |_| {}).header_response;
    line.clicked()
}

/// A line's room in `ui`, from its start or its end, what is in it on its middle.
fn within(ui: &mut Ui, line: Rect, from: Align) -> Ui {
    let layout = if from == Align::Min { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
    ui.new_child(UiBuilder::new().id_salt(from == Align::Min).max_rect(line).layout(layout))
}

/// What is behind and around the rows, once it is known where they are.
struct Marks<'a> {
    ws: &'a Workspace,
    feed: &'a Feed,
    rows: &'a FeedRows,
    checks: &'a Column,
    view: Rect,
    stars: &'a HashSet<u64>,
    t: Tokens,
}

impl Marks<'_> {
    /// The place of an item in the feed and its row's, without the gap to the next row.
    fn items<'s>(&'s self, shown: &'s [ShownRow<RowKey>]) -> impl Iterator<Item = (usize, Rect, Id, &'s RowKey)> + 's {
        shown.iter().filter_map(|row| {
            let at = self.rows.places.get(&row.key).copied()?;
            let item = Some(self.rows.items(at)).filter(|items| !items.is_empty())?.start;
            let rect = row.rect.with_max_y(row.rect.bottom() - chat::MESSAGE_GAP - super::BETWEEN);
            Some((item, rect, row.id, &row.key))
        })
    }

    /// The washes of messages ticked, pointed at and located, the marks of find matches in `under`,
    /// and a click on a message while messages are being selected.
    fn show(&self, app: &mut CraftApp, ui: &mut Ui, shown: &[ShownRow<RowKey>], under: egui::layers::ShapeIdx, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let t = &self.t;
        let (target, found, _) = crate::find::targets(app);
        let (located, strength) = crate::selections::located(app, &ctx, &self.ws.root);
        let mut shapes = Vec::new();
        let mut top = None;
        for (at, rect, row_id, key) in self.items(shown) {
            if top.is_none() && rect.bottom() > self.view.top() + ControlSize::Small.height() {
                top = Some(at);
            }
            let (RowKey::Item(id), Some(item)) = (key, self.feed.get(at)) else { continue };
            let number = id.number().filter(|_| message_actions::is_kept(item, id));
            let check = number.is_some() && (self.checks.on || self.checks.open > 0.0);
            let ticked = check && number.is_some_and(|n| self.checks.ticked.contains(&n));
            let located = if number.is_some_and(|n| located.contains(&n)) { strength } else { 0.0 };
            let actions = message_actions::row_id(&self.ws.root, id);
            let row = rect.expand(space::XS);
            let mut pointed = false;
            if check && self.checks.on {
                let reach = Rect::from_min_max(row.min - Vec2::new(Column::WIDTH, 0.0), row.max).intersect(self.view);
                let (over, clicked) = project::row_pointer(ui, reach, actions, Some(row_id));
                pointed = over;
                if over {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if clicked && !acts.iter().any(|act| matches!(act, Act::Message(of, _) if of == id)) {
                    acts.push(Act::Message(id.clone(), Pressed::Select { range: ui.input(|i| i.modifiers.shift) }));
                    project::drop_text_cursor(ui);
                }
            }
            let hover = if check { motion::ease(&ctx, actions.with("row-hover"), pointed, motion::Motion::Hover) } else { 0.0 };
            let is_found = found.binary_search(&at).is_ok();
            let washes = project::row_washes(t, hover, if ticked { self.checks.open } else { 0.0 }, located, is_found);
            for wash in washes.into_iter().filter(|wash| *wash != Color32::TRANSPARENT) {
                shapes.push(egui::epaint::RectShape::filled(row, t.r_lg(), wash).into());
            }
            if located > 0.0 {
                shapes.push(project::located_bar(t, row, located));
            }
            if is_found {
                shapes.push(project::match_mark(t, rect, target == Some(at), ticked || located > 0.0));
            }
            let anchor = project::item_anchor(&self.ws.root, id);
            if ui.memory(|m| m.has_focus(anchor)) {
                self.anchor(ui, app, item, id, rect);
            }
        }
        ui.painter_at(self.view).set(under, shapes);
        app.outline.top = top.map(|at| (self.ws.root.clone(), at));
        let drawn: Vec<(usize, Rect)> = self.items(shown).map(|(at, rect, ..)| (at, rect)).collect();
        project::note_focused_item(app, &ctx, self.ws, self.feed, &drawn, ui.layer_id(), self.view);
    }

    /// An item's own place for the keyboard, which the outline sends it to.
    fn anchor(&self, ui: &Ui, app: &CraftApp, item: &FeedItem, id: &FeedId, rect: Rect) -> Response {
        let place = ui.interact(rect, project::item_anchor(&self.ws.root, id), egui::Sense::FOCUSABLE);
        let builder = app.resolve_builder(self.ws.manifest.builder.as_deref()).unwrap_or_else(|| tr("The builder"));
        let name = crate::outline::item_name(item, &builder).unwrap_or_else(|| tr("Work"));
        let starred = id.number().is_some_and(|n| self.stars.contains(&n));
        let name = if starred { trf("{what}, starred", &[("what", &name)]) } else { name };
        place.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Article, true, &name));
        widgets::focus_ring(ui, &place, rect.expand(space::XXS));
        place
    }

    /// The row the outline chose takes the keyboard.
    fn give_keyboard(&self, app: &CraftApp, ui: &Ui, key: &RowKey, shown: &[ShownRow<RowKey>]) {
        match key {
            RowKey::Run(first) => ui.memory_mut(|m| m.request_focus(Id::unique(("feed-work", &self.ws.root, first)))),
            RowKey::Item(id) => {
                let place = self.items(shown).find(|(.., of)| *of == key);
                if let Some((at, rect, ..)) = place
                    && let Some(item) = self.feed.get(at)
                {
                    self.anchor(ui, app, item, id, rect).request_focus();
                }
            }
            _ => {}
        }
    }
}

/// The controls that were larger than their rooms, for the tests.
#[cfg(test)]
pub(super) mod fits {
    use super::{PlanSlot, Rect, RowKey, Ui, Vec2};
    use std::cell::RefCell;

    thread_local! {
        pub static OVER: RefCell<Vec<(&'static str, Vec2, Vec2)>> = const { RefCell::new(Vec::new()) };
        /// Where each slot painted.
        pub static PAINTED: RefCell<Vec<(RowKey, &'static str, Rect)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn note(slot: PlanSlot, drawn: Rect) {
        let (room, drawn) = (slot.rect.size(), drawn.size());
        // The fold lines are 2 points higher in Georgian and Thai, whose letters are; all shows.
        if room.y > 0.0 && (drawn.x > room.x + 1.0 || drawn.y > room.y + 2.0) {
            OVER.with(|over| over.borrow_mut().push((slot.part.key.name(), room, drawn)));
        }
    }

    /// The shapes a slot paints: those its layer has more of after it than before.
    pub struct Painted(usize);

    impl Painted {
        pub fn from(ui: &Ui) -> Painted {
            Painted(ui.ctx().graphics(|graphics| graphics.get(ui.layer_id()).map_or(0, |shapes| shapes.all_entries().len())))
        }

        /// Tells what shows of them all together.
        pub fn note(self, ui: &Ui, key: &RowKey, slot: PlanSlot) {
            let shows = ui.ctx().graphics(|graphics| {
                let shapes = graphics.get(ui.layer_id()).into_iter().flat_map(|shapes| shapes.all_entries()).skip(self.0);
                shapes.map(|shape| shape.shape.visual_bounding_rect().intersect(shape.clip_rect)).filter(|rect| rect.is_positive()).reduce(Rect::union)
            });
            PAINTED.with(|painted| painted.borrow_mut().extend(shows.map(|shows| (key.clone(), slot.part.key.name(), shows))));
        }
    }
}
