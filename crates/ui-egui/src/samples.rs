//! Sample requests (R2.14): a few ready-made things to make, offered on Make to someone who has
//! made nothing yet, and at any time through the palette's "Try a sample request…".
//!
//! A sample is a request, not a bundled project: nothing is shipped but its words. Pressing one
//! picks "Start fresh", writes the request into the prompt box and puts the keyboard there; it
//! never starts a build, which costs money and time, so Start (with its estimate and limits) stays
//! the person's. Each request asks for one web page in plain HTML, CSS and JavaScript, the stack
//! that needs nothing installed to build.
//!
//! They show only while the prompt box is empty, so nothing typed is ever replaced: once the
//! person types, they step aside, as Make's "Ideas" do.

use crate::i18n::tr;
use crate::icons::Meaning;
use crate::state::{MakeDraft, Screen};
use crate::theme::{self, Tokens};
use crate::{CraftApp, widgets};
use craft_anything_engine::workspace::{ExistingFiles, TargetRef};
use egui::{RichText, Ui};

/// What a sample picks among Make's "What do you want to recreate?" tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Nothing to recreate: a new thing from the request alone.
    StartFresh,
}

impl Kind {
    /// Puts the draft on Make's "Make my own version" with this kind picked, as pressing its tile
    /// does; a folder picked for "Work on my project" isn't this project's, so it is let go.
    pub fn apply(self, d: &mut MakeDraft) {
        match self {
            Kind::StartFresh => {
                if d.mine && d.existing == Some(ExistingFiles::Edit) {
                    (d.folder, d.folder_files, d.existing) = (None, None, None);
                }
                (d.mine, d.look) = (false, false);
                (d.target, d.editing_url, d.found, d.builder, d.game) = (TargetRef::None, false, None, None, false);
                d.url.clear();
            }
        }
    }
}

/// One ready-made request. Every string is English, the translation key.
#[derive(Debug)]
pub struct Sample {
    pub title: &'static str,
    /// One line saying what you get.
    pub blurb: &'static str,
    pub icon: Meaning,
    pub kind: Kind,
    /// What is written into the prompt box, as the person would write it.
    pub request: &'static str,
}

impl Sample {
    const fn new(title: &'static str, blurb: &'static str, icon: Meaning, request: &'static str) -> Sample {
        Sample { title, blurb, icon, kind: Kind::StartFresh, request }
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
    /// "Try a sample request…" asked for them, so they show even with projects made.
    pub asked: bool,
    /// The palette command opened them: the keyboard goes to them on their next frame.
    reveal: bool,
    /// They were asked for while the box held words: say why there are none, until it's emptied.
    explain: bool,
    /// A sample was pressed: the prompt box takes the keyboard on its next frame, so the Enter
    /// that pressed the tile isn't read as its own and doesn't start a build.
    focus_prompt: bool,
    /// The request a sample wrote, said through a live region while the box still holds it.
    pub written: Option<String>,
}

/// Whether the samples have a place on Make now: "Make my own version" is showing, and either
/// they were asked for or the person has no projects. While the project list is still being read
/// nothing is offered, so they never flash up and go.
pub fn offered(app: &CraftApp) -> bool {
    let d = &app.state.make;
    !d.look && !d.mine && (app.state.samples.asked || (app.projects_listed && app.projects.is_empty()))
}

/// Whether the tiles themselves show: offered, and the prompt box is empty.
pub fn showing(app: &CraftApp) -> bool {
    offered(app) && app.state.make.request.trim().is_empty()
}

/// "Try a sample request…": Make, on "Make my own version", with the samples in view and the
/// keyboard on the first one.
pub fn ask(app: &mut CraftApp) {
    let d = &mut app.state.make;
    if d.mine && d.existing == Some(ExistingFiles::Edit) {
        (d.folder, d.folder_files, d.existing) = (None, None, None);
    }
    (d.mine, d.look) = (false, false);
    app.state.screen = Screen::Home;
    // With nothing made they're offered anyway, and go once something is.
    app.state.samples.asked = !(app.projects_listed && app.projects.is_empty());
    app.state.samples.explain = !app.state.make.request.trim().is_empty();
    app.state.samples.reveal = true;
}

/// Writes `sample` into Make: its kind picked, its request in the prompt box (in the person's
/// language, as anything they type). Starts nothing.
pub fn pick(app: &mut CraftApp, sample: &Sample) {
    sample.kind.apply(&mut app.state.make);
    let words = tr(sample.request);
    app.state.make.request.clone_from(&words);
    app.state.samples = Live { focus_prompt: true, written: Some(words), ..Live::default() };
    app.state.screen = Screen::Home;
}

/// Whether the prompt box should take the keyboard now (once).
pub fn take_prompt_focus(app: &mut CraftApp) -> bool {
    std::mem::take(&mut app.state.samples.focus_prompt)
}

/// "Try one of these" and the tiles, under Make's card. Asked for while the box holds words, it
/// says why there are none instead of replacing them; otherwise words in the box hide it all.
pub fn show(app: &mut CraftApp, ui: &mut Ui) {
    let live = &mut app.state.samples;
    if app.state.make.request.trim().is_empty() {
        live.explain = false;
    }
    if !offered(app) || !(showing(app) || app.state.samples.explain) {
        app.state.samples.reveal = false;
        return;
    }
    let reveal = std::mem::take(&mut app.state.samples.reveal);
    ui.add_space(theme::space::XL);
    // As wide as the page shows: at 200% in the smallest window the controls above make the page
    // wider than the window, and a tile there would be out of reach across.
    let room = (ui.clip_rect().right() - ui.cursor().left() - theme::space::LG).min(ui.available_width()).max(120.0);
    ui.scope(|ui| {
        ui.set_max_width(room);
        body(app, ui, reveal);
    });
}

fn body(app: &mut CraftApp, ui: &mut Ui, reveal: bool) {
    let t = Tokens::get(ui.ctx());
    let heading = ui.label(theme::heading(tr("Try one of these"), theme::SECTION));
    if !showing(app) {
        // Only the palette brings them here with words in the box.
        ui.add_space(theme::space::XS);
        ui.label(RichText::new(tr("Your request box has words in it. Clear it to use a sample request.")).size(theme::SMALL).color(t.text_dim));
        if reveal {
            heading.scroll_to_me(Some(egui::Align::Center));
        }
        return;
    }
    ui.add_space(theme::space::XS);
    ui.label(RichText::new(tr("Each one writes a request for you. Nothing starts until you press Start.")).size(theme::SMALL).color(t.text_dim));
    ui.add_space(theme::space::MD);
    let tiles: Vec<widgets::Tile> = SAMPLES.iter().map(|s| widgets::Tile { icon: s.icon.icon(), label: s.title, blurb: s.blurb, on: false }).collect();
    if let Some(sample) = widgets::action_tiles(ui, &tiles, 2, 72.0, reveal).and_then(|i| SAMPLES.get(i)) {
        pick(app, sample);
        ui.ctx().request_repaint();
    }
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
    use craft_anything_ai::rebuild::{KindRegistry, stacks};

    /// Each sample can be told apart and acted on: its own title, a line and a request that say
    /// more than the title, in that order of length.
    #[test]
    fn every_sample_is_distinct_and_complete() {
        let mut titles = std::collections::HashSet::new();
        let mut icons = std::collections::HashSet::new();
        assert!((3..=4).contains(&SAMPLES.len()), "three or four samples");
        for s in SAMPLES {
            assert!(titles.insert(s.title), "{} twice", s.title);
            assert!(icons.insert(s.icon.icon()), "{:?} on two samples", s.icon);
            assert!(!s.title.trim().is_empty() && !s.blurb.trim().is_empty() && !s.request.trim().is_empty(), "{}", s.title);
            assert!(s.title.len() < s.blurb.len() && s.blurb.len() < s.request.len(), "{}: the request says the most", s.title);
            assert!(!s.request.contains(['\n', '\t']), "{}: one paragraph, as typed", s.title);
        }
    }

    /// Pressing a sample never leads a newcomer into a setup wall: Make treats its request as a
    /// fresh start, no game engine is offered, and the stack it's built with needs nothing installed.
    #[test]
    fn every_sample_is_built_without_installing_anything() {
        let kinds = KindRegistry::built_in();
        for s in SAMPLES {
            let mut d = MakeDraft { target: TargetRef::Local { path: "/samples/game".into() }, game: true, mine: true, ..MakeDraft::default() };
            s.kind.apply(&mut d);
            d.request = s.request.to_string();
            assert_eq!(crate::make::resolve_target(&d), TargetRef::None, "{}: a fresh start", s.title);
            assert!(!d.mine && !d.look && !d.game, "{}: Make my own version, Start fresh", s.title);
            assert!(!crate::make::is_game(&kinds, &d), "{}: no game engine to get", s.title);
            let (_, stack) = kinds.choose(s.request, &TargetRef::None, false).expect("a kind");
            let stack = stacks::get(stack).expect("a known stack");
            // A site with nothing to build: no toolchain, no program, no engine (the builder's
            // own choice would build with npm, which may not be there).
            let plain = stack.site && stack.toolchains.is_empty() && stack.program.is_none() && stack.engine.is_none();
            assert!(plain, "{}: {} needs something installed", s.title, stack.name);
        }
    }
}
