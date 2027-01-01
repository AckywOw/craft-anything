//! What the rows need to know of the conversation as a whole: its checks, the requests that wait, and
//! what its build is at. Kept from frame to frame and brought up to date at the cost of the items
//! since the first that changed, so a long conversation costs a frame no more than a short one.

use super::{Hash, Shots};
use crate::project::Told;
use crate::state::{Feed, FeedItem};
use craft_anything_ai::rebuild::feed::FeedId;
use craft_anything_engine::feed::FeedStamp;
use craft_anything_engine::inbox::Request;
use std::collections::HashMap;

/// Where in a conversation its checks, open requests, plans and steps are, each in order.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Digest {
    made_from: Option<FeedStamp>,
    /// The checks that were compared with the original.
    checks: Vec<(usize, FeedId)>,
    /// The requests without an answer.
    asks: Vec<usize>,
    /// The checklists, and where the person folded one.
    plans: Vec<usize>,
    steps: Vec<usize>,
    /// The pieces of work, with the tool calls finished in them and all before.
    work: Vec<(usize, usize)>,
}

impl Digest {
    /// Brings it up to date with `feed`, and gives the checks it read.
    pub(super) fn refresh(&mut self, feed: &Feed) -> &[(usize, FeedId)] {
        let now = feed.stamp();
        if self.made_from == Some(now) {
            return &[];
        }
        let same = self.made_from.map_or(0, |then| feed.unchanged_since(then));
        self.made_from = Some(now);
        for places in [&mut self.asks, &mut self.plans, &mut self.steps] {
            places.truncate(places.partition_point(|at| *at < same));
        }
        self.work.truncate(self.work.partition_point(|(at, _)| *at < same));
        self.checks.truncate(self.checks.partition_point(|(at, _)| *at < same));
        let first = self.checks.len();
        for (at, item) in feed.iter().enumerate().skip(same) {
            #[cfg(test)]
            super::counts::add(&super::counts::VISITED);
            match item {
                FeedItem::Check(check) if check.similarity.is_some() => self.checks.extend(feed.id(at).map(|id| (at, id))),
                FeedItem::Ask { answer: None, .. } => self.asks.push(at),
                FeedItem::Plan(_) | FeedItem::PlanDismissed => self.plans.push(at),
                FeedItem::Step { .. } => self.steps.push(at),
                FeedItem::Work { tools, .. } => {
                    let before = self.work.last().map_or(0, |(_, done)| *done);
                    self.work.push((at, before + tools.iter().filter(|(_, ok)| ok.is_some()).count()));
                }
                _ => {}
            }
        }
        self.checks.get(first..).unwrap_or_default()
    }

    /// The requests of `feed` that have no answer, in order.
    pub(super) fn open<'a>(&'a self, feed: &'a Feed) -> impl DoubleEndedIterator<Item = &'a Request> {
        self.asks.iter().filter_map(|at| match feed.get(*at) {
            Some(FeedItem::Ask { request, .. }) => Some(request),
            _ => None,
        })
    }

    /// What the build's status row is made from.
    pub(super) fn told<'a>(&'a self, feed: &'a Feed) -> Told<'a> {
        let item = |places: &[usize]| places.last().and_then(|at| feed.get(*at));
        let step = self.steps.last().copied();
        let done = |before: usize| before.checked_sub(1).and_then(|at| self.work.get(at)).map_or(0, |(_, done)| *done);
        let until_step = self.work.partition_point(|(at, _)| step.is_some_and(|step| *at < step));
        Told {
            plan: item(&self.plans).and_then(|item| if let FeedItem::Plan(steps) = item { Some(steps.as_slice()) } else { None }),
            step: item(&self.steps).and_then(|item| if let FeedItem::Step { text, .. } = item { Some(text.as_str()) } else { None }),
            done: done(self.work.len()) - done(until_step),
            open: self.open(feed).next(),
        }
    }
}

/// What is known of the pictures of a conversation's checks. They are asked for only where a check
/// is in view.
#[derive(Debug, Default)]
pub struct Pictures {
    /// None where a check has none.
    of: HashMap<FeedId, Option<Shots>>,
    /// A hash of all of them, which have no order.
    print: u128,
}

impl Pictures {
    pub fn get(&self, id: &FeedId) -> Option<Shots> {
        self.of.get(id).copied().flatten()
    }

    pub(super) fn print(&self) -> u128 {
        self.print
    }

    /// A check is there, whose pictures were not asked for yet.
    pub(super) fn expect(&mut self, id: &FeedId) {
        if !self.of.contains_key(id) {
            self.set(id, Some(Shots::Loading));
        }
    }

    /// Pictures that are read again keep the sizes they had.
    pub fn set(&mut self, id: &FeedId, shots: Option<Shots>) {
        let was = self.of.get(id);
        if was == Some(&shots) || (shots == Some(Shots::Loading) && matches!(was, Some(Some(Shots::Ready(_))))) {
            return;
        }
        let print = |shots: &Option<Shots>| Hash::of(&(id, shots));
        self.print ^= was.map_or(0, print) ^ print(&shots);
        self.of.insert(id.clone(), shots);
    }
}
