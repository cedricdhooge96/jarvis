//! If it fails (user-flow P4 Task 4, D11, Ruling R8): what follows a step that failed after its
//! fix rounds and its one escalation (§10 rule 6, so an escalation always comes first). Steps 7,
//! 8, 9, 11 and 12 take it (`flow::takes_if_fails`, the one table); every other step's is Stop.
//!
//! - [`applied`] is the one place it acts: a pass over each work result's commit (`views`).
//!   An Item the commit blocked in a step ([`failed_step`]: the Worker's own failure before the
//!   PR, step 7; the Checks; the Review; the publish; the follow's round limits, step 12), with
//!   no card of the commit on it, takes its step's way
//!   (`fix_round::if_fails`, read from the Item's copy of its flow): Stop leaves the block;
//!   Retry runs the step once more by itself ([`again`]: the step as the user's RETRY runs it,
//!   without reading the flow again), then the line [`retried_line`] and `Item.retriedSteps`,
//!   so the retried run's first fail stops it (one more run, not a new chain of fix rounds),
//!   until the step passes or the user's RETRY; Ask me asks the gold failure card
//!   ([`fail_card`], `fail-<item>-<k>`); Skip goes on ([`skip_failed`]).
//! - The failure card: Retry (the user's RETRY, which reads the flow again, D3), Skip this step
//!   (only where the step may be skipped) and Leave it blocked (the Item counts as ended, as the
//!   end card's answer). Its answer is `answers::take_fail_card`.
//! - Skip: the line `skipped <step>: <why>`, the Item unblocked, and the step's pass path goes
//!   on (the Checks to the Review, the QA and the publish; the Review to the QA and the
//!   publish; step 12 leaves the PR's fixes at its head to the user, R3's off path). Steps 7
//!   and 11 are Required: never skipped. The user's Skip this step on a failed Review also keeps
//!   the findings that blocked as the user's rulings ([`rule_on_failed_review`], issue #140), so
//!   the next reviews do not raise them again.
//! - The user's RETRY of such a block grants the step and reads it on the new copy of the flow:
//!   a step the copy now skips is skipped ([`skipped_on_retry`], D3).

use std::collections::BTreeMap;

use super::super::HudState;
use super::super::asked::ask;
use super::super::checks;
use super::super::fix_round::{self, FailWay};
use super::super::flow::{self, Judged, SkipWhy};
use super::super::flow_step::BuiltInStep;
use super::super::follow;
use super::super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::item::{Class, Item, StepAsk, WorkerState};
use super::super::publish;
use super::super::question::Question;
use super::super::review::{self, ReviewRecord, ReviewStatus};
use super::super::worker::sha12;
use super::ask_me::STOPPED_BEFORE;
use super::pause::STOPPED_BY_YOU;
use super::{Patch, Work, WorkContext, checks_go_on, skipped_once};

/// The lead of a failure card's id: `fail-<item id>-<k>`.
const FAIL_LEAD: &str = "fail-";

/// The failure card's Retry.
pub(crate) const RETRY: &str = "Retry";
/// The failure card's Skip this step, only where the step may be skipped.
pub(crate) const SKIP_THIS_STEP: &str = "Skip this step";
/// The failure card's Leave it blocked.
pub(crate) const LEAVE_IT_BLOCKED: &str = "Leave it blocked";

/// The failure card's evidence: what each answer does.
const EVIDENCE: &str = "Retry runs the step again, on the flow as it is now; Skip this step goes \
                        on to the next step; Leave it blocked counts it as ended.";

/// The `next` of an Item whose PR fixes at its head the user left to themself (a skipped step
/// 12, P4 Task 4).
pub(crate) const FIXES_LEFT_TO_YOU: &str =
    "the PR's fixes at this head are yours: Follow CI and reviews was skipped";

/// The history line of If it fails' own Retry: `<step> failed: it runs once more`.
#[must_use]
pub(crate) fn retried_line(step: BuiltInStep) -> String {
    format!(
        "{} failed: it runs once more (If it fails: Retry)",
        step.name()
    )
}

/// The step Item `item`'s block is a failure of: its Worker's own (`BLOCKED:`, stalled, over
/// time, after its one escalation) before the PR, step 7; the Checks (`checks still fail`,
/// `checks did not run`); the Review (`review still finds`, `review did not run`); the publish (a
/// refused push or open); the follow's round limits (`checks still red after two fixes`, `bot
/// comments still open after two fixes`), step 12. None for any other block (the user's Stop
/// the agent, an Ask me card's Stop) and for the write guard's holds.
#[must_use]
pub(crate) fn failed_step(item: &Item) -> Option<BuiltInStep> {
    // A block on an own step is its own (P4 Task 5, `own_steps`): its If it fails is its own.
    if super::own_steps::blocked_on_an_own_step(item) {
        return None;
    }
    let next = item
        .next
        .as_deref()
        .filter(|_| item.class == Class::Blocked)?;
    if next == checks::HELD_BY_THE_GUARD
        || publish::held_by_the_guard(next)
        || next == STOPPED_BY_YOU
        || next.starts_with(STOPPED_BEFORE)
    {
        return None;
    }
    if checks::is_checks_block(next) {
        Some(BuiltInStep::Checks)
    } else if review::is_review_block(next) {
        Some(BuiltInStep::Review)
    } else if publish::is_publish_block(next) {
        Some(BuiltInStep::Publish)
    } else if next == follow::CHECKS_STILL_RED
        || next == follow::BOT_ROUNDS_STOPPED
        || next == follow::DESIGN_STILL_DIFFERS
    {
        Some(BuiltInStep::Follow)
    } else if item.pr.is_none()
        && item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.role.is_none() && worker.state == WorkerState::Failed)
    {
        Some(BuiltInStep::Implement)
    } else {
        None
    }
}

/// `patch`, a work result's commit on `state`, with each step that failed in it taking its If
/// it fails (see the module head).
#[must_use]
pub(crate) fn applied(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mut patch: Patch,
    ctx: &WorkContext<'_>,
) -> Patch {
    let Some(after) = patch.state.as_ref() else {
        return patch;
    };
    let asked_on = |id: &ItemId| {
        patch
            .asked
            .iter()
            .any(|qid| after.questions.get(qid).and_then(Question::item) == Some(id))
    };
    let failed: Vec<(ItemId, BuiltInStep, FailWay)> = after
        .items
        .iter()
        .filter(|(id, _)| {
            state
                .items
                .get(*id)
                .is_none_or(|was| was.class != Class::Blocked)
        })
        .filter_map(|(id, item)| Some((id, item, failed_step(item)?)))
        .filter(|(id, _, _)| !asked_on(id))
        .map(|(id, item, step)| {
            let flow = flow::of_item(after, inbox, item);
            (
                id.clone(),
                step,
                fix_round::if_fails(&flow, step, &item.retried_steps),
            )
        })
        .filter(|(_, _, way)| *way != FailWay::Stop)
        .collect();
    if failed.is_empty() {
        return patch;
    }
    let now = ctx.wake.now;
    let mut next = after.clone();
    for (id, step, way) in failed {
        match way {
            FailWay::Stop => {}
            FailWay::RetryOnce => {
                if let Some(again) = again(state, inbox, (&id, &mut next), step, ctx) {
                    if let Some(item) = next.items.get_mut(&id) {
                        item.retried_steps.push(step);
                        item.add_line(now, retried_line(step));
                    }
                    patch.work.extend(again.work);
                    patch.asked.extend(again.asked);
                    patch.events.extend(again.events);
                }
            }
            FailWay::Ask { skip } => {
                let Some(item) = next.items.get(&id) else {
                    continue;
                };
                let card = fail_card(&id, item, (step, skip), now);
                if let Some(qid) = ask(&mut next, &state.questions, inbox, &prefix(&id), card) {
                    patch.asked.push(qid);
                }
            }
            FailWay::Skip => {
                let Some(item) = next.items.get_mut(&id) else {
                    continue;
                };
                let why = SkipWhy::Failed(item.next.clone().unwrap_or_default());
                if let Some(work) = skip_failed(state, inbox, (&id, item), (step, why), ctx) {
                    patch.work.extend(work);
                }
            }
        }
    }
    patch.state = Some(next);
    patch
}

/// Step `step` of Item `id` (blocked by it in `next`) run once more by itself, as the user's
/// RETRY runs it but on the Item's copy of its flow: the Worker's escalation within the
/// ceiling (step 7), the Checks, the Review, the publish, the PR read again (step 12). None when it
/// cannot run again (the write guard holds it, no session): the block stands.
fn again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, next): (&ItemId, &mut HudState),
    step: BuiltInStep,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let (guarded, now) = (ctx.write_guard, ctx.wake.now);
    match step {
        BuiltInStep::Implement => super::super::commands::worker_again(state, inbox, id, next, ctx),
        BuiltInStep::Follow => {
            let work = super::super::commands::follow_again(id, next.items.get_mut(id)?, now)?;
            Some(Patch {
                work: vec![work],
                ..Patch::default()
            })
        }
        _ => {
            let item = next.items.get_mut(id)?;
            let work = super::super::commands::step_again(step, id, item, guarded, now)?.ok()?;
            Some(Patch {
                work,
                ..Patch::default()
            })
        }
    }
}

/// The id prefix of Item `id`'s failure card: `fail-<item id>`.
pub(crate) fn prefix(id: &ItemId) -> String {
    format!("{FAIL_LEAD}{}", id.as_str())
}

/// Whether `question` (id `qid`) is a failure card: a `choice` whose id is exactly
/// `fail-<its item id>-<k>`.
#[must_use]
pub(crate) fn is_fail_card(qid: &QuestionId, question: &Question) -> bool {
    let Some(item) = question
        .item()
        .filter(|_| matches!(question, Question::Choice { .. }))
    else {
        return false;
    };
    qid.as_str()
        .strip_prefix(&format!("{}-", prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
}

/// The failure card of `step` for Item `id` (`item`, blocked with its reason), asked at `now`:
/// "<step> failed: <reason>", Retry, Skip this step (when `skip`) and Leave it blocked.
#[must_use]
pub(crate) fn fail_card(
    id: &ItemId,
    item: &Item,
    (step, skip): (BuiltInStep, bool),
    now: &Timestamp,
) -> Question {
    let reason = item.next.as_deref().unwrap_or_default();
    let mut options = vec![RETRY.to_owned()];
    if skip {
        options.push(SKIP_THIS_STEP.to_owned());
    }
    options.push(LEAVE_IT_BLOCKED.to_owned());
    Question::Choice {
        item: Some(id.clone()),
        repo: None,
        question: format!("{} failed: {reason}", step.name()),
        recommended: None,
        why: None,
        evidence: EVIDENCE.to_owned(),
        options,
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

/// The step Item `id`'s failure card is about in `state`, and whether it may be skipped; none
/// once the Item no longer waits on it (it is not blocked by a step's fail any more).
#[must_use]
pub(crate) fn open_failure(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<(BuiltInStep, bool)> {
    let item = state.items.get(id)?;
    let step = failed_step(item)?;
    Some((
        step,
        flow::may_be_skipped(&flow::of_item(state, inbox, item), step),
    ))
}

/// The user's Skip this step on a failed Review (issue #140) is a ruling on the findings that
/// blocked: they stay on `item` as waivers marked `skipped` (`Disputes::skip_review`), so every
/// later review reads them with a key (`review_decisions`) and does not raise them again unless
/// the facts they rest on change. `state` and `inbox` give the flow's blocking severities. Only
/// the user's answer on the card does it: a Skip that the flow's If it fails does by itself is
/// no ruling.
pub(crate) fn rule_on_failed_review(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &mut Item,
) {
    let Some(record) = item
        .review
        .as_ref()
        .filter(|record| record.status == ReviewStatus::Blocking)
    else {
        return;
    };
    let blocking = record.blocking(&flow::of_item(state, inbox, item).review());
    let sha = record.sha.clone();
    item.disputes.skip_review(&blocking, &sha);
}

/// Step `step` that failed on Item `id` (`item`, in the commit's state; `state` the state
/// before) skipped for `why`: the line `skipped <step>: <why>`, the Item unblocked (its Worker
/// `blocked` at its turn's end, its Class back to its Worker's), and the step's pass path goes
/// on (a Review skipped counts as passed at that commit; step 12 leaves the PR's fixes at its
/// head to the user). None for a step that cannot be skipped (7, 11) or an Item with no result
/// line.
pub(crate) fn skip_failed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (step, why): (BuiltInStep, SkipWhy),
    ctx: &WorkContext<'_>,
) -> Option<Vec<Work>> {
    let (guarded, now) = (ctx.write_guard, ctx.wake.now);
    if step == BuiltInStep::Follow {
        let head = item.pr.as_ref()?.head.clone()?;
        item.class = if item.cherry_pick_of.is_some() {
            Class::CherryPick
        } else {
            Class::InReview
        };
        item.next = Some(FIXES_LEFT_TO_YOU.to_owned());
        skipped_once(item, step, &why, now);
        item.step_ask = Some(StepAsk {
            step,
            question: None,
            waits: false,
            held: Vec::new(),
            before: None,
            stopped: None,
            worker: None,
            round: Some(sha12(&head).to_owned()),
            skipped: true,
            merged: None,
        });
        return Some(Vec::new());
    }
    if !matches!(step, BuiltInStep::Checks | BuiltInStep::Review) {
        return None;
    }
    let sha = checks::result_sha_of(item)?;
    if let Some(worker) = item.worker.as_mut() {
        worker.state = WorkerState::Blocked;
    }
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    skipped_once(item, step, &why, now);
    item.retried_steps.retain(|retried| *retried != step);
    if step == BuiltInStep::Review {
        item.review = Some(ReviewRecord {
            sha: sha12(&sha).to_owned(),
            status: ReviewStatus::Passed,
            findings: Vec::new(),
            ran: Vec::new(),
            not_run: Vec::new(),
        });
    }
    Some(checks_go_on(state, inbox, id, item, &sha, (guarded, now)))
}

/// The user's RETRY of Item `id` (`item`) blocked by step `step`'s fail, `state` holding its new
/// copy of the flow (D3): a step the copy now skips is skipped ([`skip_failed`] with the
/// verdict's why); none when it runs.
pub(crate) fn skipped_on_retry(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    step: BuiltInStep,
    ctx: &WorkContext<'_>,
) -> Option<Vec<Work>> {
    let at = checks::result_sha_of(item);
    let Judged::Skipped(why) =
        flow::step_verdict(state, inbox, (Some(id), item), step, at.as_deref())
    else {
        return None;
    };
    skip_failed(state, inbox, (id, item), (step, why), ctx)
}
