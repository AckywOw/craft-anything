//! Sample requests (R2.14): the ideas under Make's prompt box while "Start fresh" is picked. Each
//! is a ready-made request; for someone who has made nothing yet the row says "New here? Try one:"
//! and its chips are a size larger, so the empty home page has somewhere to begin.
//!
//! A sample is a request, not a bundled project: nothing is shipped but its words. Pressing one
//! writes its request into the prompt box and puts the keyboard there; it never starts a build,
//! which costs money and time, so Start (with its estimate and limits) stays the person's. Each
//! request asks for one web page in plain HTML, CSS and JavaScript, a stack that needs nothing
//! installed to build. Make has no stack choice of its own, so the builder reads the stack from
//! those words; a translated request may be read as another stack.
//!
//! The row shows only while the prompt box is empty, as Make's ideas always have, so nothing
//! typed is ever replaced.

use crate::i18n::tr;
use crate::icons::Meaning;
use crate::state::Screen;
use crate::theme::{self, ControlSize, Tokens};
use crate::{CraftApp, widgets};
use craft_anything_engine::workspace::{ExistingFiles, TargetRef};
use egui::{RichText, Ui, Vec2};

/// One ready-made request. Every string is English, the translation key.
#[derive(Debug)]
pub struct Sample {
    pub title: &'static str,
    /// One line saying what you get.
    pub blurb: &'static str,
    pub icon: Meaning,
    /// What is written into the prompt box, as the person would write it.
    pub request: &'static str,
}

impl Sample {
    const fn new(title: &'static str, blurb: &'static str, icon: Meaning, request: &'static str) -> Sample {
        Sample { title, blurb, icon, request }
    }
}

/// The samples, in the order they're shown. Generic things in our own words: nothing that
/// recreates someone else's site or app, and nothing named after a product, game or brand.
pub static SAMPLES: &[Sample] = &[
    Sample::new(
        "A to-do list",
        "A small page that keeps your tasks between visits.",
        Meaning::ToDo,
        "Make me a to-do list as one web page in plain HTML, CSS and JavaScript, with no build step. I type a task and press Enter to add it, tick a box to mark it done, and remove it with a delete button. Keep the list in the browser so my tasks are still there when I come back, and show how many are left.",
    ),
    Sample::new(
        "A personal page",
        "A one-page website about you, with a way to get in touch.",
        Meaning::AboutSomeone,
        "Make a one-page personal website in plain HTML, CSS and JavaScript, with no build step. Put my name and a short introduction at the top, then sections about what I do and things I've made, with placeholder text I can replace. End with a contact section that has an email link, and make it look good on a phone too.",
    ),
    Sample::new(
        "A tip calculator",
        "Work out the tip and split the bill.",
        Meaning::Calculate,
        "Make a tip calculator as one web page in plain HTML, CSS and JavaScript, with no build step. I enter the bill amount, pick a tip of 10, 15 or 20 percent or type my own, and say how many people are paying. Show the tip, the total and what each person pays, updating as I type.",
    ),
    Sample::new(
        "A memory card game",
        "Turn over two cards at a time to find the pairs.",
        Meaning::Cards,
        "Make a card-matching memory puzzle as one web page in plain HTML, CSS and JavaScript, with no build step. Show 16 cards face down in a 4 by 4 grid, with 8 pairs of simple symbols. Clicking a card turns it over; two that match stay face up, and two that don't turn back after a moment. Count my moves, say when every pair is found, and add a button to shuffle and start again.",
    ),
];

/// The samples' state for this session.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    /// The palette command asked for them: the first chip takes the keyboard when it's drawn.
    reveal: bool,
    /// A sample was pressed (or asked for over typed words): the prompt box takes the keyboard on
    /// its next frame, so the Enter that pressed the chip isn't read as its own and doesn't start
    /// a build.
    focus_prompt: bool,
    /// The request a sample wrote, said through a live region while the box still holds it.
    pub written: Option<String>,
}

/// "Try a sample request…": Make, on "Make my own version" with "Start fresh" picked, and the
/// keyboard on the first sample. With words in the box there are none to show (they're never
/// replaced): the keyboard goes to the box instead.
pub fn ask(app: &mut CraftApp) {
    let d = &mut app.state.make;
    if d.mine && d.existing == Some(ExistingFiles::Edit) {
        // A version made on Make never edits the project picked for "Work on my project".
        (d.folder, d.folder_files, d.existing) = (None, None, None);
    }
    (d.mine, d.look) = (false, false);
    // "Start fresh", as its tile picks it.
    (d.target, d.editing_url, d.found, d.builder, d.game) = (TargetRef::None, false, None, None, false);
    d.url.clear();
    let empty = d.request.trim().is_empty();
    app.state.screen = Screen::Home;
    app.state.samples.reveal = empty;
    app.state.samples.focus_prompt = !empty;
}

/// Writes `sample`'s request into the prompt box, in the person's language as anything they type.
/// Starts nothing.
pub fn pick(app: &mut CraftApp, sample: &Sample) {
    let words = tr(sample.request);
    app.state.make.request.clone_from(&words);
    app.state.samples = Live { focus_prompt: true, written: Some(words), ..Live::default() };
}

/// Whether the prompt box should take the keyboard now (once).
pub fn take_prompt_focus(app: &mut CraftApp) -> bool {
    std::mem::take(&mut app.state.samples.focus_prompt)
}

/// The ideas row under the prompt box while "Start fresh" is picked and the box is empty. With
/// the project list read and empty it greets a newcomer and its chips are the regular size; with
/// projects, or while the list is still being read, it's the plain "Ideas:" row.
pub fn ideas(app: &mut CraftApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let newcomer = app.projects_listed && app.projects.is_empty();
    // The greeting, with larger chips, only while it takes no more lines than the plain row would;
    // in a narrow window or at a high zoom it gives way, first its chips' size, then its words, so
    // it never pushes Start further down.
    let (plain, greeting) = (tr("Ideas:"), tr("New here? Try one:"));
    let lines = rows(ui, &plain, ControlSize::Small);
    let (label, size) = if !newcomer {
        (plain, ControlSize::Small)
    } else if rows(ui, &greeting, ControlSize::Medium) <= lines {
        (greeting, ControlSize::Medium)
    } else if rows(ui, &greeting, ControlSize::Small) <= lines {
        (greeting, ControlSize::Small)
    } else {
        (plain, ControlSize::Small)
    };
    let newcomer = newcomer && label != tr("Ideas:");
    let reveal = std::mem::take(&mut app.state.samples.reveal);
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(theme::space::SM);
        let words = RichText::new(label).size(theme::BODY);
        ui.label(if newcomer { words.color(t.text) } else { words.color(t.text_dim) });
        for (i, s) in SAMPLES.iter().enumerate() {
            let chip = widgets::idea(ui, s.icon.icon(), s.title, s.blurb, size);
            if reveal && i == 0 {
                chip.request_focus();
                chip.scroll_to_me(Some(egui::Align::Center));
            }
            if chip.clicked() {
                picked = Some(s);
            }
        }
    });
    if let Some(sample) = picked {
        pick(app, sample);
        ui.ctx().request_repaint();
    }
}

/// The lines the ideas row takes at `size` across the room there is: as [`ideas`] lays it out,
/// the label and each chip ([`widgets::idea`]) going onto the next line when it doesn't fit.
fn rows(ui: &Ui, label: &str, size: ControlSize) -> usize {
    let room = ui.available_width();
    let gap = theme::space::SM;
    let width = |text: &str, px: f32| ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(px), egui::Color32::PLACEHOLDER).size().x;
    let (text, icon) = match size {
        ControlSize::Small => (theme::SMALL, theme::icon::SM),
        _ => (size.text(), size.icon()),
    };
    let items = std::iter::once(width(label, theme::BODY))
        .chain(SAMPLES.iter().map(|s| (width(&tr(s.title), text) + 2.0 * widgets::IDEA_PAD + icon + gap).min(room.max(60.0))));
    let (mut lines, mut x) = (1, 0.0);
    for w in items {
        if x > 0.0 && x + w > room {
            lines += 1;
            x = 0.0;
        }
        x += w + gap;
    }
    lines
}

/// Says through a live region that a sample's request was written, while the box still holds it
/// unchanged: the keyboard moved, and this tells what happened there.
pub fn announce(app: &CraftApp, ui: &mut Ui) {
    if app.state.samples.written.as_deref() != Some(app.state.make.request.as_str()) {
        return;
    }
    let said = tr("Request written. Press Start when you're ready.");
    let node = ui.interact(egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO), egui::Id::unique("sample-written"), egui::Sense::hover());
    node.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
    ui.ctx().accesskit_node_builder(node.id, |n| n.set_live(egui::accesskit::Live::Polite));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each sample can be told apart and acted on: its own title and icon, a line and a request
    /// that say more than the title, in that order of length.
    #[test]
    fn every_sample_is_distinct_and_complete() {
        let mut titles = std::collections::HashSet::new();
        let mut icons = std::collections::HashSet::new();
        assert!((3..=5).contains(&SAMPLES.len()), "a few samples");
        for s in SAMPLES {
            assert!(titles.insert(s.title), "{} twice", s.title);
            assert!(icons.insert(s.icon.icon()), "{:?} on two samples", s.icon);
            assert!(!s.title.trim().is_empty() && !s.blurb.trim().is_empty() && !s.request.trim().is_empty(), "{}", s.title);
            assert!(s.title.len() < s.blurb.len() && s.blurb.len() < s.request.len(), "{}: the request says the most", s.title);
            assert!(!s.request.contains(['\n', '\t']), "{}: one paragraph, as typed", s.title);
        }
    }
}
