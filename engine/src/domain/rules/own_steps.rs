//! Own steps run (user-flow P4 Task 5, D13, D14; the pure texts, cards and parse are
//! `own_step`'s). Each of the five points enters its own steps in the flow's order
//! ([`enter`], from the Item's copy of its flow, each step's verdict read through
//! `flow::own_step_verdict`), and goes on to the built-in step after the point once they are
//! all passed ([`go_on_at`]):
//!
//! - after the plan: before the Item's first start (the router [`routed`] holds the start on
//!   the point's record until its own steps pass); a fresh agent reads the approved plan;
//! - after implement: every agent commit (`READY:`, `FIXED:`, `QA:`), a PR's fix round's too
//!   (Ruling R14 of P4), before the Checks; not a cherry-pick's;
//! - before the PR: once, before the first publish (`checks_go_on`'s end);
//! - after CI is green: the follow's merge or MERGE? card at the PR's head, which a passed own
//!   step reads again (a `ReadPr`); the merge drops its record and its card;
//! - after the merge: the merge's follow-up (step 14), which a passed own step reads again.
//!
//! One record per point (`Item.ownRuns`, engine-only, carried with the Item's run): a command
//! is a [`Work::RunOwnCommand`] (a read: it runs under the write guard), a fresh agent a
//! [`Work::AskFreshAgent`] and a review a [`Work::RunOwnReview`], an agent step to the session
//! the `step: <name>: <text>` message (`resume_for_checks`, as a fix round is sent), whose
//! `READY:` passes it, and a gate its gold `confirm`. Under the write guard a fresh agent, a
//! review and a session step write their "would …" line and are held, a pass only while the
//! guard is on. A command, a fresh agent and a review pass at one commit (a new commit runs them
//! again); a gate and a session step once. An own step set to Ask me asks its card first
//! (`<item>-ask-<o k>-<k>`: Run it, Skip it, Stop; after the merge no Stop). A result counts only
//! while its Item waits on that run (not ended, its `next` that run's): a Skip clears the
//! records, and Stop the agent fails them "stopped by you", so no late result moves the Item.
//!
//! A fail (a command that failed, a fresh agent's FAIL, a review's blocking findings) goes to
//! the session as a fix round (the step's fix rounds, default 3; on a PR a round of its own),
//! and the session's end runs the step again when the Item reaches its point; past the rounds
//! the Item's one escalation, as the Checks' (Ruling R13 of P4, [`escalation`]: a new session on
//! a stronger model, or its ceiling card); then, or with no session (after the plan, after the
//! merge), for a run that could not run, and after If it fails' own Retry, the step's If it
//! fails ([`if_fails`]): Stop blocks the Item (no `Push` or `OpenPr` follows; RETRY runs the
//! step again, [`retry`]), Retry runs it once more by itself, Ask me asks the failure card
//! (`fail-<item>-<k>`), Skip goes on with `skipped <name>: <reason>`. After the merge the Item
//! cannot block (Ruling R12 of P4): Ask me asks the failure card with Retry and Skip this step,
//! and Stop or a gate's Stop takes the step-14-off path.

use std::collections::BTreeMap;

use super::super::HudState;
use super::super::asked::ask;
use super::super::checks::{self, ChecksResult};
use super::super::clean_up::{IgnoredAtChecks, IgnoredRead};
use super::super::fix_round;
use super::super::flow::{self, IfFails, Judged, OwnPoint, OwnStep, OwnStepKind, SkipWhy};
use super::super::flow_step::FlowStep;
use super::super::ids::{InboxId, ItemId, OwnStepId, QuestionId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::item::{Class, Item, OwnPhase, OwnRun, RoundCause, WorkerState};
use super::super::own_step::{self, FreshVerdict};
use super::super::question::Question;
use super::super::review::{self, ReviewResult};
use super::super::step_strip::enter_step;
use super::super::worker::{StartKind, WorkerName, sha12};
use super::pause::bare_stop;
use super::{Patch, Work, WorkContext};

/// The lead of the `next` of an Item whose own step's Ask me card asks.
const ASKS_BEFORE: &str = "asks you before ";

/// The lead of the `next` of an Item whose gate asks.
const ASKS_AT: &str = "asks you at ";

/// What a point's own steps came to for the Item.
pub(super) enum Entry {
    /// Every own step of the point passed (or none is set): the built-in step after it goes on.
    GoOn,
    /// An own step's work goes out.
    Work(Vec<Work>),
    /// An own step runs, or a card of it waits: nothing goes out now.
    Waits,
}

/// How one own step began.
enum Begun {
    Work(Vec<Work>),
    Waits,
    /// It passed at once (the write guard's "would …" line, no reviewer set).
    Passed,
}

/// The own steps of `point` for Item `id` (`item`, in the commit's state; `state` the state
/// before it) at the commit `sha` (see the module head): a step in flight waits, a step whose
/// fix ended runs again, else the next own step not passed begins; [`Entry::GoOn`] once none is
/// left.
pub(super) fn enter(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    point: OwnPoint,
    sha: Option<&str>,
    (guarded, now): (bool, &Timestamp),
) -> Entry {
    let flow = flow::of_item(state, inbox, item);
    if let Some(run) = own_step::run_at(item, point).cloned() {
        let own = own_step::step_of(&flow, &run.step).cloned();
        match (&run.phase, own) {
            (OwnPhase::Passed, _) | (_, None) => {}
            (_, Some(own)) if own_step::passed(item, &own, sha, guarded) => {}
            (OwnPhase::Again, Some(own)) => {
                match begin(state, inbox, (id, item), (&own, point), sha, (guarded, now)) {
                    Begun::Work(work) => return Entry::Work(work),
                    Begun::Waits => return Entry::Waits,
                    Begun::Passed => {}
                }
            }
            _ => return Entry::Waits,
        }
    }
    for own in own_step::at_point(&flow, point) {
        if own_step::passed(item, own, sha, guarded) {
            continue;
        }
        let verdict = flow::own_step_verdict(state, inbox, (Some(id), item), &own.id, sha);
        if let Judged::Skipped(why) = &verdict {
            if why.is_a_choice() {
                item.add_once(now, format!("skipped {}: {why}", own.name), None);
            }
            continue;
        }
        let granted = own_step::run_of(item, &own.id).is_some_and(|run| run.granted);
        if verdict == Judged::AsksFirst && !granted {
            let run = fresh_run(item, own, point, sha, OwnPhase::Asks);
            put(item, run);
            item.next = Some(format!("{ASKS_BEFORE}{}", own.name));
            return Entry::Waits;
        }
        match begin(state, inbox, (id, item), (own, point), sha, (guarded, now)) {
            Begun::Work(work) => return Entry::Work(work),
            Begun::Waits => return Entry::Waits,
            Begun::Passed => {}
        }
    }
    Entry::GoOn
}

/// The point's own steps for Item `id` (`item`) at `sha` ([`enter`]), then, once all passed,
/// the built-in step after the point: the Checks (after implement), the publish (before the
/// PR), the PR read again (after CI is green, after the merge: the follow goes on), or the
/// start the point held (after the plan).
pub(super) fn go_on_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    point: OwnPoint,
    sha: Option<&str>,
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    match enter(state, inbox, (id, item), point, sha, (guarded, now)) {
        Entry::Work(work) => work,
        Entry::Waits => Vec::new(),
        Entry::GoOn => {
            let held = take_run(item, point)
                .map(|run| run.held)
                .unwrap_or_default();
            match (point, sha) {
                (OwnPoint::AfterPlan, _) => held,
                (OwnPoint::AfterImplement, Some(sha)) => {
                    super::checks_begin(state, inbox, id, item, sha, (guarded, now))
                }
                (OwnPoint::BeforePr, Some(sha)) => super::publish_begin(id, item, sha, now),
                (OwnPoint::AfterCiGreen | OwnPoint::AfterMerge, _) => read_the_pr(id, item),
                _ => Vec::new(),
            }
        }
    }
}

/// Item `id`'s PR read again: the follow goes on after an own step.
fn read_the_pr(id: &ItemId, item: &Item) -> Vec<Work> {
    item.repo_name()
        .zip(item.pr.as_ref().map(|pr| pr.number))
        .map(|(repo, number)| Work::read_pr(id, repo, number))
        .into_iter()
        .collect()
}

/// A record of `own` at `point` and `sha` in `phase`, keeping the counts and the held work of a
/// record of the same step (or of the point) before it.
fn fresh_run(
    item: &Item,
    own: &OwnStep,
    point: OwnPoint,
    sha: Option<&str>,
    phase: OwnPhase,
) -> OwnRun {
    let before = own_step::run_at(item, point);
    let same = before.filter(|run| run.step == own.id);
    OwnRun {
        step: own.id.clone(),
        point,
        sha: sha.map(|sha| sha12(sha).to_owned()),
        rounds: same.map_or(0, |run| run.rounds),
        retried: same.is_some_and(|run| run.retried),
        granted: same.is_some_and(|run| run.granted),
        escalated: same.is_some_and(|run| run.escalated),
        escalates: None,
        phase,
        card: None,
        held: before.map(|run| run.held.clone()).unwrap_or_default(),
    }
}

/// `run` as the record of its point on `item` (the point's one record).
fn put(item: &mut Item, run: OwnRun) {
    item.own_runs.retain(|old| old.point != run.point);
    item.own_runs.push(run);
}

/// The record of `point` taken off `item`.
fn take_run(item: &mut Item, point: OwnPoint) -> Option<OwnRun> {
    let at = item.own_runs.iter().position(|run| run.point == point)?;
    Some(item.own_runs.remove(at))
}

/// `own` (at `point`) begins for Item `id` (`item`) at `sha` (see the module head).
fn begin(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    sha: Option<&str>,
    (guarded, now): (bool, &Timestamp),
) -> Begun {
    let name = own.name.clone();
    match &own.kind {
        OwnStepKind::Command { .. } => {
            let Some(sha) = sha else {
                return failed_now(
                    state,
                    inbox,
                    (id, item),
                    (own, point),
                    &own_step::did_not_run(&name, "no commit to run it at"),
                    (guarded, now),
                );
            };
            put(item, fresh_run(item, own, point, Some(sha), OwnPhase::Runs));
            item.next = Some(own_step::running(&name, Some(sha)));
            Begun::Work(vec![Work::RunOwnCommand {
                item: id.clone(),
                step: own.id.clone(),
                sha: sha12(sha).to_owned(),
            }])
        }
        OwnStepKind::SessionAgent { text } => {
            if guarded {
                // Held, not passed: once the guard is off it runs (review M5).
                let line = format!("would send {}", own_step::sent_line(&name));
                return held_by_the_guard(item, own, sha, line, now);
            }
            let message = own_step::step_text(own, text);
            match super::resume_for_checks(id, item, message, now) {
                Some(work) => {
                    put(item, fresh_run(item, own, point, sha, OwnPhase::Sent));
                    item.add_line(now, own_step::sent_line(&name));
                    Begun::Work(work)
                }
                None => failed_now(
                    state,
                    inbox,
                    (id, item),
                    (own, point),
                    &own_step::did_not_run(&name, "the Item has no session"),
                    (guarded, now),
                ),
            }
        }
        OwnStepKind::FreshAgent { .. } => {
            if guarded {
                return held_by_the_guard(item, own, sha, format!("would run {name}"), now);
            }
            put(item, fresh_run(item, own, point, sha, OwnPhase::Runs));
            item.next = Some(own_step::running(&name, sha));
            Begun::Work(vec![Work::AskFreshAgent {
                item: id.clone(),
                step: own.id.clone(),
                sha: sha.map(|sha| sha12(sha).to_owned()),
            }])
        }
        OwnStepKind::Review { review } => {
            let names: Vec<String> = review
                .runs()
                .iter()
                .map(review::ReviewerSpec::name)
                .collect();
            let Some(sha) = sha else {
                return failed_now(
                    state,
                    inbox,
                    (id, item),
                    (own, point),
                    &own_step::did_not_run(&name, "no commit to review"),
                    (guarded, now),
                );
            };
            if names.is_empty() {
                item.add_line(now, format!("{name}: {}", review::NO_REVIEWERS_SET));
                own_step::mark_passed(item, own, Some(sha));
                return Begun::Passed;
            }
            if guarded {
                let line = format!("{name}: {}", review::would_line(sha, &names));
                return held_by_the_guard(item, own, Some(sha), line, now);
            }
            put(item, fresh_run(item, own, point, Some(sha), OwnPhase::Runs));
            item.next = Some(own_step::running(&name, Some(sha)));
            Begun::Work(vec![Work::RunOwnReview {
                item: id.clone(),
                step: own.id.clone(),
                sha: sha12(sha).to_owned(),
            }])
        }
        OwnStepKind::Gate { .. } => {
            put(item, fresh_run(item, own, point, sha, OwnPhase::Gate));
            item.next = Some(format!("{ASKS_AT}{name}"));
            Begun::Waits
        }
    }
}

/// `own` held by the write guard at `sha`: its "would …" `line` once, and a pass only while the
/// guard is on (review M5).
fn held_by_the_guard(
    item: &mut Item,
    own: &OwnStep,
    sha: Option<&str>,
    line: String,
    now: &Timestamp,
) -> Begun {
    item.add_once(now, line, None);
    own_step::mark_held(item, own, sha);
    Begun::Passed
}

/// `own` failed for Item `id` before it ran (no commit, no session): its If it fails.
fn failed_now(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    reason: &str,
    (guarded, now): (bool, &Timestamp),
) -> Begun {
    let sha = own_step::run_at(item, point).and_then(|run| run.sha.clone());
    put(
        item,
        fresh_run(item, own, point, sha.as_deref(), OwnPhase::Runs),
    );
    match if_fails(
        state,
        inbox,
        (id, item),
        (own, point),
        reason,
        (guarded, now),
    ) {
        Failed::Work(work) => Begun::Work(work),
        Failed::Blocked => Begun::Waits,
        Failed::Skipped => Begun::Passed,
    }
}

/// What a fail came to after If it fails.
enum Failed {
    /// The step runs once more (Retry).
    Work(Vec<Work>),
    /// The Item blocks on it (Stop, Ask me), or takes the step-14-off path after the merge.
    Blocked,
    /// It was skipped: the point goes on.
    Skipped,
}

/// The record of `step` on Item `id` of `state` and the step, while its work runs at `sha` (a
/// command's, a fresh agent's, a review's) and the Item still waits on it (review C1, C2): not
/// ended (a Skip), its `next` still that run's (Stop the agent, a RETRY); none for a late or a
/// second result, as the Checks' result is read.
fn running_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    step: &OwnStepId,
    sha: Option<&str>,
) -> Option<(OwnRun, OwnStep)> {
    let item = state.items.get(id)?;
    if matches!(item.class, Class::Done | Class::Skipped) {
        return None;
    }
    let run = own_step::run_of(item, step)
        .filter(|run| run.phase == OwnPhase::Runs)
        .filter(|run| match (&run.sha, sha) {
            (Some(at), Some(sha)) => checks::same_commit(at, sha),
            (None, None) => true,
            _ => false,
        })?;
    let own = own_step::step_of(&flow::of_item(state, inbox, item), step)?.clone();
    let waits = item.next.as_deref() == Some(own_step::running(&own.name, sha).as_str());
    waits.then(|| (run.clone(), own))
}

/// What a [`Work::RunOwnCommand`] of Item `id`'s step `step` at `sha` came to (see the module
/// head); none when the step no longer runs there.
pub(super) fn command_ran(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, step, sha): (&ItemId, &OwnStepId, &str),
    (result, ignored): (&ChecksResult, Option<&IgnoredRead>),
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let (run, own) = running_at(state, inbox, id, step, Some(sha))?;
    let point = run.point;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    // What the command wrote is the engine's, not the agent's (Ruling R46).
    item.checked_ignored = WorkerName::of_item(item)
        .map(|name| IgnoredAtChecks::after(item.checked_ignored.as_ref(), &name, ignored));
    let work = match result {
        ChecksResult::Passed => passed(
            state,
            inbox,
            (id, item),
            (&own, point),
            Some(sha),
            guard_now(ctx),
        ),
        ChecksResult::NotRun(reason) => {
            let reason = own_step::did_not_run(&own.name, reason);
            fail_work(if_fails(
                state,
                inbox,
                (id, item),
                (&own, point),
                &reason,
                guard_now(ctx),
            ))
        }
        ChecksResult::Failed {
            command,
            code,
            tail,
        } => {
            let text = own_step::command_fix_text(&own.name, command, sha, *code, tail);
            fix_round_of(
                state,
                inbox,
                (id, item),
                (&own, point),
                (command, text),
                guard_now(ctx),
            )
        }
        ChecksResult::Uncommitted { head, dirty } => {
            let text = checks::commit_text(head, sha, dirty);
            fix_round_of(
                state,
                inbox,
                (id, item),
                (&own, point),
                (checks::UNCOMMITTED, text),
                guard_now(ctx),
            )
        }
    };
    Some(escalation(
        state,
        inbox,
        id,
        Patch {
            state: Some(next),
            work,
            ..Patch::default()
        },
        ctx,
    ))
}

/// What a [`Work::AskFreshAgent`] of Item `id`'s step `step` came to; none when the step no
/// longer runs there. A call that gave no verdict is a run that could not run, never a FAIL.
pub(super) fn fresh_answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, step, sha): (&ItemId, &OwnStepId, Option<&str>),
    outcome: &Result<FreshVerdict, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let (run, own) = running_at(state, inbox, id, step, sha)?;
    let point = run.point;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let work = match outcome {
        Ok(FreshVerdict::Pass) => {
            passed(state, inbox, (id, item), (&own, point), sha, guard_now(ctx))
        }
        Ok(FreshVerdict::Fail(reason)) => {
            let text = own_step::fresh_fix_text(&own.name, reason);
            fix_round_of(
                state,
                inbox,
                (id, item),
                (&own, point),
                (reason, text),
                guard_now(ctx),
            )
        }
        Err(reason) => {
            let reason = own_step::did_not_run(&own.name, reason);
            fail_work(if_fails(
                state,
                inbox,
                (id, item),
                (&own, point),
                &reason,
                guard_now(ctx),
            ))
        }
    };
    Some(escalation(
        state,
        inbox,
        id,
        Patch {
            state: Some(next),
            work,
            ..Patch::default()
        },
        ctx,
    ))
}

/// What a [`Work::RunOwnReview`] of Item `id`'s step `step` at `sha` came to: a reviewer that
/// did not run is a run that could not run; the findings of the step's blocking severities are
/// a fail; none passes.
pub(super) fn review_ran(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, step, sha): (&ItemId, &OwnStepId, &str),
    result: &ReviewResult,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let (run, own) = running_at(state, inbox, id, step, Some(sha))?;
    let point = run.point;
    let OwnStepKind::Review { review: setup } = &own.kind else {
        return None;
    };
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let work = if let Some(not_run) = result.not_run().first() {
        let reason =
            own_step::did_not_run(&own.name, &format!("{}: {}", not_run.name, not_run.reason));
        fail_work(if_fails(
            state,
            inbox,
            (id, item),
            (&own, point),
            &reason,
            guard_now(ctx),
        ))
    } else {
        let blocking: Vec<_> = result
            .findings()
            .into_iter()
            .filter(|finding| setup.blocks(finding.severity))
            .collect();
        if blocking.is_empty() {
            passed(
                state,
                inbox,
                (id, item),
                (&own, point),
                Some(sha),
                guard_now(ctx),
            )
        } else {
            let what = format!("{} blocking findings", blocking.len());
            let text = review::fix_text(sha, &blocking);
            fix_round_of(
                state,
                inbox,
                (id, item),
                (&own, point),
                (&what, text),
                guard_now(ctx),
            )
        }
    };
    Some(escalation(
        state,
        inbox,
        id,
        Patch {
            state: Some(next),
            work,
            ..Patch::default()
        },
        ctx,
    ))
}

/// The write guard and the time of `ctx`.
fn guard_now<'a>(ctx: &'a WorkContext<'_>) -> (bool, &'a Timestamp) {
    (ctx.write_guard, ctx.wake.now)
}

/// The work of a fail after If it fails.
fn fail_work(failed: Failed) -> Vec<Work> {
    match failed {
        Failed::Work(work) => work,
        Failed::Blocked | Failed::Skipped => Vec::new(),
    }
}

/// `patch` of a result on Item `id` (`next` its state) with the escalation its own step's fail
/// asked for (Ruling R13 of P4): the route's one escalation of the Item (`rules::blocked_end`,
/// the Checks' path: a new session on a stronger model, whose commit runs the step again), its
/// ceiling card, or, with none left, the step's If it fails.
fn escalation(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    mut patch: Patch,
    ctx: &WorkContext<'_>,
) -> Patch {
    let Some(next) = patch.state.as_mut() else {
        return patch;
    };
    let asked = next.items.get_mut(id).and_then(|item| {
        let run = item
            .own_runs
            .iter_mut()
            .find(|run| run.escalates.is_some())?;
        Some((run.point, run.step.clone(), run.escalates.take()?))
    });
    let Some((point, step, reason)) = asked else {
        return patch;
    };
    let now = ctx.wake.now;
    let ended = super::blocked_end(
        state,
        inbox,
        id,
        next,
        (super::super::routing::Trigger::RoundLimit, &reason),
        now,
        ctx.write_guard,
    );
    let own = next
        .items
        .get(id)
        .and_then(|item| own_step::step_of(&flow::of_item(state, inbox, item), &step).cloned());
    if let (Some(item), Some(own)) = (next.items.get_mut(id), own)
        && item.class == Class::Blocked
        && ended.asked.is_empty()
    {
        // No escalation left: the step's If it fails.
        restore(item);
        if let Some(run) = own_step::run_at_mut(item, point) {
            run.rounds = 0;
        }
        patch.work.extend(fail_work(if_fails(
            state,
            inbox,
            (id, item),
            (&own, point),
            &reason,
            guard_now(ctx),
        )));
    }
    // The ceiling card asks and the Item is blocked: no session fixes the step now, so its
    // record is no longer Fixing. As a built-in step's ceiling block is the Worker's own
    // failure (step 7's If it fails reads it, and RETRY starts a session), the record waits to
    // run again on the next commit of a session (a Try once's, or RETRY's).
    if !ended.asked.is_empty()
        && let Some(item) = next.items.get_mut(id)
        && item.class == Class::Blocked
        && let Some(run) = own_step::run_at_mut(item, point)
        && run.phase == OwnPhase::Fixing
    {
        run.phase = OwnPhase::Again;
    }
    patch.work.extend(ended.work);
    patch.asked.extend(ended.asked);
    patch.events.extend(ended.events);
    patch
}

/// `own` passed on Item `id` at `sha`: its line, its mark, and the point goes on.
fn passed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    sha: Option<&str>,
    gn: (bool, &Timestamp),
) -> Vec<Work> {
    item.add_line(gn.1, own_step::passed_line(&own.name, sha));
    own_step::mark_passed(item, own, sha);
    if let Some(run) = own_step::run_at_mut(item, point) {
        run.phase = OwnPhase::Passed;
        run.rounds = 0;
        run.retried = false;
    }
    go_on_at(state, inbox, (id, item), point, sha, gn)
}

/// A fail of `what` of `own` on Item `id` (its fix round's text `text`): a fix round to the
/// session while the step has rounds left (the Item at [`FlowStep::FixRound`], on a PR a round
/// of its own; under the write guard a "would send fix" line and the block), else If it fails.
fn fix_round_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    (what, text): (&str, String),
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    let (rounds, retried) = own_step::run_at(item, point)
        .map_or((0, false), |run| (usize::from(run.rounds), run.retried));
    let round = rounds + 1;
    let line = own_step::failed_line(&own.name, what, round);
    item.add_line(now, line.clone());
    if let Some(worker) = item.worker.as_mut() {
        worker.last_message = Some(text.clone());
    }
    let reason = own_step::still_fails(&own.name, what);
    let escalated = own_step::run_at(item, point).is_some_and(|run| run.escalated);
    // Its rounds spent in a session: the Item's one escalation, as the Checks' (Ruling R13 of
    // P4); the result's rule asks the route ([`escalation`]).
    if !retried
        && !escalated
        && own_step::has_a_session(point)
        && round > own_step::fix_rounds_of(own)
    {
        item.add_line(now, own_step::escalated_line(&own.name, what));
        if let Some(run) = own_step::run_at_mut(item, point) {
            run.phase = OwnPhase::Fixing;
            run.rounds = 0;
            run.escalated = true;
            run.escalates = Some(reason);
        }
        return Vec::new();
    }
    // If it fails' own Retry ran it once more: its first fail stops.
    if retried || !own_step::has_a_session(point) || round > own_step::fix_rounds_of(own) {
        return fail_work(if_fails(
            state,
            inbox,
            (id, item),
            (own, point),
            &reason,
            (guarded, now),
        ));
    }
    if guarded {
        item.add_line(now, format!("would send fix: {line}"));
        block(item, point, checks::HELD_BY_THE_GUARD, false, now);
        return Vec::new();
    }
    let Some(work) = super::resume_for_checks(id, item, text, now) else {
        return fail_work(if_fails(
            state,
            inbox,
            (id, item),
            (own, point),
            &reason,
            (guarded, now),
        ));
    };
    enter_step(item, Some(FlowStep::FixRound), now);
    if let Some(pr) = item.pr.as_mut() {
        fix_round::add_round(pr, RoundCause::Checks, Some(own.name.clone()), now);
    }
    if let Some(run) = own_step::run_at_mut(item, point) {
        run.phase = OwnPhase::Fixing;
        run.rounds = u8::try_from(round).unwrap_or(u8::MAX);
    }
    work
}

/// `item` blocked on its own step at `point` with `reason` (its line too): the Worker `failed`,
/// the Item `blocked`, the record failed (`asks`: the failure card asks). A held first start is
/// taken back, so its agent place is free and RETRY starts it again through the dispatch.
fn block(item: &mut Item, point: OwnPoint, reason: &str, asks: bool, now: &Timestamp) -> Vec<Work> {
    let mut work = Vec::new();
    if let Some(run) = own_step::run_at_mut(item, point) {
        run.phase = OwnPhase::Failed {
            reason: reason.to_owned(),
            asks,
        };
        run.card = None;
        if run.held.iter().any(is_first_start) {
            work.extend(run.held.iter().filter_map(bare_stop));
            run.held.clear();
            item.worker = None;
            enter_step(item, None, now);
        }
    }
    if let Some(worker) = item.worker.as_mut() {
        worker.state = WorkerState::Failed;
    }
    item.class = Class::Blocked;
    item.next = Some(reason.to_owned());
    item.add_line(now, reason.to_owned());
    work
}

/// Whether `work` is a first start of the Item's Worker.
fn is_first_start(work: &Work) -> bool {
    match work {
        Work::Stop {
            then: Some(then), ..
        } => is_first_start(then),
        Work::Dispatch {
            kind: StartKind::First,
            ..
        } => true,
        _ => false,
    }
}

/// What follows `own`'s fail for `reason` (D11): Retry runs it once more by itself (once), Skip
/// goes on, Ask me blocks with the failure card, Stop blocks. After the merge the Item cannot
/// block (Ruling R7): it takes the step-14-off path instead.
fn if_fails(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    reason: &str,
    (guarded, now): (bool, &Timestamp),
) -> Failed {
    let retried = own_step::run_at(item, point).is_some_and(|run| run.retried);
    let sha = own_step::run_at(item, point).and_then(|run| run.sha.clone());
    match own.settings.if_fails {
        IfFails::Retry if !retried => {
            item.add_line(now, own_step::retried_line(&own.name));
            if let Some(run) = own_step::run_at_mut(item, point) {
                run.retried = true;
                run.rounds = 0;
                run.phase = OwnPhase::Again;
            }
            match begin(
                state,
                inbox,
                (id, item),
                (own, point),
                sha.as_deref(),
                (guarded, now),
            ) {
                Begun::Work(work) => Failed::Work(work),
                Begun::Waits => Failed::Blocked,
                Begun::Passed => Failed::Skipped,
            }
        }
        IfFails::Skip => {
            item.add_line(now, format!("skipped {}: {reason}", own.name));
            own_step::mark_passed(item, own, sha.as_deref());
            if let Some(run) = own_step::run_at_mut(item, point) {
                run.phase = OwnPhase::Passed;
            }
            Failed::Work(go_on_at(
                state,
                inbox,
                (id, item),
                point,
                sha.as_deref(),
                (guarded, now),
            ))
        }
        // Ruling R12 of P4 (R11 of the adviser's file): after the merge the Item cannot block;
        // Ask me asks the failure card (Retry, Skip this step) with no block, and the card keeps
        // step 14 open.
        IfFails::AskMe if point == OwnPoint::AfterMerge => {
            item.add_line(now, reason.to_owned());
            if let Some(run) = own_step::run_at_mut(item, point) {
                run.phase = OwnPhase::Failed {
                    reason: reason.to_owned(),
                    asks: true,
                };
                run.card = None;
            }
            Failed::Blocked
        }
        way => {
            if point == OwnPoint::AfterMerge {
                return Failed::Work(failed_after_the_merge(id, item, reason, now));
            }
            Failed::Work(block(item, point, reason, way == IfFails::AskMe, now))
        }
    }
}

/// The session's turn ended on a commit (`READY:`, `FIXED:`, `QA:`; its line written already),
/// before the Checks: a `step:` message's turn passes its step; a fix round's makes its step run
/// again when the Item reaches its point.
pub(super) fn session_ended(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &mut Item,
    now: &Timestamp,
) {
    let flow = flow::of_item(state, inbox, item);
    let mut lines = Vec::new();
    for run in &mut item.own_runs {
        match run.phase {
            OwnPhase::Sent => {
                if let Some(own) = own_step::step_of(&flow, &run.step) {
                    lines.push((own.clone(), run.sha.clone()));
                }
                run.phase = OwnPhase::Passed;
            }
            OwnPhase::Fixing => run.phase = OwnPhase::Again,
            _ => {}
        }
    }
    for (own, sha) in lines {
        item.add_line(now, own_step::passed_line(&own.name, None));
        own_step::mark_passed(item, &own, sha.as_deref());
    }
}

/// Whether `item` is blocked on an own step (its record failed): no built-in step's If it fails
/// reads that block.
#[must_use]
pub(crate) fn blocked_on_an_own_step(item: &Item) -> bool {
    item.own_runs.iter().any(|run| {
        matches!(run.phase, OwnPhase::Failed { .. })
            || (item.class == Class::Blocked && run.phase == OwnPhase::Fixing)
    })
}

/// `item`'s own steps in flight stopped by the user's Stop the agent (review C2): each record
/// that holds the Item fails "stopped by you", so no late result moves it or resumes the
/// session, and RETRY runs the step again. Returns the cards the records had open (the Ask me
/// card, the gate's, the failure card): the caller closes them, as no answer to one could
/// close it now and RETRY asks a new one (fix round 2, review I1).
#[must_use]
pub(crate) fn stopped_by_you(item: &mut Item) -> Vec<QuestionId> {
    let mut cards = Vec::new();
    for run in &mut item.own_runs {
        // A failure card that asked (`asks`) is stopped too: the record would ask it again.
        if !matches!(
            run.phase,
            OwnPhase::Passed | OwnPhase::Failed { asks: false, .. }
        ) {
            run.phase = OwnPhase::Failed {
                reason: super::pause::STOPPED_BY_YOU.to_owned(),
                asks: false,
            };
        }
        cards.extend(run.card.take());
    }
    cards
}

/// The user's RETRY of Item `id` (`item`) blocked on an own step (its stop on the Ask me card or
/// the gate, its fail): the Class and the Worker back, the step's record to run again (its
/// rounds and If it fails' Retry afresh, granted), and the point entered again on the Item's new
/// copy of its flow (D3): a step the copy no longer holds, or now skips, is not run. None for
/// any other Item.
pub(crate) fn retry(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    gn: (bool, &Timestamp),
) -> Option<Vec<Work>> {
    let run = item
        .own_runs
        .iter_mut()
        .find(|run| matches!(run.phase, OwnPhase::Failed { .. }))?;
    run.phase = OwnPhase::Again;
    run.rounds = 0;
    run.retried = false;
    run.granted = true;
    run.card = None;
    let (point, sha) = (run.point, run.sha.clone());
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    if let Some(worker) = item.worker.as_mut() {
        worker.state = if item.pr.is_some() {
            WorkerState::Done
        } else {
            WorkerState::Blocked
        };
    }
    item.next = Some(String::new());
    if point == OwnPoint::AfterPlan {
        // The held start was taken back at the block: the point's steps run again, and the
        // dispatch starts the Item once they pass.
        return Some(match enter(state, inbox, (id, item), point, None, gn) {
            Entry::Work(work) => work,
            Entry::Waits | Entry::GoOn => Vec::new(),
        });
    }
    Some(go_on_at(
        state,
        inbox,
        (id, item),
        point,
        sha.as_deref(),
        gn,
    ))
}

/// The answer `answer` on Item `id`'s own-step card `qid` (the gate's, the Ask me card's, the
/// failure card's; see the module head); none when no record of the Item holds that card.
pub(crate) fn card_answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, qid): (&ItemId, &QuestionId),
    answer: &str,
    gn: (bool, &Timestamp),
) -> Option<Result<Patch, ()>> {
    let now = gn.1;
    let item = state.items.get(id)?;
    let run = own_step::card_of(item, qid)?.clone();
    let own = own_step::step_of(&flow::of_item(state, inbox, item), &run.step)?.clone();
    let said = |option: &str| answer.trim().eq_ignore_ascii_case(option);
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let point = run.point;
    let sha = run.sha.clone();
    let mut work = Vec::new();
    match &run.phase {
        OwnPhase::Gate if said(own_step::GO_ON) => {
            item.add_line(now, format!("{}: {}", own.name, own_step::GO_ON));
            own_step::mark_passed(item, &own, sha.as_deref());
            if let Some(run) = own_step::run_at_mut(item, point) {
                run.phase = OwnPhase::Passed;
                run.card = None;
            }
            item.next = Some(String::new());
            work.extend(go_on_at(
                state,
                inbox,
                (id, item),
                point,
                sha.as_deref(),
                gn,
            ));
        }
        OwnPhase::Gate if said(own_step::STOP) => {
            work.extend(stop((id, item), (&own, point), now));
        }
        // After the merge the own Ask me card has no Stop (Ruling R12 of P4).
        OwnPhase::Asks if point != OwnPoint::AfterMerge && said(own_step::STOP) => {
            work.extend(stop((id, item), (&own, point), now));
        }
        OwnPhase::Asks if said("Run it") => {
            if let Some(run) = own_step::run_at_mut(item, point) {
                run.granted = true;
                run.card = None;
                run.phase = OwnPhase::Again;
            }
            item.add_line(now, format!("Run it: {}", own.name));
            item.next = Some(String::new());
            work.extend(go_on_at(
                state,
                inbox,
                (id, item),
                point,
                sha.as_deref(),
                gn,
            ));
        }
        OwnPhase::Asks if said("Skip it") => {
            work.extend(skip(
                state,
                inbox,
                (id, item),
                (&own, point),
                &SkipWhy::YouSkipped.to_string(),
                gn,
            ));
        }
        OwnPhase::Failed { asks: true, reason } if said(super::if_fails::SKIP_THIS_STEP) => {
            let reason = reason.clone();
            restore(item);
            work.extend(skip(state, inbox, (id, item), (&own, point), &reason, gn));
        }
        OwnPhase::Failed { asks: true, reason }
            if point != OwnPoint::AfterMerge && said(super::if_fails::LEAVE_IT_BLOCKED) =>
        {
            // The card is answered: no new one is asked (review I1); RETRY still runs it.
            let reason = reason.clone();
            if let Some(run) = own_step::run_at_mut(item, point) {
                run.card = None;
                run.phase = OwnPhase::Failed {
                    reason,
                    asks: false,
                };
            }
            item.left_blocked = true;
            item.add_line(
                now,
                super::super::batch_report::LEFT_BLOCKED_LINE.to_owned(),
            );
        }
        OwnPhase::Failed { asks: true, .. } if said(super::if_fails::RETRY) => {
            work.extend(retry(state, inbox, (id, item), gn).unwrap_or_default());
        }
        _ => return Some(Err(())),
    }
    Some(Ok(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    }))
}

/// The user's Stop of `own` on its card: blocked, `stopped at <name>`; RETRY asks again. After
/// the merge: the step-14-off path.
fn stop(
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    now: &Timestamp,
) -> Vec<Work> {
    let line = own_step::stopped_line(&own.name);
    if point == OwnPoint::AfterMerge {
        return failed_after_the_merge(id, item, &line, now);
    }
    // An ended Item never blocks again (review M3).
    if matches!(item.class, Class::Done | Class::Skipped) {
        return Vec::new();
    }
    block(item, point, &line, false, now)
}

/// An own step after the merge failed (or its gate's Stop) for `reason`: its line, its record
/// failed, and the PR read again, whose merged read takes the step-14-off path (a merged Item
/// cannot block, Ruling R7).
fn failed_after_the_merge(
    id: &ItemId,
    item: &mut Item,
    reason: &str,
    now: &Timestamp,
) -> Vec<Work> {
    item.add_line(now, reason.to_owned());
    if let Some(run) = own_step::run_at_mut(item, OwnPoint::AfterMerge) {
        run.phase = OwnPhase::Failed {
            reason: reason.to_owned(),
            asks: false,
        };
        run.card = None;
    }
    read_the_pr(id, item)
}

/// The reason an own step after the merge failed on `item`, which takes the step-14-off path.
#[must_use]
pub(super) fn failed_after_merge(item: &Item) -> Option<String> {
    own_step::run_at(item, OwnPoint::AfterMerge).and_then(|run| match &run.phase {
        OwnPhase::Failed {
            reason,
            asks: false,
        } => Some(reason.clone()),
        _ => None,
    })
}

/// `item` with no record at `point` (its own steps passed, or a path took over).
pub(super) fn forget(item: &mut Item, point: OwnPoint) {
    let _ = take_run(item, point);
}

/// The record at `point`, taken off `item`.
pub(super) fn take_at(item: &mut Item, point: OwnPoint) -> Option<OwnRun> {
    take_run(item, point)
}

/// `item`'s Class and Worker back from an own step's block (the failure card's Skip this step).
fn restore(item: &mut Item) {
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    if let Some(worker) = item.worker.as_mut() {
        worker.state = if item.pr.is_some() {
            WorkerState::Done
        } else {
            WorkerState::Blocked
        };
    }
    item.next = Some(String::new());
}

/// `own` skipped for `reason`: the line `skipped <name>: <reason>`, its mark, and the point goes
/// on.
fn skip(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    (own, point): (&OwnStep, OwnPoint),
    reason: &str,
    gn: (bool, &Timestamp),
) -> Vec<Work> {
    let sha = own_step::run_at(item, point).and_then(|run| run.sha.clone());
    item.add_line(gn.1, format!("skipped {}: {reason}", own.name));
    own_step::mark_passed(item, own, sha.as_deref());
    if let Some(run) = own_step::run_at_mut(item, point) {
        run.phase = OwnPhase::Passed;
        run.card = None;
    }
    if item
        .next
        .as_deref()
        .is_some_and(|next| next.starts_with(ASKS_BEFORE))
    {
        item.next = Some(String::new());
    }
    go_on_at(state, inbox, (id, item), point, sha.as_deref(), gn)
}

/// Whether `qid` is an own-step card of an Item of `state`.
#[must_use]
pub(crate) fn is_own_card(state: &HudState, qid: &QuestionId, question: &Question) -> bool {
    question
        .item()
        .and_then(|id| state.items.get(id))
        .is_some_and(|item| own_step::card_of(item, qid).is_some())
}

/// `patch` with each first start held on its Item's after-the-plan record while the point's own
/// steps run (their work out instead), and each own-step card an Item's record waits on asked
/// (the gate's, the Ask me card's, the failure card's): the router before the usage hold and
/// the pause in `pause::held_out`, so the own steps' work waits as any work does.
#[must_use]
pub(crate) fn routed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    mut patch: Patch,
) -> Patch {
    let after = patch.state.as_ref().unwrap_or(state);
    let starts = patch.work.iter().any(|work| {
        is_first_start(work)
            && work
                .item()
                .and_then(|id| after.items.get(id))
                .is_some_and(|item| {
                    !own_step::at_point(&flow::of_item(after, inbox, item), OwnPoint::AfterPlan)
                        .is_empty()
                })
    });
    let cards = after.items.values().any(|item| {
        item.own_runs
            .iter()
            .any(|run| run.card.is_none() && wants_a_card(&run.phase))
    });
    if !starts && !cards {
        return patch;
    }
    let mut next = after.clone();
    if starts {
        let mut passing = Vec::new();
        for work in std::mem::take(&mut patch.work) {
            let Some(id) = work.item().cloned().filter(|_| is_first_start(&work)) else {
                passing.push(work);
                continue;
            };
            let before = next.clone();
            let Some(item) = next.items.get_mut(&id) else {
                passing.push(work);
                continue;
            };
            let holding = own_step::run_at(item, OwnPoint::AfterPlan)
                .is_some_and(|run| run.phase != OwnPhase::Passed);
            if !holding {
                match enter(
                    &before,
                    inbox,
                    (&id, item),
                    OwnPoint::AfterPlan,
                    None,
                    (false, now),
                ) {
                    Entry::GoOn => {
                        let _ = take_run(item, OwnPoint::AfterPlan);
                        passing.push(work);
                        continue;
                    }
                    Entry::Work(own) => passing.extend(own),
                    Entry::Waits => {}
                }
            }
            if let Some(run) = own_step::run_at_mut(item, OwnPoint::AfterPlan)
                && !run.held.contains(&work)
            {
                run.held.retain(|old| !is_first_start(old));
                run.held.push(work);
            }
        }
        patch.work = passing;
    }
    ask_cards(state, inbox, now, &mut next, &mut patch.asked);
    if next != *state {
        patch.state = Some(next);
    }
    patch
}

/// Each own-step card a record of `next` waits on, asked (its id in `asked` and on the record).
fn ask_cards(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    next: &mut HudState,
    asked: &mut Vec<QuestionId>,
) {
    let live = state.questions.clone();
    let wanted: Vec<(ItemId, OwnPoint)> = next
        .items
        .iter()
        .flat_map(|(id, item)| {
            item.own_runs
                .iter()
                .filter(|run| run.card.is_none() && wants_a_card(&run.phase))
                .map(move |run| (id.clone(), run.point))
        })
        .collect();
    for (id, point) in wanted {
        let Some(item) = next.items.get(&id) else {
            continue;
        };
        let Some(run) = own_step::run_at(item, point).cloned() else {
            continue;
        };
        let flow = flow::of_item(next, inbox, item);
        let Some(own) = own_step::step_of(&flow, &run.step).cloned() else {
            continue;
        };
        let who = super::super::dispatch::who(item);
        let (prefix, question) = match (&run.phase, &own.kind) {
            (OwnPhase::Gate, OwnStepKind::Gate { question }) => (
                own_step::gate_prefix(&id, &own.id),
                own_step::gate_card(&id, &own, question, &who, now),
            ),
            (OwnPhase::Asks, _) => (
                own_step::ask_prefix(&id, &own.id),
                own_step::ask_card(&id, &own, &who, now),
            ),
            (OwnPhase::Failed { reason, .. }, _) => (
                super::if_fails::prefix(&id),
                fail_card(&id, reason, point, now),
            ),
            _ => continue,
        };
        if let Some(qid) = ask(next, &live, inbox, &prefix, question) {
            if let Some(run) = next
                .items
                .get_mut(&id)
                .and_then(|item| own_step::run_at_mut(item, point))
            {
                run.card = Some(qid.clone());
            }
            asked.push(qid);
        }
    }
}

/// Whether a record in `phase` waits on a card: the Ask me card, the gate's, the failure card.
fn wants_a_card(phase: &OwnPhase) -> bool {
    matches!(
        phase,
        OwnPhase::Asks | OwnPhase::Gate | OwnPhase::Failed { asks: true, .. }
    )
}

/// The failure card of an own step for Item `id`, blocked with `reason`: Retry, Skip this step
/// (an own step is never Required), Leave it blocked.
fn fail_card(id: &ItemId, reason: &str, point: OwnPoint, now: &Timestamp) -> Question {
    // After the merge the Item cannot block: no Leave it blocked (Ruling R12 of P4).
    let mut options = vec![
        super::if_fails::RETRY.to_owned(),
        super::if_fails::SKIP_THIS_STEP.to_owned(),
    ];
    if point != OwnPoint::AfterMerge {
        options.push(super::if_fails::LEAVE_IT_BLOCKED.to_owned());
    }
    Question::Choice {
        item: Some(id.clone()),
        repo: None,
        question: reason.to_owned(),
        recommended: None,
        why: None,
        evidence: "Retry runs the step again, on the flow as it is now; Skip this step goes on \
                   to the next step; Leave it blocked counts it as ended."
            .to_owned(),
        options,
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        asked_at: now.clone(),
    }
}

/// The work an Item's own step the engine died in sends again at a reconcile of its Worker's
/// host `host` (a command, a fresh agent, a review), whatever the Worker's state (after CI is
/// green it is `done`): once, the executor taking a second order of the same as the same.
#[must_use]
pub(crate) fn sent_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &Item),
    host: &super::super::host::HostName,
) -> Vec<Work> {
    // An ended Item's run is never sent again (review C1).
    if matches!(item.class, Class::Done | Class::Skipped)
        || item
            .worker
            .as_ref()
            .is_none_or(|worker| worker.host.as_ref() != Some(host))
    {
        return Vec::new();
    }
    let flow = flow::of_item(state, inbox, item);
    item.own_runs
        .iter()
        .filter(|run| run.phase == OwnPhase::Runs)
        .filter_map(|run| {
            let flow_step = own_step::step_of(&flow, &run.step)?;
            Some(match &flow_step.kind {
                OwnStepKind::Command { .. } => Work::RunOwnCommand {
                    item: id.clone(),
                    step: run.step.clone(),
                    sha: run.sha.clone()?,
                },
                OwnStepKind::FreshAgent { .. } => Work::AskFreshAgent {
                    item: id.clone(),
                    step: run.step.clone(),
                    sha: run.sha.clone(),
                },
                OwnStepKind::Review { .. } => Work::RunOwnReview {
                    item: id.clone(),
                    step: run.step.clone(),
                    sha: run.sha.clone()?,
                },
                OwnStepKind::SessionAgent { .. } | OwnStepKind::Gate { .. } => return None,
            })
        })
        .collect()
}
