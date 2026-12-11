//! The rules over many batches (user-flow P3 Task 3): any number of batches are open at once,
//! beside the loose group. Each doc and each result is decided on the view of its batch or of
//! the loose group (`batch_view`), the view's new state is merged back, and every other open
//! batch and the loose group dispatches again on the merged state: a trust write, a confirmed
//! setup or a machine's raised agents at once can free a start anywhere.
//!
//! - A result is decided by what it is, not by the task that sent it (Ruling R18, [`decider`]):
//!   a source's result (a board read, a probe, a settle, a request's read, a repository's read)
//!   on its task's view (a batch's `b<k>`/`run`, or the loose group's `loose`), and dropped when
//!   that batch is done, closed or gone; an Item's result on the view that holds the Item now,
//!   whichever task sent it (the workspace's executor, `workspace`, or a reader), so it is
//!   never stale by batch (an Item of a batch that ended is decided on the loose group's view
//!   with that Item in it); a machine's fact (a host's agents list, a dev server, a QA tunnel)
//!   on every view in turn; the workspace's (a usage reading, a wake, a trust write, a Setup
//!   read) on the view that sent it while open, else the first that holds an Item of its
//!   repository, else the first (the loose group's when none is open); a wake also reads, on the whole
//!   state, each followed PR whose CI wait ended (issue #152, `rules::ci_wakes`).
//! - A doc is its Question's or its Item's focus; a `request` is the loose group's; a `newBatch`,
//!   an `addWork` and a `batchSettings` doc act on the workspace. A doc no single batch owns
//!   (Ruling R17: a setup card's answer, a trust or reviewer card's, a `repoSettings` or
//!   `repoSetup` doc) is decided on the workspace whole (`rules::take_on_workspace`): a card is
//!   superseded only when asked before the oldest open batch or loose group began, and waits
//!   only while none of them has its Board commit; every focus then dispatches. Any other doc
//!   of no focus (a `settings` doc, an `issueDraft`) is taken in the first focus and
//!   dispatches the others.
//! - A batch's Board commit, and a change of its source, claim their rows first (§10 rule 8,
//!   [`claim_batch`]): a loose Item the source names joins the batch, carried as it is with the
//!   line `joined <name>`; an Item of another open batch stays there and the batch lists it.
//! - `batchSettings` changes a batch's rule for new Items at once (issue #35: a batch has no
//!   agents at once of its own; an older doc's is read and dropped); its
//!   `close` closes the batch as its start card's No does (`stopped`, Ruling I-8, R5: a start in
//!   flight is taken back; its open start and rate cards go, `start_card::drop_open_cards`), and every Item of it that has not ended becomes loose, with the line
//!   `left <name>: closed` (Ruling R16): one not started waits for the user's Yes (R12), a
//!   running one goes on as loose work, its PR followed by the loose group's reader, its work in
//!   flight going on in the executor. An Item that ended stays in the closed batch, unless its
//!   Worker is live (issue #14: none stays in a closed batch). An Item
//!   another open batch lists (its source names it) joins the oldest such batch instead, with
//!   the line `joined <name>` (I5), and each open batch's list is read again. With
//!   `dropQuestions` (issue #14) an Item that did not start stays in the closed batch instead,
//!   and its open Questions go. A closed batch takes only `remove` (`batch_remove`): it, its
//!   Items, their Questions, its cards and its docs leave the store, or the Remove is refused
//!   while one of those Items keeps a worktree. A Reviews batch's close (Review desk Task 3b)
//!   ends each review item not taken over `skipped` "batch closed" in the closed batch, never
//!   loose work, and is refused "a taken-over PR still runs" while a taken-over one runs.
//! - The facts the batches share are read on the whole state (Ruling R11): each view's
//!   `WorkContext` holds the whole state (`workspace`) and counts a Worker port an Item outside
//!   the view holds as busy; a child merged in one focus (or a board change of a child row)
//!   reads the umbrellas of every other focus past its start card; a blocker that ends (a merge,
//!   a `done` row of a board change) reads again each `chained` Item that waits on it, in every
//!   focus (I2: a probe reads again only the issues that changed).
//!
//! The rules always run on the views, also for one open batch (there is no one-batch shortcut):
//! only a state with no focus at all (no open batch, no loose Item) is its own view.
//!
//! A doc that closes its batch on its view (`Taking::Stops`: an old gate's No, a rate card's Not
//! now) frees the batch's Items as a `batchSettings` close does (`leave`, Ruling R16, m4).
//!
//! A batch's end (P3 Task 6, `batch_report::end_pass`): every commit of [`take_with`] and
//! [`apply_with`] runs the end pass on its whole merged state, never on a view and never on a
//! reader's settle alone: a list or an epic whose every Item ended with nothing in flight is
//! `done`, the end cards are asked, and a usage reading is marked on each open batch. A done
//! batch takes only a `batchSettings` close (it becomes closed, its Items stay in it), and a
//! `retry` of an Item it left blocked takes the Item out as loose work.
//!
//! The workspace's `pause` and `resume` are decided on the workspace whole (P3 Task 5), and every
//! commit's work, once the views' results merged, passes the pause's one router last
//! (`pause::held_out`): [`take_with`], [`apply_with`] and [`resuming_all`] end with it.

use std::collections::{BTreeMap, BTreeSet};

use super::super::HudState;
use super::super::answers::answers;
use super::super::archive;
use super::super::batch_remove;
use super::super::batch_report::end_pass;
use super::super::batch_view::focus_of_item;
use super::super::batch_view::{
    Claimed, Focus, claim_batch, foci, focus_of, focus_of_question, joined_line, leaves_on_close,
    left_closed_line, merge, millis_of, nothing_open, view, was_started,
};
use super::super::board::{IssueKey, waits_after};
use super::super::dispatch::{PortFacts, held_ports_among};
use super::super::follow;
use super::super::hold::HoldOutcome;
use super::super::ids::RepoName;
use super::super::ids::{BatchId, InboxId, ItemId, QuestionId, Timestamp};
use super::super::inbox::{CommandType, InboxDoc};
use super::super::issue_draft;
use super::super::item::{Class, has_live_worker};
use super::super::probe::BoardChange;
use super::super::repo_asks::{is_reviewer, is_trust};
use super::super::request::read_of_a_known_item;
use super::super::review_items::is_review_item;
use super::super::setup_card;
use super::super::split;
use super::super::start_card::{
    CardFacts, GateStep, drop_open_cards, is_loose_card, is_rate_card, start_again, usage_note,
};
use super::super::workspace::{BatchState, Source};
use super::pause::held_out;
use super::{
    Begin, BoardCommit, BoardRead, NotResumed, Patch, Taking, Wake, Work, WorkContext, WorkOutcome,
    WorkResult, WorkspaceFacts, apply_in_view, dispatched, reads_for_new_words, resume, resuming,
    routed, settings_taken, stopped, take_doc, take_in_view, take_on_workspace, taken,
    umbrella_reads, umbrellas_changed, with_patch_docs,
};

/// Whether each task's Board commit landed, by the task's id (a batch's, or `loose`): the
/// actor's per task; a test passes one answer for every task.
pub(crate) type Boards<'a> = &'a dyn Fn(&BatchId) -> BoardCommit;

/// The note of a `batchSettings` doc for a batch that is not open.
pub(crate) const NO_OPEN_BATCH: &str = "no open batch has this id";

/// The note of a `batchSettings` doc for a done batch that asks more than its close: a done
/// batch takes only `close` (P3 Task 6).
pub(crate) const BATCH_IS_DONE: &str = "the batch is done: it takes only close";

/// Where a doc is decided.
enum Target {
    /// On the workspace whole: a `newBatch`, an `addWork` or a `batchSettings` doc.
    Whole,
    /// On one focus's view.
    Focus(Focus),
    /// On the first focus's view, every other then dispatching.
    Shared,
    /// On the workspace whole, a doc no single batch owns (Ruling R17): a setup card's answer,
    /// a trust or reviewer card's, a `repoSetup` or a `repoSettings` doc; every focus then
    /// dispatches.
    Workspace,
}

/// Where `doc` is decided in `state`.
fn target(state: &HudState, doc: &InboxDoc) -> Target {
    match doc {
        InboxDoc::NewBatch { .. } | InboxDoc::AddWork { .. } | InboxDoc::BatchSettings { .. } => {
            Target::Whole
        }
        // A taken-over review item's draft card is its batch's (Task 18c): the item is there.
        InboxDoc::IssueDraft { .. }
            if let Some(card) = issue_draft::answers_a_take_over(state, doc) =>
        {
            focus_of_question(state, &card).map_or(Target::Shared, Target::Focus)
        }
        // A request and its issue draft are the loose group's (D12): the Item is loose.
        InboxDoc::Request { .. } | InboxDoc::IssueDraft { .. } => Target::Focus(Focus::Loose),
        // The workspace's pause is no batch's (P3 Task 5).
        InboxDoc::Command {
            command: CommandType::Pause | CommandType::Resume | CommandType::SetupPassed,
            ..
        } => Target::Whole,
        InboxDoc::Answer { question, .. } if workspace_card(state, doc, question) => {
            Target::Workspace
        }
        InboxDoc::Answer { question, .. }
        | InboxDoc::Dismiss { question, .. }
        | InboxDoc::Approval { question, .. }
        | InboxDoc::PlanAnswer { question, .. }
        | InboxDoc::ReviewAnswer { question, .. } => {
            focus_of_question(state, question).map_or(Target::Shared, Target::Focus)
        }
        InboxDoc::Command { .. } | InboxDoc::Message { .. } => doc
            .item()
            .and_then(|item| focus_of(state, item))
            .map_or(Target::Shared, Target::Focus),
        InboxDoc::RepoSettings { .. }
        | InboxDoc::RepoSetup { .. }
        | InboxDoc::Flows { .. }
        | InboxDoc::MyDefaults { .. } => Target::Workspace,
        InboxDoc::Settings { .. } => Target::Shared,
    }
}

/// Whether the answer `doc` answers `question`, a card no single batch owns (Ruling R17): the
/// setup card, a flow file card (P4 Task 11), a trust `confirm` or an old reviewer `choice`.
fn workspace_card(state: &HudState, doc: &InboxDoc, question: &QuestionId) -> bool {
    state.questions.get(question).is_some_and(|asked| {
        answers(doc, question, asked)
            && (setup_card::is_setup_card(asked)
                || super::file_card::is_file_card(asked)
                || is_trust(asked)
                || is_reviewer(asked))
    })
}

/// What the workspace knows for a doc no single batch owns ([`Target::Workspace`]): when the
/// oldest open batch or the loose group began, and whether any has its Board commit.
fn workspace_facts(state: &HudState, boards: Boards<'_>) -> WorkspaceFacts {
    let foci = foci(state);
    let began = foci
        .iter()
        .map(|focus| match focus {
            Focus::Batch(batch) => state
                .workspace
                .batches
                .get(batch)
                .map_or(0, |batch| batch.began_at),
            Focus::Loose => state.workspace.loose_began_at.unwrap_or_default(),
        })
        .min();
    let landed = foci
        .iter()
        .any(|focus| !boards(&focus.task()).holds(&view(state, focus)));
    WorkspaceFacts {
        began,
        board: if landed {
            BoardCommit::Landed
        } else {
            BoardCommit::Awaited
        },
    }
}

/// [`take_with`] with one Board commit answer for every task: the rules' own tests.
#[cfg(test)]
#[must_use]
pub(crate) fn take(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    take_with(state, inbox, id, doc, ctx, &|_| board)
}

/// What taking the inbox doc `id` does (see the module head and `take_in_view`), each task's
/// Board commit read from `boards`.
#[must_use]
pub(crate) fn take_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Option<Taking> {
    // Every commit's work passes the pause's router last (P3 Task 5, `pause::held_out`), after
    // the end pass (P3 Task 6).
    // A step that failed in the doc's commit takes its If it fails (P4 Task 4: an On Hold
    // proposal's No that blocks the Worker, step 7), but the reviewer card's No, which is the
    // user's own Stop of that step.
    let user_stops = matches!(doc, InboxDoc::Answer { question, .. }
    if state.questions.get(question).is_some_and(|asked| {
        super::super::review::is_review_card(question, asked)
    }));
    let stamp = |patch: Patch| {
        let patch = if user_stops {
            patch
        } else {
            super::if_fails::applied(state, inbox, patch, ctx)
        };
        held_out(
            state,
            inbox,
            ctx.wake.now,
            ended(state, inbox, stamped(patch, ctx.wake.now), ctx.wake.now),
        )
    };
    Some(match taken_by_target(state, inbox, id, doc, ctx, boards)? {
        Taking::Taken(patch) => Taking::Taken(stamp(patch)),
        Taking::Stops(patch) => Taking::Stops(stamp(patch)),
        Taking::Begins { patch, begin } => Taking::Begins {
            patch: stamp(patch),
            begin,
        },
    })
}

/// `patch` with `workspace.looseBeganAt` set at `now` when it makes the first loose Item.
fn stamped(mut patch: Patch, now: &Timestamp) -> Patch {
    let loose_now = |state: &HudState| {
        state.workspace.loose_began_at.is_none()
            && state.items.values().any(|item| item.batch.is_none())
    };
    if let Some(next) = patch.state.as_mut().filter(|next| loose_now(next)) {
        next.workspace.loose_began_at = Some(millis_of(now));
    }
    patch
}

/// `state` with the Item a `retry` doc names out of its done batch, when the batch left it
/// blocked (P3 Task 6: the report's Retry): it becomes loose work (no batch, its "Leave it
/// blocked" cleared) with the line `left <name>: retried`, and the `retry` is taken on the loose
/// group's view. None for any other doc or Item.
fn freed_from_a_done_batch(state: &HudState, doc: &InboxDoc, now: &Timestamp) -> Option<HudState> {
    let InboxDoc::Command {
        command: CommandType::Retry,
        item: Some(id),
        ..
    } = doc
    else {
        return None;
    };
    let item = state.items.get(id)?;
    let batch = state
        .workspace
        .batches
        .get(item.batch.as_ref()?)
        .filter(|batch| batch.state == BatchState::Done)?;
    if matches!(item.class, Class::Done | Class::Skipped) {
        return None;
    }
    let mut next = state.clone();
    let freed = next.items.get_mut(id)?;
    freed.batch = None;
    freed.left_blocked = false;
    freed.add_line(now, retried_line(&batch.name));
    if next.workspace.loose_began_at.is_none() {
        next.workspace.loose_began_at = Some(millis_of(now));
    }
    Some(next)
}

/// The history line of an Item the report's Retry took out of its done batch `name`.
#[must_use]
pub(crate) fn retried_line(name: &str) -> String {
    format!("left {name}: retried")
}

/// `patch` with the end pass (P3 Task 6, `batch_report::end_pass`) on the whole state it leaves:
/// a batch that ends by itself and ended is `done`, the end cards are asked, a usage reading is
/// marked on each open batch. Run on the merged state of every commit, never on a view, and
/// never on a reader's settle alone.
fn ended(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mut patch: Patch,
    now: &Timestamp,
) -> Patch {
    let docs = with_patch_docs(inbox, &patch).into_owned();
    let mut next = patch.state.clone().unwrap_or_else(|| state.clone());
    let asked = end_pass(state, &mut next, &docs, now);
    patch.asked.extend(asked);
    if next != *patch.state.as_ref().unwrap_or(state) {
        patch.state = Some(next);
    }
    patch
}

/// [`take_with`] before the loose group's start is stamped.
fn taken_by_target(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Option<Taking> {
    // The report's Retry (P3 Task 6): an Item a done batch left blocked goes on as loose work.
    if let Some(freed) = freed_from_a_done_batch(state, doc, ctx.wake.now) {
        let taking = take_on(&freed, inbox, id, doc, ctx, &Focus::Loose, boards)?;
        let on_freed = |mut patch: Patch| {
            patch.state.get_or_insert(freed.clone());
            patch
        };
        return Some(match taking {
            Taking::Taken(patch) => Taking::Taken(on_freed(patch)),
            Taking::Stops(patch) => Taking::Stops(on_freed(patch)),
            Taking::Begins { patch, begin } => Taking::Begins {
                patch: on_freed(patch),
                begin,
            },
        });
    }
    let target = target(state, doc);
    if matches!(target, Target::Whole | Target::Shared | Target::Workspace) && nothing_open(state) {
        return take_in_view(state, inbox, id, doc, ctx, BoardCommit::Awaited);
    }
    match target {
        Target::Whole => match take_doc(state, inbox, id, doc, ctx, BoardCommit::Landed)? {
            Taking::Taken(patch) => Some(Taking::Taken(dispatch_others(
                patch, state, inbox, None, ctx, boards,
            ))),
            other => Some(other),
        },
        Target::Focus(focus) => take_on(state, inbox, id, doc, ctx, &focus, boards),
        Target::Shared => {
            let first = foci(state).into_iter().next()?;
            take_on(state, inbox, id, doc, ctx, &first, boards)
        }
        Target::Workspace => {
            let facts = workspace_facts(state, boards);
            Some(
                match take_on_workspace(state, inbox, id, doc, ctx, facts)? {
                    Taking::Taken(mut patch) => {
                        // A `repoSettings` doc reads again the PRs every batch follows in its
                        // repository, each batch on its own view; new Board words (a
                        // `repoSetup` doc, a setup card's Yes) read again each Item whose card
                        // may catch up (issue #44), once its batch has its Board commit.
                        let next = patch.state.clone().unwrap_or_else(|| state.clone());
                        let docs = with_patch_docs(inbox, &patch).into_owned();
                        for focus in foci(&next) {
                            let seen = view(&next, &focus);
                            let board = boards(&focus.task());
                            patch.work.extend(settings_taken(&seen, doc, board));
                            if !board.holds(&seen) {
                                patch.work.extend(reads_for_new_words(
                                    (state, inbox),
                                    (&next, &docs),
                                    &seen,
                                ));
                            }
                        }
                        Taking::Taken(dispatch_foci(patch, state, inbox, None, true, ctx, boards))
                    }
                    other => other,
                },
            )
        }
    }
}

/// What taking `doc` does on `focus`'s view of `state`, merged back, every other focus then
/// dispatching.
fn take_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    focus: &Focus,
    boards: Boards<'_>,
) -> Option<Taking> {
    let before = view(state, focus);
    let ports = ports_seen_from(state, &before, ctx.ports);
    let taking = take_in_view(
        &before,
        inbox,
        id,
        doc,
        &seen_from(ctx, &ports, state),
        boards(&focus.task()),
    )?;
    let merged = |patch: Patch| {
        let patch = merged(state, focus, &before, patch);
        dispatch_others(patch, state, inbox, Some(focus), ctx, boards)
    };
    Some(match taking {
        Taking::Taken(patch) => Taking::Taken(merged(patch)),
        Taking::Stops(patch) => {
            let rate_card = matches!(doc, InboxDoc::Answer { question, .. }
                if state.questions.get(question).is_some_and(|asked| is_rate_card(question, asked)));
            Taking::Stops(left_by_a_stop(
                state,
                merged(patch),
                ctx.wake.now,
                if rate_card {
                    Stays::Unrated
                } else {
                    Stays::Nothing
                },
            ))
        }
        Taking::Begins { patch, begin } => Taking::Begins {
            patch: merged(patch),
            begin,
        },
    })
}

/// The dev-server facts `ports` as the view `before` of `state` sees them (R11): a Worker port
/// an Item outside the view holds (another batch's, the loose group's) is busy as one that
/// listens, so two batches never pick one port.
fn ports_seen_from(state: &HudState, before: &HudState, ports: &PortFacts) -> PortFacts {
    let mut seen = ports.clone();
    seen.listening.extend(held_ports_among(
        state
            .items
            .iter()
            .filter(|(id, _)| !before.items.contains_key(*id))
            .map(|(_, item)| item),
    ));
    seen
}

/// `ctx` for one view of `whole`: its dev-server facts `ports` ([`ports_seen_from`]) and the
/// whole state (R11).
fn seen_from<'a>(
    ctx: &WorkContext<'a>,
    ports: &'a PortFacts,
    whole: &'a HudState,
) -> WorkContext<'a> {
    WorkContext {
        wake: Wake { now: ctx.wake.now },
        clones: ctx.clones,
        write_guard: ctx.write_guard,
        ports,
        windows: ctx.windows,
        workspace: Some(whole),
        machines: ctx.machines,
        failed_clones: ctx.failed_clones,
        idle_sessions: ctx.idle_sessions,
    }
}

/// `patch`, decided on `focus`'s view `before` of `state`, with its state merged back.
fn merged(state: &HudState, focus: &Focus, before: &HudState, mut patch: Patch) -> Patch {
    if let Some(after) = patch.state.take() {
        patch.state = Some(merge(state, focus, before, &after));
    }
    patch
}

/// `patch` with what every focus but `skip` dispatches on the state it leaves (`dispatched`,
/// then `routed`), each on its own view; a focus whose Board commit is awaited dispatches at
/// that commit.
fn dispatch_others(
    patch: Patch,
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    skip: Option<&Focus>,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Patch {
    dispatch_foci(patch, state, inbox, skip, false, ctx, boards)
}

/// [`dispatch_others`]; with `fresh`, each focus judges `patch`'s docs as taken by this commit
/// (a doc decided on the workspace, [`Target::Workspace`], frees what it held in every focus,
/// as `take_in_view`'s dispatch judges its own doc).
fn dispatch_foci(
    mut patch: Patch,
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    skip: Option<&Focus>,
    fresh: bool,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Patch {
    let mut docs = if fresh {
        inbox.clone()
    } else {
        with_patch_docs(inbox, &patch).into_owned()
    };
    let carried = if fresh {
        patch.inbox.clone()
    } else {
        BTreeMap::new()
    };
    let mut next = patch.state.clone().unwrap_or_else(|| state.clone());
    for focus in foci(&next) {
        if Some(&focus) == skip {
            continue;
        }
        let before = view(&next, &focus);
        if boards(&focus.task()).holds(&before) {
            continue;
        }
        let ports = ports_seen_from(&next, &before, ctx.ports);
        let own = dispatched(
            &before,
            &docs,
            Patch {
                inbox: carried.clone(),
                ..Patch::default()
            },
            &seen_from(ctx, &ports, &next),
        );
        let own = routed(&before, &docs, own, ctx);
        let Patch {
            state: after,
            inbox: taken_docs,
            asked,
            work,
            events,
            dropped,
            archive,
        } = own;
        if let Some(after) = after {
            next = merge(&next, &focus, &before, &after);
        }
        docs.extend(
            taken_docs
                .iter()
                .filter(|(id, _)| !carried.contains_key(*id))
                .map(|(id, doc)| (id.clone(), doc.clone())),
        );
        patch.inbox.extend(taken_docs);
        patch.asked.extend(asked);
        patch.work.extend(work);
        patch.events.extend(events);
        patch.dropped.extend(dropped);
        patch.archive.extend(archive);
    }
    if next != *patch.state.as_ref().unwrap_or(state) {
        patch.state = Some(next);
    }
    patch
}

/// [`apply_with`] with every task's Board commit landed: the rules' own tests.
#[cfg(test)]
#[must_use]
pub(crate) fn apply(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    apply_with(state, inbox, result, ctx, &|_| BoardCommit::Landed)
}

/// Who decides a result (Ruling R18): what it is, not the task that sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decider<'a> {
    /// A source's result: its task's view, dropped when that batch is not open.
    Source,
    /// An Item's: the view that holds the Item now.
    Item(&'a ItemId),
    /// A machine's fact the rules read on each view's Items: every view in turn.
    Each,
    /// The workspace's, of a repository or of none: the sender's view while open, else the
    /// first view holding an Item of that repository, else the first view.
    Workspace(Option<&'a RepoName>),
    /// A request's issue draft (D12): the loose group's view, whoever sent it.
    Loose,
}

/// Who decides `outcome` (see [`Decider`] and the module head).
fn decider(outcome: &WorkOutcome) -> Decider<'_> {
    match outcome {
        WorkOutcome::Board(_)
        | WorkOutcome::BoardUnread { .. }
        | WorkOutcome::Settled
        | WorkOutcome::Probed { .. }
        | WorkOutcome::Changed(_)
        | WorkOutcome::RequestRead { .. }
        | WorkOutcome::RepoRead(_) => Decider::Source,
        WorkOutcome::Reconciled { .. }
        | WorkOutcome::DevServer { .. }
        | WorkOutcome::TunnelFailed { .. } => Decider::Each,
        WorkOutcome::Trusted { repo, .. }
        | WorkOutcome::SetupRead { repo, .. }
        | WorkOutcome::FlowFileRead { repo, .. } => Decider::Workspace(Some(repo)),
        WorkOutcome::Agent { .. } | WorkOutcome::WindowsRead { .. } | WorkOutcome::WindowWake => {
            Decider::Workspace(None)
        }
        WorkOutcome::Drafted { .. }
        | WorkOutcome::DraftWaits { .. }
        | WorkOutcome::IssueCreated { .. } => Decider::Loose,
        WorkOutcome::Rated { item, .. }
        | WorkOutcome::ChangesRead { item, .. }
        | WorkOutcome::QuickRead { item, .. }
        | WorkOutcome::DeepReviewed { item, .. }
        | WorkOutcome::DeepQaRan { item, .. }
        | WorkOutcome::Worker { item, .. }
        | WorkOutcome::Reviewed { item, .. }
        | WorkOutcome::ChecksRan { item, .. }
        | WorkOutcome::QaServed { item, .. }
        | WorkOutcome::OwnCommandRan { item, .. }
        | WorkOutcome::FreshAgentAnswered { item, .. }
        | WorkOutcome::OwnReviewed { item, .. }
        | WorkOutcome::Pushed { item, .. }
        | WorkOutcome::TakeOverIssueCreated { item, .. }
        | WorkOutcome::PrOpened { item, .. }
        | WorkOutcome::PrEdited { item, .. }
        | WorkOutcome::CiStarted { item, .. }
        | WorkOutcome::ReviewSent { item, .. }
        | WorkOutcome::ShotsPushed { item, .. }
        | WorkOutcome::BranchRead { item, .. }
        | WorkOutcome::BranchDeleted { item, .. }
        | WorkOutcome::Qa { item, .. }
        | WorkOutcome::QaRan { item, .. }
        | WorkOutcome::QaReadyChecked { item, .. }
        | WorkOutcome::PlanReviewed { item, .. }
        | WorkOutcome::CleanedUp { item, .. }
        | WorkOutcome::LogPurged { item, .. }
        | WorkOutcome::ReportRead { item, .. }
        | WorkOutcome::Commented { item, .. }
        | WorkOutcome::IssueMade { item, .. }
        | WorkOutcome::IssuesFound { item, .. }
        | WorkOutcome::Blockers { item, .. }
        | WorkOutcome::Held { item, .. }
        | WorkOutcome::WindowLowered { item, .. }
        | WorkOutcome::HoldChecked { item, .. }
        | WorkOutcome::PrRead { item, .. }
        | WorkOutcome::BaseFetched { item, .. }
        | WorkOutcome::Replied { item, .. }
        | WorkOutcome::Resolved { item, .. }
        | WorkOutcome::ReviewsRequested { item, .. }
        | WorkOutcome::DesignChecked { item, .. }
        | WorkOutcome::MergeTried { item, .. }
        | WorkOutcome::Claimed { item, .. }
        | WorkOutcome::Moved { item, .. }
        | WorkOutcome::CardCaughtUp { item, .. }
        | WorkOutcome::IssueClosed { item, .. }
        | WorkOutcome::HoldMoved { item, .. }
        | WorkOutcome::UmbrellaRead { item, .. }
        | WorkOutcome::YourPartRead { item, .. }
        | WorkOutcome::Split {
            order: split::SplitOrder { item, .. },
            ..
        } => Decider::Item(item),
    }
}

/// The view a workspace's result of the task `sender` is decided on: the sender's while it is a
/// focus, else the first focus holding an Item of `repo`, else the first focus; the loose
/// group's when none is open (its view is always open).
fn workspace_focus(state: &HudState, sender: &BatchId, repo: Option<&RepoName>) -> Focus {
    let foci = foci(state);
    let sender = Focus::of_task(sender);
    if foci.contains(&sender) {
        return sender;
    }
    let holding = repo.and_then(|repo| {
        foci.iter()
            .find(|focus| {
                state.items.values().any(|item| {
                    item.repo == repo.as_str()
                        && focus_of_item(state, item).as_ref() == Some(*focus)
                })
            })
            .cloned()
    });
    holding
        .or_else(|| foci.first().cloned())
        .unwrap_or(Focus::Loose)
}

/// What `result` commits (see the module head, [`decider`] and `apply_in_view`): `None` for a
/// source's result of a batch that is not open, and for one that commits nothing.
#[must_use]
pub(crate) fn apply_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Option<Patch> {
    let outcome = &result.outcome;
    let patch = match decider(outcome) {
        Decider::Source => {
            let focus = Focus::of_task(&result.batch);
            if let Focus::Batch(batch) = &focus {
                state
                    .workspace
                    .batches
                    .get(batch)
                    .filter(|batch| batch.is_live())?;
            }
            // A request's issue that is an Item of any batch already is known on the whole
            // state: the loose group's view holds only its own Items.
            if let WorkOutcome::RequestRead {
                request, outcome, ..
            } = outcome
                && let Some(known) =
                    read_of_a_known_item(state, inbox, request, outcome, ctx.wake.now)
            {
                let known = held_out(state, inbox, ctx.wake.now, known);
                return (known != Patch::default()).then_some(known);
            }
            apply_on(state, inbox, outcome, &focus, None, ctx, boards)?
        }
        Decider::Item(id) => {
            let (focus, ended) = match state.items.get(id) {
                Some(item) => match focus_of_item(state, item) {
                    Some(focus) => (focus, None),
                    // A Worker of it ran: its work in flight (a clean up, a purge) lands; so
                    // does a merge's follow-up (a card move, an issue close, a branch delete,
                    // final review I1), whose line a `retry` reads; and a clean up on an ended
                    // Item with no Worker left (bounded resources, Task 3).
                    None if item.worker.is_some()
                        || follows_a_merge(outcome)
                        // A deep review's outcome on an ended item sends its worktree's clean
                        // up, which the end left to it.
                        || matches!(
                            outcome,
                            WorkOutcome::CleanedUp { .. } | WorkOutcome::DeepReviewed { .. }
                        ) =>
                    {
                        (Focus::Loose, Some(id))
                    }
                    // Never started, kept by a batch that ended: nothing acts on it.
                    None => return None,
                },
                None => (workspace_focus(state, &result.batch, None), None),
            };
            apply_on(state, inbox, outcome, &focus, ended, ctx, boards)?
        }
        Decider::Each => on_each(state, inbox, outcome, ctx, boards)?,
        Decider::Workspace(repo) => {
            let focus = workspace_focus(state, &result.batch, repo);
            match apply_on(state, inbox, outcome, &focus, None, ctx, boards) {
                Some(patch) => patch,
                // Issue #152: a wake reads the PRs whose CI wait ended, in any focus.
                None if matches!(outcome, WorkOutcome::WindowWake) => Patch::default(),
                None => return None,
            }
        }
        Decider::Loose => apply_on(state, inbox, outcome, &Focus::Loose, None, ctx, boards)?,
    };
    let mut patch = patch;
    if matches!(outcome, WorkOutcome::WindowWake) {
        let base = patch.state.as_ref().unwrap_or(state);
        patch
            .work
            .extend(super::ci_wakes(base, inbox, ctx.wake.now));
        patch
            .work
            .extend(super::review_items::lost_wakes(base, ctx.wake.now));
    }
    // A step that failed takes its If it fails (P4 Task 4, D11) before the end pass reads it.
    let patch = super::if_fails::applied(state, inbox, patch, ctx);
    let mut patch = ended(state, inbox, stamped(patch, ctx.wake.now), ctx.wake.now);
    patch.work.extend(paused_moves(outcome));
    let mut patch = held_out(state, inbox, ctx.wake.now, patch);
    // The ended work that moves to the archive (bounded resources, Task 5): judged on the whole
    // state, as no batch's view holds a done batch or another group's Items. The store writes
    // its archive line first and takes it out of the state in the same commit.
    if matches!(outcome, WorkOutcome::Board(_)) {
        let after = patch.state.as_ref().unwrap_or(state);
        let docs = super::with_patch_docs(inbox, &patch).into_owned();
        patch
            .archive
            .extend(archive::due(after, &docs, ctx.wake.now));
    }
    (patch != Patch::default()).then_some(patch)
}

/// Whether `outcome` is a merge's follow-up of an Item (`pr_merge`): its card moved to done, its
/// issue closed, its head branch deleted.
fn follows_a_merge(outcome: &WorkOutcome) -> bool {
    matches!(
        outcome,
        WorkOutcome::Moved { .. }
            | WorkOutcome::IssueClosed { .. }
            | WorkOutcome::BranchDeleted { .. }
    )
}

/// The card moves a reader reported while the workspace was paused ([`HoldOutcome::Paused`],
/// P3 Task 5), as [`Work::HoldCard`]s: the pause holds them until Resume.
fn paused_moves(outcome: &WorkOutcome) -> Vec<Work> {
    let (rows, holds) = match outcome {
        WorkOutcome::Board(read) => (&read.rows, &read.holds),
        WorkOutcome::Changed(change) => (&change.rows, &change.holds),
        _ => return Vec::new(),
    };
    holds
        .iter()
        .filter(|hold| hold.outcome == HoldOutcome::Paused)
        .filter_map(|hold| {
            let key = rows.iter().find(|row| row.id == hold.item)?.key.clone()?;
            Some(Work::HoldCard {
                item: hold.item.clone(),
                key,
                why: hold.why.clone(),
            })
        })
        .collect()
}

/// What `outcome` commits on every focus of `state` in turn (the loose group's when none is
/// open), each on the state the one before left, in one patch.
fn on_each(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: &WorkOutcome,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Option<Patch> {
    let mut each = foci(state);
    if each.is_empty() {
        each.push(Focus::Loose);
    }
    let mut whole = Patch::default();
    let mut next = state.clone();
    let mut any = false;
    for focus in each {
        let docs = with_patch_docs(inbox, &whole).into_owned();
        let Some(patch) = apply_on(&next, &docs, outcome, &focus, None, ctx, boards) else {
            continue;
        };
        any = true;
        let Patch {
            state: after,
            inbox: taken_docs,
            asked,
            work,
            events,
            dropped,
            archive,
        } = patch;
        if let Some(after) = after {
            next = after;
        }
        whole.inbox.extend(taken_docs);
        whole.asked.extend(asked);
        whole.work.extend(work);
        whole.events.extend(events);
        whole.dropped.extend(dropped);
        whole.archive.extend(archive);
    }
    if next != *state {
        whole.state = Some(next);
    }
    any.then_some(whole)
}

/// What `outcome` commits on `focus`'s view of `state` (with the Item `ended` in it: an Item of
/// a batch that ended, decided on the loose group's view), merged back, every other focus then
/// dispatching.
fn apply_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: &WorkOutcome,
    focus: &Focus,
    ended: Option<&ItemId>,
    ctx: &WorkContext<'_>,
    boards: Boards<'_>,
) -> Option<Patch> {
    let mut before = view(state, focus);
    if let Some(id) = ended
        && let Some(item) = state.items.get(id)
    {
        before.items.insert(id.clone(), item.clone());
        for (qid, question) in &state.questions {
            if question.item() == Some(id) {
                before.questions.insert(qid.clone(), question.clone());
            }
        }
    }
    let (claimed, joiners) = match focus {
        Focus::Batch(batch) => claim(state, &mut before, batch, outcome),
        Focus::Loose => (None, Vec::new()),
    };
    let result = claimed.unwrap_or_else(|| WorkResult {
        batch: focus.task(),
        outcome: outcome.clone(),
    });
    let ports = ports_seen_from(state, &before, ctx.ports);
    let patch = apply_in_view(&before, inbox, &result, &seen_from(ctx, &ports, state));
    let patch = match patch {
        Some(patch) => patch,
        // A claim alone (a joined Item, a listed one) is still the batch's to keep.
        None if !joiners.is_empty() => Patch::default(),
        None => return None,
    };
    let mut patch = merged(state, focus, &before, patch);
    if let Focus::Batch(batch) = focus {
        joined(&mut patch, state, batch, &joiners, ctx.wake.now);
    }
    umbrellas_elsewhere(&mut patch, state, inbox, focus, outcome, ctx);
    chained_elsewhere(&mut patch, state, outcome, ctx.wake.now);
    Some(dispatch_others(
        patch,
        state,
        inbox,
        Some(focus),
        ctx,
        boards,
    ))
}

/// §10 rule 8 on a batch's board read or source change (`outcome`): the rows of Items another
/// open batch holds are taken out, and listed on the view's batch (`elsewhere`); each loose Item
/// (or one of a batch that ended) a row names is put in the view `before`, its Questions with
/// it, so the read carries it into the batch. The outcome with the rows that stay (none for any
/// other outcome), and the Items that join.
fn claim(
    state: &HudState,
    before: &mut HudState,
    batch: &BatchId,
    outcome: &WorkOutcome,
) -> (Option<WorkResult>, Vec<ItemId>) {
    let rows = match outcome {
        WorkOutcome::Board(read) => &read.rows,
        WorkOutcome::Changed(change) => &change.rows,
        _ => return (None, Vec::new()),
    };
    let mut elsewhere = BTreeMap::new();
    let mut joiners = Vec::new();
    for row in rows {
        match claim_batch(state, &row.id, batch) {
            Claimed::InBatch(name) => {
                elsewhere.insert(row.id.clone(), name);
            }
            Claimed::Joins => {
                if let Some(item) = state
                    .items
                    .get(&row.id)
                    .filter(|item| item.batch.as_ref() != Some(batch))
                {
                    let mut item = item.clone();
                    item.batch = Some(batch.clone());
                    // Its new batch's start card decides it now, not its loose card (R33), and
                    // its board reads it (R36).
                    item.held_for_yes = false;
                    item.kept_from_batch = false;
                    before.items.insert(row.id.clone(), item);
                    for (qid, question) in &state.questions {
                        if question.item() == Some(&row.id) {
                            before.questions.insert(qid.clone(), question.clone());
                        }
                    }
                    joiners.push(row.id.clone());
                }
            }
        }
    }
    if let Some(live) = before.workspace.batches.get_mut(batch) {
        if matches!(outcome, WorkOutcome::Board(_)) {
            live.elsewhere.clone_from(&elsewhere);
        } else {
            live.elsewhere.extend(elsewhere.clone());
            for id in &joiners {
                live.elsewhere.remove(id);
            }
        }
    }
    if elsewhere.is_empty() {
        return (None, joiners);
    }
    let keep = |id: &ItemId| !elsewhere.contains_key(id);
    let outcome = match outcome {
        WorkOutcome::Board(read) => {
            let mut read: BoardRead = read.clone();
            read.rows.retain(|row| keep(&row.id));
            read.hashes.retain(|id, _| keep(id));
            read.adopted.retain(|id, _| keep(id));
            read.gone.retain(|id, _| keep(id));
            WorkOutcome::Board(read)
        }
        WorkOutcome::Changed(change) => {
            let mut change: BoardChange = change.clone();
            change.rows.retain(|row| keep(&row.id));
            change.hashes.retain(|id, _| keep(id));
            change.gone.retain(|id, _| keep(id));
            change.changed.retain(|id| keep(id));
            WorkOutcome::Changed(change)
        }
        _ => return (None, joiners),
    };
    (
        Some(WorkResult {
            batch: batch.clone(),
            outcome,
        }),
        joiners,
    )
}

/// R11: the umbrella reads another focus owes an `outcome` of `focus`, added to `patch`. A
/// child merged here (a new [`follow::MERGED`] line) reads each umbrella of every other focus
/// past its start card, as a merge reads its own batch's; a board change here reads each
/// umbrella of another focus whose child row it changed.
fn umbrellas_elsewhere(
    patch: &mut Patch,
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    focus: &Focus,
    outcome: &WorkOutcome,
    ctx: &WorkContext<'_>,
) {
    let next = patch.state.as_ref().unwrap_or(state);
    let now = Some(millis_of(ctx.wake.now));
    let merged_here = next.items.iter().any(|(id, item)| {
        item.has_line_since(follow::MERGED, now)
            && !state
                .items
                .get(id)
                .is_some_and(|was| was.has_line_since(follow::MERGED, now))
    });
    let change = match outcome {
        WorkOutcome::Changed(change) => Some(change),
        _ => None,
    };
    if !merged_here && change.is_none() {
        return;
    }
    let mut work = Vec::new();
    for other in foci(next).into_iter().filter(|other| other != focus) {
        let seen = view(next, &other);
        // An umbrella needs no start card (Ruling R37): its batch's Start is not waited for.
        if merged_here {
            work.extend(umbrella_reads(&seen, inbox, ctx.write_guard, |_, _| true));
        } else if let Some(change) = change {
            work.extend(umbrella_reads(
                &seen,
                inbox,
                ctx.write_guard,
                umbrellas_changed(&seen, inbox, change),
            ));
        }
    }
    patch.work.extend(work);
}

/// R11 (I2): the reads again an `outcome` owes the `chained` Items, added to `patch`. A blocker
/// that ends (an Item merged here, a new [`follow::MERGED`] line; or a row of a board change
/// that is `done`, its issue read again) reads again ([`Work::ClassifyAgain`]) each `chained`
/// Item of every focus, this one too, whose `next` names it ([`waits_after`]): a probe reads
/// again only the issues that changed, so the chained Item's own row would keep its blocker
/// open for ever. Its reader's change then classifies it afresh.
fn chained_elsewhere(patch: &mut Patch, state: &HudState, outcome: &WorkOutcome, now: &Timestamp) {
    let next = patch.state.as_ref().unwrap_or(state);
    let since = Some(millis_of(now));
    let mut ended: Vec<IssueKey> = next
        .items
        .iter()
        .filter(|(id, item)| {
            item.has_line_since(follow::MERGED, since)
                && !state
                    .items
                    .get(*id)
                    .is_some_and(|was| was.has_line_since(follow::MERGED, since))
        })
        .filter_map(|(_, item)| item.issue_key())
        .collect();
    if let WorkOutcome::Changed(change) = outcome {
        ended.extend(
            change
                .rows
                .iter()
                .filter(|row| row.class == Class::Done && change.changed.contains(&row.id))
                .filter_map(|row| row.key.clone()),
        );
    }
    if ended.is_empty() {
        return;
    }
    let reads = next
        .items
        .iter()
        .filter(|(_, item)| item.class == Class::Chained && focus_of_item(next, item).is_some())
        .filter(|(_, item)| {
            item.next
                .as_deref()
                .is_some_and(|waits| ended.iter().any(|key| waits_after(waits, key)))
        })
        .filter_map(|(id, item)| {
            Some(Work::ClassifyAgain {
                item: id.clone(),
                key: item.issue_key()?,
            })
        });
    patch.work.extend(reads);
}

/// The line `joined <name>` on each Item of `joiners` that is in `batch` now; its loose start
/// card, if any, goes (R33: the batch's card decides it).
fn joined(
    patch: &mut Patch,
    state: &HudState,
    batch: &BatchId,
    joiners: &[ItemId],
    now: &Timestamp,
) {
    if joiners.is_empty() {
        return;
    }
    let mut next = patch.state.clone().unwrap_or_else(|| state.clone());
    let Some(name) = next
        .workspace
        .batches
        .get(batch)
        .map(|batch| batch.name.clone())
    else {
        return;
    };
    for id in joiners {
        if let Some(item) = next
            .items
            .get_mut(id)
            .filter(|item| item.batch.as_ref() == Some(batch))
        {
            item.add_line(now, joined_line(&name));
            // Its new batch's start card decides it: its loose card goes (R33).
            next.questions.retain(|qid, question| {
                !(is_loose_card(qid, question) && question.item() == Some(id))
            });
        }
    }
    patch.state = Some(next);
}

/// What taking the `batchSettings` doc `id` does, at `taken_at`, on the whole state (see the
/// module head): `None` for a doc taken already. A batch that is not open: taken with
/// [`NO_OPEN_BATCH`].
pub(super) fn take_batch_settings(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
    ctx: &WorkContext<'_>,
) -> Option<Taking> {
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
        return None;
    };
    let now = ctx.wake.now;
    let noted = |note: &str| {
        Some(Taking::Taken(Patch {
            inbox: taken(id, doc, taken_at, Some(note.to_owned())),
            ..Patch::default()
        }))
    };
    // A closed batch takes only its Remove (issue #14); only a closed batch is removed.
    let known = state.workspace.batches.get(batch).map(|batch| batch.state);
    if known == Some(BatchState::Closed) {
        let more = *close || *start_again || *drop_questions || new_items.is_some();
        if !*remove || more {
            return noted(batch_remove::ONLY_REMOVE);
        }
        return Some(Taking::Taken(removal(state, inbox, id, doc, taken_at)));
    }
    if *remove {
        return noted(known.map_or(NO_OPEN_BATCH, |_| batch_remove::NOT_CLOSED));
    }
    // A done batch takes only its close (P3 Task 6, the report's "Close the batch"): it becomes
    // closed and its Items, every one ended, stay in it, out of the hive; one whose Worker is
    // live leaves it as loose work (issue #14: none stays in a closed batch).
    if let Some(done) = state
        .workspace
        .batches
        .get(batch)
        .filter(|batch| batch.state == BatchState::Done)
    {
        if !*close || *start_again || new_items.is_some() {
            return noted(BATCH_IS_DONE);
        }
        return Some(Taking::Taken(Patch {
            state: Some(done_closed(state, done, now, *drop_questions)),
            inbox: taken(id, doc, taken_at, None),
            ..Patch::default()
        }));
    }
    let Some(open) = state
        .workspace
        .batches
        .get(batch)
        .filter(|batch| batch.is_live())
    else {
        return Some(Taking::Taken(Patch {
            inbox: taken(id, doc, taken_at, Some(NO_OPEN_BATCH.to_owned())),
            ..Patch::default()
        }));
    };
    // A close and a `startAgain` contradict each other: the doc changes nothing, and says so.
    if *close && *start_again {
        return Some(Taking::Taken(Patch {
            inbox: taken(id, doc, taken_at, Some(CLOSE_AND_START_AGAIN.to_owned())),
            ..Patch::default()
        }));
    }
    let reviews = open.source == Source::Reviews {};
    if *close && reviews && taken_over_runs(state, batch) {
        return noted(TAKEN_OVER_RUNS);
    }
    let name = open.name.clone();
    let mut next = state.clone();
    let mut work = Vec::new();
    if let Some(changed) = next.workspace.batches.get_mut(batch)
        && let Some(rule) = new_items
    {
        changed.new_items = *rule;
    }
    let mut asked = Vec::new();
    let mut note = None;
    if *close {
        let dropped = if reviews {
            skip_review_items(&mut next, batch, now, ctx.write_guard)
        } else {
            Vec::new()
        };
        (next, work) = closed(&next, inbox, batch, &name, now, *drop_questions);
        work.extend(dropped);
    } else if *start_again {
        match asked_again_after_not_now(&next, inbox, batch, ctx) {
            Ok((again, id)) => {
                next = again;
                asked.extend(id);
            }
            Err(why) => note = Some(why.to_owned()),
        }
    }
    Some(Taking::Taken(Patch {
        state: (next != *state).then_some(next),
        inbox: taken(id, doc, taken_at, note),
        work,
        asked,
        ..Patch::default()
    }))
}

/// The note of a Reviews batch's close while a taken-over review item has not ended: the
/// close is refused, the safe default until the maintainer rules on what Close does to a PR
/// Jarvis pushes to.
pub(crate) const TAKEN_OVER_RUNS: &str = "a taken-over PR still runs";

/// What a review item that a Reviews batch's close ended says: it was never the user's work,
/// so it ends skipped rather than going on as loose work.
pub(crate) const BATCH_CLOSED: &str = "batch closed";

/// Whether a review item of `batch` that the user took over has not ended.
fn taken_over_runs(state: &HudState, batch: &BatchId) -> bool {
    state.items.values().any(|item| {
        item.batch.as_ref() == Some(batch)
            && item
                .requested_review
                .as_ref()
                .is_some_and(|review| review.taken_over.is_some())
            && leaves_on_close(item)
    })
}

/// `next` with each review item of the closing Reviews batch `batch` that has not ended
/// skipped "batch closed" at `now`, and its Questions gone. It stays in the closed batch: a PR
/// that requests the user's review is no loose work, and nothing is written to GitHub. The
/// work: the delete of each started item's PR head ref (`pr_ref::drop_work`), and the clean up
/// of each worktree the record names for it (a deep review's, `clean_up::others_of`), none
/// under the write guard (`guarded`).
fn skip_review_items(
    next: &mut HudState,
    batch: &BatchId,
    now: &Timestamp,
    guarded: bool,
) -> Vec<Work> {
    let mut skipped = BTreeSet::new();
    let mut work = Vec::new();
    let before = next.clone();
    for (id, item) in &mut next.items {
        if item.batch.as_ref() != Some(batch) || !is_review_item(item) || !leaves_on_close(item) {
            continue;
        }
        if !guarded {
            work.extend(
                crate::domain::clean_up::others_of(&before, id, item)
                    .into_iter()
                    .map(|name| crate::domain::clean_up::other_work(id, item, name, false)),
            );
        }
        item.class = Class::Skipped;
        item.next = Some(BATCH_CLOSED.to_owned());
        item.held_for_yes = false;
        item.kept_from_batch = false;
        if let Some(review) = item.requested_review.as_mut() {
            review.connect = None;
        }
        item.add_line(now, BATCH_CLOSED.to_owned());
        work.extend(crate::domain::pr_ref::drop_work(id, item));
        crate::domain::review_write::forget_unsent(item);
        skipped.insert(id.clone());
    }
    next.questions
        .retain(|_, question| question.item().is_none_or(|item| !skipped.contains(item)));
    crate::domain::lane_approval::drop_cards_of(next, batch);
    work
}

/// `state` with the done batch `done` closed at `now` (P3 Task 6). An Item a start card left out,
/// never started, leaves it as a close's do (R16): loose, held for the user's Yes (R12); it was
/// never skipped. With `drop_questions` it stays, and its open Questions go (issue #14). An Item
/// whose Worker is live leaves it, as loose work (issue #14); every other Item stays, ended.
fn done_closed(
    state: &HudState,
    done: &crate::domain::Batch,
    now: &Timestamp,
    drop_questions: bool,
) -> HudState {
    let mut next = state.clone();
    if let Some(closed) = next.workspace.batches.get_mut(&done.id) {
        closed.state = BatchState::Closed;
    }
    let mut kept = BTreeSet::new();
    for (item_id, item) in &mut next.items {
        if item.batch.as_ref() != Some(&done.id) {
            continue;
        }
        let unstarted = item.class == Class::Todo && !was_started(item) && item.pr.is_none();
        if unstarted && drop_questions {
            kept.insert(item_id.clone());
        } else if unstarted || has_live_worker(item) {
            item.batch = None;
            item.held_for_yes = unstarted;
            item.kept_from_batch = !unstarted;
            item.add_line(now, left_closed_line(&done.name));
        }
    }
    next.questions
        .retain(|_, question| question.item().is_none_or(|item| !kept.contains(item)));
    if next.workspace.loose_began_at.is_none()
        && next.items.values().any(|item| item.batch.is_none())
    {
        next.workspace.loose_began_at = Some(millis_of(now));
    }
    next
}

/// What a closed batch's Remove (the `batchSettings` doc `id`, taken at `taken_at`) commits
/// (`batch_remove`): refused with its note while an Item it would delete keeps a worktree, else
/// the state without the batch and all that goes with it, and its docs dropped, this one too.
/// No work: a Remove never writes to GitHub.
fn removal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
) -> Patch {
    let InboxDoc::BatchSettings { batch, .. } = doc else {
        return Patch::default();
    };
    if let Some(why) = batch_remove::refusal(state, batch) {
        return Patch {
            inbox: taken(id, doc, taken_at, Some(why)),
            ..Patch::default()
        };
    }
    let (next, mut dropped) = batch_remove::removed(state, inbox, batch);
    dropped.insert(id.clone());
    Patch {
        state: Some(next),
        inbox: taken(id, doc, taken_at, None),
        dropped,
        ..Patch::default()
    }
}

/// The note of a `batchSettings` doc that asks both `close` and `startAgain`: it is refused
/// whole, and nothing changes.
pub(crate) const CLOSE_AND_START_AGAIN: &str =
    "close and startAgain together: nothing changed; send one of them";

/// The note of a `startAgain` on a batch whose start card was not answered Not now (or past its
/// first Start): nothing is asked.
pub(crate) const NOT_DECLINED: &str = "the start card was not answered Not now";

/// The note of a `startAgain` on a batch with no row to start: no card is asked.
pub(crate) const NO_ROWS: &str = "no Item to start";

/// What a `startAgain` asks on batch `batch` of `state` (Ruling R31, `start_card::start_again`, on the
/// batch's view): the state with a new start card over its current rows, and its id when it
/// rings. Its rows' live facts (`startsNow`) follow at the commit's dispatch (`start_card::refresh`).
/// An error note when nothing is asked.
fn asked_again_after_not_now(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
    ctx: &WorkContext<'_>,
) -> Result<(HudState, Option<QuestionId>), &'static str> {
    let focus = Focus::Batch(batch.clone());
    let before = view(state, &focus);
    let mut after = before.clone();
    let facts = CardFacts {
        clones: ctx.clones,
        dispatch: None,
        workspace: Some(state),
        note: usage_note(&before, inbox),
    };
    match start_again(&mut after, inbox, &facts, ctx.wake.now) {
        None => Err(NOT_DECLINED),
        Some(GateStep::NoRows) => Err(NO_ROWS),
        Some(step) => {
            let rings = match step {
                GateStep::Asked { id, notify: true } => Some(id),
                _ => None,
            };
            Ok((merge(state, &focus, &before, &after), rings))
        }
    }
}

/// `state` with batch `batch` (named `name`) closed at `now`: `stopped` on its view (Ruling I-8:
/// each start in flight taken back), its open start and rate cards gone (`inbox`: an answered
/// one stays, P3 Task 19), then each of its Items that has not ended
/// ([`leaves_on_close`], Ruling R16) leaves it: one another open batch lists (`elsewhere`, its
/// source names it) joins the oldest such batch with the line `joined <name>` (I5, §10 rule 8),
/// and its start card decides it; any other becomes loose, with the line `left <name>: closed`
/// (one not started waits for the user's Yes, R12; a running one goes on as loose work). Each
/// open batch's list is read again ([`listed_again`]). With the state, a read again
/// ([`Work::ClassifyAgain`]) of each Item that joined: its new batch's reader takes its row
/// into a change, and settles again, so that batch's start card counts it.
///
/// With `drop_questions` (issue #14) an Item that did not start and joins no other batch stays
/// in the closed batch instead ([`Stays::Unstarted`]: nothing rates, asks or starts it, and its
/// queued rating goes with the batch's pace), and its open Questions go, so the close clears
/// the Question panel; a Remove of the batch then deletes it.
fn closed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
    name: &str,
    now: &Timestamp,
    drop_questions: bool,
) -> (HudState, Vec<Work>) {
    let focus = Focus::Batch(batch.clone());
    let before = view(state, &focus);
    let mut next = stopped(&before, now).map_or_else(
        || state.clone(),
        |after| merge(state, &focus, &before, &after),
    );
    // Its open start or rate card goes with it: a closed batch starts nothing.
    drop_open_cards(&mut next, inbox, batch);
    if !drop_questions {
        return leave(next, batch, name, now, Stays::Nothing);
    }
    let (mut next, reads) = leave(next, batch, name, now, Stays::Unstarted);
    let kept: BTreeSet<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| item.batch.as_ref() == Some(batch) && Stays::Unstarted.keeps(item))
        .map(|(id, _)| id.clone())
        .collect();
    next.questions
        .retain(|_, question| question.item().is_none_or(|item| !kept.contains(item)));
    (next, reads)
}

/// Which Items of a closed batch that join no other open batch stay in it instead of going on
/// as loose work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stays {
    /// None stays (Ruling R16): each goes on as loose work.
    Nothing,
    /// Each with no rating: a rate card's Not now, whose Items the loose group would rate, the
    /// cost the user declined.
    Unrated,
    /// Each that did not start ([`was_started`]): a close with `dropQuestions` (issue #14).
    Unstarted,
}

impl Stays {
    /// Whether `item`, of the closed batch and not ended, stays in it.
    fn keeps(self, item: &crate::domain::Item) -> bool {
        match self {
            Self::Nothing => false,
            Self::Unrated => item.rating.is_none() && item.tier.is_none(),
            Self::Unstarted => !was_started(item),
        }
    }
}

/// Each batch `state` held live that `next` (its commit, merged) closed: its Items leave it as a
/// close's do ([`leave`], Ruling R16), so an old gate's No (`answers::take_gate`, m4) frees them
/// too: an epic in another batch over them is not stuck at "0/n children closed".
///
/// A rate card's Not now ([`Stays::Unrated`]) leaves the Items it never rated in the closed
/// batch, unless another open batch lists them: the loose group would rate them, the cost the
/// user declined.
fn left_by_a_stop(state: &HudState, mut patch: Patch, now: &Timestamp, stays: Stays) -> Patch {
    let Some(mut next) = patch.state.take() else {
        return patch;
    };
    let ended: Vec<(BatchId, String)> = state
        .workspace
        .batches
        .values()
        .filter(|batch| batch.is_live())
        .filter(|batch| {
            next.workspace
                .batches
                .get(&batch.id)
                .is_some_and(|after| !after.is_live())
        })
        .map(|batch| (batch.id.clone(), batch.name.clone()))
        .collect();
    for (batch, name) in ended {
        let (left, reads) = leave(next, &batch, &name, now, stays);
        next = left;
        patch.work.extend(reads);
    }
    patch.state = Some(next);
    patch
}

/// `next` with each Item of the closed batch `batch` (named `name`) that has not ended
/// ([`leaves_on_close`], Ruling R16) out of it: one another open batch lists joins the oldest such
/// batch (I5), any other becomes loose (see [`closed`]) and keeps the Class its batch read
/// (`Item.keptFromBatch`, Ruling R36); with a read again of each that joined.
/// An Item `stays` keeps that joins no batch stays in the closed batch ([`Stays`]).
fn leave(
    mut next: HudState,
    batch: &BatchId,
    name: &str,
    now: &Timestamp,
    stays: Stays,
) -> (HudState, Vec<Work>) {
    // I5: an Item another open batch lists joins the oldest of them, as its source named it.
    let mut joins: BTreeMap<ItemId, (BatchId, String)> = BTreeMap::new();
    for other in next
        .workspace
        .batches
        .values()
        .filter(|other| other.is_live())
    {
        for id in other.elsewhere.keys() {
            joins
                .entry(id.clone())
                .or_insert_with(|| (other.id.clone(), other.name.clone()));
        }
    }
    let mut reads = Vec::new();
    for (id, item) in &mut next.items {
        if item.batch.as_ref() != Some(batch) || !leaves_on_close(item) {
            continue;
        }
        if let Some((joins, joined_name)) = joins.get(id) {
            item.batch = Some(joins.clone());
            item.held_for_yes = false;
            item.kept_from_batch = false;
            item.add_line(now, joined_line(joined_name));
            reads.extend(item.issue_key().map(|key| Work::ClassifyAgain {
                item: id.clone(),
                key,
            }));
        } else if !stays.keeps(item) {
            item.batch = None;
            // R12, R33: one not started waits for the user's Yes (its loose start card).
            item.held_for_yes = !was_started(item);
            // R36: it keeps the Class its batch read over the loose group's reads.
            item.kept_from_batch = true;
            item.add_line(now, left_closed_line(name));
        }
    }
    listed_again(&mut next);
    if next.workspace.loose_began_at.is_none()
        && next.items.values().any(|item| item.batch.is_none())
    {
        next.workspace.loose_began_at = Some(millis_of(now));
    }
    (next, reads)
}

/// `state` with each open batch's list of Items in another batch (`elsewhere`) read again
/// ([`claim_batch`]): an Item still in another open batch stays listed under that batch's name;
/// any other (it joined, or its batch ended) leaves the list.
fn listed_again(state: &mut HudState) {
    let lists: Vec<(BatchId, BTreeMap<ItemId, String>)> = state
        .workspace
        .batches
        .values()
        .filter(|batch| batch.is_live() && !batch.elsewhere.is_empty())
        .map(|batch| {
            let kept = batch
                .elsewhere
                .keys()
                .filter_map(|id| match claim_batch(state, id, &batch.id) {
                    Claimed::InBatch(name) => Some((id.clone(), name)),
                    Claimed::Joins => None,
                })
                .collect();
            (batch.id.clone(), kept)
        })
        .collect();
    for (batch, kept) in lists {
        if let Some(live) = state.workspace.batches.get_mut(&batch) {
            live.elsewhere = kept;
        }
    }
}

/// What each open batch and the loose group begin with after a restart (D13, `resume`), in the
/// order of `batch_view::foci`; while nothing is open, the state's alone.
#[must_use]
pub(crate) fn resume_all(state: &HudState) -> Vec<Result<Begin, NotResumed>> {
    if nothing_open(state) {
        return vec![resume(state)];
    }
    foci(state)
        .iter()
        .map(|focus| resume(&view(state, focus)))
        .collect()
}

/// What the resume of each boarded batch and of the loose group commits before its task runs
/// (`resuming`), in one patch.
#[must_use]
pub(crate) fn resuming_all(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    write_guard: bool,
) -> Option<Patch> {
    if nothing_open(state) {
        return resuming(state, write_guard).map(|patch| held_out(state, inbox, now, patch));
    }
    let mut next = state.clone();
    let mut work = Vec::new();
    let mut any = false;
    for focus in foci(state) {
        let before = view(&next, &focus);
        let Some(patch) = resuming(&before, write_guard) else {
            continue;
        };
        any = true;
        work.extend(patch.work);
        // The loose group awaits no Board commit: its list is its own Items, which it follows
        // at once; only a batch's resumed task holds its new starts until its board reads.
        if let (Focus::Batch(_), Some(after)) = (&focus, patch.state) {
            next = merge(&next, &focus, &before, &after);
        }
    }
    any.then(|| {
        held_out(
            state,
            inbox,
            now,
            Patch {
                state: (next != *state).then_some(next),
                work,
                ..Patch::default()
            },
        )
    })
}
