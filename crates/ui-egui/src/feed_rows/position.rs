//! Where a conversation is scrolled to, over craft-ui's list: it follows its end until the person
//! goes elsewhere, and goes back with "Jump to latest"; a find match and a row chosen in the outline
//! come into view; and each project's conversation is where it was left. The list itself keeps what
//! is in view in its place as rows change height, come and go, and as the window is resized: the row
//! that the person pressed or used a key on first, which so opens and folds downwards.

use super::RowKey;
use crate::feed_view::JUMP_AWAY;
use crate::theme::{SCROLL_ROOM, space};
use craft_behavior::{RevealAlign, SavedPosition};
use craft_ui::contract::ShownRow;
use craft_ui::list::RichListState;
use egui::accesskit::Action;
use egui::{Event, Id, Key, Modifiers, Rect, Ui};

/// How far one press of an arrow key scrolls.
pub const STEP: f32 = 48.0;
/// The share of the view a page is.
const PAGE: f32 = 0.9;

/// A way the keyboard scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scroll {
    /// So many steps towards the end, or the start where it is less than zero.
    Steps(f32),
    Pages(f32),
    Start,
    End,
}

/// A row on its way into view.
#[derive(Clone, Debug, PartialEq)]
struct Chosen {
    key: RowKey,
    /// The list was told.
    asked: bool,
}

/// How the person scrolls the list. It does that itself and doesn't tell.
#[derive(Default)]
pub(super) struct Hand {
    /// The list, once it was shown.
    list: Option<Id>,
    /// The scroll bar is held.
    holds_bar: bool,
    /// The frame on which a control in a row last scrolled by a page.
    paged: Option<u64>,
}

/// By so many frames after a scroll what went out of view has lost the keyboard.
const FRAMES_TO_LOSE: u64 = 3;

impl Hand {
    /// The list was shown as `list`.
    pub(super) fn shown(&mut self, list: Id) {
        self.list = Some(list);
    }

    /// Whether the person scrolls the list, which shows `rows` in `view`, on this frame: with the
    /// wheel or by touch, with the scroll bar, with a key that a control in it leaves to what it is
    /// in, or from a screen reader.
    pub(super) fn scrolls(&mut self, ui: &Ui, view: Rect, rows: &[ShownRow<RowKey>]) -> bool {
        let ctx = ui.ctx();
        // Also two fingers on a screen. None while the pointer is elsewhere, or over a box in a row
        // that takes it.
        let by_wheel = self.list.is_some_and(|list| craft_ui::runtime::wheel::claim_token(ctx, list).is_some());
        let (pressed, is_down, at) = ctx.input(|input| (input.pointer.primary_pressed(), input.pointer.primary_down(), input.pointer.press_origin()));
        if pressed {
            let bar = view.with_min_x(view.max.x - SCROLL_ROOM);
            // Not what lies over the bar.
            let is_bar = |at| bar.contains(at) && ctx.layer_id_at(at).is_none_or(|layer| layer == ui.layer_id());
            self.holds_bar = at.is_some_and(is_bar);
        }
        let holds_bar = std::mem::take(&mut self.holds_bar);
        self.holds_bar = holds_bar && is_down;
        let moves = |event: &Event| match event {
            Event::AccessKitActionRequest(request) => {
                let is_list = self.list.is_some_and(|list| list.accesskit_id() == request.target_node);
                match request.action {
                    Action::ScrollUp | Action::ScrollDown | Action::SetScrollOffset => is_list,
                    Action::ScrollIntoView => is_list || rows.iter().any(|row| row.id.accesskit_id() == request.target_node),
                    _ => false,
                }
            }
            _ => false,
        };
        let turns_page = |event: &Event| matches!(event, Event::Key { key: Key::PageUp | Key::PageDown | Key::Home | Key::End, pressed: true, .. });
        by_wheel
            || holds_bar
            || ctx.input(|input| input.raw.events.clone()).iter().any(moves)
            || (craft_ui::runtime::keys::pass_events(ctx).iter().any(|(_, event)| turns_page(event)) && with_keyboard(ui, view).is_some())
    }

    /// How many pages Page Up and Page Down scroll, pressed on a control in a row, which keeps the
    /// keyboard. The list does that for controls of its own library only, so this is for after the
    /// rows were drawn, with the keys that none of them took.
    /// What goes out of view by that loses the keyboard, which the conversation as a whole has then.
    pub(super) fn pages(&mut self, ui: &Ui, view: Rect) -> Option<f32> {
        let frame = ui.ctx().cumulative_frame_nr();
        if self.paged.is_some_and(|paged| frame > paged + FRAMES_TO_LOSE) {
            self.paged = None;
        }
        if self.paged.is_some() && ui.ctx().memory(|memory| memory.focused()).is_none() {
            self.paged = None;
            ui.ctx().memory_mut(|memory| memory.request_focus(crate::keys::feed_id()));
        }
        // That scrolls by what the page tells it.
        with_keyboard(ui, view).filter(|id| Some(*id) != self.list && *id != crate::keys::feed_id())?;
        let pages = |event: &Event| match event {
            Event::Key { key: Key::PageUp, pressed: true, modifiers: Modifiers::NONE, .. } => -1.0,
            Event::Key { key: Key::PageDown, pressed: true, modifiers: Modifiers::NONE, .. } => 1.0,
            _ => 0.0,
        };
        let pages: f32 = craft_ui::runtime::keys::unclaimed_events(ui.ctx()).iter().map(pages).sum();
        (pages != 0.0).then(|| {
            self.paged = Some(frame);
            pages
        })
    }
}

/// What in `view` has the keyboard.
fn with_keyboard(ui: &Ui, view: Rect) -> Option<Id> {
    let id = ui.ctx().memory(|memory| memory.focused())?;
    let focused = ui.ctx().read_response(id)?;
    (focused.layer_id == ui.layer_id() && view.intersects(focused.rect)).then_some(id)
}

/// Where the conversation is, and where it is going.
pub struct Position {
    list: RichListState<RowKey>,
    chosen: Option<Chosen>,
}

impl Default for Position {
    fn default() -> Self {
        Position::at(None)
    }
}

impl Position {
    /// At `place`, where the conversation was left, or at its end.
    pub fn at(place: Option<&SavedPosition<RowKey>>) -> Self {
        let mut list = RichListState::at_end();
        if let Some(place) = place {
            list.restore(place);
        }
        Position { list, chosen: None }
    }

    /// Where it is, to come back to.
    pub fn place(&self) -> Option<SavedPosition<RowKey>> {
        self.list.position()
    }

    /// The list's own state, to show it with.
    pub fn list(&mut self) -> &mut RichListState<RowKey> {
        &mut self.list
    }

    /// What is added at the end is followed.
    pub fn follows(&self) -> bool {
        self.list.follows_end()
    }

    /// The person scrolls: nothing is brought into view any more. The list itself lets go of the row
    /// that it holds.
    pub(super) fn person_scrolls(&mut self) {
        self.chosen = None;
    }

    /// The person opens the row `key`, which is about to grow or to get rows after it: it stays where it
    /// is, and the end is followed no more. The list finds that out by itself for all but the last
    /// row, whose growth it takes for an answer that is written.
    pub(super) fn opens(&mut self, key: &RowKey) {
        self.list.hold(key);
    }

    /// "Jump to latest".
    pub fn jump_to_latest(&mut self) {
        self.person_scrolls();
        self.list.follow_end();
    }

    /// So far from the end that "Jump to latest" is of use.
    pub fn is_away(&self) -> bool {
        let list = self.list.list();
        list.total() - list.offset() - list.view() > list.view() * f64::from(JUMP_AWAY)
    }

    /// The keyboard scrolls the conversation as a whole.
    pub fn scroll(&mut self, by: Scroll) {
        self.person_scrolls();
        let list = self.list.list_mut();
        match by {
            Scroll::Steps(steps) => list.scroll_by(f64::from(steps * STEP)),
            Scroll::Pages(pages) => list.scroll_by(f64::from(pages * PAGE) * list.view()),
            Scroll::Start => list.scroll_by(-list.total()),
            Scroll::End => self.list.follow_end(),
        }
    }

    /// Brings the row of a find match into the middle of the view.
    pub fn show_match(&mut self, key: RowKey) {
        self.person_scrolls();
        self.list.reveal(key, RevealAlign::Center);
    }

    /// Brings a row to the top of the view, a little of what comes before over it: one the outline
    /// chose, or a question whose answer came.
    pub fn show_chosen(&mut self, key: RowKey) {
        if self.chosen.as_ref().is_none_or(|chosen| chosen.key != key) {
            self.chosen = Some(Chosen { key, asked: false });
        }
    }

    /// Before the list is shown, its rows brought up to date.
    pub(super) fn begin(&mut self) {
        if let Some(chosen) = self.chosen.as_mut().filter(|chosen| !chosen.asked) {
            chosen.asked = true;
            self.list.reveal(chosen.key.clone(), RevealAlign::Start);
        }
    }

    /// After the list was shown in `view`: the chosen row, once it is there, and whether it is to be
    /// drawn again on this frame, for what comes before it to show.
    pub(super) fn arrived(&mut self, shown: &[ShownRow<RowKey>], view: Rect) -> Option<(RowKey, bool)> {
        let chosen = self.chosen.take()?;
        let Some(row) = shown.iter().find(|row| row.key == chosen.key).filter(|_| !self.list.is_waiting()) else {
            self.chosen = Some(chosen);
            return None;
        };
        let over = space::LG - (row.rect.top() - view.top());
        let moves = over > 0.5 && self.list.list().offset() > 0.0;
        if moves {
            self.list.list_mut().scroll_by(f64::from(-over));
        }
        Some((chosen.key, moves))
    }
}
