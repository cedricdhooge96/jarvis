//! The Worker's restarts and the item commands (spec §3): the
//! escalation a `BLOCKED:` line or a `retry` makes, the start again a generic-prompt `confirm`'s Yes
//! makes, and what `retry`, `skip`, `stopAgent` (Stop the agent, P3 Task 5) and `runAutomatedQa`
//! (the QA card's Run automated QA, issue #67, `qa_run::take_run`) docs do. The
//! workspace's `pause` and `resume` commands are `rules::pause`'s, taken here first.
//!
//! The user's `retry` (P4 Task 4): on a blocked Item that holds a copy of its flow it takes a new
//! one first (D3, `flow::read_again_on_retry`), and every arm reads it; it clears If it fails'
//! spent Retry, and on an Item an Ask me card's Stop blocked it runs that step
//! (`rules::ask_me::retry_stopped`), and on an Item a step's fail blocked it grants the step and
//! skips it when the new copy does (`rules::if_fails::skipped_on_retry`). If it fails' own Retry
//! runs the step again through [`step_again`], [`worker_again`] (step 7) or [`follow_again`]
//! (step 12), never through `retry`, so it keeps the copy. Every user `retry` writes one history
//! line, `retry: starting <item>` or `retry: <why nothing starts>` (issue #132, [`take_command`]).
//! Stop the agent on an Item whose Worker is `done` stops its idle session and changes nothing
//! else ([`idle_session_stop`]); a merge with the worktrees kept stops it too.
//!
//! Pure: each rule writes the Item's new Worker and hands the Run its [`Work`]: a
//! [`Work::Stop`] of the Worker that ran, whose confirmed stop hands out the start that
//! depends on it (I5), or the start alone when no Worker runs.

use std::collections::BTreeMap;

use super::HudState;
use super::answers::NO_BATCH_IS_OPEN;
use super::board::{
    CloneCandidate, READS_THE_BOARD_AGAIN, blocked_by_the_board, blocked_for_no_clone,
};
use super::checks;
use super::cli_agent::CliAgent;
use super::design_check;
use super::dispatch::{
    Held, Places, WAITS_FOR_ANSWER, is_window_line, repo_hold, restart_place, start_kind,
    start_port, trust_hold,
};
use super::flow::{self, PlanRule, plan_rule_for};
use super::flow_step::FlowStep;
use super::follow::{self, PR_CLOSED};
use super::guard;
use super::hold::{self, HOLD_CHECKING, HoldAgain, PUTTING_ON_HOLD, hold_again};
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::{CommandType, InboxDoc};
use super::item::{self, Class, Item, PendingWork, Worker, WorkerState, has_live_worker};
use super::plan_card;
use super::plan_review;
use super::planner::{self, ITEM_HAS_STARTED, PlanStep, StartPlan};
use super::pr_merge;
use super::publish;
use super::qa::{QA_AUTHOR_FAILED, drop_open_qa, qa_line_of, waits_for_server};
use super::qa_preview;
use super::question::Question;
use super::relay::{self, WAITS_FOR_QA_PLAN, WAITS_FOR_YOUR_QA, queued, queued_qa_answers};
use super::repo_asks::waits_on_repo;
use super::repo_settings::bounds_of;
use super::repo_setup::{is_confirmed, setup_of};
use super::research;
use super::review;
use super::routing::{self, FailStep, HeldBy, PendingEscalation, Route, RoutingEvent, RoutingLine};
use super::rules::{
    BoardCommit, Patch, Taking, Work, WorkContext, noted, pause, planner_busy, qa_asks,
    skip_clean_up, taken, to_the_planner, window_taken_back,
};
use super::start_card;
use super::step_strip::enter_step;
use super::umbrella;
use super::worker::{Role, StartKind, WorkerName, handover_of};

/// The note (and the `invalid` reason) of a `changeFlow` command on an Item that started: its
/// flow is fixed (P4).
pub(crate) const FLOW_IS_FIXED: &str = "the flow is fixed once the Item started";

/// The `next` of an Item the user skipped from the HUD.
pub(crate) const OWNER_SKIP: &str = "owner skip from HUD";

/// The note of a later answer to a Question of an Item the user skipped.
pub(crate) const ITEM_SKIPPED: &str = "item skipped";

/// The note of a `retry` of an Item with no Worker and no rating.
pub(crate) const NOTHING_TO_RETRY: &str = "nothing to retry";

/// The note of a command whose Item the state does not hold.
pub(crate) const NO_SUCH_ITEM: &str = "no such Item";

/// The note of a `retry` while the Item's Worker is starting.
const STARTING: &str = "its Worker is starting";

/// The note of a `retry` of an Item that has a PR: its Worker's work is done (review of
/// Task 13: an escalation would drop the PR's Class).
pub(crate) const HAS_A_PR: &str = "the Item has a PR";

/// The note of a `retry` while the Item's Worker waits at its `QA:` line for the QA plan or
/// for the user's QA: the author runs or ran, and the Worker and its work stay (Ruling
/// 2B-U2, final review I2).
const WAITS_FOR_ITS_QA: &str = "the Item waits for its QA";

/// The note of a `retry` of a Research Item whose REPORT card's write (its issues, its comment),
/// or a Brainstorm Item whose DESIGN card's issues, are in flight (Rulings R23, R25): the record
/// of it stays, so its result lands; nothing starts.
pub(crate) const WRITE_IN_FLIGHT: &str = "its card's write is in flight";

/// The note of a `retry` while a Research Item's read of its issue's comments is in flight.
const READ_IN_FLIGHT: &str = "its read of the issue's comments is in flight";

/// The note of a `retry` of an Item whose clean up after the merge runs or waits for its card,
/// none of it failed (P1 Task 16).
pub(crate) const CLEAN_UP_RUNS: &str = "its clean up runs";

/// The reason a `retry` names when the Item's `next` says none.
const RETRIED_FROM_HUD: &str = "retried from the HUD";

/// Starts `item` (id `id`) again as `kind`: its Worker becomes the start in flight
/// (`working`, its port, no id: it holds its slot and counts under Max starts, and the
/// dispatch never starts it twice), its Class `todo`, its `next` cleared. The work: a
/// [`Work::Stop`] of the Worker that ran (its id) whose confirmed stop hands out the
/// [`Work::Dispatch`] (I5), or the dispatch alone when no Worker has an id. The dispatch's
/// `stored` is that id, which the one rule never adopts.
///
/// First the one rule of the plan (`inbox`, [`planner::start_plan`], Task 9): a start of the
/// Item's own Worker on an Item planned first whose plan is not approved is no start
/// ([`waits_for_its_plan`]), whatever the room; under the write guard it changes nothing but
/// the Item's `next` and its one line, [`planner::WAITS_FOR_ITS_PLAN`] (no "would start" of a
/// Worker that would not start). Then, under the write guard (`room` [`Held::Guarded`], U18)
/// nothing is stopped nor started: the Item keeps its Class and Worker, and its `next` and one
/// line say "would start <name>", the name of `kind`'s Worker.
pub(super) fn restart(
    id: &ItemId,
    item: &mut Item,
    kind: StartKind,
    room: Option<Held>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    when: PlanRule,
) -> Option<Work> {
    if planner::start_plan(when, inbox, id, item, &kind) == StartPlan::Held {
        if let Some(Held::Guarded { since, .. }) = room {
            if !waits_for_an_answer(item) {
                guard::hold(item, planner::WAITS_FOR_ITS_PLAN.to_owned(), since, now);
            }
            return None;
        }
        return waits_for_its_plan(id, item, now);
    }
    if let Some(Held::Guarded { name, since }) = room {
        let line = Held::Guarded {
            name: WorkerName::of_item_as(item, kind.role()).or(name),
            since,
        }
        .next();
        guard::hold(item, line, since, now);
        return None;
    }
    if let Some(held) = room {
        // No room: the Worker that ran is stopped, and the Item waits for a `retry`.
        let stop = stop_live(id, item);
        let line = held.next();
        item.class = Class::Blocked;
        item.next = Some(line.clone());
        item.add_line(now, line);
        return stop;
    }
    // The machine stays the Item's (P3 Task 7): a restart runs in the same worktree, so on the
    // machine its last Worker ran on, else the one its start card chose.
    let host = item.machine().cloned();
    let old = item.worker.take();
    let stored = old.as_ref().and_then(|worker| worker.id.clone());
    let port = old.as_ref().and_then(|worker| worker.port);
    // The new Worker is the start's `kind`'s: a `StartKind::Agent` (a `retry`'s Agent arm,
    // 2C-U7, or a resumed Run's pending start of one) writes the Agent's role; every other
    // kind (an escalation, a generic-prompt start, a branch start) is the Item's own Worker.
    let role = kind.role();
    // The planner's start enters the plan (spec §6.2 step 5); the Item's own Worker started
    // after it implements.
    match role {
        Some(Role::Plan) => enter_step(item, Some(FlowStep::Plan), now),
        None if item.step == Some(FlowStep::Plan) => {
            enter_step(item, Some(FlowStep::Implement), now);
        }
        _ => {}
    }
    let worker = Worker {
        role,
        // Kept until the start's row lands: an engine that dies before it stops the old
        // Worker again and starts the same kind (Task 13 review, I4), never adopting the
        // old row.
        pending: Some(PendingWork::Restart {
            stop: stored,
            start: kind,
        }),
        host,
        ..Worker::new(WorkerState::Working, port)
    };
    // A start a Stop took back may have run its `--bg` (Ruling I-8): this one is an orphan's,
    // bounded by the Stop (`dispatch::start_bound`).
    let work = pending_work(id, &worker, item.start_taken_back_at.is_some());
    item.worker = Some(worker);
    item.class = Class::Todo;
    item.next = None;
    work
}

/// A start of Item `id`'s own Worker that its plan holds ([`restart`], Task 9; never an Item
/// with a PR or a cherry-pick, which `planner::start_plan` never holds): the Worker that ran is
/// stopped, and the Item is `todo` with `next` [`planner::WAITS_FOR_ITS_PLAN`] (one line when
/// it changes), so the dispatch starts what its plan says next: the planner while it has
/// no plan, nothing while its plan waits for its review or the user's answer, the Worker once
/// the plan is approved. The route keeps its pending start, its note with it, for that start;
/// a start the usage window took back (`rules`' window pass) is dropped the same way. An
/// Item that waits for the user's answer (its Plan card) keeps that `next`.
pub(super) fn waits_for_its_plan(id: &ItemId, item: &mut Item, now: &Timestamp) -> Option<Work> {
    let stop = stop_live(id, item);
    item.class = Class::Todo;
    if !waits_for_an_answer(item) && item.next.as_deref() != Some(planner::WAITS_FOR_ITS_PLAN) {
        item.next = Some(planner::WAITS_FOR_ITS_PLAN.to_owned());
        item.add_line(now, planner::WAITS_FOR_ITS_PLAN.to_owned());
    }
    stop
}

/// Whether `item`'s `next` says it waits for the user's answer ([`WAITS_FOR_ANSWER`]: a Plan
/// card, a rating Question): the plan's hold leaves that line.
fn waits_for_an_answer(item: &Item) -> bool {
    item.next.as_deref() == Some(WAITS_FOR_ANSWER)
}

/// `item`'s Worker takes `port` before its start ([`restart`] keeps the port of the Worker it
/// replaces, so the start, and a later `QA:` line's URL, has one); no port changes nothing.
pub(super) fn on_port(item: &mut Item, port: Option<u16>) {
    if let Some(port) = port {
        let old = item.worker.take();
        item.worker = Some(Worker {
            port: Some(port),
            ..old.unwrap_or(Worker::new(WorkerState::Failed, None))
        });
    }
}

/// The work `worker`'s [`PendingWork`] stands for, as Item `id`'s: a restart's start (its
/// `stored` the replaced job id, which the one rule never adopts), after the stop of that
/// Worker when one ran; the resume once, after the stop of its live row when it lived.
/// `orphan`: the start or the resume is handed out again by a resumed Run, so a row the one
/// rule adopts is the paid start's (or the resume's) own (Ruling P5-R53). None without
/// pending work.
pub(super) fn pending_work(id: &ItemId, worker: &Worker, orphan: bool) -> Option<Work> {
    let (stop, then) = match worker.pending.as_ref()? {
        PendingWork::Restart { stop, start } => (
            stop,
            Work::Dispatch {
                item: id.clone(),
                port: worker.port,
                stored: stop.clone(),
                orphan,
                kind: start.clone(),
            },
        ),
        PendingWork::Resume {
            stop,
            session_id,
            text,
            since,
            rule,
            docs,
        } => (
            stop,
            Work::Resume {
                item: id.clone(),
                session_id: session_id.clone(),
                text: text.clone(),
                since: *since,
                rule: rule.clone(),
                docs: docs.clone(),
                orphan,
            },
        ),
    };
    Some(match stop {
        Some(job) => Work::Stop {
            item: id.clone(),
            id: job.clone(),
            then: Some(Box::new(then)),
        },
        None => then,
    })
}

/// Why a restart of Item `id` cannot start now (review of Task 13: an escalation and a
/// `retry` count under the agents at once, as a dispatch does): first, under the
/// write guard (`guarded`, U18), [`Held::Guarded`] (the Item's Worker's name; [`restart`]
/// names the start's own), which every caller takes as no room that never stops nor blocks:
/// only the Item's `next` and its line; [`Held::Board`] while a resumed Run awaits its Board
/// commit (3B-U6); [`Held::Setup`] while its repository's Setup is not confirmed (user-flow
/// spec §10 rule 2); [`Held::Untrusted`] while its repository's trust `confirm` or an old
/// store's reviewer `choice` holds every start of it ([`waits_on_repo`], Ruling 3C-P14: a
/// `--bg` before the answer is refused or races the entry); [`Held::Machine`]
/// when its Worker holds no `working` place and its machine has none free
/// (`dispatch::restart_place`, counted on the whole workspace `places` reads, P3 Task 7); last
/// [`Held::Trusting`] while its repository's
/// clone waits for its trust entry, which the commit then sends (`dispatch::trust_writes`,
/// final review 1). None: it starts.
pub(super) fn restart_room(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    guarded: bool,
    places: &Places<'_>,
) -> Option<Held> {
    let place = || {
        state
            .items
            .get(id)
            .and_then(|item| restart_place(state, inbox, places, item))
    };
    // With no batch at all (only loose work), the machine's agents at once still binds (P3 Task
    // 7a, review M4); the other holds are a batch's.
    let Some(batch) = state.workspace.last() else {
        return place().filter(|_| !guarded);
    };
    let run = &state.workspace;
    if guarded {
        return Some(Held::Guarded {
            name: state.items.get(id).and_then(WorkerName::of_item),
            since: Some(batch.began_at),
        });
    }
    if batch.board_awaited {
        return Some(Held::Board);
    }
    let repo = state.items.get(id).map(|item| item.repo.as_str());
    if repo.is_some_and(|repo| !is_confirmed(state, repo)) {
        return Some(Held::Setup);
    }
    if let Some(held) = repo.and_then(|repo| repo_hold(run, &waits_on_repo(state, inbox), repo)) {
        return Some(held);
    }
    if let Some(held) = place() {
        return Some(held);
    }
    repo.and_then(|repo| trust_hold(run, repo))
}

/// The escalation of `item` (id `id`, spec §8.6): a new session of its Worker, for `reason`, on
/// the cell its route waits to start (`route.pending`, which a FAIL, a `retry` or the ceiling
/// card's Yes wrote), [`restart`] with [`StartKind::Escalation`]. The route's start commit
/// (`worker::routes_committed`) clamps that cell and writes the Item's Tier; its landing counts
/// it and writes "retried on <cell>: <trigger>: <reason>"; the start's fill hands the old
/// Worker's work over (`worker::handover_of`). The rated Tier is never touched. When `room`
/// holds a [`Held`] (no room, the write guard) no start is made: the Worker that ran is
/// stopped and the Item held, as [`restart`] does, and the route keeps its pending start, its
/// note with it, for the Item's next start.
///
/// An Item with a PR is in a fix round (3B-U3), and stays on that PR and its Class, never a fresh
/// start from the issue: a cherry-pick Worker starts again as itself on its PR's branch; any
/// other a [`StartKind::Branch`] on the branch its PR's last read found, with
/// [`follow::escalated_fix_text`]. With no branch read yet: [`waits_for_its_branch`].
pub(super) fn escalate(
    id: &ItemId,
    item: &mut Item,
    reason: &str,
    room: Option<Held>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    when: PlanRule,
) -> Vec<Work> {
    // A take over's Worker starts again only pinned to the head taken over (Task 18a).
    if super::flow::taken_over(item) {
        let stop = stop_live(id, item);
        let again = super::take_over::again(id, item).unwrap_or_default();
        return stop.into_iter().chain(again).collect();
    }
    if room.is_some() {
        let kind = StartKind::Escalation {
            reason: reason.to_owned(),
        };
        return restart(id, item, kind, room, inbox, now, when)
            .into_iter()
            .collect();
    }
    let on_its_pr = item
        .pr
        .as_ref()
        .map(|pr| (pr.number, pr.head_ref.clone(), pr.head_repo.clone()));
    if let Some((number, None, _)) = on_its_pr {
        return waits_for_its_branch(id, item, number, now);
    }
    // A cherry-pick Worker starts again as itself (Ruling 3A-P8), on its own route.
    let kind = match (pr_merge::cherry_pick_start(item), &on_its_pr) {
        (Some(cherry_pick), _) => cherry_pick,
        (None, Some((number, Some(branch), fork))) => StartKind::Branch {
            head: None,
            take_over: false,
            branch: branch.clone(),
            // With a hand-over pending its fenced note carries the reason, which the old
            // Worker's text reaches: never in the message (review I4).
            text: follow::escalated_fix_text(
                *number,
                handover_of(item).is_none().then_some(reason),
                item.pr
                    .as_ref()
                    .and_then(|pr| pr.open_round.as_ref())
                    .map(|round| round.text.as_str()),
            ),
            doc: None,
            fork: fork.clone(),
        },
        (None, _) => StartKind::Escalation {
            reason: reason.to_owned(),
        },
    };
    let class = if item.cherry_pick_of.is_some() {
        Some(Class::CherryPick)
    } else if on_its_pr.is_some() {
        // `blocked`: a `retry`'s, which goes back to following its PR.
        Some(match item.class {
            Class::Blocked => Class::InReview,
            class => class,
        })
    } else {
        None
    };
    let restarted = restart(id, item, kind, room, inbox, now, when);
    if let Some(class) = class {
        item.class = class;
    }
    restarted.into_iter().collect()
}

/// The routing line of an escalation of Item `id` (`item`) that `room` held (spec §8.6, §8.10:
/// the log records the held start as held): no room, or the write guard; the cell its route
/// waits to start on. None when it starts, or when nothing waits on the route.
#[must_use]
pub(super) fn held_line(
    id: &ItemId,
    item: &Item,
    room: Option<&Held>,
    now: &Timestamp,
) -> Option<RoutingLine> {
    let held = match room? {
        Held::Guarded { .. } => HeldBy::Guard,
        Held::ReadsTheWindow
        | Held::WindowCard { .. }
        | Held::Window(_)
        | Held::Usage(_)
        | Held::NewWork(_) => HeldBy::Window,
        _ => HeldBy::NoRoom,
    };
    let tier = item.route.as_ref()?.pending()?.target();
    Some(
        RoutingEvent::Held {
            item: id.clone(),
            tier,
            held,
        }
        .at(now),
    )
}

/// Whether an escalation may start a new Worker for `item`: its PR, when it has one, takes a
/// Worker's push now ([`follow::may_fix`]): its own, or another's under the current `otherPRs:
/// follow` as `review_items::other_prs` reads it (a review item's PR is never another's to
/// push to). With another value a `BLOCKED:` blocks the Item, and a `retry` starts nothing.
pub(super) fn may_escalate(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> bool {
    let began_at = state.workspace.began_at();
    // A taken-over PR is the Worker's to push to (Task 18a), whatever its follow says.
    item.pr.is_none()
        || super::flow::taken_over(item)
        || (item.repo_name().is_some()
            && follow::may_fix(
                follow::is_own(item, began_at),
                super::review_items::other_prs(state, item, &flow::of_item(state, inbox, item)),
            ))
}

/// An escalation of `item` on its PR #`number` with no branch read yet (3B-U3): the Worker that
/// ran stopped, the Item `blocked` with [`follow::no_branch_read`], and the PR read now
/// ([`Work::ReadPr`]), which a Run-blocked Item's read does with no step: a `retry` then starts
/// it ([`waits_to_escalate`]).
fn waits_for_its_branch(id: &ItemId, item: &mut Item, number: u32, now: &Timestamp) -> Vec<Work> {
    let mut work: Vec<Work> = stop_live(id, item).into_iter().collect();
    let line = follow::no_branch_read(number);
    item.class = Class::Blocked;
    item.next = Some(line.clone());
    item.add_line(now, line);
    if let Some(repo) = item.repo_name() {
        work.push(Work::read_pr(id, repo, number));
    }
    work
}

/// Whether `item`, on its PR with no live Worker, waits for an escalation in its fix round
/// that did not start: `blocked` for its branch ([`follow::no_branch_read`]) or for room
/// ([`Held::for_room`]); or (review I3 of Task 6d) its start failed, the Item kept on its PR
/// (Bug A) with a `failed` Worker that has no session while its route still waits on the PR's
/// fix escalation. A `retry` escalates it again, where [`HAS_A_PR`] else ends a `retry`.
fn waits_to_escalate(item: &Item) -> bool {
    let (Some(pr), Some(next)) = (item.pr.as_ref(), item.next.as_deref()) else {
        return false;
    };
    let held = item.class == Class::Blocked
        && (next == follow::no_branch_read(pr.number)
            || Held::for_room(next)
            || next == pause::STOPPED_BY_YOU);
    let failed_start = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.state == WorkerState::Failed && worker.session_id.is_none());
    let fix_waits = item
        .route
        .as_ref()
        .and_then(Route::pending)
        .is_some_and(PendingEscalation::is_fix);
    // Only while the Item follows its PR or is blocked: a merged (`done`) or skipped Item takes
    // no paid Worker on its PR (Task 6d's re-review).
    let follows = item.class.follows_a_pr() || item.class == Class::Blocked;
    let start_failed = follows && failed_start && fix_waits;
    !has_live_worker(item) && (held || start_failed)
}

/// The stop of `item`'s Worker when it lives: its state `failed` (it ends without a
/// result: no slot held, no longer followed), and a [`Work::Stop`] with nothing after it
/// when it has an id. Its pending work goes either way (a message's branch start in flight,
/// or one a down dev server took back, `rules::dev_served`): nothing starts on an Item
/// whose Worker was stopped. A Worker that does not live keeps its state.
pub(super) fn stop_live(id: &ItemId, item: &mut Item) -> Option<Work> {
    let worker = item.worker.as_mut()?;
    worker.pending = None;
    if !worker.state.is_live() {
        return None;
    }
    worker.state = WorkerState::Failed;
    worker.id.clone().map(|job| Work::Stop {
        item: id.clone(),
        id: job,
        then: None,
    })
}

/// What a `retry` or `skip` command doc `id` does, at `now`; `None` for any other
/// doc (and a `stop`, which `rules` takes).
///
/// - `retry`: a closed batch's held Item its batch read `blocked` or `chained` goes on as
///   loose work, `todo` and rated if it has no rating ([`freed_from_its_batch`], Ruling R36).
///   A held loose Item whose start card was answered Not now is asked it again
///   ([`loose_card_again`], Ruling R35). A merge's write that failed is sent again with no live
///   batch too ([`merge_writes_again`], final review I1). Else with no live Run, taken with
///   [`NO_BATCH_IS_OPEN`].
///   Past the first Yes, an Item a gate
///   left out or still decides is taken with that line (`start_card::held_by_the_gate`). A
///   Research Item's read of its issue's comments that failed is sent again, one in flight only
///   noted ([`research_read_again`]). An Agent (`worker.role`) is
///   started again as itself, one ESCALATE step from its role's cell on its own Worker's flag
///   (spec §8.6). An Item with a Worker (live or ended) takes one ESCALATE step of its route,
///   not counted ([`retry_worker`]: at the ceiling noted `routing::nothing_above`, issue
///   #108, unless its last FAIL was over time: then a fresh session on the same cell, issue
///   #136), its `next` as the reason (the failures named), its
///   Worker stopped first; one whose Worker is starting is taken with [`STARTING`]. An Item with no Worker but a rating
///   (a start that failed, Ruling T11a) is started again as the dispatch starts it
///   (`dispatch::start_kind`: its Agent first for a Research or Generate Item), on its own
///   Tier: the one rule adopts a row a late `--bg` left, which counts as the paid start it was
///   (`orphan`). An old store's Item `blocked` for no local clone ([`no_clone_again`]): read
///   again (P5-R38: with no clone yet it then waits for its clone). An Item blocked by its board
///   row's why (`board::blocked_by_the_board`, issue #30): its issue read again, with the line
///   [`READS_THE_BOARD_AGAIN`]; the read's change says what it found. None of these:
///   [`NOTHING_TO_RETRY`]. An Item whose PR closed without a merge
///   (`next` [`PR_CLOSED`]) gets a first Worker on a new branch ([`retry_closed_pr`]). A
///   clean up after the merge that failed is sent again ([`clean_up_again`], P1 Task 16).
/// - `skip`: the Item `skipped` with [`OWNER_SKIP`], its live Worker stopped and its worktrees
///   cleaned up as after a merge (`rules::skip_clean_up`, P3 Task 6), its Questions deleted (a
///   later answer is noted [`ITEM_SKIPPED`]).
///
/// An Item the state does not hold: [`NO_SUCH_ITEM`]. Each is taken with no note else.
/// While a booting Run awaits its Board commit, none is taken yet (`None`): the state is
/// the Run before's, and the actor takes it after the commit.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one route per `retry` case, in the order the rules take them; each is a call"
)]
fn take_a_command(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    board: BoardCommit,
    ctx: &WorkContext<'_>,
) -> Option<Taking> {
    let InboxDoc::Command { command, item, .. } = doc else {
        return None;
    };
    let now = ctx.wake.now;
    let guarded = ctx.write_guard;
    // The workspace's pause waits for no batch's Board commit (P3 Task 5).
    match command {
        CommandType::Pause => return Some(pause::take_pause(state, id, doc, now)),
        CommandType::Resume => return Some(pause::take_resume(state, inbox, id, doc, now)),
        // The first launch's end (user-flow P5, D1) is the workspace's, as the pause.
        CommandType::SetupPassed => {
            return Some(super::machine_setup::take_setup_passed(state, id, doc, now));
        }
        _ => {}
    }
    // Before its Board commit a booting Run's state is the Run before's, and a resumed Run's
    // task reads no stop or start: an Item command waits for the commit (the actor takes it
    // then). A Run that was boarded follows its Workers meanwhile (3B-U6): a skip and Stop the
    // agent go on, and a `retry` waits: its arms start a Worker, or send what that commit checks.
    let board = match command {
        CommandType::Skip
        | CommandType::StopAgent
        | CommandType::RunAutomatedQa
        | CommandType::CheckQaServer
        | CommandType::RestartQaServer => board.of_workers(state),
        _ => board,
    };
    if board.holds(state) {
        return None;
    }
    let only = |note: &str| Some(noted(id, doc, now, Some(note)));
    let Some(item_id) = item.as_ref().filter(|item| state.items.contains_key(*item)) else {
        return only(NO_SUCH_ITEM);
    };
    if *command == CommandType::StopAgent {
        return Some(stop_the_agent(state, inbox, id, doc, item_id, now));
    }
    let mut next = state.clone();
    let mut notes = taken(id, doc, now, None);
    let work = match command {
        CommandType::Retry => {
            // A Research or Brainstorm Item's write in flight keeps its record: nothing is
            // retried (R23, R25).
            if state.items.get(item_id).is_some_and(|item| {
                research::write_in_flight(item) || super::brainstorm::write_in_flight(item)
            }) {
                return only(WRITE_IN_FLIGHT);
            }
            // A retry takes back the end card's "Leave it blocked" (P3 Task 6).
            if let Some(item) = next.items.get_mut(item_id) {
                item.left_blocked = false;
                // If it fails' Retry runs once more by itself again after the user's (D11).
                item.retried_steps.clear();
            }
            // D3 (P4 Task 4): the user's RETRY on a blocked Item takes a new copy of its flow,
            // and every arm below reads it; If it fails' own Retry keeps its copy.
            let reread = next
                .items
                .get_mut(item_id)
                .is_some_and(|item| flow::read_again_on_retry(state, inbox, item, now))
                .then(|| next.clone());
            let state = reread.as_ref().unwrap_or(state);
            // Ruling R36: a closed batch's Item its batch read blocked goes on as loose work.
            if let Some(work) = freed_from_its_batch(state, inbox, item_id, &mut next, now) {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work,
                    ..Patch::default()
                }));
            }
            // Ruling R35: a held loose Item whose card was answered Not now is asked it again.
            if let Some(asked) = loose_card_again(state, inbox, item_id, ctx, &mut next) {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    asked: vec![asked],
                    ..Patch::default()
                }));
            }
            if state.workspace.live().is_none() {
                // Final review I1: a merge's write that failed on an Item a batch that ended
                // keeps goes again with no batch open.
                if let Some(work) = state
                    .items
                    .get(item_id)
                    .and_then(|item| merge_writes_again(item_id, item, state, inbox, guarded))
                {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work,
                        ..Patch::default()
                    }));
                }
                return only(NO_BATCH_IS_OPEN);
            }
            // A gate decides the Item, or left it out: no retry starts it past the gate.
            if let Some(held) = start_card::held_by_the_gate(state, inbox, item_id) {
                return only(held);
            }
            let room = restart_room(state, inbox, item_id, guarded, &ctx.places());
            // Before the first Yes no Worker starts (D18): each start arm below says so.
            let before_the_yes = !start_card::passed(state, inbox);
            let item = next.items.get_mut(item_id)?;
            // The window card's No held the Item until its window resets: a `retry` clears the
            // hold, and the window rule applies afresh to its start (spec §8.7).
            if let Some(route) = item.route.as_mut() {
                route.release_window();
            }
            // A start the window took back (its Worker `failed`, `windowHeld`, the start
            // pending; whole-branch review I5): the held start goes again as it was, a
            // message's text and attachments with it, through the commit's window pass, which
            // applies the rule afresh. Never a new start (an escalation's, a fix's) over it.
            if window_taken_back(item).is_some() {
                if before_the_yes {
                    return only(start_card::WAITS_FOR_A_GATE);
                }
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    ..Patch::default()
                }));
            }
            // A resume that ran no turn (the P2 try 2): the same resume goes again. It makes the
            // Worker `working`, so it needs a free agent place as a start does (P3 Task 7, the P2
            // gap): with none, nothing is sent and the retry is noted with the hold's line.
            let place = room
                .as_ref()
                .filter(|held| matches!(held, Held::Machine(_)));
            if let Some(held) = place.filter(|_| item.next.as_deref() == Some(item::NO_NEW_TURN)) {
                let line = held.clone().next();
                return only(&line);
            }
            // An Item an Ask me card's Stop blocked (P4 Task 4, D10): the step runs now.
            if let Some(work) =
                super::rules::ask_me::retry_stopped(state, inbox, (item_id, item), ctx)
            {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work,
                    ..Patch::default()
                }));
            }
            // An Item blocked on an own step (P4 Task 5): the step runs again, on the new copy.
            if let Some(work) =
                super::rules::own_steps::retry(state, inbox, (item_id, item), (guarded, now))
            {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work,
                    ..Patch::default()
                }));
            }
            // A step that failed (P4 Task 4): the RETRY is its Yes (an Ask me card lets it
            // through), and a step the new copy of the flow skips is skipped, not run (D3).
            if let Some(step) = super::rules::if_fails::failed_step(item) {
                if !item.granted_steps.contains(&step) {
                    item.granted_steps.push(step);
                }
                if let Some(work) = super::rules::if_fails::skipped_on_retry(
                    state,
                    inbox,
                    (item_id, item),
                    step,
                    ctx,
                ) {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work,
                        ..Patch::default()
                    }));
                }
            }
            match resume_again(item_id, item, guarded, now) {
                Some(Ok(work)) => {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work,
                        ..Patch::default()
                    }));
                }
                Some(Err(note)) => return only(note),
                None => {}
            }
            // The On Hold writes (Review Focus 5): only the halves that failed are sent
            // again, an issue already opened linked, never a second comment or issue; an
            // Item with a PR too (it keeps it while On Hold).
            // Else the QA author that failed twice runs again; the Worker and its work stay,
            // no start is counted (Ruling 2B-U2). A PR closed unmerged: a new branch.
            let again = match hold_again(state, inbox, item_id, item, guarded) {
                Some(again) => match hold_work(item_id, item, again) {
                    Ok(work) => Some(work),
                    Err(note) => return only(note),
                },
                None if item.next.as_deref() == Some(PR_CLOSED) => {
                    if before_the_yes {
                        return only(start_card::WAITS_FOR_A_GATE);
                    }
                    match retry_closed_pr(
                        item_id,
                        item,
                        room.clone(),
                        inbox,
                        now,
                        plan_rule_for(state, inbox, item_id),
                    ) {
                        Ok(work) => Some(work),
                        Err(note) => return only(&note),
                    }
                }
                None => match qa_again(state, inbox, item_id, item, guarded) {
                    Some(Ok(work)) => Some(work),
                    Some(Err(note)) => return only(note),
                    // A checks block (P1 Task 9): the checks run again, no start counted.
                    None => match checks_again(item_id, item, guarded, now) {
                        Some(Ok(work)) => Some(work),
                        Some(Err(note)) => return only(note),
                        // A review block (P2 Task 7): the reviewers run again.
                        None => match review_again(item_id, item, guarded, now) {
                            Some(Ok(work)) => Some(work),
                            Some(Err(note)) => return only(note),
                            // A publish block (P1 Task 10): the push and the open again.
                            None => match publish_again(item_id, item, guarded, now) {
                                Some(Ok(work)) => Some(work),
                                Some(Err(note)) => return only(note),
                                None => None,
                            },
                        },
                    },
                },
            };
            if let Some(work) = again {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work,
                    ..Patch::default()
                }));
            }
            if waits_for_its_qa(item) {
                return only(WAITS_FOR_ITS_QA);
            }
            // A follow that stopped (red checks after two fixes, U5; bot-only rounds after
            // two, 3A-U3): the count starts again from the retry's line, and the PR is read
            // again at once.
            if let Some(work) = follow_again(item_id, item, now) {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work: vec![work],
                    ..Patch::default()
                }));
            }
            // An umbrella stopped on a failed close or read (Task 14): its children read again.
            if let Some(work) = umbrella_again(item_id, item, now) {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work: vec![work],
                    ..Patch::default()
                }));
            }
            // A merge's follow-up (Task 13): a card move or an issue close that failed is
            // sent again; a cherry-pick Worker that could not start starts again.
            match follow_up_again(
                item_id,
                item,
                room.clone(),
                before_the_yes,
                state,
                inbox,
                ctx,
            ) {
                Some(Ok(work)) => {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work,
                        ..Patch::default()
                    }));
                }
                Some(Err(note)) => return only(&note),
                None => {}
            }
            // A clean up after the merge that failed (P1 Task 16): sent again.
            match clean_up_again(state, item_id, item, guarded, now) {
                Some(Ok(work)) => {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work,
                        ..Patch::default()
                    }));
                }
                Some(Err(note)) => return only(note),
                None => {}
            }
            // A take over's Worker starts again through the read that pins it (Task 18a),
            // never as an escalation's unpinned start on the bot's branch.
            if let Some(work) = super::take_over::again(item_id, item) {
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work,
                    ..Patch::default()
                }));
            }
            // The whole state: a review item of another batch may hold the PR.
            if waits_to_escalate(item) && may_escalate(ctx.workspace.unwrap_or(state), inbox, item)
            {
                if before_the_yes {
                    return only(start_card::WAITS_FOR_A_GATE);
                }
                // Its Worker on the branch takes a port as a message's does (`start_on_branch`);
                // none free or a dev server down: noted, the Item waits as it is.
                if room.is_none() {
                    match start_port(state, inbox, item, ctx.ports) {
                        Ok(port) => on_port(item, port),
                        Err(held) => return only(&held.next()),
                    }
                }
                let reason = hold::last_blocked_reason(item)
                    .unwrap_or(RETRIED_FROM_HUD)
                    .to_owned();
                let events = held_line(item_id, item, room.as_ref(), now)
                    .into_iter()
                    .collect();
                let when = plan_rule_for(state, inbox, item_id);
                let work = escalate(item_id, item, &reason, room, inbox, now, when);
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work,
                    events,
                    ..Patch::default()
                }));
            }
            if item.pr.is_some() {
                return only(HAS_A_PR);
            }
            // A Research Item's read of its issue's comments that failed reads again; one in
            // flight is only noted.
            match research_read_again(state, inbox, item_id, item) {
                Some(ReadAgain::Work(work)) => {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work: vec![work],
                        ..Patch::default()
                    }));
                }
                Some(ReadAgain::Note(note)) => return only(note),
                None => {}
            }
            // An old store's Item blocked for no local clone: read again, as a probe's change
            // would (P5-R38: with no clone yet it then waits for its clone). A read: before the
            // first Yes and under the guard too.
            if blocked_for_no_clone(item) {
                let began_at = state.workspace.began_at();
                return match no_clone_again(item_id, item, ctx.clones, now, began_at) {
                    Ok(work) => Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        work: vec![work],
                        ..Patch::default()
                    })),
                    Err(note) => only(&note),
                };
            }
            // Issue #30: a block the board made (In Review without a closing PR, a foreign
            // blocker, …) reads the board again for the Item, whose change says what it found
            // (`board::read_again_line`). A read: before the first Yes and under the guard too.
            if blocked_by_the_board(item) {
                let Some(key) = item.issue_key() else {
                    return only(NOTHING_TO_RETRY);
                };
                item.add_line(now, READS_THE_BOARD_AGAIN.to_owned());
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: notes,
                    work: vec![Work::ClassifyAgain {
                        item: item_id.clone(),
                        key,
                    }],
                    ..Patch::default()
                }));
            }
            // An Item whose planner does not live (or with no Worker) starts what its plan says
            // (spec §4), never by the stored role alone: a plan refused, or a planner that ended
            // with no plan or failed, plans again while the Item is planned first (its plan
            // goes); a plan written and not approved waits for its review; an approved plan, or
            // planning turned off, starts the Item's own Worker.
            let when = plan_rule_for(state, inbox, item_id);
            let item = next.items.get_mut(item_id)?;
            let planner_ended = item
                .worker
                .as_ref()
                .is_some_and(|worker| worker.role == Some(Role::Plan) && !worker.state.is_live());
            if planner_ended || item.worker.is_none() {
                if planner::plans_again(item) && planner::plan_first(when, inbox, item_id, item) {
                    item.plan = None;
                }
                match planner::step(when, inbox, item_id, item) {
                    PlanStep::Waits => {
                        let work = plan_waits_again(state, inbox, item_id, item, guarded, now);
                        if work.is_empty() {
                            return only(NOTHING_TO_RETRY);
                        }
                        return Some(Taking::Taken(Patch {
                            state: Some(next),
                            inbox: notes,
                            work,
                            ..Patch::default()
                        }));
                    }
                    PlanStep::Work if planner_ended => {
                        if before_the_yes {
                            return only(start_card::WAITS_FOR_A_GATE);
                        }
                        let kind = start_kind(state, inbox, item_id, item);
                        // Only a start that is made says so: no room, the guard or the plan's
                        // hold write their own line.
                        if room.is_none()
                            && planner::start_plan(when, inbox, item_id, item, &kind)
                                != StartPlan::Held
                        {
                            item.add_line(now, format!("{RETRIED_FROM_HUD}: started again"));
                        }
                        let when = plan_rule_for(state, inbox, item_id);
                        let work = restart(item_id, item, kind, room, inbox, now, when);
                        return Some(Taking::Taken(Patch {
                            state: Some(next),
                            inbox: notes,
                            work: work.into_iter().collect(),
                            ..Patch::default()
                        }));
                    }
                    PlanStep::Work | PlanStep::Plan => {}
                }
            }
            match retry_start(state, inbox, item_id, &mut next, room, now) {
                Ok(started) => {
                    return Some(Taking::Taken(Patch {
                        state: Some(next),
                        inbox: notes,
                        ..started
                    }));
                }
                Err(note) => return only(&note),
            }
        }
        CommandType::Skip => {
            // The pause's held work of it goes with it (P3 Task 5); a held stop still stops.
            let held_stops = pause::drop_held(&mut next, item_id, now, true);
            let item = next.items.get_mut(item_id)?;
            // Its worktrees are cleaned up as a merged Item's are (P3 Task 6), its live Worker
            // stopped first.
            let work = skip_clean_up(state, item_id, item, ctx);
            item.class = Class::Skipped;
            item.next = Some(OWNER_SKIP.to_owned());
            // Its own steps in flight go (P4 Task 5, review C1): no late result moves it.
            item.own_runs.clear();
            item.start_taken_back_at = None;
            item.held_for_yes = false;
            item.kept_from_batch = false;
            item.add_line(now, OWNER_SKIP.to_owned());
            next.questions
                .retain(|_, question| question.item() != Some(item_id));
            // The docs queued for its Worker go with it (Review Focus 3).
            notes.extend(queue_ended(state, inbox, item_id, now));
            with_held_stops(work, held_stops)
        }
        // "Plan first" (spec §2, A10): taken while the Item has not started, so the newest
        // taken `plan` command of the Item is there for `planner::plan_first` to read; the
        // dispatch after the commit starts what it now says. Past the start it is noted.
        // User-flow P4: the Item's flow, before its first start: the user's pick (Task 6); the
        // actor refuses one past the start `invalid` (`flow::change_flow_refusal`), so this note
        // is for a command that raced the start.
        CommandType::ChangeFlow => {
            let InboxDoc::Command { flow, .. } = doc else {
                return None;
            };
            let item = next.items.get_mut(item_id)?;
            if planner::has_started(item) || !super::flow::flow_may_change(item) {
                return only(FLOW_IS_FIXED);
            }
            // `validate` refuses a changeFlow with no flow at `inbox.add`; a flow deleted since
            // is noted in the words of the refusal (`flow::no_flow`).
            let flow = flow.as_ref()?;
            if !super::flow::has_flow(state, inbox, &item.repo, flow) {
                return only(&super::flow::no_flow(&item.repo, flow));
            }
            if super::review_items::is_review_item(item) {
                return only(super::flow::REVIEW_ITEM_FLOW);
            }
            if let Some(refusal) = super::flow::flow_refusal_for(item, flow) {
                return only(refusal);
            }
            // The user's pick (P4 Task 6): no longer the proposal, so a rating keeps it.
            super::flow::pick(item, flow);
            // A change to Research reads the issue's comments first, as a rating does: a
            // report already on the issue is not posted twice.
            super::research::research_reads(&mut next, inbox, Some(item_id))
        }
        CommandType::Plan => {
            let InboxDoc::Command { on, .. } = doc else {
                return None;
            };
            let item = next.items.get_mut(item_id)?;
            if planner::has_started(item) {
                return only(ITEM_HAS_STARTED);
            }
            // Off: a running planner stops (`Work::Stop`), and the plan goes, so a later
            // `on: true` plans again. On: nothing to do here (an approved plan stays).
            if *on == Some(false) {
                // A planner's start in flight (no id yet) has no row to stop, and its late
                // `Started` would take the slot of the Worker this commit dispatches: as a
                // `retry`, the command waits for the start ("its Worker is starting").
                if planner::planner_live(item)
                    && item
                        .worker
                        .as_ref()
                        .is_some_and(|worker| worker.id.is_none())
                {
                    return only(STARTING);
                }
                // The planner goes: a running one is stopped, a start the window held (its
                // pending start) is dropped, and an Item it left blocked (`no plan:`, `plan
                // refused`, a held start) is startable again: its own Worker starts.
                // Only an Item its planner alone blocks is freed (whole-branch review I4, the
                // approve's guard): a board's block, On Hold or another open Question stands.
                let mut stop = None;
                if item
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.role == Some(Role::Plan))
                {
                    let freed = planner::blocked_by_its_planner_alone(
                        item_id,
                        item,
                        &state.questions,
                        inbox,
                    );
                    stop = stop_live(item_id, item);
                    if let Some(worker) = item.worker.as_mut() {
                        worker.window_held = false;
                    }
                    if freed {
                        item.class = Class::Todo;
                        item.next = None;
                    }
                }
                item.plan = None;
                // Its open Plan card goes with the plan: an Approve would approve no plan.
                for open in plan_card::open_cards(state, inbox, item_id) {
                    next.questions.remove(&open);
                }
                stop.into_iter().collect()
            } else {
                Vec::new()
            }
        }
        // Issue #67: the QA card's Run automated QA.
        CommandType::RunAutomatedQa => {
            match super::qa_run::take_run(state, inbox, item_id, &mut next, now, guarded) {
                Ok(work) => work,
                Err(note) => return only(note),
            }
        }
        // Issue #84: the QA card's readiness check and its Restart the QA server.
        CommandType::CheckQaServer => {
            match super::qa_ready::take_check(state, inbox, item_id, &mut next, now) {
                Ok(work) => work,
                Err(note) => return only(note),
            }
        }
        CommandType::RestartQaServer => {
            match super::qa_ready::take_restart(state, inbox, item_id, &mut next, now, guarded) {
                Ok(work) => work,
                Err(note) => return only(note),
            }
        }
        // Issue #128: the PR Item's Read the PR again and Merge.
        CommandType::ReadPr => match super::pr_actions::take_read(state, item_id, &mut next, now) {
            Ok(work) => work,
            Err(note) => return only(note),
        },
        CommandType::MergePr => {
            match super::pr_actions::take_merge(
                (state, ctx.workspace.unwrap_or(state)),
                inbox,
                item_id,
                &mut next,
                now,
            ) {
                Ok(work) => work,
                Err(note) => return only(note),
            }
        }
        CommandType::OutOfLane => {
            let item = next.items.get_mut(item_id)?;
            if let Err(note) = super::fast_lane::take_out(item) {
                return only(note);
            }
            // The row's card comes from the read of its PR that the dispatch asks for.
            Vec::new()
        }
        CommandType::DeepReview => {
            match super::deep_review::take((state, inbox), item_id, &mut next, now, guarded) {
                Ok(work) => work,
                Err(note) => return only(note),
            }
        }
        CommandType::DeepReviewQa => {
            match super::deep_review::qa::take(
                (state, inbox),
                item_id,
                &mut next,
                (now, guarded),
                (ctx.workspace.unwrap_or(state), &ctx.ports.listening),
            ) {
                Ok(work) => work,
                Err(note) => return only(note),
            }
        }
        CommandType::Pause
        | CommandType::Resume
        | CommandType::StopAgent
        | CommandType::SetupPassed => return None,
    };
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: notes,
        work,
        ..Patch::default()
    }))
}

/// What a `retry` or `skip` command doc `id` does ([`take_a_command`]), and, for a `retry`, the
/// one history line that says what it did (issue #132): `retry: starting <item>` when it sends
/// work, else `retry: <the note>` (the reason it starts nothing, which the HUD shows only until
/// the Item moves on). An arm's own lines (`retried from the HUD: started again`) stay beside it.
#[must_use]
pub(crate) fn take_command(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    board: BoardCommit,
    ctx: &WorkContext<'_>,
) -> Option<Taking> {
    let taking = take_a_command(state, inbox, id, doc, board, ctx)?;
    let InboxDoc::Command {
        command: CommandType::Retry,
        item: Some(item_id),
        ..
    } = doc
    else {
        return Some(taking);
    };
    let Taking::Taken(mut patch) = taking else {
        return Some(taking);
    };
    let line = match patch.inbox.get(id) {
        Some(InboxDoc::Command {
            note: Some(note), ..
        }) => format!("{RETRY_LINE}: {note}"),
        _ if !patch.work.is_empty() => format!("{RETRY_LINE}: starting {item_id}"),
        _ => format!("{RETRY_LINE}: taken for {item_id}"),
    };
    let mut next = patch.state.take().unwrap_or_else(|| state.clone());
    let before = state.items.get(item_id).map(|item| &item.history);
    if let Some(item) = next.items.get_mut(item_id) {
        // The retry's line goes before the lines its arm wrote: the rules that follow a retry
        // read the newest line (`board::read_again_line`), and the arm's line stays the last.
        let arms: Vec<u64> = item
            .history
            .keys()
            .copied()
            .filter(|at| before.is_none_or(|lines| !lines.contains_key(at)))
            .collect();
        let arms: Vec<String> = arms
            .into_iter()
            .filter_map(|at| item.history.remove(&at))
            .collect();
        item.add_line(ctx.wake.now, line);
        for arm in arms {
            item.add_line(ctx.wake.now, arm);
        }
    }
    patch.state = Some(next);
    Some(Taking::Taken(patch))
}

/// The start of a `retry`'s own history line (issue #132).
const RETRY_LINE: &str = "retry";

/// What Stop the agent (`stopAgent`, board 6.6) on Item `item_id` does at `now`: its Worker
/// stops ([`stop_live`]: `failed`, its pending work dropped, a [`Work::Stop`] of its row, which
/// the pause lets pass) and the Item is `blocked` with `next` [`pause::STOPPED_BY_YOU`] and the
/// line `blocked: stopped by you`, so its Retry starts it again (one ESCALATE step, as any
/// blocked Worker's). The pause's held work of it is dropped: a start the pause holds (a
/// Worker with no row yet) stops with no row to stop. The Worker's open cards go (its
/// Question, its `qa` card, its permission card; fix round 1, I2: an answer would resume the
/// stopped session; an own step's open card too, P4 Task 5 fix round 2), and each answer queued for it is taken with [`pause::STOPPED_BY_YOU`];
/// the start card and MERGE? stay, and a message still resumes the stopped session (Ruling
/// R38, 2B-U4: the user's own act). A Worker that does not live, or a start in flight the
/// pause does not hold (its row may come any moment): taken with [`pause::NO_AGENT_RUNS`] or
/// [`STARTING`], nothing changed.
fn stop_the_agent(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    item_id: &ItemId,
    now: &Timestamp,
) -> Taking {
    let only = |note: &str| noted(id, doc, now, Some(note));
    let Some(worker) = state
        .items
        .get(item_id)
        .and_then(|item| item.worker.as_ref())
    else {
        return only(pause::NO_AGENT_RUNS);
    };
    if !worker.state.is_live() {
        return stop_the_idle_session(state, (id, doc), item_id, now);
    }
    let start_held = state.workspace.paused.as_ref().is_some_and(|paused| {
        paused
            .held
            .iter()
            .any(|work| work.item() == Some(item_id) && work.runs_a_worker())
    });
    let start_held = start_held
        || state
            .items
            .get(item_id)
            .is_some_and(super::rules::ask_me::holds_a_start);
    if worker.id.is_none() && !start_held {
        return only(STARTING);
    }
    let mut next = state.clone();
    let held_stops = pause::drop_held(&mut next, item_id, now, false);
    let Some(item) = next.items.get_mut(item_id) else {
        return only(NO_SUCH_ITEM);
    };
    let work = with_held_stops(stop_live(item_id, item), held_stops);
    // An own step in flight is stopped too (P4 Task 5, review C2): no late result moves the
    // Item or resumes the session; RETRY runs the step again.
    let own_cards = super::rules::own_steps::stopped_by_you(item);
    item.class = Class::Blocked;
    item.next = Some(pause::STOPPED_BY_YOU.to_owned());
    item.add_line(
        now,
        format!("{}{}", hold::BLOCKED_LINE, pause::STOPPED_BY_YOU),
    );
    let cards: Vec<QuestionId> = state
        .questions
        .iter()
        .filter(|(_, question)| {
            question.item() == Some(item_id)
                && (relay::is_workers_question(question)
                    || matches!(question, Question::Qa { .. } | Question::Permission { .. }))
        })
        .map(|(qid, _)| qid.clone())
        .chain(own_cards)
        .collect();
    next.questions.retain(|qid, _| !cards.contains(qid));
    let mut notes = taken(id, doc, now, None);
    // An Allow or a Deny that waits for the relay's read of its card (`Work::Relay`) goes too.
    notes.extend(
        inbox
            .iter()
            .filter(|(_, queued)| {
                matches!(queued, InboxDoc::Approval { question, done_at: None, .. }
                    if cards.contains(question))
            })
            .flat_map(|(queued_id, queued)| {
                taken(
                    queued_id,
                    queued,
                    now,
                    Some(pause::STOPPED_BY_YOU.to_owned()),
                )
            }),
    );
    notes.extend(
        queued(state, inbox, item_id)
            .into_iter()
            .chain(queued_qa_answers(state, inbox, item_id))
            .filter(|(_, queued)| !matches!(queued, InboxDoc::Message { .. }))
            .flat_map(|(queued_id, queued)| {
                taken(
                    &queued_id,
                    queued,
                    now,
                    Some(pause::STOPPED_BY_YOU.to_owned()),
                )
            }),
    );
    Taking::Taken(Patch {
        state: Some(next),
        inbox: notes,
        work,
        ..Patch::default()
    })
}

/// The history line of a stopped idle session ([`stop_the_idle_session`]).
pub(crate) const STOPPED_THE_IDLE_SESSION: &str = "stopped the idle agent session";

/// Whether the session of `item`'s Worker serves its QA now, so no turn end stops it (bounded
/// resources, Task 12; fact F1: `claude stop` keeps a session's background shells, but the
/// session could not answer a restart). Two cases. It serves the plan's production preview or
/// more instances ([`qa_preview::serves_the_plans_mode`]). Or the QA is its own, a `qa-serve:`
/// message's (ruling R15: a dev command with no port word, or an old store's;
/// [`checks::qa_serving`] with no engine start, [`checks::engine_serves_qa`]) and its QA card
/// is open (ruling R21: `next` [`WAITS_FOR_YOUR_QA`]), or the line that ends the turn opens it
/// (`opens_the_card`: its `QA:` line). After the card's answer the session is stopped at its
/// next result line.
#[must_use]
pub(super) fn serves_qa_from_its_session(item: &Item, opens_the_card: bool) -> bool {
    qa_preview::serves_the_plans_mode(item)
        || (checks::qa_serving(item)
            && !checks::engine_serves_qa(item)
            && (opens_the_card || item.next.as_deref() == Some(WAITS_FOR_YOUR_QA)))
}

/// The stop of the session of Item `id`'s Worker whose turn ended with a result line (bounded
/// resources, Task 12): `was` the Item before the line, `item` after it, `opens_the_card`
/// whether the line is the `QA:` line that opens its QA card. An idle session holds memory for
/// nothing, and the next round resumes it by its `session_id` as before, so the Worker keeps
/// its id and its session. `None` while a resume is in flight (`worker.pending`), for a Worker
/// held On Hold (its continue resumes it), and for a session that serves QA
/// ([`serves_qa_from_its_session`], judged before the line: the QA it serves needs it). The
/// caller adds the other cases: no usage cut, no open permission card, no restart or resume
/// among the commit's work.
#[must_use]
pub(super) fn turn_end_stop(
    id: &ItemId,
    (was, item): (&Item, &Item),
    opens_the_card: bool,
) -> Option<Work> {
    let worker = item
        .worker
        .as_ref()
        .filter(|worker| worker.pending.is_none() && !worker.held)?;
    if serves_qa_from_its_session(was, opens_the_card) {
        return None;
    }
    worker.id.clone().map(|job| Work::Stop {
        item: id.clone(),
        id: job,
        then: None,
    })
}

/// The stop of the session of `item`'s Worker that is not live but may still run: a Worker
/// `done` (its turn ended, its PR or its design went on) leaves its session idle and alive
/// (issue #132: since bounded resources Task 12 a result line stops it at its turn end
/// ([`turn_end_stop`]), so this stop is the one for a session a later resume woke and the
/// merge's), and a `claude stop` of one that is gone is no failure. `Some` when the Worker is
/// `done` and has a job id, whatever the Item's class; a `failed` Worker was stopped when it
/// failed. The Item is not blocked: only the session ends, and a later fix round resumes it
/// under its sessionId as before.
pub(super) fn idle_session_stop(id: &ItemId, item: &Item) -> Option<Work> {
    let worker = item
        .worker
        .as_ref()
        .filter(|worker| worker.state == WorkerState::Done)?;
    worker.id.clone().map(|job| Work::Stop {
        item: id.clone(),
        id: job,
        then: None,
    })
}

/// Stop the agent on an Item whose Worker is not live: when its session may still run
/// ([`idle_session_stop`]) the session is stopped and one line says so; else
/// [`pause::NO_AGENT_RUNS`].
fn stop_the_idle_session(
    state: &HudState,
    (id, doc): (&InboxId, &InboxDoc),
    item_id: &ItemId,
    now: &Timestamp,
) -> Taking {
    let Some(stop) = state
        .items
        .get(item_id)
        .and_then(|item| idle_session_stop(item_id, item))
    else {
        return noted(id, doc, now, Some(pause::NO_AGENT_RUNS));
    };
    let mut next = state.clone();
    if let Some(item) = next.items.get_mut(item_id) {
        item.add_line(now, STOPPED_THE_IDLE_SESSION.to_owned());
    }
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        work: vec![stop],
        ..Patch::default()
    })
}

/// `stop` (an Item's live Worker's stop, if any, or a skip's clean up, which stops it first) and
/// each bare stop of the work the pause held for it (`pause::drop_held`), each row stopped once.
fn with_held_stops(stop: impl IntoIterator<Item = Work>, held_stops: Vec<Work>) -> Vec<Work> {
    let mut work: Vec<Work> = stop.into_iter().collect();
    let row = |work: &Work| match work {
        Work::Stop { item, id, .. } => Some((item.clone(), id.clone())),
        _ => None,
    };
    for held in held_stops {
        let stopped =
            row(&held).is_some_and(|held| work.iter().any(|w| row(w) == Some(held.clone())));
        if !stopped && !work.contains(&held) {
            work.push(held);
        }
    }
    work
}

/// The line of a `retry` that frees a closed batch's blocked Item (Ruling R36).
pub(crate) const READ_AS_LOOSE_WORK: &str = "retried from the HUD: read as loose work";

/// A `retry` of Item `id` that a close freed while its batch read it `blocked` or `chained`
/// (`Item.keptFromBatch`, held for the user's Yes; Ruling R36), in `next` at `now`: the mark
/// cleared, the Item `todo` with the line [`READ_AS_LOOSE_WORK`], and its rating when it has
/// none (the loose group's next read rates it again if its text changed); its loose start card
/// then asks it (`start_card::loose_cards`). None for any other Item.
fn freed_from_its_batch(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    let item = next.items.get_mut(id).filter(|item| {
        item.kept_from_batch
            && item.held_for_yes
            && item.batch.is_none()
            && matches!(item.class, Class::Blocked | Class::Chained)
    })?;
    item.kept_from_batch = false;
    item.class = Class::Todo;
    item.next = None;
    item.class_before_hold = None;
    item.add_line(now, READ_AS_LOOSE_WORK.to_owned());
    let parked = super::park::parked(state, inbox);
    Some(
        super::carry::to_rate(next, &parked)
            .into_iter()
            .filter(|work| work.item() == Some(id))
            .collect(),
    )
}

/// The loose card a `retry` of Item `id` asks again in `next` (`start_card::loose_card_again`, Ruling
/// R35): a held loose Item whose card was answered Not now. None for any other Item.
fn loose_card_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    ctx: &WorkContext<'_>,
    next: &mut HudState,
) -> Option<QuestionId> {
    let item = state.items.get(id)?;
    if !item.held_for_yes || item.batch.is_some() {
        return None;
    }
    let facts = start_card::CardFacts {
        clones: ctx.clones,
        dispatch: None,
        workspace: ctx.workspace,
        note: start_card::usage_note(state, inbox),
    };
    let parked = super::park::parked(state, inbox);
    start_card::loose_card_again(next, inbox, &parked, id, &facts, ctx.wake.now)
}

/// A `retry` of Item `id` (`item`) whose plan waits (`planner::PlanStep::Waits`, Task 8): the
/// way on of a plan nothing moves any more. A revision that never reached its planner (a resume
/// that did not land, a planner busy at the verdict) goes to it again ([`to_the_planner`], the
/// line [`plan_review::REVISION_AGAIN`]); else the reviewer is asked again (`plan.reviewing`,
/// the line [`plan_review::REVIEWED_AGAIN`]: a review still in flight lands once, the round and
/// text being the same). None while the Plan card waits for the user, while the planner works,
/// or under the write guard (no reviewer runs).
fn plan_waits_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Vec<Work> {
    if guarded || planner_busy(item) || !plan_card::open_cards(state, inbox, id).is_empty() {
        return Vec::new();
    }
    let Some(plan) = item.plan.as_mut() else {
        return Vec::new();
    };
    if let Some(text) = plan.revising.clone() {
        item.add_line(now, plan_review::REVISION_AGAIN.to_owned());
        let work = to_the_planner(id, item, text, now);
        return work;
    }
    let round = plan.rounds;
    plan.reviewing = Some(round);
    item.add_line(now, plan_review::REVIEWED_AGAIN.to_owned());
    vec![Work::ReviewPlan {
        item: id.clone(),
        round,
    }]
}

/// A `retry` of `item` (id `id`) whose follow stopped (Plan 3A, `next`
/// [`follow::CHECKS_STILL_RED`] or [`follow::BOT_ROUNDS_STOPPED`]): the line
/// [`follow::RETRY_CHECKS`] or [`follow::RETRY_BOTS`] (the rounds count from it), Class
/// `in-review`, `next` `""`, and its PR read again ([`Work::ReadPr`]). A design check that
/// never came to a verdict (Task 11: failed, or one the engine died in;
/// [`design_check::never_landed`], by the state, never `next`, which a restart leaves unset
/// and another step may overwrite) the same way, its `pr.designHead` cleared so the read
/// checks the head again, the line [`design_check::RETRY_CHECK`]; and so an Item held by
/// differences no fix may follow ([`design_check::differs_no_fix`], another's PR under
/// `mergeOnly`). Task 12: a merge refused
/// on a head (`pr_merge::refused_head`) or blocked for want of one merge method
/// ([`pr_merge::NO_MERGE_METHOD`]) the same way, the line [`pr_merge::RETRY_MERGE`]: the
/// read tries the merge again (its job reads the PR once more first). A resolve refused
/// ([`follow::resolve_refused`]) the same way, the line [`follow::RETRY_RESOLVE`], and a
/// re-request refused ([`follow::re_request_refused`]), the line [`follow::RETRY_RE_REQUEST`]:
/// with both refused one `retry` writes both. A `retry` of a stop on the design's differences
/// ([`follow::DESIGN_STILL_DIFFERS`]) also clears `pr.designHead`, so the same head is checked
/// again on the copy as it is now (issue #138). None for any other Item.
pub(super) fn follow_again(id: &ItemId, item: &mut Item, now: &Timestamp) -> Option<Work> {
    let next = item.next.as_deref().unwrap_or_default();
    let refused = item.class.follows_a_pr() && pr_merge::refused_head(item).is_some();
    let no_method = next.starts_with(pr_merge::NO_MERGE_METHOD);
    let held = design_check::is_differs_no_fix(next);
    let stopped = match next {
        follow::CHECKS_STILL_RED => Some(follow::RETRY_CHECKS),
        follow::BOT_ROUNDS_STOPPED | follow::DESIGN_STILL_DIFFERS => Some(follow::RETRY_BOTS),
        _ => None,
    };
    let line = match stopped {
        Some(line) => {
            // Issue #138: a stop on the design's differences may be an old copy's: the head is
            // checked again, reading the copy as it is now.
            if next == follow::DESIGN_STILL_DIFFERS {
                item.pr.as_mut()?.design_head = None;
            }
            line
        }
        None if design_check::ask_again(item) => design_check::RETRY_CHECK,
        None if held => {
            item.pr.as_mut()?.design_head = None;
            design_check::RETRY_CHECK
        }
        None if no_method || refused => pr_merge::RETRY_MERGE,
        None if follow::re_request_refused(item) => {
            if follow::resolve_refused(item) {
                item.add_line(now, follow::RETRY_RESOLVE.to_owned());
            }
            follow::RETRY_RE_REQUEST
        }
        None if follow::resolve_refused(item) => follow::RETRY_RESOLVE,
        None => return None,
    };
    let key = item.pr_key(id)?;
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else {
        Class::InReview
    };
    item.next = Some(String::new());
    item.add_line(now, line.to_owned());
    Some(Work::ReadPr {
        item: id.clone(),
        key,
    })
}

/// A `retry` of an umbrella `item` (id `id`) that stopped ([`umbrella::stopped`]): `next`
/// cleared, the line [`umbrella::retry_line`], and its children read again
/// ([`Work::ReadUmbrella`]). None for any other Item.
fn umbrella_again(id: &ItemId, item: &mut Item, now: &Timestamp) -> Option<Work> {
    let number = item.n.int()?;
    if !umbrella::stopped(item, number) {
        return None;
    }
    let key = item.issue_key()?;
    item.next = Some(String::new());
    item.add_line(now, umbrella::retry_line(number));
    Some(Work::ReadUmbrella {
        item: id.clone(),
        key,
    })
}

/// A `retry` of Item `id` (`item`) whose clean up after its merge failed (P1 Task 16, D7):
/// each of its worktrees whose clean up failed last (`clean_up::failed_last`: a "could not
/// clean up" line, not resent since) is sent again, its own Worker stopped first when its job
/// id is known (`rules::clean_ups_of`: a Worker that did not stop may still run), with the
/// line `clean_up::retried` for each (its end is counted from there) and the step
/// [`FlowStep::CleanUp`]; never `force` (the card's Remove). Under the write guard only its
/// "would clean up" lines: nothing sent, the step and the failed lines kept, so a `retry`
/// without the guard sends it. Nothing failed while a clean up runs or waits for its card
/// (the step, the guard off): noted [`CLEAN_UP_RUNS`]. None else.
fn clean_up_again(
    state: &HudState,
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Option<Result<Vec<Work>, &'static str>> {
    use super::clean_up;
    let failed = |name: &WorkerName| clean_up::failed_last(item, name);
    let work = super::rules::clean_ups_of(state, id, item, failed);
    if work.is_empty() {
        let runs = !guarded && item.step == Some(FlowStep::CleanUp);
        return runs.then_some(Err(CLEAN_UP_RUNS));
    }
    let names: Vec<WorkerName> = work
        .iter()
        .filter_map(|clean| match clean {
            Work::Stop { then, .. } => then.as_deref(),
            other => Some(other),
        })
        .filter_map(|clean| match clean {
            Work::CleanUp { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    if guarded {
        let began_at = state.workspace.began_at();
        for name in &names {
            item.add_once(now, clean_up::would_clean_up(name), began_at);
        }
        return Some(Ok(Vec::new()));
    }
    for name in &names {
        item.add_line(now, clean_up::retried(name));
    }
    enter_step(item, Some(FlowStep::CleanUp), now);
    Some(Ok(work))
}

/// The merge's writes on `item` (id `id`) that failed, sent again (see [`follow_up_again`]): a
/// card move to the done Status, an issue close, a merged head branch's delete. None when none
/// failed. They need no batch open: an Item a done batch keeps is retried too (final review
/// I1), and the loose group's reader moves its card.
fn merge_writes_again(
    id: &ItemId,
    item: &Item,
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    guarded: bool,
) -> Option<Vec<Work>> {
    let began_at = state.workspace.began_at();
    let setup = setup_of(state, inbox, &item.repo);
    let done = setup.status_words().done;
    let mut work = Vec::new();
    if setup.moves_cards() && pr_merge::move_failed(item, &done, began_at, guarded) {
        work.push(Work::MoveDone {
            item: id.clone(),
            key: item.issue_key()?,
        });
    }
    if item
        .n
        .int()
        .is_some_and(|n| pr_merge::close_failed(item, n, guarded))
    {
        work.push(Work::CloseIssue {
            item: id.clone(),
            key: item.issue_key()?,
            comment: None,
        });
    }
    // A merged head branch whose delete failed (P2 Task 9) is deleted again.
    if let Some((branch, head)) = pr_merge::head_to_delete(item)
        && pr_merge::delete_failed(item, branch, guarded)
    {
        work.push(Work::DeleteBranch {
            item: id.clone(),
            repo: item.repo_name()?,
            branch: branch.to_owned(),
            head: head.to_owned(),
        });
    }
    (!work.is_empty()).then_some(work)
}

/// A `retry` of a merge's follow-up on `item` (id `id`, Task 13): a card move to the done
/// Status that failed (`pr_merge::move_failed`) or an issue close that failed
/// (`pr_merge::close_failed`) is sent again, and so is a merged head branch's delete that failed
/// (`pr_merge::delete_failed`, P2 Task 9); a cherry-pick Worker with no PR and no live
/// Worker (its start found no room, or failed) starts again as itself under `room` (none:
/// the note of why, nothing changed), but `before_the_yes`, noted. None for any other Item.
fn follow_up_again(
    id: &ItemId,
    item: &mut Item,
    room: Option<Held>,
    before_the_yes: bool,
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Option<Result<Vec<Work>, String>> {
    let now = ctx.wake.now;
    let when = plan_rule_for(state, inbox, id);
    if let Some(work) = merge_writes_again(id, item, state, inbox, ctx.write_guard) {
        return Some(Ok(work));
    }
    if item.pr.is_some() || has_live_worker(item) {
        return None;
    }
    let kind = pr_merge::cherry_pick_start(item)?;
    if before_the_yes {
        return Some(Err(start_card::WAITS_FOR_A_GATE.to_owned()));
    }
    if let Some(held) = room {
        if matches!(held, Held::Guarded { .. }) {
            return Some(Ok(restart(id, item, kind, Some(held), inbox, now, when)
                .into_iter()
                .collect()));
        }
        return Some(Err(held.next()));
    }
    item.add_line(
        now,
        format!("{RETRIED_FROM_HUD}: the cherry-pick starts again"),
    );
    let work = restart(id, item, kind, None, inbox, now, when)
        .into_iter()
        .collect();
    item.class = Class::CherryPick;
    Some(Ok(work))
}

/// A `retry` of `item` (id `id`) `blocked` for no local clone ([`blocked_for_no_clone`], an
/// old store's): its issue read again ([`Work::ClassifyAgain`]), with the line "retried from the
/// HUD: a clone of <owner/name> is found, read again" when one is, else "retried from the HUD:
/// read again; Jarvis clones <owner/name>" (P5-R38: with still no clone the read makes it wait
/// for the clone its Tie makes); each line once in the Run that `began_at`.
fn no_clone_again(
    id: &ItemId,
    item: &mut Item,
    clones: &[CloneCandidate],
    now: &Timestamp,
    began_at: Option<u64>,
) -> Result<Work, String> {
    let key = item.issue_key().ok_or(NOTHING_TO_RETRY)?;
    let line = if clones.iter().any(|clone| clone.repo == key.repo) {
        format!(
            "{RETRIED_FROM_HUD}: a clone of {} is found, read again",
            key.repo
        )
    } else {
        format!("{RETRIED_FROM_HUD}: read again; Jarvis clones {}", key.repo)
    };
    item.add_once(now, line, began_at);
    Ok(Work::ClassifyAgain {
        item: id.clone(),
        key,
    })
}

/// The start a `retry` of Item `item_id` makes in `next` (see [`take_command`]): an Agent
/// again as itself, a Worker escalated, a failed start again as the dispatch starts it; else
/// the note it is taken with.
/// A `retry` of `item` (id `id`) whose PR closed without a merge (Plan 3A, `next`
/// [`PR_CLOSED`]): a first Worker on a new branch, its `pr` and `rating.resumeBranch`
/// dropped, its earlier Worker stopped first. With no room (`room`), the note of why and
/// nothing changed: the Item waits as it is for another `retry`.
fn retry_closed_pr(
    id: &ItemId,
    item: &mut Item,
    room: Option<Held>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    when: PlanRule,
) -> Result<Vec<Work>, String> {
    if let Some(held) = room {
        if matches!(held, Held::Guarded { .. }) {
            // Under the guard nothing changes but the "would start" line: the PR stays.
            let kind = pr_merge::cherry_pick_start(item).unwrap_or(StartKind::First);
            return Ok(restart(id, item, kind, Some(held), inbox, now, when)
                .into_iter()
                .collect());
        }
        return Err(held.next());
    }
    item.pr = None;
    if let Some(rating) = item.rating.as_mut() {
        rating.resume_branch.clear();
    }
    item.add_line(
        now,
        format!("{RETRIED_FROM_HUD}: {PR_CLOSED}, a new branch"),
    );
    // A cherry-pick PR closed unmerged: the cherry-pick Worker starts again as itself.
    let kind = pr_merge::cherry_pick_start(item).unwrap_or(StartKind::First);
    let cherry_pick = matches!(kind, StartKind::CherryPick { .. });
    let work = restart(id, item, kind, None, inbox, now, when)
        .into_iter()
        .collect();
    if cherry_pick {
        item.class = Class::CherryPick;
    }
    Ok(work)
}

fn retry_start(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item_id: &ItemId,
    next: &mut HudState,
    room: Option<Held>,
    now: &Timestamp,
) -> Result<Patch, String> {
    let when = plan_rule_for(state, inbox, item_id);
    let Some(item) = next.items.get_mut(item_id) else {
        return Err(NO_SUCH_ITEM.to_owned());
    };
    // Before the first Yes no Worker starts (D18): each arm below is a start.
    if !start_card::passed(state, inbox) && (item.worker.is_some() || item.rating.is_some()) {
        return Err(start_card::WAITS_FOR_A_GATE.to_owned());
    }
    if let Some(held @ Held::Guarded { .. }) = &room {
        // Under the guard (U18) the start the retry would make is one "would start" line,
        // whatever the arm; nothing else changes. The rating arm skips the room check
        // below, never the guard.
        let kind = match &item.worker {
            Some(worker) if worker.state.is_live() && worker.id.is_none() => {
                return Err(STARTING.to_owned());
            }
            Some(Worker {
                role: Some(role), ..
            }) => StartKind::Agent { role: *role },
            Some(_) => StartKind::First,
            None if item.rating.is_some() => start_kind(state, inbox, item_id, item),
            None => return Err(NOTHING_TO_RETRY.to_owned()),
        };
        return Ok(Patch {
            work: restart(item_id, item, kind, Some(held.clone()), inbox, now, when)
                .into_iter()
                .collect(),
            ..Patch::default()
        });
    }
    match &item.worker {
        Some(worker) if worker.state.is_live() && worker.id.is_none() => Err(STARTING.to_owned()),
        // An Agent starts again as itself, its one ESCALATE step from its role's cell (spec
        // §8.6, replacing 2C-U7's "again on Opus"; the user's way to a stronger model, as its
        // `BLOCKED:` takes no step, the ruling of 2026-11-15): its own Worker's flag, never the
        // Item's route; a Research session's REPORT card gone.
        Some(Worker {
            role: Some(role), ..
        }) => {
            let role = *role;
            let name = WorkerName::of_item(item)
                .map_or_else(|| role.word().to_owned(), |name| name.to_string());
            item.add_line(now, format!("{RETRIED_FROM_HUD}: {name} starts again"));
            // A Research session's REPORT card goes with its report: the new session reports
            // again (a report already posted stays posted).
            next.questions.remove(&QuestionId::of_report(item_id));
            let item = next.items.get_mut(item_id).ok_or(NO_SUCH_ITEM)?;
            if let Some(research) = item.research.as_mut() {
                *research = research::Research {
                    posted: research.posted,
                    ..research::Research::default()
                };
            }
            let work = restart(
                item_id,
                item,
                StartKind::Agent { role },
                room,
                inbox,
                now,
                when,
            );
            if let Some(worker) = item.worker.as_mut().filter(|worker| worker.role.is_some()) {
                worker.escalated = true;
            }
            Ok(Patch {
                work: work.into_iter().collect(),
                ..Patch::default()
            })
        }
        Some(_) => retry_worker(state, inbox, item_id, next, room, now),
        None if item.rating.is_some() => {
            item.add_line(now, format!("{RETRIED_FROM_HUD}: started again"));
            // What the dispatch starts first (the Task 6 review): an Agent's start that
            // failed left no Worker, so no role, and a Research or Generate Item
            // starts its Agent again, never its own Worker.
            let kind = start_kind(state, inbox, item_id, item);
            // No room check: the failed start's `--bg` may have run, and its row, which
            // the one rule adopts, would run unfollowed if the start were refused. But the
            // trust write's hold (final review 1): a clone that waits for its entry ran no
            // `--bg`, and the held start sends the write (`dispatch::trust_writes`). Read here,
            // not from `room`, which answers a full slot first (re-review).
            let room = trust_hold(&state.workspace, &item.repo);
            let mut start = restart(item_id, item, kind, room, inbox, now, when);
            // The failed start's `--bg` may have run (its row showed late): a row the
            // one rule adopts now is that paid start's own, so it counts.
            if let Some(Work::Dispatch { orphan, .. }) = &mut start {
                *orphan = true;
            }
            Ok(Patch {
                work: start.into_iter().collect(),
                ..Patch::default()
            })
        }
        None => Err(NOTHING_TO_RETRY.to_owned()),
    }
}

/// A `retry` of Item `item_id`'s own Worker (live or ended) in `next`, the state `state`
/// becomes (spec §8.6): one ESCALATE step of its route, not counted in the Item's two, and
/// whatever the count; while a start waits on the route (an escalation no room held, a
/// `retry`'s step), the retry is that start, its note with it. The reason is its `next` (the
/// failures named), and what it hands over the waiting start's, or its card's, last message,
/// else its Worker's last `BLOCKED:` turn. Under the ceiling: [`escalate`], the Item's open
/// `qa` Questions and On Hold proposal dropped. At the ceiling after an over-time FAIL
/// (`routing::is_over_time`, issue #136): [`escalate`] on the cell it ran on, the same model
/// going on in a fresh session. At the ceiling after any other FAIL: noted
/// [`routing::nothing_above`], the Item as it is (issue #108: no card past the ceiling). A Worker adopted with no
/// rating has no route (call 29): nothing to retry.
fn retry_worker(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item_id: &ItemId,
    next: &mut HudState,
    room: Option<Held>,
    now: &Timestamp,
) -> Result<Patch, String> {
    let item = next.items.get_mut(item_id).ok_or(NO_SUCH_ITEM)?;
    let repo = item.repo_name();
    // While its `BLOCKED:` line's blocker is read, the reason is the line's; while its
    // proposal is open, the proposal's (`next` there is "waits for your answer").
    let checking = item
        .next
        .as_deref()
        .and_then(hold::checking_reason)
        .zip(repo.as_ref())
        .map(|(reason, repo)| hold::blocked_line(reason, repo).reason);
    let open = hold::open_worker_proposals(state, inbox, item_id);
    let proposed = || {
        let repo = repo.as_ref()?;
        open.iter()
            .filter_map(|qid| state.questions.get(qid))
            .find_map(|question| hold::proposed(question, repo))
            .map(|proposed| proposed.source.reason().to_owned())
    };
    // The route's last FAIL's bare reason (review I3): the Item's `next` holds it with its
    // "(stopped at …)" line.
    let failed_for = || {
        item.route
            .as_ref()
            .and_then(Route::failed_for)
            .map(str::to_owned)
    };
    let reason = checking
        .or_else(proposed)
        .or_else(failed_for)
        .or_else(|| item.next.clone())
        .filter(|next| {
            !next.trim().is_empty()
                && !next.starts_with(guard::WOULD)
                && !Held::for_room(next)
                && !is_window_line(next)
        })
        .unwrap_or_else(|| RETRIED_FROM_HUD.to_owned());
    let bounds = bounds_of(inbox, &item.repo);
    if item.route.is_none()
        && let Some(rated) = item.rating.as_ref().map(|rating| rating.tier)
    {
        item.route = Some(Route::new(rated, &bounds));
    }
    let last = item
        .route
        .as_ref()
        .and_then(Route::held_last)
        .map(str::to_owned)
        .or_else(|| item.worker.as_ref().and_then(|w| w.last_message.clone()))
        .unwrap_or_default();
    let route = item.route.as_mut().ok_or(NOTHING_TO_RETRY)?;
    match route.retried(&reason, &last, &bounds) {
        FailStep::Escalate(_) => {
            let events = held_line(item_id, item, room.as_ref(), now)
                .into_iter()
                .collect();
            let when = plan_rule_for(state, inbox, item_id);
            let work = escalate(item_id, item, &reason, room, inbox, now, when);
            // The new Worker's `QA:` line is round 1 again (final review I2); the old one's
            // On Hold proposal goes with it (its answer is then superseded).
            drop_open_qa(state, inbox, item_id, item, &mut next.questions, now);
            for open in &open {
                next.questions.remove(open);
            }
            Ok(Patch {
                work,
                events,
                ..Patch::default()
            })
        }
        // Issue #108: no card offers a cell past the ceiling; the user raises it in Settings.
        FailStep::Stopped => Err(routing::nothing_above(
            &CliAgent::Claude.tier_text(route.ran_on()),
        )),
    }
}

/// The work a `retry` of Item `item_id`'s (`item`'s) On Hold writes sends (`hold_again`),
/// its `next` set to what is in flight; or the note it is taken with.
fn hold_work(
    item_id: &ItemId,
    item: &mut Item,
    again: HoldAgain,
) -> Result<Vec<Work>, &'static str> {
    match again {
        HoldAgain::Order(order) => {
            item.next = Some(PUTTING_ON_HOLD.to_owned());
            Ok(vec![Work::Hold(order)])
        }
        HoldAgain::Check(key) => {
            item.next = Some(HOLD_CHECKING.to_owned());
            Ok(vec![Work::CheckHold {
                item: item_id.clone(),
                key,
            }])
        }
        HoldAgain::Note(note) => Err(note),
    }
}

/// What a `retry` of a Research Item's read of its issue's comments does.
enum ReadAgain {
    /// The read sent again.
    Work(Work),
    /// Taken with this note, nothing else.
    Note(&'static str),
}

/// The `retry` of Research Item `item` (`id`) at the read of its issue's comments (the
/// engine's, not the session's): one in flight ([`research::RESEARCH_READING`]) is noted
/// [`READ_IN_FLIGHT`]; one that failed reads again. None for any other Item: its REPORT
/// card's writes are asked again by the card itself (Ruling R23).
fn research_read_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &mut Item,
) -> Option<ReadAgain> {
    let line = item.next.as_deref()?;
    if !research::is_research(state, inbox, item) || !research::waits_on_read(line) {
        return None;
    }
    if line == research::RESEARCH_READING {
        return Some(ReadAgain::Note(READ_IN_FLIGHT));
    }
    let key = item.issue_key()?;
    item.next = Some(research::RESEARCH_READING.to_owned());
    Some(ReadAgain::Work(Work::ReadReport {
        item: id.clone(),
        key,
    }))
}

/// Whether `item`'s Worker waits, `blocked` at its `QA:` line, for the QA plan or for the
/// user's QA.
fn waits_for_its_qa(item: &Item) -> bool {
    item.worker
        .as_ref()
        .is_some_and(|worker| worker.state == WorkerState::Blocked)
        && matches!(
            item.next.as_deref(),
            Some(WAITS_FOR_QA_PLAN | WAITS_FOR_YOUR_QA)
        )
}

/// The QA author's call again for `item` (`id`) whose `next` says the author failed
/// ([`QA_AUTHOR_FAILED`]), waits for a dev server that did not start ([`waits_for_server`],
/// final review I1) or was held by the write guard ([`guard::QA_HELD`]), and whose Worker
/// still waits, `blocked`, at its `QA:` line, whose URL and commit its history holds
/// ([`qa_line_of`]): the work the line asks (`rules::qa_asks`: the dev server's check,
/// and the author at once only with no dev server or a URL `n/a`). The Item waits for the
/// plan again. Under the write guard (`guarded`, U18) the server and the author are the
/// Worker side's, which runs nothing: the note [`guard::QA_HELD`] and nothing changed. None
/// for any other Item.
fn qa_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
) -> Option<Result<Vec<Work>, &'static str>> {
    let failed = item.next.as_deref().is_some_and(|next| {
        next.starts_with(QA_AUTHOR_FAILED) || waits_for_server(next) || next == guard::QA_HELD
    });
    let blocked = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.state == WorkerState::Blocked);
    if !failed || !blocked {
        return None;
    }
    if guarded {
        return Some(Err(guard::QA_HELD));
    }
    let (url, sha) = qa_line_of(item)?;
    let work = qa_asks(state, inbox, id, item, url, sha)?;
    item.next = Some(WAITS_FOR_QA_PLAN.to_owned());
    Some(Ok(work))
}

/// The resume again for `item` (`id`) when its Worker's resume ran no turn (`next`
/// [`item::NO_NEW_TURN`], `rules`' no-new-turn block): the resume as it was sent
/// (`resumeTurn.sent`: its text, grant and docs) goes again to the Worker's session, its row
/// stopped first, kept in `worker.pending` as any resume; the Worker `working`, the Item's Class
/// back to its Worker's (`in-review` or `cherry-pick` with a PR, else `todo`), `next` cleared,
/// the line "retried from the HUD: resume sent again". Under the write guard nothing is sent
/// ([`guard::NOTHING_SENT`]). None for any other Item.
fn resume_again(
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Option<Result<Vec<Work>, &'static str>> {
    if item.next.as_deref() != Some(item::NO_NEW_TURN) {
        return None;
    }
    let worker = item.worker.as_mut()?;
    let session_id = worker.session_id.clone()?;
    let Some(PendingWork::Resume {
        text, rule, docs, ..
    }) = worker.resume_turn.as_ref().map(|turn| turn.sent.clone())
    else {
        return None;
    };
    if guarded {
        return Some(Err(guard::NOTHING_SENT));
    }
    worker.pending = Some(PendingWork::Resume {
        stop: worker.id.clone(),
        session_id,
        text,
        since: u64::try_from(now.epoch_millis()).ok(),
        rule,
        docs,
    });
    worker.resume_turn = None;
    worker.state = WorkerState::Working;
    let work = pending_work(id, worker, false);
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    item.next = None;
    item.add_line(now, format!("{RETRIED_FROM_HUD}: resume sent again"));
    Some(Ok(work.into_iter().collect()))
}

/// The checks again for `item` (`id`) when they blocked it (`checks::is_checks_block`: they
/// still failed after the fix rounds and the escalation, or could not run), its Worker's session
/// kept (P1 Task 9): the line [`checks::CHECKS_AGAIN`] (the fails in a row count from it), the
/// Worker `blocked` at its turn's end again, the Item's Class back to its Worker's (`in-review`
/// or `cherry-pick` with a PR, else `todo`), at [`FlowStep::Checks`] with `next`
/// `checks::running` at the commit of its newest result line, and one [`Work::RunChecks`]. Under
/// the write guard too: the commands write nothing outside the worktree; but the guard's own
/// hold ([`checks::HELD_BY_THE_GUARD`]) waits for the guard to be off, noted so. None for any
/// other Item, or one with no result line or no session.
fn checks_again(
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Option<Result<Vec<Work>, &'static str>> {
    let next = item.next.as_deref()?;
    if !checks::is_checks_block(next) {
        return None;
    }
    if guarded && next == checks::HELD_BY_THE_GUARD {
        return Some(Err(checks::HELD_BY_THE_GUARD));
    }
    let sha = checks::result_sha_of(item)?;
    let worker = item
        .worker
        .as_mut()
        .filter(|worker| worker.session_id.is_some())?;
    worker.state = WorkerState::Blocked;
    item.add_line(now, checks::CHECKS_AGAIN.to_owned());
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    enter_step(item, Some(FlowStep::Checks), now);
    item.next = Some(checks::running(&sha));
    Some(Ok(vec![Work::RunChecks {
        item: id.clone(),
        sha,
        round: 0,
    }]))
}

/// The review again for `item` (`id`) when it blocked it (`review::is_review_block`: it still
/// found blocking findings after the rounds and the escalation, a reviewer did not run and the
/// user said No, or the write guard held its round), its Worker's session kept (P2 Task 7):
/// the line [`review::REVIEW_AGAIN`] (the rounds count from it), the record dropped (the
/// reviewers run afresh), the Worker `blocked` at its turn's end again, the Item's Class back
/// to its Worker's, at [`FlowStep::Review`] with `next` `review::running` at the commit of its
/// newest result line, and one [`Work::RunReview`]. Under the write guard no reviewer runs:
/// [`review::HELD_BY_THE_GUARD`]. None for any other Item, or one with no result line or no
/// session.
fn review_again(
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Option<Result<Vec<Work>, &'static str>> {
    let next = item.next.as_deref()?;
    if !review::is_review_block(next) && next != review::HELD_BY_THE_GUARD {
        return None;
    }
    if guarded {
        return Some(Err(review::HELD_BY_THE_GUARD));
    }
    let sha = checks::result_sha_of(item)?;
    let worker = item
        .worker
        .as_mut()
        .filter(|worker| worker.session_id.is_some())?;
    worker.state = WorkerState::Blocked;
    item.add_line(now, review::REVIEW_AGAIN.to_owned());
    item.review = None;
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    enter_step(item, Some(FlowStep::Review), now);
    item.next = Some(review::running(&sha));
    Some(Ok(vec![Work::RunReview {
        item: id.clone(),
        sha: crate::domain::worker::sha12(&sha).to_owned(),
        round: 0,
        known: None,
    }]))
}

/// The publish again for `item` (`id`) when it blocked (`publish::is_publish_block`: git refused
/// the push, the push did not run, or GitHub did not open the PR), its Worker's session kept
/// (P1 Task 10): the line [`publish::PUBLISH_AGAIN`], the Worker `blocked` at its turn's end
/// again, the Item's Class back to its Worker's (`cherry-pick` for a cherry-pick's, else
/// `todo`), at [`FlowStep::Publish`] with `next` [`publish::PUSHES`], and one [`Work::Push`] of
/// its newest result line's commit (the same commit pushed again is harmless; the open takes
/// the head's open PR). Under the write
/// guard its own hold ([`publish::PUBLISH_HELD`]) waits for the guard to be off, noted so. None
/// for any other Item, or one with no Worker.
fn publish_again(
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Option<Result<Vec<Work>, &'static str>> {
    let next = item.next.as_deref()?;
    if !publish::is_publish_block(next) {
        return None;
    }
    if guarded && publish::held_by_the_guard(next) {
        return Some(Err(publish::PUBLISH_HELD));
    }
    let sha = checks::result_sha_of(item)?;
    item.worker.as_mut()?.state = WorkerState::Blocked;
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else {
        Class::Todo
    };
    // A review the write guard held at that commit runs first (P2 Task 7): once it passes,
    // the publish follows (`rules::review_landed`). No unreviewed commit is pushed.
    if review::held_at(item, &sha) {
        item.add_line(now, review::REVIEW_AGAIN.to_owned());
        return Some(Ok(super::rules::review_held_again(id, item, &sha, now)));
    }
    item.add_line(now, publish::PUBLISH_AGAIN.to_owned());
    Some(Ok(super::rules::publish_begin(id, item, &sha, now)))
}

/// Step `step` of Item `id` (`item`, blocked by it) run again, as `retry` runs it
/// ([`checks_again`], [`review_again`], [`publish_again`]): what If it fails' own Retry sends
/// (D11, P4 Task 4), which keeps the Item's copy of its flow. None for another step or Item.
pub(super) fn step_again(
    step: super::flow_step::BuiltInStep,
    id: &ItemId,
    item: &mut Item,
    guarded: bool,
    now: &Timestamp,
) -> Option<Result<Vec<Work>, &'static str>> {
    use super::flow_step::BuiltInStep as S;
    match step {
        S::Checks => checks_again(id, item, guarded, now),
        S::Review => review_again(id, item, guarded, now),
        S::Publish => publish_again(id, item, guarded, now),
        _ => None,
    }
}

/// Item `id`'s Worker (in `next`, blocked after its one escalation) tried once more, as the
/// user's `retry` tries it ([`retry_worker`]: the next ESCALATE step within the ceiling) but
/// on its copy of the flow: what If it fails' own Retry of step 7 sends (P4 Task 4, Ruling R8).
/// None when nothing is left to try.
pub(super) fn worker_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    next: &mut HudState,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let room = restart_room(state, inbox, id, ctx.write_guard, &ctx.places());
    retry_worker(state, inbox, id, next, room, ctx.wake.now).ok()
}

/// The docs queued for Item `item`'s Worker in `state` (`relay::queued`, and the answers to
/// its `qa` Questions, `relay::queued_qa_answers`), each taken with
/// [`ITEM_SKIPPED`] at `now`: the Item ends (a `skip`, an Item that left the scope), and no
/// Worker is left to deliver them to.
pub(super) fn queue_ended(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    now: &Timestamp,
) -> BTreeMap<InboxId, InboxDoc> {
    queued(state, inbox, item)
        .into_iter()
        .chain(queued_qa_answers(state, inbox, item))
        .flat_map(|(id, doc)| taken(&id, doc, now, Some(ITEM_SKIPPED.to_owned())))
        .collect()
}

/// Whether the Question `question`, gone from the state, was one of an Item the user
/// skipped: its id is `<item id>-<k>` ([`next_question_id`](super::asked::next_question_id))
/// and that Item is `skipped` with [`OWNER_SKIP`].
#[must_use]
pub(crate) fn of_a_skipped_item(state: &HudState, question: &QuestionId) -> bool {
    let Some((item, k)) = question.as_str().rsplit_once('-') else {
        return false;
    };
    if k.is_empty() || !k.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    state.items.iter().any(|(id, it)| {
        id.as_str() == item && it.class == Class::Skipped && it.next.as_deref() == Some(OWNER_SKIP)
    })
}
