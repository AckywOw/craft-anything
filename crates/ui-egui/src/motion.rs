//! Motion: how long each kind of movement takes, and the one place every animation asks for it.
//!
//! Movement explains a change and otherwise stays still. Every timed animation takes its length
//! from [`duration`], and every endless one (spinners, sweeps, a pulse) takes its time from
//! [`clock`] and its next frame from [`crate::widgets::animate`]. With Reduce motion on, all of
//! them are still: a change happens at once, and a spinner is drawn as one still frame.
//!
//! Settings › General › Reduce motion has three states ([`ReduceMotion`]). System follows the
//! operating system's preference, as `craft_platform`'s `SystemReader` reads it: Windows'
//! Animation effects, macOS' Reduce motion, on Linux and the BSDs the desktop portal's
//! `reduced-motion`, GNOME's `enable-animations` and KDE's animation speed, and in a browser the
//! `prefers-reduced-motion` query. Where nothing answers, things move.

use craft_anything_engine::settings::ReduceMotion;

/// A kind of movement, with its length when motion is allowed (the study's motion table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Hover, press and focus fade in and out; a switch slides.
    Hover,
    /// A card or fold opens or closes (egui's own folds and fades use it too).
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
