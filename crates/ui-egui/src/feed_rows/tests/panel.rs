//! A conversation with the app's controls in the rows, on its own in a window: a scripted session
//! whose every frame is checked for rows that move by themselves, where the conversation is scrolled
//! to, what each control does, and how the rows compare with the page's own drawing.

use super::*;
use crate::feed_rows::conversation::{Conversation, fits};
use crate::feed_rows::position::Scroll;
use crate::just_ask;
use craft_anything_ai::rebuild::{Note, RunSet, StandIns};
use craft_anything_engine::workspace::{PageLikeness, Status, TargetRef};
use craft_behavior::testing::{moved_rows, painted_rows};
use egui_kittest::kittest::Queryable;
use std::cell::Cell;
use std::rc::Rc;

type Draw = Box<dyn FnMut(&mut CraftApp, &mut Ui)>;

/// What one frame showed: each row's top from the view's, and its height.
#[derive(Clone, Default)]
struct Frame {
    rows: Vec<(RowKey, f64, f32)>,
}

impl Frame {
    fn top(&self, key: &RowKey) -> Option<f64> {
        self.rows.iter().find(|row| row.0 == *key).map(|row| row.1)
    }
}

/// A conversation alone in a window.
struct Panel {
    h: Harness<'static, Bench<Draw>>,
    talk: Rc<RefCell<Conversation>>,
    /// The room it has in the window.
    size: Rc<Cell<Vec2>>,
    waiting: Rc<RefCell<Vec<Note>>>,
    /// Where a popup with a button lies, outside the conversation or over it.
    beside: Rc<Cell<Option<Rect>>>,
    frame: Rc<RefCell<Frame>>,
    _folder: tempfile::TempDir,
}

/// The button of a [`Panel`]'s popup.
fn beside_id() -> egui::Id {
    egui::Id::unique("beside-button")
}

fn project(name: &str) -> (tempfile::TempDir, Workspace) {
    let d = tempfile::tempdir().expect("a folder");
    let mut ws = Workspace::create(d.path(), name, "A notes app", TargetRef::None).expect("a project");
    ws.manifest.status = Status::Ready;
    (d, ws)
}

impl Panel {
    fn new(size: Vec2, advanced: bool, feed: Feed) -> Panel {
        let (folder, ws) = project("Notes");
        let talk = Rc::new(RefCell::new(Conversation::default()));
        let (room, waiting, frame) = (Rc::new(Cell::new(size)), Rc::new(RefCell::new(Vec::new())), Rc::new(RefCell::new(Frame::default())));
        let beside = Rc::new(Cell::new(None::<Rect>));
        let draw: Draw = {
            let (talk, room, waiting, frame) = (Rc::clone(&talk), Rc::clone(&room), Rc::clone(&waiting), Rc::clone(&frame));
            let beside = Rc::clone(&beside);
            let mut first = Some((ws, feed));
            Box::new(move |app, ui| {
                if let Some((ws, feed)) = first.take() {
                    (app.workspace, app.state.feed) = (Some(ws), feed);
                }
                let Some(ws) = app.workspace.clone() else { return };
                let ctx = ui.ctx().clone();
                ui.painter().rect_filled(ctx.content_rect(), 0.0, Tokens::get(&ctx).canvas);
                crate::find::update(app);
                let view = Rect::from_min_size(egui::pos2(0.0, 0.0), room.get());
                // The conversation as a whole can have the keyboard, as on the page.
                ui.interact(view, crate::keys::feed_id(), egui::Sense::focusable_noninteractive());
                let notes = waiting.borrow().clone();
                let mut talk = talk.borrow_mut();
                talk.show(app, &mut ui.new_child(egui::UiBuilder::new().max_rect(view)), &ws, &notes);
                let rows = talk.shown().iter().map(|row| (row.key.clone(), f64::from(row.rect.top() - view.top()), row.rect.height())).collect();
                *frame.borrow_mut() = Frame { rows };
                if let Some(rect) = beside.get() {
                    egui::Area::new(egui::Id::unique("beside")).order(egui::Order::Foreground).fixed_pos(rect.min).show(&ctx, |ui| {
                        let (_, rect) = ui.allocate_space(rect.size());
                        ui.interact(rect, beside_id(), egui::Sense::click());
                    });
                }
            })
        };
        let h = bench(size, ThemeKind::Studio, advanced, draw);
        Panel { h, talk, size: room, waiting, beside, frame, _folder: folder }
    }

    fn app(&mut self) -> &mut CraftApp {
        &mut self.h.state_mut().app
    }

    fn root(&mut self) -> std::path::PathBuf {
        self.app().workspace.as_ref().map(|ws| ws.root.clone()).expect("a project")
    }

    fn step(&mut self) -> Frame {
        self.h.step();
        // A plan that panics shows a line that stands in for its row.
        assert_eq!(self.talk.borrow_mut().position().list().take_broken(), []);
        self.frame.borrow().clone()
    }

    /// Steps until what eases has come to rest.
    fn rest(&mut self) -> Frame {
        for _ in 0..40 {
            self.h.step();
        }
        self.step()
    }

    fn key(&mut self, at: usize) -> RowKey {
        RowKey::Item(self.app().state.feed.id(at).expect("an item"))
    }

    fn at_end(&self) -> bool {
        self.talk.borrow_mut().position().list().is_at_end()
    }

    fn wheel(&mut self, points: f32) {
        self.wheel_at((self.size.get() / 2.0).to_pos2(), points);
    }

    fn wheel_at(&mut self, at: egui::Pos2, points: f32) {
        self.h.event(egui::Event::PointerMoved(at));
        self.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, points),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
    }

    fn click(&mut self, label: &str) {
        let at = self.h.get_all_by_label(label).next().expect("the control").rect().center();
        self.press_at(at);
    }

    fn press_at(&mut self, at: egui::Pos2) {
        self.h.event(egui::Event::PointerMoved(at));
        self.h.step();
        for pressed in [true, false] {
            self.h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            self.h.step();
        }
    }

    fn find(&mut self, words: &str) {
        let ctx = self.h.ctx.clone();
        crate::find::open(self.app(), &ctx);
        self.app().state.keys.find.as_mut().expect("the find bar").query = words.into();
    }

    fn says(&mut self, more: &str) {
        match self.app().state.feed.last_mut() {
            Some(FeedItem::Agent { text, streaming: true }) => text.push_str(more),
            _ => self.app().state.feed.push(FeedItem::Agent { text: more.into(), streaming: true }),
        }
    }
}

/// The rows that moved between two frames though the person did nothing to them.
fn moved(before: &Frame, after: &Frame, height: f32) -> Vec<RowKey> {
    let rows = |frame: &Frame| painted_rows(0, frame.rows.iter().cloned());
    moved_rows(&rows(before), &rows(after), 0.0..f64::from(height))
}

/// How far the rows in both frames went, where all went as far.
fn shift(before: &Frame, after: &Frame) -> Option<f64> {
    let by: Vec<f64> = before.rows.iter().filter_map(|row| after.top(&row.0).map(|top| top - row.1)).collect();
    let first = *by.first()?;
    by.iter().all(|by| (by - first).abs() < 0.01).then_some(first)
}

// ---- a session -----------------------------------------------------------------------------------

/// A person reads back while an answer comes in, a question arrives, work is opened and folded, a
/// word is found and the window is resized. On every frame the rows are where they were, but for
/// what the person just did and below a row whose own content changed.
#[test]
fn no_row_moves_by_itself_through_a_session() {
    let size = Vec2::new(760.0, 620.0);
    let mut panel = Panel::new(size, true, mixed_feed(12));
    let mut wrong: Vec<String> = Vec::new();
    let last = panel.rest();
    assert!(panel.at_end() && last.rows.len() > 3, "it opens at its end");

    // An answer comes in at the end, which is followed: the rows go up together.
    let mut before = last;
    for n in 0..20 {
        panel.says(&format!("Line {n} of the answer, about the library and its strings.\n\n"));
        let now = panel.step();
        let end = now.rows.last().map_or(0.0, |row| row.1 + f64::from(row.2));
        if !panel.at_end() || (end - f64::from(size.y)).abs() > 1.0 {
            wrong.push(format!("following, piece {n}: the end is at {end}"));
        }
        // All but the answer itself, which grows downwards.
        if shift(&before, &now).is_none_or(|by| by > 0.01) {
            wrong.push(format!("following, piece {n}: the rows went different ways"));
        }
        before = now;
    }

    // The person scrolls up while it goes on.
    panel.wheel(900.0);
    for n in 0..40 {
        panel.says("more words ");
        let now = panel.step();
        if shift(&before, &now).is_none_or(|by| by < -0.01) {
            wrong.push(format!("scrolling up, frame {n}: the rows went different ways"));
        }
        before = now;
    }
    assert!(!panel.at_end(), "no longer at the end");
    for n in 0..20 {
        panel.says(&format!("And line {n}.\n\n"));
        let now = panel.step();
        // The answer may be in view, and grows downwards.
        let moves = moved(&before, &now, size.y);
        if !moves.is_empty() || shift(&before, &now) != Some(0.0) {
            wrong.push(format!("reading back, piece {n}: {moves:?}, {:?}", shift(&before, &now)));
        }
        before = now;
    }

    // A question arrives, and what came before it is done.
    if let Some(FeedItem::Agent { streaming, .. }) = panel.app().state.feed.last_mut() {
        *streaming = false;
    }
    panel.app().state.feed.push(asked(request("new", RequestKind::Question, "If it's yours, I can keep the original wording."), None));
    for n in 0..10 {
        let now = panel.step();
        if shift(&before, &now) != Some(0.0) {
            wrong.push(format!("a question arrives, frame {n}: {:?}", moved(&before, &now, size.y)));
        }
        before = now;
    }

    // A run of work opens and folds under its line.
    let line = loop {
        let fits = |row: &&(RowKey, f64, f32)| matches!(row.0, RowKey::Run(_)) && row.1 > 40.0 && row.1 < 300.0;
        if let Some(row) = before.rows.iter().find(fits) {
            break row.clone();
        }
        panel.wheel(200.0);
        before = panel.rest();
    };
    let list = |panel: &Panel| panel.talk.borrow().shown().iter().find(|row| row.key == line.0).map(|row| row.rect);
    for what in ["opens", "folds"] {
        let rows = before.rows.len();
        let rect = list(&panel).expect("the run's line");
        // On its facts, clear of the name of the builder over them.
        panel.press_at(egui::pos2(rect.left() + 40.0, rect.bottom() - chat::MESSAGE_GAP - BETWEEN - 8.0));
        for n in 0..20 {
            let now = panel.step();
            // On the first of these its steps come or go under it, and what follows makes room;
            // what is over it, and its line, stay. After that nothing moves.
            let over = |frame: &Frame| frame.rows.iter().filter(|row| row.1 <= line.1 && row.1 + f64::from(row.2) > 0.0).cloned().collect::<Vec<_>>();
            if over(&now) != over(&before) || (n > 0 && now.rows != before.rows) {
                wrong.push(format!("a run {what}, frame {n}: its line went from {:?} to {:?}", before.top(&line.0), now.top(&line.0)));
            }
            if n == 0 {
                assert!(now.rows.len() != rows || now.rows.iter().map(|row| &row.0).ne(before.rows.iter().map(|row| &row.0)), "the run {what}");
            }
            before = now;
        }
    }

    // A word is found far up: its row comes into the middle of the view, and stays.
    panel.find("Request 2.");
    panel.rest();
    let found = panel.key(2 * 14 + 1);
    let mut before = panel.step();
    let row = before.rows.iter().find(|row| row.0 == found).cloned().expect("the match is in view");
    let middle = row.1 + f64::from(row.2) / 2.0;
    assert!((middle - f64::from(size.y) / 2.0).abs() < f64::from(row.2).max(40.0), "about the middle: {middle}");
    for n in 0..20 {
        let now = panel.step();
        if now.rows != before.rows {
            wrong.push(format!("after the jump, frame {n}: {:?}", moved(&before, &now, size.y)));
        }
        before = now;
    }

    // The window gets narrower and as wide as it was, a step a frame.
    let wide = before;
    let widths = (1..=20).map(|n| 760.0 - 15.0 * n as f32).chain((0..=19).rev().map(|n| 760.0 - 15.0 * n as f32));
    for width in widths {
        panel.size.set(Vec2::new(width, size.y));
        let now = panel.step();
        let moves = moved(&wide, &now, size.y);
        if !moves.is_empty() {
            wrong.push(format!("resizing, {width} wide: {moves:?}"));
        }
    }
    let back = panel.rest();
    if back.rows != wide.rows {
        wrong.push(format!("as wide as before: {:?}", moved(&wide, &back, size.y)));
    }
    assert!(wrong.is_empty(), "{} frames:\n{}", wrong.len(), wrong.join("\n"));
}

// ---- where it is ---------------------------------------------------------------------------------

/// What is added at the end is followed until the person scrolls away; "Jump to latest" shows then,
/// goes back, and gives the keyboard to the prompt box where it was pressed with it.
#[test]
fn the_end_is_followed_until_the_person_scrolls_away_and_again_after_the_jump() {
    let size = Vec2::new(700.0, 500.0);
    let mut panel = Panel::new(size, false, mixed_feed(8));
    panel.rest();
    assert!(panel.h.query_by_label("Jump to latest").is_none(), "at the end there is nothing to jump to");
    panel.wheel(1500.0);
    let there = panel.rest();
    panel.app().state.feed.push(said("Something new."));
    assert!(panel.rest().rows == there.rows && !panel.at_end(), "the person's place wins");
    let jump = panel.h.get_by_label("Jump to latest");
    jump.focus();
    panel.h.step();
    panel.h.event(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
    panel.rest();
    assert!(panel.at_end() && panel.h.query_by_label("Jump to latest").is_none());
    panel.app().state.feed.push(said("And more."));
    let now = panel.rest();
    let newest = panel.app().state.feed.len() - 1;
    let newest = panel.key(newest);
    assert!(panel.at_end() && now.top(&newest).is_some(), "followed again");
}

/// The keyboard scrolls by steps, pages and to both ends.
#[test]
fn the_keyboard_scrolls_by_steps_pages_and_to_both_ends() {
    let mut panel = Panel::new(Vec2::new(700.0, 500.0), false, mixed_feed(8));
    let end = panel.rest();
    let ctx = panel.h.ctx.clone();
    let by = |panel: &mut Panel, by| {
        panel.talk.borrow_mut().scroll(&ctx, by);
        panel.rest()
    };
    let up = by(&mut panel, Scroll::Steps(-1.0));
    let step = shift(&end, &up).expect("rows in both");
    let page = shift(&up, &by(&mut panel, Scroll::Pages(-0.5))).expect("rows in both");
    assert!(step > 10.0 && page > step * 2.0, "a step {step}, half a page {page}");
    let start = by(&mut panel, Scroll::Start);
    let first = start.rows.first().cloned().expect("a row");
    assert!(first.1 == 0.0 && panel.talk.borrow().rows().places.get(&first.0) == Some(&0), "the start: {first:?}");
    by(&mut panel, Scroll::End);
    assert!(panel.at_end());
}

/// Find goes to matches in folded work and past the cut of a long message, which it opens, and on to
/// the next and back.
#[test]
fn find_opens_what_hides_a_match_and_goes_to_the_next_and_back() {
    let mut feed = mixed_feed(6);
    feed.insert(3, step("Sorting the walrus notes"));
    feed.insert(40, said(&format!("{}The walrus is at the end.", "A line of the answer.\n\n".repeat(60))));
    let mut panel = Panel::new(Vec2::new(700.0, 500.0), false, feed);
    panel.rest();
    let (folded, long) = (panel.key(3), panel.key(40));
    panel.find("walrus");
    let shown = panel.rest();
    assert!(shown.top(&folded).is_some_and(|top| (0.0..500.0).contains(&top)), "the step in the closed run");
    let step = |panel: &mut Panel, forward| {
        crate::find::step(panel.app().state.keys.find.as_mut().expect("the find bar"), forward);
        panel.rest()
    };
    let shown = step(&mut panel, true);
    assert!(shown.top(&long).is_some() && panel.talk.borrow().rows().is_toggled(&long), "the long message is whole");
    let shown = step(&mut panel, false);
    assert!(shown.top(&folded).is_some_and(|top| (0.0..500.0).contains(&top)), "and back");
}

/// A row chosen in the outline comes to the top of the view, a little of what is before it over it,
/// with the keyboard on it.
#[test]
fn a_row_chosen_in_the_outline_comes_to_the_top_with_the_keyboard() {
    let mut panel = Panel::new(Vec2::new(700.0, 500.0), true, mixed_feed(8));
    panel.rest();
    let root = panel.root();
    // A message, and work whose line is what shows.
    for (at, is_run) in [(2 * 14 + 1, false), (4 * 14 + 2, true)] {
        let id = panel.app().state.feed.id(at).expect("an item");
        panel.app().outline.goto = Some((root.clone(), id.clone()));
        let shown = panel.rest();
        let (key, place) = if is_run {
            let key = panel.talk.borrow().rows().row_of(at).expect("the run's line");
            let RowKey::Run(first) = &key else { panic!("{key:?} is no run") };
            let place = egui::Id::unique(("feed-work", &root, first));
            (key, place)
        } else {
            (RowKey::Item(id.clone()), project::item_anchor(&root, &id))
        };
        let top = shown.top(&key).expect("in view");
        assert!(top > 0.0 && top < 60.0, "{key:?} at {top}");
        assert_eq!(panel.h.ctx.memory(|m| m.focused()), Some(place), "{key:?}");
        assert!(!panel.at_end());
    }
}

/// Each project's conversation is where it was left, with what was opened in it, when another was
/// open in between.
#[test]
fn a_conversation_is_where_it_was_left_when_its_project_comes_back() {
    let mut panel = Panel::new(Vec2::new(700.0, 500.0), true, mixed_feed(8));
    panel.rest();
    panel.find("Step 3:");
    panel.rest();
    panel.app().state.keys.find = None;
    let there = panel.rest();
    assert!(!panel.at_end());
    let (_folder, other) = project("Other");
    let first = (panel.app().workspace.replace(other), std::mem::replace(&mut panel.app().state.feed, mixed_feed(5)));
    panel.rest();
    assert!(panel.at_end(), "another project's opens at its end");
    (panel.app().workspace, panel.app().state.feed) = first;
    let back = panel.rest();
    assert!(back.rows == there.rows, "{:?}", moved(&there, &back, 500.0));
}

/// A row that was written again and still shows what it showed, as a font is being read: a message's
/// actions stay beside that bubble, and no choice of the new content is there to be pressed.
#[test]
fn the_controls_of_a_row_go_by_what_it_shows() {
    let feed = vec![you("Hi"), said("Done."), asked(request("new", RequestKind::Question, "Which?"), None)].into();
    let mut panel = Panel::new(Vec2::new(760.0, 500.0), false, feed);
    panel.rest();
    let copy = |panel: &Panel| panel.h.get_all_by_label("Copy the message").next().expect("the button").rect();
    let before = copy(&panel);
    let (message, question) = (panel.key(0), panel.key(2));

    // The app's own fonts are there at once, so the rows are told to wait.
    panel.talk.borrow_mut().waits = Some(message);
    panel.step();
    *panel.app().state.feed.iter_mut().next().expect("the message") = you("Hi, and please sort the notes by their tags");
    panel.rest();
    assert_eq!(copy(&panel), before);
    panel.talk.borrow_mut().waits = Some(question);
    panel.rest();
    assert!(copy(&panel).right() < before.right() - 20.0, "beside the new bubble, which is wider");
    assert!(panel.h.query_by_label("This device").is_none());
    panel.talk.borrow_mut().waits = None;
    panel.step();
    assert!(panel.h.query_by_label("This device").is_some(), "from the first frame that shows the new content");
}

/// At its end, the conversation stays there as its room changes; a short one stays at the top.
#[test]
fn a_change_of_size_keeps_the_end_and_a_short_conversation_in_place() {
    let mut panel = Panel::new(Vec2::new(760.0, 300.0), false, mixed_feed(6));
    panel.rest();
    for width in [700.0, 500.0, 420.0, 640.0, 760.0] {
        panel.size.set(Vec2::new(width, 300.0));
        let now = panel.step();
        let end = now.rows.last().map_or(0.0, |row| row.1 + f64::from(row.2));
        assert!(panel.at_end() && (end - 300.0).abs() < 1.0, "{width} wide: the end is at {end}");
        // What is drawn beside the rows goes by this.
        assert!(panel.talk.borrow().shown().iter().all(|row| row.rect.width() == width), "the rows take the whole width");
    }
    let mut short = Panel::new(Vec2::new(760.0, 600.0), false, vec![you("Make it blue"), said("Done.")].into());
    let top = short.rest().rows.first().map(|row| row.1);
    for width in [500.0, 760.0] {
        short.size.set(Vec2::new(width, 600.0));
        assert_eq!(short.step().rows.first().map(|row| row.1), top);
    }
}

/// The checkboxes come and go beside the rows, which stay where they are or follow the end.
#[test]
fn the_rows_keep_their_place_as_the_checkboxes_come_and_go() {
    for follows in [true, false] {
        let mut panel = Panel::new(Vec2::new(700.0, 500.0), false, mixed_feed(8));
        panel.rest();
        if !follows {
            panel.wheel(1200.0);
        }
        let before = panel.rest();
        let ctx = panel.h.ctx.clone();
        for on in [true, false] {
            crate::selecting::toggle(panel.app(), &ctx);
            assert_eq!(panel.app().selecting.is_some(), on);
            for _ in 0..30 {
                let now = panel.step();
                if follows {
                    assert!(panel.at_end());
                } else {
                    assert_eq!(moved(&before, &now, 500.0), [], "selecting {on}");
                }
            }
        }
        assert!(panel.rest().rows == before.rows);
    }
}

/// Opening something at the followed end opens it downwards; what comes after doesn't take the
/// person away from it. Folding goes on following.
#[test]
fn opening_at_the_end_shows_what_opened_and_folding_goes_on_following() {
    let mut feed = mixed_feed(5);
    feed.push(said("Done for now."));
    feed.extend([step("One"), tools(&["bash", "write"], true), step("Two"), tools(&["bash"], true), step("Three"), step("Four"), step("Five")]);
    let mut panel = Panel::new(Vec2::new(700.0, 400.0), true, feed);
    let before = panel.rest();
    let line = before.rows.last().cloned().expect("the last row");
    assert!(matches!(line.0, RowKey::Run(_)), "{line:?}");
    let press = |panel: &mut Panel| {
        let rect = panel.talk.borrow().shown().iter().find(|row| row.key == line.0).map(|row| row.rect).expect("the line");
        panel.press_at(egui::pos2(rect.left() + 40.0, rect.bottom() - chat::MESSAGE_GAP - BETWEEN - 8.0));
        panel.rest()
    };
    let open = press(&mut panel);
    assert!(open.top(&line.0) == Some(line.1) && !panel.at_end(), "its line is where it was: {:?}", open.top(&line.0));
    press(&mut panel);
    assert!(panel.at_end());
}

/// A press that opens nothing, as on the buttons of a message, leaves a list that follows an answer at
/// its end.
#[test]
fn a_press_that_opens_nothing_goes_on_following_an_answer() {
    let mut panel = Panel::new(Vec2::new(700.0, 600.0), false, mixed_feed(3));
    panel.app().state.feed.extend([you("Go on"), said("A line of the answer.")]);
    panel.says("The next one is being written. ");
    panel.rest();
    for what in ["Copy the message", "Star", "a word"] {
        let before = panel.step();
        // The message over the one that is written: what is pressed on isn't the last row.
        let at = match what {
            "a word" => panel.h.get_by_label_contains("A line of the answer.").rect().center(),
            _ => panel.h.get_all_by_label(what).filter(|node| node.rect().bottom() < 600.0).last().expect("the button").rect().center(),
        };
        panel.press_at(at);
        for _ in 0..6 {
            panel.says("And on it goes, about the library and its strings. ");
            panel.step();
        }
        let now = panel.rest();
        assert!(panel.at_end() && panel.talk.borrow_mut().position().follows(), "{what}");
        assert!(shift(&before, &now).is_some_and(|by| by < -1.0) || now.top(&before.rows[0].0).is_none(), "{what}: the answer went on");
    }
}

/// What the person opens while an answer comes in stays where it is, and the end goes on without
/// them, also where it is opened by the button of the newest message itself.
#[test]
fn what_is_opened_while_an_answer_comes_in_stays_in_its_place() {
    let long = "A line of the answer, about the library.\n\n".repeat(60);
    for is_last in [false, true] {
        let mut feed = mixed_feed(3);
        let at = feed.len() + 1;
        feed.push(you("Go on"));
        if is_last {
            feed.push(said(&long));
        } else {
            feed.extend([step("One"), tools(&["bash"], true), step("Two"), step("Three")]);
        }
        let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, feed);
        if !is_last {
            panel.says("The answer starts. ");
        }
        panel.rest();
        assert!(panel.talk.borrow_mut().position().follows());
        let id = panel.app().state.feed.id(at).expect("an item");
        let key = if is_last { RowKey::Item(id) } else { RowKey::Run(id) };
        let before = panel.step();
        if is_last {
            panel.click("Show more");
        } else {
            panel.press_run(&key);
        }
        for _ in 0..20 {
            panel.says("And on it goes, about the library and its strings. ");
            assert_eq!(panel.step().top(&key), before.top(&key), "the newest message: {is_last}");
        }
        assert!(panel.talk.borrow().rows().is_toggled(&key));
        assert!(before.top(&key).is_some() && !panel.talk.borrow_mut().position().follows(), "the newest message: {is_last}");
    }
}

/// Once the person opened something the end is followed again when they scroll to it, also where it is
/// in view and nothing moves by that.
#[test]
fn a_scroll_to_the_end_follows_it_again() {
    for by in ["the wheel", "Page Down", "End", "the conversation's End", "a screen reader"] {
        let mut panel = Panel::new(Vec2::new(700.0, 600.0), false, mixed_feed(3));
        panel.rest();
        if by == "Page Down" || by == "End" {
            panel.h.get_by_role_and_label(egui::accesskit::Role::List, "Messages").focus();
            panel.rest();
        }
        let last = panel.step().rows.last().cloned().expect("a row").0;
        panel.talk.borrow_mut().position().opens(&last);
        let before = panel.rest();
        assert!(panel.at_end() && !panel.talk.borrow_mut().position().follows(), "{by}");
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        match by {
            "the wheel" => panel.wheel(-60.0),
            "Page Down" => panel.h.event(key(egui::Key::PageDown)),
            "End" => panel.h.event(key(egui::Key::End)),
            "the conversation's End" => {
                let ctx = panel.h.ctx.clone();
                panel.talk.borrow_mut().scroll(&ctx, Scroll::End);
            }
            _ => panel.h.get_by_role_and_label(egui::accesskit::Role::List, "Messages").scroll_down(),
        }
        let now = panel.rest();
        let follows = panel.talk.borrow_mut().position().follows();
        // The list may keep one more row, out of view: the one its keys are at.
        assert!(shift(&before, &now) == Some(0.0) && panel.at_end() && follows, "{by}: follows {follows}, {:?}", now.rows);
        panel.app().state.feed.push(said("And more."));
        panel.rest();
        assert!(panel.at_end(), "{by}");
    }
}

/// A long message whose start is over the view opens and folds from its button: what the person was
/// reading stays.
#[test]
fn a_long_message_opens_and_folds_from_where_it_is_read() {
    let mut feed = mixed_feed(4);
    feed.push(said(&"A line of the answer, about the library.\n\n".repeat(60)));
    feed.extend(mixed_feed(1));
    let at = 4 * 14;
    let mut panel = Panel::new(Vec2::new(700.0, 400.0), false, feed);
    panel.rest();
    let long = panel.key(at);
    panel.talk.borrow_mut().position().show_chosen(long.clone());
    panel.rest();
    panel.wheel(-260.0);
    let before = panel.rest();
    assert!(before.top(&long).is_some_and(|top| top < -100.0), "{:?}", before.top(&long));
    panel.click("Show more");
    let open = panel.rest();
    assert_eq!(open.top(&long), before.top(&long), "whole, its words are where they were");

    // Folded from its end, with its start far over the view, it shows from its start, and with it the
    // button that was pressed.
    let next = panel.key(at + 2);
    panel.talk.borrow_mut().position().show_chosen(next.clone());
    panel.rest();
    panel.wheel(120.0);
    let before = panel.rest();
    assert!(before.top(&long).is_some_and(|top| top < 0.0) && before.top(&next).is_some_and(|top| top > 100.0), "{:?}", before.rows);
    panel.click("Show less");
    let folded = panel.rest();
    assert!(!panel.talk.borrow().rows().is_toggled(&long));
    assert_eq!(folded.top(&long), Some(0.0));
    let more = panel.h.get_all_by_label("Show more").next().expect("the button").rect();
    assert!(more.top() > 0.0 && more.bottom() < 400.0 && folded.top(&next).is_some(), "{more:?}, {:?}", folded.rows);
}

/// A step whose text takes the list longer than a frame to measure.
fn heavy() -> FeedItem {
    step(&"reading the files of the project ".repeat(8 * 1024))
}

/// A run of work with a [`heavy`] step, under what fills the rest of the view. With the key of the
/// run's line, and of the message after the run.
fn with_heavy_run() -> (Panel, RowKey, RowKey) {
    with_run(vec![step("One"), heavy()])
}

/// [`with_heavy_run`], with a run of `work`.
fn with_run(work: Vec<FeedItem>) -> (Panel, RowKey, RowKey) {
    let mut feed = mixed_feed(3);
    let (at, steps) = (feed.len(), work.len());
    feed.extend([you("Go on")]);
    feed.extend(work);
    feed.extend([said(&"A line of the answer, about the library.\n\n".repeat(8))]);
    feed.extend(mixed_feed(3));
    let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, feed);
    panel.rest();
    let first = panel.app().state.feed.id(at + 1).expect("an item");
    let (run, after) = (RowKey::Run(first), panel.key(at + 1 + steps));
    panel.talk.borrow_mut().position().show_chosen(run.clone());
    panel.rest();
    panel.wheel(60.0);
    panel.rest();
    (panel, run, after)
}

impl Panel {
    fn waits(&self) -> bool {
        self.talk.borrow_mut().position().list().is_waiting()
    }

    /// Steps until no row in view waits for its height.
    fn measured(&mut self) -> Frame {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.waits() && std::time::Instant::now() < until {
            self.h.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!self.waits(), "the rows were never measured");
        self.rest()
    }

    /// Opens or folds the run of work whose line is `run`.
    fn press_run(&mut self, run: &RowKey) {
        let rect = self.talk.borrow().shown().iter().find(|row| row.key == *run).map(|row| row.rect).expect("the line");
        self.press_at(egui::pos2(rect.left() + 40.0, rect.bottom() - chat::MESSAGE_GAP - BETWEEN - 8.0));
    }
}

/// So many steps of work, of one line to some.
fn steps(many: usize) -> Vec<FeedItem> {
    (0..many).map(|n| step(&format!("Step {n}: {}", "reading the files of the project ".repeat(1 + n % 9)))).collect()
}

/// A run opens and folds under its line, which is there and where it was pressed on every frame,
/// however many steps it has and also where one of them takes a while to measure: with an answer
/// under it, and at the end that is followed.
#[test]
fn the_line_of_a_run_stays_where_it_was_pressed_on_every_frame() {
    let mut long = steps(15);
    long.insert(7, heavy());
    let works = [5, 15, 30, 100, 150, 600].map(steps).into_iter().chain([vec![step("One"), heavy()], long]);
    let mut wrong = Vec::new();
    for (work, at_end) in works.flat_map(|work| [(work.clone(), false), (work, true)]) {
        let what = format!("{} steps{}{}", work.len(), if at_end { " at the end" } else { "" }, if work.contains(&heavy()) { ", a long one" } else { "" });
        let (mut panel, run) = if at_end {
            let mut feed = mixed_feed(3);
            let at = feed.len() + 1;
            feed.push(you("Go on"));
            feed.extend(work);
            let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, feed);
            panel.rest();
            let run = RowKey::Run(panel.app().state.feed.id(at).expect("an item"));
            (panel, run)
        } else {
            let (panel, run, _) = with_run(work);
            (panel, run)
        };
        let before = panel.step();
        let line = before.rows.iter().find(|row| row.0 == run).cloned().expect("its line is in view");
        assert!(line.1 > 0.0 && panel.at_end() == at_end, "{what}: {:?}", before.rows);
        for opens in [true, false] {
            panel.press_run(&run);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let (mut frame, mut rested) = (0, 0);
            while rested < 10 {
                let now = panel.step();
                // Where the end is followed the line of a folded run is the last there is, as it was.
                if now.top(&run).is_none_or(|top| (top - line.1).abs() > 0.5) {
                    wrong.push(format!("{what}, {}, frame {frame}: from {} to {:?}", if opens { "opens" } else { "folds" }, line.1, now.top(&run)));
                }
                frame += 1;
                if panel.waits() {
                    assert!(std::time::Instant::now() < until, "{what}: the rows were never measured");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                } else {
                    rested += 1;
                }
            }
            assert_eq!(panel.talk.borrow().rows().is_toggled(&run), opens, "{what}");
        }
    }
    assert!(wrong.is_empty(), "{} frames:\n{}", wrong.len(), wrong.join("\n"));
}

/// The ways a person scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Wheel,
    Touch,
    Thumb,
    /// A key that the control with the keyboard leaves to the list.
    PageKey,
    /// A key of the conversation as a whole.
    Step,
    /// A page, from a screen reader.
    ReaderPage,
    /// A row that a screen reader brings into view.
    ReaderRow,
}

impl Panel {
    /// Two fingers that go `down` from `at`. The first one takes the pointer along, as the window
    /// has it.
    fn two_fingers(&mut self, at: egui::Pos2, down: f32) {
        use egui::TouchPhase::{End, Move, Start};
        for (phase, y) in [(Start, 0.0), (Move, down / 2.0), (Move, down), (End, down)] {
            let pos = at + Vec2::new(0.0, y);
            self.h.event(egui::Event::PointerMoved(pos));
            if phase != Move {
                let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
                self.h.event(egui::Event::PointerButton { pos, button, pressed: phase == Start, modifiers });
            }
            for finger in 0..2_u8 {
                self.h.event(egui::Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(finger.into()),
                    phase,
                    pos: at + Vec2::new(60.0 * f32::from(finger), y),
                    force: None,
                });
            }
            if phase == End {
                self.h.event(egui::Event::PointerGone);
            }
            if phase != Start {
                self.h.step();
            }
        }
    }

    /// Scrolls up in one frame or a few.
    fn scrolls(&mut self, by: By) {
        let size = self.size.get();
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        match by {
            By::Wheel => self.wheel(90.0),
            By::Touch => self.two_fingers((size / 2.0).to_pos2(), 90.0),
            By::Thumb => {
                let list = self.talk.borrow_mut().position().list().list().offset();
                let total = self.talk.borrow_mut().position().list().list().total();
                let from = egui::pos2(size.x - theme::SCROLL_ROOM / 4.0, (f64::from(size.y) * (list + f64::from(size.y) / 2.0) / total) as f32);
                let to = from - Vec2::new(0.0, 60.0);
                self.h.event(egui::Event::PointerMoved(from));
                self.h.step();
                for event in [button(from, true), egui::Event::PointerMoved(to), button(to, false)] {
                    self.h.event(event);
                    self.h.step();
                }
            }
            By::PageKey => {
                for pressed in [true, false] {
                    self.h.event(egui::Event::Key { key: egui::Key::PageUp, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
                }
            }
            By::Step => {
                let ctx = self.h.ctx.clone();
                self.talk.borrow_mut().scroll(&ctx, Scroll::Steps(-2.0));
            }
            By::ReaderPage => {
                self.h.get_by_role_and_label(egui::accesskit::Role::List, "Messages").scroll_up();
            }
            By::ReaderRow => {
                // One that is over the view.
                let row = self.talk.borrow().shown().iter().rfind(|row| row.rect.top() < 0.0).map(|row| row.id).expect("a row over the view");
                self.h.event(egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::ScrollIntoView,
                    target_tree: egui::accesskit::TreeId::ROOT,
                    target_node: row.accesskit_id(),
                    data: None,
                }));
            }
        }
        self.h.step();
    }
}

/// Who scrolls right after opening a row goes as far as in a conversation in which nothing opens: the
/// row isn't put back in its place once what opened is measured.
#[test]
fn scrolling_lets_go_of_a_row_that_was_opened() {
    let mut wrong = Vec::new();
    for by in [By::Wheel, By::Touch, By::Thumb, By::PageKey, By::Step, By::ReaderPage, By::ReaderRow] {
        for work in [vec![step("One"), heavy()], steps(30)] {
            let went = |opens: bool| {
                let (mut panel, run, _) = with_run(work.clone());
                if by == By::PageKey {
                    // The line itself, a control in a row.
                    let RowKey::Run(first) = &run else { panic!("{run:?} is no run") };
                    let line = egui::Id::unique(("feed-work", &panel.root(), first));
                    panel.h.ctx.memory_mut(|memory| memory.request_focus(line));
                    panel.rest();
                }
                let before = panel.step();
                if opens {
                    panel.press_run(&run);
                    assert!(panel.talk.borrow().rows().is_toggled(&run), "{by:?}");
                }
                panel.step();
                let keyboard = panel.h.ctx.memory(|memory| memory.focused());
                panel.scrolls(by);
                // The line of the run may have gone out of view: the thumb goes far in a short list.
                let there = panel.measured();
                if by == By::PageKey {
                    let now = panel.h.ctx.memory(|memory| memory.focused());
                    let is_in_view = there.top(&run).is_some_and(|top| top < 600.0);
                    let expected = if is_in_view { keyboard } else { Some(crate::keys::feed_id()) };
                    assert_eq!(now, expected, "the line, in view: {is_in_view}");
                }
                there.top(&run).zip(before.top(&run)).map(|(now, then)| now - then)
            };
            let (alone, opened) = (went(false), went(true));
            // The thumb goes as far along its bar, which is further in a longer conversation.
            let is_kept = if by == By::Thumb { opened != Some(0.0) } else { opened == alone };
            if alone == Some(0.0) || (alone.is_none() && by != By::Thumb) || !is_kept {
                wrong.push(format!("{by:?}, {} steps: {opened:?}, and {alone:?} where nothing opens", work.len()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What the person does elsewhere while what they opened is measured is no scroll of the
/// conversation: the row still goes back to its place.
#[test]
fn what_goes_on_outside_the_conversation_does_not_let_go_of_a_row() {
    let wide = 700.0;
    let (below, popup) =
        (Rect::from_min_size(egui::pos2(200.0, 520.0), Vec2::new(200.0, 40.0)), Rect::from_min_max(egui::pos2(600.0, 200.0), egui::pos2(wide, 300.0)));
    let mut wrong = Vec::new();
    for what in ["a wheel below", "two fingers below", "a page key below", "a press on a popup over the scroll bar"] {
        let (mut panel, run, _) = with_heavy_run();
        panel.size.set(Vec2::new(wide, 480.0));
        let over = if what.contains("popup") { popup } else { below };
        panel.beside.set(Some(over));
        let before = panel.rest();
        panel.press_run(&run);
        panel.step();
        assert!(panel.waits() && before.top(&run).is_some(), "{what}: its rows are still measured");
        match what {
            "a wheel below" => panel.wheel_at(below.center(), 90.0),
            "two fingers below" => panel.two_fingers(below.left_top(), 30.0),
            "a page key below" => {
                panel.h.ctx.memory_mut(|memory| memory.request_focus(beside_id()));
                panel.step();
                for pressed in [true, false] {
                    let key = egui::Key::PageUp;
                    panel.h.event(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
                }
            }
            _ => panel.press_at(egui::pos2(wide - theme::SCROLL_ROOM / 2.0, popup.center().y)),
        }
        panel.step();
        assert!(panel.waits(), "{what}: its rows are still measured");
        if panel.measured().top(&run) != before.top(&run) {
            wrong.push(what);
        }
    }
    assert!(wrong.is_empty(), "the row was let go of after {wrong:?}");
}

/// The wheel over a box in a row that scrolls itself scrolls that alone, until the box is at its end:
/// a row the person opened stays in its place.
#[test]
fn the_wheel_over_a_box_that_scrolls_itself_does_not_let_go_of_a_row() {
    use craft_anything_ai::AgentEvent;
    use craft_anything_ai::rebuild::RunEvent;
    let mut feed = mixed_feed(3);
    feed.extend([you("Go on"), step("One"), step("Two"), said("Done.")]);
    let mut panel = Panel::new(Vec2::new(700.0, 1000.0), true, feed);
    let (root, runs) = (panel.root(), StandIns::new());
    panel.app().workspace.as_mut().expect("a project").manifest.status = Status::Stopped;
    panel.app().runs = RunSet::new(1).with_starter(runs.starter());
    with_builder(panel.app());
    panel.rest();
    panel.click("Continue");
    for n in 0..200 {
        runs.send(&root, RunEvent::Agent(AgentEvent::Output { text: format!("line {n}") }));
    }
    panel.rest();
    panel.click("More detail");
    panel.rest();
    panel.talk.borrow_mut().position().jump_to_latest();
    let shown = panel.rest();
    assert!(panel.at_end(), "{:?}", shown.rows);
    let inside = panel.h.get_by_label_contains("line 199").rect().center();
    panel.wheel_at(inside, 90.0);
    let now = panel.rest();
    assert!(panel.h.query_by_label_contains("line 199").is_none(), "the box went up");
    assert!(now.rows == shown.rows && panel.at_end(), "and nothing else: {:?}", now.rows.last());

    // So a row that is opened over it stays in its place.
    let run = now.rows.iter().rev().map(|row| row.0.clone()).find(|key| matches!(key, RowKey::Run(_)));
    let run = run.unwrap_or_else(|| panic!("a run of work: {:?}", now.rows));
    assert!(now.top(&run).is_some_and(|top| top > 0.0), "{:?}", now.rows);
    panel.press_run(&run);
    panel.step();
    // It pushed the box down.
    let inside = panel.talk.borrow().shown().iter().find(|row| row.key == RowKey::Details).map(|row| row.visible_rect);
    panel.wheel_at(inside.filter(|rect| rect.height() > 100.0).expect("the box is in view").center(), 90.0);
    assert_eq!(panel.measured().top(&run), now.top(&run));

    // At its end the next turn is the conversation's.
    panel.wheel_at(inside.expect("the box").center(), 90_000.0);
    let before = panel.rest();
    assert!(panel.h.query_by_label_contains("line 0").is_some(), "the box is at its start");
    let inside = panel.talk.borrow().shown().iter().find(|row| row.key == RowKey::Details).map(|row| row.visible_rect);
    panel.wheel_at(inside.expect("the box is in view").center(), 90.0);
    assert_eq!(shift(&before, &panel.rest()), Some(90.0));
    panel.app().runs.stop_all();
}

/// Who scrolls after choosing a row in the outline is not taken back to it, nor is the keyboard,
/// once it is measured.
#[test]
fn scrolling_lets_go_of_a_row_that_was_chosen() {
    let mut wrong = Vec::new();
    for by in [None, Some(By::Wheel), Some(By::Touch), Some(By::Thumb), Some(By::PageKey), Some(By::Step), Some(By::ReaderPage)] {
        let mut feed = mixed_feed(3);
        let at = feed.len();
        // A person's message is never cut.
        feed.extend([you(&"reading the files of the project ".repeat(8 * 1024))]);
        feed.extend(mixed_feed(3));
        let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, feed);
        panel.rest();
        let (root, id) = (panel.root(), panel.app().state.feed.id(at).expect("an item"));
        if by == Some(By::PageKey) {
            panel.h.get_by_role_and_label(egui::accesskit::Role::List, "Messages").focus();
            panel.rest();
        }
        panel.app().outline.goto = Some((root.clone(), id.clone()));
        // In another width, for which no row is measured ahead.
        panel.size.set(Vec2::new(640.0, 600.0));
        panel.step();
        assert!(panel.waits(), "{by:?}: the row is still measured");
        if let Some(by) = by {
            panel.scrolls(by);
        }
        let there = panel.measured();
        let is_at_top = there.top(&RowKey::Item(id.clone())).is_some_and(|top| top > 0.0 && top < 60.0);
        let has_keyboard = panel.h.ctx.memory(|memory| memory.focused()) == Some(project::item_anchor(&root, &id));
        if (is_at_top, has_keyboard) != (by.is_none(), by.is_none()) {
            wrong.push(format!("{by:?}: at the top {is_at_top}, has the keyboard {has_keyboard}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A line of code wider than the conversation is not broken: from its message the right arrow goes to
/// the code and shows the rest of it, the down arrow leaves it, and a screen reader has all of its words
/// and is told that it scrolls.
#[test]
fn wide_code_is_read_and_scrolled_with_the_keyboard() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT as _;
    let code = format!("let sorted = {};\nsave(sorted);", "notes.by_date().newest_first()".repeat(8));
    let mut panel =
        Panel::new(Vec2::new(600.0, 500.0), false, [you("Show me"), said(&format!("It is this:\n\n```\n{code}\n```\n\nThat's all."))].into_iter().collect());
    panel.rest();
    let left = |panel: &Panel| {
        let of = |shape: &egui::epaint::ClippedShape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().contains("let sorted") => Some(text.visual_bounding_rect().left()),
            _ => None,
        };
        panel.h.output().shapes.iter().find_map(of).expect("the code is painted")
    };
    panel.h.get_by_role_and_label(Role::List, "Messages").focus();
    panel.rest();
    // What has the keyboard, where that is the code: what a screen reader says more of it than its name.
    let in_code = |panel: &Panel| {
        let all = panel.h.query_all_by_role(Role::Group).map(|node| node.accesskit_node());
        all.filter(|node| node.is_focused()).find_map(|node| node.description())
    };
    for key in [egui::Key::ArrowDown, egui::Key::ArrowDown, egui::Key::ArrowRight] {
        assert_eq!(in_code(&panel), None);
        panel.h.key_press(key);
        panel.rest();
    }
    assert!(in_code(&panel).is_some_and(|says| !says.is_empty()), "the code has the keyboard and says that it scrolls");
    let whole = |node: egui_kittest::Node<'_>| node.accesskit_node().label().is_some_and(|label| label.split_whitespace().eq(code.split_whitespace()));
    assert!(panel.h.query_all_by_role(Role::Paragraph).any(whole), "all of its words are there");

    let (start, rows) = (left(&panel), panel.step());
    panel.h.key_press(egui::Key::ArrowRight);
    let moved = panel.rest();
    assert!(left(&panel) < start, "the right arrow shows more of the line");
    assert!(in_code(&panel).is_some() && shift(&rows, &moved) == Some(0.0), "the keyboard and the conversation stay where they are");
    panel.h.key_press(egui::Key::ArrowLeft);
    panel.rest();
    assert!((left(&panel) - start).abs() < 1.0, "the left arrow goes back");
    panel.h.key_press(egui::Key::ArrowDown);
    panel.rest();
    assert_eq!(in_code(&panel), None, "the keyboard can leave it");
}

/// Where drawing the conversation panics, the person is told so in its place, and it is there again
/// once it can be drawn. In a test the panic goes on.
#[test]
fn a_conversation_that_cannot_be_drawn_says_so() {
    let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, mixed_feed(2));
    let before = panel.rest();
    let says_so = |panel: &Panel| panel.h.query_by_label_contains("hit a bug and was skipped").is_some();
    assert!(!says_so(&panel));
    panel.talk.borrow_mut().breaks = true;
    let was = crate::let_guarded_panics_through(false);
    panel.step();
    assert!(says_so(&panel));
    panel.talk.borrow_mut().breaks = false;
    assert!(panel.rest().rows == before.rows && !says_so(&panel), "it is there again");
    crate::let_guarded_panics_through(was);
    panel.talk.borrow_mut().breaks = true;
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| panel.step())).is_err(), "a test sees the panic");
}

/// A row that is chosen in the outline while one that was opened is still measured comes: the opened
/// one is not put back to its place instead.
#[test]
fn a_choice_in_the_outline_lets_go_of_a_row_that_was_opened() {
    let (mut panel, run, _) = with_heavy_run();
    panel.press_run(&run);
    panel.step();
    assert!(panel.waits(), "its rows are still measured");
    // The second turn's request.
    let (root, id) = (panel.root(), panel.app().state.feed.id(14 + 1).expect("an item"));
    panel.app().outline.goto = Some((root, id.clone()));
    let there = panel.measured();
    assert!(there.top(&RowKey::Item(id)).is_some_and(|top| top > 0.0 && top < 60.0), "{:?}", there.rows);
}

/// A frame at rest looks at no item of the conversation but the rows it draws, and asks for the
/// pictures of the checks in view only; one more item costs as much in a long conversation as in a
/// short one.
#[test]
fn a_frame_costs_the_same_in_a_long_conversation() {
    let cost = |turns: usize| {
        let mut feed = mixed_feed(turns);
        // Two checks that are in view at the end, whatever comes before.
        feed.extend([you("Check it again"), check_with_pages(), check_with_pages(), said("Both are fine.")]);
        let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, feed);
        panel.rest();
        let all = [&counts::VISITED, &counts::READ, &counts::PICTURES];
        let of = |panel: &mut Panel, run: &dyn Fn(&mut Panel)| {
            let before = all.map(|count| count.with(Cell::get));
            run(panel);
            let after = all.map(|count| count.with(Cell::get));
            [0, 1, 2].map(|nth| after[nth] - before[nth])
        };
        let rest = of(&mut panel, &|panel| drop(panel.step()));
        let came = of(&mut panel, &|panel| {
            panel.says("One more.");
            panel.step();
        });
        (rest, came)
    };
    let (rest, came) = cost(3);
    assert!(rest[..2] == [0, 0] && rest[2] > 0, "{rest:?}");
    assert!(came[0] > 0 && came[1] > 0, "{came:?}");
    assert_eq!(cost(100), (rest, came));
}

/// A picture of a check that comes, goes or is read again has no row made again, in a long
/// conversation or a short one; a word that comes has as many made in both.
#[test]
fn a_picture_that_changes_makes_no_row_again() {
    let cost = |turns: usize| {
        let mut feed = mixed_feed(turns);
        feed.extend([you("Check it again"), check_with_pages(), said("It's fine.")]);
        let mut panel = Panel::new(Vec2::new(700.0, 600.0), true, feed);
        panel.rest();
        let of_last = std::path::Path::new("checks").join("round-1").join("screenshot-1440.png");
        let path = panel.app().thumbs.keys().find(|path| path.ends_with(&of_last)).cloned().expect("it was asked for");
        let image = egui::ColorImage::filled([8, 5], egui::Color32::WHITE);
        let picture = panel.h.ctx.load_texture("a picture", image, egui::TextureOptions::LINEAR);
        let states = [project::Thumb::Ready(picture), project::Thumb::Loading, project::Thumb::Missing];
        let pictures = states.map(|state| {
            panel.app().thumbs.insert(path.clone(), state);
            counts::of(&counts::MADE, || (0..3).for_each(|_| drop(panel.step())))
        });
        panel.says("One more.");
        (pictures, counts::of(&counts::MADE, || drop(panel.step())))
    };
    let (pictures, word) = cost(3);
    assert!(pictures == [0; 3] && word > 0, "{pictures:?}, {word}");
    assert_eq!(cost(100), (pictures, word));
}

/// Saves the two pictures of a check's page, each `size` wide and high, or none.
pub(super) fn save_pictures(ws: &Workspace, check: &CheckResult, page: &str, sizes: [Option<[u32; 2]>; 2]) {
    use craft_anything_engine::tools::web_common::{Image, encode_png};
    let round = ws.checks_dir().join(format!("round-{}", check.round));
    for (folder, size) in [ws.capture_dir(), round].into_iter().zip(sizes) {
        let Some([width, height]) = size else { continue };
        let png = encode_png(&Image { width, height, rgba: [90, 120, 200, 255].repeat((width * height) as usize) }).expect("a picture");
        std::fs::create_dir_all(folder.join(page)).expect("a folder");
        std::fs::write(folder.join(page).join("screenshot-1440.png"), png).expect("saved");
    }
}

/// Whether a worker still reads pictures of checks.
pub(super) fn reads_pictures(app: &CraftApp) -> bool {
    app.jobs.running().any(|job| job.title == "Load a screenshot")
}

/// A conversation full of checks whose pictures have every shape, and some of them are gone, with
/// its project.
fn picture_book() -> (tempfile::TempDir, Workspace, Feed) {
    let (folder, ws) = project("Pictures");
    let shapes = [Some([144, 90]), Some([60, 600]), None, Some([300, 40]), Some([80, 80])];
    let mut feed = Feed::new();
    for turn in 0..30_usize {
        // Each has an original of its own.
        let dir = format!("page-{turn}");
        let pages = vec![PageLikeness { name: dir.clone(), dir: dir.clone(), similarity: 80.0 }];
        let check = CheckResult { round: turn as u32, pages, ..check(Some(80.0)) };
        save_pictures(&ws, &check, &dir, [shapes[turn % 5], shapes[(turn / 2) % 5]]);
        feed.extend([you(&format!("Request {turn}")), FeedItem::Check(check), said(&format!("Turn {turn} is done."))]);
    }
    (folder, ws, feed)
}

/// What comes into view stays as it is while its checks' pictures are read, whatever their shape
/// and where they are gone: after the conversation opens, and after each way to go far in it.
#[test]
fn no_row_moves_or_resizes_when_its_pictures_come() {
    type Way = (&'static str, fn(&mut Panel));
    let size = Vec2::new(700.0, 600.0);
    let ways: [Way; 5] = [
        ("it opens", |_| {}),
        ("to the start", |panel| {
            let ctx = panel.h.ctx.clone();
            panel.talk.borrow_mut().scroll(&ctx, Scroll::Start);
        }),
        ("three pages up", |panel| {
            let ctx = panel.h.ctx.clone();
            (0..3).for_each(|_| panel.talk.borrow_mut().scroll(&ctx, Scroll::Pages(-1.0)));
        }),
        ("a choice in the outline", |panel| {
            let id = panel.app().state.feed.id(8 * 3 + 1).expect("an item");
            panel.app().outline.goto = Some((panel.root(), id));
        }),
        ("far with the wheel", |panel| panel.wheel(3000.0)),
    ];
    let mut wrong: Vec<String> = Vec::new();
    for (what, go) in ways {
        let mut panel = Panel::new(size, false, mixed_feed(1));
        let (_folder, ws, feed) = picture_book();
        (panel.app().workspace, panel.app().state.feed) = (Some(ws), feed);
        if what != "it opens" {
            panel.rest();
        }
        go(&mut panel);
        let mut before = panel.step();
        let wheel = what.contains("wheel");
        // The pictures come within these: a worker reads them.
        for n in 0..2000 {
            if n >= 60 && !reads_pictures(panel.app()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            let now = panel.step();
            let resized = now.rows.iter().filter(|row| before.rows.iter().any(|was| was.0 == row.0 && was.2 != row.2)).count();
            // The wheel goes on for some frames, up the conversation: all rows come down together.
            let moves = if wheel {
                let shared = before.rows.iter().any(|row| now.top(&row.0).is_some());
                shared && shift(&before, &now).is_none_or(|by| by < 0.0)
            } else {
                now.rows != before.rows || !moved(&before, &now, size.y).is_empty()
            };
            if resized > 0 || moves {
                wrong.push(format!("{what}, frame {n}: {resized} resized, {:?} to {:?}", before.rows, now.rows));
            }
            before = now;
        }
        assert!(!reads_pictures(panel.app()), "{what}: all were read");
        assert!(panel.h.query_all_by_label("Your version").next().is_some(), "{what}: a check is in view");
    }
    assert!(wrong.is_empty(), "{} frames:\n{}", wrong.len(), wrong.join("\n"));
}

// ---- what the controls do ------------------------------------------------------------------------

fn check_with_pages() -> FeedItem {
    let page = |name: &str, dir: &str| PageLikeness { name: name.into(), dir: dir.into(), similarity: 80.0 };
    FeedItem::Check(CheckResult { pages: vec![page("start page", ""), page("/about", "routes/about")], ..check(Some(80.0)) })
}

/// Each control in a row does what it does on the page.
#[test]
fn the_controls_in_the_rows_do_what_they_do_on_the_page() {
    let size = Vec2::new(900.0, 2400.0);
    let runs = StandIns::new();
    let failed = FeedItem::Error {
        message: "The builder stopped.".into(),
        remediation: Some("Run `claude auth login` in a terminal, then try again.".into()),
        log: Some("log.txt".into()),
    };
    let feed = vec![you("Make a notes app"), said(REPLY), check_with_pages(), asked(request("q", RequestKind::Question, ""), None), said("Well."), failed];
    let mut panel = Panel::new(size, false, feed.into());
    let root = panel.root();
    panel.rest();
    let copied = |panel: &Panel| {
        let copy = |command: &egui::OutputCommand| if let egui::OutputCommand::CopyText(text) = command { Some(text.clone()) } else { None };
        panel.h.output().platform_output.commands.iter().find_map(copy)
    };

    // A page of the check, whose pictures show from then on.
    let FeedItem::Check(both) = check_with_pages() else { return };
    let page = panel.h.get_all_by_label_contains("/about").last().expect("the page's line").rect().center();
    panel.press_at(page);
    assert_eq!(project::picked_page(&panel.h.ctx, &both), 1);
    // What the original met folds open.
    let extent = |panel: &mut Panel, at: usize| {
        let key = panel.key(at);
        panel.rest().rows.iter().find(|row| row.0 == key).map(|row| row.2)
    };
    let closed = extent(&mut panel, 2);
    let met = panel.h.get_all_by_label("Show the ones that are met").next().expect("its line").rect().center();
    panel.press_at(met);
    assert!(extent(&mut panel, 2) > closed, "the plan is higher, not only what is drawn");
    // The command that helps.
    panel.click("Copy the command");
    assert_eq!(copied(&panel).as_deref(), Some("claude auth login"));
    // A message's own actions, which show under the pointer.
    let reply = panel.key(1);
    let rect = panel.talk.borrow().shown().iter().find(|row| row.key == reply).map(|row| row.rect).expect("the reply");
    panel.h.event(egui::Event::PointerMoved(rect.center()));
    panel.rest();
    let star = panel.h.get_all_by_label("Star").map(|node| node.rect()).find(|star| rect.contains_rect(*star)).expect("the reply's star");
    panel.press_at(star.center());
    let RowKey::Item(id) = &reply else { return };
    let number = id.number().expect("kept");
    assert!(crate::stars::of(panel.app(), &root).contains(&number));
    // The question is answered by its button.
    panel.click("Sync");
    let sent = |panel: &mut Panel| {
        let root = panel.root();
        let app = panel.app();
        !project::answers_on_their_way(app, &root).is_empty() || app.state.feed.iter().any(|item| matches!(item, FeedItem::Ask { answer: Some(_), .. }))
    };
    assert!(sent(&mut panel) || !panel.app().state.toasts.is_empty(), "the answer went to the request");
    // A failure can be tried again: a run starts.
    let mut panel = Panel::new(size, false, failed_feed());
    let root = panel.root();
    panel.app().runs = RunSet::new(1).with_starter(runs.starter());
    with_builder(panel.app());
    // A message says the same words.
    let retry = panel.h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Try again").next().expect("the button").rect().center();
    panel.press_at(retry);
    assert_eq!(runs.started(), std::slice::from_ref(&root));
    panel.rest();
    panel.app().runs.stop_all();
}

/// A builder that can be started, for a [`StandIns`].
fn with_builder(app: &mut CraftApp) {
    use craft_anything_ai::{AiConfig, BackendConfig, BackendEntry, BackendKind};
    let config =
        BackendConfig { name: "Agent".into(), kind: BackendKind::AgentCli, model: "claude-code".into(), base_url: None, ssh_host: None, enabled: true };
    let mut all = AiConfig::default();
    all.upsert(BackendEntry { config: config.clone(), options: Default::default() });
    app.hub.save_config(&all).expect("saved");
    app.backends = vec![config];
    app.settings.build.parallel = 1;
}

fn note(id: u64, shown: &str) -> Note {
    Note { id, text: shown.into(), shown: shown.into(), pictures: Vec::new(), questions: Vec::new(), added: std::time::SystemTime::now() }
}

/// The rows that are no items: they come after the last item in the page's order, a question where
/// it was asked, and each does what it does on the page.
#[test]
fn the_rows_around_the_items_are_in_their_places_and_act() {
    let mut panel = Panel::new(Vec2::new(900.0, 1400.0), true, vec![you("Make a notes app"), said("On it."), you("Go on"), said("Done.")].into());
    let root = panel.root();
    let answer = just_ask::Answer { text: "In `app/src`.".into(), from_session: true, backend: "Claude".into(), cost_usd: None };
    let mut question =
        just_ask::Asked::from(craft_anything_engine::questions::AskedQuestion::new("Where is it?".into(), String::new(), true, "Claude".into(), None, 2));
    question.settle(Ok(answer));
    panel.app().asked.insert(root.clone(), vec![question]);
    panel.app().workspace.as_mut().expect("a project").manifest.status = Status::Stopped;
    let keys = |frame: Frame| frame.rows.into_iter().map(|row| row.0).collect::<Vec<_>>();
    let items: Vec<RowKey> = (0..4).map(|at| panel.key(at)).collect();
    let shown = keys(panel.rest());
    assert_eq!(shown, [&items[0], &items[1], &RowKey::Asked(0), &items[2], &items[3], &RowKey::Continue].map(Clone::clone));

    // The question opens to its answer, which is its row's own height.
    let height = |frame: Frame| frame.rows.iter().find(|row| row.0 == RowKey::Asked(0)).map(|row| row.2);
    let folded = height(panel.rest());
    panel.click("Show the answer");
    assert!(height(panel.rest()) > folded);

    // Continue starts a run: its status takes the card's place, then what it does.
    let runs = StandIns::new();
    panel.app().runs = RunSet::new(1).with_starter(runs.starter());
    with_builder(panel.app());
    panel.click("Continue");
    assert!(panel.app().running(), "{:?}", panel.app().state.toasts);
    *panel.waiting.borrow_mut() = vec![note(7, "Make it blue"), note(8, "And larger")];
    let shown = keys(panel.rest());
    let tail: Vec<_> = shown.iter().filter(|key| !matches!(key, RowKey::Item(_) | RowKey::Asked(_))).cloned().collect();
    assert!(tail.starts_with(&[RowKey::Note(7), RowKey::Note(8), RowKey::Status]), "{tail:?}");
    // The clock ticks in its row alone.
    let before = panel.step();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(panel.step().rows == before.rows);
    panel.app().runs.stop_all();
}

// ---- rooms and looks -----------------------------------------------------------------------------

/// One of every row with controls, in every state that has other ones.
fn every_control() -> Feed {
    let mut feed = mixed_feed(1);
    feed.push(check_with_pages());
    feed.extend(mixed_feed(1));
    feed
}

/// Every control fits the room its row's plan keeps for it. In the language in
/// `CRAFT_FEED_ROWS_LANGUAGE` where it is set, which is for running this test alone: the language is
/// the whole process's.
#[test]
fn every_control_fits_its_room() {
    let language = std::env::var("CRAFT_FEED_ROWS_LANGUAGE").ok();
    let mut over: Vec<String> = Vec::new();
    for advanced in [false, true] {
        let mut panel = Panel::new(Vec2::new(1200.0, 5000.0), advanced, every_control());
        if let Some(language) = &language {
            crate::i18n::set_language(language);
        }
        *panel.waiting.borrow_mut() = vec![note(7, "Make it blue"), note(8, "And larger")];
        panel.app().workspace.as_mut().expect("a project").manifest.status = Status::Stopped;
        for width in [320.0, 400.0, 560.0, 820.0, 1200.0] {
            panel.size.set(Vec2::new(width, 5000.0));
            panel.rest();
            fits::OVER.with(|over| over.borrow_mut().clear());
            panel.h.step();
            let mut now: Vec<_> = fits::OVER.with(|over| over.borrow_mut().drain(..).collect());
            now.dedup_by_key(|(part, room, _)| (*part, room.y.to_bits()));
            over.extend(now.into_iter().map(|(part, room, drawn)| {
                format!(
                    "{part} at {width}, {}: room {:.0}x{:.0}, drawn {:.0}x{:.0}",
                    if advanced { "advanced" } else { "simple" },
                    room.x,
                    room.y,
                    drawn.x,
                    drawn.y
                )
            }));
        }
    }
    over.sort();
    over.dedup();
    assert!(over.is_empty(), "{} in {}:\n{}", over.len(), crate::i18n::language(), over.join("\n"));
}

/// The original's picture is under "Original" and the build's under "Your version", in the page's own
/// drawing and in the rows.
#[test]
fn each_picture_of_a_check_is_under_its_own_name() {
    let (size, (_folder, ws)) = (Vec2::new(700.0, 700.0), project("Notes"));
    let (mut talk, mut first) = (Conversation::default(), Some(vec![FeedItem::Check(check(Some(80.0)))]));
    let pictures = Rc::new(RefCell::new(Vec::new()));
    let draw: Draw = Box::new({
        let pictures = Rc::clone(&pictures);
        move |app, ui| {
            if let Some(feed) = first.take() {
                (app.workspace, app.state.feed) = (Some(ws.clone()), feed.into());
                for (name, folder) in [("Original", ws.capture_dir()), ("Your version", ws.checks_dir().join("round-1"))] {
                    let picture = ui.ctx().load_texture(name, egui::ColorImage::filled([8, 5], Default::default()), Default::default());
                    pictures.borrow_mut().push((name, picture.id()));
                    app.thumbs.insert(folder.join("screenshot-1440.png"), project::Thumb::Ready(picture));
                }
            }
            ui.ctx().options_mut(|options| options.warn_on_id_clash = false);
            let mut half = |left: f32| {
                let room = Rect::from_min_size(egui::pos2(left, 0.0), size);
                ui.new_child(egui::UiBuilder::new().id_salt(left.to_bits()).max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)))
            };
            project::drawn_whole(app, &mut half(0.0), &ws, &[]);
            talk.show(app, &mut half(size.x), &ws, &[]);
        }
    });
    let mut h = bench(Vec2::new(size.x * 2.0, size.y), ThemeKind::Studio, false, draw);
    h.run_steps(20);
    for (name, id) in pictures.borrow().iter() {
        let is_it = |rect: &egui::epaint::RectShape| rect.brush.as_ref().is_some_and(|brush| brush.fill_texture_id == *id);
        let drawn = h.output().shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) if is_it(rect) => Some(rect.rect),
            _ => None,
        });
        let in_order = |mut rects: Vec<Rect>| {
            rects.sort_by(|a, b| a.left().total_cmp(&b.left()));
            rects
        };
        let (drawn, names) = (in_order(drawn.collect()), in_order(h.query_all_by_label(name).map(|node| node.rect()).collect()));
        assert!(drawn.len() == 2 && names.len() == 2, "{name}: on the page and in the rows: {drawn:?}, {names:?}");
        for (picture, label) in drawn.iter().zip(&names) {
            assert!(picture.x_range().contains(label.center().x) && picture.top() >= label.center().y, "{name} at {label:?}, its picture at {picture:?}");
        }
    }
}

/// A check that lists no pictures has no room for them, as on the page; one whose pictures are gone
/// says so in their room.
#[test]
fn a_check_without_pictures_has_no_room_for_them() {
    let listed = check(Some(80.0));
    let other = CheckResult { artifacts: vec!["checks/round-1/window.png".into()], ..listed.clone() };
    let none = CheckResult { artifacts: Vec::new(), ..listed.clone() };
    let [listed, other, none] = [listed, other, none].map(|check| {
        let mut panel = Panel::new(Vec2::new(700.0, 900.0), true, vec![FeedItem::Check(check)].into());
        panel.rest();
        while reads_pictures(panel.app()) {
            std::thread::sleep(std::time::Duration::from_millis(2));
            panel.step();
        }
        let high = panel.step().rows[0].2;
        (high, ["Original", "No picture"].map(|words| panel.h.query_all_by_label_contains(words).next().is_some()))
    });
    assert_eq!((listed.1, other.1, none.1), ([true; 2], [false; 2], [false; 2]));
    assert!(other.0 == none.0 && none.0 < listed.0, "{other:?}, {none:?}, {listed:?}");
}

/// In a wide window too, what the controls and pictures of a row paint is in the row. The ring around
/// what has the keyboard may reach a little over its edge.
#[test]
fn nothing_is_painted_outside_its_row() {
    let (_folder, ws, pictures) = picture_book();
    let high = 20_000.0;
    let mut panels = [every_control(), pictures].map(|feed| Panel::new(Vec2::new(1700.0, high), true, feed));
    panels[1].app().workspace = Some(ws);
    let mut out = Vec::new();
    for (nth, width) in [(0, 1300.0), (0, 1700.0), (1, 1300.0), (1, 1700.0)] {
        let panel = &mut panels[nth];
        panel.size.set(Vec2::new(width, high));
        panel.rest();
        while reads_pictures(panel.app()) {
            std::thread::sleep(std::time::Duration::from_millis(2));
            panel.step();
        }
        fits::PAINTED.with(|painted| painted.borrow_mut().clear());
        panel.step();
        let rows: std::collections::HashMap<_, _> = panel.talk.borrow().shown().iter().map(|row| (row.key.clone(), row.rect)).collect();
        let painted = fits::PAINTED.with(|painted| painted.take());
        assert!(painted.iter().any(|(_, part, _)| *part == "shots"), "{width}: pictures are in view");
        for (key, part, shows) in painted {
            let row = rows[&key];
            if !row.expand(space::XS).contains_rect(shows) {
                out.push(format!("{part} at {width}: {shows:?} of {row:?}"));
            }
        }
    }
    assert!(out.is_empty(), "{}:\n{}", out.len(), out.join("\n"));
}

/// The conversation of the pictures: the demo's, with a check's pages and a failure.
fn pictured() -> Feed {
    let mut feed = demo_feed();
    feed.extend([
        you(LONG_REQUEST),
        said(REPLY),
        check_with_pages(),
        asked(request("q9", RequestKind::Question, "If it's yours, I can keep the original wording."), None),
    ]);
    let failed = failed_feed().last().cloned();
    feed.extend(failed);
    feed.push(said("Everything else is in place."));
    feed
}

/// With `CRAFT_FEED_ROWS_PICTURES` set to a folder, saves both themes there: the page's own drawing
/// on the left and the rows with their controls on the right. With `--test-threads=1`: the graphics
/// driver here crashed when two tests made pictures at once.
#[test]
fn the_rows_with_their_controls_are_drawn_in_both_themes() {
    let (size, pictures) = (Vec2::new(640.0, 2300.0), std::env::var_os("CRAFT_FEED_ROWS_PICTURES").map(std::path::PathBuf::from));
    for (kind, name) in [(ThemeKind::Studio, "dark"), (ThemeKind::StudioLight, "light")] {
        let (waiting, (_folder, mut ws)) = ([note(7, "Make it blue")], project("Notes"));
        ws.manifest.status = Status::Stopped;
        let (mut talk, mut first) = (Conversation::default(), Some(pictured()));
        let draw: Draw = Box::new(move |app, ui| {
            if let Some(feed) = first.take() {
                (app.workspace, app.state.feed) = (Some(ws.clone()), feed);
            }
            // The same controls are there twice.
            ui.ctx().options_mut(|options| options.warn_on_id_clash = false);
            ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, Tokens::get(ui.ctx()).canvas);
            let mut half = |left: f32| {
                let room = Rect::from_min_size(egui::pos2(left, 0.0), size);
                ui.new_child(egui::UiBuilder::new().id_salt(left.to_bits()).max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)))
            };
            project::drawn_whole(app, &mut half(16.0), &ws, &waiting);
            talk.show(app, &mut half(size.x + 48.0), &ws, &waiting);
        });
        let mut h = bench(Vec2::new(size.x * 2.0 + 64.0, size.y), kind, false, draw);
        h.run_steps(20);
        // What the page shows once, the rows show once more, in their half.
        for label in ["Continue", "It's done", "Sync", "Send now", "Show the ones that are met"] {
            let (was, now): (Vec<Rect>, Vec<Rect>) = h.query_all_by_label(label).map(|node| node.rect()).partition(|rect| rect.left() < size.x);
            assert!(!was.is_empty() && was.len() == now.len(), "{name}: {label}: {was:?} {now:?}");
            assert!(was.iter().zip(&now).all(|(was, now)| (was.size() - now.size()).length() < 1.0), "{name}: {label}: {was:?} {now:?}");
        }
        // Under a question and a check with several pages, which are as high as the page has them.
        for label in ["/about  91%", "Allow once"] {
            let (was, now): (Vec<Rect>, Vec<Rect>) = h.query_all_by_label(label).map(|node| node.rect()).partition(|rect| rect.left() < size.x);
            assert!(!was.is_empty() && was.iter().zip(&now).all(|(was, now)| (was.top() - now.top()).abs() < 1.0), "{name}: {label}: {was:?} {now:?}");
        }
        if let Some(folder) = &pictures {
            h.render().expect("a picture").save(folder.join(format!("app-feed-rows-slots-{name}.png"))).expect("saved");
        }
    }
}
