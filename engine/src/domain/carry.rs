//! The rating carry-over (spec §3, Start step 7, `reusableRatings`): what of the live state a
//! new board keeps, and which Items still wait for a rating.
//!
//! A rating is kept while its issue's text is unchanged (`ratedHash`), once its work has
//! started (`in-review`, `resume`, or a live Worker on it), or while the user parked the
//! Item, with its Questions. An Item with a live Worker keeps more: the Run's own Class and
//! what the Worker wrote (Review Focus 3). The step record (`step_strip::keep_step`) carries
//! the Item's copy of its flow and its marks (P4 Task 4); a new batch that makes an Item a first
//! start again drops them, so that start takes a new copy (D3). An Item that ended while its
//! clean up runs keeps itself whole over the same batch's read again, so a resumed batch can
//! send that clean up again (`keep_cleaning_up`; bounded resources, Task 3).
//! The previous Run is the store's own `hud` state. The text's hash decides, not
//! `updatedAt <= ratedAt`, which a label change breaks.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::brainstorm::{self, BRAINSTORM_DONE};
use super::claim::claimed_since;
use super::commands::{OWNER_SKIP, stop_live};
use super::design::has_pick;
use super::flow_step::FlowStep;
use super::follow::{MERGED, MERGED_ON_GITHUB, MERGED_SHOWN, PR_CLOSED};
use super::hold::{answered, held_by_the_batch};
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item, ItemNumber, WorkerState, has_live_worker};
use super::pr_merge::CHERRY_PICK_MERGED;
use super::probe::reads_its_pr;
use super::publish::DONE_WITHOUT_PR;
use super::question::Question;
use super::rating::TextHash;
use super::repo_settings::bounds_of;
use super::request::RequestNumber;
use super::research::{RESEARCH_DONE, has_report};
use super::rules::{RatingSubject, Work, branch_start_of, take_back_start};
use super::step_strip::keep_step;
use super::take_over;
use super::worker;
use super::worker::Role;

/// Where the fresh state comes from, which decides what of the live one it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CarryMode {
    /// A new batch's board: it keeps the carried Items' Questions only, as `stateOf` does.
    NewBatch,
    /// The same batch read again: a resume (Task 11) or a poll's reaction (Task 10). The
    /// gate, a request's Questions and the request Items stay.
    Live,
}

/// The `source` of a request-born Item.
pub(super) const FROM_THE_HUD: &str = "hud";

/// `fresh` (a board's first state) with what it keeps of `live`:
///
/// - **A review item** (both modes, the Review desk): the live one stays whole, its read, its
///   verdict and its history; only what the newer hit says the PR is (head, base, draft, title,
///   fork state) is taken (`board::carry_review`). One that ended and comes back
///   ([`back_from_its_end`]) is a fresh review item that waits for its Start card
///   ([`review_listed_again`]).
/// - **Ratings.** A live Item with a `tier` keeps `type`, `tier`, `track`, `tldr`, `links`,
///   `history`, `ratedAt`, `ratedHash` and `rating` when its new Class is `in-review` or
///   `resume`; or when it has a `ratedHash` and `hashes` has no entry for it (nothing was
///   read, so nothing changed) or an equal one; or when it is `parked` (`park::parked` of
///   `live`: it gets no rating until the user replies, issue #14). A differing entry
///   un-carries it; without a `ratedHash` it is not carried unless started or parked.
/// - **A live Worker** (`item::has_live_worker`, the live Item's): the Item is started
///   whatever the board reads, keeps its rating as above (when it has one), and
///   [`keep_worker`]: its live `class`, `worker`, `pr`, `next`, `history` and `step` over the fresh
///   row's. It is carried, so its Questions stay in both modes.
/// - **The Run's own review** (`reviewed`, [`CarryMode::Live`] only): a live Item
///   `in-review` with a Worker and a PR (`in_review_by_the_batch`: its Worker's `PR:` line,
///   in this Run or a carried one) that the board reads `todo`, `resume` or `blocked` keeps
///   its rating, Class, Worker, PR, `next` and history as a live Worker's does (Plan 2B real
///   try, Bug A: the board shows the PR a moment late, and `blocked` closes no PR); a board
///   that reads it `done` or `skipped` ends it. A new Run takes the board's word.
/// - **The PR it follows** ([`CarryMode::Live`] only, Ruling 3A-P3): an `in-review` Item
///   whose row names the same PR keeps its stored `pr` ([`keeps_its_pr`]: what the PR reads
///   wrote); one whose row reads `done`, or an Item the Run blocked on its PR, keeps its Class,
///   its PR and its Worker ([`awaits_merge_read`]) until a PR read says how the PR ended.
/// - **A taken-back branch start** ([`CarryMode::Live`] only): a live Item whose Worker does
///   not live but keeps a message's branch start pending (a down dev server took it back,
///   `rules::dev_served`) that the board reads `in-review` or `resume`, PR or not, keeps
///   that Worker and its `next`, so the start runs once the server is up; the row's Class
///   and PR stand.
/// - **The Run's own block** ([`CarryMode::Live`] only, Plan 2C): a live Item the Run made
///   `blocked` ([`blocked_by_the_batch`]: "On Hold until …", its Worker ended,
///   a block on its open PR) that the board reads `todo` or `resume` (or `in-review`, for an
///   Item with a PR: the board shows the open PR it was blocked on) keeps its rating, Class,
///   Worker, `next` and
///   history ([`keep_worker`]); a `blocked`, `chained`, `done` or `skipped` row is the
///   board's word. A new Run takes the board's word.
/// - **The Run's own design** ([`CarryMode::Live`] only): a live Item whose design Agent ran
///   (`designed_by_the_batch`) on a row that is not `done` or `skipped` keeps its rating (its
///   proposals' links with it), its Agent and its pick, whatever its text: it is not rated
///   again, so no second design Agent starts.
/// - **The user's skip** ([`CarryMode::Live`] only, C1): an Item the user skipped in this Run
///   ([`skipped_by_the_owner`]) keeps `skipped`, its rating, `next` and history over any row but
///   `done` or `skipped`: the dispatch never starts it again, and its changed text rates nothing.
/// - **The Run's merge** ([`CarryMode::Live`] only, final review C1): an Item this Run ended on a
///   merge keeps `done`, its rating, PR, `next` and history over any row but `skipped`
///   ([`keep_merged`]): the issue of a merge that closes nothing stays open, and its `todo` row
///   must start no Worker.
/// - **A closed batch's Class** (both modes, Ruling R36): an Item a close freed
///   (`keptFromBatch`) keeps its live `class`, `next` and `classBeforeHold` over any row but
///   `done` or `skipped` ([`kept_from_its_batch`]): the loose group's list read has no board
///   Status. Its own `retry` frees it. A block the read finds now (a `blocked` or `chained` row)
///   wins over a kept `todo` or `chained` Class, and the mark goes (P3 Task 19).
/// - **Questions and request Items.** [`CarryMode::NewBatch`] keeps the live Questions of the
///   carried Items and the parked ones only (a parked Item's Questions keep it parked) and
///   drops the `source: "hud"` Items. [`CarryMode::Live`] keeps each live `source: "hud"`
///   Item no row names, as it is, after the rows' Items (request Items are not probed or
///   classified again), and every live Question whose Item is still there or live (one no
///   row names: the caller ends it or keeps it, `rules::end_gone`) or that has no
///   Item (the gate, a request's "Which repository?"), answered ones too, but the
///   unanswered rating Questions (`choice`s) of an Item whose rating it un-carried: that Item
///   is rated again and asks its own (D7). Answered means a taken `answer` doc in `inbox`
///   that is no clarify (`hold::answered`).
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one rule per kind of carried Item, in their order of precedence"
)]
pub(crate) fn carry(
    mut fresh: HudState,
    live: &HudState,
    hashes: &BTreeMap<ItemId, TextHash>,
    parked: &BTreeSet<ItemId>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mode: CarryMode,
    now: &Timestamp,
) -> HudState {
    let live = &*taken_back_by_a_new_run(live, mode);
    // The connected repositories and their Setups outlive any Run: no board read changes them.
    fresh.repos.clone_from(&live.repos);
    // So do the session logs that wait for their purge (`log_purge`).
    fresh.session_logs.clone_from(&live.session_logs);
    // And each repository's flow file (P4 Task 11).
    fresh.flow_files.clone_from(&live.flow_files);
    // And the mark of what a seed wrote (`seeded`), until its card is answered.
    fresh.seeded.clone_from(&live.seeded);
    let mut carried = BTreeSet::new();
    let mut uncarried = BTreeSet::new();
    let mut started_again = BTreeSet::new();
    for (id, item) in &mut fresh.items {
        let parked = parked.contains(id);
        if parked {
            carried.insert(id.clone());
        }
        let Some(was) = live.items.get(id) else {
            continue;
        };
        // A review item is never rated and holds what it read in its review: the rules below,
        // made for issues, would drop it.
        let (row_class, row_next) = (item.class, item.next.clone());
        if super::board::carry_review(item, was) {
            if back_from_its_end(was, mode) {
                review_listed_again(item, row_class, row_next, now);
            }
            carried.insert(id.clone());
            continue;
        }
        if first_start_again(item, was, mode) {
            started_again.insert(id.clone());
        }
        let working = marked_and_working(item, was);
        let awaits = mode == CarryMode::Live && keep_the_followed_pr(item, was);
        // The same Run read again (a poll's change, a resume): the PR its Worker's result
        // line opened stands over a board that does not show it yet or reads the issue
        // `blocked` (Plan 2B real try, Bug A): GitHub links a PR's `Closes #n` a moment after
        // it opens, an issue the probe saw no change of keeps its row from before the PR, and
        // `blocked` closes no PR (an unread issue, no clone, "blocked by #x"). Only `done`
        // and `skipped` end it. A new Run takes the board's word. Rated or not: a row a new
        // Run's board adopted can print `PR:` before any rating.
        let reviewed = mode == CarryMode::Live
            && in_review_by_the_batch(was)
            && matches!(item.class, Class::Todo | Class::Resume | Class::Blocked);
        // In both modes: a message's branch start that a down dev server or a Stop took back
        // (`rules::take_back_start`: the Worker `failed`, the start pending) stays on an
        // Item the board still reads `in-review` or `resume`, PR or not, so it runs once the
        // server is up or past the new Run's gate (Plan 2B ledger 4, Ruling I-8): the message
        // was taken, so nothing else would send it. The board's Class and PR stand: the Run
        // opened no PR here, and one the board now shows is the Item's.
        // Issue #30: an In Progress card with no PR reads `todo` now; the branch start a
        // `resume` Item's message made stays `resume` over it.
        let resumed_branch =
            item.class == Class::Todo && was.class == Class::Resume && item.pr.is_none();
        let branch_start = (matches!(item.class, Class::InReview | Class::Resume)
            || resumed_branch)
            && waits_on_its_branch(was);
        if branch_start && resumed_branch {
            item.class = Class::Resume;
        }
        // The same Run read again: what the Run itself blocked ("On Hold until …", an ended
        // Worker: an Opus-ceiling `BLOCKED:`, "worker failed twice") stands over a row that
        // reads `todo` or `resume` (Review Focus 2): a comment of its own
        // moves the issue's `updatedAt`, and a board that does not show the block
        // must not start the Agent or the Worker again. The board's own `blocked`,
        // `chained`, `done` or `skipped` is its word.
        // Over an `in-review` row too, when the Run blocked it on its open PR (the follow's
        // `Step::Block`, a Worker's `BLOCKED:` on the PR): the board reads the open PR, and
        // the block, its `next`, PR and Worker must stand until a `retry` (final review C1).
        let blocked = mode == CarryMode::Live
            && blocked_by_the_batch(was)
            && (matches!(item.class, Class::Todo | Class::Resume)
                || (item.class == Class::InReview && was.pr.is_some()));
        // The Worker the hold's Yes held (2C-U13), in both modes: the continue Yes resumes
        // it, so its record (session, host, branch) stays with the Item's rating. A
        // `blocked` or `chained` row is the board's word for the Class, `why` and `next` (so
        // 1b's continue `confirm` comes when the blockers close); over any other open row
        // (under the guard nothing was linked) the Run's block stands too.
        if keep_whole(item, was, live, mode) {
            carried.insert(id.clone());
            continue;
        }
        kept_from_its_batch(item, was);
        if working || reviewed || branch_start || blocked || awaits {
            carried.insert(id.clone());
        }
        if was.tier.is_none() {
            if working || reviewed || blocked || awaits {
                keep_worker(item, was);
            } else if branch_start {
                keep_branch_start(item, was);
            }
            continue;
        }
        // The same Run read again: an Item whose design Agent ran (its Worker's role, or its
        // pick asked) is not rated again whatever its text: a new rating would drop the
        // proposals' links and the open pick, and the Generate route would pay a second
        // design Agent. Its rating and that Agent stay; the board's Class stands.
        // So is an Item whose planner wrote its plan (spec §4): its done planner keeps its
        // session, which a revise round resumes (Task 8).
        let designed = mode == CarryMode::Live
            && !matches!(item.class, Class::Done | Class::Skipped)
            && (designed_by_the_batch(live, id, was) || was.plan.is_some());
        let started = working
            || reviewed
            || blocked
            || awaits
            || designed
            || matches!(item.class, Class::InReview | Class::Resume);
        let unchanged = was
            .rated_hash
            .as_ref()
            .is_some_and(|rated| hashes.get(id).is_none_or(|read| read == rated));
        if started || unchanged || parked {
            keep_rating(item, was);
            if working || reviewed || blocked || awaits {
                keep_worker(item, was);
            } else if branch_start {
                keep_branch_start(item, was);
            } else if item.class == Class::InReview && holds_its_port(was) {
                // An open PR's Worker holds its dev-server port until a read reports the
                // merge (Task 15 review): the board's fresh row carries no Worker.
                item.worker.clone_from(&was.worker);
                item.pr.clone_from(&was.pr);
            } else if designed {
                item.worker.clone_from(&was.worker);
            }
            carried.insert(id.clone());
        } else {
            uncarried.insert(id.clone());
        }
    }
    // D3 (P4 Task 4): an Item a new batch starts as a first start again takes a new copy of
    // its flow at that start; the old copy and its marks go.
    for id in &started_again {
        if let Some(item) = fresh.items.get_mut(id) {
            forget_the_run(item);
        }
    }
    if mode == CarryMode::NewBatch {
        new_run_routes(&mut fresh, inbox);
        // No resume of the Run before is in flight for a planner (Task 7).
        for plan in fresh
            .items
            .values_mut()
            .filter_map(|item| item.plan.as_mut())
        {
            plan.for_a_new_run();
        }
    }
    match mode {
        CarryMode::NewBatch => {
            let questions = live.questions.iter().filter(|(id, question)| {
                // A request's issue draft (D12), a repository's flow file card (P4 Task 11) and
                // the test data card (issue #15) wait for the user, whatever the read.
                question.item().is_some_and(|item| carried.contains(item))
                    || matches!(question, Question::Draft { .. } | Question::FlowFile { .. })
                    || super::seeded::is_card(id, question)
            });
            fresh
                .questions
                .extend(questions.map(|(id, question)| (id.clone(), question.clone())));
        }
        CarryMode::Live => {
            for (id, item) in &live.items {
                if item.source == FROM_THE_HUD && !fresh.items.contains_key(id) {
                    fresh.items.insert(id.clone(), item.clone());
                }
            }
            // An Item rated again asks its own Questions: its old rating's unanswered ones go
            // (D7); its answered ones and any other Question (a continue confirm) stay.
            let stale = |id: &QuestionId, question: &Question| {
                matches!(question, Question::Choice { .. })
                    && question.item().is_some_and(|item| uncarried.contains(item))
                    && !answered(id, question, inbox)
            };
            // A live Item no row names keeps its Questions here: the caller's `end_gone`
            // keeps it unless it left, and drops the Questions of one that did (Ruling B-F6).
            let questions = live.questions.iter().filter(|(id, question)| {
                question.item().is_none_or(|item| {
                    fresh.items.contains_key(item) || live.items.contains_key(item)
                }) && !stale(id, question)
            });
            let kept: Vec<_> = questions
                .map(|(id, question)| (id.clone(), question.clone()))
                .collect();
            fresh.questions.extend(kept);
        }
    }
    fresh
}

/// A new Run's routes (spec §8.6): each carried route of an Item with no live Worker keeps
/// what `routing::Route::new_run` keeps (the rated cell and the PR's spent fix escalation) and runs
/// on the rated cell clamped with the settings now, its grant, offer, pending start and window
/// hold dropped ("try once" was for that Run's try); the Item's Tier is that cell, or, while
/// its kept ended Worker holds its session, the cell that session ran on, which the route keeps
/// (`Route::new_run_keeping_session`, final wave U3). A live Worker's route goes on whole.
fn new_run_routes(fresh: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    for item in fresh.items.values_mut() {
        if has_live_worker(item) {
            continue;
        }
        let bounds = bounds_of(inbox, &item.repo);
        if let Some(route) = item.route.as_mut() {
            // A kept ended Worker's session is resumed as is (the user's ruling of 2026-11-15):
            // its route keeps the cell it ran on, so a later Run's resume copy runs there.
            *route = if worker::holds_its_session(item.worker.as_ref()) {
                route.new_run_keeping_session(&bounds)
            } else {
                route.new_run(&bounds)
            };
            item.tier = Some(worker::shown_tier(item.worker.as_ref(), route));
        }
    }
}

/// The stop of each live Worker of `live` whose Item `fresh` (a new Run's board after its
/// [`CarryMode::NewBatch`] carry) no longer holds: the Item is dropped with its Worker, which
/// would else run on unfollowed (spec §3), as `rules::end_gone` stops it in
/// [`CarryMode::Live`]. A Worker with no id yet (a start in flight) has none to stop.
#[must_use]
pub(crate) fn dropped_workers(live: &HudState, fresh: &HudState) -> Vec<Work> {
    live.items
        .iter()
        .filter(|(id, _)| !fresh.items.contains_key(*id))
        .filter_map(|(id, item)| stop_live(id, &mut item.clone()))
        .collect()
}

/// A cherry-pick Item `was` (`cherryPickOf` set, not yet `done` or `skipped`: `cherry-pick`, or
/// `blocked` by a held start, a `BLOCKED:` turn or a failed Worker; 3A-U1), in both modes and over
/// any `item` row: its issue reads done once its PR merged, and the board names no cherry-pick PR
/// (it closes no issue). It keeps its rating, Class, Worker, PR and `cherryPickOf`; its
/// cherry-pick PR's read ends it. False for any other Item.
fn keep_cherry_pick(item: &mut Item, was: &Item) -> bool {
    if was.cherry_pick_of.is_none() || matches!(was.class, Class::Done | Class::Skipped) {
        return false;
    }
    keep_rating(item, was);
    keep_worker(item, was);
    true
}

/// `live` as a new Run's board reads it ([`CarryMode::NewBatch`]): a start an older engine's Stop
/// left in flight (a live Worker with no id under a stopped Run, before Ruling I-8) is taken
/// back as `rules::stopped` now takes it back, so the store heals at the user's next Run.
/// The Stop's time is not known: the mark is the stopped Run's `beganAt`, before which that
/// start's `--bg` cannot have run. No line is written (the carry has no clock). `live`
/// itself in [`CarryMode::Live`] and when nothing is in flight.
fn taken_back_by_a_new_run(live: &HudState, mode: CarryMode) -> Cow<'_, HudState> {
    let in_flight = |item: &Item| {
        item.worker
            .as_ref()
            .is_some_and(|worker| worker.state.is_live() && worker.id.is_none())
    };
    if mode != CarryMode::NewBatch || !live.items.values().any(in_flight) {
        return Cow::Borrowed(live);
    }
    let began_at = live.workspace.began_at();
    let mut healed = live.clone();
    for item in healed.items.values_mut().filter(|item| in_flight(item)) {
        take_back_start(item);
        item.start_taken_back_at = item.start_taken_back_at.or(began_at);
    }
    Cow::Owned(healed)
}

/// A new Run's row with no open PR whose Item Jarvis claimed (Ruling P3): the In Progress card
/// is the claim's own move, not a branch to resume, so with no live Worker the Item is `todo`
/// (the board reads such a card `todo` since issue #30; a `resume` row is a draft PR's, which
/// has one) and starts as a first start; the same Run read again keeps its own Class by the
/// rules below.
/// Whether it made the Item a first start again: the start a new batch sends then takes a new
/// copy of the flow (D3, P4 Task 4, [`forget_the_run`]). An Item that ended (Done or Skipped)
/// and comes back is one too, claim line or not (final review I1, Ruling R10): its ended run's
/// copy, grants and own steps passed must not carry into the new run.
fn first_start_again(item: &mut Item, was: &Item, mode: CarryMode) -> bool {
    let again = mode == CarryMode::NewBatch
        && matches!(item.class, Class::Resume | Class::Todo)
        && item.pr.is_none()
        && !has_live_worker(was)
        && (claimed_since(was, None) || matches!(was.class, Class::Done | Class::Skipped));
    if again {
        item.class = Class::Todo;
    }
    again
}

/// Whether review item `was`, which the search lists, ended and comes back as a fresh review
/// item. A new batch takes back every ended one: the closed batch skipped them unanswered. The
/// live batch takes back only one that ended on GitHub (closed, or the request withdrawn) and
/// that the search dropped since: the user's own skip stays ended, and a search that lags
/// behind a PR's end would otherwise end and revive it at every poll.
fn back_from_its_end(was: &Item, mode: CarryMode) -> bool {
    let ended = matches!(was.class, Class::Done | Class::Skipped);
    ended
        && match mode {
            CarryMode::NewBatch => true,
            CarryMode::Live => was
                .requested_review
                .as_ref()
                .is_some_and(|review| review.pr_ended && review.unlisted),
        }
}

/// An ended review item the search lists again, at `now`: it takes its row's Class and `next`,
/// no Worker, no end mark and a first start again. Its read and the user's verdict stay, as
/// history. What acted for the old request goes: its Start and its cards' listing, a take over
/// ([`take_over::dropped`], with its line), a send confirmed or not sent and the lane's
/// outcome, and the route a take over's Worker climbed. So nothing reads, sends or pushes
/// before a new Start and a new answer of the user.
pub(crate) fn review_listed_again(
    item: &mut Item,
    class: Class,
    next: Option<String>,
    now: &Timestamp,
) {
    if item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.taken_over.is_some())
    {
        take_over::dropped(item, take_over::LISTED_AGAIN, now);
    }
    item.class = class;
    item.next = next;
    item.worker = None;
    item.left_blocked = false;
    item.route = None;
    item.tier = None;
    forget_the_run(item);
    if let Some(review) = item.requested_review.as_mut() {
        review.started = None;
        review.listed_at = None;
        review.connect = None;
        review.pending_send = None;
        review.unsent = None;
        review.lane_outcome = None;
        review.pr_ended = false;
    }
}

/// `item` with no copy of a flow and none of that copy's marks (its Ask me card's held work, its
/// grants, If it fails' spent Retry, its own steps passed and in flight): its next first start
/// takes the copy afresh (D3).
fn forget_the_run(item: &mut Item) {
    item.flow_run = None;
    item.step_ask = None;
    item.granted_steps.clear();
    item.retried_steps.clear();
    item.own_done.clear();
    item.own_runs.clear();
}

/// `item` (a board's fresh row) takes the mark of a start a Stop took back from `was`, in both
/// modes: it stays until a start lands or the board step adopts the row (Ruling I-8), so the
/// Item's next start is an orphan's. Not on a row the board reads `done` or `skipped`: nothing
/// starts it, and reopened in a later Run its first start is no orphan bounded by the old Stop.
/// The mark of a loose Item held for the user's Yes too (`Item.heldForYes`, R33), and the
/// start card's choice (`Item.startOn`, D14), on the same terms. And whether `was` has a live
/// Worker.
fn marked_and_working(item: &mut Item, was: &Item) -> bool {
    let ended = matches!(item.class, Class::Done | Class::Skipped);
    item.start_taken_back_at = was.start_taken_back_at.filter(|_| !ended);
    // So does a loose Item held for the user's Yes (R33): a read of its issue keeps it held.
    item.held_for_yes = was.held_for_yes && !ended;
    // And the mark of an Item a close freed (R36), which [`kept_from_its_batch`] reads.
    item.kept_from_batch = was.kept_from_batch && !ended;
    // And the user's "Leave it blocked" on its end card (P3 Task 6).
    item.left_blocked = was.left_blocked && !ended;
    // And the machine and Tier a start card's row chose (D14): a read between the card's
    // Start and the dispatch must not start the Item elsewhere.
    item.start_on = was.start_on.clone().filter(|_| !ended);
    has_live_worker(was)
}

/// Ruling R36, in both modes: an Item a close freed (`kept_from_batch`) keeps the Class its
/// batch read, its `next` and `classBeforeHold`, over a fresh row that does not end it (not
/// `done` or `skipped`): the loose group reads a list, with no board Status, so an On Hold or
/// In Review card would read `todo`, be rated and ask its card. Its own `retry` frees it.
///
/// R36 keeps the Class only over a read that would demote work already done. A block the read
/// finds now (a `blocked` row: no local clone, an unreadable issue, a foreign blocker; a
/// `chained` row) wins over a kept `todo` or `chained` Class, which holds no work and no block of
/// its own: the start card must not offer a start the read says cannot run (P3 Task 19). The
/// mark goes with it, so a later read (a clone found again) takes the read's word too.
fn kept_from_its_batch(item: &mut Item, was: &Item) {
    if !item.kept_from_batch {
        return;
    }
    let blocked_now = matches!(item.class, Class::Blocked | Class::Chained);
    if blocked_now && matches!(was.class, Class::Todo | Class::Chained) {
        item.kept_from_batch = false;
        return;
    }
    item.class = was.class;
    item.next.clone_from(&was.next);
    item.class_before_hold = was.class_before_hold;
}

/// `item` takes the rating of `was`: what the rater and the rating's entry wrote.
fn keep_rating(item: &mut Item, was: &Item) {
    item.item_type.clone_from(&was.item_type);
    item.tier.clone_from(&was.tier);
    item.flow.clone_from(&was.flow);
    item.flow_proposed.clone_from(&was.flow_proposed);
    item.tldr.clone_from(&was.tldr);
    item.links.clone_from(&was.links);
    item.history.clone_from(&was.history);
    item.rated_at.clone_from(&was.rated_at);
    item.rated_hash.clone_from(&was.rated_hash);
    item.rating.clone_from(&was.rating);
    item.route.clone_from(&was.route);
    item.plan.clone_from(&was.plan);
    keep_step(item, was);
    item.checked_ignored.clone_from(&was.checked_ignored);
}

/// Whether `was`, an `in-review` Item whose Worker ended (its PR open), still holds that
/// Worker and so its dev-server port.
fn holds_its_port(was: &Item) -> bool {
    was.class == Class::InReview && was.worker.is_some()
}

/// The same Run read again (Ruling 3A-P3): the PR `was` follows keeps what its reads wrote
/// when the fresh `item` names it (the board's row names its number only); and whether the
/// board reads the issue `done` before a PR read said the PR merged, which keeps the Item
/// `in-review` with its PR and Worker, so the follow-up runs once, from the read (Review
/// Focus 2). A merged PR is no open PR, so a `done` row names none: a `done` Item keeps the PR it
/// ended on, for the Run report, and `reads_its_pr` is false for it, so nothing follows it.
fn keep_the_followed_pr(item: &mut Item, was: &Item) -> bool {
    let ended_on_it = was.class == Class::Done && item.class == Class::Done;
    if ended_on_it || keeps_its_pr(was, item) {
        item.pr.clone_from(&was.pr);
    }
    awaits_merge_read(was, item)
}

/// Whether the board's fresh `row` names the PR `was`, an `in-review` Item, follows: then
/// the Item keeps its stored `pr`, with what the PR reads wrote (Ruling 3A-P3).
#[must_use]
fn keeps_its_pr(was: &Item, row: &Item) -> bool {
    was.class == Class::InReview
        && was
            .pr
            .as_ref()
            .zip(row.pr.as_ref())
            .is_some_and(|(stored, read)| stored.number == read.number)
}

/// Whether the board reads `done` the issue of `was`, an Item with a PR the Run reads
/// (`in-review`, or blocked by the Run on it, Ruling 3B-P11), before a PR read said how its PR
/// ended: the Item keeps its Class, its PR and its Worker, and the PR read decides (Ruling
/// 3A-P3). The poll sends its change before its PR reads, so a hand merge reads so every time.
#[must_use]
fn awaits_merge_read(was: &Item, row: &Item) -> bool {
    reads_its_pr(was) && was.pr.is_some() && row.class == Class::Done
}

/// Whether `was` is `in-review` with a Worker and a PR: the PR its Worker's result line
/// opened, in this Run or in an earlier one whose ended Worker and PR a new Run's board
/// carried in (the `holds_its_port` branch of [`carry`]). In [`CarryMode::Live`], a board
/// that reads its issue `todo`, `resume` or `blocked` keeps it as the Run has it; one that
/// reads it `done` or `skipped` does not. A PR closed unmerged also reads `todo`: the Item
/// stays in review until a read reports the PR's state, as its Worker holds its port until
/// then.
fn in_review_by_the_batch(was: &Item) -> bool {
    holds_its_port(was) && was.pr.is_some()
}

/// Whether Item `id` (`was` in `live`) had its design Agent run in this Run: its Worker is
/// the design Agent (`worker.role`), or its pick `choice` is asked (open or answered).
fn designed_by_the_batch(live: &HudState, id: &ItemId, was: &Item) -> bool {
    was.worker
        .as_ref()
        .is_some_and(|worker| worker.role == Some(Role::Design))
        || has_pick(live, id)
}

/// Whether `was` holds a message's branch start that a down dev server took back: its
/// Worker not live, with a `StartKind::Branch` start pending (`rules::dev_served`).
fn waits_on_its_branch(was: &Item) -> bool {
    was.worker
        .as_ref()
        .is_some_and(|worker| !worker.state.is_live() && branch_start_of(worker).is_some())
}

/// Whether `was` stands over the fresh `item` by a rule of its own, in this order, the rest of
/// the carry not applying: the user's skip, a Research or Brainstorm end, the hold's Worker, a
/// cherry-pick, a merge, an end without a PR (issue #90), an end whose clean up runs.
fn keep_whole(item: &mut Item, was: &Item, live: &HudState, mode: CarryMode) -> bool {
    keep_owner_skip(item, was, live, mode)
        || keep_research(item, was, live, mode)
        || keep_brainstorm(item, was, live, mode)
        || keep_held(item, was)
        || keep_cherry_pick(item, was)
        || keep_merged(item, was, live, mode)
        || keep_done_without_pr(item, was, live, mode)
        || keep_cleaning_up(item, was, mode)
}

/// An Item `was` that ended (`done`, `skipped` or left blocked) and whose clean up runs or waits
/// for its card ([`FlowStep::CleanUp`]) over the fresh `item` ([`CarryMode::Live`] only, bounded
/// resources Task 3): it keeps its Class, Worker, PR, step and history over any row, so a
/// resumed batch sends again the clean up the engine died in (`rules::clean_ups_again` reads the
/// Worker's worktree from it). Once the clean up ends the step goes, and the board's word holds.
fn keep_cleaning_up(item: &mut Item, was: &Item, mode: CarryMode) -> bool {
    let ended = matches!(was.class, Class::Done | Class::Skipped) || was.left_blocked;
    if mode != CarryMode::Live || !ended || was.step != Some(FlowStep::CleanUp) {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    keep_worker(item, was);
    true
}

/// An Item `was` this batch ended done without a PR (issue #90, `rules::no_commits`) over the
/// fresh `item` ([`CarryMode::Live`] only): its issue stays open, so the board reads it `todo`,
/// and that row must start no second Worker. It keeps its Class, its Worker, its rating (marked
/// `noCode`), its history and its report over any row but `skipped`.
fn keep_done_without_pr(item: &mut Item, was: &Item, live: &HudState, mode: CarryMode) -> bool {
    let began_at = live.workspace.began_at();
    let ended = was.class == Class::Done
        && was.no_code.is_some()
        && was
            .lines_since(began_at)
            .any(|line| line.starts_with(DONE_WITHOUT_PR));
    if mode != CarryMode::Live || item.class == Class::Skipped || !ended {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    keep_worker(item, was);
    item.no_code.clone_from(&was.no_code);
    true
}

/// A Research Item `was` over the fresh `item` ([`CarryMode::Live`] only, P4 Task 7): one that
/// reported (its REPORT card asked, or its write in flight: `research::has_report`) or that the
/// user ended with Done in this batch keeps its Class, its done session, its report and its
/// `next` over any row but `skipped`. A report comment moves the issue's `updatedAt`, and a read
/// that rated it again or started a second session would lose the card's state.
fn keep_research(item: &mut Item, was: &Item, live: &HudState, mode: CarryMode) -> bool {
    let began_at = live.workspace.began_at();
    let ended = was.class == Class::Done && was.has_line_since(RESEARCH_DONE, began_at);
    if mode != CarryMode::Live
        || item.class == Class::Skipped
        || !(ended || (has_report(was) && was.class == Class::Todo))
    {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    keep_worker(item, was);
    item.research.clone_from(&was.research);
    true
}

/// A Brainstorm Item `was` over the fresh `item` ([`CarryMode::Live`] only, P4 Task 8): one
/// whose session started (`brainstorm::started`: a card asked, a write in flight) or that ended
/// with its design approved in this batch keeps its Class, its session, its design and its
/// `next` over any row but `skipped`: a read that rated it again or started a second session
/// would lose the user's answers (an issue Item, Ruling R22).
fn keep_brainstorm(item: &mut Item, was: &Item, live: &HudState, mode: CarryMode) -> bool {
    let began_at = live.workspace.began_at();
    let ended = was.class == Class::Done && was.has_line_since(BRAINSTORM_DONE, began_at);
    if mode != CarryMode::Live
        || item.class == Class::Skipped
        || !(ended || (brainstorm::started(was) && was.class == Class::Todo))
    {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    keep_worker(item, was);
    item.brainstorm.clone_from(&was.brainstorm);
    true
}

/// The merge of `was` over the fresh `item` ([`CarryMode::Live`] only, final review C1): an Item
/// this batch ended on a merge ([`merged_in_the_batch`]) stays `done` with its PR and history over
/// any row but `skipped`. A `showOnly` or left-out merge, or an own "Part of" PR answered "Leave
/// it open", leaves the issue open: its `todo` row must start no paid Worker.
fn keep_merged(item: &mut Item, was: &Item, live: &HudState, mode: CarryMode) -> bool {
    let began_at = live.workspace.began_at();
    if mode != CarryMode::Live
        || item.class == Class::Skipped
        || !merged_in_the_batch(was, began_at)
    {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    keep_worker(item, was);
    true
}

/// Whether `was` is `done` on a merge of this batch: a [`MERGED`], [`MERGED_SHOWN`],
/// [`MERGED_ON_GITHUB`] or [`CHERRY_PICK_MERGED`] line at or after `began_at`.
fn merged_in_the_batch(was: &Item, began_at: Option<u64>) -> bool {
    was.class == Class::Done
        && [MERGED, MERGED_SHOWN, MERGED_ON_GITHUB, CHERRY_PICK_MERGED]
            .iter()
            .any(|line| was.has_line_since(line, began_at))
}

/// The user's skip of `was` over the fresh `item` ([`CarryMode::Live`] only, C1): true when
/// [`skipped_by_the_owner`] in `live`'s Run and the row is not `done` or `skipped`.
fn keep_owner_skip(item: &mut Item, was: &Item, live: &HudState, mode: CarryMode) -> bool {
    let began_at = live.workspace.began_at();
    if mode != CarryMode::Live
        || !skipped_by_the_owner(was, began_at)
        || matches!(item.class, Class::Done | Class::Skipped)
    {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    keep_worker(item, was);
    true
}

/// Whether the user skipped `was` from the HUD in this Run (its `commands::OWNER_SKIP` line at
/// or after `began_at`) and it is still `skipped`: [`CarryMode::Live`] keeps it so over any row
/// but `done` or `skipped`, so the dispatch never starts it again (C1, Review Focus 3).
#[must_use]
fn skipped_by_the_owner(was: &Item, began_at: Option<u64>) -> bool {
    was.class == Class::Skipped && was.has_line_since(OWNER_SKIP, began_at)
}

/// The `next` of an Item the Run put On Hold until its blockers close (Plan 2C, Task 9),
/// before the blockers it names.
pub(crate) const ON_HOLD_UNTIL: &str = "On Hold until ";

/// Whether the Run itself blocked `was` (Plan 2C): `blocked` with its Worker ended
/// (`done` or `failed`: an Opus-ceiling `BLOCKED:`, "worker failed twice", a Research
/// session's `BLOCKED:`), or with `next` `follow::PR_CLOSED`
/// (its PR closed unmerged, Plan 3A), one that starts with [`ON_HOLD_UNTIL`] or
/// an On Hold proposal's write step (`hold::held_by_the_batch`). [`CarryMode::Live`] keeps such an
/// Item over a row that reads `todo`
/// or `resume` as [`keep_worker`] keeps a live one.
///
/// Precedence: a Worker with a taken-back branch start pending ([`waits_on_its_branch`]) is
/// never the Run's block: that start is the Run's work in flight, kept by
/// `keep_branch_start` on an `in-review` or `resume` row alone, where it runs once the dev
/// server is up; a `blocked` or `chained` row (or `todo`) drops it, as it drops any block
/// of the batch's. So the two rules never both hold, and a board's `blocked`, `chained`,
/// `done` or `skipped` drops either alike. A `blocked` Item with no Worker and no such line
/// (a start that failed) is not covered (the plan's ledger).
#[must_use]
pub(crate) fn blocked_by_the_batch(was: &Item) -> bool {
    let ended = was
        .worker
        .as_ref()
        .is_some_and(|worker| matches!(worker.state, WorkerState::Done | WorkerState::Failed));
    let line = was
        .next
        .as_deref()
        .is_some_and(|next| next == PR_CLOSED || held_by_the_batch(next));
    was.class == Class::Blocked
        && (ended || line || blocked_on_its_pr(was))
        && !waits_on_its_branch(was)
}

/// Whether the Run blocked `was` on its open PR (final review C1): a `pr` and a `next` its
/// own history names (the follow's `Step::Block` and a Worker's `BLOCKED:` write the reason
/// as both: checks still red, bot rounds stopped, a design that differs with no fix, a
/// refused push, no merge method). A board's `blocked` row writes its `why` as `next` and no
/// line, so it is never the Run's.
fn blocked_on_its_pr(was: &Item) -> bool {
    was.pr.is_some()
        && was
            .next
            .as_deref()
            .filter(|next| !next.is_empty())
            .is_some_and(|next| was.has_line_since(next, None))
}

/// Whether `was` holds the Worker the hold's Yes held (2C-U13), or is an Item the Run put
/// On Hold (`blocked` with `classBeforeHold`: an `in-review` one's ended Worker is never
/// `held`) that the board reads at the hold word (`blocked`, `chained`), and the board's
/// fresh row `item` does not end it (`done`, `skipped`): then `item` takes `was`'s rating,
/// its Worker, its PR and the Class it had at the Yes, so the continue Yes gives that Class
/// back and starts no second Worker beside an open PR. Over a `blocked` or `chained` row
/// the Class, `why` and `next` stay the board's; over any other (a held Worker's) the Run's
/// block stands too ([`keep_worker`]).
fn keep_held(item: &mut Item, was: &Item) -> bool {
    let held = was.worker.as_ref().is_some_and(|worker| worker.held);
    let put_on_hold = was.class == Class::Blocked
        && was.class_before_hold.is_some()
        && matches!(item.class, Class::Blocked | Class::Chained);
    if !(held || put_on_hold) || matches!(item.class, Class::Done | Class::Skipped) {
        return false;
    }
    if was.tier.is_some() {
        keep_rating(item, was);
    }
    if matches!(item.class, Class::Blocked | Class::Chained) {
        item.worker.clone_from(&was.worker);
        item.class_before_hold = was.class_before_hold;
        // The board's blocked row carries no PR: an in-review Worker's stays (Bug A).
        item.pr.clone_from(&was.pr);
        item.history.clone_from(&was.history);
    } else {
        keep_worker(item, was);
    }
    true
}

/// `item` (a board's fresh `in-review` or `resume` row) takes the taken-back branch start of
/// `was` ([`waits_on_its_branch`]): its Worker, with the start pending, and `next` (why it
/// waits). The row's Class and PR stand.
fn keep_branch_start(item: &mut Item, was: &Item) {
    item.worker.clone_from(&was.worker);
    item.next.clone_from(&was.next);
}

/// `item` (a board's fresh row) takes what a live Worker's Item `was` holds beyond its
/// rating: the Run's Class (its Worker started from `todo`; a board that reads In Progress
/// does not make it `resume`), the Worker, the PR, `next` and the history. The board's own
/// fields (title, links to the issue, fields) stay the fresh row's.
pub(super) fn keep_worker(item: &mut Item, was: &Item) {
    item.route.clone_from(&was.route);
    item.plan.clone_from(&was.plan);
    keep_step(item, was);
    item.checked_ignored.clone_from(&was.checked_ignored);
    item.changed_paths.clone_from(&was.changed_paths);
    item.qa_decision.clone_from(&was.qa_decision);
    item.class = was.class;
    item.class_before_hold = was.class_before_hold;
    item.cherry_pick_of = was.cherry_pick_of;
    item.merged_head.clone_from(&was.merged_head);
    item.worker.clone_from(&was.worker);
    item.pr.clone_from(&was.pr);
    item.next.clone_from(&was.next);
    item.history.clone_from(&was.history);
}

/// One [`Work::Rate`] per `todo`, `resume` or `in-review` Item without a `tier`, not
/// `parked` and with no live Worker (one adopted without a Tier is not rated), in dispatch
/// order. A `req-<k>` Item is rated as a request, its title the text.
#[must_use]
pub(crate) fn to_rate(state: &HudState, parked: &BTreeSet<ItemId>) -> Vec<Work> {
    state
        .items
        .iter()
        .filter(|(id, item)| wants_a_rating(item) && !parked.contains(*id))
        .filter_map(|(id, item)| {
            Some(Work::Rate {
                item: id.clone(),
                subject: subject_of(item)?,
            })
        })
        .collect()
}

/// Whether `item` is one [`to_rate`] rates, the parked set aside: `todo`, `resume` or
/// `in-review`, with no `tier`, no live Worker, not waiting for its clone (P5-R38), and no
/// review item.
fn wants_a_rating(item: &Item) -> bool {
    // No token before Start: a review item is never rated (the Review desk's anti-goal 6).
    !super::review_items::is_review_item(item)
        && item.class.takes_a_rating()
        && item.tier.is_none()
        && !has_live_worker(item)
        // P5-R38: a rating needs the clone; the Item waits for it first.
        && !super::dispatch::waits_for_a_clone(item)
}

/// Whether Item `id`'s rating is in flight in `state` (Ruling R48, board 4.5's RATING…, the
/// snapshot's `itemViews[id].ratingInFlight`), derived from the engine's state alone: a group
/// follows the Item (`batch_view::focus_of_item`: its batch is open, or it is loose), it is one
/// [`to_rate`] rates, a rating can be made of it, and nothing holds its rating: not `parked`
/// (an answer it awaits), not under its batch's unanswered or Not now rate card (`rate_held`,
/// the groups whose ratings wait for their card, `start_card::rate_cards_waiting`), not held by the
/// pause or the usage hold, nor for a later wave of its batch (issue #13, `rating_pace`). A
/// failed rating leaves it `blocked`, so not in flight.
#[must_use]
pub(crate) fn rating_in_flight(
    state: &HudState,
    parked: &BTreeSet<ItemId>,
    rate_held: &[super::batch_view::Focus],
    id: &ItemId,
) -> bool {
    let Some(item) = state.items.get(id) else {
        return false;
    };
    let Some(focus) = super::batch_view::focus_of_item(state, item) else {
        return false;
    };
    let its_rating = |work: &Work| matches!(work, Work::Rate { item, .. } if item == id);
    let held = state.workspace.usage_held.held.iter().any(its_rating)
        || state
            .workspace
            .paused
            .as_ref()
            .is_some_and(|paused| paused.held.iter().any(its_rating));
    // Issue #13: a batch's rating held for a later wave waits (`rating_pace`).
    let paced = match &focus {
        super::batch_view::Focus::Batch(batch) => state
            .workspace
            .batches
            .get(batch)
            .is_some_and(|batch| batch.pace.held.contains(id)),
        super::batch_view::Focus::Loose => false,
    };
    wants_a_rating(item)
        && subject_of(item).is_some()
        && !parked.contains(id)
        && !held
        && !rate_held.contains(&focus)
        && !paced
}

/// What an Item is rated on: its issue, or a request's text; none for an Item that is
/// neither (a draft on the board, or a text `n` that is no `req-<k>`).
fn subject_of(item: &Item) -> Option<RatingSubject> {
    let repo = item.repo_name()?;
    match &item.n {
        // Through `issue_key`, the one seam: a review item's number is a PR's.
        ItemNumber::Int(_) => item.issue_key().map(RatingSubject::Issue),
        ItemNumber::Text(_) => Some(RatingSubject::Request {
            repo,
            number: RequestNumber::of(&item.n)?,
            text: item.request_words()?,
        }),
    }
}

/// Items, ratings and states for the tests of the Run's rules.
#[cfg(test)]
pub(crate) mod examples {
    use indexmap::IndexMap;
    use serde_json::{Value, json};

    use crate::domain::{HudState, Item, ItemId, Question, QuestionId, Rating, TextHash};

    /// A text hash.
    pub(crate) fn hash(text: &str) -> TextHash {
        serde_json::from_value(json!(text)).unwrap()
    }

    /// An unrated board Item `<repo>#<n>` of `class`.
    pub(crate) fn item(repo: &str, n: u32, class: &str) -> Item {
        serde_json::from_value(json!({
            "n": n, "repo": repo, "title": format!("Issue {n}"), "source": "board",
            "class": class, "worker": null, "pr": null, "history": {}
        }))
        .unwrap()
    }

    /// A request-born Item `<repo>#req-<k>`, unrated.
    pub(crate) fn request(repo: &str, k: u32, title: &str) -> Item {
        serde_json::from_value(json!({
            "n": format!("req-{k}"), "repo": repo, "title": title, "source": "hud",
            "class": "todo", "worker": null, "pr": null, "history": {}
        }))
        .unwrap()
    }

    /// The rater's object for Item `n`: `tier`, `track`, `design`, and one Question.
    pub(crate) fn rating(n: u32, tier: &str, track: &str, design: &str) -> Rating {
        serde_json::from_value(json!({
            "n": n, "issueType": "Feature", "tier": tier, "tierReason": "two files",
            "track": track, "trackReason": "the usual way", "copilot": false,
            "design": design, "designRef": "", "tldr": "What the issue asks.",
            "links": [], "questions": [{"question": "Which column first?",
                "recommended": "Name", "evidence": "src/list.ts:4", "options": ["Name", "Date"]}],
            "cherryPick": "", "dependsOn": [], "resumeBranch": ""
        }))
        .unwrap()
    }

    /// `item` as the rating's entry left it: rated at `tier` and `track`, with `hash`.
    pub(crate) fn rated(mut item: Item, tier: &str, track: &str, hash: Option<&str>) -> Item {
        let n = match item.n {
            crate::domain::ItemNumber::Int(n) => n,
            crate::domain::ItemNumber::Text(_) => 0,
        };
        item.item_type = Some("Feature".to_owned());
        item.tier = Some(tier.parse().unwrap());
        // P4 (D5): the hand-off track is the Research flow.
        if track == "hand-off" {
            item.flow = Some(crate::domain::FlowId::research());
        }
        item.tldr = Some("What the issue asks.".to_owned());
        item.rated_at = Some(crate::domain::Timestamp::new("2026-11-01T11:00:00.000Z").unwrap());
        item.rated_hash = hash.map(self::hash);
        item.rating = Some(rating(n, tier, track, "none"));
        item.history
            .insert(1_793_530_800_000, format!("rated {tier}, track {track}"));
        item
    }

    /// A `choice` about `item`, or a Run question without one.
    pub(crate) fn question(item: Option<&str>) -> Question {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice.json"
        ))
        .unwrap();
        value["item"] = json!(item);
        if item.is_none() {
            value["repo"] = json!("");
        }
        serde_json::from_value(value).unwrap()
    }

    /// A state of `items` and `questions`, without a Run, the repositories the tests name
    /// confirmed (`setup_card::examples::confirm_all`): their Items may start.
    pub(crate) fn state(items: Vec<(&str, Item)>, questions: Vec<(&str, Question)>) -> HudState {
        let mut state = HudState {
            workspace: crate::domain::Workspace::default(),
            items: items
                .into_iter()
                .map(|(id, item)| (ItemId::new(id).unwrap(), item))
                .collect::<IndexMap<_, _>>(),
            questions: questions
                .into_iter()
                .map(|(id, question)| (QuestionId::new(id).unwrap(), question))
                .collect(),
            repos: std::collections::BTreeMap::new(),
            session_logs: Vec::new(),
            flow_files: std::collections::BTreeMap::new(),
            seeded: None,
        };
        crate::domain::setup_card::examples::confirm_all(&mut state);
        state
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::examples::{hash, item, question, rated, request, state};
    use super::{
        CarryMode, OWNER_SKIP, carry, keep_worker, merged_in_the_batch, skipped_by_the_owner,
        subject_of, to_rate,
    };
    use crate::domain::examples::{at, cell, item_id};
    use crate::domain::flow_step::FlowStep;
    use crate::domain::follow::{MERGED, MERGED_SHOWN};
    use crate::domain::item::Pr;
    use crate::domain::pr_merge::CHERRY_PICK_MERGED;
    use crate::domain::repo_settings::RepoSettings;
    use crate::domain::request::RequestNumber;
    use crate::domain::routing::{Route, Trigger};
    use crate::domain::rules::{RatingSubject, Work};
    use crate::domain::worker::Role;
    use crate::domain::{
        Class, HudState, IssueKey, Item, ItemId, QuestionId, RepoName, TextHash, Tier, Worker,
        WorkerState,
    };

    /// A review item's `n` is a PR's number (the Review desk): it is never rated as an issue,
    /// so no token goes to it through the rating before its Start.
    #[test]
    fn a_review_item_has_no_rating_subject() {
        let mut review = item("acme/api", 482, "in-review");
        review.requested_review = Some(
            serde_json::from_value(serde_json::json!({"author": "dependabot[bot]",
                "authorIsBot": true, "createdAt": "2026-12-06T08:12:00.000Z",
                "head": "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5", "base": "main",
                "draft": false}))
            .unwrap(),
        );
        assert_eq!(subject_of(&review), None);
    }

    /// A review item of `acme/api` 482 at `class`, with the user's comment as its verdict.
    fn review_item(class: &str) -> Item {
        let mut review = item("acme/api", 482, class);
        review.requested_review = Some(
            serde_json::from_value(serde_json::json!({"author": "teammate-a",
                "authorIsBot": false, "createdAt": "2026-12-06T08:12:00.000Z",
                "head": "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5", "base": "main",
                "draft": false, "verdict": {"event": "comment",
                "commit": "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5",
                "at": "2026-12-06T09:00:00.000Z"}}))
            .unwrap(),
        );
        review
    }

    /// A PR a closed Reviews batch skipped ("batch closed") and a new Reviews batch lists is in
    /// review again: the new batch takes its row's Class and `next`, and the item keeps its
    /// review, the user's verdict too. Read again in the same batch, an ended item stays
    /// ended.
    #[test]
    fn a_review_item_a_closed_batch_skipped_is_in_review_in_a_new_batch() {
        let mut skipped = review_item("skipped");
        skipped.next = Some("batch closed".to_owned());
        let live = state(vec![("acme-api-482", skipped.clone())], vec![]);
        let fresh = || {
            let mut row = review_item("in-review");
            row.requested_review.as_mut().unwrap().verdict = None;
            state(vec![("acme-api-482", row)], vec![])
        };
        let carried = |mode| {
            carry(
                fresh(),
                &live,
                &hashes(&[]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            )
            .items[&item_id("acme-api-482")]
                .clone()
        };

        let again = carried(CarryMode::NewBatch);
        assert_eq!(again.class, Class::InReview);
        assert_eq!(again.next, None);
        assert_eq!(
            again.requested_review.as_ref().unwrap().verdict,
            skipped.requested_review.as_ref().unwrap().verdict
        );

        let same = carried(CarryMode::Live);
        assert_eq!(same.class, Class::Skipped);
        assert_eq!(same.next.as_deref(), Some("batch closed"));
    }

    /// A Worker in `state`, as the engine stores one it started.
    fn worker(state: WorkerState) -> Worker {
        serde_json::from_value(serde_json::json!({
            "state": state, "port": null, "id": "a1b2c3", "sessionId": "5f0e-41aa",
            "host": "local"
        }))
        .unwrap()
    }

    /// Item 7, rated with `h1`, Todo, with a Worker in `state`, its `next` and a line of the
    /// Worker's own.
    fn with_worker(state: WorkerState) -> Item {
        let mut live = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            Some("h1"),
        );
        live.worker = Some(worker(state));
        live.next = Some("works on it".to_owned());
        live.history
            .insert(1_793_534_400_000, "started gh-7".to_owned());
        live
    }

    fn hashes(entries: &[(&str, &str)]) -> BTreeMap<ItemId, TextHash> {
        entries
            .iter()
            .map(|(item, text)| (item_id(item), hash(text)))
            .collect()
    }

    fn question_ids(state: &HudState) -> Vec<&str> {
        state.questions.keys().map(QuestionId::as_str).collect()
    }

    fn tier_of(state: &HudState, item: &str) -> Option<Tier> {
        state.items[&item_id(item)].tier
    }

    /// P3 Task 8 (fix round 1, M8): a request's issue draft, a Question of no Item, waits for
    /// the user whatever the board read, in both modes.
    #[test]
    fn an_open_issue_draft_is_kept_in_both_modes() {
        let draft: crate::domain::Question =
            serde_json::from_value(serde_json::json!({"kind": "draft",
            "item": null, "request": "1793534400000-request-r1", "repo": "acme/demo",
            "title": "Export as CSV", "body": "Users want a CSV.", "doneWhen": [],
            "askedAt": "2026-11-01T12:00:00.000Z"}))
            .unwrap();
        let live = state(
            vec![("acme-demo-7", item("acme/demo", 7, "todo"))],
            vec![
                ("1793534400000-request-r1-draft", draft.clone()),
                ("run-1", question(None)),
            ],
        );
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let id = QuestionId::new("1793534400000-request-r1-draft").unwrap();
            assert_eq!(kept.questions.get(&id), Some(&draft), "{mode:?}");
        }
    }

    /// The connected repositories and their Setups outlive a Run: a new Run's state and the
    /// same Run's state read again both keep them, whatever the board read.
    #[test]
    fn the_connected_repositories_are_kept_in_both_modes() {
        let mut live = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        live.repos = serde_json::from_value(serde_json::json!({"acme/demo": {
            "state": "confirmed", "proposal": null,
            "connectedAt": "2026-11-18T09:00:00.000Z"}}))
        .unwrap();
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let fresh = state(vec![("acme-demo-8", item("acme/demo", 8, "todo"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            assert_eq!(kept.repos, live.repos, "{mode:?}");
        }
    }

    #[test]
    fn a_rating_with_the_same_text_hash_carries_over_with_its_questions() {
        let live = state(
            vec![(
                "acme-demo-7",
                rated(
                    item("acme/demo", 7, "todo"),
                    "sonnet/high",
                    "standard",
                    Some("h1"),
                ),
            )],
            vec![("acme-demo-7-1", question(Some("acme-demo-7")))],
        );
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h1")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(
            kept.items[&item_id("acme-demo-7")],
            live.items[&item_id("acme-demo-7")]
        );
        assert_eq!(question_ids(&kept), ["acme-demo-7-1"]);

        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let changed = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h2")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(tier_of(&changed, "acme-demo-7"), None, "the text changed");
        assert!(changed.items[&item_id("acme-demo-7")].history.is_empty());
        assert_eq!(question_ids(&changed), Vec::<&str>::new());
    }

    /// A route rated `c3/high` whose older store's ceiling card granted `c4/high`: started within
    /// the ceiling (issue #108), granted, not counted.
    fn granted_route() -> Route {
        let bounds = RepoSettings::defaults().bounds();
        let mut route = Route::new(cell("c3/high"), &bounds);
        route.stored_offer(cell("c4/high"), Trigger::Blocked, "stuck", "its last words");
        route.stored_grant();
        route.start_made(&bounds, &at("2026-11-01T12:00:00.000Z"));
        route.start_landed();
        route
    }

    /// Task 6b (spec §8.6): the carry keeps `item.route` wherever it keeps the Worker or the
    /// rating, in both modes: a live Worker's route goes on whole; an unchanged rating's too in
    /// the same Run.
    #[test]
    fn the_carry_keeps_the_route_in_both_modes() {
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let mut live_item = with_worker(WorkerState::Working);
            live_item.route = Some(granted_route());
            let live = state(vec![("acme-demo-7", live_item)], vec![]);
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            assert_eq!(
                kept.items[&item_id("acme-demo-7")].route,
                Some(granted_route()),
                "a live Worker's route, {mode:?}"
            );
        }
        let mut was = rated(
            item("acme/demo", 7, "todo"),
            "c3/high",
            "standard",
            Some("h1"),
        );
        was.route = Some(granted_route());
        let live = state(vec![("acme-demo-7", was)], vec![]);
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h1")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(
            kept.items[&item_id("acme-demo-7")].route,
            Some(granted_route()),
            "the same Run, the rating kept"
        );
    }

    /// Ruling R46: a board read keeps the ignored files the last checks run found, with a live
    /// Worker and with the rating, as it keeps the step; the clean up after the merge reads
    /// them.
    #[test]
    fn the_carry_keeps_the_ignored_files_of_the_checks() {
        use crate::domain::clean_up::IgnoredAtChecks;

        let found = || {
            Some(IgnoredAtChecks {
                worktree: "gh-7".to_owned(),
                agents: vec![".env.local".to_owned()],
                engines: vec![".eslintcache".to_owned()],
                unsure: false,
            })
        };
        let mut live_item = with_worker(WorkerState::Working);
        live_item.checked_ignored = found();
        let mut done_item = with_worker(WorkerState::Done);
        done_item.checked_ignored = found();
        for was in [live_item, done_item] {
            let live = state(vec![("acme-demo-7", was)], vec![]);
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                CarryMode::Live,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            assert_eq!(kept.items[&item_id("acme-demo-7")].checked_ignored, found());
        }
    }

    /// Task 7 (spec §4): the carry keeps `item.plan` with the rating and with a live Worker, in
    /// both modes; the same Run read again keeps a done planner's session too (a revise
    /// resumes it), even when the issue's text changed.
    #[test]
    fn the_carry_keeps_the_plan_in_both_modes() {
        use crate::domain::planner::WorkPlan;
        use crate::domain::worker::Role;

        let plan = || Some(WorkPlan::written("1. Add the filter.".to_owned(), None));
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let mut live_item = with_worker(WorkerState::Working);
            live_item.plan = plan();
            let live = state(vec![("acme-demo-7", live_item)], vec![]);
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            assert_eq!(
                kept.items[&item_id("acme-demo-7")].plan,
                plan(),
                "a live Worker's plan, {mode:?}"
            );

            let mut was = rated(
                item("acme/demo", 7, "todo"),
                "c3/high",
                "standard",
                Some("h1"),
            );
            was.plan = plan();
            let live = state(vec![("acme-demo-7", was)], vec![]);
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            assert_eq!(
                kept.items[&item_id("acme-demo-7")].plan,
                plan(),
                "the rating kept, {mode:?}"
            );
        }

        // The same Run, the issue's text changed: the planner `done` with its session stays.
        let mut was = rated(
            item("acme/demo", 7, "todo"),
            "c3/high",
            "standard",
            Some("h1"),
        );
        was.plan = plan();
        was.worker = Some(Worker {
            role: Some(Role::Plan),
            session_id: Some("s-plan".to_owned()),
            ..Worker::new(WorkerState::Done, None)
        });
        let live = state(vec![("acme-demo-7", was.clone())], vec![]);
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h2")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let item = &kept.items[&item_id("acme-demo-7")];
        assert_eq!((&item.plan, &item.worker), (&was.plan, &was.worker));
    }

    /// Task 7's fix round 2: a new Run carries the plan with no resume of the Run before in
    /// flight (`resumeWorking`, `resumeLandedAt` cleared); the same Run read again keeps them.
    #[test]
    fn a_new_run_clears_the_planners_resume_marks() {
        use crate::domain::planner::WorkPlan;

        let mut marked = WorkPlan::written("1. Add the filter.".to_owned(), None);
        marked.resume_working = true;
        marked.resume_landed_at = Some(at("2026-11-01T12:00:00.000Z"));
        for (mode, kept) in [(CarryMode::NewBatch, false), (CarryMode::Live, true)] {
            let mut was = rated(
                item("acme/demo", 7, "todo"),
                "c3/high",
                "standard",
                Some("h1"),
            );
            was.plan = Some(marked.clone());
            let live = state(vec![("acme-demo-7", was)], vec![]);
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
            let carried = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let plan = carried.items[&item_id("acme-demo-7")].plan.clone().unwrap();
            assert_eq!(
                (plan.resume_working, plan.resume_landed_at.is_some()),
                (kept, kept),
                "{mode:?}"
            );
        }
    }

    /// Task 6b (spec §8.6, `Route::new_run`): a new Run whose Item has no live Worker keeps the
    /// rated cell (and the PR's spent fix escalation) and drops the grant, the count and the
    /// rest: the Item runs on its rated cell clamped with the settings now.
    #[test]
    fn a_new_run_drops_a_grant() {
        let mut was = rated(
            item("acme/demo", 7, "todo"),
            "c3/high",
            "standard",
            Some("h1"),
        );
        was.route = Some(granted_route());
        was.tier = Some(cell("c4/high"));
        let live = state(vec![("acme-demo-7", was)], vec![]);
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);

        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h1")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );

        let item = &kept.items[&item_id("acme-demo-7")];
        let route = item.route.as_ref().unwrap();
        assert_eq!(
            (
                route.rated(),
                route.current(),
                route.granted(),
                route.escalations()
            ),
            (cell("c3/high"), cell("c3/high"), None, 0)
        );
        assert_eq!(item.tier, Some(cell("c3/high")));
    }

    /// Task 4a: an Item whose stored Tier word reads as none (neither a cell nor an old word) is
    /// rated again, in a new Run and in the same Run, though its text did not change; an old
    /// word's Item keeps its rating as its cell and is not.
    #[test]
    fn an_item_whose_stored_tier_word_reads_as_none_is_rated_again() {
        let stored = |word: &str| -> Item {
            let mut value = serde_json::to_value(rated(
                item("acme/demo", 7, "todo"),
                "c2/high",
                "standard",
                Some("h1"),
            ))
            .unwrap();
            value["tier"] = word.into();
            value["rating"]["tier"] = word.into();
            serde_json::from_value(value).unwrap()
        };
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            for (word, kept_tier) in [("fable/max", None), ("sonnet/high", Some(cell("c2/high")))] {
                let live = state(vec![("acme-demo-7", stored(word))], vec![]);
                let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
                let kept = carry(
                    fresh,
                    &live,
                    &hashes(&[("acme-demo-7", "h1")]),
                    &BTreeSet::new(),
                    &BTreeMap::new(),
                    mode,
                    &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
                );
                assert_eq!(tier_of(&kept, "acme-demo-7"), kept_tier, "{word} {mode:?}");
                let rated_again: Vec<Work> = to_rate(&kept, &BTreeSet::new());
                assert_eq!(
                    rated_again.len(),
                    usize::from(kept_tier.is_none()),
                    "{word} {mode:?}"
                );
            }
        }
    }

    /// 3A-U1: a `cherry-pick` Item keeps its Class, Worker, PR and `cherryPickOf` over the
    /// board's `done` row (its issue closed by the merge), in a new Run as in the same Run.
    #[test]
    fn a_cherry_pick_item_keeps_its_class_over_a_done_row_in_a_new_run() {
        let mut picking = rated(
            item("acme/demo", 7, "cherry-pick"),
            "sonnet/high",
            "standard",
            Some("h1"),
        );
        picking.cherry_pick_of = Some(31);
        picking.worker = Some(worker(WorkerState::Done));
        picking.pr = Some(crate::domain::item::Pr::opened(38));
        let live = state(vec![("acme-demo-7", picking)], vec![]);
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "done"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h2")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let it = &kept.items[&item_id("acme-demo-7")];
            assert_eq!(it.class, Class::CherryPick, "{mode:?}");
            assert_eq!(it.cherry_pick_of, Some(31), "{mode:?}");
            assert_eq!(it.pr.as_ref().map(|pr| pr.number), Some(38), "{mode:?}");
            assert_eq!(
                it.worker,
                live.items[&item_id("acme-demo-7")].worker,
                "{mode:?}"
            );
            assert_eq!(it.tier, Some(cell("c2/high")), "not rated again");
        }
    }

    /// A `blocked` cherry-pick (held start, `BLOCKED:`, failed Worker; no PR) stays over the
    /// `done` row the merge's closed issue reads, with its `cherryPickOf`.
    #[test]
    fn a_blocked_cherry_pick_item_stays_over_a_done_row() {
        let mut picking = rated(
            item("acme/demo", 7, "blocked"),
            "sonnet/high",
            "standard",
            Some("h1"),
        );
        picking.cherry_pick_of = Some(31);
        picking.worker = Some(worker(WorkerState::Failed));
        let live = state(vec![("acme-demo-7", picking)], vec![]);
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "done"))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h2")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let it = &kept.items[&item_id("acme-demo-7")];
            assert_eq!(it.class, Class::Blocked, "{mode:?}");
            assert_eq!(it.cherry_pick_of, Some(31), "{mode:?}");
            assert!(it.pr.is_none(), "{mode:?}");
            assert_eq!(it.tier, Some(cell("c2/high")), "{mode:?}");
        }
    }

    /// Issue #14: a parked Item gets no rating until the user replies, so a changed text
    /// neither un-carries its rating nor drops its Questions (which keep it parked); an
    /// unrated parked Item keeps its Questions too.
    #[test]
    fn a_parked_item_keeps_its_rating_and_questions_whatever_its_text() {
        let live = state(
            vec![
                (
                    "acme-demo-7",
                    rated(
                        item("acme/demo", 7, "todo"),
                        "sonnet/high",
                        "standard",
                        Some("h1"),
                    ),
                ),
                ("acme-demo-13", item("acme/demo", 13, "blocked")),
            ],
            vec![
                ("acme-demo-7-1", question(Some("acme-demo-7"))),
                ("acme-demo-13-1", question(Some("acme-demo-13"))),
            ],
        );
        let parked = BTreeSet::from([item_id("acme-demo-7"), item_id("acme-demo-13")]);
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            let fresh = state(
                vec![
                    ("acme-demo-7", item("acme/demo", 7, "blocked")),
                    ("acme-demo-13", item("acme/demo", 13, "blocked")),
                ],
                vec![],
            );
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h2")]),
                &parked,
                &BTreeMap::new(),
                mode,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            assert_eq!(
                tier_of(&kept, "acme-demo-7"),
                Some(cell("c2/high")),
                "{mode:?}"
            );
            assert_eq!(
                kept.items[&item_id("acme-demo-7")].class,
                crate::domain::Class::Blocked,
                "the board's Class"
            );
            assert_eq!(
                question_ids(&kept),
                ["acme-demo-13-1", "acme-demo-7-1"],
                "{mode:?}"
            );
        }
    }

    #[test]
    fn a_started_item_keeps_its_rating_whatever_its_text() {
        let live = state(
            vec![
                (
                    "acme-demo-7",
                    rated(
                        item("acme/demo", 7, "todo"),
                        "opus/medium",
                        "standard",
                        Some("h1"),
                    ),
                ),
                (
                    "acme-demo-8",
                    rated(
                        item("acme/demo", 8, "todo"),
                        "sonnet/medium",
                        "standard",
                        None,
                    ),
                ),
            ],
            vec![],
        );
        let fresh = state(
            vec![
                ("acme-demo-7", item("acme/demo", 7, "in-review")),
                ("acme-demo-8", item("acme/demo", 8, "resume")),
            ],
            vec![],
        );
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h2")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(tier_of(&kept, "acme-demo-7"), Some(cell("c3/medium")));
        assert_eq!(tier_of(&kept, "acme-demo-8"), Some(cell("c2/medium")));
        assert_eq!(
            kept.items[&item_id("acme-demo-7")].class,
            crate::domain::Class::InReview,
            "the Class is the board's"
        );
    }

    /// Review Focus 3: a board that reads In Progress (`resume`) and a changed text, while the
    /// Item's Worker lives, leave the Item as the Run had it: its Class, Worker, rating and
    /// Questions, in both modes.
    #[test]
    fn an_item_with_a_live_worker_keeps_class_worker_and_questions_across_a_board_read() {
        for state_of_worker in [WorkerState::Working, WorkerState::Blocked] {
            for mode in [CarryMode::NewBatch, CarryMode::Live] {
                let live = state(
                    vec![("acme-demo-7", with_worker(state_of_worker))],
                    vec![("acme-demo-7-1", question(Some("acme-demo-7")))],
                );
                let fresh = state(
                    vec![("acme-demo-7", item("acme/demo", 7, "resume"))],
                    vec![],
                );
                let kept = carry(
                    fresh,
                    &live,
                    &hashes(&[("acme-demo-7", "h2")]),
                    &BTreeSet::new(),
                    &BTreeMap::new(),
                    mode,
                    &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
                );
                assert_eq!(
                    kept.items[&item_id("acme-demo-7")],
                    live.items[&item_id("acme-demo-7")],
                    "{state_of_worker:?} {mode:?}"
                );
                assert_eq!(question_ids(&kept), ["acme-demo-7-1"], "{mode:?}");
            }
        }
    }

    /// An ended Worker (`done`, `failed`) is no live one: the board's Class wins.
    #[test]
    fn an_item_whose_worker_ended_takes_the_boards_class() {
        for ended in [WorkerState::Done, WorkerState::Failed] {
            let live = state(vec![("acme-demo-7", with_worker(ended))], vec![]);
            let fresh = state(
                vec![("acme-demo-7", item("acme/demo", 7, "resume"))],
                vec![],
            );
            let kept = carry(
                fresh,
                &live,
                &BTreeMap::new(),
                &BTreeSet::new(),
                &BTreeMap::new(),
                CarryMode::Live,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let item = &kept.items[&item_id("acme-demo-7")];
            assert_eq!(item.class, Class::Resume, "{ended:?}");
            assert_eq!(item.worker, None, "{ended:?}");
        }
    }

    /// Plan 2B real try (Bug A): the same Run read again keeps an Item in review with its
    /// Worker's PR over a board that does not show the PR yet (`todo`, `resume`); a board
    /// that reads it closed wins, and so does a new Run's.
    #[test]
    fn the_runs_pr_stands_over_a_board_that_does_not_show_it_yet() {
        let mut was = with_worker(WorkerState::Done);
        was.class = Class::InReview;
        was.pr = Some(
            serde_json::from_value(serde_json::json!({"number": 6, "review": null,
                "gates": ["na", "na", "na", "na"]}))
            .unwrap(),
        );
        let live = state(vec![("acme-demo-7", was.clone())], vec![]);
        // `blocked` is no close either (an unread issue, no clone, "blocked by #x"): the
        // open PR stands. Only `skipped` wins (review of Bug A); a `done` row waits for the PR read (Ruling 3A-P3).
        for (read, kept_it) in [
            ("todo", true),
            ("resume", true),
            ("blocked", true),
            ("done", true),
            ("skipped", false),
        ] {
            let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, read))], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                CarryMode::Live,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let item = &kept.items[&item_id("acme-demo-7")];
            if kept_it {
                assert_eq!(
                    (item.class, &item.worker, &item.pr, &item.next),
                    (Class::InReview, &was.worker, &was.pr, &was.next),
                    "{read}"
                );
            } else {
                assert!(item.worker.is_none() && item.pr.is_none(), "{read}");
            }
        }
        // A new Run takes the board's word: its todo starts the Item again.
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h1")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let item = &kept.items[&item_id("acme-demo-7")];
        assert_eq!((item.class, &item.pr), (Class::Todo, &None));
    }

    /// Ruling I-8: the mark of a start a Stop took back stays on a row that still wants a
    /// start, in both modes, and goes on a row the board reads `done` or `skipped`: reopened in
    /// a later Run, that Item's first start is no orphan bounded by the old Stop.
    #[test]
    fn a_stops_mark_goes_on_a_done_or_skipped_row() {
        let mut was = item("acme/demo", 7, "todo");
        was.start_taken_back_at = Some(5);
        let live = state(vec![("acme-demo-7", was)], vec![]);
        for mode in [CarryMode::NewBatch, CarryMode::Live] {
            for (read, mark) in [("todo", Some(5)), ("done", None), ("skipped", None)] {
                let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, read))], vec![]);
                let kept = carry(
                    fresh,
                    &live,
                    &hashes(&[]),
                    &BTreeSet::new(),
                    &BTreeMap::new(),
                    mode,
                    &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
                );
                assert_eq!(
                    kept.items[&item_id("acme-demo-7")].start_taken_back_at,
                    mark,
                    "{mode:?} {read}"
                );
            }
        }
    }

    /// Plan 2B ledger 4: the same Run read again keeps a message's branch start that a down
    /// dev server took back (a `failed` Worker, the start pending) and its `next` on a row
    /// that reads `resume` or `in-review`, under the row's Class and PR (one the board shows
    /// now is the Item's), and on a `todo` row with no PR, as `resume` (issue #30: an In
    /// Progress card with no PR reads `todo`). A `chained` row takes the board's word. A new Run
    /// keeps it too (Ruling I-8: a Stop takes a branch start back so; the message was taken,
    /// nothing else sends it).
    #[test]
    fn a_taken_back_branch_start_stays_under_the_boards_class_and_pr() {
        let mut was = with_worker(WorkerState::Failed);
        was.class = Class::Resume;
        was.next = Some("dev server did not start: exit 1".to_owned());
        was.worker = Some(
            serde_json::from_value(serde_json::json!({
                "state": "failed", "port": 4111, "pending": {"type": "restart", "start": {
                    "type": "branch", "branch": "fix/7", "text": "Rebase it on main.",
                    "doc": "1793534400500-message-m"}}}))
            .unwrap(),
        );
        let live = state(vec![("acme-demo-7", was.clone())], vec![]);
        let pr: crate::domain::item::Pr = serde_json::from_value(serde_json::json!({
            "number": 8, "review": null, "gates": ["na", "na", "na", "na"]}))
        .unwrap();
        for (read, board_pr, kept_it) in [
            ("resume", None, true),
            ("in-review", Some(pr.clone()), true),
            ("todo", None, true),
            ("chained", None, false),
        ] {
            let mut row = item("acme/demo", 7, read);
            row.pr.clone_from(&board_pr);
            let class = if read == "todo" {
                Class::Resume
            } else {
                row.class
            };
            let fresh = state(vec![("acme-demo-7", row)], vec![]);
            let kept = carry(
                fresh,
                &live,
                &hashes(&[("acme-demo-7", "h1")]),
                &BTreeSet::new(),
                &BTreeMap::new(),
                CarryMode::Live,
                &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
            );
            let item = &kept.items[&item_id("acme-demo-7")];
            assert_eq!(item.class, class, "{read}: the row's Class");
            assert_eq!(item.pr, board_pr, "{read}: the row's PR");
            if kept_it {
                assert_eq!(
                    (&item.worker, &item.next),
                    (&was.worker, &was.next),
                    "{read}"
                );
            } else {
                assert_eq!(item.worker, None, "{read}");
            }
        }
        let fresh = state(
            vec![("acme-demo-7", item("acme/demo", 7, "resume"))],
            vec![],
        );
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h1")]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(
            kept.items[&item_id("acme-demo-7")].worker,
            was.worker,
            "a new Run"
        );
    }

    /// Review of Bug A: an unrated Item (a row a new Run's board adopted, whose Worker
    /// printed `PR:` before any rating) in review with its Worker's PR keeps it too.
    #[test]
    fn an_unrated_items_pr_stands_over_a_board_that_does_not_show_it_yet() {
        let mut was = item("acme/demo", 7, "in-review");
        was.worker = Some(worker(WorkerState::Done));
        was.pr = Some(
            serde_json::from_value(serde_json::json!({"number": 6, "review": null,
                "gates": ["na", "na", "na", "na"]}))
            .unwrap(),
        );
        assert!(was.tier.is_none());
        let live = state(vec![("acme-demo-7", was.clone())], vec![]);
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let item = &kept.items[&item_id("acme-demo-7")];
        assert_eq!(
            (item.class, &item.worker, &item.pr),
            (Class::InReview, &was.worker, &was.pr)
        );
    }

    #[test]
    fn keep_worker_keeps_the_class_worker_pr_next_and_history() {
        let was = with_worker(WorkerState::Working);
        let mut fresh = item("acme/demo", 7, "resume");
        fresh.title = "Issue 7, edited".to_owned();
        keep_worker(&mut fresh, &was);
        assert_eq!(fresh.class, Class::Todo);
        assert_eq!(fresh.worker, was.worker);
        assert_eq!(fresh.pr, was.pr);
        assert_eq!(fresh.next, was.next);
        assert_eq!(fresh.history, was.history);
        assert_eq!(
            fresh.title, "Issue 7, edited",
            "the board's own fields stay the board's"
        );
    }

    /// The flow step (engine-only) goes where the Item's Worker goes: an Item whose live
    /// Worker is kept keeps its step, though its text changed.
    #[test]
    fn a_kept_worker_keeps_its_step() {
        let mut was = with_worker(WorkerState::Working);
        was.step = Some(FlowStep::Implement);
        let kept = carried(&was, "todo", "h2", CarryMode::Live);
        assert_eq!(kept.worker, was.worker, "the Worker is kept");
        assert_eq!(kept.step, Some(FlowStep::Implement));
        let mut fresh = item("acme/demo", 7, "todo");
        keep_worker(&mut fresh, &was);
        assert_eq!(fresh.step, Some(FlowStep::Implement));
    }

    /// An Item with no Worker whose rating the changed text drops keeps no step either.
    #[test]
    fn a_dropped_item_has_no_step() {
        let mut was = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            Some("h1"),
        );
        was.step = Some(FlowStep::Implement);
        let kept = carried(&was, "todo", "h2", CarryMode::Live);
        assert_eq!(kept.tier, None, "the changed text un-carries the rating");
        assert_eq!(kept.step, None);
    }

    /// A rating kept without a Worker (as `route` and `plan` are) keeps the step with it.
    #[test]
    fn a_kept_rating_keeps_its_step() {
        let mut was = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            Some("h1"),
        );
        was.step = Some(FlowStep::Claim);
        let kept = carried(&was, "todo", "h1", CarryMode::Live);
        assert_eq!(kept.tier, was.tier, "the rating is kept");
        assert_eq!(kept.step, Some(FlowStep::Claim));
    }

    #[test]
    fn an_item_with_a_live_worker_is_not_rated_again() {
        let mut adopted = item("acme/demo", 8, "todo");
        adopted.worker = Some(worker(WorkerState::Working));
        let mut blocked = item("acme/demo", 9, "todo");
        blocked.worker = Some(worker(WorkerState::Blocked));
        let mut ended = item("acme/demo", 10, "todo");
        ended.worker = Some(worker(WorkerState::Failed));
        let live = state(
            vec![
                ("acme-demo-8", adopted),
                ("acme-demo-9", blocked),
                ("acme-demo-10", ended),
            ],
            vec![],
        );
        let rated: Vec<ItemId> = to_rate(&live, &BTreeSet::new())
            .into_iter()
            .map(|work| match work {
                Work::Rate { item, .. } => item,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            rated,
            [item_id("acme-demo-10")],
            "only the Item whose Worker ended"
        );
    }

    #[test]
    fn a_rating_without_a_hash_is_not_carried() {
        let live = state(
            vec![(
                "acme-demo-7",
                rated(
                    item("acme/demo", 7, "todo"),
                    "sonnet/high",
                    "standard",
                    None,
                ),
            )],
            vec![("acme-demo-7-1", question(Some("acme-demo-7")))],
        );
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(tier_of(&kept, "acme-demo-7"), None);
        assert_eq!(question_ids(&kept), Vec::<&str>::new());
    }

    /// Ruling B-T4d: a new Run reads every rated Item's text (`Begin::rated`); one it could
    /// not read has no hash entry, and its rating is kept, so a failed read pays for no
    /// rating again.
    #[test]
    fn a_new_run_keeps_a_rating_whose_text_could_not_be_read() {
        let live = state(
            vec![(
                "acme-demo-7",
                rated(
                    item("acme/demo", 7, "todo"),
                    "sonnet/high",
                    "standard",
                    Some("h1"),
                ),
            )],
            vec![("acme-demo-7-1", question(Some("acme-demo-7")))],
        );
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(
            kept.items[&item_id("acme-demo-7")],
            live.items[&item_id("acme-demo-7")]
        );
        assert_eq!(question_ids(&kept), ["acme-demo-7-1"]);
        assert!(
            to_rate(&kept, &BTreeSet::new()).is_empty(),
            "nothing to rate again"
        );
    }

    #[test]
    fn in_live_mode_an_item_that_was_not_read_keeps_its_rating() {
        let live = state(
            vec![(
                "acme-demo-7",
                rated(
                    item("acme/demo", 7, "todo"),
                    "sonnet/high",
                    "standard",
                    Some("h1"),
                ),
            )],
            vec![],
        );
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(tier_of(&kept, "acme-demo-7"), Some(cell("c2/high")));
    }

    /// D7: a poll's re-read whose text changed un-carries the rating; the Item's unanswered
    /// rating Questions go, its answered ones and its continue confirm stay.
    #[test]
    fn in_live_mode_an_uncarried_item_loses_only_its_unanswered_rating_choices() {
        let mut live = state(
            vec![(
                "acme-demo-7",
                rated(
                    item("acme/demo", 7, "todo"),
                    "sonnet/high",
                    "standard",
                    Some("h1"),
                ),
            )],
            vec![
                ("acme-demo-7-1", question(Some("acme-demo-7"))),
                ("acme-demo-7-2", question(Some("acme-demo-7"))),
            ],
        );
        let continue_confirm: crate::domain::Question = serde_json::from_value(serde_json::json!({
            "kind": "confirm", "item": "acme-demo-7", "question": "Continue #7?",
            "recommended": null, "evidence": crate::domain::board::HELD_BLOCKERS_CLOSED,
            "options": ["Yes", "No"], "draft": null, "askedAt": "2026-11-01T11:00:00Z"
        }))
        .unwrap();
        live.questions
            .insert(QuestionId::new("acme-demo-7-3").unwrap(), continue_confirm);
        let answered: crate::domain::InboxDoc = serde_json::from_value(serde_json::json!({
            "kind": "answer", "question": "acme-demo-7-1",
            "questionAskedAt": live.questions[&QuestionId::new("acme-demo-7-1").unwrap()].asked_at(),
            "answer": "Name", "attachments": [], "at": "2026-11-01T11:30:00Z",
            "doneAt": "2026-11-01T11:30:01Z", "note": null
        }))
        .unwrap();
        let inbox = BTreeMap::from([(
            crate::domain::InboxId::new("1793530200000-answer-a").unwrap(),
            answered,
        )]);
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);

        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", "h2")]),
            &BTreeSet::new(),
            &inbox,
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );

        assert_eq!(tier_of(&kept, "acme-demo-7"), None, "rated again");
        assert_eq!(question_ids(&kept), ["acme-demo-7-1", "acme-demo-7-3"]);
        let unchanged = carry(
            state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]),
            &live,
            &hashes(&[("acme-demo-7", "h1")]),
            &BTreeSet::new(),
            &inbox,
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        assert_eq!(
            question_ids(&unchanged),
            ["acme-demo-7-1", "acme-demo-7-2", "acme-demo-7-3"],
            "a carried rating keeps every Question"
        );
    }

    #[test]
    fn in_live_mode_the_gate_and_a_request_item_stay() {
        let live = state(
            vec![
                ("acme-demo-7", item("acme/demo", 7, "todo")),
                (
                    "acme-demo-req-1",
                    request("acme/demo", 1, "Add a duration column"),
                ),
                ("acme-demo-9", item("acme/demo", 9, "todo")),
            ],
            vec![
                ("run-1", question(None)),
                ("acme-demo-req-1-1", question(Some("acme-demo-req-1"))),
                ("acme-demo-7-1", question(Some("acme-demo-7"))),
                ("acme-demo-9-1", question(Some("acme-demo-9"))),
            ],
        );
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::Live,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let ids: Vec<&str> = kept.items.keys().map(ItemId::as_str).collect();
        assert_eq!(ids, ["acme-demo-7", "acme-demo-req-1"]);
        assert_eq!(
            kept.items[&item_id("acme-demo-req-1")],
            live.items[&item_id("acme-demo-req-1")]
        );
        assert_eq!(
            question_ids(&kept),
            [
                "acme-demo-7-1",
                "acme-demo-9-1",
                "acme-demo-req-1-1",
                "run-1"
            ],
            "an Item no row names keeps its Questions here: `end_gone` keeps the Item unless \
             it left, and drops a gone Item's Questions (Ruling B-F6)"
        );
    }

    #[test]
    fn a_new_run_drops_the_request_items_and_the_run_questions() {
        let live = state(
            vec![
                (
                    "acme-demo-7",
                    rated(
                        item("acme/demo", 7, "todo"),
                        "sonnet/high",
                        "standard",
                        Some("h1"),
                    ),
                ),
                (
                    "acme-demo-req-1",
                    request("acme/demo", 1, "Add a duration column"),
                ),
            ],
            vec![
                ("run-1", question(None)),
                ("acme-demo-req-1-1", question(Some("acme-demo-req-1"))),
                ("acme-demo-7-1", question(Some("acme-demo-7"))),
            ],
        );
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, "todo"))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let ids: Vec<&str> = kept.items.keys().map(ItemId::as_str).collect();
        assert_eq!(ids, ["acme-demo-7"]);
        assert_eq!(question_ids(&kept), ["acme-demo-7-1"]);
    }

    #[test]
    fn each_unrated_open_item_is_rated_in_order_and_a_request_on_its_text() {
        // A text `n` that is no `req-<k>` is no request: not rated, never its whole id.
        let mut not_a_request_number = request("acme/demo", 1, "Odd");
        not_a_request_number.n = crate::domain::ItemNumber::Text("req-x".to_owned());
        let unrated = state(
            vec![
                ("acme-demo-9", item("acme/demo", 9, "todo")),
                ("acme-demo-5", item("acme/demo", 5, "blocked")),
                (
                    "acme-demo-6",
                    rated(
                        item("acme/demo", 6, "todo"),
                        "sonnet/high",
                        "standard",
                        None,
                    ),
                ),
                ("acme-demo-4", item("acme/demo", 4, "in-review")),
                ("acme-demo-3", item("acme/demo", 3, "resume")),
                ("acme-demo-2", item("acme/demo", 2, "todo")),
                (
                    "acme-demo-req-1",
                    request("acme/demo", 1, "Add a duration column"),
                ),
                ("acme-demo-req-x", not_a_request_number),
            ],
            vec![],
        );
        let parked = BTreeSet::from([item_id("acme-demo-2")]);
        let repo = RepoName::new("acme/demo").unwrap();
        let issue = |number| {
            RatingSubject::Issue(IssueKey {
                repo: repo.clone(),
                number,
            })
        };
        let rate = |item: &str, subject| Work::Rate {
            item: item_id(item),
            subject,
        };
        assert_eq!(
            to_rate(&unrated, &parked),
            [
                rate("acme-demo-9", issue(9)),
                rate("acme-demo-4", issue(4)),
                rate("acme-demo-3", issue(3)),
                rate(
                    "acme-demo-req-1",
                    RatingSubject::Request {
                        repo: repo.clone(),
                        number: RequestNumber::of(&crate::domain::ItemNumber::Text(
                            "req-1".to_owned()
                        ))
                        .unwrap(),
                        text: "Add a duration column".to_owned(),
                    }
                ),
            ]
        );
    }

    /// Item 7 as the Run blocked it: rated with `h1`, `blocked`, `next` `why`, its Worker
    /// `worker` (none: a hold before any start).
    fn blocked_by_the_batch_with(worker: Option<Worker>, why: &str) -> Item {
        let mut was = with_worker(WorkerState::Failed);
        was.class = Class::Blocked;
        was.worker = worker;
        was.next = Some(why.to_owned());
        was.history.insert(1_793_534_500_000, why.to_owned());
        was
    }

    /// `was` carried over a board row of `read` whose text hash is now `read_hash`, in `mode`.
    fn carried(was: &Item, read: &str, read_hash: &str, mode: CarryMode) -> Item {
        let live = state(vec![("acme-demo-7", was.clone())], vec![]);
        let fresh = state(vec![("acme-demo-7", item("acme/demo", 7, read))], vec![]);
        let kept = carry(
            fresh,
            &live,
            &hashes(&[("acme-demo-7", read_hash)]),
            &BTreeSet::new(),
            &BTreeMap::new(),
            mode,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        kept.items[&item_id("acme-demo-7")].clone()
    }

    /// C1, Review Focus 3: the user's skip stands over a row that moves on, its changed text
    /// rates nothing, and only the board's `done` or `skipped` is the board's word. A new Run
    /// takes the board's word.
    #[test]
    fn an_owner_skip_survives_a_board_change() {
        let mut was = with_worker(WorkerState::Failed);
        was.class = Class::Skipped;
        was.next = Some(OWNER_SKIP.to_owned());
        was.history.insert(1_793_534_500_000, OWNER_SKIP.to_owned());

        for read in ["todo", "resume", "in-review", "blocked", "chained"] {
            let kept = carried(&was, read, "h2", CarryMode::Live);
            assert_eq!(kept.class, Class::Skipped, "{read}");
            assert_eq!(kept.next.as_deref(), Some(OWNER_SKIP), "{read}");
            assert_eq!(kept.history, was.history, "{read}");
            assert_eq!(kept.tier, was.tier, "{read}");
        }
        assert_eq!(
            carried(&was, "done", "h1", CarryMode::Live).class,
            Class::Done
        );
        assert_eq!(
            carried(&was, "todo", "h1", CarryMode::NewBatch).class,
            Class::Todo
        );
    }

    /// C1 (final review): an Item merged in this Run is `done` whatever the board says: a
    /// `showOnly` or left-out merge, or an own "Part of" PR answered "Leave it open", leaves the
    /// issue open, so the next change reads a `todo` row, which must start no paid Worker. Only
    /// the board's `skipped` is its word. A new Run takes the board's word.
    #[test]
    fn a_merged_item_stays_done_over_an_open_row() {
        for line in [MERGED, MERGED_SHOWN, CHERRY_PICK_MERGED] {
            let mut was = with_worker(WorkerState::Done);
            was.class = Class::Done;
            was.next = Some(String::new());
            was.pr = Some(Pr::opened(31));
            was.history.insert(1_793_534_500_000, line.to_owned());

            for read in ["todo", "resume", "in-review", "blocked", "chained", "done"] {
                let kept = carried(&was, read, "h2", CarryMode::Live);
                assert_eq!(kept.class, Class::Done, "{line} over {read}");
                assert_eq!(kept.pr, was.pr, "{line} over {read}");
                assert_eq!(kept.history, was.history, "{line} over {read}");
                assert_eq!(kept.tier, was.tier, "{line} over {read}");
            }
            assert_eq!(
                carried(&was, "skipped", "h2", CarryMode::Live).class,
                Class::Skipped,
                "{line}"
            );
            assert_eq!(
                carried(&was, "todo", "h1", CarryMode::NewBatch).class,
                Class::Todo,
                "{line}"
            );
        }
    }

    /// A `done` Item with no merge line (its PR closed, its issue closed by hand) is the board's,
    /// and so is a merge line of an earlier Run.
    #[test]
    fn only_this_runs_merge_keeps_an_item_done() {
        let mut was = with_worker(WorkerState::Done);
        was.class = Class::Done;
        assert_eq!(
            carried(&was, "todo", "h1", CarryMode::Live).class,
            Class::Todo
        );

        was.history.insert(1_000, MERGED.to_owned());
        assert!(merged_in_the_batch(&was, Some(1_000)));
        assert!(!merged_in_the_batch(&was, Some(2_000)));
        was.class = Class::CherryPick;
        assert!(!merged_in_the_batch(&was, Some(1_000)));
    }

    /// An earlier Run's skip, or a Class the Item left since, is no skip of this Run.
    #[test]
    fn only_this_runs_owner_skip_is_kept() {
        let mut was = item("acme/demo", 7, "skipped");
        was.history.insert(1_000, OWNER_SKIP.to_owned());

        assert!(skipped_by_the_owner(&was, Some(1_000)));
        assert!(!skipped_by_the_owner(&was, Some(2_000)));
        was.class = Class::Todo;
        assert!(!skipped_by_the_owner(&was, Some(1_000)));
    }

    /// P4 Task 7: the report comment moves the issue's `updatedAt` (its text hash too), so the
    /// poll reads the row again; a `todo` or `resume` row does not undo a Research Item that
    /// reported: it keeps its Class, its done session, its report, `next` and history. One the
    /// user ended with Done stays `done`. A new batch takes the board's word.
    #[test]
    fn a_reported_research_item_keeps_its_card_over_a_todo_row() {
        let mut agent = worker(WorkerState::Done);
        agent.role = Some(Role::Cause);
        let mut was = item("acme/demo", 7, "todo");
        was.tier = Some("c2/high".parse().unwrap());
        was.worker = Some(agent);
        was.next = Some("waits for your answer".to_owned());
        was.research = Some(crate::domain::research::Research {
            report: Some(crate::domain::research::Report {
                question: "Why?".to_owned(),
                findings: vec!["Because.".to_owned()],
                evidence: Vec::new(),
                next: vec!["Fix it".to_owned()],
            }),
            made: vec![None],
            ..crate::domain::research::Research::default()
        });
        for read in ["todo", "resume"] {
            let kept = carried(&was, read, "h2", CarryMode::Live);
            assert_eq!(
                (kept.class, &kept.worker, &kept.next, &kept.research),
                (Class::Todo, &was.worker, &was.next, &was.research),
                "{read}"
            );
        }
        let mut ended = was.clone();
        ended.class = Class::Done;
        ended.research = None;
        ended
            .history
            .insert(1, crate::domain::research::RESEARCH_DONE.to_owned());
        assert_eq!(
            carried(&ended, "todo", "h2", CarryMode::Live).class,
            Class::Done
        );
        let new_run = carried(&was, "todo", "h1", CarryMode::NewBatch);
        assert_eq!(new_run.class, Class::Todo);
    }

    /// P4 Task 8: a Brainstorm Item whose session started keeps its session, its design and its
    /// `next` over a `todo` row of its issue (Ruling R22: the issue is its subject), so no second
    /// session starts; one done with its design approved stays `done`.
    #[test]
    fn a_started_brainstorm_item_keeps_its_session_over_a_todo_row() {
        let mut agent = worker(WorkerState::Done);
        agent.role = Some(Role::Brainstorm);
        let mut was = item("acme/demo", 7, "todo");
        was.tier = Some("c2/high".parse().unwrap());
        was.worker = Some(agent);
        was.next = Some("waits for your answer".to_owned());
        let kept = carried(&was, "todo", "h2", CarryMode::Live);
        assert_eq!(
            (kept.class, &kept.worker, &kept.next),
            (Class::Todo, &was.worker, &was.next)
        );
        let mut ended = was.clone();
        ended.class = Class::Done;
        ended.worker = None;
        ended
            .history
            .insert(1, crate::domain::brainstorm::BRAINSTORM_DONE.to_owned());
        assert_eq!(
            carried(&ended, "todo", "h2", CarryMode::Live).class,
            Class::Done
        );
    }

    /// Issue #90: an Item this batch ended done without a PR stays `done`, with its report and
    /// its rating's mark, over the `todo` row of its open issue, so no second Worker starts; in
    /// a new batch the row stands.
    #[test]
    fn an_item_done_without_a_pr_stays_done_over_a_todo_row() {
        let mut was = item("acme/demo", 7, "todo");
        was.tier = Some("c2/high".parse().unwrap());
        was.rating = Some(super::examples::rating(7, "c2/high", "standard", "none"));
        was.worker = Some(worker(WorkerState::Done));
        was.class = Class::Done;
        was.no_code = crate::domain::worker::NoCodeReport::read(
            "No code: only issues.\nWrote: https://github.com/acme/demo/issues/41",
        );
        was.history
            .insert(1, crate::domain::publish::done_without_pr("only issues."));
        let kept = carried(&was, "todo", "h2", CarryMode::Live);
        assert_eq!(
            (kept.class, &kept.worker, &kept.no_code),
            (Class::Done, &was.worker, &was.no_code)
        );
        assert_eq!(
            carried(&was, "todo", "h1", CarryMode::NewBatch).class,
            Class::Todo
        );
    }

    /// An Item the Run put On Hold (no Worker started yet) stays `blocked` over a `todo` row.
    #[test]
    fn an_on_hold_item_stays_blocked_over_a_todo_row() {
        let was = blocked_by_the_batch_with(None, "On Hold until acme/demo#5");
        for read in ["todo", "resume"] {
            assert_eq!(carried(&was, read, "h2", CarryMode::Live), was, "{read}");
        }
    }

    /// Carried from 2B: an Opus-ceiling `BLOCKED:` and "worker failed twice" (the Worker
    /// `failed`) keep their `blocked` across a poll that saw the issue change, so no second
    /// Worker starts.
    #[test]
    fn an_opus_blocked_item_stays_blocked_across_a_changed_poll() {
        for why in ["the API needs a key", "worker failed twice: Reading."] {
            let was = blocked_by_the_batch_with(Some(worker(WorkerState::Failed)), why);
            assert_eq!(carried(&was, "todo", "h2", CarryMode::Live), was, "{why}");
        }
    }

    /// An Item with no PR: the board's own `blocked`, `chained`, `done` or `skipped` is its word,
    /// and the Run's block does not stand over it (1b's continue `confirm` still fires for a held
    /// one). With a PR a `done` row waits for its read
    /// ([`a_done_row_keeps_a_block_on_a_pr_for_its_read`]).
    #[test]
    fn a_board_blocked_row_still_wins() {
        let was =
            blocked_by_the_batch_with(Some(worker(WorkerState::Failed)), "worker failed twice");
        for read in ["blocked", "chained", "done", "skipped"] {
            let kept = carried(&was, read, "h2", CarryMode::Live);
            assert_eq!(
                (kept.class, kept.worker, kept.next),
                (item("acme/demo", 7, read).class, None, None),
                "{read}"
            );
        }
        // A Run's own `blocked` with no Worker that ended and no hold line (a
        // start that failed) is the board's word too.
        let failed_start = blocked_by_the_batch_with(None, "worker could not start: no clone");
        assert_eq!(
            carried(&failed_start, "todo", "h2", CarryMode::Live).class,
            Class::Todo
        );
    }

    /// Ruling 3B-P11, the fix round: a `done` row over an Item the Run blocked on its PR waits
    /// for the PR's read, which says how it ended and runs the follow-up. A new Run takes the
    /// board's word, and so does a Live carry of a block with no PR.
    #[test]
    fn a_done_row_keeps_a_block_on_a_pr_for_its_read() {
        let mut was = blocked_by_the_batch_with(Some(worker(WorkerState::Failed)), "tests are red");
        was.pr = Some(crate::domain::item::Pr::opened(31));

        let kept = carried(&was, "done", "h2", CarryMode::Live);

        assert_eq!(kept.class, Class::Blocked);
        assert_eq!(kept.next.as_deref(), Some("tests are red"));
        assert_eq!(kept.pr, was.pr);
        assert_eq!(kept.worker, was.worker);
        assert_eq!(
            carried(&was, "done", "h2", CarryMode::NewBatch).class,
            Class::Done
        );
    }

    /// Plan 3B Task 12: a merged PR is no open PR, so the board's `done` row names none. A
    /// `done` Item keeps the PR it ended on over the same Run's next carry, whether rated or
    /// not, for the Run report; nothing reads it again. A new Run takes the board's word, and a
    /// row that reopens the issue ends the kept PR too.
    #[test]
    fn a_done_item_keeps_its_pr_over_a_done_row() {
        let unrated = {
            let mut was = item("acme/demo", 7, "done");
            was.pr = Some(crate::domain::item::Pr::opened(120));
            was
        };
        let rated_one = {
            let mut was = rated(unrated.clone(), "sonnet/high", "standard", Some("h1"));
            was.class = Class::Done;
            was
        };
        for was in [&unrated, &rated_one] {
            let kept = carried(was, "done", "h1", CarryMode::Live);
            assert_eq!(kept.pr, was.pr);
            assert_eq!(kept.class, Class::Done);
            assert!(!crate::domain::probe::reads_its_pr(&kept));
            assert_eq!(carried(was, "done", "h1", CarryMode::NewBatch).pr, None);
            assert_eq!(carried(was, "todo", "h1", CarryMode::Live).pr, None);
        }
    }

    /// Plan 2C, Task 10 (2C-U13): the Worker the hold's Yes held stays with its Item in both
    /// modes, with the rating: over a `blocked` or `chained` row the Class, `why` and `next`
    /// are the board's (so 1b's continue `confirm` comes when the blockers close), the Worker
    /// the store's; over a `todo` row the Run's block stands too. `skipped` ends it, and `done`
    /// but while its PR's read decides (a Live carry, Ruling 3B-P11).
    #[test]
    fn a_held_worker_survives_a_blocked_row_and_a_new_runs_carry() {
        let mut held = worker(WorkerState::Done);
        held.held = true;
        let mut was = blocked_by_the_batch_with(Some(held), "On Hold until #5");
        was.class_before_hold = Some(Class::InReview);
        // An in-review Worker's `BLOCKED:`: its PR stays over the board's PR-less row.
        was.pr = Some(
            serde_json::from_value(serde_json::json!({
                "number": 8, "review": null, "gates": ["na", "na", "na", "na"]}))
            .unwrap(),
        );
        for mode in [CarryMode::Live, CarryMode::NewBatch] {
            for read in ["blocked", "chained"] {
                let kept = carried(&was, read, "h2", mode);
                let row = item("acme/demo", 7, read);
                assert_eq!(
                    (kept.class, &kept.next),
                    (row.class, &row.next),
                    "{read} {mode:?}"
                );
                assert_eq!(kept.worker, was.worker, "{read} {mode:?}");
                assert_eq!(kept.class_before_hold, Some(Class::InReview));
                assert_eq!(kept.pr, was.pr, "{read} {mode:?}");
                assert_eq!(kept.rating, was.rating, "{read} {mode:?}");
                assert_eq!(kept.history, was.history, "{read} {mode:?}");
            }
            assert_eq!(carried(&was, "todo", "h2", mode), was, "todo {mode:?}");
            assert_eq!(
                carried(&was, "skipped", "h2", mode).worker,
                None,
                "{mode:?}"
            );
        }
        assert_eq!(
            carried(&was, "done", "h2", CarryMode::NewBatch).worker,
            None
        );
        assert_eq!(
            carried(&was, "done", "h2", CarryMode::Live).worker,
            was.worker
        );
        let mut no_pr = was.clone();
        no_pr.pr = None;
        assert_eq!(carried(&no_pr, "done", "h2", CarryMode::Live).worker, None);
    }

    /// P3 Task 19, defect C: a block the read finds now wins over the Class a closed batch's
    /// Item kept (Ruling R36). A freed `todo` (or `chained`) Item whose repository lost its
    /// clone reads `blocked` "no local clone", in both modes: no start card offers it a start on
    /// a machine with no clone. The mark goes with it, so a later read (a clone found again)
    /// takes the read's word. R36 still keeps a `blocked` Class over the fresh `todo` row a
    /// list read gives.
    #[test]
    fn a_fresh_block_wins_over_a_class_kept_from_the_batch() {
        let no_clone = "no local clone: add a clone folder in Settings, Hosts";
        for kept in [Class::Todo, Class::Chained] {
            for mode in [CarryMode::NewBatch, CarryMode::Live] {
                let mut was = rated(
                    item("acme/demo", 7, "todo"),
                    "c2/high",
                    "standard",
                    Some("h1"),
                );
                was.class = kept;
                was.kept_from_batch = true;
                was.held_for_yes = true;
                let mut row = item("acme/demo", 7, "blocked");
                row.next = Some(no_clone.to_owned());
                let live = state(vec![("acme-demo-7", was.clone())], vec![]);
                let fresh = state(vec![("acme-demo-7", row)], vec![]);
                let next = carry(
                    fresh,
                    &live,
                    &hashes(&[("acme-demo-7", "h1")]),
                    &BTreeSet::new(),
                    &BTreeMap::new(),
                    mode,
                    &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
                );
                let it = &next.items[&item_id("acme-demo-7")];
                assert_eq!(
                    (it.class, it.next.as_deref()),
                    (Class::Blocked, Some(no_clone)),
                    "{kept:?} {mode:?}"
                );
                assert!(!it.kept_from_batch, "{kept:?} {mode:?}");
                assert!(it.held_for_yes, "{kept:?} {mode:?}");
            }
        }
        let mut was = item("acme/demo", 7, "blocked");
        was.next = Some("On Hold until #9".to_owned());
        was.kept_from_batch = true;
        let kept = carried(&was, "todo", "h1", CarryMode::Live);
        assert_eq!(
            (kept.class, kept.next.as_deref()),
            (Class::Blocked, Some("On Hold until #9"))
        );
        assert!(kept.kept_from_batch);
    }
}
