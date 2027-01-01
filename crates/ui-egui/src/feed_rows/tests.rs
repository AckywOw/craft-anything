//! The rows' plans against what the page draws for the same feed, what a row's content and key hold
//! on to, what a refresh costs, and a panel with a real conversation in craft-ui's `RichList`.

use super::around::Around;
use super::digest::{Digest, Pictures};
use super::*;
use crate::state::UserItem;
use crate::theme::{ThemeKind, Tokens, craft_look};
use crate::{CraftApp, demo, project};
use craft_anything_ai::rebuild::Step;
use craft_anything_engine::Mode;
use craft_anything_engine::feed::{PlanStatus, PlanStep};
use craft_anything_engine::workspace::{Claim, Workspace};
use craft_behavior::PlanMemo;
use craft_ui::list::{RichList, RichListState};
use craft_ui::primitives::FontsMeasure;
use craft_ui::style::{Corners, SurfaceKind};
use egui::{Rect, Ui};
use egui_kittest::Harness;

/// The whole conversation with the app's controls.
mod panel;

// ---- conversations ------------------------------------------------------------------------------

fn you(text: &str) -> FeedItem {
    FeedItem::User(UserItem::Text(text.into()))
}

fn said(text: &str) -> FeedItem {
    FeedItem::Agent { text: text.into(), streaming: false }
}

fn step(text: &str) -> FeedItem {
    FeedItem::Step { step: Step::Build, text: text.into() }
}

fn tools(names: &[&str], ok: bool) -> FeedItem {
    FeedItem::Work { tools: names.iter().map(|name| (name.to_string(), Some(ok))).collect(), notes: Vec::new() }
}

fn request(id: &str, kind: RequestKind, detail: &str) -> Request {
    Request {
        id: id.into(),
        kind,
        title: "Keep notes on this device only, or sync them?".into(),
        detail: detail.into(),
        choices: if kind == RequestKind::Question { vec!["This device".into(), "Sync".into()] } else { Vec::new() },
        allow_text: kind == RequestKind::Question,
        action: Some("bash:curl".into()),
        created_ms: 0,
    }
}

fn asked(request: Request, answer: Option<&str>) -> FeedItem {
    FeedItem::Ask { request, answer: answer.map(Into::into), submission: None }
}

fn check(similarity: Option<f32>) -> CheckResult {
    CheckResult {
        similarity: similarity.map(f64::from),
        claims: vec![
            Claim::new("The start page loads every file it asks for", true, ""),
            Claim::new("/about doesn't scroll sideways at 390 px", false, "it's 412 px wide"),
        ],
        unknowns: vec!["/about at 768 px couldn't be pictured".into()],
        ..CheckResult::new(CheckResult::WEB_VISUAL, 1, true, "1440 px: 95% alike (page height 900 vs 912 px)")
    }
}

const LONG_REQUEST: &str = "Keep the tags in the order I added them, show how many notes each one has, and let me rename a tag without losing the notes under it. When the last note with a tag goes, the tag goes too.";
const REPLY: &str = "**Tags** keep the order you added them in.\n\n- Each tag shows how many notes it has.\n- Renaming a tag keeps its notes.\n\nTo try it, run `npm start` and open the sidebar. I left the old tag file in place, so nothing is lost if you go back to the last version.";
const CODE_REPLY: &str = "## What changed\nThe function that reads the file:\n\n```rust\nfn read(path: &Path) -> io::Result<Vec<u8>> {\n    std::fs::read(path)\n}\n```\n\nIt is a library function now, so the binary and the tests share it.";

/// The feed the demo, the smoke tests and most of the snapshots show.
fn demo_feed() -> Feed {
    let mut app = demo::app(demo::engine(Mode::Beginner, true));
    demo::fill_project(&mut app);
    std::mem::take(&mut app.state.feed)
}

/// The conversations of the snapshots of the outline and of a message's actions.
fn outline_feed() -> Feed {
    let checked = |similarity: f64, round, good, note: &str| {
        FeedItem::Check(CheckResult { similarity: Some(similarity), ..CheckResult::new(CheckResult::WEB_VISUAL, round, good, note) })
    };
    let answered = Request { allow_text: false, action: None, ..request("q1", RequestKind::Question, "") };
    vec![
        you("Make a notes app with tags and a dark theme"),
        step("Planning the app"),
        tools(&["read", "write", "write", "bash"], true),
        said("The list and the editor are in place. Notes save as you type.\n\nNext I'll add tags."),
        asked(answered, Some("This device")),
        step("Adding tags"),
        tools(&["write", "bash", "bash"], true),
        checked(71.0, 1, false, "1440 px: 71% alike (page height 900 vs 1120 px)"),
        FeedItem::Error { message: "npm couldn't install react-markdown.".into(), remediation: None, log: None },
        you("Use plain text for now, no markdown"),
        tools(&["write", "bash"], true),
        checked(86.0, 2, true, "1440 px: 86% alike (page height 900 vs 940 px)"),
        said("Done: tags filter the list, and the dark theme follows the system."),
        you(LONG_REQUEST),
        said(REPLY),
        you("Try again"),
    ]
    .into()
}

/// The smoke tests' answer with long links.
fn wide_feed() -> Feed {
    vec![said("Before the long answer"), said(include_str!("../../tests/fixtures/message-width.md")), said("After the long answer")].into()
}

/// One item of every kind and state, over and over.
fn mixed_feed(turns: usize) -> Feed {
    let mut feed = Feed::new();
    for turn in 0..turns {
        feed.extend([
            FeedItem::Plan(vec![PlanStep { text: "Draw the map".into(), doing: "Drawing the map".into(), status: PlanStatus::Doing }]),
            you(&format!("Request {turn}. {}", "Make the list faster and keep the colours. ".repeat(1 + turn % 5))),
            step(&format!("Step {turn}: {}", "reading the files of the project ".repeat(1 + turn % 6))),
            tools(&["read_file", "write_file"], turn % 2 == 0),
            FeedItem::Work { tools: Vec::new(), notes: vec!["The build needs a newer Node, so I looked for one first.".into()] },
            said(&format!("Turn {turn}. {CODE_REPLY}")),
            step("Checking the build against the original…"),
            said(&"A line of the answer that goes on for a while, about the library and its strings.\n".repeat(turn * 3 % 31)),
            FeedItem::Check(check((turn % 2 == 0).then_some(80.0))),
            asked(request(&format!("q{turn}"), RequestKind::Question, "If it's yours, I can keep the original wording."), (turn % 3 == 0).then_some("Sync")),
            asked(request(&format!("a{turn}"), RequestKind::Approval, "{\n  \"command\": \"curl https://example.com\"\n}"), None),
            FeedItem::Error {
                message: "The builder stopped.".into(),
                remediation: Some("Run `claude auth login` in a terminal, then try again.".into()),
                log: Some("log.txt".into()),
            },
            FeedItem::PlanDismissed,
            FeedItem::Paused,
        ]);
    }
    feed
}

/// A feed whose last message is still arriving, with a question and an approval waiting.
fn live_feed() -> Feed {
    let mut feed = outline_feed();
    let waits = [("q2", RequestKind::Question), ("a2", RequestKind::Approval)].map(|(id, kind)| asked(request(id, kind, ""), None));
    feed.extend(waits);
    feed.push(FeedItem::Agent { text: REPLY.into(), streaming: true });
    feed
}

/// A feed that ends in a failure that can be tried again.
fn failed_feed() -> Feed {
    let mut feed = outline_feed();
    feed.push(FeedItem::Error { message: "The builder stopped.".into(), remediation: Some("Run `claude auth login` in a terminal.".into()), log: None });
    feed
}

// ---- how the page shows them --------------------------------------------------------------------

/// The state of a page that changes heights, owned for a [`Look`].
struct Page {
    advanced: bool,
    width: f32,
    running: bool,
    in_region: HashMap<String, String>,
    sending: Vec<String>,
    retry: Option<Option<String>>,
    shots: Pictures,
    asked: Vec<Asked>,
    language: String,
}

impl Page {
    fn new(advanced: bool, width: f32) -> Self {
        Page {
            advanced,
            width,
            running: false,
            in_region: HashMap::new(),
            sending: Vec::new(),
            retry: Some(None),
            shots: Pictures::default(),
            asked: Vec::new(),
            language: crate::i18n::language(),
        }
    }

    fn look<'a>(&'a self, button: ButtonWidth<'a>) -> Look<'a> {
        Look {
            advanced: self.advanced,
            width: self.width,
            running: self.running,
            asked: &self.asked,
            in_region: &self.in_region,
            sending: &self.sending,
            retry: self.retry.clone(),
            shots: &self.shots,
            language: &self.language,
            button,
        }
    }
}

/// Widths for tests that lay nothing out.
fn some_width(label: &str, icon: bool, size: ControlSize) -> f32 {
    label.len() as f32 * 7.0 + size.pad_x() * 2.0 + if icon { size.icon() } else { 0.0 }
}

fn refreshed(feed: &Feed, page: &Page) -> FeedRows {
    let mut rows = FeedRows::default();
    rows.refresh(feed, &page.look(&some_width), &Around::default());
    rows
}

fn keys(rows: &FeedRows) -> Vec<RowKey> {
    rows.rows.iter().map(|row| row.key.clone()).collect()
}

fn contents(rows: &FeedRows) -> HashMap<RowKey, ContentHash> {
    rows.rows.iter().map(|row| (row.key.clone(), row.content)).collect()
}

fn button_width(ui: &Ui, label: &str, icon: bool, size: ControlSize) -> f32 {
    crate::widgets::Button::new(crate::widgets::ButtonKind::Secondary, label).icon(icon.then_some("check")).size(size).width(ui)
}

/// The app without its pages, for what `draw` shows instead.
struct Bench<F> {
    app: CraftApp,
    draw: F,
}

impl<F: FnMut(&mut CraftApp, &mut Ui)> eframe::App for Bench<F> {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        theme::apply(ctx, self.app.theme_kind());
        self.app.take_finished_jobs();
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.app.raw_input_hook(ctx, input);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        (self.draw)(&mut self.app, ui);
    }
}

fn bench<F: FnMut(&mut CraftApp, &mut Ui) + 'static>(size: Vec2, kind: ThemeKind, advanced: bool, draw: F) -> Harness<'static, Bench<F>> {
    let _ = craft_ui::fonts::system_font_provider("en").map(|fonts| fonts.fingerprint());
    let mut app = demo::app(demo::engine(if advanced { Mode::Experienced } else { Mode::Beginner }, true));
    app.settings.theme = kind.id().into();
    let mut h = Harness::builder().with_size(size).build_eframe(move |cc| {
        CraftApp::setup_context(&cc.egui_ctx);
        Bench { app, draw }
    });
    // Until the fonts are there and the check's pictures are known to be missing.
    for _ in 0..30 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h
}

/// The room `width` wide at the top left of `ui`, as high as anything needs.
fn column(ui: &mut Ui, left: f32, width: f32) -> Ui {
    let room = Rect::from_min_size(egui::pos2(left, 0.0), Vec2::new(width, f32::INFINITY));
    ui.new_child(egui::UiBuilder::new().id_salt(left.to_bits()).max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)))
}

/// What a row holds, for the tables.
fn what(feed: &Feed, row: &Row) -> &'static str {
    match (&row.key, &feed[row.items.start]) {
        (RowKey::Run(_), _) => "run",
        (_, FeedItem::User(_)) => "user",
        (_, FeedItem::Agent { .. }) => "agent",
        (_, FeedItem::Step { .. }) => "step",
        (_, FeedItem::Paused) => "paused",
        (_, FeedItem::Work { .. }) => "work",
        (_, FeedItem::Ask { answer: Some(_), .. }) => "ask-answered",
        (_, FeedItem::Ask { request, .. }) if request.kind == RequestKind::Approval => "ask-approval",
        (_, FeedItem::Ask { .. }) => "ask-question",
        (_, FeedItem::Check(_)) => "check",
        (_, FeedItem::Error { .. }) => "error",
        (_, FeedItem::Plan(_) | FeedItem::PlanDismissed) => "plan",
    }
}

/// Each row of `feed`: what it is, how high the page draws it, and how high its plan is. With
/// `open`, runs of work are open and messages past the cut are whole.
fn heights(feed: &Feed, page: Page, open: bool) -> Vec<(&'static str, f32, f32)> {
    let (feed, advanced, width) = (feed.clone(), page.advanced, page.width);
    let d = tempfile::tempdir().expect("a folder");
    let ws = Workspace::create(d.path(), "Notes", "A notes app", craft_anything_engine::workspace::TargetRef::None).expect("a project");
    let out = std::rc::Rc::new(RefCell::new(Vec::new()));
    let told = std::rc::Rc::clone(&out);
    let mut rows = refreshed(&feed, &page);
    if open {
        let long = |row: &Row| matches!(&feed[row.items.start], FeedItem::Agent { text, .. } if text.lines().count() > 24);
        let to_open: Vec<_> = rows.rows.iter().filter(|row| matches!(row.key, RowKey::Run(_)) || long(row)).map(|row| row.key.clone()).collect();
        to_open.iter().for_each(|key| rows.toggle(key));
    }
    let draw = move |app: &mut CraftApp, ui: &mut Ui| {
        // What the page keeps of this in egui's memory.
        ui.data_mut(|data| {
            data.insert_temp(egui::Id::unique(("needs-you-in-region", &ws.root)), page.in_region.keys().cloned().collect::<Vec<_>>());
            for key in &rows.toggled {
                let open = match key {
                    RowKey::Run(first) => egui::Id::unique(("feed-work", &ws.root, first)),
                    RowKey::Item(id) => egui::Id::unique(("feed-prose", &ws.root, id)).with("open"),
                    _ => continue,
                };
                data.insert_temp(open, true);
            }
        });
        let was = project::drawn_heights(app, &mut column(ui, 0.0, width), &ws, &feed);
        let ctx_ui = &*ui;
        let button = |label: &str, icon: bool, size: ControlSize| button_width(ctx_ui, label, icon, size);
        rows.refresh(&feed, &page.look(&button), &Around::default());
        let plans = Rows { rows: &rows, feed: &feed, asked: &[], button: &button };
        let plans: Vec<_> = (0..plans.len()).map(|at| plans.plan(at)).collect();
        craft_look(ui, |ui| {
            let mut measure = FontsMeasure::of(ui);
            let gap = chat::MESSAGE_GAP + BETWEEN;
            let now = plans.iter().map(|plan| plan.extent(width, &mut measure, &mut PlanMemo::default()).extent - gap);
            assert_eq!(was.len(), plans.len(), "the page draws the same rows");
            *told.borrow_mut() = rows.rows.iter().map(|row| what(&feed, row)).zip(was).zip(now).map(|((what, was), now)| (what, was, now)).collect();
        });
    };
    drop(bench(Vec2::new(1300.0, 900.0), ThemeKind::Studio, advanced, draw));
    out.take()
}

/// Every plan is close to what the page draws, so the switch keeps the app's look. The table says
/// how close (`--nocapture`).
#[test]
fn plans_are_about_as_high_as_what_the_page_draws() {
    let mixed = mixed_feed(12);
    let feeds = [
        ("demo", demo_feed(), false),
        ("outline", outline_feed(), false),
        ("wide", wide_feed(), false),
        ("live", live_feed(), false),
        ("failed", failed_feed(), false),
        ("mixed", mixed.clone(), false),
        ("mixed, open", mixed, true),
    ];
    let mut classes: HashMap<(&str, u32), Vec<(f32, f32)>> = HashMap::new();
    for advanced in [false, true] {
        for width in [400.0, 560.0, 820.0, 1200.0] {
            for (name, feed, open) in &feeds {
                let mut page = Page::new(advanced, width);
                // Waiting in "Needs you" too, with the titles they have there.
                for item in feed.iter() {
                    if let FeedItem::Ask { request, answer: None, .. } = item
                        && ["q2", "a2"].contains(&&*request.id)
                    {
                        let approval = request.kind == RequestKind::Approval;
                        let title = if approval { needs_you::title(request, needs_you::Asked::of(request, |_| None)) } else { request.title.clone() };
                        page.in_region.insert(request.id.clone(), title);
                    }
                }
                let rows = heights(feed, page, *open);
                let (was, now) = rows.iter().fold((0.0, 0.0), |(was, now), row| (was + row.1, now + row.2));
                println!("{name} {width} {}: {} rows, {was:.0} -> {now:.0}", if advanced { "advanced" } else { "simple" }, rows.len());
                for (what, was, now) in rows {
                    classes.entry((what, width as u32)).or_default().push((was, now));
                    // A cut message may show a line more or less, with the button's room.
                    assert!((now - was).abs() <= 40.0_f32.max(was * 0.08), "{name} at {width}: {what} was {was}, is {now}");
                }
            }
        }
    }
    let mut classes: Vec<_> = classes.into_iter().collect();
    classes.sort_by_key(|(class, _)| *class);
    for ((what, width), rows) in classes {
        let mut by: Vec<f32> = rows.iter().map(|(was, now)| ((now - was) * 10.0).round() / 10.0).collect();
        by.sort_by(f32::total_cmp);
        let at = |share: f32| by[((by.len() - 1) as f32 * share) as usize];
        let same = by.iter().filter(|by| by.abs() < 1.0).count();
        println!("{what:>13} {width:>5}: {:>4} rows, {same:>4} within 1 pt; least {:>6}, median {:>6}, most {:>6}", by.len(), at(0.0), at(0.5), at(1.0));
    }
}

// ---- contents and keys --------------------------------------------------------------------------

/// The same item shown the same way has the same content, in a copy of the feed too, and a plan of
/// the same height; words, the mode and what is folded change it.
#[test]
fn content_is_of_the_item_and_how_it_is_shown() {
    let mut feed = mixed_feed(3);
    let page = Page::new(true, 820.0);
    let mut rows = refreshed(&feed, &page);
    let before = contents(&rows);
    assert_eq!(contents(&refreshed(&feed.clone(), &page)), before, "a copy of the feed");
    // Touched, but not changed.
    feed.iter_mut().for_each(drop);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    assert_eq!(contents(&rows), before);

    let of = |item: usize| RowKey::Item(feed.id(item).expect("an item"));
    let message = of(5);
    rows.toggle(&message);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    let toggled = contents(&rows);
    assert_eq!(before.iter().filter(|(key, content)| toggled[*key] != **content).map(|(key, _)| key).collect::<Vec<_>>(), [&message]);
    let simple = contents(&refreshed(&feed, &Page::new(false, 820.0)));
    assert_ne!(simple[&message], before[&message], "the glossary cuts its text elsewhere");
}

/// Each thing a row's height comes from is in its content: with another one the content is another.
#[test]
fn every_input_of_a_rows_height_is_in_its_content() {
    let shown = Shown::default();
    let usual = || Measured { print: 1, shown: &shown, language: "en", button: Some(2) };
    // No `..` in either: a new input needs a line below.
    let Measured { print: _, shown: _, language: _, button: _ } = usual();
    let Shown { advanced: _, beside: _, named: _, toggled: _, request: _, retry: _, shots: _ } = shown;
    let with = |change: &dyn Fn(&mut Shown)| {
        let mut shown = shown.clone();
        change(&mut shown);
        Measured { shown: &shown, ..usual() }.content()
    };
    let all = [
        ("nothing", usual().content()),
        ("the item", Measured { print: 3, ..usual() }.content()),
        ("the language", Measured { language: "he", ..usual() }.content()),
        ("the buttons' width", Measured { button: Some(4), ..usual() }.content()),
        ("the mode", with(&|shown| shown.advanced = true)),
        ("where a message's actions are", with(&|shown| shown.beside = true)),
        ("the builder's name", with(&|shown| shown.named = true)),
        ("what is folded", with(&|shown| shown.toggled = true)),
        ("a request in Needs you", with(&|shown| shown.request = Waiting::Elsewhere("Sync?".into()))),
        ("its title there", with(&|shown| shown.request = Waiting::Elsewhere("Keep?".into()))),
        ("a request whose answer is on its way", with(&|shown| shown.request = Waiting::Sending)),
        ("that it can be tried again", with(&|shown| shown.retry = Some(None))),
        ("the words on the last run", with(&|shown| shown.retry = Some(Some("2 minutes".into())))),
        ("pictures on their way", with(&|shown| shown.shots = Some(Shots::Loading))),
        ("the sizes of the pictures", with(&|shown| shown.shots = Some(Shots::Ready([Vec2::splat(1.0), Vec2::splat(2.0)])))),
    ];
    for (nth, (what, content)) in all.iter().enumerate() {
        let same = all.iter().take(nth).find(|(_, of)| of == content);
        assert!(same.is_none(), "{what} and {same:?} have one content");
    }
}

/// A conversation and a page in which every part of a [`Look`] shows somewhere.
fn all_of_it() -> (Feed, Page) {
    let waits = |id, kind| asked(request(id, kind, "{\n  \"command\": \"curl https://example.com\"\n}"), None);
    let failed = FeedItem::Error { message: "The builder stopped.".into(), remediation: None, log: None };
    let feed = vec![
        you("Make a notes app"),
        said("On it."),
        said("The list is in place."),
        FeedItem::Check(check(Some(80.0))),
        waits("q", RequestKind::Question),
        waits("a", RequestKind::Approval),
        step("One"),
        step("Two"),
        tools(&["bash"], true),
        failed,
    ];
    let mut page = Page::new(true, 820.0);
    let answer = crate::just_ask::Answer { text: "In `app/src`.".into(), from_session: true, backend: "Claude".into(), cost_usd: None };
    let question = craft_anything_engine::questions::AskedQuestion::new("Where is it?".into(), String::new(), true, "Claude".into(), None, 2);
    page.asked.push(question.into());
    page.asked[0].settle(Ok(answer));
    page.asked[0].collapsed = false;
    (feed.into(), page)
}

/// Where anything about how the conversation is shown changes a row's plan, the row has another
/// content and the list is told that the rows changed.
#[test]
fn a_row_whose_plan_changes_has_another_content_and_the_rows_another_revision() {
    let (feed, page) = all_of_it();
    // No `..`: a new part needs a line below.
    let Look { advanced: _, width: _, running: _, asked: _, in_region: _, sending: _, retry: _, shots: _, language: _, button: _ } = page.look(&some_width);
    let wide = |label: &str, icon: bool, size: ControlSize| some_width(label, icon, size) * 3.0;
    let id = |at: usize| feed.id(at).expect("an item");
    let (check, usual, large): (_, ButtonWidth<'_>, ButtonWidth<'_>) = (id(3), &some_width, &wide);
    type Change<'a> = (&'a str, Box<dyn Fn(&mut Page) + 'a>, ButtonWidth<'a>);
    let changes: Vec<Change<'_>> = vec![
        ("the mode", Box::new(|page| page.advanced = false), usual),
        ("where a message's actions are", Box::new(|page| page.width = 320.0), usual),
        ("a request in Needs you", Box::new(|page| page.in_region.extend([("q".into(), "Sync?".into())])), usual),
        ("no way to go on from a failure", Box::new(|page| page.retry = None), usual),
        ("the words on the last run", Box::new(|page| page.retry = Some(Some("It took 2 minutes.".into()))), usual),
        ("pictures on their way", Box::new(|page| page.shots.set(&check, Some(Shots::Loading))), usual),
        ("pictures", Box::new(|page| page.shots.set(&check, Some(Shots::Ready([Vec2::new(100.0, 70.0); 2])))), usual),
        ("a question that opens or folds", Box::new(|page| page.asked[0].collapsed ^= true), usual),
        ("a question without its answer", Box::new(|page| page.asked[0].answer = None), usual),
        ("the buttons' width", Box::new(|_| {}), large),
    ];
    let plans = |rows: &FeedRows, page: &Page, button: ButtonWidth<'_>| {
        let source = Rows { rows, feed: &feed, asked: &page.asked, button };
        (0..source.len()).map(|at| (source.key(at), source.plan(at).content_hash())).collect::<HashMap<_, _>>()
    };
    let mut wrong = Vec::new();
    for (what, change, button) in changes {
        let (_, mut page) = all_of_it();
        let mut rows = refreshed(&feed, &page);
        let (revision, before, planned) = (rows.revision, contents(&rows), plans(&rows, &page, usual));
        change(&mut page);
        rows.refresh(&feed, &page.look(button), &Around::default());
        // Made afresh, so that no plan is an old one that was kept.
        let mut fresh = FeedRows::default();
        fresh.refresh(&feed, &page.look(button), &Around::default());
        let (now, planned_now) = (contents(&rows), plans(&fresh, &page, button));
        let others: Vec<&RowKey> = planned.iter().filter(|(key, plan)| planned_now.get(*key).is_some_and(|now| now != *plan)).map(|(key, _)| key).collect();
        assert!(!others.is_empty(), "{what} changes a plan");
        wrong.extend(others.into_iter().filter(|key| now[*key] == before[*key]).map(|key| format!("{what}: {key:?} has the content it had")));
        if rows.revision == revision {
            wrong.push(format!("{what}: the list isn't told"));
        }
    }
    // What changes no plan here: the answer that is on its way only disables the controls, a build
    // that goes on shows its work, and the language is the whole process's.
    let working: Feed = vec![you("Make a notes app"), step("One"), step("Two"), tools(&["bash"], true)].into();
    let mut told = |what: &str, feed: &Feed, others: &[FeedId], change: &dyn Fn(&mut Page)| {
        let (_, mut page) = all_of_it();
        let mut rows = refreshed(feed, &page);
        let (revision, before) = (rows.revision, contents(&rows));
        change(&mut page);
        rows.refresh(feed, &page.look(&some_width), &Around::default());
        let now = contents(&rows);
        if rows.revision == revision || now == before {
            wrong.push(format!("{what}: the list isn't told"));
        }
        let keys = others.iter().cloned().map(RowKey::Item);
        wrong.extend(keys.filter(|key| now[key] == before[key]).map(|key| format!("{what}: {key:?} has the content it had")));
    };
    told("an answer on its way", &feed, &[id(4)], &|page| page.sending.push("q".into()));
    told("a build that goes on", &working, &[], &|page| page.running = true);
    told("the language", &feed, &[id(0), id(1), id(2), id(3), id(4), id(5), id(9)], &|page| page.language = "he".into());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The builder's name goes to its first message after the person's, whichever that is now.
#[test]
fn a_message_that_takes_over_the_builders_name_has_another_content() {
    let (mut feed, page) = all_of_it();
    let mut rows = refreshed(&feed, &page);
    let second = RowKey::Item(feed.id(2).expect("an item"));
    let before = contents(&rows)[&second];
    feed.remove(1);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    assert_ne!(contents(&rows)[&second], before);
}

/// A star, a tick, what a selection's Show located and a find match are painted on a row, and
/// measure none again.
#[test]
fn what_is_only_painted_is_not_in_a_rows_content() {
    let d = tempfile::tempdir().expect("a folder");
    let ws = Workspace::create(d.path(), "Notes", "A notes app", craft_anything_engine::workspace::TargetRef::None).expect("a project");
    let mut feed = craft_anything_engine::feed::load_for_write(&ws);
    feed.extend(outline_feed());
    craft_anything_engine::feed::save(&ws.root, &mut feed).expect("saved");
    let mut app = demo::app(demo::engine(Mode::Beginner, true));
    app.open_workspace(ws.clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while (app.state.feed.is_empty() || project::reading_conversation(&app, &ws.root)) && std::time::Instant::now() < deadline {
        app.take_finished_jobs();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let page = Page::new(false, 820.0);
    let mut rows = FeedRows::default();
    rows.refresh(&app.state.feed, &page.look(&some_width), &Around::default());
    let (before, revision) = (contents(&rows), rows.revision);
    assert!(before.len() > 5, "the conversation is there");

    let ctx = egui::Context::default();
    CraftApp::setup_context(&ctx);
    let id = app.state.feed.entries().find(|entry| matches!(entry.item, FeedItem::Agent { .. })).map(|entry| entry.id).expect("a message");
    app.set_star(&id, true);
    crate::selecting::toggle(&mut app, &ctx);
    let feed = std::mem::take(&mut app.state.feed);
    crate::selecting::pressed(&mut app, &ctx, &ws, &feed, &id, false);
    app.state.feed = feed;
    assert!(app.selecting.is_some(), "messages are being selected");
    crate::find::open(&mut app, &ctx);
    assert!(app.state.keys.find.is_some(), "the find bar is open");
    rows.refresh(&app.state.feed, &page.look(&some_width), &Around::default());
    assert_eq!(contents(&rows), before);
    assert_eq!(rows.revision, revision, "nothing was made again");
}

/// Two plans that differ only in a colour are as high as each other, to the list as well.
#[test]
fn colours_are_in_no_plans_hash() {
    let plain = prose("The library reads a function.", false);
    let marked = prose("The **library** reads a function.", true);
    let hash = |blocks: Vec<PlanBlock>| RowPlan::new(blocks).content_hash();
    let recoloured = |ink: u32| {
        let mut blocks = Blocks::default();
        blocks.text(TextSpec::spans(vec![span("The library reads a function.", ink)]));
        hash(blocks.0)
    };
    assert_eq!(recoloured(ink::TEXT), recoloured(ink::GLOSSARY + 3));
    assert_ne!(hash(plain), hash(marked), "a bold word is another shape");
}

/// Every kind of item has a row, but for those the page draws nothing for either.
#[test]
fn every_kind_of_item_has_its_row() {
    let feed = mixed_feed(1);
    for (advanced, without) in [(true, ["Plan(", "PlanDismissed"].as_slice()), (false, ["Plan(", "PlanDismissed", "Work"].as_slice())] {
        let shown = Shown { advanced, beside: true, ..Shown::default() };
        for item in feed.iter() {
            let name = format!("{item:?}");
            let none = without.iter().any(|kind| name.starts_with(kind));
            let plan = item_plan(item, &shown, &some_width);
            assert_eq!(plan.is_none(), none, "advanced {advanced}: {name}");
            assert!(plan.is_none_or(|plan| plan.blocks.len() > 1 && !plan.is_cut_off()), "{name}");
        }
    }
}

/// A row keeps its key as the conversation grows, as words stream in and as work folds and opens.
#[test]
fn keys_are_unique_and_stay_with_their_rows() {
    let unique = |rows: &FeedRows| {
        let keys = keys(rows);
        assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len());
        assert!(keys.iter().enumerate().all(|(at, key)| rows.places.get(key) == Some(&at)) && rows.places.len() == keys.len());
        keys
    };
    let mut feed = mixed_feed(4);
    let mut page = Page::new(true, 820.0);
    let mut rows = refreshed(&feed, &page);
    let before = unique(&rows);

    // More comes, and streams.
    feed.push(FeedItem::Agent { text: "Now".into(), streaming: true });
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    let more = unique(&rows);
    assert!(more.starts_with(&before) && more.len() == before.len() + 1);
    let content = rows.rows.last().map(|row| row.content);
    if let Some(FeedItem::Agent { text, .. }) = feed.last_mut() {
        text.push_str(" the tags are in place.");
    }
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    assert_eq!(unique(&rows), more);
    assert_ne!(rows.rows.last().map(|row| row.content), content);

    // A run opens to its items under its line, and folds again.
    let run = rows.rows.iter().position(|row| row.items.len() > 1).expect("a run");
    let line = rows.rows[run].key.clone();
    let inside = rows.rows[run].items.len();
    rows.toggle(&line);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    let open = unique(&rows);
    assert_eq!(open.len(), more.len() + inside);
    assert!(open.starts_with(&more[..=run]) && open.ends_with(&more[run + 1..]));
    rows.toggle(&line);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    assert_eq!(unique(&rows), more);

    // Work shows as it happens and folds once words follow; its items had these keys all along.
    page.running = true;
    feed.extend([step("One"), tools(&["bash"], true), step("Two")]);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    let live = unique(&rows);
    assert_eq!(live.len(), more.len() + 3);
    feed.push(said("Done."));
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    let folded = unique(&rows);
    assert_eq!(folded.len(), more.len() + 2);
    rows.toggle(&folded[more.len()]);
    rows.refresh(&feed, &page.look(&some_width), &Around::default());
    assert_eq!(unique(&rows)[more.len() + 1..][..3], live[more.len()..]);
}

/// Rows brought up to date a change at a time are the rows made from all of it.
#[test]
fn a_refresh_after_each_change_comes_to_the_same_rows() {
    for advanced in [false, true] {
        let page = Page::new(advanced, 820.0);
        let mut feed = Feed::new();
        let mut rows = FeedRows::default();
        let mut digest = Digest::default();
        let mut same = |feed: &Feed, what: &str| {
            let mut afresh = Digest::default();
            digest.refresh(feed);
            afresh.refresh(feed);
            assert_eq!(digest, afresh, "{what}");
            assert_eq!(digest.told(feed), project::Told::of(feed), "{what}");
            rows.refresh(feed, &page.look(&some_width), &Around::default());
            let all = refreshed(feed, &page);
            let of = |rows: &FeedRows| rows.rows.iter().map(|row| (row.key.clone(), row.items.clone(), row.content, row.named)).collect::<Vec<_>>();
            assert_eq!(of(&rows), of(&all), "advanced {advanced}: {what}");
        };
        for (at, item) in mixed_feed(2).into_iter().enumerate() {
            feed.push(item);
            same(&feed, &format!("item {at} came"));
        }
        for at in [3, 20, 8] {
            feed.remove(at);
            same(&feed, &format!("item {at} went"));
        }
        if let Some(item) = feed.get_mut(4) {
            *item = you("Something else");
        }
        same(&feed, "an item became another");
        while feed.pop().is_some() {
            same(&feed, "the last went");
        }
    }
}

// ---- costs --------------------------------------------------------------------------------------

/// What one more item or word costs doesn't grow with the conversation, and neither does looking a
/// row up; a frame in which nothing changed reads nothing.
#[test]
fn a_change_costs_the_same_in_a_long_conversation() {
    let page = Page::new(false, 820.0);
    let cost = |turns: usize| {
        let mut feed = mixed_feed(turns);
        let mut rows = refreshed(&feed, &page);
        let items = feed.len();
        assert!(counts::of(&counts::READ, || drop(refreshed(&feed, &page))) == items, "each item is read once");
        assert_eq!(counts::of(&counts::READ, || rows.refresh(&feed, &page.look(&some_width), &Around::default())), 0, "nothing changed");
        feed.push(FeedItem::Agent { text: "The library".into(), streaming: true });
        let came = counts::of(&counts::READ, || rows.refresh(&feed, &page.look(&some_width), &Around::default()));
        if let Some(FeedItem::Agent { text, .. }) = feed.last_mut() {
            text.push_str(" is in place.");
        }
        let grew = counts::of(&counts::READ, || rows.refresh(&feed, &page.look(&some_width), &Around::default()));
        let source = Rows { rows: &rows, feed: &feed, asked: &[], button: &some_width };
        let last = source.len() - 1;
        let key = source.key(last);
        let looked = counts::of(&counts::KEYS, || assert_eq!(source.index_of(&key), Some(last)));
        let contents = |count| counts::of(count, || assert!((0..source.len()).all(|at| source.content(at) == rows.rows[at].content)));
        [came, grew, looked, contents(&counts::READ), contents(&counts::PARSED), contents(&counts::SEARCHED)]
    };
    assert_eq!(cost(3), [1, 1, 0, 0, 0, 0]);
    assert_eq!(cost(300), cost(3));
}

/// The rows are told of the checks' pictures whatever order those came in, and a picture that is
/// read again leaves its row as high as it was.
#[test]
fn pictures_have_no_order_and_keep_their_sizes_while_they_are_read_again() {
    let feed = mixed_feed(2);
    let (one, two) = (feed.id(8).expect("a check"), feed.id(22).expect("a check"));
    let ready = Some(Shots::Ready([Vec2::new(100.0, 70.0); 2]));
    let (mut first, mut second) = (Pictures::default(), Pictures::default());
    first.set(&one, ready);
    let before = first.print();
    first.set(&two, None);
    second.set(&two, None);
    second.set(&one, Some(Shots::Loading));
    assert_ne!(first.print(), second.print());
    second.set(&one, ready);
    assert!(first.print() == second.print() && first.print() != before);
    second.set(&one, Some(Shots::Loading));
    assert_eq!((second.get(&one), second.print()), (ready, first.print()));
}

/// A message's Markdown is read, and the glossary searched for it, once for as long as it is the
/// same; however many are read, the plans kept stay few.
#[test]
fn a_message_is_parsed_once_and_few_plans_are_kept() {
    let feed = mixed_feed(400);
    let page = Page::new(false, 820.0);
    let rows = refreshed(&feed, &page);
    let source = Rows { rows: &rows, feed: &feed, asked: &[], button: &some_width };
    let near = 0..40;
    let read = |count| counts::of(count, || near.clone().for_each(|at| drop(source.plan(at))));
    assert!(read(&counts::PARSED) > 0);
    assert_eq!([read(&counts::PARSED), read(&counts::SEARCHED)], [0, 0], "from the second frame on");
    (0..source.len()).for_each(|at| drop(source.plan(at)));
    assert!(source.len() > PLANS_KEPT * 2 && rows.plans.borrow().kept.len() <= PLANS_KEPT);
    let last = source.len() - 20..source.len();
    assert_eq!(counts::of(&counts::PARSED, || last.for_each(|at| drop(source.plan(at)))), 0, "the last used are kept");
}

// ---- the panel ----------------------------------------------------------------------------------

/// `feed` in craft-ui's list, in all the room of `ui`. The parts the app draws are boxes for now.
fn show(ui: &mut Ui, state: &mut RichListState<RowKey>, rows: &mut FeedRows, feed: &Feed, page: &Page) {
    let ctx_ui = ui.new_child(egui::UiBuilder::new());
    let button = |label: &str, icon: bool, size: ControlSize| button_width(&ctx_ui, label, icon, size);
    rows.refresh(feed, &page.look(&button), &Around::default());
    let source = Rows { rows, feed, asked: &[], button: &button };
    craft_look(ui, |ui| {
        let _ = RichList::new(tr("Messages"), state)
            .show_rows(ui, &source, |_, row| dress(row).slots(|ui, slot| ui.draw().surface(slot.rect, SurfaceKind::Frame, Corners::All)));
    });
}

/// A real conversation shows in the list, its rows as high as their plans, and a second frame reads
/// no message again. With `CRAFT_FEED_ROWS_PICTURES` set to a folder, both themes are saved there,
/// the page's own drawing on the left and the list on the right.
#[test]
fn a_real_conversation_shows_in_the_list() {
    let pictures = std::env::var_os("CRAFT_FEED_ROWS_PICTURES").map(std::path::PathBuf::from);
    for (kind, name) in [(ThemeKind::Studio, "dark"), (ThemeKind::StudioLight, "light")] {
        let d = tempfile::tempdir().expect("a folder");
        let ws = Workspace::create(d.path(), "Notes", "A notes app", craft_anything_engine::workspace::TargetRef::None).expect("a project");
        let mut feed = demo_feed();
        feed.extend([you(LONG_REQUEST), said(REPLY), said(CODE_REPLY)]);
        let (width, height) = (620.0, 1500.0);
        let page = Page::new(false, width);
        let (mut state, mut rows) = (RichListState::new(), FeedRows::default());
        let draw = move |app: &mut CraftApp, ui: &mut Ui| {
            let t = Tokens::get(ui.ctx());
            ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, t.canvas);
            project::drawn_heights(app, &mut column(ui, 16.0, width), &ws, &feed);
            let room = Rect::from_min_size(egui::pos2(width + 48.0, 0.0), Vec2::new(width, height));
            let mut right = ui.new_child(egui::UiBuilder::new().max_rect(room));
            show(&mut right, &mut state, &mut rows, &feed, &page);
        };
        let mut h = bench(Vec2::new(width * 2.0 + 64.0, height), kind, false, draw);
        assert_eq!(counts::of(&counts::PARSED, || h.run_steps(3)), 0, "{name}: read while it was opened");
        use egui_kittest::kittest::{NodeT, Queryable};
        let list = h.get_by_role_and_label(egui::accesskit::Role::List, "Messages");
        let rects: Vec<Rect> = list.query_all_by_role(egui::accesskit::Role::ListItem).map(|row| row.rect()).collect();
        assert!(rects.len() > 5 && rects.windows(2).all(|two| (two[0].bottom() - two[1].top()).abs() < 1.0), "{name}: {rects:?}");
        assert!(list.accesskit_node().size_of_set().is_some_and(|size| size >= rects.len()));
        if let Some(pictures) = &pictures {
            h.render().expect("a picture").save(pictures.join(format!("app-feed-rows-{name}.png"))).expect("saved");
        }
    }
}
