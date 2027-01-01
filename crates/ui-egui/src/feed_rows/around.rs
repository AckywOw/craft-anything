//! The rows of a conversation that are no items of its feed: the questions about the build, which
//! stand where they were asked, and what comes after the last item, in this order: the Continue
//! card, the card that says what was made is ready, the notes that wait for the builder, what the
//! build is doing, and its activity. While a conversation is being read, that is said before all.

use super::{
    BETWEEN, Blocks, ButtonWidth, CARD_LINE, PARAGRAPH_LEAD, RowKey, THINKING, beside, bubble, card, fold_line, frame, ink, insets, part, prose, sized, spaced,
    span, title,
};
use crate::i18n::tr;
use crate::just_ask::{self, Asked};
use crate::theme::{ControlSize, icon, pad, space};
use crate::{chat, theme};
use craft_anything_ai::rebuild::Note;
use craft_behavior::{RowPlan, TextSpec, TextWrap};
use egui::Align;

/// The room of the spinner, and that of the picture of what was made.
pub const SPINNER: f32 = 24.0;
pub const OUTCOME: f32 = 44.0;
/// Where the words of a question start: after its arrow and its mark.
const ASKED_LEAD: f32 = ControlSize::Small.height() + space::SM + icon::MD + space::SM;
/// The room around what a wait and a card have before their words, and the width of what is after.
const WAIT_LEAD: f32 = SPINNER + space::SM + space::XS;

/// What there is around the feed's items, where it decides a height.
#[derive(Default)]
pub struct Around<'a> {
    pub reading: Option<Wait>,
    /// The Continue card's title and the words under it, not translated.
    pub carry_on: Option<(&'static str, &'static str)>,
    pub finished: Option<Finished>,
    pub notes: &'a [Note],
    /// The width of what stands after the words under the last note.
    pub note_controls: f32,
    pub status: Option<Wait>,
    pub details: Option<Details>,
}

/// Something that goes on.
#[derive(Clone, Debug, PartialEq)]
pub struct Wait {
    pub title: String,
    /// What it is on, or nothing.
    pub words: String,
    /// The width of its clock.
    pub clock: f32,
}

/// What was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    /// That it is ready, not translated.
    pub ready: &'static str,
    /// The width of the button that opens it.
    pub button: f32,
}

/// The activity of a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Details {
    /// The height of its box, while it is open.
    pub open: Option<f32>,
}

impl Around<'_> {
    /// The rows after the last item.
    pub(super) fn tail(&self, button: ButtonWidth<'_>) -> Vec<(RowKey, RowPlan)> {
        let mut rows = Vec::new();
        rows.extend(self.carry_on.map(|words| (RowKey::Continue, continue_plan(words, button))));
        rows.extend(self.finished.as_ref().map(|made| (RowKey::Finished, finished_plan(made))));
        for (nth, note) in self.notes.iter().enumerate() {
            let last = nth + 1 == self.notes.len();
            rows.push((RowKey::Note(note.id), note_plan(&note.shown, last.then_some((self.notes.len(), self.note_controls)))));
        }
        rows.extend(self.status.as_ref().map(|wait| (RowKey::Status, wait_plan(wait))));
        rows.extend(self.details.map(|details| (RowKey::Details, details_plan(details))));
        rows
    }
}

/// What `crate::widgets::working_since` shows.
pub(super) fn wait_plan(wait: &Wait) -> RowPlan {
    let mut blocks = Blocks::default();
    blocks.0.push(card(frame::CARD, insets(pad::ROW, CARD_LINE), None, |blocks| {
        blocks.fixed(0.0, part::WAIT);
        blocks.0.push(card(frame::ROOM, beside(WAIT_LEAD, wait.clock + space::SM), None, |blocks| {
            blocks.text(strong(&wait.title));
            if wait.words.is_empty() {
                // As high as the spinner.
                blocks.gap(PARAGRAPH_LEAD);
            } else {
                blocks.gap(BETWEEN);
                blocks.text(spaced(vec![span(&wait.words, ink::DIM)], theme::SMALL));
            }
        }));
        blocks.gap(BETWEEN + space::MD);
        blocks.fixed(2.0, part::WAIT_BAR);
    }));
    blocks.row_before(BETWEEN)
}

fn continue_plan((heading, body): (&str, &str), button: ButtonWidth<'_>) -> RowPlan {
    let mut blocks = Blocks::default();
    blocks.0.push(card(frame::ASK, insets(pad::CARD, super::ASK_LINE), None, |blocks| {
        title(blocks, &tr(heading));
        blocks.gap(BETWEEN);
        blocks.text(TextSpec::spans(vec![span(&tr(body), ink::DIM)]));
        blocks.gap(BETWEEN + space::SM);
        blocks.buttons([("Continue", true), ("It's done", true)], button);
    }));
    blocks.row()
}

fn finished_plan(made: &Finished) -> RowPlan {
    let mut blocks = Blocks::default();
    blocks.0.push(card(frame::CARD, insets(pad::CARD, CARD_LINE), None, |blocks| {
        blocks.fixed(0.0, part::OUTCOME);
        blocks.0.push(card(frame::ROOM, beside(OUTCOME + space::SM, made.button + space::SM), None, |blocks| {
            let mut ready = span(&tr(made.ready), ink::TEXT);
            ready.strong = true;
            blocks.text(sized(vec![ready], theme::CARD));
            blocks.gap(BETWEEN);
            blocks.text(TextSpec::spans(vec![span(&tr("Try it out, then ask below for any changes."), ink::DIM)]));
        }));
    }));
    blocks.row_before(space::MD + BETWEEN)
}

/// A waiting note; the `last` of them says how many there are and what they wait for, clear of the
/// controls after the words.
fn note_plan(words: &str, last: Option<(usize, f32)>) -> RowPlan {
    let mut blocks = Blocks::default();
    blocks.fixed(0.0, part::NOTE);
    bubble(&mut blocks, words, chat::COPY);
    blocks.gap(BETWEEN);
    let line = ControlSize::Small.height();
    match last {
        None => blocks.fixed(line, part::NOTE_LINE),
        Some((notes, controls)) => {
            blocks.fixed(0.0, part::NOTE_LINE);
            blocks.0.push(card(frame::ROOM, beside(0.0, controls), None, |blocks| {
                let lead = (line - theme::SMALL * super::LINE) / 2.0;
                let mut spec = sized(vec![span(&crate::project::waiting_words(notes), ink::DIM)], theme::SMALL);
                spec.align = Align::Max;
                blocks.gap(lead);
                blocks.text(spec);
                blocks.gap(lead);
            }));
        }
    }
    blocks.row_before(space::XS + BETWEEN)
}

fn details_plan(details: Details) -> RowPlan {
    let mut blocks = Blocks::default();
    blocks.fixed(fold_line(theme::CAPTION), part::FOLD);
    if let Some(height) = details.open {
        blocks.gap(BETWEEN);
        blocks.fixed(height, part::ACTIVITY);
        blocks.gap(BETWEEN);
        blocks.fixed(ControlSize::Medium.height(), part::ACTIVITY_FOOT);
    }
    blocks.row_before(BETWEEN)
}

/// A question about the build, and its answer while it is not folded away.
pub(super) fn asked_plan(asked: &Asked, with_glossary: bool) -> RowPlan {
    let mut blocks = Blocks::default();
    blocks.0.push(card(frame::CARD, insets(pad::CARD, CARD_LINE), None, |blocks| {
        blocks.fixed(0.0, part::ASKED);
        blocks.0.push(card(frame::ROOM, beside(ASKED_LEAD, 0.0), None, |blocks| {
            let mut question = strong(&asked.question);
            if asked.collapsed {
                question.wrap = TextWrap::Elide;
            }
            blocks.gap(PARAGRAPH_LEAD / 2.0);
            blocks.text(question);
            blocks.gap(PARAGRAPH_LEAD / 2.0);
        }));
        if asked.collapsed {
            return;
        }
        blocks.gap(BETWEEN + space::XS);
        match &asked.answer {
            None => blocks.fixed(THINKING, part::THINKING),
            Some(Ok(answer)) => {
                blocks.0.extend(prose(&answer.text, with_glossary));
                blocks.gap(BETWEEN + space::XS);
                blocks.text(sized(vec![span(&just_ask::answered_by(answer), ink::FAINT)], theme::SMALL));
            }
            Some(Err(why)) => {
                let mut inset = insets(pad::TIGHT, 0.0);
                inset.start += icon::MD + space::SM;
                blocks.0.push(card(frame::FAILURE, inset, None, |blocks| {
                    blocks.text(spaced(vec![span(&just_ask::no_answer(why), ink::TEXT)], theme::SMALL));
                }));
            }
        }
    }));
    blocks.row()
}

fn strong(text: &str) -> TextSpec {
    let mut words = span(text, ink::TEXT);
    words.strong = true;
    TextSpec::spans(vec![words])
}
