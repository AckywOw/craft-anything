//! What can be done with one message of a project's conversation (R2.14): copy it, open it in a
//! window of its own (`crate::message_window`), start selecting messages with it
//! (`crate::selecting`) and star it (`crate::stars`), as one row of icon buttons for each of the
//! person's and the builder's messages, in both modes. While messages are being selected, each has a
//! checkbox in the column on the conversation's left (`crate::selecting`), and the row keeps the
//! room of its Select button empty.
//!
//! The row shows while the pointer is over the message or one of its buttons has the keyboard; a
//! starred message always shows its star, as its mark. Its room is kept whether it shows or not,
//! so nothing moves when it appears and it never covers a word: beside the message, or, in a
//! column too narrow for that, on the line over it. Each action is also a command that acts on the
//! message the keyboard is in ([`focused`]).

use crate::i18n::{tr, trf};
use crate::icons::{self, Meaning};
use crate::state::{Feed, FeedItem};
use crate::theme::{self, ControlSize};
use crate::tooltip::{Hover as _, Tip};
use crate::{CraftApp, stars, widgets};
use craft_anything_ai::rebuild::feed::FeedId;
use egui::{Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2};
use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// One of the row's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Copy,
    /// Open the message in a window of its own.
    Window,
    /// Start selecting messages with this one.
    Select,
    /// Star the message, or take its star off.
    Star,
}

/// The row, left to right. The star is last: it is the mark a starred message keeps, against the
/// person's bubble or at the builder's right edge. Each action keeps its place when another can't
/// be used, and one more goes in as one more entry here (before the star).
const ROW: [Action; 4] = [Action::Copy, Action::Window, Action::Select, Action::Star];

/// The checkbox's own size, inside the square that takes its clicks.
const BOX: f32 = theme::icon::MD;
/// How many of a message's characters name its checkbox.
const NAME_CHARS: usize = 60;

const SIDE: f32 = ControlSize::Small.height();
const GAP: f32 = theme::space::XXS;

/// The narrowest column that keeps the row beside its messages; a narrower one needs its width for
/// words, and has the row on the line over each message.
const BESIDE_FROM: f32 = 420.0;

/// How wide the row is.
pub fn width() -> f32 {
    SIDE * ROW.len() as f32 + GAP * (ROW.len() - 1) as f32
}

/// Whether a column `column` wide has the row beside its messages, not over them.
pub fn beside(column: f32) -> bool {
    column >= BESIDE_FROM
}

/// The id of the actions of the message `id` in `root`'s conversation; each action's is under it.
pub(crate) fn row_id(root: &Path, id: &FeedId) -> Id {
    Id::unique(("feed-prose", root, id)).with("actions")
}

/// Whether `id` is one of the actions under `row` ([`row_id`]).
pub(crate) fn is_one(row: Id, id: Id) -> bool {
    ROW.iter().any(|action| row.with(action) == id)
}

/// The id of a message's Select button, and of its checkbox while messages are being selected, so
/// the keyboard stays with the message as one goes and the other comes.
pub(crate) fn select_id(root: &Path, id: &FeedId) -> Id {
    row_id(root, id).with(Action::Select)
}

/// A message's actions with their top left at `at`, for the message drawn at `over`. `starred`:
/// whether it is starred; `None` for a message that isn't saved or is still arriving, which can
/// only be copied. Every button is always laid out, so Tab reaches it. `selecting`: messages are
/// being selected, so the checkbox has the place of Select, whose room stays empty, and Tab goes
/// from one checkbox to the next, not through every action between them (their commands act on the
/// message whose checkbox has the keyboard). Returns the one pressed.
pub fn row(ui: &mut Ui, id: Id, over: Rect, at: Pos2, starred: Option<bool>, selecting: bool) -> Option<Action> {
    let area = Rect::from_min_size(at, Vec2::new(width(), SIDE));
    let focused = ui.memory(|m| m.focused());
    let shown = ui.rect_contains_pointer(over.union(area)) || (!selecting && ROW.iter().any(|a| focused == Some(id.with(a))));
    let sense = if selecting { Sense::CLICK } else { Sense::click() };
    let mut pressed = None;
    for (i, action) in ROW.into_iter().enumerate() {
        if (starred.is_none() && action != Action::Copy) || (selecting && action == Action::Select) {
            continue;
        }
        let rect = Rect::from_min_size(pos2(at.x + i as f32 * (SIDE + GAP), at.y), Vec2::splat(SIDE));
        // A child that takes no room and only draws what is shown.
        let mut slot = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        if !(shown || (action == Action::Star && starred == Some(true))) {
            slot.set_opacity(0.0);
        }
        let id = id.with(action);
        let mut button = |icon: Meaning, label: String, tip: Tip| icons::button_sensing(&mut slot, rect, id, sense, icon.icon(), &label, tip);
        let resp = match action {
            Action::Copy => button(Meaning::Copy, tr("Copy the message"), Tip::titled(tr("Copy the message"))),
            Action::Window => button(Meaning::OwnWindow, tr("Open in its own window"), Tip::titled(tr("Open in its own window"))),
            Action::Select => {
                let label = tr("Select this message");
                button(Meaning::Select, label.clone(), Tip::titled(label).command(crate::palette::AppCommand::SelectMessages))
            }
            Action::Star => stars::toggle_sensing(&mut slot, rect, id, sense, starred == Some(true)),
        };
        if resp.clicked() {
            pressed = Some(action);
        }
    }
    pressed
}

/// A checkbox as it is painted in the square `rect` that takes its clicks, `h` how far it is
/// pointed at: a box with a tick in it when `ticked`, never told by colour alone.
pub(crate) fn paint_checkbox(ui: &Ui, rect: Rect, ticked: bool, h: f32) -> Rect {
    let t = theme::Tokens::get(ui.ctx());
    let square = Rect::from_center_size(rect.center(), Vec2::splat(BOX));
    let (fill, edge) = if ticked { (t.accent, t.accent) } else { (theme::mix(t.field, t.hover, h), theme::mix(t.field_border, t.text, h)) };
    ui.painter().rect(square, t.r_sm(), fill, Stroke::new(1.5, edge), egui::StrokeKind::Inside);
    if ticked {
        icons::paint(ui, square, Meaning::Chosen.icon(), theme::icon::XS, t.on_accent);
    }
    square
}

/// A message's checkbox while messages are being selected, named after its `words`.
pub(crate) fn checkbox(ui: &mut Ui, rect: Rect, id: Id, ticked: bool, words: &str) -> egui::Response {
    let resp = ui.interact(rect, id, Sense::click());
    let h = widgets::hover_t(ui, &resp);
    let square = paint_checkbox(ui, rect, ticked, h);
    widgets::focus_ring(ui, &resp, square.expand(theme::space::XXS));
    resp.widget_info(|| {
        let name = trf("Select: {what}", &[("what", &stars::plain(words, NAME_CHARS))]);
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, ticked, name)
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).tip(tr("Shift+click selects every message up to this one"))
}

/// Whether `item` is something the person or the builder said, and is all there.
fn is_message(item: &FeedItem) -> bool {
    matches!(item, FeedItem::User(_) | FeedItem::Agent { streaming: false, .. })
}

/// Whether the item `id` can be starred and opened in its own window: a finished message that is
/// saved with the project.
pub fn is_kept(item: &FeedItem, id: &FeedId) -> bool {
    is_message(item) && id.number().is_some()
}

/// A message's words as the conversation shows them: the builder's without the lists it ends its
/// turn with, which the app reads. `None` for an item nobody said.
pub fn words(item: &FeedItem) -> Option<Cow<'_, str>> {
    match item {
        FeedItem::User(u) => Some(Cow::Borrowed(u.text())),
        FeedItem::Agent { text, .. } => Some(match craft_anything_engine::workspace::rounds::shown_reply(text) {
            Cow::Borrowed(s) => Cow::Borrowed(s.trim()),
            Cow::Owned(s) => Cow::Owned(s.trim().to_string()),
        }),
        _ => None,
    }
}

/// The message `id` in `feed`, if it is there.
pub fn find<'a>(feed: &'a Feed, id: &FeedId) -> Option<&'a FeedItem> {
    feed.get(feed.position(id)?).filter(|item| is_message(item))
}

/// The message the keyboard is in, with its project, for the commands that act on one; when it is
/// in none, says so.
pub fn focused(app: &mut CraftApp) -> Option<(PathBuf, FeedId)> {
    let root = app.workspace.as_ref()?.root.clone();
    let Some(id) = app.outline.focused.as_ref().filter(|(r, _)| *r == root).map(|(_, id)| id.clone()) else {
        app.toast(tr("Move the keyboard to a message first (Tab goes through its buttons)."), true);
        return None;
    };
    if find(&app.state.feed, &id).is_none() {
        app.toast(tr("That works on a finished message only: move the keyboard to one of yours or the builder's."), true);
        return None;
    }
    Some((root, id))
}

/// "Copy this message": the one the keyboard is in.
pub fn copy_focused(app: &mut CraftApp, ctx: &egui::Context) {
    let Some((_, id)) = focused(app) else { return };
    let Some(text) = find(&app.state.feed, &id).and_then(words).map(Cow::into_owned) else { return };
    ctx.copy_text(text);
    // Nothing on the page shows it, unlike a press of the button.
    app.toast(tr("Message copied."), false);
}

/// "Open this message in its own window": the one the keyboard is in.
pub fn open_focused(app: &mut CraftApp, ctx: &egui::Context) {
    if let Some((_, id)) = focused(app) {
        crate::message_window::open(app, ctx, &id);
    }
}
