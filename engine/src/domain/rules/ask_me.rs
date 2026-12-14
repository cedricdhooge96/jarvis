//! The Ask me card (user-flow P4 Task 4, D10, Ruling R7): an automatic step set to "Ask me" (its
//! verdict [`Judged::AsksFirst`]) asks the gold `confirm` `<item>-ask-<step>-<k>` "Run <step>
//! for #<n>?" before it runs: Run it, Skip it (only where the step may be off,
//! `flow::may_be_skipped`) and Stop (only where the Item can still block: the Item blocked, RETRY
//! runs the step). A remote device may answer it.
//!
//! - [`asked_out`] is the router, the last of `pause::held_out`'s: each piece of work that
//!   begins a step ([`entry_step`]: 4 the claim, 6 and 7 a first start, 8 and 9 a run of the
//!   Checks or the Review before the PR, 11 the push of the publish, R1 the Research session's
//!   start; on a taken-over PR the Checks and the push of its Worker's own commit also after
//!   the PR, Review desk Task 18b) whose verdict asks first,
//!   and that the user has not said Run it to, is held on its Item (`Item.stepAsk`, engine-only
//!   and stored, so a restart keeps it) and the card asked, once: the same piece again (a
//!   restart's re-send) is held once, and a newer start or resume of the Worker replaces the
//!   held one. The Item's `next` reads `asks you before <step>` (the claim's card writes none:
//!   the rules read a claim's line as a marker) and the one it had is kept. The claim's card
//!   holds the whole first start (step 4 comes before 6 and 7). Work of another step passes,
//!   unless it asks too: it then waits behind the open card, and asks its own card once that one
//!   is answered. An open card that holds a start holds its agent place, as a pause does.
//! - Run it grants the step (`Item.grantedSteps`) and sends its work: the router lets the step's
//!   work through, a fix round inside it, a restart's re-send or If it fails' own Retry included,
//!   until the Item moves on to a later step's work (the Review keeps step 8's grant: its fix
//!   rounds before the PR run the Checks again). The user's RETRY grants the step it runs
//!   too. A pause that holds the work meanwhile releases it at Resume with no second card.
//! - Skip it drops the step's work (a stop it carries goes, bare), writes
//!   `skipped <step>: you skipped it` and goes on as the step's pass would (the Checks and the
//!   Review to what follows them; a skipped claim sends the start alone and enters Implement).
//! - Stop blocks the Item (`stopped before <step>`) and leaves it settled, as a block does: its
//!   Worker `failed` (a held first start is taken back, its Worker gone, so its agent place is
//!   free). Its RETRY ([`retry_stopped`]) reads the step again on the Item's new copy of its flow
//!   (D3): a step now skipped is skipped; else the Class and the Worker come back and the step
//!   runs (a taken-back start starts again through the dispatch).
//! - Step 12 (R7) asks before each fix round on the PR, in the follow ([`round`]): Run it covers
//!   one round, Skip it leaves that round to the user (R3's step-12-off path for the PR's head),
//!   Stop blocks. Step 14 asks in the merge's commit (`rules::merge_follow_up`, [`after_merge`]):
//!   Run it follows the merge up (the umbrellas read too), Skip it takes the step-14-off path; no Stop (a merged Item
//!   cannot block). Steps 5, 13 and 15 are their own cards (the plan card, MERGE?, the clean-up
//!   card), 3, 4b, 10, R2 and B1 to B3 too; 1 and 2 are Automatic (`flow::fixed_decides`). An own
//!   step's card comes with P4 Task 5.

use std::collections::BTreeMap;

use super::super::HudState;
use super::super::asked::ask;
use super::super::board::IssueKey;
use super::super::claim;
use super::super::flow::{self, Judged, SkipWhy};
use super::super::flow_step::{BuiltInStep, FlowStep};
use super::super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::item::{Class, Item, StepAsk, WorkerState};
use super::super::question::Question;
use super::super::review::{ReviewRecord, ReviewStatus};
use super::super::step_strip::enter_step;
use super::super::worker::{Role, StartKind, sha12};
use super::pause::bare_stop;
use super::{Patch, Work, WorkContext, checks_go_on};

/// The lead of the `next` of an Item whose step waits for its Ask me card.
pub(crate) const ASKS_BEFORE: &str = "asks you before ";

/// The lead of the `next` of an Item whose Ask me card the user answered Stop.
pub(crate) const STOPPED_BEFORE: &str = "stopped before ";

/// The card's Run it.
pub(crate) const RUN_IT: &str = "Run it";
/// The card's Skip it, only where the step may be off.
pub(crate) const SKIP_IT: &str = "Skip it";
/// The card's Stop, only where the Item can still block.
pub(crate) const STOP: &str = "Stop";

/// The card's evidence: what each answer does.
const EVIDENCE: &str =
    "This step is set to Ask me. Run it runs it now; Stop blocks the Item, and RETRY runs it.";

/// The evidence of step 14's card, which has no Stop.
const AFTER_MERGE_EVIDENCE: &str =
    "This step is set to Ask me. Run it does the step now; Skip it leaves it out.";

/// The lead of a card's id after the Item's: `<item>-ask-<step>-<k>`.
const ASK_LEAD: &str = "-ask-";

/// The step `work` begins for `item` (the router's table, see the module head): none for work
/// inside a step (a fix round, a relay, a read), for the Checks and the Review on a PR (step
/// 12's rounds; not on a taken-over PR) and for the steps the rules ask themselves (12, 14).
#[must_use]
pub(crate) fn entry_step(work: &Work, item: &Item) -> Option<BuiltInStep> {
    // A taken-over PR's branch is the bot's (Review desk Task 18b): the Worker's own commit's
    // Checks and push are steps the user may want to see first. A fix round's are not: step
    // 12's card before the round already asked, and one round asks once.
    let in_a_round = item.pr.as_ref().is_some_and(|pr| pr.open_round.is_some());
    let before_the_pr = item.pr.is_none() || (flow::taken_over(item) && !in_a_round);
    match work {
        Work::Stop {
            then: Some(then), ..
        } => entry_step(then, item),
        Work::Claim { .. } => Some(BuiltInStep::Claim),
        Work::Dispatch {
            kind: StartKind::First,
            ..
        } => Some(BuiltInStep::Implement),
        // The Research session's start is step R1 (P4 Task 7).
        Work::Dispatch {
            kind: StartKind::Agent { role: Role::Cause },
            ..
        } => Some(BuiltInStep::Investigate),
        Work::RunChecks { .. } if before_the_pr => Some(BuiltInStep::Checks),
        Work::RunReview { .. } if before_the_pr => Some(BuiltInStep::Review),
        Work::Push { .. } if before_the_pr => Some(BuiltInStep::Publish),
        _ => None,
    }
}

/// The steps `work` begins for Item `item` of `state`, in order: a first start claims (when its
/// claim is due), sets up the workspace and implements; any other work its [`entry_step`].
fn steps_of(state: &HudState, work: &Work, item: &Item) -> Vec<BuiltInStep> {
    match entry_step(work, item) {
        Some(BuiltInStep::Implement) => {
            // The dispatch puts a start that claims at step 4 (a skipped claim enters 7).
            let claims =
                item.step == Some(FlowStep::Claim) && claim::due(item, state.workspace.began_at());
            let mut steps = Vec::new();
            if claims {
                steps.push(BuiltInStep::Claim);
            }
            steps.extend([BuiltInStep::Workspace, BuiltInStep::Implement]);
            steps
        }
        Some(step) => vec![step],
        None => Vec::new(),
    }
}

/// The commit `work` runs at (the Checks, the Review, the publish), which a Run when on the
/// change reads.
fn sha_of(work: &Work) -> Option<&str> {
    match work {
        Work::Stop {
            then: Some(then), ..
        } => sha_of(then),
        Work::RunChecks { sha, .. } | Work::RunReview { sha, .. } | Work::Push { sha, .. } => {
            Some(sha)
        }
        _ => None,
    }
}

/// Whether step `step` of Item `id` (`item`, in `state`) asks first ([`Judged::AsksFirst`]) at
/// the commit `at`.
fn asks_first(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &Item),
    step: BuiltInStep,
    at: Option<&str>,
) -> bool {
    flow::step_verdict(state, inbox, (Some(id), item), step, at) == Judged::AsksFirst
}

/// The id prefix of Item `id`'s Ask me card of `step`: `<item>-ask-<step>`.
fn prefix(id: &ItemId, step: BuiltInStep) -> String {
    format!("{}{ASK_LEAD}{}", id.as_str(), step.number())
}

/// The step an Ask me card (id `qid`) asks about: a `confirm` whose id is
/// `<its item>-ask-<step>-<k>`; none for any other Question.
#[must_use]
pub(crate) fn card_step(qid: &QuestionId, question: &Question) -> Option<BuiltInStep> {
    let item = question
        .item()
        .filter(|_| matches!(question, Question::Confirm { .. }))?;
    let (step, k) = qid
        .as_str()
        .strip_prefix(&format!("{}{ASK_LEAD}", item.as_str()))?
        .rsplit_once('-')?;
    let digits = !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit());
    BuiltInStep::ALL
        .iter()
        .copied()
        .find(|known| known.number() == step)
        .filter(|_| digits)
}

/// Whether `question` (id `qid`) is an Ask me card ([`card_step`]).
#[must_use]
pub(crate) fn is_ask_card(qid: &QuestionId, question: &Question) -> bool {
    card_step(qid, question).is_some()
}

/// The answers Item `item`'s card of `step` offers: Run it, Skip it where `skip`, Stop where
/// the Item can still block (not after the merge, step 14).
fn options(step: BuiltInStep, skip: bool) -> Vec<String> {
    let mut options = vec![RUN_IT.to_owned()];
    if skip {
        options.push(SKIP_IT.to_owned());
    }
    if step != BuiltInStep::AfterMerge {
        options.push(STOP.to_owned());
    }
    options
}

/// The Ask me card of `step` for Item `id` (`item`), asked at `now`; with Skip it when the
/// step may be skipped.
fn card(id: &ItemId, item: &Item, (step, skip): (BuiltInStep, bool), now: &Timestamp) -> Question {
    Question::Confirm {
        item: Some(id.clone()),
        repo: None,
        question: format!(
            "Run {} for {}?",
            step.name(),
            super::super::dispatch::who(item)
        ),
        recommended: Some(RUN_IT.to_owned()),
        why: None,
        evidence: if step == BuiltInStep::AfterMerge {
            AFTER_MERGE_EVIDENCE
        } else {
            EVIDENCE
        }
        .to_owned(),
        options: options(step, skip),
        draft: None,
        items: None,
        window: None,
        asked_at: now.clone(),
    }
}

/// Whether `item`'s `next` is the card's own line.
fn asks_line(item: &Item) -> bool {
    item.next
        .as_deref()
        .is_some_and(|next| next.starts_with(ASKS_BEFORE))
}

/// Whether `ask` still holds the Item: its card waits, or its Stop blocked the Item.
fn holds(ask: &StepAsk) -> bool {
    ask.waits || ask.stopped.is_some()
}

/// Asks Item `id`'s card of `step` in `next` (`live` the Questions before the commit), its
/// `held` work kept on the Item: the Item's `next` its line (none for the claim's card) and the
/// one it had kept. The card's id; none when it could not be asked.
fn ask_card(
    next: &mut HudState,
    (live, inbox): (
        &BTreeMap<QuestionId, Question>,
        &BTreeMap<InboxId, InboxDoc>,
    ),
    id: &ItemId,
    (step, held): (BuiltInStep, Vec<Work>),
    now: &Timestamp,
) -> Option<(QuestionId, StepAsk)> {
    let item = next.items.get(id)?;
    let skip = flow::may_be_skipped(&flow::of_item(next, inbox, item), step);
    let question = card(id, item, (step, skip), now);
    let before = if asks_line(item) {
        item.step_ask.as_ref().and_then(|ask| ask.before.clone())
    } else {
        item.next.clone()
    };
    let qid = ask(next, live, inbox, &prefix(id, step), question)?;
    let item = next.items.get_mut(id)?;
    if !matches!(step, BuiltInStep::Claim | BuiltInStep::AfterMerge) {
        item.next = Some(format!("{ASKS_BEFORE}{}", step.name()));
    }
    let ask = StepAsk {
        step,
        question: Some(qid.clone()),
        waits: true,
        held,
        before,
        stopped: None,
        worker: None,
        round: None,
        skipped: false,
        merged: None,
    };
    Some((qid, ask))
}

/// `patch` with the work of each step that asks first held behind its Ask me card (see the
/// module head).
#[must_use]
pub(crate) fn asked_out(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    mut patch: Patch,
) -> Patch {
    let after = patch.state.as_ref().unwrap_or(state);
    let touches = patch.work.iter().any(|work| {
        work.item()
            .and_then(|id| after.items.get(id))
            .is_some_and(|item| entry_step(work, item).is_some())
    });
    if !touches {
        return patch;
    }
    let mut next = after.clone();
    let mut passing = Vec::new();
    for work in std::mem::take(&mut patch.work) {
        let Some(id) = work.item().cloned() else {
            passing.push(work);
            continue;
        };
        match route(&mut next, (&state.questions, inbox), &id, &work, now) {
            Routed::Passes => passing.push(work),
            Routed::Held => {}
            Routed::Asked(qid) => patch.asked.push(qid),
        }
    }
    patch.work = passing;
    if next != *state {
        patch.state = Some(next);
    }
    patch
}

/// What the router does with one piece of work of Item `id`.
enum Routed {
    /// It goes out.
    Passes,
    /// It waits behind an open card.
    Held,
    /// It waits behind a new card, asked.
    Asked(QuestionId),
}

/// Routes `work` of Item `id` in `next` (see [`asked_out`]).
fn route(
    next: &mut HudState,
    (live, inbox): (
        &BTreeMap<QuestionId, Question>,
        &BTreeMap<InboxId, InboxDoc>,
    ),
    id: &ItemId,
    work: &Work,
    now: &Timestamp,
) -> Routed {
    let Some(item) = next.items.get(id) else {
        return Routed::Passes;
    };
    let steps = steps_of(next, work, item);
    let Some(first) = steps.first().copied() else {
        return Routed::Passes;
    };
    let asking = steps.iter().copied().find(|step| {
        !item.granted_steps.contains(step)
            && asks_first(next, inbox, (id, item), *step, sha_of(work))
    });
    let open = item
        .step_ask
        .as_ref()
        .is_some_and(|ask| holds(ask) && (steps.contains(&ask.step) || asking.is_some()));
    let Some(item) = next.items.get_mut(id) else {
        return Routed::Passes;
    };
    // The Item moved on: a grant of an earlier step is spent. The Review's fix rounds before
    // the PR run the Checks again, so the Review keeps step 8's grant (Task 4 re-review).
    item.granted_steps.retain(|granted| {
        *granted >= first || (first == BuiltInStep::Review && *granted == BuiltInStep::Checks)
    });
    if open {
        if let Some(ask) = item.step_ask.as_mut() {
            hold(&mut ask.held, work.clone());
        }
        return Routed::Held;
    }
    let Some(step) = asking else {
        return Routed::Passes;
    };
    match ask_card(next, (live, inbox), id, (step, vec![work.clone()]), now) {
        Some((qid, ask)) => {
            if let Some(item) = next.items.get_mut(id) {
                item.step_ask = Some(ask);
            }
            Routed::Asked(qid)
        }
        None => Routed::Passes,
    }
}

/// `work` held in `held`, once: the same piece again is not held twice, and a newer start or
/// resume of the Item's Worker (a restart's re-send) takes the old one's place, as the pause's
/// `hold_in` does; any other piece is added.
fn hold(held: &mut Vec<Work>, work: Work) {
    if held.contains(&work) {
        return;
    }
    let pending = |work: &Work| match work {
        Work::Stop {
            then: Some(then), ..
        } => matches!(**then, Work::Dispatch { .. } | Work::Resume { .. }),
        Work::Dispatch { .. } | Work::Resume { .. } => true,
        _ => false,
    };
    match held.iter_mut().find(|old| pending(old) && pending(&work)) {
        Some(old) => *old = work,
        None => held.push(work),
    }
}

/// Item `id`'s Ask me card `qid` in `state`, when its Item waits on it: the step and whether
/// Skip it is offered.
#[must_use]
pub(crate) fn open_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    qid: &QuestionId,
) -> Option<(BuiltInStep, bool)> {
    let item = state.items.get(id)?;
    let ask = item
        .step_ask
        .as_ref()
        .filter(|ask| ask.question.as_ref() == Some(qid) && ask.waits)?;
    let skip = flow::may_be_skipped(&flow::of_item(state, inbox, item), ask.step);
    Some((ask.step, skip))
}

/// An answer on the Ask me card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Run it.
    RunIt,
    /// Skip it.
    SkipIt,
    /// Stop.
    Stop,
}

/// Whether `work` is a first start of the Item's Worker, or of its Research session.
fn is_first_start(work: &Work) -> bool {
    match work {
        Work::Stop {
            then: Some(then), ..
        } => is_first_start(then),
        Work::Dispatch {
            kind: StartKind::First | StartKind::Agent { role: Role::Cause },
            ..
        } => true,
        _ => false,
    }
}

/// The answer on Item `id`'s open Ask me card (see the module head); `state` holds the card
/// ([`open_card`]).
#[must_use]
pub(crate) fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    answer: Answer,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let step = state.items.get(id)?.step_ask.as_ref()?.step;
    match step {
        BuiltInStep::Follow => return round_answered(state, id, answer, ctx),
        BuiltInStep::AfterMerge => return after_merge_answered(state, inbox, id, answer, ctx),
        _ => {}
    }
    let now = ctx.wake.now;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut ask = item.step_ask.take()?;
    let (mine, others): (Vec<Work>, Vec<Work>) = std::mem::take(&mut ask.held)
        .into_iter()
        .partition(|work| steps_of(state, work, item).contains(&step));
    let mut work = Vec::new();
    match answer {
        Answer::RunIt => {
            restore_next(item, &mut ask);
            grant(item, step);
            item.add_line(now, format!("{RUN_IT}: {}", step.name()));
            work.extend(mine);
        }
        Answer::SkipIt => {
            restore_next(item, &mut ask);
            item.granted_steps.retain(|granted| *granted != step);
            super::skipped_once(item, step, &SkipWhy::YouSkipped, now);
            let (dropped, kept): (Vec<Work>, Vec<Work>) = mine
                .into_iter()
                .partition(|work| entry_step(work, item) == Some(step));
            work.extend(dropped.iter().filter_map(bare_stop));
            work.extend(go_on(state, inbox, (id, item), &dropped, ctx));
            work.extend(kept);
        }
        Answer::Stop => {
            let line = format!("{STOPPED_BEFORE}{}", step.name());
            ask.stopped = Some(item.class);
            ask.waits = false;
            ask.held = mine
                .into_iter()
                .chain(std::mem::take(&mut ask.held))
                .collect();
            if ask.held.iter().any(is_first_start) {
                // The start is taken back: its Worker goes, so its agent place is free, and the
                // RETRY starts it again through the dispatch.
                work.extend(ask.held.iter().filter_map(bare_stop));
                ask.held.clear();
                item.worker = None;
                enter_step(item, None, now);
            } else if let Some(worker) = item.worker.as_mut() {
                ask.worker = Some(worker.state);
                worker.state = WorkerState::Failed;
            }
            item.class = Class::Blocked;
            item.next = Some(line.clone());
            item.add_line(now, line);
            item.step_ask = Some(ask);
            return Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            });
        }
    }
    work.extend(others);
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// `item` granted `step`, once.
fn grant(item: &mut Item, step: BuiltInStep) {
    if !item.granted_steps.contains(&step) {
        item.granted_steps.push(step);
    }
}

/// `item`'s `next` back to the one it had before the card, while it is still the card's.
fn restore_next(item: &mut Item, ask: &mut StepAsk) {
    if asks_line(item) {
        item.next = ask.before.take();
    }
}

/// What follows a step the user skipped, its held work `held` dropped: the Checks and the
/// Review go on as their pass would ([`checks_go_on`]: the Review, the QA, the publish); a
/// skipped claim enters Implement, as the claim's outcome would.
fn go_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    held: &[Work],
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let inner = |work: &Work| match work {
        Work::Stop {
            then: Some(then), ..
        } => (**then).clone(),
        other => other.clone(),
    };
    let mut work = Vec::new();
    for piece in held.iter().map(inner) {
        match piece {
            Work::RunChecks { sha, .. } => {
                work.extend(checks_go_on(
                    state,
                    inbox,
                    id,
                    item,
                    &sha,
                    (ctx.write_guard, ctx.wake.now),
                ));
            }
            Work::RunReview { sha, .. } => {
                item.review = Some(ReviewRecord {
                    sha: sha12(&sha).to_owned(),
                    status: ReviewStatus::Passed,
                    findings: Vec::new(),
                    ran: Vec::new(),
                    not_run: Vec::new(),
                });
                work.extend(checks_go_on(
                    state,
                    inbox,
                    id,
                    item,
                    &sha,
                    (ctx.write_guard, ctx.wake.now),
                ));
            }
            Work::Claim { .. } if item.step == Some(FlowStep::Claim) => {
                enter_step(item, Some(FlowStep::Implement), ctx.wake.now);
            }
            _ => {}
        }
    }
    work
}

/// The user's RETRY on Item `id` (`item`) its Ask me card's Stop blocked; none for any other
/// Item. `state` is the commit's state with the Item's new copy of its flow (D3): the step is
/// judged again on it. Skipped now: the line `skipped <step>: <why>` and the step's pass path.
/// Else the Class, the `next` and the Worker come back, the step is granted (the RETRY is the
/// Yes) and its work goes; a taken-back start goes through the dispatch, which claims and
/// starts it.
pub(crate) fn retry_stopped(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    ctx: &WorkContext<'_>,
) -> Option<Vec<Work>> {
    let now = ctx.wake.now;
    let ask = item.step_ask.take_if(|ask| ask.stopped.is_some())?;
    item.class = ask.stopped.unwrap_or(item.class);
    item.next.clone_from(&ask.before);
    if let (Some(state), Some(worker)) = (ask.worker, item.worker.as_mut()) {
        worker.state = state;
    }
    let step = ask.step;
    if step == BuiltInStep::Follow {
        grant(item, step);
        item.add_line(now, format!("{RUN_IT}: {}", step.name()));
        return Some(read_the_pr(id, item));
    }
    let at = ask.held.iter().find_map(sha_of).map(str::to_owned);
    if let Judged::Skipped(why) =
        flow::step_verdict(state, inbox, (Some(id), item), step, at.as_deref())
    {
        super::skipped_once(item, step, &why, now);
        let (dropped, kept): (Vec<Work>, Vec<Work>) = ask
            .held
            .into_iter()
            .partition(|work| entry_step(work, item) == Some(step));
        let mut work: Vec<Work> = dropped.iter().filter_map(bare_stop).collect();
        work.extend(go_on(state, inbox, (id, item), &dropped, ctx));
        work.extend(kept);
        return Some(work);
    }
    grant(item, step);
    if ask.held.is_empty() {
        // A taken-back start: the steps of the start are the user's Yes too.
        for step in [
            BuiltInStep::Claim,
            BuiltInStep::Workspace,
            BuiltInStep::Implement,
        ] {
            grant(item, step);
        }
    }
    item.add_line(now, format!("{RUN_IT}: {}", step.name()));
    Some(ask.held)
}

/// `state` with Item `id`'s Ask me card gone (a skip, Stop the agent): its held work dropped
/// and its open card taken back; the stops that work carried, bare.
pub(crate) fn drop_ask(state: &mut HudState, id: &ItemId) -> Vec<Work> {
    let Some(ask) = state
        .items
        .get_mut(id)
        .and_then(|item| item.step_ask.take())
    else {
        return Vec::new();
    };
    if let Some(question) = &ask.question {
        state.questions.remove(question);
    }
    ask.held.iter().filter_map(bare_stop).collect()
}

/// Whether Item `item`'s Ask me card holds a start of its Worker.
#[must_use]
pub(crate) fn holds_a_start(item: &Item) -> bool {
    item.step_ask.as_ref().is_some_and(|ask| {
        ask.held
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. }) || work.runs_a_worker())
    })
}

/// The read of Item `id`'s PR (`item`'s), which takes the follow's next step; none without one.
fn read_the_pr(id: &ItemId, item: &Item) -> Vec<Work> {
    item.repo_name()
        .zip(item.pr.as_ref().map(|pr| pr.number))
        .map(|(repo, number)| Work::read_pr(id, repo, number))
        .into_iter()
        .collect()
}

// -------------------------------------------------------------------------------------------
// Step 12: before each fix round.

/// What step 12's Ask me says of a fix round on Item `id`'s PR at `head` (R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Round {
    /// The round goes: Automatic, or the user's Run it for one round (spent when it is sent).
    Goes,
    /// Its card waits for the answer, or its Stop blocked the Item.
    Waits,
    /// The user skipped the round at this head: the PR waits on the user.
    Skipped,
    /// The card is asked now.
    Asks,
}

/// Step 12's word on a fix round of Item `id` (in `next`) at the PR's `head`.
pub(crate) fn round(
    next: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    head: &str,
) -> Round {
    let Some(item) = next.items.get(id) else {
        return Round::Goes;
    };
    if round_skipped(item, head) {
        return Round::Skipped;
    }
    if !asks_first(next, inbox, (id, item), BuiltInStep::Follow, None) {
        return Round::Goes;
    }
    let ask = item
        .step_ask
        .as_ref()
        .filter(|ask| ask.step == BuiltInStep::Follow);
    if ask.is_some_and(|ask| ask.stopped.is_some() || ask.waits) {
        return Round::Waits;
    }
    // Run it's grant covers the round; the round's send spends it (`rules::fixed`).
    if item.granted_steps.contains(&BuiltInStep::Follow) {
        return Round::Goes;
    }
    Round::Asks
}

/// Whether the user skipped the round of Item `item`'s PR at `head` on step 12's card: its PR
/// waits on the user there.
#[must_use]
pub(crate) fn round_skipped(item: &Item, head: &str) -> bool {
    item.step_ask.as_ref().is_some_and(|ask| {
        ask.step == BuiltInStep::Follow && ask.skipped && ask.round.as_deref() == Some(sha12(head))
    })
}

/// Asks step 12's card on Item `id` (in `next`, `live` the Questions before) before its round at
/// `head`; the card's id.
pub(crate) fn ask_round(
    next: &mut HudState,
    (live, inbox): (
        &BTreeMap<QuestionId, Question>,
        &BTreeMap<InboxId, InboxDoc>,
    ),
    id: &ItemId,
    head: &str,
    now: &Timestamp,
) -> Option<QuestionId> {
    let (qid, mut ask) = ask_card(
        next,
        (live, inbox),
        id,
        (BuiltInStep::Follow, Vec::new()),
        now,
    )?;
    ask.round = Some(sha12(head).to_owned());
    next.items.get_mut(id)?.step_ask = Some(ask);
    Some(qid)
}

/// The answer on step 12's card: Run it grants one round and reads the PR (the follow sends
/// it); Skip it leaves the round at that head to the user; Stop blocks the Item (its RETRY
/// grants one round).
fn round_answered(
    state: &HudState,
    id: &ItemId,
    answer: Answer,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut ask = item.step_ask.take()?;
    let step = BuiltInStep::Follow;
    ask.waits = false;
    match answer {
        Answer::RunIt => {
            restore_next(item, &mut ask);
            grant(item, step);
            item.add_line(now, format!("{RUN_IT}: {}", step.name()));
        }
        Answer::SkipIt => {
            restore_next(item, &mut ask);
            super::skipped_once(item, step, &SkipWhy::YouSkipped, now);
            ask.skipped = true;
            item.step_ask = Some(ask);
        }
        Answer::Stop => {
            let line = format!("{STOPPED_BEFORE}{}", step.name());
            ask.stopped = Some(item.class);
            if let Some(worker) = item.worker.as_mut() {
                ask.worker = Some(worker.state);
                worker.state = WorkerState::Failed;
            }
            item.class = Class::Blocked;
            item.next = Some(line.clone());
            item.add_line(now, line);
            item.step_ask = Some(ask);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
    }
    let work = read_the_pr(id, next.items.get(id)?);
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

// -------------------------------------------------------------------------------------------
// Step 14: in the merge's commit.

/// Whether step 14 of Item `id` waits for its Ask me card in `state`: it asks first and the
/// user has not said Run it, or its card is open.
#[must_use]
pub(crate) fn after_merge_waits(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> bool {
    state.items.get(id).is_some_and(|item| {
        item.step_ask
            .as_ref()
            .is_some_and(|ask| ask.step == BuiltInStep::AfterMerge && ask.waits)
            || (!item.granted_steps.contains(&BuiltInStep::AfterMerge)
                && asks_first(state, inbox, (id, item), BuiltInStep::AfterMerge, None))
    })
}

/// Asks step 14's card on Item `id` (in `next`, `live` the Questions before), for the merge of
/// its PR `number` that closes `closes`; none when it is open already.
pub(crate) fn after_merge(
    next: &mut HudState,
    (live, inbox): (
        &BTreeMap<QuestionId, Question>,
        &BTreeMap<InboxId, InboxDoc>,
    ),
    id: &ItemId,
    (number, closes): (u32, &[IssueKey]),
    now: &Timestamp,
) -> Option<QuestionId> {
    let open = next
        .items
        .get(id)?
        .step_ask
        .as_ref()
        .is_some_and(|ask| ask.step == BuiltInStep::AfterMerge && ask.waits);
    if open {
        return None;
    }
    let (qid, mut ask) = ask_card(
        next,
        (live, inbox),
        id,
        (BuiltInStep::AfterMerge, Vec::new()),
        now,
    )?;
    ask.merged = Some((number, closes.to_vec()));
    next.items.get_mut(id)?.step_ask = Some(ask);
    Some(qid)
}

/// The answer on step 14's card: Run it follows the merge up (`rules::merge_follow_up`, the step
/// granted); Skip it takes the step-14-off path (no card move, no close, no cherry-pick, the
/// clean up at once). No Stop: a merged Item cannot block.
fn after_merge_answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    answer: Answer,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let step = BuiltInStep::AfterMerge;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let ask = item.step_ask.take()?;
    let (number, closes) = ask.merged.clone()?;
    let (work, asked) = match answer {
        Answer::RunIt => {
            grant(item, step);
            item.add_line(now, format!("{RUN_IT}: {}", step.name()));
            let (mut work, asked) =
                super::merge_follow_up(state, inbox, &mut next, id, number, &closes, ctx)?;
            // A child's merge may close its umbrella: each umbrella's children are read, as the
            // merge's follow-up without the card reads them (Task 4 re-review).
            work.extend(super::umbrella_reads(
                &next,
                inbox,
                ctx.write_guard,
                |_, _| true,
            ));
            (work, asked)
        }
        Answer::SkipIt => {
            let began_at = state.workspace.began_at();
            let work = super::after_merge_skipped(
                (state, inbox),
                id,
                item,
                (&SkipWhy::YouSkipped, began_at),
                ctx,
            );
            (work, Vec::new())
        }
        Answer::Stop => return None,
    };
    Some(Patch {
        state: Some(next),
        work,
        asked,
        ..Patch::default()
    })
}
