//! Icons. Lucide SVGs are embedded (`icon_data.rs`), recoloured to white, rasterised by the
//! egui_extras SVG loader at the exact on-screen pixel size, and tinted per use.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use egui::{Color32, Rect, Response, Sense, Vec2};

use crate::i18n::tr;
use crate::icon_data::ICONS;
use crate::theme::Tokens;
use crate::tooltip::{Hover as _, Tip};

fn white_icons() -> &'static HashMap<&'static str, Arc<[u8]>> {
    static MAP: OnceLock<HashMap<&'static str, Arc<[u8]>>> = OnceLock::new();
    MAP.get_or_init(|| {
        ICONS
            .iter()
            .map(|(name, bytes)| {
                let svg = String::from_utf8_lossy(bytes).replace("currentColor", "#ffffff").replace("stroke-width=\"2\"", "stroke-width=\"1.75\"");
                (*name, Arc::from(svg.into_bytes().into_boxed_slice()))
            })
            .collect()
    })
}

pub fn exists(name: &str) -> bool {
    white_icons().contains_key(name)
}

/// What an icon says. Each meaning has one icon, and no icon in this table says two things: a
/// place that means one of these names the meaning, never the icon, so a second picture for the
/// same meaning (or a second meaning for the same picture) can't creep in. A test refuses these
/// icons' names written out anywhere else in the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    /// Close something, or take it out of view or off a list; nothing is lost (a dialog, the find
    /// bar, a notice, an attachment, a listed folder).
    Close,
    /// Delete something for good.
    Delete,
    /// Fold a card away to a line.
    Fold,
    /// Take back something sent: it goes back into the box to be edited.
    TakeBack,
    /// Look again, or load again (projects, model lists, a plugin's tools, a view).
    Reload,
    /// Back to how it was at the start (the zoom, the UI size, a setting).
    Reset,
    /// Do again what didn't work.
    Retry,
    /// A round of building and checking.
    Round,
    /// Stop something that is running; it doesn't carry on.
    Stop,
    /// Stop a build for now, keeping its work; Continue carries on from there.
    Pause,
    /// Start, run or carry on.
    Continue,
    /// Send what was typed.
    Send,
    /// Try a connection (an AI, a server) and say whether it answers.
    Test,
    Settings,
    /// More actions, in a menu.
    More,
    /// Information: a note to read.
    Info,
    /// Something to be careful about.
    Warning,
    /// Something went wrong.
    Problem,
    /// A check passed, or something worked.
    Passed,
    /// A check didn't pass, or a requirement isn't met.
    Failed,
    /// A tick: the chosen one, or a step that is done.
    Chosen,
    /// A question: one asked of the person, or one nobody could answer yet.
    Question,
    /// Help with the app.
    Help,
    /// Something needs the person.
    NeedsYou,
    /// Waiting for something else to finish first.
    Waiting,
    /// How long something took.
    Time,
    /// What something cost.
    Cost,
    /// Make a copy of a whole project.
    Duplicate,
    /// Copy to the clipboard.
    Copy,
    /// A video.
    Video,
    /// Without one: nothing chosen on purpose.
    Without,
    /// Make a window smaller again after it filled the screen.
    Restore,
    /// Something the person might ask for next, offered to pick.
    Suggestion,
    /// A list of things to do, ticked off as they're done.
    ToDo,
    /// A page about a person.
    AboutSomeone,
    /// Working numbers out.
    Calculate,
    /// Cards laid out in a grid.
    Cards,
    /// Lined up to run after what is running now.
    Queue,
    /// Marked by the person to find again (a starred message). Not a pinned build.
    Star,
    /// Pick messages of a conversation, any of them.
    Select,
    /// What the person kept to find again: the starred messages and the saved selections.
    Saved,
    /// Show something where it is in the conversation.
    InPlace,
    /// Open something in a window of its own (a message, a build's activity).
    OwnWindow,
    /// The conversation as a list of what was said and done.
    Outline,
    /// The AI that answers questions (the title bar's choice of one).
    Ai,
    /// Simple mode: say what you want and it's handled for you.
    Simple,
    /// Advanced mode: every tool, the evidence and the logs.
    Advanced,
    /// An approval: what the builder may do without asking, or its request to do something.
    Approval,
    /// The person using the app: their messages, what is theirs, and what comes to them to answer.
    You,
    /// The builder decides by itself instead of asking the person.
    BuilderDecides,
    /// What is sent asks for a change to the build.
    Change,
    /// What is sent is only a question about the build: nothing changes.
    JustAsk,
    /// A few choices folded into one menu, for a row with no room for them.
    Options,
}

impl Meaning {
    pub const ALL: [Meaning; 53] = [
        Meaning::Close,
        Meaning::Delete,
        Meaning::Fold,
        Meaning::TakeBack,
        Meaning::Reload,
        Meaning::Reset,
        Meaning::Retry,
        Meaning::Round,
        Meaning::Stop,
        Meaning::Pause,
        Meaning::Continue,
        Meaning::Send,
        Meaning::Test,
        Meaning::Settings,
        Meaning::More,
        Meaning::Info,
        Meaning::Warning,
        Meaning::Problem,
        Meaning::Passed,
        Meaning::Failed,
        Meaning::Chosen,
        Meaning::Question,
        Meaning::Help,
        Meaning::NeedsYou,
        Meaning::Waiting,
        Meaning::Time,
        Meaning::Cost,
        Meaning::Duplicate,
        Meaning::Copy,
        Meaning::Video,
        Meaning::Without,
        Meaning::Restore,
        Meaning::Suggestion,
        Meaning::ToDo,
        Meaning::AboutSomeone,
        Meaning::Calculate,
        Meaning::Cards,
        Meaning::Queue,
        Meaning::Star,
        Meaning::Select,
        Meaning::Saved,
        Meaning::InPlace,
        Meaning::OwnWindow,
        Meaning::Outline,
        Meaning::Ai,
        Meaning::Simple,
        Meaning::Advanced,
        Meaning::Approval,
        Meaning::You,
        Meaning::BuilderDecides,
        Meaning::Change,
        Meaning::JustAsk,
        Meaning::Options,
    ];

    /// The one icon for this meaning.
    pub const fn icon(self) -> &'static str {
        match self {
            Meaning::Close => "x",
            Meaning::Delete => "trash-2",
            Meaning::Fold => "chevrons-down-up",
            Meaning::TakeBack => "undo-2",
            Meaning::Reload => "refresh-cw",
            Meaning::Reset => "rotate-ccw",
            Meaning::Retry => "rotate-cw",
            Meaning::Round => "repeat",
            Meaning::Stop => "circle-stop",
            Meaning::Pause => "pause",
            Meaning::Continue => "play",
            Meaning::Send => "send",
            Meaning::Test => "cable",
            Meaning::Settings => "settings",
            Meaning::More => "ellipsis",
            Meaning::Info => "info",
            Meaning::Warning => "triangle-alert",
            Meaning::Problem => "circle-alert",
            Meaning::Passed => "circle-check",
            Meaning::Failed => "circle-x",
            Meaning::Chosen => "check",
            Meaning::Question => "circle-help",
            Meaning::Help => "life-buoy",
            Meaning::NeedsYou => "hand",
            Meaning::Waiting => "hourglass",
            Meaning::Time => "clock",
            Meaning::Cost => "coins",
            Meaning::Duplicate => "copy-plus",
            Meaning::Copy => "copy",
            Meaning::Video => "film",
            Meaning::Without => "circle-off",
            Meaning::Restore => "minimize-2",
            Meaning::Suggestion => "lightbulb",
            Meaning::ToDo => "list-todo",
            Meaning::AboutSomeone => "contact",
            Meaning::Calculate => "calculator",
            Meaning::Cards => "layout-grid",
            Meaning::Queue => "list-end",
            Meaning::Star => "star",
            Meaning::Select => "square-check",
            Meaning::Saved => "bookmark",
            Meaning::InPlace => "locate",
            Meaning::OwnWindow => "picture-in-picture-2",
            Meaning::Outline => "list",
            Meaning::Ai => "brain",
            Meaning::Simple => "sprout",
            Meaning::Advanced => "sliders-horizontal",
            Meaning::Approval => "shield",
            Meaning::You => "user",
            Meaning::BuilderDecides => "wand-sparkles",
            Meaning::Change => "pencil-line",
            Meaning::JustAsk => "message-circle-question",
            Meaning::Options => "settings-2",
        }
    }
}

/// An egui image for an icon, tinted. Unknown names fall back to a square.
pub fn image(name: &str, size: f32, tint: Color32) -> egui::Image<'static> {
    let (name, bytes) = match white_icons().get(name) {
        Some(b) => (name, b.clone()),
        None => ("square", white_icons().get("square").cloned().unwrap_or_else(|| Arc::from(Vec::new().into_boxed_slice()))),
    };
    egui::Image::from_bytes(format!("bytes://icons/{name}.svg"), egui::load::Bytes::Shared(bytes)).fit_to_exact_size(Vec2::splat(size)).tint(tint)
}

/// Paint an icon centred in `rect`.
pub fn paint(ui: &egui::Ui, rect: Rect, name: &str, size: f32, tint: Color32) {
    let r = Rect::from_center_size(rect.center(), Vec2::splat(size));
    // Left is right turned around: one icon fewer to carry.
    if name == "chevron-left" {
        image("chevron-right", size, tint).rotate(std::f32::consts::PI, Vec2::splat(0.5)).paint_at(ui, r);
        return;
    }
    image(name, size, tint).paint_at(ui, r);
}

/// An inline icon that takes layout space.
pub fn show(ui: &mut egui::Ui, name: &str, size: f32, tint: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui, rect, name, size, tint);
    resp
}

/// Square icon button at a control size: transparent until hovered; `selected` gets the accent
/// treatment.
pub fn button(ui: &mut egui::Ui, name: &str, size: crate::theme::ControlSize, selected: bool, tooltip: &str) -> Response {
    button_box(ui, name, size.height(), selected, tooltip)
}

/// [`button`] in a box of any size, for the title bar, whose sizes follow the window's chrome.
pub fn button_box(ui: &mut egui::Ui, name: &str, box_size: f32, selected: bool, tooltip: &str) -> Response {
    // Without words it is named after its icon, and has no tooltip.
    let tip = if tooltip.is_empty() { Tip::default() } else { Tip::titled(tr(tooltip)) };
    button_tip(ui, name, box_size, selected, &tr(if tooltip.is_empty() { name } else { tooltip }), tip)
}

/// [`button_box`] whose tooltip says more than its name: `label`, translated, is what screen
/// readers call it.
pub fn button_tip(ui: &mut egui::Ui, name: &str, box_size: f32, selected: bool, label: &str, tip: Tip) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    drawn(ui, rect, resp, name, selected, label, tip)
}

/// [`button`] at `rect` with an id of its own, for a button laid over what is already drawn: its
/// caller can ask whether it has the keyboard before drawing it.
pub fn button_at(ui: &mut egui::Ui, rect: Rect, id: egui::Id, name: &str, tooltip: &str) -> Response {
    let label = tr(tooltip);
    button_sensing(ui, rect, id, Sense::click(), name, &label, Tip::titled(label.as_str()))
}

/// [`button_at`] that senses what it is told to: `Sense::CLICK` alone for one Tab goes past, where
/// a command does the same from the keyboard. `label` is translated, as for [`button_tip`].
pub fn button_sensing(ui: &mut egui::Ui, rect: Rect, id: egui::Id, sense: Sense, name: &str, label: &str, tip: Tip) -> Response {
    let resp = ui.interact(rect, id, sense);
    drawn(ui, rect, resp, name, false, label, tip)
}

/// [`button_at`] that can't be pressed now. Its name is `label`, what it does when it can, then
/// `why` it can't, which is its tooltip too; both translated.
pub fn off_button_at(ui: &mut egui::Ui, rect: Rect, id: egui::Id, name: &str, label: &str, why: &str) {
    paint(ui, rect, name, (rect.height() * 0.55).round(), Tokens::get(ui.ctx()).text_faint);
    // A child of its own, so the layout under it doesn't move.
    let resp = ui.new_child(egui::UiBuilder::new().max_rect(rect).disabled()).interact(rect, id, Sense::click());
    let said = crate::i18n::trf("{who}: {what}", &[("who", label), ("what", why)]);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, &said));
    resp.off_tip(Tip::titled(label).body(why));
}

fn drawn(ui: &egui::Ui, rect: Rect, resp: Response, name: &str, selected: bool, label: &str, tip: Tip) -> Response {
    let t = Tokens::get(ui.ctx());
    let box_size = rect.height();
    if selected {
        ui.painter().rect_filled(rect, t.radius_sm, t.accent_soft);
    } else {
        let h = crate::widgets::hover_t(ui, &resp);
        ui.painter().rect_filled(rect, t.radius_sm, crate::theme::mix(Color32::TRANSPARENT, t.hover, h));
    }
    let tint = if selected {
        t.accent_ink
    } else if resp.hovered() {
        t.text
    } else {
        t.icon
    };
    paint(ui, rect, name, (box_size * 0.55).round(), tint);
    crate::widgets::focus_ring(ui, &resp, rect);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.tip(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_recoloured_and_present() {
        let m = white_icons();
        assert!(m.len() >= 80);
        for (name, b) in m.iter() {
            let s = std::str::from_utf8(b).unwrap();
            assert!(!s.contains("currentColor"), "{name}");
        }
        for name in crate::USED_ICONS {
            assert!(exists(name), "{name} is used but not embedded");
        }
    }

    #[test]
    fn each_meaning_has_its_own_embedded_icon() {
        let mut seen = std::collections::HashMap::new();
        for m in Meaning::ALL {
            let name = m.icon();
            assert!(exists(name) && crate::USED_ICONS.contains(&name), "{m:?} uses {name}, which is not embedded and listed");
            if let Some(other) = seen.insert(name, m) {
                panic!("{m:?} and {other:?} both use {name}: one icon, one meaning");
            }
        }
    }

    /// The code outside `#[cfg(test)]` items, so tests' own strings don't count.
    fn without_tests(src: &str) -> String {
        let mut out = String::new();
        let mut lines = src.lines();
        while let Some(line) = lines.next() {
            if line.trim() != "#[cfg(test)]" {
                out.push_str(line);
                out.push('\n');
                continue;
            }
            let mut depth = 0i32;
            let mut opened = false;
            for l in lines.by_ref() {
                depth += l.matches('{').count() as i32 - l.matches('}').count() as i32;
                opened |= l.contains('{');
                if (opened && depth <= 0) || (!opened && l.trim_end().ends_with(';')) {
                    break;
                }
            }
        }
        out
    }

    /// Where an icon's name is drawn by name: the icon helpers, and the lists and matches that
    /// hand a name to them.
    fn icon_place(line: &str, quoted: &str) -> bool {
        const CALLS: [&str; 8] = ["icons::", "empty_state(", "note(ui", "row(ui", "option_row(", "window_button(", "cmd!(", "add("];
        // A command's id comes first in `cmd!`; its icon comes later.
        let ids = line.matches(&format!("cmd!({quoted}")).count();
        (line.matches(quoted).count() > ids && CALLS.iter().any(|c| line.contains(c)))
            || [format!("Some({quoted})"), format!("icon: {quoted}"), format!("=> {quoted}"), format!("({quoted}, t."), format!("({quoted}, \"")]
                .iter()
                .any(|p| line.contains(p.as_str()))
    }

    #[test]
    fn icons_with_a_meaning_are_named_by_it() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        files.retain(|p| p.extension().is_some_and(|e| e == "rs") && !["icons.rs", "icon_data.rs"].iter().any(|n| p.ends_with(n)));
        assert!(files.len() > 20, "the sources weren't found");
        for path in files {
            let code = without_tests(&std::fs::read_to_string(&path).unwrap());
            for (n, line) in code.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for m in Meaning::ALL {
                    let quoted = format!("\"{}\"", m.icon());
                    if line.contains(&quoted) && icon_place(line, &quoted) {
                        found.push(format!("{}:{}: {quoted} is Meaning::{m:?}.icon()", path.display(), n + 1));
                    }
                }
            }
        }
        assert!(found.is_empty(), "an icon with a meaning, written by its name:\n{}", found.join("\n"));
    }

    #[test]
    fn every_target_kind_has_an_embedded_icon() {
        use craft_anything_engine::TargetKind as K;
        for k in [
            K::Elf,
            K::Pe,
            K::MachO,
            K::MachOFat,
            K::Managed,
            K::Wasm,
            K::Apk,
            K::Dex,
            K::Jar,
            K::JavaClass,
            K::Zip,
            K::Asar,
            K::Directory,
            K::Script,
            K::Text,
            K::NetworkCapture,
            K::Plist,
            K::Evm,
            K::Sqlite,
            K::DosCom,
            K::RawBinary,
            K::Unknown,
        ] {
            let name = crate::kind_icon(k);
            assert!(exists(name) && crate::USED_ICONS.contains(&name), "{k:?} uses icon {name}, which is not embedded and listed");
        }
    }
}
