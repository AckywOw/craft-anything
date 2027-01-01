//! Where a conversation is scrolled to, over craft-ui's list: it follows its end until the person
//! goes elsewhere, and goes back with "Jump to latest"; a find match and a row chosen in the outline
//! come into view; and each project's conversation is where it was left. The list itself keeps what
//! is in view in its place as rows change height, come and go, and as the window is resized.

use super::RowKey;
use crate::feed_view::JUMP_AWAY;
use crate::theme::{SCROLL_ROOM, space};
use craft_behavior::{RevealAlign, SavedPosition};
use craft_ui::contract::ShownRow;
use craft_ui::list::RichListState;
use egui::accesskit::Action;
use egui::{Event, Id, Key, Pos2, Rect, TouchPhase, Ui};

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
}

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
        // None while the pointer is elsewhere, or over a box in a row that takes it.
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
        let has_keyboard = || {
            ctx.memory(|memory| memory.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|focused| focused.layer_id == ui.layer_id() && view.intersects(focused.rect))
        };
        // Two fingers on a screen come as no wheel.
        let touched = |at: Pos2| view.contains(at) && ctx.layer_id_at(at).is_none_or(|layer| layer == ui.layer_id());
        let moves = |event: &Event| match event {
            Event::Touch { phase: TouchPhase::Move, pos, .. } => touched(*pos),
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
            || (craft_ui::runtime::keys::pass_events(ctx).iter().any(|(_, event)| turns_page(event)) && has_keyboard())
    }
}

/// Where the conversation is, and where it is going.
pub struct Position {
    list: RichListState<RowKey>,
    chosen: Option<Chosen>,
    pressed: Option<Pressed>,
}

/// How many times a row is brought back to where it was pressed: each comes nearer, by the heights
/// of the rows that were drawn on the way.
const BACK_TRIES: u8 = 8;

/// The row the person opened or folded.
struct Pressed {
    key: RowKey,
    /// Where its top was.
    top: f32,
    /// How many times it may still be brought back.
    tries: u8,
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
        Position { list, chosen: None, pressed: None }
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

    /// The person scrolls: nothing is brought into view or back to its place any more.
    pub(super) fn person_scrolls(&mut self) {
        (self.chosen, self.pressed) = (None, None);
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
        self.pressed = None;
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

    /// The person opens or folds the row `key`, whose top was at `top` in `view`: it grows and
    /// shrinks downwards. What opens does so where the end was followed too; what folds there goes
    /// on following it.
    pub(super) fn toggles(&mut self, key: RowKey, top: Option<f32>, opens: bool, view_top: f32) {
        if opens {
            self.list.list_mut().stop_following();
        } else if self.follows() {
            return;
        }
        // Folded from its end, with its start out of view, what comes after it stays instead.
        self.pressed = top.filter(|top| opens || *top >= view_top).map(|top| Pressed { key, top, tries: BACK_TRIES });
    }

    /// After the list was shown in `view`: whether it is to be drawn again on this frame, for the row
    /// that was pressed to be where it was. By itself the list holds the row that takes most of the
    /// view, which may be one below it. Where what opened is long it waits until that is measured.
    pub(super) fn holds(&mut self, shown: &[ShownRow<RowKey>], view: Rect) -> bool {
        if self.list.is_waiting() {
            return false;
        }
        let Some(pressed) = self.pressed.take() else { return false };
        let row = shown.iter().find(|row| row.key == pressed.key).map(|row| row.rect.top());
        // What opened may have pushed it far out of view, where it is not drawn.
        let list = self.list.list();
        let far = || list.index_of(&pressed.key).map(|at| view.top() + (list.extents().start(at) - list.offset()) as f32);
        // Far down a conversation a place is not exact to the last digit.
        let went = row.or_else(far).map(|now| now - pressed.top).filter(|went| went.abs() > 0.1).unwrap_or(0.0);
        // Past rows whose heights are not known yet it is only brought near, and to its very place once
        // those are drawn. At an end of the conversation there may be no room to bring it all the way.
        if (row.is_none() || went != 0.0) && pressed.tries > 1 {
            self.pressed = Some(Pressed { tries: pressed.tries - 1, ..pressed });
        }
        if went != 0.0 {
            self.list.list_mut().scroll_by(f64::from(went));
        }
        went != 0.0
    }
}
