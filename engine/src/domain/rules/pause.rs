//! The workspace's pause (user-flow spec §5.6, P3 Task 5): Pause holds every step change until
//! Resume, and lets each agent finish the step it is in.
//!
//! - The Pause table is [`held_while_paused`]: a new start, a step's next work (the checks, the
//!   review, a fix round, the QA, a paid call) and every write to the code host or a worktree is
//!   held; a read, the user's own stop and a relay that answers inside the current step pass.
//! - [`held_out`] is the one router chain: every commit's work passes it after the views' results
//!   merge (the usage hold, the pause, then an Item's first step takes its copy of the flow, D3,
//!   and last the Ask me card's router, `ask_me`, P4 Task 4, so the pause holds first and the card
//!   asks after Resume). The pause's part: every commit's work passes it after the views' results
//!   merge
//!   (`views::take_with`, `views::apply_with`, `views::resuming_all`, and the actor's read of a
//!   found clone). While paused it moves each held `Work` into `workspace.paused.held` (stored, so
//!   a restart keeps it), once: a piece already held is not held twice, and the newest Worker
//!   piece of an Item replaces the held one, as `worker.pending` does (a stop of another row it
//!   carried stays, bare). A restart's re-sends of work committed before the pause are held too
//!   (Ruling R39). It writes the Item's `next` as `paused: <the step that waits>` for a start or
//!   a step, keeping the `next` it had (`paused.before`). It runs the usage hold's router first
//!   (`usage_hold`, final review I2: one-shot calls wait above `holdAbove`), with the same
//!   [`hold_in`].
//! - A reader moves no card On Hold while paused: it reports the move (`HoldOutcome::Paused`),
//!   and the rules hand it out as a [`Work::HoldCard`] the pause holds (fix round 1, I1).
//! - `pause` commits `Paused`; a second `pause` is taken with [`ALREADY_PAUSED`]. `resume` puts
//!   each kept `next` back and hands `held` out in order, once, without the work of an Item that
//!   ended meanwhile (skipped, gone, or its Worker stopped) and without a start of a batch whose
//!   Board commit a restart awaits (that commit's `orphans` sends it, I4); a `resume` while not
//!   paused is taken with [`NOT_PAUSED`].
//! - Stop the agent (`stopAgent`, board 6.6) is `commands`': it drops the Item's held work
//!   ([`drop_held`], the usage hold's and its Ask me card's too, but a deep review's) and the
//!   Worker's open cards.

use std::collections::BTreeMap;

use indexmap::IndexMap;

use super::super::HudState;
use super::super::ids::{InboxId, ItemId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::item::{Class, Item, has_live_worker};
use super::super::plan_review::REVISE_LEAD;
use super::super::planner::PLAN_SHORTEN;
use super::super::question::{QaRun, Question};
use super::super::review_items::IssueStep;
use super::super::review_write::SendPhase;
use super::super::worker_tools::TOOLS_LEAD;
use super::super::workspace::Paused;
use super::{Patch, Taking, Work, noted, taken};

/// The lead of the `next` of an Item whose step the pause holds, before the step that waits:
/// `paused: starts after Resume`. The HUD reads it (`fixtures/hud-lines.json`'s `paused`).
pub(crate) const PAUSED_LEAD: &str = "paused: ";

/// The note of a `pause` while the workspace is paused already: nothing changes.
pub(crate) const ALREADY_PAUSED: &str = "already paused: nothing changed";

/// The note of a `resume` while the workspace is not paused: nothing changes.
pub(crate) const NOT_PAUSED: &str = "not paused: nothing changed";

/// The `next` of an Item whose agent the user stopped (Stop the agent, board 6.6), and its
/// history line after `blocked: `. The HUD reads it (`fixtures/hud-lines.json`'s
/// `stoppedByYou`).
pub(crate) const STOPPED_BY_YOU: &str = "stopped by you";

/// The note of a `stopAgent` of an Item whose agent does not run: nothing changes.
pub(crate) const NO_AGENT_RUNS: &str = "its agent does not run";

/// Whether the pause holds `work` (the Pause table of the P3 plan): a start, a step's next work,
/// a paid call, a write to the code host or a worktree. A stop passes, unless the work it hands
/// out after it is held (an escalation's or a retry's start, a clean up): then the stop waits
/// with it, so the stop still comes first. A resume that answers inside the current step (an
/// answer, an Allow or a Deny, a message, a QA result) passes; one that begins a step (a fix
/// round, `qa-serve:`, the planner's revise, shorten or tools round) is held.
#[must_use]
pub(crate) fn held_while_paused(work: &Work) -> bool {
    match work {
        Work::Stop { then, .. } => then.as_deref().is_some_and(held_while_paused),
        Work::Resume {
            text, rule, docs, ..
        } => rule.is_none() && docs.is_empty() && begins_a_step(text),
        Work::Dispatch { .. }
        | Work::RunChecks { .. }
        | Work::RunReview { .. }
        | Work::RunOwnCommand { .. }
        | Work::AskFreshAgent { .. }
        | Work::RunOwnReview { .. }
        | Work::ReviewPlan { .. }
        | Work::Qa { .. }
        | Work::ServeQa { .. }
        | Work::RunQa { .. }
        | Work::RunDeepQa { .. }
        | Work::Serve { .. }
        | Work::DesignCheck { .. }
        | Work::Rate { .. }
        | Work::ClassifyAgain { .. }
        | Work::ReadSetup { .. }
        | Work::DraftIssue { .. }
        | Work::Push { .. }
        | Work::OpenPr { .. }
        | Work::EditPr { .. }
        | Work::StartCi { .. }
        | Work::Merge { .. }
        | Work::Claim { .. }
        | Work::MoveDone { .. }
        | Work::MoveReview { .. }
        | Work::CatchUpCard { .. }
        | Work::CloseIssue { .. }
        | Work::Comment { .. }
        | Work::CreateIssues { .. }
        | Work::Hold(_)
        | Work::Split(_)
        | Work::Resolve { .. }
        | Work::RequestReviews { .. }
        | Work::Reply { .. }
        | Work::HoldCard { .. }
        | Work::DeleteBranch { .. }
        | Work::CreateIssue { .. }
        | Work::CreateTakeOverIssue { .. }
        | Work::Trust { .. }
        | Work::CleanUp { .. }
        | Work::FetchBase { .. }
        | Work::PushShots { .. }
        // A review item's quick read: a paid call.
        | Work::QuickRead { .. }
        // A deep review: paid calls, a worktree, and code run on the machine.
        | Work::DeepReview { .. }
        // A review others see: every review write waits for Resume.
        | Work::SubmitReview { .. } => true,
        Work::Relay { .. }
        // Issue #84: the QA readiness check is a read.
        | Work::CheckQaReady { .. }
        // A stop of the QA server (bounded resources, Task 11).
        | Work::StopQa { .. }
        // User-flow P5: a clone and the trust at a connect the user made pass (D11, D12).
        | Work::CloneRepo { .. }
        | Work::TrustAtConnect { .. }
        | Work::ReadAccess { .. }
        | Work::Tail { .. }
        | Work::ReadRequest { .. }
        | Work::ReadReport { .. }
        | Work::FindIssues { .. }
        | Work::ReadDepends { .. }
        | Work::ReadBlocker { .. }
        | Work::CheckHold { .. }
        | Work::ReadPr { .. }
        | Work::ReadLogs { .. }
        | Work::ReadUmbrella { .. }
        | Work::ReadYourPart { .. }
        | Work::ReadBranch { .. }
        | Work::ReadWindows { .. }
        | Work::WakeAt { .. }
        | Work::ReadFlowFile { .. }
        // A review item's change facts: a GitHub read; its ref's delete at its end, local.
        | Work::ReadChanges { .. }
        | Work::DropPrRef { .. }
        | Work::PurgeLog { .. } => false,
    }
}

/// Whether a resume's `text` begins a step: a fix round's (`fix:`: the checks', the review's, a
/// PR's), the `qa-serve:` message, an own step's `step:` message (P4 Task 5), the plan
/// reviewer's revise, the shorten round and the round for a tool a Worker lacks (issue #93).
fn begins_a_step(text: &str) -> bool {
    let shorten = PLAN_SHORTEN.split("<n>").next().unwrap_or(PLAN_SHORTEN);
    text.starts_with("fix:")
        || text.starts_with("qa-serve:")
        || text.starts_with(super::super::own_step::STEP_LEAD)
        || text.starts_with(REVISE_LEAD)
        || text.starts_with(shorten)
        || text.starts_with(TOOLS_LEAD)
}

/// The step that waits while `work` is held ("rates", "runs the checks"): the pause writes it
/// after [`PAUSED_LEAD`] with " after Resume", the usage hold (`usage_hold`) after its own lead;
/// none for the work whose Item's `next` the rules read as a marker, which stays as the rule
/// wrote it: the GitHub writes beside a step (a claim, a card's move, a close, a Research report's
/// comment, the On Hold writes (`hold::holds_the_item` reads their line to hold a start), the
/// threads' writes, a branch's delete) and a read again (a chained Item's `next` names its
/// blocker).
pub(super) fn the_step_that_waits(work: &Work) -> Option<&'static str> {
    Some(match work {
        Work::Stop {
            then: Some(then), ..
        } => return the_step_that_waits(then),
        Work::Dispatch { .. } | Work::Stop { .. } => "starts",
        Work::Resume { text, .. } if text.starts_with("qa-serve:") => "asks for the dev server",
        Work::Resume { text, .. } if text.starts_with("fix:") => "sends the fix round",
        Work::Resume { text, .. } if text.starts_with(super::super::own_step::STEP_LEAD) => {
            "sends the step"
        }
        Work::Resume { text, .. } if text == super::usage_hold::LIMIT_RESET_TEXT => {
            "continues the work"
        }
        Work::Resume { .. } => "sends the plan's revision",
        Work::RunChecks { .. } => "runs the checks",
        Work::RunReview { .. } => "runs the review",
        Work::RunOwnCommand { .. } | Work::AskFreshAgent { .. } | Work::RunOwnReview { .. } => {
            "runs your step"
        }
        Work::ReviewPlan { .. } => "reviews the plan",
        Work::Qa { .. } => "writes the QA plan",
        Work::ServeQa { .. } => "starts the QA server",
        Work::RunQa { .. } | Work::RunDeepQa { .. } => "runs automated QA",
        Work::DesignCheck { .. } => "checks the design",
        Work::Rate { .. } => "rates",
        Work::QuickRead { .. } => "reads the PR",
        Work::DeepReview { .. } => "runs the deep review",
        Work::Push { .. } => "pushes the branch",
        Work::OpenPr { .. } => "opens the PR",
        Work::Merge { .. } => "merges",
        Work::CleanUp { .. } => "cleans up",
        Work::FetchBase { .. } => "fetches the base",
        Work::PushShots { .. } => "pushes the screenshots",
        _ => return None,
    })
}

/// How a router words the `next` of an Item whose work it holds: `<lead><the step><tail>`, and
/// whether a `next` is its own (so the one it kept is not written over).
pub(super) struct HoldWords {
    /// The line's lead.
    pub(super) lead: String,
    /// The line's end.
    pub(super) tail: &'static str,
    /// Whether a `next` is a line of this router.
    pub(super) ours: fn(&str) -> bool,
}

/// The pause's words: `paused: <the step> after Resume`.
fn pause_words() -> HoldWords {
    HoldWords {
        lead: PAUSED_LEAD.to_owned(),
        tail: " after Resume",
        ours: |line| line.starts_with(PAUSED_LEAD),
    }
}

/// Whether `work` is a first start of an Item's Worker (after a stop too).
fn starts_first(work: &Work) -> bool {
    match work {
        Work::Dispatch {
            kind: super::super::worker::StartKind::First,
            ..
        } => true,
        Work::Stop { then, .. } => then.as_deref().is_some_and(starts_first),
        _ => false,
    }
}

/// Whether `work` is a start of an Item's Worker (a dispatch, or one after a stop): its words
/// win over any other held work's on the Item's `next`.
fn starts(work: &Work) -> bool {
    match work {
        Work::Dispatch { .. } => true,
        Work::Stop { then, .. } => then.as_deref().is_some_and(starts),
        _ => false,
    }
}

/// Whether Item `id`'s start is sent and its row has not shown (D7, Ruling R14, the snapshot's
/// `startInFlight`): its Worker is `working` with no job id (`Worker::start_in_flight`), and the
/// pause does not hold its start (a held start is not sent until Resume).
#[must_use]
pub(crate) fn start_in_flight(state: &HudState, id: &ItemId) -> bool {
    let in_flight = state
        .items
        .get(id)
        .and_then(|item| item.worker.as_ref())
        .is_some_and(super::super::item::Worker::start_in_flight);
    let held = state.workspace.paused.as_ref().is_some_and(|paused| {
        paused
            .held
            .iter()
            .any(|work| starts(work) && work.item() == Some(id))
    });
    // An Ask me card that holds the start does not send it either (P4 Task 4).
    let asked = state
        .items
        .get(id)
        .is_some_and(super::ask_me::holds_a_start);
    in_flight && !held && !asked
}

/// Whether `work` is the Worker's pending work (`worker.pending`, or a start in flight): a
/// dispatch, a resume, or a stop with one of them after it. An Item has one at a time, so a
/// second one for it (a restart's re-send of the same pending work, an `orphans` start) is the
/// same.
fn worker_pending(work: &Work) -> bool {
    match work {
        Work::Dispatch { .. } | Work::Resume { .. } => true,
        Work::Stop { then, .. } => then.as_deref().is_some_and(worker_pending),
        _ => false,
    }
}

/// The stop id a Stop `work` carries; none for any other work.
fn stop_id(work: &Work) -> Option<&str> {
    match work {
        Work::Stop { id, .. } => Some(id),
        _ => None,
    }
}

/// `patch`, a commit on `state`, with each piece of its work the pause holds moved into
/// `workspace.paused.held` of the state it leaves (see the module head). Unchanged while the
/// workspace is not paused, or when it holds none of the work.
///
/// The usage hold's router runs first (`usage_hold::held_for_usage`, final review I2): a
/// one-shot call it holds or hands out is then the pause's to hold, so a call the usage frees
/// while paused waits for Resume, and one Resume hands out waits while the usage holds. Its rule
/// reads `inbox` (the user's usage rules) at `now`.
#[must_use]
pub(crate) fn held_out(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    mut patch: Patch,
) -> Patch {
    // An Item's first start keeps its flow (D3, P4 Task 4), whatever router then holds the
    // start; the Ask me cards hold the work of a step that asks first (D10), last, so a pause
    // holds it before any card asks.
    // An Item not yet started on a flow this commit deletes goes back to the proposal (D3,
    // Ruling R40), before any start freezes a flow.
    super::super::flow::back_to_proposals(state, inbox, &mut patch.state, &patch.inbox, now);
    // First, so no later router holds a push and frees it once the PR is the user's to review.
    super::pushes_held_for_review(state, &mut patch, now);
    if let Some(after) = patch.state.as_mut() {
        let starts: Vec<&ItemId> = patch
            .work
            .iter()
            .filter(|work| starts_first(work))
            .filter_map(Work::item)
            .collect();
        let unfrozen: Vec<ItemId> = after
            .items
            .iter()
            .filter(|(_, item)| item.flow_run.is_none())
            .map(|(id, _)| id.clone())
            .collect();
        super::super::flow::freeze_first_starts(state, inbox, after, &starts);
        // The first start's commit names the Item's own branch too (issue #89).
        super::super::branch_name::name_first_starts(inbox, after, &unfrozen);
    }
    // The own steps after the plan hold the first start, and the own steps' cards are asked
    // (P4 Task 5), before the usage hold and the pause, so their work waits as any work does.
    let patch = super::own_steps::routed(state, inbox, now, patch);
    // Issue #77: a change that needs no manual QA asks its decision card.
    let patch = super::qa_decision::asked(state, inbox, now, patch);
    let patch = paused_out(
        state,
        super::usage_hold::held_for_usage(state, inbox, now, patch),
    );
    let mut patch = super::ask_me::asked_out(state, inbox, now, patch);
    draft_words(state, inbox, now, &mut patch);
    // Last: the work that is left goes out, so it is the work the record names (the record of
    // what Jarvis makes is written in the commit that hands it out, before it runs). It reads
    // the inbox as the commit leaves it, as the start does once the commit lands (residual
    // I6): an answer this commit takes is a taken answer whose attachments the start stages.
    let docs = super::with_patch_docs(inbox, &patch);
    super::super::log_purge::made_by(state, &docs, &mut patch, now);
    patch
}

/// R52's leftover (P4 Task 6): a draft call the pause or the usage hold holds has no Item to
/// say why, so its request's note says it (`issue_draft::held_words`): `paused: drafts the issue
/// after Resume`, or `usage above <t> %: drafts the issue when usage drops`.
fn draft_words(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    patch: &mut Patch,
) {
    use super::super::issue_draft::{DRAFTS_THE_ISSUE, held_words};
    let after = patch.state.clone().unwrap_or_else(|| state.clone());
    let threshold = super::super::inbox::UsageRules::of_inbox(inbox).hold_above;
    let words = |after: &HudState, id: &InboxId| {
        let held = |work: &Work| matches!(work, Work::DraftIssue { request, .. } if request == id);
        if after
            .workspace
            .paused
            .as_ref()
            .is_some_and(|paused| paused.held.iter().any(held))
        {
            return Some(format!(
                "{PAUSED_LEAD}{DRAFTS_THE_ISSUE}{}",
                pause_words().tail
            ));
        }
        after
            .workspace
            .usage_held
            .held
            .iter()
            .any(held)
            .then(|| super::usage_hold::held_call_words(threshold, DRAFTS_THE_ISSUE))
    };
    let is_held_word =
        |note: &str| note.starts_with(PAUSED_LEAD) || super::usage_hold::is_call_hold_line(note);
    held_words(&after, inbox, patch, now, &words, &is_held_word);
}

/// `patch` with the work the pause holds moved into `workspace.paused.held` ([`held_out`]).
fn paused_out(state: &HudState, mut patch: Patch) -> Patch {
    let after = patch.state.as_ref().unwrap_or(state);
    if after.workspace.paused.is_none() || !patch.work.iter().any(held_while_paused) {
        return patch;
    }
    let mut next = after.clone();
    let mut passing = Vec::new();
    for work in std::mem::take(&mut patch.work) {
        if held_while_paused(&work) {
            hold(&mut next, work);
        } else {
            passing.push(work);
        }
    }
    patch.work = passing;
    if next != *state {
        patch.state = Some(next);
    }
    patch
}

/// `work` held in `next`'s pause, once, with its Item's `next` (see [`held_out`]).
fn hold(next: &mut HudState, work: Work) {
    let HudState {
        workspace, items, ..
    } = next;
    let Some(paused) = workspace.paused.as_mut() else {
        return;
    };
    hold_in(
        (&mut paused.held, &mut paused.before),
        items,
        work,
        &pause_words(),
    );
}

/// `work` held in `held`, once, its Item's `next` (in `items`) written in `words` and the one
/// it had kept in `before` (see [`held_out`]; the usage hold's router too).
pub(super) fn hold_in(
    (held, before): (&mut Vec<Work>, &mut BTreeMap<ItemId, Option<String>>),
    items: &mut IndexMap<ItemId, Item>,
    work: Work,
    words: &HoldWords,
) {
    if held.contains(&work) {
        return;
    }
    // The newest Worker piece of an Item replaces the held one, as the rules overwrite
    // `worker.pending` (fix round 1, I5: a retry's escalation over a held fix round; a
    // restart's re-send of its own copy). A stop of another row the old piece carried still
    // goes, bare. The new piece takes the old one's place: Resume keeps the order.
    let mut at = held.len();
    if worker_pending(&work)
        && let Some(old_at) = held.iter().position(|kept| {
            worker_pending(kept) && kept.item().is_some() && kept.item() == work.item()
        })
    {
        let old = held.remove(old_at);
        at = old_at;
        if let Some(stop) = bare_stop(&old).filter(|_| stop_id(&old) != stop_id(&work)) {
            held.insert(at, stop);
            at += 1;
        }
    }
    let step = the_step_that_waits(&work);
    if let Some((id, item, step)) = work
        .item()
        .zip(step)
        .and_then(|(id, step)| items.get_mut(id).map(|item| (id, item, step)))
    {
        let was_held = item.next.as_deref().is_some_and(words.ours);
        if !was_held {
            before.insert(id.clone(), item.next.clone());
        }
        if !was_held || starts(&work) {
            item.next = Some(format!("{}{step}{}", words.lead, words.tail));
        }
    }
    held.insert(at, work);
}

/// `state` with Item `id`'s held work dropped and its kept `next` forgotten: a skip, or Stop the
/// agent, ends the step that waited. The stops of the held work go all the same, bare (no work
/// after them, [`bare_stop`]): the row they stop still runs. A held deep review goes only when
/// the Item `ends` (a skip), and fails then (`deep_review::not_run`).
#[must_use]
pub(crate) fn drop_held(
    state: &mut HudState,
    id: &ItemId,
    now: &Timestamp,
    ends: bool,
) -> Vec<Work> {
    // A deep review is no step of the agent: Stop the agent keeps it held, only an end drops it.
    let goes = |work: &Work| {
        work.item() == Some(id) && (ends || !super::super::deep_review::is_deep(work))
    };
    // Its Ask me card goes too, with the work it holds (P4 Task 4).
    let asked = super::ask_me::drop_ask(state, id);
    // The usage hold's calls of the Item go too (final review I2): none carries a stop.
    let usage = &mut state.workspace.usage_held;
    let (mut dropped, kept): (Vec<Work>, Vec<Work>) =
        std::mem::take(&mut usage.held).into_iter().partition(goes);
    usage.held = kept;
    usage.before.remove(id);
    if let Some(paused) = state.workspace.paused.as_mut() {
        let (held, kept): (Vec<Work>, Vec<Work>) =
            std::mem::take(&mut paused.held).into_iter().partition(goes);
        paused.held = kept;
        paused.before.remove(id);
        dropped.extend(held);
    }
    for work in &dropped {
        super::super::deep_review::not_run(state, work, now);
    }
    let mut stops = asked;
    for stop in dropped.iter().filter_map(bare_stop) {
        if !stops.contains(&stop) {
            stops.push(stop);
        }
    }
    stops
}

/// The stop a held `work` carries, with nothing after it: a held stop dropped with the work
/// after it still stops its row. None for any other work.
pub(super) fn bare_stop(work: &Work) -> Option<Work> {
    match work {
        Work::Stop { item, id, .. } => Some(Work::Stop {
            item: item.clone(),
            id: id.clone(),
            then: None,
        }),
        _ => None,
    }
}

/// What a `pause` command doc `id` does at `taken_at`: the workspace paused, holding nothing yet;
/// while paused already, taken with [`ALREADY_PAUSED`].
pub(crate) fn take_pause(
    state: &HudState,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
) -> Taking {
    if state.workspace.paused.is_some() {
        return noted(id, doc, taken_at, Some(ALREADY_PAUSED));
    }
    let mut next = state.clone();
    next.workspace.paused = Some(Paused {
        at: taken_at.clone(),
        held: Vec::new(),
        before: std::collections::BTreeMap::new(),
    });
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, taken_at, None),
        ..Patch::default()
    })
}

/// What a `resume` command doc `id` does at `taken_at`: the pause ends, each Item's kept `next`
/// is put back while its `next` is still the pause's, and the held work is handed out in order,
/// once, but an ended Item's ([`still_wanted`]); while not paused, taken with [`NOT_PAUSED`].
pub(crate) fn take_resume(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
) -> Taking {
    let Some(paused) = state.workspace.paused.as_ref() else {
        return noted(id, doc, taken_at, Some(NOT_PAUSED));
    };
    let mut next = state.clone();
    next.workspace.paused = None;
    // A lane approval held through the pause is judged again: the pause can outlast the lane.
    crate::domain::lane_approval::at_resume(&mut next, inbox, &paused.held, taken_at);
    for (item, was) in &paused.before {
        if let Some(item) = next.items.get_mut(item).filter(|item| {
            item.next
                .as_deref()
                .is_some_and(|line| line.starts_with(PAUSED_LEAD))
        }) {
            item.next.clone_from(was);
        }
    }
    let work = paused
        .held
        .iter()
        .filter_map(|work| {
            if awaits_its_board(&next, work) {
                // Fix round 1, I4: a restart's batch whose Board commit has not landed sends
                // each start in flight there (`orphans`, the Worker live with no id): sent now
                // too, one Item would start twice.
                None
            } else if still_wanted(&next, work) {
                Some(work.clone())
            } else {
                bare_stop(work)
            }
        })
        .collect();
    let unwanted: Vec<&Work> = paused
        .held
        .iter()
        .filter(|work| !still_wanted(&next, work))
        .collect();
    for work in unwanted {
        crate::domain::deep_review::not_run(&mut next, work, taken_at);
    }
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, taken_at, None),
        work,
        ..Patch::default()
    })
}

/// Whether held `work` is a start of an Item whose batch a restart resumed and whose Board
/// commit is awaited (`batch.boardAwaited`): that commit hands it out (`orphans`), once. A held
/// review send waits for that commit too, and is dropped: that commit makes its send `Lost`
/// (`sends_lost_at_restart`, the pause gone), so one handed out now could go while a read
/// decides it was never sent.
fn awaits_its_board(state: &HudState, work: &Work) -> bool {
    if matches!(work, Work::SubmitReview { .. }) {
        return state.workspace.board_awaited();
    }
    starts(work)
        && work
            .item()
            .and_then(|id| state.items.get(id))
            .and_then(|item| item.batch.as_ref())
            .and_then(|batch| state.workspace.batches.get(batch))
            .is_some_and(|batch| batch.board_awaited)
}

/// Whether held `work` still goes out at Resume in `state`: work of no Item does; an Item's
/// while the state holds it and it is not skipped (a review send while the item's send in
/// flight is that one), and a Worker's pending work, and the claim
/// handed out beside its first start, only while its Worker lives (a start a close took back,
/// or a Worker stopped, starts and claims nothing; a held stop then goes bare, [`bare_stop`]).
pub(super) fn still_wanted(state: &HudState, work: &Work) -> bool {
    let Some(id) = work.item() else {
        return true;
    };
    let Some(item) = state.items.get(id) else {
        return false;
    };
    let needs_its_worker = worker_pending(work) || matches!(work, Work::Claim { .. });
    // An automated QA run whose card no longer runs it (the card gone, another run) is dropped.
    if let Work::RunQa { question, at, .. } = work
        && !matches!(
            state.questions.get(question),
            Some(Question::Qa { automated: Some(QaRun::Running { at: since }), .. }) if since == at
        )
    {
        return false;
    }
    // A deep review goes only while the item still waits for that very run: one ended, or a
    // newer press, runs nothing.
    if let Work::DeepReview { head, .. } = work
        && (!super::super::deep_review::runs_at(item, head) || super::super::clean_up::ended(item))
    {
        return false;
    }
    // A deep review's QA work goes only while that QA is in flight at its head (Task 17d).
    if !super::super::deep_review::qa::still_wanted(item, work) {
        return false;
    }
    // A review send goes only while the item still holds that very send in flight: an ended
    // review, or one a later read decided, sends nothing.
    if let Work::SubmitReview { commit, event, .. } = work
        && !item
            .requested_review
            .as_ref()
            .and_then(|review| review.pending_send.as_ref())
            .is_some_and(|send| {
                send.phase == SendPhase::Sending && send.head == *commit && send.event == *event
            })
    {
        return false;
    }
    // A review item that is not taken over is never pushed to and runs no Checks: a take over
    // dropped while the pause or the usage hold kept its push leaves that push to no one.
    if matches!(work, Work::Push { .. } | Work::RunChecks { .. })
        && super::super::review_items::is_review_item(item)
        && !super::super::flow::taken_over(item)
    {
        return false;
    }
    // A take over's issue goes only while that take over still waits for it (Task 18c): a
    // dropped one is a plain review item again, which makes no issue.
    if matches!(work, Work::CreateTakeOverIssue { .. })
        && !item
            .requested_review
            .as_ref()
            .and_then(|review| review.taken_over.as_ref())
            .is_some_and(|taken| taken.issue_step == IssueStep::Creating)
    {
        return false;
    }
    item.class != Class::Skipped && (!needs_its_worker || has_live_worker(item))
}
