//! Seeded data (issue #15): what a debug engine's `--seed` wrote into a data folder from a
//! fixture (`fixtures/*.json`), and what a release engine does with it.
//!
//! - **The mark.** A seed keeps a [`SeededMark`] in the state (`seeded`, engine-only): the ids
//!   of the inbox docs, Items, Questions and batches the fixture wrote. A store seeded before
//!   the mark is known by [`FIXTURE_INBOX_IDS`], the ids `fixtures/build.mjs` gives the
//!   fixtures' inbox docs (their milliseconds are the fixtures' pinned clock).
//! - **The set aside** ([`at_release_start`]): a release engine (no `--dev`) takes every fixture
//!   doc (marked, or of a known fixture id), taken or not, out of the inbox when it opens the
//!   store, before any rule reads it: no request of a fixture becomes the user's Item or asks the
//!   user which repository it is for, and the Hive shows none. The store keeps them beside it
//!   (`seeded-inbox.json`) and the engine says so in one log line; a doc set aside never comes
//!   back, so the next start finds none and says nothing.
//! - **The test data card** ([`CARD`], `test-data`): while the state still holds an Item, a
//!   Question or a batch the seed wrote, the release start asks the gold `choice` "Remove the
//!   test data a debug build left here?", [`REMOVE_IT`] (recommended) or [`KEEP_IT`]
//!   ([`take_answer`]). Remove it takes them out (and each Question of those Items); Keep it
//!   keeps them as the user's own. Either drops the mark, so the card is asked once; a mark
//!   whose data is gone goes at the next release start with no card. An unmarked store holds
//!   nothing the engine can tell from the user's own, so it gets no card.
//!
//! A debug engine (`--dev`) keeps every fixture doc: its folder is its own (the shell's debug
//! identifier, `shell/src/identity.rs`), and its tests and e2e specs seed it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::HudState;
use super::ids::{BatchId, InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::question::Question;
use super::rules::{Patch, Taking, noted, taken};

/// The ids `fixtures/build.mjs` gives the fixtures' inbox docs (`<ms>-<kind>-<tag>`, the ms of
/// the fixtures' pinned clock): a store seeded before the mark is known by them.
pub const FIXTURE_INBOX_IDS: [&str; 3] = [
    "1793352900000-command-seed",
    "1793353560000-request-seed",
    "1793353680000-request-other",
];

/// The test data card's id: one per store, asked once.
pub const CARD: &str = "test-data";
/// The card's question.
pub const CARD_QUESTION: &str = "Remove the test data a debug build left here?";
/// The answer that takes the seed's data out.
pub const REMOVE_IT: &str = "Remove it";
/// The answer that keeps it as the user's own.
pub const KEEP_IT: &str = "Keep it";
/// The note on an answer that is neither.
pub(crate) const REMOVE_IT_OR_KEEP_IT: &str = "answer Remove it or Keep it";

/// What a seed wrote: the ids of the fixture's inbox docs, Items, Questions and batches.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeededMark {
    /// The inbox docs.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub inbox: BTreeSet<InboxId>,
    /// The Items.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub items: BTreeSet<ItemId>,
    /// The Questions.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub questions: BTreeSet<QuestionId>,
    /// The batches.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub batches: BTreeSet<BatchId>,
}

impl SeededMark {
    /// The mark of a seed that writes `state` and the inbox docs `inbox`.
    #[must_use]
    pub fn of<'a>(state: &HudState, inbox: impl IntoIterator<Item = &'a InboxId>) -> Self {
        Self {
            inbox: inbox.into_iter().cloned().collect(),
            items: state.items.keys().cloned().collect(),
            questions: state.questions.keys().cloned().collect(),
            batches: state.workspace.batches.keys().cloned().collect(),
        }
    }

    /// Whether the inbox doc `id` is a fixture's: marked, or of a known fixture id.
    fn holds_doc(mark: Option<&Self>, id: &InboxId) -> bool {
        mark.is_some_and(|mark| mark.inbox.contains(id)) || FIXTURE_INBOX_IDS.contains(&id.as_str())
    }

    /// What of the seed's data `state` still holds.
    fn left_in(&self, state: &HudState) -> Count {
        Count {
            items: self
                .items
                .iter()
                .filter(|id| state.items.contains_key(*id))
                .count(),
            questions: self
                .questions
                .iter()
                .filter(|id| state.questions.contains_key(*id))
                .count(),
            batches: self
                .batches
                .iter()
                .filter(|id| state.workspace.batches.contains_key(*id))
                .count(),
        }
    }
}

/// How many Items, Questions and batches of a seed's data a state holds, or a removal took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Count {
    items: usize,
    questions: usize,
    batches: usize,
}

impl Count {
    fn is_empty(self) -> bool {
        self.items == 0 && self.questions == 0 && self.batches == 0
    }

    /// Whether it counts one thing in all (its words take "is", not "are").
    fn is_one(self) -> bool {
        self.items + self.questions + self.batches == 1
    }

    /// "12 Items, 5 Questions and 1 batch", each count named only when it is not 0.
    fn words(self) -> String {
        let parts: Vec<String> = [
            (self.items, "Item", "Items"),
            (self.questions, "Question", "Questions"),
            (self.batches, "batch", "batches"),
        ]
        .into_iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if n == 1 { one } else { many }))
        .collect();
        match parts.as_slice() {
            [] => String::new(),
            [only] => only.clone(),
            [head @ .., last] => format!("{} and {last}", head.join(", ")),
        }
    }
}

/// What a release engine's start does to a store (see the module head).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReleaseStart {
    /// The fixture docs it takes out of the inbox, by id.
    pub set_aside: BTreeMap<InboxId, InboxDoc>,
    /// The new state, when the start changes it (the card asked, or the mark dropped).
    pub state: Option<HudState>,
    /// Whether the new state asks the test data card.
    pub asked: bool,
}

impl ReleaseStart {
    /// Whether the start changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.set_aside.is_empty() && self.state.is_none()
    }
}

/// What a release engine's start at `now` does to `state` and its whole `inbox`: each fixture
/// doc set aside, and the test data card asked while the seed's data is there and the card is
/// not open (a mark with nothing left is dropped).
#[must_use]
pub fn at_release_start(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> ReleaseStart {
    let mark = state.seeded.as_ref();
    let set_aside = inbox
        .iter()
        .filter(|(id, _)| SeededMark::holds_doc(mark, id))
        .map(|(id, doc)| (id.clone(), doc.clone()))
        .collect();
    let mut asked = false;
    let state = mark.and_then(|mark| {
        let left = mark.left_in(state);
        let mut next = state.clone();
        if left.is_empty() {
            next.seeded = None;
        } else if card_of(state).is_some() {
            return None;
        } else {
            next.questions.insert(
                QuestionId::of_test_data(),
                card(left, mark.inbox.len(), now),
            );
            asked = true;
        }
        Some(next)
    });
    ReleaseStart {
        set_aside,
        state,
        asked,
    }
}

/// The card asked at `now`, on a store whose seed left `left` and wrote `docs` inbox docs.
fn card(left: Count, docs: usize, now: &Timestamp) -> Question {
    let set_aside = match docs {
        0 => String::new(),
        1 => " Jarvis set its inbox doc aside;".to_owned(),
        n => format!(" Jarvis set its {n} inbox docs aside;"),
    };
    let verb = if left.is_one() { "is" } else { "are" };
    Question::Choice {
        item: None,
        repo: Some(String::new()),
        question: CARD_QUESTION.to_owned(),
        recommended: Some(REMOVE_IT.to_owned()),
        why: None,
        evidence: format!(
            "A debug build's --seed wrote this data folder from a fixture.{set_aside} {} of it \
             {verb} still here. Remove it takes them out; Keep it keeps them as your own.",
            left.words()
        ),
        options: vec![REMOVE_IT.to_owned(), KEEP_IT.to_owned()],
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// The open test data card of `state`.
fn card_of(state: &HudState) -> Option<&Question> {
    let id = QuestionId::of_test_data();
    state
        .questions
        .get(&id)
        .filter(|question| is_card(&id, question))
}

/// Whether `question`, asked as `id`, is the test data card.
pub(crate) fn is_card(id: &QuestionId, question: &Question) -> bool {
    id.as_str() == CARD
        && matches!(
            question,
            Question::Choice { item: None, question, .. } if question == CARD_QUESTION
        )
}

/// The answer doc `id` to the test data card `question` (asked as `asked`), taken at `now`:
/// [`REMOVE_IT`] takes out the seed's Items (each Question of them too), Questions and
/// batches, noted with what went; [`KEEP_IT`] keeps them; either drops the mark and the card.
/// Any other answer asks the card again, noted [`REMOVE_IT_OR_KEEP_IT`]; a clarify is taken
/// with no note and leaves the card as it is.
pub(crate) fn take_answer(
    state: &HudState,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
) -> Taking {
    let InboxDoc::Answer {
        answer, clarify, ..
    } = doc
    else {
        return noted(id, doc, now, None);
    };
    if *clarify || !is_card(question, asked) {
        return noted(id, doc, now, None);
    }
    let said = answer.trim();
    let mut next = state.clone();
    let note = if said.eq_ignore_ascii_case(REMOVE_IT) {
        next.questions.remove(question);
        next.seeded
            .take()
            .map(|mark| remove(&mut next, &mark))
            .filter(|removed| !removed.is_empty())
            .map(|removed| format!("removed {}", removed.words()))
    } else if said.eq_ignore_ascii_case(KEEP_IT) {
        next.questions.remove(question);
        next.seeded = None;
        None
    } else {
        if let Some(open) = next.questions.get_mut(question) {
            open.ask_again(now);
        }
        Some(REMOVE_IT_OR_KEEP_IT.to_owned())
    };
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, note),
        ..Patch::default()
    })
}

/// `state` without what `mark` names: its Items and each Question of them, its Questions and
/// its batches; what went, counted.
fn remove(state: &mut HudState, mark: &SeededMark) -> Count {
    let items = state.items.len();
    let questions = state.questions.len();
    let batches = state.workspace.batches.len();
    state.items.retain(|id, _| !mark.items.contains(id));
    state.questions.retain(|id, question| {
        !mark.questions.contains(id)
            && question
                .item()
                .is_none_or(|item| !mark.items.contains(item))
    });
    state
        .workspace
        .batches
        .retain(|id, _| !mark.batches.contains(id));
    Count {
        items: items - state.items.len(),
        questions: questions - state.questions.len(),
        batches: batches - state.workspace.batches.len(),
    }
}

#[cfg(test)]
mod tests;
