//! The pace of a batch's ratings (issue #13): a large batch rates in waves, not all at once.
//!
//! A batch holds at most `questionsAtOnce` open rating Questions (the `settings` doc,
//! `inbox::questions_at_once`, 4 by default) before it rates more. A rating the rules send for
//! one of its Items waits in the batch's queue ([`RatePace::held`], dispatch order) unless its
//! Item's rating is in flight; the queue goes out in waves ([`RatePace::wave`]): each rating
//! in flight takes a place as an open rating Question does ([`open_rating_questions`]), so a
//! wave rates as many Items as the limit leaves room for, and each answer or landed rating that
//! frees a place lets the next Item of the queue go. While each rating asks at most one
//! Question the batch never holds more open rating Questions than the limit; a rating may ask
//! up to four, and then only those in flight can pass it, never a rating sent past it. The pace
//! only delays a rating the rules sent: it never rates an Item they did not.
//!
//! The rate card's "Rate <n>" ([`RatePace::ahead`]) rates just in time: at most `<n>` of the
//! batch's Items wait rated and not started ([`rated_ahead`]), so a wave goes out as Items
//! start. "Rate all" sets no such bound. The bound is the user's number on the card, never the
//! batch's agents at once.
//!
//! One wave raises at most one `notify` ([`RatePace::rang`]): its first rating Question rings
//! when the batch held no open rating Question before it (the user, answering already, meets
//! the next one in the HUD's focus queue); the others of that wave land without one.
//!
//! The loose group is not paced: it rates its Items as they come. The pace is the batch's
//! engine-only [`RatePace`] (`Batch.pace`), never on the wire.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::HudState;
use super::carry::to_rate;
use super::hold::answered;
use super::ids::{InboxId, ItemId, QuestionId};
use super::inbox::{InboxDoc, questions_at_once};
use super::item::{Class, Item};
use super::question::Question;
use super::rules::Work;

/// A batch's pace of ratings: its wave in flight, the ratings that wait for a later one,
/// whether the wave rang, and the rate card's bound.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RatePace {
    /// The Items the batch's last wave rates, in dispatch order. Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wave: Vec<ItemId>,
    /// The Items whose rating the rules sent and that wait for a later wave, in dispatch
    /// order. Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<ItemId>,
    /// Whether a Question of the wave raised its `notify`. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rang: bool,
    /// The rate card's "Rate <n>": at most this many Items wait rated and not started; none:
    /// "Rate all" (or no card). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u16>,
}

impl RatePace {
    /// Whether nothing is paced: no wave, no rating held, no ring, no bound.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether `question` (`id`) is an open rating Question of `state`: an unanswered `choice`
/// `<item>-<k>` (a rating's and its design route's id) about one of its Items that has not
/// started (no Worker). A Worker's and a Brainstorm session's questions come after a start, and
/// a card of its own id (a MERGE?, a failure or an end card) is no rating's, so they are not.
fn is_open_rating_question(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &QuestionId,
    question: &Question,
) -> bool {
    matches!(question, Question::Choice { .. })
        && question.item().is_some_and(|item| {
            id.number_of(item.as_str()).is_some()
                && state
                    .items
                    .get(item)
                    .is_some_and(|item| item.worker.is_none())
        })
        && !answered(id, question, inbox)
}

/// How many open rating Questions `state` (a batch's view) holds ([`is_open_rating_question`]).
#[must_use]
pub(crate) fn open_rating_questions(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> usize {
    state
        .questions
        .iter()
        .filter(|(id, question)| is_open_rating_question(state, inbox, id, question))
        .count()
}

/// Whether `item` waits rated and not started: a `todo` or `resume` Item with a Tier and no
/// Worker yet.
fn waits_rated(item: &Item) -> bool {
    matches!(item.class, Class::Todo | Class::Resume)
        && item.tier.is_some()
        && item.worker.is_none()
}

/// How many Items of `state` (a batch's view) wait rated and not started ([`waits_rated`]).
#[must_use]
pub(crate) fn rated_ahead(state: &HudState) -> usize {
    state
        .items
        .values()
        .filter(|item| waits_rated(item))
        .count()
}

/// Paces the ratings of `next` (a batch's view, the commit's state) in `work`, and the
/// `notify` of its rating Questions in `asked` (see the module's doc). A rating in `work` of an
/// Item whose rating is not in flight joins the batch's held queue; the next held Items (in
/// dispatch order, as many as the limit leaves room for beside the open rating Questions and the
/// ratings in flight, bounded by the rate card's "Rate <n>") join the wave and their ratings go
/// out. The first rating Question of a wave rings when none was open before it; the others are
/// taken out of `asked`. The new state when the pace changed, else `None`. The loose group and
/// a view with no live batch are left as they are.
pub(crate) fn pace(
    next: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    parked: &BTreeSet<ItemId>,
    work: &mut Vec<Work>,
    asked: &mut Vec<QuestionId>,
) -> Option<HudState> {
    let batch = next.workspace.live().filter(|batch| !batch.id.is_loose())?;
    let mut pace = batch.pace.clone();
    // The landed wave's Questions ring (or not) before a new wave resets its ring.
    let rating = |id: &QuestionId| {
        next.questions
            .get(id)
            .is_some_and(|question| is_open_rating_question(next, inbox, id, question))
    };
    let held_before = open_rating_questions(next, inbox)
        .saturating_sub(asked.iter().filter(|id| rating(id)).count());
    asked.retain(|id| {
        if !rating(id) {
            return true;
        }
        let rings = !pace.rang && held_before == 0;
        pace.rang = true;
        rings
    });
    let wanted: Vec<Work> = to_rate(next, parked);
    let wants = |id: &ItemId| wanted.iter().any(|work| work.item() == Some(id));
    let in_flight: Vec<ItemId> = pace.wave.iter().filter(|id| wants(id)).cloned().collect();
    // A rating the rules sent for an Item not in flight waits in the queue.
    let mut sent: Vec<Work> = Vec::new();
    work.retain(|work| match work {
        Work::Rate { item, .. } if !in_flight.contains(item) => {
            sent.push(work.clone());
            false
        }
        _ => true,
    });
    for item in sent.iter().filter_map(Work::item) {
        if !pace.held.contains(item) {
            pace.held.push(item.clone());
        }
    }
    // The queue keeps the Items that still want a rating, in dispatch order.
    pace.held.retain(|id| wants(id));
    pace.held.sort_by_key(|id| next.items.get_index_of(id));
    // Each rating in flight may ask a Question: it takes a place as an open one does.
    let taken = open_rating_questions(next, inbox) + in_flight.len();
    let room = usize::from(questions_at_once(inbox)).saturating_sub(taken);
    let room = pace.ahead.map_or(room, |ahead| {
        room.min(usize::from(ahead).saturating_sub(rated_ahead(next) + in_flight.len()))
    });
    let released: Vec<ItemId> = pace.held.iter().take(room).cloned().collect();
    if !released.is_empty() {
        pace.held.drain(..released.len());
        work.extend(
            released
                .iter()
                .filter_map(|id| wanted.iter().find(|work| work.item() == Some(id)))
                .cloned(),
        );
        // With none in flight, a new wave begins, and it may ring again.
        if in_flight.is_empty() {
            pace.rang = false;
        }
        pace.wave = in_flight.into_iter().chain(released).collect();
    }
    (pace != batch.pace).then(|| {
        let mut paced = next.clone();
        if let Some(batch) = paced.workspace.live_mut() {
            batch.pace = pace;
        }
        paced
    })
}
