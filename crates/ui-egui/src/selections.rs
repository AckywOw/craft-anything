//! Saved selections (R2.14): messages of a project's conversation kept together under a name, in
//! the side panel's Saved tab ([`tab`]) under the starred messages (`crate::stars`). They are the
//! engine's (`workspace::selections`), kept in the project, so they outlive the app and the CLI and
//! MCP work on the same ones (`project_selections_list` and the tools beside it). Messages are
//! picked in `crate::selecting`; a selection opens in a window of its own
//! (`crate::message_window`).

use crate::i18n::{tr, trf};
use crate::icons::{self, Meaning};
use crate::state::{Feed, Modal, SideTab};
use crate::theme::{self, ControlSize, Tokens};
use crate::tooltip::{Hover as _, Tip};
use crate::{CraftApp, feed_view, message_actions, selecting, widgets};
use craft_anything_engine::evidence::ToolError;
use craft_anything_engine::tools::selection_tools::{EDIT_TOOL, REMOVE_TOOL, SAVE_TOOL};
use craft_anything_engine::workspace::Workspace;
use craft_anything_engine::workspace::selections::{self, MAX_NAME_CHARS, Selection};
use egui::{Id, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The app's view of every project's saved selections.
#[derive(Default)]
pub struct Selections {
    /// Each project's selections as last read, or why they couldn't be read.
    read: HashMap<PathBuf, Result<Arc<Vec<Selection>>, String>>,
    /// Changes on their way, by job.
    jobs: HashMap<u64, (PathBuf, Change)>,
    /// The frame the Saved tab was last drawn in.
    drawn: Option<u64>,
    /// Where the keyboard goes once the dialog about a selection is gone, however it is closed: the
    /// row's button that opened it, or what `remove_modal` says instead ([`give_back`]).
    back: Option<Id>,
}

/// A change on its way.
enum Change {
    Save,
    Update,
    Rename,
    Remove,
}

impl Selections {
    /// Read `root`'s selections again when they are next shown.
    pub fn forget(&mut self, root: &Path) {
        self.read.remove(root);
    }
}

/// `root`'s selections as saved, or why they can't be read: read when they aren't known (a small
/// file, as the stars are). Messages that are gone are kept here; whoever shows them looks for each.
pub fn of(app: &mut CraftApp, root: &Path) -> Result<Arc<Vec<Selection>>, String> {
    let read = app.selections.read.entry(root.to_path_buf());
    read.or_insert_with(|| selections::read(root).map(Arc::new).map_err(|e| e.for_people())).clone()
}

/// `root`'s saved selection `id`, as [`of`] has it.
pub(crate) fn find(app: &mut CraftApp, root: &Path, id: u32) -> Option<Selection> {
    of(app, root).ok()?.iter().find(|s| s.id == id).cloned()
}

/// Read `root`'s stars and selections again when they are next shown: a build, the CLI or an agent
/// may have changed them while the project was open.
pub(crate) fn read_again(app: &mut CraftApp, root: &Path) {
    app.stars.read_again(root);
    app.selections.forget(root);
}

/// The dialog about a selection is gone: the keyboard goes back to what opened it.
pub(crate) fn give_back(app: &mut CraftApp, ctx: &egui::Context) {
    if let Some(to) = app.selections.back.take() {
        ctx.memory_mut(|m| m.request_focus(to));
    }
}

/// "1 message", "{n} messages".
pub(crate) fn messages_words(n: usize) -> String {
    if n == 1 { tr("1 message") } else { trf("{n} messages", &[("n", &n.to_string())]) }
}

/// The builder's name in `ws`'s conversation.
pub(crate) fn builder_name(app: &CraftApp, ws: &Workspace) -> String {
    app.resolve_builder(ws.manifest.builder.as_deref()).unwrap_or_else(|| tr("The builder"))
}

/// The messages of `feed` in `wanted`, each under who said it, as they are copied.
pub(crate) fn as_text(feed: &Feed, wanted: &HashSet<u64>, builder: &str) -> String {
    let said = selections::parts(feed, wanted).into_iter().filter_map(|part| {
        let who = match feed_view::speaker_of(part.entry.item, builder)? {
            feed_view::Speaker::You => tr("You"),
            feed_view::Speaker::Builder(name) => name.to_string(),
        };
        Some(format!("{who}:\n{}", message_actions::words(part.entry.item)?))
    });
    said.collect::<Vec<_>>().join("\n\n")
}

// ---- the Saved tab ------------------------------------------------------------------------------

/// The side panel's Saved tab: the starred messages, then the saved selections, read again each
/// time the tab is opened.
pub fn tab(app: &mut CraftApp, ui: &mut Ui, ws: &Workspace) {
    let frame = ui.ctx().cumulative_frame_nr();
    if app.selections.drawn.replace(frame).is_none_or(|last| last + 1 < frame) {
        read_again(app, &ws.root);
    }
    section(ui, "Starred messages");
    crate::stars::show(app, ui, ws);
    ui.add_space(theme::space::XL);
    section(ui, "Selections");
    list(app, ui, ws);
}

fn section(ui: &mut Ui, name: &str) {
    let resp = ui.add(egui::Label::new(theme::heading(tr(name), theme::BODY)).selectable(false));
    ui.ctx().accesskit_node_builder(resp.id, |n| {
        n.set_role(egui::accesskit::Role::Heading);
        n.set_level(2);
        n.set_label(tr(name));
    });
    ui.add_space(theme::space::XS);
}

fn row_id(root: &Path, id: u32) -> Id {
    Id::unique(("selection-row", root, id))
}

/// What was pressed among the selections.
enum Pressed {
    Open,
    Show,
    Rename,
    Remove,
}

/// The saved selections, the newest first: choosing one opens it in a window of its own; its three
/// buttons tick its messages in the conversation, rename it and remove it.
fn list(app: &mut CraftApp, ui: &mut Ui, ws: &Workspace) {
    let t = Tokens::get(ui.ctx());
    let saved = match of(app, &ws.root) {
        Ok(saved) => saved,
        Err(why) => {
            let lead = tr("Selections couldn't be read:");
            crate::notice::Notice::warning(&format!("{lead} {why}")).show(ui);
            return;
        }
    };
    if saved.is_empty() {
        let keys = crate::commands::keys(ui.ctx(), crate::palette::AppCommand::SelectMessages).unwrap_or_default();
        let how = trf(
            "None saved yet. Point at a message and press Select this message, or press {keys}; tick the messages you want, then save them under a name to open again here.",
            &[("keys", &keys)],
        );
        ui.add(egui::Label::new(RichText::new(how).color(t.text_dim)).wrap());
        return;
    }
    let reading = crate::project::reading_conversation(app, &ws.root);
    let here: HashSet<u64> = app.state.feed.entries().filter(|e| message_actions::is_kept(e.item, &e.id)).filter_map(|e| e.id.number()).collect();
    let mut pressed = None;
    let list = ui.scope_builder(egui::UiBuilder::new().id_salt("selection-list"), |ui| {
        ui.spacing_mut().item_spacing.y = theme::space::XS;
        for s in saved.iter().rev() {
            // While the conversation is still being read, none is said to be gone.
            let left = if reading { s.messages.len() } else { s.messages.iter().filter(|n| here.contains(n)).count() };
            if let Some(p) = row(ui, row_id(&ws.root, s.id), s, left, &t) {
                pressed = Some((s, p));
            }
        }
        ui.unique_id()
    });
    let r = list.response.rect;
    ui.ctx().accesskit_node_builder(list.inner, |node| {
        node.set_role(egui::accesskit::Role::List);
        node.set_label(tr("Selections"));
        node.set_bounds(egui::accesskit::Rect { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() });
    });
    let Some((s, p)) = pressed else { return };
    let (dialog, button) = match p {
        Pressed::Open => return crate::message_window::open_saved(app, ui.ctx(), s.id),
        Pressed::Show => return selecting::show_saved(app, ui.ctx(), ws, s.id),
        Pressed::Rename => {
            app.state.rename_input.clone_from(&s.name);
            (Modal::SelectionRename(ws.root.clone(), s.id), "rename")
        }
        Pressed::Remove => (Modal::SelectionRemove(ws.root.clone(), s.id), "remove"),
    };
    app.selections.back = Some(row_id(&ws.root, s.id).with(button));
    app.state.modal = Some(dialog);
}

/// One row: its name with the three buttons, then how many messages, when it was saved, and who
/// saved it when that was an AI. `left`: how many of its messages are still in the conversation.
fn row(ui: &mut Ui, id: Id, s: &Selection, left: usize, t: &Tokens) -> Option<Pressed> {
    let side = ControlSize::Small.height();
    let (pad, gap) = (theme::space::SM, theme::space::XXS);
    let width = ui.available_width();
    let inner = (width - 2.0 * pad).max(1.0);
    let mut facts = Vec::new();
    if left > 0 {
        facts.push(messages_words(left));
    }
    match s.messages.len() - left {
        0 if left > 0 => {}
        0 => facts.push(tr("Its messages are no longer in the conversation.")),
        _ if left == 0 => facts.push(tr("Its messages are no longer in the conversation.")),
        gone => facts.push(trf("{n} no longer in the conversation", &[("n", &gone.to_string())])),
    }
    facts.push(crate::make::ago(s.saved_ms));
    if !s.added_by.is_person() {
        facts.push(tr("saved by an AI"));
    }
    let facts = facts.join(" · ");
    let under = egui::text::LayoutJob::simple(facts.clone(), egui::FontId::proportional(theme::CAPTION), t.text_dim, inner);
    let under = ui.fonts_mut(|f| f.layout_job(under));
    let (_, rect) = ui.allocate_space(vec2(width, pad + side + gap + under.size().y + pad));
    let resp = ui.interact(rect, id, Sense::click());
    widgets::list_row_look(ui, &resp, rect, false);
    let top = Rect::from_min_size(rect.min + Vec2::splat(pad), vec2(inner, side));
    let button = |i: usize| Rect::from_min_size(pos2(top.right() - side - i as f32 * (side + gap), top.top()), Vec2::splat(side));
    let mut name = egui::text::LayoutJob::simple_singleline(s.name.clone(), theme::medium(theme::SMALL), t.text);
    name.wrap = egui::text::TextWrapping::truncate_at_width((button(2).left() - theme::space::XS - top.left()).max(1.0));
    let name = ui.fonts_mut(|f| f.layout_job(name));
    let cut = name.elided;
    ui.painter().galley(pos2(top.left(), top.center().y - name.size().y / 2.0), name, t.text);
    ui.painter().galley(pos2(top.left(), top.bottom() + gap), under, t.text_dim);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, trf("{name}, {what}", &[("name", &s.name), ("what", &facts)])));
    let does = tr("Open in its own window");
    let tip = if cut { Tip::titled(s.name.as_str()).note(does) } else { Tip::titled(does) };
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).tip(tip);
    let (show_id, icon) = (id.with("show"), Meaning::InPlace.icon());
    let show = if left > 0 {
        icons::button_at(ui, button(2), show_id, icon, "Show in the conversation, to change it").clicked()
    } else {
        icons::off_button_at(
            ui,
            button(2),
            show_id,
            icon,
            &tr("Show in the conversation, to change it"),
            &tr("Its messages are no longer in the conversation."),
        );
        false
    };
    let rename = icons::button_at(ui, button(1), id.with("rename"), "pencil", "Rename this selection…");
    let remove = icons::button_at(ui, button(0), id.with("remove"), Meaning::Delete.icon(), "Remove this selection…");
    if show {
        Some(Pressed::Show)
    } else if rename.clicked() {
        Some(Pressed::Rename)
    } else if remove.clicked() {
        Some(Pressed::Remove)
    } else {
        resp.clicked().then_some(Pressed::Open)
    }
}

// ---- dialogs ------------------------------------------------------------------------------------

/// Set once the name's field had the keyboard since its dialog opened; `home::modals` forgets it
/// when no dialog is open.
pub(crate) fn name_focused_id() -> Id {
    Id::unique("selection-name-focused")
}

/// The field for a selection's name, ready to type in as the dialog opens and no trap for Tab.
/// Returns the name if it can be saved, and whether Enter was pressed; says why when it is too
/// long.
pub(crate) fn name_field(app: &mut CraftApp, ui: &mut Ui) -> (Option<String>, bool) {
    let t = Tokens::get(ui.ctx());
    let r = ui.add(egui::TextEdit::singleline(&mut app.state.rename_input).desired_width(f32::INFINITY).frame(widgets::text_field_frame(&t)));
    widgets::named(r.clone(), "Selection name");
    if !ui.data(|d| d.get_temp::<bool>(name_focused_id()).unwrap_or(false)) {
        r.request_focus();
        ui.data_mut(|d| d.insert_temp(name_focused_id(), true));
    }
    let name = app.state.rename_input.trim();
    let long = name.chars().count();
    if long > MAX_NAME_CHARS {
        ui.add_space(theme::space::XS);
        let why = trf("The name is too long: {n} characters of at most {most}.", &[("n", &long.to_string()), ("most", &MAX_NAME_CHARS.to_string())]);
        ui.add(egui::Label::new(RichText::new(why).color(t.danger).size(theme::SMALL)).wrap());
    }
    let ok = !name.is_empty() && long <= MAX_NAME_CHARS && !name.chars().any(char::is_control);
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    (ok.then(|| name.to_string()), enter)
}

pub fn rename_modal(app: &mut CraftApp, ui: &mut Ui, root: &Path, id: u32, close: &mut bool) {
    ui.label(theme::heading(tr("Rename the selection"), theme::SECTION));
    ui.add_space(theme::space::SM);
    let (name, enter) = name_field(app, ui);
    ui.add_space(theme::space::MD);
    ui.horizontal(|ui| {
        let go = widgets::primary_icon(ui, None, "Rename", name.is_some()).clicked() || enter;
        if let Some(name) = name.filter(|_| go) {
            let job = app.act(EDIT_TOOL, json!({"project": root, "id": id, "name": name}), tr("Rename the selection"));
            app.selections.jobs.insert(job, (root.to_path_buf(), Change::Rename));
            *close = true;
        }
        *close |= widgets::secondary(ui, None, "Cancel").clicked();
    });
}

pub fn remove_modal(app: &mut CraftApp, ui: &mut Ui, root: &Path, id: u32, close: &mut bool) {
    let t = Tokens::get(ui.ctx());
    // Without its row, the keyboard goes to the tab it was in.
    let tab = crate::project_side::tab_focus_id(SideTab::Saved);
    let Some(name) = find(app, root, id).map(|s| s.name) else {
        app.selections.back = Some(tab);
        *close = true;
        return;
    };
    ui.label(theme::heading(trf("Remove {name}?", &[("name", &name)]), theme::SECTION));
    ui.add_space(theme::space::SM);
    let what = tr("Only the selection goes; its messages stay in the conversation. This can't be undone.");
    ui.add(egui::Label::new(RichText::new(what).color(t.text_dim)).wrap());
    ui.add_space(theme::space::MD);
    ui.horizontal(|ui| {
        if widgets::danger(ui, Some(Meaning::Delete.icon()), "Remove the selection").clicked() {
            let job = app.act(REMOVE_TOOL, json!({"project": root, "id": id}), tr("Remove the selection"));
            app.selections.jobs.insert(job, (root.to_path_buf(), Change::Remove));
            app.selections.back = Some(tab);
            *close = true;
        }
        *close |= widgets::primary(ui, "Keep it").clicked();
    });
}

impl CraftApp {
    /// Save `messages` of `root`'s conversation as `name`: a new selection, or in place of what
    /// selection `update` has. What came of it is said once the tool is done. Returns its job.
    pub(crate) fn save_selection(&mut self, root: PathBuf, update: Option<u32>, name: String, messages: Vec<u64>) -> u64 {
        let title = tr("Save selection");
        let (job, change) = match update {
            Some(id) => (self.act(EDIT_TOOL, json!({"project": root, "id": id, "name": name, "messages": messages}), title), Change::Update),
            None => (self.act(SAVE_TOOL, json!({"project": root, "name": name, "messages": messages}), title), Change::Save),
        };
        self.selections.jobs.insert(job, (root, change));
        job
    }

    /// A selection tool finished: say what changed, or why it couldn't be. The messages stay
    /// selected when they weren't saved.
    pub(crate) fn selection_done(&mut self, job: u64, params: &Value, result: Result<Value, ToolError>) {
        let known = self.selections.jobs.remove(&job);
        // Read again from the file, which another window may have changed too.
        if let Some(root) = params.get("project").and_then(Value::as_str) {
            self.selections.forget(Path::new(root));
        }
        let Some((root, change)) = known else { return };
        self.selections.forget(&root);
        selecting::save_done(self, job, result.is_ok());
        match result {
            Ok(v) => {
                let name = v.pointer("/selection/name").and_then(Value::as_str).unwrap_or_default();
                let words = match change {
                    Change::Save => trf("Saved {name}. It's in the side panel, under Saved.", &[("name", name)]),
                    Change::Update => trf("Updated {name}.", &[("name", name)]),
                    Change::Rename => trf("Renamed to {name}.", &[("name", name)]),
                    Change::Remove => tr("Selection removed."),
                };
                self.toast(words, false);
            }
            Err(e) => {
                let lead = match change {
                    Change::Save => tr("The selection wasn't saved."),
                    Change::Update | Change::Rename => tr("The selection wasn't changed."),
                    Change::Remove => tr("The selection wasn't removed."),
                };
                self.toast(format!("{lead} {}", e.for_people()), true);
            }
        }
    }
}
