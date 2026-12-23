//! Starred messages (R2.14, Advanced mode): a star on what the person or the builder said, to find
//! it again in the outline (`crate::outline`). The stars are the engine's (`workspace::stars`),
//! kept in the project, so they outlive the app and the CLI and MCP change the same ones
//! (`project_star_add`, `project_star_remove`, `project_stars_list`).
//!
//! Not the sidebar's pinned builds: a pin keeps a copy of a build to open; a star marks a message.
//! They have their own words and their own icon so the two are never confused.
//!
//! Each message's star button shows while the pointer is over the message or the button has the
//! keyboard, and always on a starred message, where it is the mark. "Star this message" and
//! "Unstar this message" act on the message the keyboard is in.

use crate::CraftApp;
use crate::i18n::tr;
use crate::theme::{self, ControlSize, Tokens};
use craft_anything_ai::rebuild::feed::FeedId;
use craft_anything_engine::evidence::ToolError;
use craft_anything_engine::tools::star_tools::{ADD_TOOL, REMOVE_TOOL};
use craft_anything_engine::workspace::stars;
use egui::{Rect, Ui, Vec2};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The side of a message's star button: as its copy button.
pub const SIDE: f32 = ControlSize::Small.height();

/// The app's view of every project's stars.
#[derive(Default)]
pub struct Stars {
    /// Each project's starred item numbers as last read, with the changes on their way applied,
    /// or why they couldn't be read.
    read: HashMap<PathBuf, Result<HashSet<u64>, String>>,
    /// Changes on their way, by job: the project, the item, and whether it is being starred.
    jobs: HashMap<u64, (PathBuf, u64, bool)>,
}

impl Stars {
    /// Read `root`'s stars again when they are next shown.
    pub fn forget(&mut self, root: &Path) {
        self.read.remove(root);
    }
}

/// `root`'s starred item numbers: read when they aren't known (a small file, as the follow-ups and
/// the rounds are read), with a change on its way shown already. Stars whose message is gone are
/// kept here; whoever shows them looks for the message.
pub fn of(app: &mut CraftApp, root: &Path) -> HashSet<u64> {
    let read =
        app.stars.read.entry(root.to_path_buf()).or_insert_with(|| stars::read(root).map(|s| s.iter().map(|s| s.id).collect()).map_err(|e| e.for_people()));
    read.clone().unwrap_or_default()
}

/// Why `root`'s stars couldn't be read, if they couldn't.
pub fn unreadable(app: &mut CraftApp, root: &Path) -> Option<String> {
    of(app, root);
    app.stars.read.get(root).and_then(|r| r.as_ref().err().cloned())
}

/// A message's star button at `at`, over the message `over`: shown while the pointer is over the
/// message or the button has the keyboard, and always on a starred message, where it is the mark
/// (an icon, the "starred" state screen readers hear, and the accent: never colour alone). It is
/// always laid out, so Tab reaches it. True when it was pressed.
pub fn button(ui: &mut Ui, over: Rect, at: egui::Pos2, starred: bool) -> bool {
    let at = Rect::from_min_size(at, Vec2::splat(SIDE));
    let mut slot = ui.new_child(egui::UiBuilder::new().max_rect(at));
    let shown = starred || ui.rect_contains_pointer(over.union(at)) || ui.memory(|m| m.has_focus(slot.next_auto_id()));
    if !shown {
        slot.set_opacity(0.0);
    }
    let name = if starred { tr("Unstar this message") } else { tr("Star this message") };
    let t = Tokens::get(slot.ctx());
    let (rect, resp) = slot.allocate_exact_size(Vec2::splat(SIDE), egui::Sense::click());
    let h = crate::widgets::hover_t(&slot, &resp);
    let fill = if starred { t.accent_soft } else { theme::mix(egui::Color32::TRANSPARENT, t.hover, h) };
    slot.painter().rect_filled(rect, t.radius_sm, fill);
    let tint = if starred { t.accent_ink } else { theme::mix(t.icon, t.text, h) };
    crate::icons::paint(&slot, rect, crate::icons::Meaning::Star.icon(), theme::icon::SM, tint);
    crate::widgets::focus_ring(&slot, &resp, rect);
    // A toggle keeps one name; its state says whether it is on.
    let label = tr("Star");
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, starred, &label));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&name);
    resp.clicked()
}

/// "Star or unstar this message": on the message the keyboard is in, or says why it can't.
pub fn star_focused(app: &mut CraftApp) {
    if app.beginner() {
        return app.toast(tr("Stars are part of Advanced mode. Switch to Advanced at the top of the window to use them."), true);
    }
    let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) else { return };
    let Some(id) = app.outline.focused.as_ref().filter(|(r, _)| *r == root).map(|(_, id)| id.clone()) else {
        return app.toast(tr("Move the keyboard to a message first, then star it."), true);
    };
    let starrable = app
        .state
        .feed
        .position(&id)
        .and_then(|i| app.state.feed.get(i))
        .is_some_and(|item| matches!(item, crate::state::FeedItem::User(_) | crate::state::FeedItem::Agent { .. }));
    if !starrable {
        return app.toast(tr("Only a message can be starred: move the keyboard to one of yours or the builder's."), true);
    }
    let on = id.number().is_some_and(|n| of(app, &root).contains(&n));
    app.set_star(&id, !on);
}

impl CraftApp {
    /// Star the open project's message `id` (`star`), or take its star off.
    /// Shown at once; said through the live region once it is saved, and put back with the reason
    /// if it couldn't be.
    pub fn set_star(&mut self, id: &FeedId, star: bool) {
        let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) else { return };
        let Some(n) = id.number() else {
            return self.toast(tr("This message isn't saved yet, so it can't be starred. Try again once the build has saved it."), true);
        };
        if let Some(why) = unreadable(self, &root) {
            return self.toast(why, true);
        }
        let (tool, title) = if star { (ADD_TOOL, tr("Star this message")) } else { (REMOVE_TOOL, tr("Unstar this message")) };
        let job = self.act(tool, json!({"project": root, "id": n}), title);
        if let Some(Ok(set)) = self.stars.read.get_mut(&root) {
            if star {
                set.insert(n);
            } else {
                set.remove(&n);
            }
        }
        self.stars.jobs.insert(job, (root, n, star));
    }

    /// A star tool finished: say what changed, or put the star back as it was and say why.
    pub(crate) fn star_done(&mut self, job: u64, params: &Value, result: Result<Value, ToolError>) {
        let Some((root, _, star)) = self.stars.jobs.remove(&job) else {
            if let Some(root) = params.get("project").and_then(Value::as_str) {
                self.stars.forget(Path::new(root));
            }
            return;
        };
        // Read again from the file, which another window may have changed too.
        self.stars.forget(&root);
        match result {
            Ok(_) => crate::keys::say(self, tr(if star { "Starred." } else { "Star removed." })),
            Err(e) => {
                let lead = tr(if star { "It wasn't starred." } else { "Its star wasn't removed." });
                self.toast(format!("{lead} {}", e.for_people()), true);
            }
        }
    }
}
