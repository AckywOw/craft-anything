//! What the window paints on each frame while its panes slide and its width changes, read from the
//! shapes a frame puts out: the state behind a slide can be right while the person sees none of it.
//!
//! A pane is folded by a click on its tab, as a person does it: what the click changes on its own
//! frame, before the pane has moved, is part of what is seen.

use crate::CraftApp;
use crate::panes::Pane;
use crate::project::items_laid_out;
use crate::state::{FeedItem, UserItem};
use craft_anything_engine::Mode;
use craft_anything_engine::settings::ReduceMotion;
use egui::accesskit::Role;
use egui::{Event, Pos2, Rangef, Rect, Shape, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::collections::BTreeMap;

/// One frame at 60 a second.
const FRAME: f64 = 1.0 / 60.0;

struct Window {
    ctx: egui::Context,
    app: CraftApp,
    size: egui::Vec2,
    scale: f32,
    time: f64,
    pointer: Pos2,
}

/// What a frame painted.
struct Frame {
    /// Each shape with the part of the window it may paint in.
    shapes: Vec<(Rect, Shape)>,
    /// How many of the conversation's items were laid out for it, and in how many passes.
    laid_out: usize,
    passes: usize,
}

/// A message's words as painted: the part of them in view, their top, and how solid they are.
struct Words {
    seen: Rect,
    clip: Rect,
    top: f32,
    solid: f32,
}

fn flat(clip: Rect, shape: Shape, to: &mut Vec<(Rect, Shape)>) {
    match shape {
        Shape::Vec(parts) => parts.into_iter().for_each(|s| flat(clip, s, to)),
        s => to.push((clip, s)),
    }
}

impl Frame {
    /// The visible part of every solid rectangle at least half as tall as `window`, in order: the
    /// surfaces the panes and the page are painted on.
    fn surfaces(&self, window: Rect) -> Vec<Rect> {
        self.shapes
            .iter()
            .filter_map(|(clip, s)| match s {
                Shape::Rect(r) if r.fill.is_opaque() => Some(clip.intersect(r.rect)),
                _ => None,
            })
            .filter(|r| r.is_positive() && r.height() > window.height() / 2.0)
            .collect()
    }

    /// The page beside the panes: the last surface painted.
    fn page(&self, window: Rect) -> Rect {
        *self.surfaces(window).last().unwrap()
    }

    /// The panes' tabs, by where they are.
    fn tabs(&self) -> Vec<Rect> {
        let tab = |s: &Shape| if let Shape::Rect(r) = s { Some(r.rect).filter(|r| (r.size() - crate::panes::TAB).length() < 0.1) } else { None };
        self.shapes.iter().filter_map(|(_, s)| tab(s)).collect()
    }

    /// The conversation's messages in view, by name ("Request 3").
    fn messages(&self) -> BTreeMap<String, Words> {
        let mut all = BTreeMap::new();
        for (clip, s) in &self.shapes {
            let Shape::Text(t) = s else { continue };
            let text = t.galley.text();
            let seen = clip.intersect(s.visual_bounding_rect());
            if text.contains(" word ") && seen.is_positive() {
                let name = text.split(' ').take(2).collect::<Vec<_>>().join(" ");
                all.insert(name, Words { seen, clip: *clip, top: t.pos.y, solid: t.opacity_factor });
            }
        }
        all
    }

    fn text(&self, words: &str) -> Option<Rect> {
        self.shapes.iter().find_map(|(clip, s)| match s {
            Shape::Text(t) if t.galley.text() == words => Some(clip.intersect(s.visual_bounding_rect())),
            _ => None,
        })
    }
}

impl Window {
    /// A project with its side panel filled and a conversation of many lengths, at rest at its end.
    fn new(scale: f32) -> Window {
        let mut app = crate::demo::app(crate::demo::engine(Mode::Beginner, true));
        crate::demo::fill_project(&mut app);
        app.settings.reduce_motion = ReduceMotion::Off;
        let mut feed = Vec::new();
        for i in 0..60 {
            feed.push(FeedItem::User(UserItem::Text(format!("Request {i} {}", "word ".repeat(40 + i)))));
            feed.push(FeedItem::Agent { text: format!("Answer {i} {}", "word ".repeat(50 + i)), streaming: false });
        }
        app.state.feed = feed.into();
        app.facts.open_questions.clear();
        let ctx = egui::Context::default();
        CraftApp::setup_context(&ctx);
        let mut w = Window { ctx, app, size: vec2(1280.0, 820.0), scale, time: 0.0, pointer: pos2(1.0, 1.0) };
        w.rest();
        w
    }

    fn rect(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.size)
    }

    /// The next frame, `step` seconds after the last one.
    fn step(&mut self, step: f64, events: Vec<Event>) -> Frame {
        self.time += step;
        let mut raw = egui::RawInput { screen_rect: Some(self.rect()), time: Some(self.time), events, ..Default::default() };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.scale);
        let app = &mut self.app;
        let before = items_laid_out();
        let mut out = self.ctx.run_ui(raw, |ui| app.show(ui));
        out.textures_delta.clear();
        let mut shapes = Vec::new();
        out.shapes.into_iter().for_each(|c| flat(c.clip_rect, c.shape, &mut shapes));
        Frame { shapes, laid_out: items_laid_out() - before, passes: out.platform_output.num_completed_passes }
    }

    fn frame(&mut self) -> Frame {
        self.step(FRAME, Vec::new())
    }

    fn rest(&mut self) -> Frame {
        (0..80).for_each(|_| drop(self.frame()));
        self.frame()
    }

    fn button(&self, pressed: bool) -> Event {
        Event::PointerButton { pos: self.pointer, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// Presses the tab of `pane` and lets it go: the frame that takes the click.
    fn click_tab(&mut self, pane: Pane) -> Frame {
        let tabs = self.frame().tabs();
        let x = |r: &Rect| r.center().x;
        let tab = if pane == Pane::Sidebar { tabs.iter().min_by(|a, b| x(a).total_cmp(&x(b))) } else { tabs.iter().max_by(|a, b| x(a).total_cmp(&x(b))) };
        self.pointer = tab.unwrap().center();
        self.step(FRAME, vec![Event::PointerMoved(self.pointer)]);
        self.step(FRAME, vec![self.button(true)]);
        self.step(FRAME, vec![self.button(false)])
    }

    /// Scrolls the conversation up from its end.
    fn scroll_up(&mut self) {
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 1500.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        self.step(FRAME, vec![Event::PointerMoved(pos2(600.0, 300.0)), wheel]);
        self.rest();
        self.step(FRAME, vec![Event::PointerGone]);
    }
}

/// The painted edge of a pane goes one way from where it rested to where it will, over several
/// frames, with its tab on it and nothing between it and the page; also when one frame takes long,
/// as the first one can in a big project.
#[test]
fn both_panes_are_seen_to_slide_both_ways() {
    for scale in [1.0, 1.5] {
        for pane in [Pane::Side, Pane::Sidebar] {
            for slow in [None, Some(0), Some(1)] {
                let mut w = Window::new(scale);
                for open in [false, true] {
                    let case = format!("{pane:?}, open {open}, scale {scale}, slow frame {slow:?}");
                    let all = w.app.state.feed.len();
                    let window = w.rect();
                    let edge = |f: &Frame| if pane == Pane::Side { f.page(window).right() } else { f.page(window).left() };
                    let first = w.rest();
                    let clicked = w.click_tab(pane);
                    assert!(clicked.laid_out < all, "{case}: the click alone lays out the whole conversation, which holds up the first frame of the slide");
                    let mut edges = vec![edge(&first), edge(&clicked)];
                    for i in 0..40 {
                        let f = w.step(if slow == Some(i) { 0.4 } else { FRAME }, Vec::new());
                        let at = edge(&f);
                        assert!(
                            f.tabs().iter().any(|t| t.x_range().expand(1.0).contains(at)),
                            "{case}, frame {i}: the edge is at {at}, the tabs at {:?}",
                            f.tabs()
                        );
                        if pane == Pane::Side {
                            // The panel begins where the page ends, and its contents are painted up
                            // to there.
                            let panel = f.surfaces(window).into_iter().rev().nth(1).filter(|r| r.right() >= window.right() && r.left() > window.center().x);
                            assert!(panel.is_none_or(|p| (p.left() - at).abs() <= 1.0), "{case}, frame {i}: the panel is {panel:?}, the page ends at {at}");
                            assert_eq!(panel.is_none(), at >= window.right(), "{case}, frame {i}: the panel is there until the page takes its place");
                            if let Some(tab) = f.text("Overview") {
                                assert!(tab.width() <= 0.0 || tab.left() >= at - 0.1, "{case}, frame {i}: its contents run into the page");
                            }
                        }
                        edges.push(at);
                    }
                    let (from, to) = (edges[0], edges[edges.len() - 1]);
                    let way = (to - from).signum();
                    assert!((to - from).abs() > 100.0, "{case}: {edges:?}");
                    assert!(edges.windows(2).all(|e| (e[1] - e[0]) * way >= 0.0), "{case}: it goes one way: {edges:?}");
                    edges.dedup();
                    let between = edges.iter().filter(|x| (**x - from).abs() > 1.0 && (**x - to).abs() > 1.0).count();
                    assert!(between > 3, "{case}: it is seen on its way: {edges:?}");
                }
            }
        }
    }
}

/// What changes the page's width while the conversation is looked at.
#[derive(Clone, Copy, Debug)]
enum Change {
    Tab(Pane),
    /// The window's edge is dragged this far a frame.
    Drag(f32),
}

/// The largest height without a message between the first and the last one in view.
fn widest_gap(messages: &BTreeMap<String, Words>) -> f32 {
    let mut seen: Vec<Rangef> = messages.values().map(|m| m.seen.y_range()).collect();
    seen.sort_by(|a, b| a.min.total_cmp(&b.min));
    seen.windows(2).map(|p| p[1].min - p[0].max).fold(0.0, f32::max)
}

/// While a pane slides or the window's edge is dragged, the conversation is there on every frame:
/// solid, without a hole, cut where it was cut before, and in its place, which is its end or the
/// message at the top of the view.
#[test]
fn the_conversation_stays_in_view_and_in_place_as_its_width_changes() {
    let changes = [
        Change::Tab(Pane::Side),
        Change::Tab(Pane::Side),
        Change::Tab(Pane::Sidebar),
        Change::Tab(Pane::Sidebar),
        Change::Drag(-7.0),
        Change::Drag(7.0),
        Change::Drag(-3.0),
        Change::Drag(3.0),
    ];
    for scale in [1.0, 1.5] {
        for at_end in [true, false] {
            let mut w = Window::new(scale);
            if !at_end {
                w.scroll_up();
            }
            for change in changes {
                let case = format!("{change:?}, at its end {at_end}, scale {scale}");
                let all = w.app.state.feed.len();
                let rest = w.rest().messages();
                let view =
                    |m: &BTreeMap<String, Words>| m.values().map(|w| w.clip.y_range()).reduce(|a, b| Rangef::new(a.min.min(b.min), a.max.max(b.max))).unwrap();
                let in_view = view(&rest);
                // Its end by the foot of its view: what is under that takes more lines in a narrower
                // window.
                let ctx = w.ctx.clone();
                let under = move || in_view.min + ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("project-feed-height"))).unwrap();
                let place = |m: &BTreeMap<String, Words>| {
                    if at_end {
                        m.values().map(|w| w.seen.bottom()).fold(f32::MIN, f32::max) - under()
                    } else {
                        let first = rest.iter().min_by(|a, b| a.1.top.total_cmp(&b.1.top)).unwrap().0;
                        m.get(first).map_or(f32::NAN, |w| w.top)
                    }
                };
                let (gap, was) = (widest_gap(&rest), place(&rest));
                let (mut twice, mut whole) = (0, 0);
                for i in 0..60 {
                    let f = match change {
                        Change::Tab(pane) if i == 0 => w.click_tab(pane),
                        Change::Drag(by) if i < 20 => {
                            w.size.x += by;
                            w.frame()
                        }
                        _ => w.frame(),
                    };
                    let shown = f.messages();
                    for (name, m) in &shown {
                        assert!(m.solid >= 1.0, "{case}, frame {i}: {name} is see-through: {}", m.solid);
                    }
                    let now = place(&shown);
                    assert!((now - was).abs() <= 1.0, "{case}, frame {i}: the conversation went from {was} to {now}");
                    assert!(widest_gap(&shown) <= gap + 1.0, "{case}, frame {i}: a hole of {} where the widest was {gap}", widest_gap(&shown));
                    let cut = view(&shown);
                    assert!(
                        cut.min >= in_view.min - 1.0 && cut.max <= under() + 1.0,
                        "{case}, frame {i}: painted in {cut:?}, the view is from {} to {}",
                        in_view.min,
                        under()
                    );
                    let top = shown.values().map(|m| m.seen.top()).fold(f32::MAX, f32::min);
                    assert!(top <= in_view.min + gap + 1.0, "{case}, frame {i}: nothing over {top}, the view starts at {}", in_view.min);
                    twice = if f.passes > 1 { twice + 1 } else { 0 };
                    assert!(twice < 3, "{case}, frame {i}: the page is drawn twice on {twice} frames in a row");
                    whole += usize::from(f.laid_out >= all);
                }
                assert!(whole <= 1, "{case}: the whole conversation was laid out on {whole} frames");
            }
        }
    }
}

type App = Harness<'static, CraftApp>;

/// The sidebar folded to icons, with more projects than fit, and pins or none.
fn folded(size: (f32, f32), scale: f32, pins: bool) -> App {
    let mut h = Harness::builder().with_size(vec2(size.0, size.1)).with_pixels_per_point(scale).with_step_dt(1.0 / 60.0).build_eframe(move |cc| {
        CraftApp::setup_context(&cc.egui_ctx);
        let mut a = crate::demo::app(crate::demo::engine(Mode::Beginner, true));
        crate::demo::fill_sidebar(&mut a, pins);
        a.state.sidebar_folded = true;
        a
    });
    h.run_steps(60);
    h
}

fn row(h: &App, name: &str) -> Rect {
    h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with(name))).rect()
}

/// Nothing is painted over what a folded row shows, its icon and its dot, with the pointer on the
/// icons or away; and every project can still be reached, with the wheel and with the keyboard.
#[test]
fn no_scroll_bar_covers_the_folded_sidebars_icons_and_its_last_project_is_reached() {
    for (size, scale, pins) in [((1280.0, 820.0), 1.0, false), ((1280.0, 820.0), 1.5, true), ((760.0, 420.0), 1.5, true)] {
        let case = format!("{size:?}, scale {scale}, pins {pins}");
        let mut h = folded(size, scale, pins);
        for pointer in [pos2(600.0, 300.0), pos2(28.0, 300.0), pos2(43.0, 300.0)] {
            h.event(Event::PointerMoved(pointer));
            h.run_steps(30);
            let mut shapes = Vec::new();
            h.output().shapes.iter().for_each(|c| flat(c.clip_rect, c.shape.clone(), &mut shapes));
            let strip = Rangef::new(0.0, crate::sidebar::FOLDED);
            let in_strip = |r: &Rect| r.is_positive() && strip.contains(r.left()) && strip.contains(r.right());
            // A bar is much taller than wide; what a row shows is about as tall as wide.
            let (mut bars, mut marks) = (Vec::new(), Vec::new());
            for (clip, s) in &shapes {
                let r = s.visual_bounding_rect();
                let seen = clip.intersect(r);
                if !in_strip(&seen) || matches!(s, Shape::LineSegment { .. }) {
                    continue;
                }
                if r.width() <= 10.0 && r.height() > r.width() * 2.5 {
                    bars.push(seen);
                } else if r.width() <= 24.0 && r.height() <= 24.0 {
                    marks.push(seen);
                }
            }
            assert!(marks.len() > 5, "{case}: the icons are found: {marks:?}");
            let over: Vec<_> = bars.iter().filter(|b| marks.iter().any(|m| m.expand(1.0).intersects(**b))).collect();
            assert!(over.is_empty(), "{case}, pointer {pointer:?}: a scroll bar at {over:?} over what the rows show");
        }
        let window = Rect::from_min_size(Pos2::ZERO, h.ctx.content_rect().size());
        // Above the theme switch and Settings.
        let reached = |h: &App| window.contains_rect(row(h, "Project 39")) && row(h, "Project 39").bottom() <= row(h, "Settings").top();
        assert!(!reached(&h), "{case}: there is more than fits");
        let on_a_row = row(&h, "Project 00").center();
        h.event(Event::PointerMoved(on_a_row));
        for _ in 0..40 {
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -3.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(4);
        }
        h.run_steps(60);
        assert!(reached(&h), "{case}: the wheel reaches the last project, at {:?}", row(&h, "Project 39"));

        let mut h = folded(size, scale, pins);
        h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("New project"))).focus();
        h.run_steps(2);
        for _ in 0..80 {
            if h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Project 39"))).is_focused() {
                break;
            }
            h.event(Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
            h.run_steps(2);
        }
        h.run_steps(60);
        assert!(reached(&h), "{case}: Tab reaches the last project, at {:?}", row(&h, "Project 39"));
    }
}
