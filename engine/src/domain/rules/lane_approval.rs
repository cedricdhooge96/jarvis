//! The fast lane's approvals in the rules (the Review desk, Task 15; `domain::lane_approval`).
//!
//! - [`take_approve_lane`], in the rules' doc routing: APPROVE n (a `batchSettings` doc's
//!   `approveLane`) asks the open Reviews batch's confirm card, or notes why none is asked.
//! - [`take_answer`], in `answers::take_answer`: Confirm sends the card's rows, Back sends
//!   nothing; a free answer and a clarify are refused as on the Failure card (Ruling R10 of
//!   P4), the card left open. No live batch or Board commit is needed: the card names only
//!   review items, and their sends read their PRs first.
//! - [`after_commit`], in the dispatch: the approvals Automatic sends, then each confirmed
//!   card's result line once its rows are decided.

use std::collections::BTreeMap;

use super::super::answers::{ONE_OF_ITS_OPTIONS, SUPERSEDED, answered_before};
use super::super::asked::ask;
use super::super::lane_approval::{
    self, APPROVE_LANE_ALONE, NOT_THE_REVIEWS_BATCH, Pick, card_prefix,
};
use super::super::{HudState, InboxDoc, InboxId, Question, QuestionId, Source, Timestamp};
use super::{Patch, Taking, Work, WorkContext, noted, taken};

/// What taking the `batchSettings` doc `id` with `approveLane` (APPROVE n) does at `taken_at`:
/// the confirm card asked on the open Reviews batch, with `notify`; else the doc taken with the
/// note of why none is asked. It changes nothing else of the batch.
pub(super) fn take_approve_lane(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
    ctx: &WorkContext<'_>,
) -> Taking {
    let note = |why: &str| {
        Taking::Taken(Patch {
            inbox: taken(id, doc, taken_at, Some(why.to_owned())),
            ..Patch::default()
        })
    };
    let InboxDoc::BatchSettings {
        batch,
        new_items,
        close,
        start_again,
        drop_questions,
        remove,
        ..
    } = doc
    else {
        return note(NOT_THE_REVIEWS_BATCH);
    };
    let reviews = state
        .workspace
        .batches
        .get(batch)
        .is_some_and(|batch| batch.is_live() && batch.source == Source::Reviews {});
    if !reviews {
        return note(NOT_THE_REVIEWS_BATCH);
    }
    if *close || *start_again || *drop_questions || *remove || new_items.is_some() {
        return note(APPROVE_LANE_ALONE);
    }
    let question = match lane_approval::ask(state, inbox, batch, ctx.wake.now) {
        Ok(question) => question,
        Err(why) => return note(why),
    };
    let mut next = state.clone();
    lane_approval::drop_answered_cards(&mut next, inbox, batch);
    let asked = ask(
        &mut next,
        &state.questions,
        inbox,
        &card_prefix(batch),
        question,
    );
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, taken_at, None),
        asked: asked.into_iter().collect(),
        ..Patch::default()
    })
}

/// What the `answer` doc `id` to the confirm card `question` (`asked`) does on `state`: a
/// second answer is [`SUPERSEDED`]; a clarify and a text that names no option are refused with
/// [`ONE_OF_ITS_OPTIONS`], the card left open; Back is taken and sends nothing; Confirm sends
/// each row still in the lane (`lane_approval::confirm`).
pub(crate) fn take_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
) -> Taking {
    let now = ctx.wake.now;
    let only = |note: &str| noted(id, doc, now, Some(note));
    let InboxDoc::Answer {
        answer, clarify, ..
    } = doc
    else {
        return noted(id, doc, now, None);
    };
    if answered_before(inbox, id, question, asked) {
        return only(SUPERSEDED);
    }
    let Question::Choice {
        lane: Some(facts), ..
    } = asked
    else {
        return only(SUPERSEDED);
    };
    if *clarify {
        return only(ONE_OF_ITS_OPTIONS);
    }
    match Pick::of(answer, facts.rows.len()) {
        None => only(ONE_OF_ITS_OPTIONS),
        Some(Pick::Back) => noted(id, doc, now, None),
        Some(Pick::Confirm) => {
            let mut next = state.clone();
            let work = lane_approval::confirm(facts, &mut next.items, now, ctx.write_guard);
            Taking::Taken(Patch {
                state: (next != *state).then_some(next),
                inbox: taken(id, doc, now, None),
                work,
                ..Patch::default()
            })
        }
    }
}

/// What the dispatch adds to `next` (the commit's state, with `docs` its inbox): each approval
/// Automatic sends (`lane_approval::automatic`), then the result line of each confirmed card
/// whose rows are decided.
pub(super) fn after_commit(
    next: &mut HudState,
    docs: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let work = lane_approval::automatic(next, docs, ctx.write_guard);
    lane_approval::settle(next, docs);
    work
}
