//! The QA decision card (issue #77, `domain::qa_need`): the router that asks it and the answer
//! that goes on from it.
//!
//! - [`asked`] runs in `pause::held_out`, after the own steps' router: each Item whose kept
//!   decision says no manual QA and has no card yet (`QaDecision::wants_a_card`, set by
//!   `qa_need::gate` in `checks_go_on`) is asked `<item>-qa-need-<k>`, and the card's id is kept
//!   on the decision, so it is asked once.
//! - [`answered`] takes Skip QA or Run QA anyway: the choice is kept on the decision, the line
//!   "You chose <answer>" written, and the step goes on as the Checks' pass would
//!   (`checks_go_on`): Skip QA to the own steps before the PR and the publish, Run QA anyway to
//!   the serve and the QA author. A card whose decision moved on (a new commit, an answer
//!   before) is none: the answer is superseded.

use std::collections::BTreeMap;

use super::super::HudState;
use super::super::asked::ask;
use super::super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::qa_need::{self, QaChoice};
use super::{Patch, WorkContext, checks_go_on};

/// `patch` with each decision card its state wants asked (see the module head). Unchanged when
/// no Item wants one.
#[must_use]
pub(crate) fn asked(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    mut patch: Patch,
) -> Patch {
    let after = patch.state.as_ref().unwrap_or(state);
    let wanted: Vec<ItemId> = after
        .items
        .iter()
        .filter(|(_, item)| {
            item.qa_decision
                .as_ref()
                .is_some_and(qa_need::QaDecision::wants_a_card)
        })
        .map(|(id, _)| id.clone())
        .collect();
    if wanted.is_empty() {
        return patch;
    }
    let mut next = after.clone();
    for id in wanted {
        let Some(item) = next.items.get(&id) else {
            continue;
        };
        let Some(decision) = item.qa_decision.as_ref() else {
            continue;
        };
        let question = qa_need::card(
            &id,
            decision,
            item.changed_paths_at(Some(&decision.sha)),
            now,
        );
        let Some(qid) = ask(
            &mut next,
            &state.questions,
            inbox,
            &qa_need::card_prefix(&id),
            question,
        ) else {
            continue;
        };
        if let Some(decision) = next
            .items
            .get_mut(&id)
            .and_then(|item| item.qa_decision.as_mut())
        {
            decision.card = Some(qid.clone());
        }
        patch.asked.push(qid);
    }
    patch.state = Some(next);
    patch
}

/// Item `id`'s answer `choice` to its decision card `qid` (see the module head); none when the
/// Item's decision no longer waits on that card.
#[must_use]
pub(crate) fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    qid: &QuestionId,
    choice: QaChoice,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let decision = item
        .qa_decision
        .as_mut()
        .filter(|decision| decision.card.as_ref() == Some(qid) && decision.choice.is_none())?;
    decision.choice = Some(choice);
    let sha = decision.sha.clone();
    item.add_line(now, format!("You chose {}", choice.words()));
    item.next = Some(String::new());
    let work = checks_go_on(state, inbox, id, item, &sha, (ctx.write_guard, now));
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}
