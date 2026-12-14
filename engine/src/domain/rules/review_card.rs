//! The Review card's rules (the Review desk, Task 11; `domain::review_card`): when its card is
//! asked, when it closes, and what an answer does.
//!
//! - [`ask_at_read`], in `review_items::read`: the card needs the PR's size and checks, so it is
//!   asked at an open read of the PR at the item's head, once the item is due
//!   (`review_card::due`) and no card of it is open.
//! - [`card_reads`], in the dispatch: an item that became due in the commit (a quick read
//!   landed, a read by rule stored, a Start, a send that was not sent) reads its PR, whose read
//!   asks the card. Only the change asks: an item that stays due is not read again and again.
//! - [`close_moved`], in the dispatch: a push closes the open card, and the item waits for the
//!   next start card; a card of an item with a deep review's draft stays (its draft is stale
//!   and can still be sent at the commit it reviewed). A row a later read puts in the fast lane
//!   loses its card too, unless the card carries the user's unsent text.
//! - [`take_answer`]: a `reviewAnswer` doc, as `review_card::take` says.

use std::collections::BTreeMap;

use super::super::answers::{SUPERSEDED, answers};
use super::super::clean_up::ended;
use super::super::fast_lane::in_lane;
use super::super::pr_facts::PrFacts;
use super::super::review_card::{
    self, ANSWERED_ALREADY, CARD_NOT_OPEN, answer_fault, card, card_id, due, is_card, open_card,
};
use super::super::{HudState, InboxDoc, InboxId, ItemId, Question, QuestionId, Timestamp};
use super::{Patch, Taking, Work, WorkContext, noted, taken};

/// The Review card of review item `id` asked in `next` at the open read `facts` of its PR at
/// `now`, when the item is due, the read is of its head, and no card of it is open; the
/// answered cards of the item go then. Its id, which raises `notify`.
pub(super) fn ask_at_read(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    facts: &PrFacts,
    now: &Timestamp,
) -> Option<QuestionId> {
    let item = next.items.get(id)?;
    let at_head = item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.head == facts.head_oid);
    if !due(item) || !at_head || open_card(next, inbox, id).is_some() {
        return None;
    }
    let asked = card(id, item, facts, now)?;
    let qid = card_id(id, &facts.head_oid);
    next.questions
        .retain(|other, question| !(is_card(other, question) && question.item() == Some(id)));
    next.questions.insert(qid.clone(), asked);
    Some(qid)
}

/// Whether review item `id` of `state` waits for its card: due, and none of its cards open.
fn wants_a_card(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, id: &ItemId) -> bool {
    state.items.get(id).is_some_and(due) && open_card(state, inbox, id).is_none()
}

/// A read of the PR of each review item of `after` that waits for its card and did not in
/// `before`: its read asks the card ([`ask_at_read`]).
pub(super) fn card_reads(
    before: &HudState,
    after: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<Work> {
    after
        .items
        .iter()
        .filter(|(id, _)| wants_a_card(after, inbox, id) && !wants_a_card(before, inbox, id))
        .filter_map(|(id, item)| {
            Some(Work::ReadPr {
                item: id.clone(),
                key: item.pr_key(id)?,
            })
        })
        .collect()
}

/// `next` with each open Review card closed whose head is no longer its item's (and no deep
/// review's draft of that head holds it, `review_card::draft_holds`), or whose item ended or is
/// gone.
pub(super) fn close_moved(next: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    let closed: Vec<QuestionId> = next
        .questions
        .iter()
        .filter(|(qid, question)| is_card(qid, question))
        .filter(|(qid, question)| !super::super::hold::answered(qid, question, inbox))
        .filter(|(_, question)| {
            let Question::Review {
                item, head, unsent, ..
            } = question
            else {
                return false;
            };
            next.items.get(item).is_none_or(|item| {
                let moved = item
                    .requested_review
                    .as_ref()
                    .is_none_or(|review| review.head != *head);
                // A row a later read put in the lane is approved there; a card that carries the
                // user's unsent text stays, so that text is never lost.
                let to_the_lane = unsent.is_none() && in_lane(item);
                ended(item) || (moved && !review_card::draft_holds(item, head)) || to_the_lane
            })
        })
        .map(|(qid, _)| qid.clone())
        .collect();
    for qid in closed {
        next.questions.remove(&qid);
    }
}

/// `next` with review item `id`'s open Review card closed, as the user's review on GitHub
/// answered its round: answering the card too would send a second review. A card that carries
/// the text of a send that was not sent stays, so that text is never lost.
pub(super) fn close_answered_on_github(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) {
    next.questions.retain(|qid, question| {
        let open = is_card(qid, question)
            && question.item() == Some(id)
            && !super::super::hold::answered(qid, question, inbox);
        !open
            || matches!(
                question,
                Question::Review {
                    unsent: Some(_),
                    ..
                }
            )
    });
}

/// What taking the `reviewAnswer` doc `id` does on `state`: an answer to a card that is gone,
/// asked again, or answered already is taken with its note and nothing else; one the item can
/// no longer take (it ended, a send of it is pending, no text, a take over it may not have) too.
/// Else the item takes it (`review_card::take`), with no note.
pub(super) fn take_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
) -> Taking {
    let now = ctx.wake.now;
    let only = |note: &str| noted(id, doc, now, Some(note));
    let InboxDoc::ReviewAnswer {
        question,
        answer,
        body,
        ..
    } = doc
    else {
        return noted(id, doc, now, None);
    };
    let Some(asked) = state
        .questions
        .get(question)
        .filter(|asked| is_card(question, asked) && answers(doc, question, asked))
    else {
        return only(SUPERSEDED);
    };
    let answered_before = inbox.iter().any(|(other, earlier)| {
        other != id && earlier.done_at().is_some() && answers(earlier, question, asked)
    });
    if answered_before {
        return only(ANSWERED_ALREADY);
    }
    let Some(item_id) = asked.item().cloned() else {
        return only(CARD_NOT_OPEN);
    };
    let Some(item) = state.items.get(&item_id).filter(|item| !ended(item)) else {
        return only(CARD_NOT_OPEN);
    };
    let Question::Review { head, .. } = asked else {
        return only(CARD_NOT_OPEN);
    };
    if let Some(fault) = answer_fault(item, (head, *answer), body.as_deref()) {
        return only(fault);
    }
    let mut next = state.clone();
    let Some(item) = next.items.get_mut(&item_id) else {
        return only(CARD_NOT_OPEN);
    };
    let work = review_card::take(&item_id, item, (asked, doc), (ctx.write_guard, now));
    Taking::Taken(Patch {
        state: Some(next),
        work,
        inbox: taken(id, doc, now, None),
        ..Patch::default()
    })
}
