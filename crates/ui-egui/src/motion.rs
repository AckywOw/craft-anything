//! Motion: how long each kind of movement takes, and the one place every animation asks for it.
//!
//! Movement explains a change and otherwise stays still. With Reduce motion on, all of it is
//! still: a change happens at once, and a spinner is drawn as one still frame.
//!
//! The window is drawn only when something asks for a frame, and everything that moves asks here:
//!
//! - What eases to a new state and stops: [`ease`] and [`slide`], or, with a clock of its own,
//!   [`duration`], [`Motion::eased`] and [`next_frame`]. It draws at the display's rate until it is
//!   there. What moves starts fast and slows down as it arrives; what leaves is gone sooner.
//! - What moves for as long as it shows (spinners, sweeps, a pulse): [`clock`] and [`endless`],
//!   which draws at the display's rate while the person is there to see it. What can be scrolled
//!   out of view asks with [`endless_at`].
//! - What doesn't move but changes with time (a clock's seconds, a percentage): [`refresh`].
//!
//! Settings › General › Reduce motion has three states ([`ReduceMotion`]). System follows the
//! operating system's preference, as `craft_platform`'s `SystemReader` reads it: Windows'
//! Animation effects, macOS' Reduce motion, on Linux and the BSDs the desktop portal's
//! `reduced-motion`, GNOME's `enable-animations` and KDE's animation speed, and in a browser the
//! `prefers-reduced-motion` query. Where nothing answers, things move.

use craft_anything_engine::settings::ReduceMotion;
use egui::{Context, Id};
use std::time::Duration;

/// A kind of movement, with its length when motion is allowed (the study's motion table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Hover, press and focus fade in and out.
    Hover,
    /// A card or fold opens or closes (egui's own folds and fades use it too); a switch's knob goes
    /// across.
    Fold,
    /// A pane folds away or shows, sliding over the content; the column of checkboxes slides in
    /// beside the conversation, or out.
    Pane,
    /// "Needs you" slides up into the tray once.
    Tray,
    /// A feed item grows from its top edge and fades in.
    FeedItem,
    /// The gap between one feed item starting to appear and the next.
    Stagger,
    /// The chosen segment of a segmented switch slides to another segment.
    Segment,
}

impl Motion {
    pub const ALL: [Motion; 7] = [Motion::Hover, Motion::Fold, Motion::Pane, Motion::Tray, Motion::FeedItem, Motion::Stagger, Motion::Segment];

    /// How long the same thing takes to go away, in seconds: what leaves is out of the way sooner
    /// than what comes.
    pub const fn leaving_secs(self) -> f32 {
        match self {
            Motion::Fold => 0.12,
            Motion::Pane => 0.13,
            _ => self.secs(),
        }
    }

    /// How far along it is after the share `t` of its time, both from 0 to 1. What moves or grows
    /// starts fast and slows down as it arrives, so it answers a press at once. A fade in place
    /// goes evenly: there is no place to arrive at.
    pub fn eased(self, t: f32) -> f32 {
        match self {
            Motion::Hover | Motion::Stagger => t,
            Motion::Fold | Motion::Pane | Motion::Tray | Motion::FeedItem | Motion::Segment => egui::emath::easing::cubic_out(t),
        }
    }

    /// Seconds, when motion is allowed. Use [`duration`]: it is zero when motion is reduced.
    pub const fn secs(self) -> f32 {
        match self {
            Motion::Hover => 0.12,
            Motion::Fold => 0.15,
            Motion::Pane => 0.18,
            Motion::Tray => 0.2,
            Motion::FeedItem => 0.18,
            Motion::Stagger => 0.03,
            Motion::Segment => 0.2,
        }
    }
}

/// The longest a project's feed takes to show its items one after another when it is opened.
pub const FEED_OPEN_MAX: f32 = 0.6;

/// The time an endless animation is drawn at while motion is reduced: a spinner's arc is open
/// most of the way round then, and a sweep's lit part is past the middle of its bar, not near
/// either end, so neither reads as "nearly done".
const STILL_AT: f64 = 1.0;

fn reduced_id() -> egui::Id {
    egui::Id::unique("craft-anything-reduced-motion")
}

/// Whether motion is reduced now (set by [`apply`] each frame).
pub fn reduced(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(reduced_id())).unwrap_or(false)
}

/// How long `motion` takes now: its length, or zero when motion is reduced. Every timed animation
/// takes its length from here.
pub fn duration(ctx: &egui::Context, motion: Motion) -> f32 {
    if reduced(ctx) { 0.0 } else { motion.secs() }
}

/// The time an endless animation is drawn at: the input's clock, or one still moment when motion
/// is reduced.
pub fn clock(ctx: &egui::Context) -> f64 {
    if reduced(ctx) { STILL_AT } else { ctx.input(|i| i.time) }
}

/// Draw the next frame at once, as the display takes it: something timed is still on its way.
pub fn next_frame(ctx: &Context) {
    ctx.request_repaint();
}

/// A frame, and its time in the context's seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub frame: u64,
    pub time: f64,
}

/// This frame, the same in each of its passes.
pub fn moment(ctx: &Context) -> Moment {
    Moment { frame: ctx.cumulative_frame_nr(), time: ctx.input(|i| i.time) }
}

/// For how long, in seconds, and for how many frames what a person drags has to stay where it is to
/// count as left there. A pointer can report less often than frames are drawn, and where frames are
/// slow the time alone is over in one.
const STILL: f64 = 0.1;
const STILL_FRAMES: u64 = 3;

/// Whether what last changed at `last` has kept still since then.
pub fn keeps_still(ctx: &Context, last: Moment) -> bool {
    let now = moment(ctx);
    now.frame >= last.frame + STILL_FRAMES && now.time - last.time >= STILL
}

/// How far on `id` is, from 0 (off) to 1 (on), easing to `on` over `motion`; going off takes
/// [`Motion::leaving_secs`].
pub fn ease(ctx: &Context, id: Id, on: bool, motion: Motion) -> f32 {
    let secs = if on { motion.secs() } else { motion.leaving_secs() };
    toward(ctx, id, f32::from(u8::from(on)), secs, motion)
}

/// Puts `id`, which [`ease`] moves, there at once.
pub fn put(ctx: &Context, id: Id, on: bool) {
    place(ctx, id, f32::from(u8::from(on)));
}

/// Where `id` is on its way to `to`, over `motion`.
pub fn slide(ctx: &Context, id: Id, to: f32, motion: Motion) -> f32 {
    toward(ctx, id, to, motion.secs(), motion)
}

/// [`slide`] for a size: shrinking takes [`Motion::leaving_secs`], so what shrinks with something
/// that [`ease`]s away in it keeps up with it.
pub fn size(ctx: &Context, id: Id, to: f32, motion: Motion) -> f32 {
    let before = ctx.data(|d| d.get_temp::<Move>(id));
    let shrinks = before.is_some_and(|m| if m.to == to { to < m.from } else { to < m.to });
    toward(ctx, id, to, if shrinks { motion.leaving_secs() } else { motion.secs() }, motion)
}

/// Puts `id`, which [`slide`] or [`size`] moves, at `to` at once.
pub fn place(ctx: &Context, id: Id, to: f32) {
    ctx.data_mut(|d| d.insert_temp(id, Move { from: to, to, how: 1.0, at: 0.0, frame: 0, took: 0.0 }));
}

/// Something on its way.
#[derive(Clone, Copy)]
struct Move {
    from: f32,
    to: f32,
    /// The share of its time gone by, before the curve.
    how: f32,
    /// When, and on which frame, it was last asked for.
    at: f64,
    frame: u64,
    /// How long that frame took, in seconds.
    took: f64,
}

/// The most of its time a movement goes on in one slow frame, in seconds. Such a frame (a big
/// conversation laid out for the first time at a new width) comes just before or as something sets
/// out, and counted whole it is the whole movement: nothing is seen to move, only to be gone.
const LONGEST_STEP: f64 = 1.0 / 30.0;

/// Moves `id` to `to` in `secs` along `motion`'s curve; what is asked for the first time is there.
/// Sent elsewhere on the way it goes on from where it is. A frame counts for no longer than frames
/// take, so a pause before it skips nothing, nor for more than [`LONGEST_STEP`] unless the one
/// before was as slow (where every frame is, it still ends in time); one drawn in several passes
/// counts once.
fn toward(ctx: &Context, id: Id, to: f32, secs: f32, motion: Motion) -> f32 {
    let (now, dt) = ctx.input(|i| (i.time, f64::from(i.stable_dt)));
    let frame = ctx.cumulative_frame_nr();
    let place = |m: &Move| if m.how >= 1.0 { m.to } else { egui::lerp(m.from..=m.to, motion.eased(m.how)) };
    let mut m = ctx.data(|d| d.get_temp::<Move>(id)).unwrap_or(Move { from: to, to, how: 1.0, at: now, frame, took: dt });
    if m.to != to {
        m = Move { from: place(&m), to, how: 0.0, ..m };
    }
    if reduced(ctx) {
        m.how = 1.0;
    } else if m.frame != frame {
        let step = (now - m.at).clamp(0.0, dt.min(m.took.max(LONGEST_STEP)));
        m.how = (m.how + (step as f32 / secs)).min(1.0);
    }
    if m.frame != frame {
        m.took = dt;
    }
    (m.at, m.frame) = (now, frame);
    ctx.data_mut(|d| d.insert_temp(id, m));
    if m.how < 1.0 {
        next_frame(ctx);
    }
    place(&m)
}

/// How often an endless animation draws once nobody has touched the window for [`LEFT_ALONE`]: a
/// build can run for an hour.
const LEFT_ALONE_FRAME: Duration = Duration::from_millis(33);

/// How long without a key, a pointer's move or any other input until the window counts as left
/// alone, in seconds.
const LEFT_ALONE: f64 = 60.0;

/// How often an endless animation draws where the processor paints the window ([`set_software`]).
const SOFTWARE_FRAME: Duration = Duration::from_millis(66);

fn software_id() -> Id {
    Id::unique("craft-anything-software-drawing")
}

/// Whether the window is painted by the processor, without a graphics card (Windows' WARP, in most
/// virtual machines). One frame takes every core for a tenth of a second or more there, so an
/// endless animation drawn as often as it can be keeps the whole machine busy.
pub fn set_software(ctx: &Context, software: bool) {
    ctx.data_mut(|d| d.insert_temp(software_id(), software));
}

/// Whether the person can be looking at the window drawn now: it, or another of the app's, has the
/// focus, and it is neither minimized nor covered.
fn in_front(ctx: &Context) -> bool {
    ctx.input(|i| {
        let here = i.viewport();
        here.visible() != Some(false) && (here.focused.unwrap_or(true) || i.raw.viewports.values().any(|v| v.focused == Some(true)))
    })
}

/// Draw the next frame of something that moves for as long as it shows, at [`clock`]'s time: a
/// spinner, a sweep, a pulse. At the display's rate; slower once the window has been left alone for
/// a minute or where drawing is slow ([`set_software`]), and once a second behind other windows.
/// With motion reduced it is still, and is drawn again only as [`refresh`] does.
pub fn endless(ctx: &Context) {
    // Since when nobody has touched the window: from now on when nothing endless was on screen on
    // the frame before, so what has just begun moves smoothly.
    let id = Id::unique("endless-motion").with(ctx.viewport_id());
    let frame = ctx.cumulative_frame_nr();
    let (now, touched) = ctx.input(|i| (i.time, !i.events.is_empty()));
    let since = ctx.data(|d| d.get_temp::<(f64, u64)>(id)).filter(|(_, seen)| !touched && frame <= seen + 1).map_or(now, |(since, _)| since);
    ctx.data_mut(|d| d.insert_temp(id, (since, frame)));
    if ctx.data(|d| d.get_temp::<bool>(software_id())).unwrap_or(false) {
        refresh(ctx, SOFTWARE_FRAME);
    } else if now - since >= LEFT_ALONE || reduced(ctx) || !in_front(ctx) {
        refresh(ctx, LEFT_ALONE_FRAME);
    } else {
        next_frame(ctx);
    }
}

/// [`endless`] for what is drawn at `rect`: scrolled out of view it asks for a frame a second, which
/// keeps the times and counts beside it current.
pub fn endless_at(ui: &egui::Ui, rect: egui::Rect) {
    if ui.is_rect_visible(rect) {
        endless(ui.ctx());
    } else {
        refresh(ui.ctx(), Duration::from_secs(1));
    }
}

/// Draw again in `every`, for something that doesn't move but changes with time: at most once a
/// second behind other windows, and twice with motion reduced.
pub fn refresh(ctx: &Context, every: Duration) {
    let every = if reduced(ctx) { every.max(Duration::from_millis(500)) } else { every };
    ctx.request_repaint_after(if in_front(ctx) { every } else { Duration::from_secs(1) });
}

/// Whether motion is reduced, from the person's choice and what the system says (`None`: the
/// system doesn't say, and things move).
pub fn resolve(choice: ReduceMotion, system: Option<bool>) -> bool {
    match choice {
        ReduceMotion::On => true,
        ReduceMotion::Off => false,
        ReduceMotion::System => system.unwrap_or(false),
    }
}

/// Reduce motion, or allow it: what [`reduced`] answers, and egui's own animation time and smooth
/// scrolling, which its folds, fades, `animate_bool` and scroll areas use.
pub fn apply(ctx: &egui::Context, reduced: bool) {
    if ctx.data(|d| d.get_temp::<bool>(reduced_id())) == Some(reduced) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(reduced_id(), reduced));
    let fold = duration(ctx, Motion::Fold);
    ctx.global_style_mut(|s| {
        s.animation_time = fold;
        s.scroll_animation = if reduced { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::default() };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame at `time` with the window's focus as given: how long until the next one asked for.
    fn wait(ctx: &Context, time: f64, focused: bool, events: Vec<egui::Event>, draw: &dyn Fn(&Context)) -> Duration {
        let mut raw = egui::RawInput { time: Some(time), events, ..Default::default() };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().focused = Some(focused);
        let mut out = ctx.run_ui(raw, |ui| draw(ui.ctx()));
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    /// Whether `wait` is `every`: egui takes the frame it expects to spend drawing, a 60th of a
    /// second here, off what was asked.
    fn paced(wait: Duration, every: Duration) -> bool {
        !wait.is_zero() && wait <= every && wait + Duration::from_millis(17) >= every
    }

    /// Each kind of movement asks for the next frame at once until it is there, and then for none;
    /// with motion reduced it is there at once.
    #[test]
    fn every_kind_draws_every_frame_until_it_is_there_and_then_none() {
        const STEP: f64 = 0.004;
        for reduce in [false, true] {
            for m in Motion::ALL {
                for sliding in [false, true] {
                    let ctx = Context::default();
                    apply(&ctx, reduce);
                    let mut time = 0.0;
                    let mut frames = |on: bool, n: usize| {
                        let draw = |ctx: &Context| {
                            if sliding {
                                slide(ctx, Id::unique("x"), if on { 40.0 } else { 0.0 }, m)
                            } else {
                                ease(ctx, Id::unique("x"), on, m)
                            };
                        };
                        let waits: Vec<Duration> = (0..n)
                            .map(|_| {
                                time += STEP;
                                wait(&ctx, time, true, Vec::new(), &draw)
                            })
                            .collect();
                        waits
                    };
                    frames(false, 100);
                    let waits = frames(true, 100);
                    let moved = waits.iter().take_while(|w| w.is_zero()).count();
                    let case = format!("{m:?}, reduced {reduce}, sliding {sliding}");
                    if reduce {
                        assert_eq!(moved, 0, "{case}: there at once");
                    } else {
                        assert!((moved + 2) as f64 * STEP >= f64::from(m.secs()), "{case}: {moved} frames asked for at once");
                    }
                    assert!(waits[moved..].iter().all(|w| *w == Duration::MAX), "{case}: at rest: {waits:?}");
                }
            }
        }
    }

    /// What moves is more than half way at half its time, never goes back, and ends exactly where it
    /// was sent, sooner when it leaves than when it comes. Turned back on the way it goes on from
    /// where it is.
    #[test]
    fn what_moves_starts_fast_ends_where_it_was_sent_and_turns_back_without_a_jump() {
        const STEP: f64 = 0.005;
        for m in [Motion::Fold, Motion::Pane, Motion::Segment] {
            let ctx = Context::default();
            let mut time = 0.0;
            let mut run = |on: bool, frames: usize| -> Vec<f32> {
                (0..frames)
                    .map(|_| {
                        time += STEP;
                        let at = std::cell::Cell::new(0.0);
                        wait(&ctx, time, true, Vec::new(), &|ctx| at.set(ease(ctx, Id::unique("x"), on, m)));
                        at.get()
                    })
                    .collect()
            };
            run(false, 3);
            let coming = run(true, 100);
            let half = (f64::from(m.secs()) / STEP / 2.0) as usize;
            // Going evenly it would be half way, give or take a frame.
            assert!(coming[half] > 0.6 && coming[half] < 1.0, "{m:?} at half its time: {coming:?}");
            assert!(coming.is_sorted() && coming[0] > 0.0 && coming.last() == Some(&1.0), "{m:?}: {coming:?}");
            let leaving = run(false, 100);
            assert!(leaving.iter().rev().is_sorted() && leaving.last() == Some(&0.0), "{m:?}: {leaving:?}");
            let moving = |v: &[f32]| v.iter().filter(|v| **v > 0.0 && **v < 1.0).count();
            assert!(moving(&leaving) <= moving(&coming), "{m:?} leaves in {} frames, came in {}", moving(&leaving), moving(&coming));
            // Turned back while still on its way in.
            let there = *run(true, half / 2).last().unwrap();
            let back = run(false, 100);
            assert!(there < 1.0 && back[0] <= there && there - back[0] < there / 2.0, "{m:?}: from {there} to {}", back[0]);
            assert!(back.iter().rev().is_sorted() && back.last() == Some(&0.0), "{m:?}: {back:?}");
        }
    }

    /// A frame drawn again before it is shown has what moves where it was: egui may count time on
    /// for the second pass, and what the pass is drawn again for was measured in the first.
    #[test]
    fn a_frame_drawn_twice_moves_once() {
        let ctx = Context::default();
        let mut shown = Vec::new();
        for frame in 0..6 {
            let passes = std::cell::RefCell::new(Vec::new());
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                passes.borrow_mut().push(ease(ui.ctx(), Id::unique("x"), frame > 0, Motion::Pane));
                ui.ctx().request_discard("again");
            });
            out.textures_delta.clear();
            let passes = passes.into_inner();
            assert!(passes.len() > 1 && passes.iter().all(|p| *p == passes[0]), "frame {frame}: {passes:?}");
            shown.push(passes[0]);
        }
        shown.dedup();
        assert!(shown.len() > 3, "it moves from frame to frame: {shown:?}");
    }

    /// A spinner draws every frame while the person is there, 30 a second once the window has been
    /// left alone, every frame again as soon as it is touched, once a second behind other windows
    /// or minimized, and slowly throughout where the processor paints or motion is reduced.
    #[test]
    fn an_endless_motion_slows_down_only_when_nobody_watches() {
        let ctx = Context::default();
        apply(&ctx, false);
        let at = |time: f64, focused: bool, events: Vec<egui::Event>| wait(&ctx, time, focused, events, &endless);
        // The first frames of a context ask for more on their own.
        for i in 0..4 {
            at(f64::from(i) * 0.01, true, Vec::new());
        }
        assert_eq!(at(LEFT_ALONE - 1.0, true, Vec::new()), Duration::ZERO, "in front");
        at(LEFT_ALONE + 1.0, true, Vec::new());
        assert!(paced(at(LEFT_ALONE + 1.1, true, Vec::new()), LEFT_ALONE_FRAME), "left alone");
        let moved = || vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))];
        assert_eq!(at(LEFT_ALONE + 1.2, true, moved()), Duration::ZERO, "touched");
        assert_eq!(at(LEFT_ALONE + 1.3, true, Vec::new()), Duration::ZERO, "and after it");
        for i in 0..3 {
            at(LEFT_ALONE + 1.4 + f64::from(i) * 0.1, false, Vec::new());
        }
        assert!(paced(at(LEFT_ALONE + 2.0, false, Vec::new()), Duration::from_secs(1)), "behind other windows");
        // Not on screen for a while, then there again: it has just begun.
        wait(&ctx, LEFT_ALONE * 3.0, true, Vec::new(), &|_| {});
        wait(&ctx, LEFT_ALONE * 3.0 + 0.1, true, Vec::new(), &|_| {});
        assert_eq!(at(LEFT_ALONE * 3.0 + 0.2, true, Vec::new()), Duration::ZERO, "a new spinner");

        for (what, every) in [("the processor paints", SOFTWARE_FRAME), ("motion is reduced", Duration::from_millis(500))] {
            let ctx = Context::default();
            apply(&ctx, every != SOFTWARE_FRAME);
            set_software(&ctx, every == SOFTWARE_FRAME);
            let waits: Vec<Duration> = (0..6).map(|i| wait(&ctx, f64::from(i) * 0.1, true, Vec::new(), &endless)).collect();
            assert!(paced(waits[5], every), "{what}: {waits:?}");
        }
    }

    /// The app's other window in front (a message in its own window) is the person being there;
    /// minimized, the window isn't seen whatever says it has the focus.
    #[test]
    fn another_window_of_the_app_counts_and_a_minimized_one_does_not() {
        for (minimized, other, seen) in [(false, true, true), (false, false, false), (true, true, false)] {
            let ctx = Context::default();
            let mut last = Duration::ZERO;
            for i in 0..6 {
                let mut raw = egui::RawInput { time: Some(f64::from(i) * 0.1), ..Default::default() };
                let root = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
                (root.focused, root.minimized, root.occluded) = (Some(false), Some(minimized), Some(false));
                raw.viewports.entry(egui::ViewportId::from_hash_of("message")).or_default().focused = Some(other);
                let mut out = ctx.run_ui(raw, |ui| endless(ui.ctx()));
                out.textures_delta.clear();
                last = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            assert_eq!(last.is_zero(), seen, "minimized {minimized}, another in front {other}: {last:?}");
        }
    }

    /// No screen eases on its own: egui's calls are only in this file, which asks for the frames.
    #[test]
    fn every_animation_goes_through_here() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut own = Vec::new();
        for entry in std::fs::read_dir(&src).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "rs") && path.file_name().is_some_and(|n| n != "motion.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let eases = |l: &str| l.contains(".animate_bool") || l.contains(".animate_value");
                if text.lines().any(|l| !l.trim_start().starts_with("//") && eases(l)) {
                    own.push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        assert!(own.is_empty(), "use `motion::ease` or `motion::slide`: {own:?}");
    }

    /// Reduce motion stops every named movement and egui's own; allowing motion gives each its
    /// length back.
    #[test]
    fn reduced_motion_makes_every_duration_and_egui_s_animation_time_zero() {
        let ctx = egui::Context::default();
        apply(&ctx, true);
        for m in Motion::ALL {
            assert_eq!(duration(&ctx, m), 0.0, "{m:?} still moves");
        }
        assert_eq!(ctx.global_style().animation_time, 0.0);
        assert!(ctx.global_style().scroll_animation.duration.max <= 0.0, "scrolling still eases");
        let still = clock(&ctx);
        ctx.run_ui(egui::RawInput { time: Some(5.0), ..Default::default() }, |_| {}).textures_delta.clear();
        assert_eq!(clock(&ctx), still, "a spinner's time still runs");

        apply(&ctx, false);
        for m in Motion::ALL {
            assert!(duration(&ctx, m) > 0.0, "{m:?} doesn't move with motion allowed");
        }
        assert!(ctx.global_style().animation_time > 0.0);
        assert!(ctx.global_style().scroll_animation.duration.max > 0.0);
        ctx.run_ui(egui::RawInput { time: Some(6.0), ..Default::default() }, |_| {}).textures_delta.clear();
        assert_ne!(clock(&ctx), still, "a spinner's time stands still with motion allowed");
    }
}
