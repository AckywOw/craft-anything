//! What the builder may do without asking, per kind of action, in the open project
//! (`project_approvals_set`): a menu in the prompt box's bottom row, and `/approvals <kind> <choice>`
//! typed in it. A kind left on Default follows Auto mode, and the menu says what that gives it now.

use crate::i18n::{tr, trf};
use crate::icons::{self, Meaning};
use crate::slash::{self, Command, Typed};
use crate::theme::{self, Tokens};
use crate::tooltip::{Mark, Tip, Tone};
use crate::{CraftApp, widgets};
use craft_anything_engine::evidence::ToolError;
use craft_anything_engine::workspace::{ACTION_KINDS, ActionKind, Approval};
use egui::RichText;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Each kind as the person reads it.
const LABELS: &[(ActionKind, &str)] = &[
    (ActionKind::Web, "Reading the web"),
    (ActionKind::Commands, "Other commands"),
    (ActionKind::OutsideFiles, "Files outside the project"),
    (ActionKind::Publish, "Pushing and publishing"),
    (ActionKind::DeleteOutside, "Deleting outside the project"),
    (ActionKind::System, "System changes"),
    (ActionKind::OtherTools, "Other tools"),
];

/// Other words for a kind after `/approvals`, as well as its own name (`publish`).
const ALIASES: &[(&str, ActionKind)] = &[
    ("push", ActionKind::Publish),
    ("pushing", ActionKind::Publish),
    ("publishing", ActionKind::Publish),
    ("fetch", ActionKind::Web),
    ("internet", ActionKind::Web),
    ("files", ActionKind::OutsideFiles),
    ("delete", ActionKind::DeleteOutside),
    ("deletes", ActionKind::DeleteOutside),
    ("tools", ActionKind::OtherTools),
];

/// The choices, as shown and as typed after `/approvals` (in any case); none is Default.
const CHOICES: &[(&str, Option<Approval>)] =
    &[("Default", None), ("Allow", Some(Approval::Allow)), ("Ask", Some(Approval::Ask)), ("Refuse", Some(Approval::Refuse))];

fn label(kind: ActionKind) -> &'static str {
    LABELS.iter().find(|(k, _)| *k == kind).map_or("", |(_, l)| l)
}

fn choice_label(choice: Option<Approval>) -> &'static str {
    CHOICES.iter().find(|(_, c)| *c == choice).map_or("", |(l, _)| l)
}

/// The kind a word after `/approvals` names: its own name or another word for it.
fn kind_named(word: &str) -> Option<ActionKind> {
    ActionKind::named(word).or_else(|| ALIASES.iter().find(|(w, _)| w.eq_ignore_ascii_case(word)).map(|(_, k)| *k))
}

/// The kinds' names, to say what can be typed: "web, commands, …".
fn kind_names() -> String {
    ACTION_KINDS.iter().map(|r| r.name).collect::<Vec<_>>().join(", ")
}

/// `/approvals <kind> <choice>` (in either order) when `text` is that command: the kind and the
/// choice (none: Default). `None`: it's another command or a message. An error says what to type,
/// and the text stays in the box to be fixed.
pub fn command_in(text: &str) -> Option<Result<(ActionKind, Option<Approval>), String>> {
    let Typed::Command(Command::Approvals, rest) = slash::read(text) else { return None };
    let usage =
        || trf("After /approvals, type a kind and allow, ask, refuse or default, like /approvals publish ask. Kinds: {kinds}.", &[("kinds", &kind_names())]);
    let choice = |w: &str| CHOICES.iter().find(|(n, _)| n.eq_ignore_ascii_case(w)).map(|(_, c)| *c);
    let words: Vec<&str> = rest.split_whitespace().collect();
    let [a, b] = words.as_slice() else { return Some(Err(usage())) };
    let (word, picked) = match (choice(a), choice(b)) {
        (Some(c), None) => (*b, c),
        (None, Some(c)) => (*a, c),
        _ => return Some(Err(usage())),
    };
    Some(match kind_named(word) {
        Some(kind) => Ok((kind, picked)),
        None => Err(trf("There's no kind called {name}. Kinds: {kinds}.", &[("name", word), ("kinds", &kind_names())])),
    })
}

impl CraftApp {
    /// Choose what one kind of the builder's actions gets in this project. Shown at once; saved by
    /// the tool, and from the builder's next action.
    pub fn set_approval(&mut self, root: &Path, kind: ActionKind, choice: Option<Approval>) {
        if let Some(ws) = self.workspace.as_mut().filter(|w| w.root == root) {
            match choice {
                Some(a) => ws.manifest.approvals.insert(kind, a),
                None => ws.manifest.approvals.remove(&kind),
            };
        }
        let mode = choice.map_or(json!("default"), |a| json!(a));
        self.act("project_approvals_set", json!({"project": root, "kind": kind, "mode": mode}), tr("Approvals"));
    }

    /// The tool saved a choice (or couldn't).
    pub(crate) fn approval_set(&mut self, result: Result<Value, ToolError>) {
        match result {
            Ok(v) => {
                // What was saved (the person's other changes on disk come along).
                if let Some(ws) = self.workspace.as_mut().filter(|w| v["project"].as_str().is_some_and(|p| w.root == Path::new(p))) {
                    let _ = ws.reload();
                }
                let set = &v["set"];
                let Some(kind) = set["kind"].as_str().and_then(ActionKind::named) else { return };
                let chosen: Option<Approval> = serde_json::from_value(set["chosen"].clone()).ok();
                let gets: Option<Approval> = serde_json::from_value(set["gets"].clone()).ok();
                let choice = match chosen {
                    Some(c) => tr(choice_label(Some(c))),
                    // Default: say what that is now.
                    None => format!("{} ({})", tr(choice_label(None)), gets.map(|g| tr(choice_label(Some(g)))).unwrap_or_default()),
                };
                self.toast(trf("In this project, {kind}: {choice}.", &[("kind", &tr(label(kind))), ("choice", &choice)]), false);
            }
            Err(e) => {
                // The menu showed the choice before it was saved: show what's really kept again.
                if let Some(ws) = self.workspace.as_mut() {
                    let _ = ws.reload();
                }
                self.toast(format!("{} {}", tr("Couldn't change the approvals:"), e.for_people()), true);
            }
        }
    }
}

/// The menu's id, named so tests (and anything else) can tell whether it's open.
pub(crate) fn menu_id() -> egui::Id {
    egui::Id::unique("project-approvals")
}

/// The menu's name: "Approvals", and how many kinds are off Default when any are, so the row says
/// it without being opened.
pub(crate) fn menu_name(chosen: &BTreeMap<ActionKind, Approval>) -> String {
    match chosen.len() {
        0 => tr("Approvals"),
        n => trf("Approvals: {n} changed", &[("n", &n.to_string())]),
    }
}

/// What the menu is for.
fn menu_tip() -> String {
    tr("What the builder may do without asking you, in this project.")
}

/// How many kinds are off Default, as a state: "3 changed", or "Defaults".
pub(crate) fn state(chosen: &BTreeMap<ActionKind, Approval>) -> Mark {
    match chosen.len() {
        0 => Mark::new(Tone::Plain, None, tr("Defaults")),
        n => Mark::new(Tone::Set, Some(Meaning::Change.icon()), trf("{n} changed", &[("n", &n.to_string())])),
    }
}

/// A choice as its colour, its icon and its word.
fn choice_mark(choice: Approval) -> Mark {
    let (tone, icon) = match choice {
        Approval::Allow => (Tone::Good, Meaning::Passed),
        Approval::Ask => (Tone::Careful, Meaning::Question),
        Approval::Refuse => (Tone::Bad, Meaning::Failed),
    };
    Mark::new(tone, Some(icon.icon()), tr(choice_label(Some(choice))))
}

/// What a kind left on Default gets now, as its colour, its icon and its words: "now: Refuse".
fn default_mark(kind: ActionKind, auto_mode: bool) -> Mark {
    let mark = choice_mark(kind.default_in(auto_mode));
    Mark { words: trf("now: {choice}", &[("choice", &mark.words)]), ..mark }
}

/// What Default means now, with Auto mode on or off.
fn default_note(auto_mode: bool) -> String {
    if auto_mode {
        tr("Auto mode is on: on Default, what can be undone goes ahead and the rest is refused without asking you. You can turn it off in Settings.")
    } else {
        tr("Auto mode is off: on Default, the builder asks you first, except to read the web. You can turn it on in Settings.")
    }
}

/// The menu's tooltip: how many kinds are off Default, what it is for, the kinds on Default that
/// are refused or asked about now, each kind off Default with its choice, and how to change one.
pub(crate) fn tip(chosen: &BTreeMap<ActionKind, Approval>, auto_mode: bool) -> Tip {
    let now = state(chosen);
    let mut tip = Tip::titled(tr("Approvals")).state(now.tone, now.icon, now.words).body(&menu_tip());
    let on_default = |gets: Approval| {
        let kinds = ACTION_KINDS.iter().map(|row| row.kind).filter(|k| !chosen.contains_key(k) && k.default_in(auto_mode) == gets);
        kinds.map(|k| tr(label(k))).collect::<Vec<_>>().join(", ")
    };
    let (refused, asked) = (on_default(Approval::Refuse), on_default(Approval::Ask));
    if !refused.is_empty() {
        tip = tip.part(tr("Refused by default now"), refused);
    }
    if !asked.is_empty() {
        tip = tip.part(tr("Asked about by default now"), asked);
    }
    // In the menu's order.
    let changed = ACTION_KINDS.iter().filter_map(|row| chosen.get(&row.kind).map(|c| (row.kind, *c)));
    changed
        .fold(tip, |tip, (kind, choice)| tip.row_marked(tr(label(kind)), choice_mark(choice)))
        .note(tr("Click to change them, or type /approvals publish ask."))
}

/// In the prompt box's bottom row: a menu with one row per kind of action and what it gets in this
/// project, under `anchor` while it's open. `toggle` opens or closes it; it otherwise stays as it
/// is. Returns the kind and the choice picked in it.
pub(crate) fn menu(anchor: &egui::Response, chosen: &BTreeMap<ActionKind, Approval>, auto_mode: bool, toggle: bool) -> Option<(ActionKind, Option<Approval>)> {
    let mut picked = None;
    let popup = egui::Popup::from_response(anchor).id(menu_id()).open_memory(toggle.then_some(egui::SetOpenCommand::Toggle));
    popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        // A form, not a list of menu rows: it gets a form's room from the popup's edge.
        egui::Frame::new().inner_margin(theme::pad::TIGHT).show(ui, |ui| {
            // Never past the window, with the popup's own edges: a low one scrolls.
            let room = ui.ctx().content_rect().size() - egui::Vec2::splat(theme::space::XXL + theme::space::SM);
            egui::ScrollArea::vertical().max_height(room.y).show(ui, |ui| picked = menu_rows(ui, chosen, auto_mode, room.x - theme::SCROLL_ROOM));
        });
    });
    picked
}

/// The menu's rows, at most `room` wide: each kind of action with its choice and, on Default, what
/// that gives now; then what Default means. With no room for all three side by side, the kind and
/// what Default gives are over the choice. Returns what was picked.
fn menu_rows(ui: &mut egui::Ui, chosen: &BTreeMap<ActionKind, Approval>, auto_mode: bool, room: f32) -> Option<(ActionKind, Option<Approval>)> {
    let t = Tokens::get(ui.ctx());
    let names: Vec<&str> = CHOICES.iter().map(|(n, _)| *n).collect();
    let gap = egui::vec2(theme::space::MD, theme::space::XS + theme::space::XXS);
    let wide = |ui: &egui::Ui, words: &str| widgets::label_galley(ui, words, theme::SMALL, t.text).size().x;
    let kinds = ACTION_KINDS.iter().map(|r| wide(ui, &tr(label(r.kind)))).fold(0.0, f32::max);
    // Room for every mark, so the menu keeps its width as choices change.
    let marks = ACTION_KINDS.iter().flat_map(|r| [true, false].map(|auto| wide(ui, &default_mark(r.kind, auto).words))).fold(0.0, f32::max);
    let marks = marks + theme::icon::SM + theme::space::XS;
    let switch = widgets::segmented_width(ui, &names, theme::ControlSize::Small);
    let side_by_side = kinds + switch + marks + 2.0 * gap.x <= room;
    let width = if side_by_side { kinds + switch + marks + 2.0 * gap.x } else { switch.max(kinds + marks + gap.x).min(room) };
    ui.set_width(width);
    let mut picked = None;
    let kind_label = |ui: &mut egui::Ui, kind: ActionKind| ui.label(RichText::new(tr(label(kind))).size(theme::SMALL));
    // What Default gives a row that is on it; a row with a choice of its own shows that already.
    let default_gives = |ui: &mut egui::Ui, kind: ActionKind| {
        if !chosen.contains_key(&kind) {
            mark_shown(ui, &default_mark(kind, auto_mode), &t);
        }
    };
    let mut choose = |ui: &mut egui::Ui, kind: ActionKind, name: &str| {
        let now = chosen.get(&kind).copied();
        let sel = CHOICES.iter().position(|(_, c)| *c == now).unwrap_or(0);
        let gets = kind.default_in(auto_mode);
        let about = match now {
            None => trf("{kind}: Default is {choice} now", &[("kind", &tr(label(kind))), ("choice", &tr(choice_label(Some(gets))))]),
            Some(_) => trf("{who}: {what}", &[("who", &tr(label(kind))), ("what", &tr(choice_label(now)))]),
        };
        // Keep the row's controls keyed to its action.
        ui.push_id(name, |ui| {
            if let Some(c) = widgets::segmented_about(ui, &names, sel, theme::ControlSize::Small, &about).and_then(|i| CHOICES.get(i)) {
                picked = Some((kind, c.1));
            }
        });
    };
    if side_by_side {
        egui::Grid::new("approvals").num_columns(3).spacing(gap).show(ui, |ui| {
            for row in ACTION_KINDS {
                kind_label(ui, row.kind);
                choose(ui, row.kind, row.name);
                default_gives(ui, row.kind);
                ui.end_row();
            }
        });
    } else {
        for row in ACTION_KINDS {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = gap.x;
                kind_label(ui, row.kind);
                default_gives(ui, row.kind);
            });
            choose(ui, row.kind, row.name);
            ui.add_space(theme::space::XS);
        }
    }
    ui.add_space(theme::space::XS);
    let note = RichText::new(default_note(auto_mode)).size(theme::SMALL).line_height(Some(theme::leading(theme::SMALL))).color(t.text_faint);
    ui.add(egui::Label::new(note).wrap());
    picked
}

/// A mark in a row: its icon, then its words, in its colour.
fn mark_shown(ui: &mut egui::Ui, mark: &Mark, t: &Tokens) {
    let ink = mark.tone.colours(t).0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::XS;
        if let Some(icon) = mark.icon {
            icons::show(ui, icon, theme::icon::SM, ink);
        }
        ui.label(RichText::new(&mark.words).size(theme::SMALL).color(ink));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approvals_takes_a_kind_and_a_choice_in_either_order() {
        assert_eq!(command_in("/approvals publish ask"), Some(Ok((ActionKind::Publish, Some(Approval::Ask)))));
        assert_eq!(command_in("/approvals allow push"), Some(Ok((ActionKind::Publish, Some(Approval::Allow)))));
        assert_eq!(command_in("  /APPROVALS Web Refuse "), Some(Ok((ActionKind::Web, Some(Approval::Refuse)))));
        assert_eq!(command_in("/approvals outside_files default"), Some(Ok((ActionKind::OutsideFiles, None))));
        assert_eq!(command_in("/approvals fetch allow"), Some(Ok((ActionKind::Web, Some(Approval::Allow)))));
    }

    #[test]
    fn approvals_says_what_to_type_when_it_cant_read_it() {
        for wrong in ["/approvals", "/approvals publish", "/approvals allow ask", "/approvals publish ask now"] {
            let why = command_in(wrong).unwrap().unwrap_err();
            assert!(why.contains("/approvals publish ask") && why.contains("delete_outside"), "{wrong}: {why}");
        }
        let why = command_in("/approvals everything allow").unwrap().unwrap_err();
        assert!(why.contains("everything"), "{why}");
    }

    #[test]
    fn other_text_isnt_this_command() {
        for other in ["/btw may it push?", "push it to github", "/approve publish allow"] {
            assert_eq!(command_in(other), None, "{other}");
        }
    }

    /// A kind the person chose for isn't listed under what Default does, and the rest are listed
    /// under what it does with Auto mode as it is.
    #[test]
    fn the_tooltip_lists_what_default_refuses_and_asks_about() {
        let chosen = BTreeMap::from([(ActionKind::Publish, Approval::Allow)]);
        let line = |auto: bool, lead: &str| tip(&chosen, auto).details().lines().find(|l| l.starts_with(lead)).map(str::to_string);
        for auto in [true, false] {
            for (lead, gets) in [("Refused by default", Approval::Refuse), ("Asked about by default", Approval::Ask)] {
                let line = line(auto, lead).unwrap_or_default();
                for row in ACTION_KINDS {
                    let listed = row.kind != ActionKind::Publish && row.kind.default_in(auto) == gets;
                    assert_eq!(line.contains(label(row.kind)), listed, "Auto mode {auto}, {}: {line}", row.name);
                }
            }
        }
    }

    #[test]
    fn every_kind_has_a_label() {
        for row in ACTION_KINDS {
            assert!(!label(row.kind).is_empty(), "{}", row.name);
        }
    }
}
