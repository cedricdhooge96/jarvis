//! What an `answer` doc does (spec §3, "The gate", "Answers to the start step's own
//! Questions" and "Ordering"), and a `planAnswer` doc to a Plan card (user-flow spec §5.5,
//! [`take_plan_answer`]): the engine takes each one as it arrives.
//!
//! An answer matches its Question by id and by the Question's `askedAt`, compared exactly
//! (the stored text), so an id that is asked again never takes an answer meant for the one
//! before it, and an answered `confirm` carried from an earlier Run never takes a new answer.
//!
//! The Ask me card (`rules::ask_me`), the failure card (`rules::if_fails`) and an own step's
//! cards (`rules::own_steps`: its gate, its Ask me card, its failure card; P4 Task 5) are
//! answered here too: each in an Item's answer order but with no live batch needed (a loose
//! Item's card), each Retry the Item's `retry` command; a free answer or a clarify is refused
//! with [`ONE_OF_ITS_OPTIONS`], the card left as it was (Ruling R10 of P4).
//!
//! A Brainstorm session's cards (P4 Task 8, `take_brainstorm`) need no live batch either: a
//! DESIGN card's next step is taken and starts it; a question's answer and a design's change
//! go back to the session, queued as a Worker's answer is.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::asked::ask;
use super::batch_report;
use super::carry::to_rate;
use super::claim;
use super::clean_up::{self, CleanUpAnswer};
use super::commands::{
    ITEM_SKIPPED, NO_SUCH_ITEM, of_a_skipped_item, on_port, pending_work, restart, restart_room,
};
use super::design;
use super::dispatch::{DEV_SERVER_DOWN, Held, WAITS_FOR_ANSWER, held_for_a_while, start_port};
use super::dispute;
use super::flow::{SkipWhy, plan_rule_for};
use super::flow_step::BuiltInStep;
use super::follow;
use super::guard::{self, NOTHING_SENT};
use super::held_call;
use super::hold::BlockerSource;
use super::hold::{self, is_continue};
use super::ids::Timestamp;
use super::ids::{InboxId, ItemId, QuestionId, RepoName};
use super::inbox::{CommandType, Decision, take_time};
use super::inbox::{InboxDoc, RowChoice};
use super::item::{Class, Item, PendingWork, Worker, WorkerState};
use super::plan_card::{self, PlanVerdictOfUser};
use super::plan_files;
use super::plan_review;
use super::planner::{self, PlanApprover};
use super::pr_merge::{self, MergeAnswer};
use super::probe::followed_prs;
use super::publish;
use super::qa_need::{self, QaChoice};
use super::question::{Question, YesNo};
use super::relay::{self, NO_WORKER_NO_BRANCH, is_workers_question};
use super::repo_asks::{is_reviewer, is_trust, take_repo_answer};
use super::repo_settings::bounds_of;
use super::repo_setup::{self, AllowEntry};
use super::request::{asked_by, continue_request};
use super::research;
use super::review;
use super::review_start;
use super::routing::{self, Route, Trigger};
use super::rules::{
    BoardCommit, Patch, Taking, Work, WorkContext, ask_me, blocked_end, branch_card_answered,
    claim_card_answered, clean_up_work_of, clean_ups_ended, disputes, if_fails, noted,
    planner_busy, pr_reads, qa_decision, review_card_answered, skip_clean_up, splits, stopped,
    taken, to_the_planner, umbrella_reads,
};
use super::seeded;
use super::setup_card::{self, CONFIRMED_IN_SETTINGS};
use super::split;
use super::start_card::{self, LEFT_OUT_ALL, is_gate, passed};
use super::step_strip::enter_step;
use super::umbrella;
use super::worker::{StartKind, WAITS_FOR_PERMISSION, WorkerName, is_input_wait};
use super::workspace::BatchState;

/// The note of an answer to a Question that is gone, or that was asked again since.
pub(crate) const SUPERSEDED: &str = "superseded";

/// The note of the gate's No: the Run stops (D18).
const STOPPED_AT_GATE: &str = "stopped at the gate";

/// The note of an answer that needs a live batch while none is.
pub(crate) const NO_BATCH_IS_OPEN: &str = "no batch is open";

/// [`NO_BATCH_IS_OPEN`] as a store of schema 7 noted it, which `relay::relayed_nothing` still
/// reads.
pub(crate) const NO_BATCH_IS_OPEN_SCHEMA_7: &str = "the Run is stopped";

/// The note of a free answer or a clarify to a card of fixed options (an Ask me card, a failure
/// card, an own step's card; Ruling R10 of P4): refused, the card stays as it was asked.
pub(crate) const ONE_OF_ITS_OPTIONS: &str =
    "this card takes one of its options: no free answer and no clarify";

/// The note of a free-text answer to a continue `confirm` that reads neither Yes nor No.
pub(crate) const ANSWER_YES_OR_NO: &str = "answer Yes or No";

/// The note of a start card's answer that reads neither Start nor Not now.
pub(crate) const ANSWER_START_OR_NOT_NOW: &str = "answer Start or Not now";

/// The note of a rate card's answer that reads neither Rate nor Not now.
pub(crate) const ANSWER_RATE_OR_NOT_NOW: &str = "answer Rate or Not now";

/// The note of a rate card's Not now: the batch is closed, nothing rated.
pub(crate) const RATE_NOT_NOW: &str = "not rated: the batch is closed";

/// The `next` of a held Item whose `confirm` to continue was answered No.
const STAYS_ON_HOLD: &str = "stays On Hold";

/// Whether `doc` answers the Question `id` as it was asked: the same id and the same
/// `askedAt`, compared exactly. A Plan card is answered by a `planAnswer` doc, a Review card
/// by a `reviewAnswer` doc, any other Question by an `answer` doc.
#[must_use]
pub(crate) fn answers(doc: &InboxDoc, id: &QuestionId, question: &Question) -> bool {
    let (answered, asked_at) = match (doc, question) {
        (
            InboxDoc::PlanAnswer {
                question: answered,
                question_asked_at,
                ..
            },
            Question::Plan { .. },
        )
        | (
            InboxDoc::ReviewAnswer {
                question: answered,
                question_asked_at,
                ..
            },
            Question::Review { .. },
        ) => (answered, question_asked_at),
        (
            InboxDoc::Answer {
                question: answered,
                question_asked_at,
                ..
            },
            asked,
        ) if !plan_card::is_plan_card(asked) && !matches!(asked, Question::Review { .. }) => {
            (answered, question_asked_at)
        }
        _ => return false,
    };
    answered == id && asked_at.as_str() == question.asked_at().as_str()
}

/// Whether the user replied to the Question `id` as it was asked, so it waits on the user no
/// more: the newest reply in `inbox` (in id order, the time each was written) that names its
/// id and exact `askedAt`, taken or not, is an answer ([`answers`]), a Plan card's answer, an
/// approval ([`approves`], which may wait untaken for its relay) or a dismiss; a clarify answer
/// leaves it waiting on the user (issue #14). The HUD's own rule (`replyTo` and `closes` in
/// `ui/src/model/question.ts`); not [`hold::answered`](super::hold::answered), which the rules
/// read and which counts only a taken answer.
#[must_use]
pub(crate) fn replied(
    id: &QuestionId,
    question: &Question,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> bool {
    let dismisses = |doc: &InboxDoc| {
        matches!(doc, InboxDoc::Dismiss { question: dismissed, question_asked_at, .. }
            if dismissed == id && question_asked_at.as_str() == question.asked_at().as_str())
    };
    inbox
        .values()
        .rfind(|doc| answers(doc, id, question) || approves(doc, id, question) || dismisses(doc))
        .is_some_and(|doc| !matches!(doc, InboxDoc::Answer { clarify: true, .. }))
}

/// Whether `doc` is an `approval` of the Question `id` as it was asked: the same id and the
/// same `askedAt`, compared exactly, as [`answers`] matches an answer.
#[must_use]
pub(crate) fn approves(doc: &InboxDoc, id: &QuestionId, question: &Question) -> bool {
    matches!(doc, InboxDoc::Approval { question: decided, question_asked_at, .. }
        if decided == id && question_asked_at.as_str() == question.asked_at().as_str())
}

/// What taking the `answer` doc `id` does, at `ctx.wake.now`; `None` for any other kind of doc, and
/// for an answer that waits (below).
///
/// - An answer to a Question not in `state`, or not as it was asked ([`answers`]), or to a
///   continue `confirm` whose Item is gone or no longer `blocked` (the board moved it, Ruling
///   B-F3): taken with [`SUPERSEDED`], nothing else.
/// - The gate (`is_gate`): asked before the live Run began (its start doc's `doneAt`), it
///   is the Run before's: [`SUPERSEDED`] (Ruling B-T7c); answered already (another answer
///   to it taken, a clarify aside: [`answered_before`]), [`SUPERSEDED`] too. With no live Run,
///   taken with
///   [`NO_BATCH_IS_OPEN`]. Else (D18; free text that reads yes or no, trimmed, in any case, is
///   that option) Yes makes the Run `working`, the answer taken with no note and no history
///   line on any Item (Task 8 adds the dispatch to the commit's work); under the write guard
///   too (U18, 3B-U2: the dispatch holds each start as a "would start" line). No stops it
///   with [`STOPPED_AT_GATE`]. Any other text is taken with [`ANSWER_YES_OR_NO`] and the gate
///   is asked again under a new id, with `notify`; the Run waits on. A clarify is taken with
///   no note and changes nothing (the user's ruling, 2026-11-04). A gate asked after the
///   first Yes is a later gate (Plan 3B, Ruling 3B-P6): Yes is taken with no note
///   (`start_card::admission` reads the answer and its `leftOut`); No is taken with [`LEFT_OUT_ALL`],
///   its rows out, the Run unchanged (3B-U5); each reads every PR row it lists again.
/// - A request's "Which repository?" `choice` (the `run-<k>` a request doc names: never the
///   gate, which is a `confirm`): with no live Run it is taken with [`NO_BATCH_IS_OPEN`]; it
///   waits, untaken, while the live Run's Board commit is awaited, booting or waiting (a
///   resumed Run, Ruling B-T12c); else the request carries on with the answer's repository
///   (`request::continue_request`) in the same commit, or a clarify is taken, nothing else.
/// - The `confirm` to continue a held Item (`is_continue`): while a booting Run awaits its
///   Board commit, the state is the Run before's, so the answer waits, untaken (`None`), and
///   the actor takes it again once the commit lands (Ruling B-T7c). While a Run is live, Yes
///   makes the Item `todo`, clears its `next` and rates it unless it carries a rating
///   (`to_rate`: a rating is kept while its text is unchanged, Ruling B-T7a); No makes it
///   `skipped` with [`STAYS_ON_HOLD`]; free text that reads yes or no (trimmed, in any case)
///   is that option (Ruling B-F5). With no live Run: taken with [`NO_BATCH_IS_OPEN`], nothing
///   else. Any other text: taken with [`ANSWER_YES_OR_NO`], nothing else. A clarify
///   (`clarify: true`, whatever its text): taken, nothing else. A clarify keeps both notes
///   above: with no live Run it is taken with [`NO_BATCH_IS_OPEN`] and still parks its Item
///   (`park::parked` reads the doc, not its note); on the gate it changes nothing (the gate
///   has no Item to park).
/// - An answer to a Question gone from the state with its Item's `skip` (Task 13): taken with
///   [`ITEM_SKIPPED`] rather than [`SUPERSEDED`].
/// - The setup card (`setup_card::take_setup_answer`, user-flow P1): Looks right confirms the
///   repository, Edit asks it again in place; any device may answer it (D4), Run or not. An
///   answer to a card a `repoSetup` doc took away is taken with [`CONFIRMED_IN_SETTINGS`].
/// - The flow file card (`rules::file_card::take_file_answer`, P4 Task 11): Use it or Accept
///   takes the offered file as the REPO FILE layer, Not now or Keep my version keeps the flows.
/// - A generic-prompt `confirm` a store written before spec §9.1 still holds
///   ([`is_old_generic_prompt_confirm`]): see [`take_old_generic_prompt`].
/// - A Worker's `text` or `choice` Question (its `QUESTION:` line, issue #62,
///   `relay::is_workers_question`, on an Item with a Worker): a clarify is taken with no note
///   and delivers nothing (the Worker stays `blocked`, Ruling 2B-P14b); with no live Run it is taken with [`NO_BATCH_IS_OPEN`];
///   while a booting Run awaits its Board commit it waits. Else it stays untaken, queued for
///   the Worker ([`to_the_worker`]): delivered once the Worker's turn ended.
/// - A `qa` Question (Task 7's plan, on an Item with a Worker; Plan 2B Task 8): a second
///   answer to an answered one ([`answered_before`]) is [`SUPERSEDED`]; an answer
///   `relay::qa_lines` does not read is taken with [`relay::NOT_A_QA_RESULT`], the Question
///   left open; else, as a Worker's `text` Question's answer, it stays untaken and the
///   Worker's tail is read ([`Work::Tail`]): its ended turn at the plan's `QA:` line relays
///   it (`relay::qa_relay`) with the held queue, one resume.
/// - Any other Question (a rating Question): taken, nothing else; the answer stays in the
///   inbox for phase 2's worker prompt, and the Question in the state. A clarify answer is
///   one too: it parks the Question's Item (`park::parked`, issue #14), which no state holds.
///
/// An answered Question stays in the state: the HUD shows it answered by its answer doc.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one route per Question kind, in the order the rules take them; each is a call"
)]
pub(crate) fn take_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let InboxDoc::Answer {
        question,
        answer,
        clarify,
        ..
    } = doc
    else {
        return None;
    };
    let only = |note: Option<&str>| Some(noted(id, doc, now, note));
    let Some(asked) = state
        .questions
        .get(question)
        .filter(|asked| answers(doc, question, asked))
    else {
        if setup_card::confirmed_in_settings(state, inbox, question) {
            return only(Some(CONFIRMED_IN_SETTINGS));
        }
        return only(Some(gone_note(state, question)));
    };
    // The test data card (issue #15) needs no live batch and no Board commit.
    if seeded::is_card(question, asked) {
        return Some(seeded::take_answer(state, (id, doc), question, asked, now));
    }
    // APPROVE n's confirm card names review items only: no live batch or Board commit needed.
    if let Question::Choice {
        lane: Some(facts), ..
    } = asked
        && super::lane_approval::is_card(question, asked)
    {
        return Some(super::rules::lane_approval::take_answer(
            (state, inbox),
            (id, doc),
            (question, asked, facts),
            (answer, *clarify),
            ctx,
        ));
    }
    if setup_card::is_setup_card(asked) {
        return Some(setup_card::take_setup_answer(
            state,
            (id, doc),
            question,
            asked,
            now,
        ));
    }
    if super::rules::file_card::is_file_card(asked) {
        return Some(super::rules::file_card::take_file_answer(
            state,
            inbox,
            (id, doc),
            question,
            asked,
            now,
        ));
    }
    if start_card::is_loose_card(question, asked) {
        if answered_before(inbox, id, question, asked) {
            return only(Some(SUPERSEDED));
        }
        return Some(take_loose_card(state, inbox, (id, doc), asked, now));
    }
    if is_gate(question, asked) {
        if answered_before(inbox, id, question, asked) || asked_before_the_batch(state, asked) {
            return only(Some(SUPERSEDED));
        }
        return Some(take_gate(state, inbox, id, doc, asked, ctx));
    }
    if start_card::is_rate_card(question, asked) {
        if answered_before(inbox, id, question, asked) || asked_before_the_batch(state, asked) {
            return only(Some(SUPERSEDED));
        }
        return Some(take_rate(state, inbox, id, doc, asked, ctx));
    }
    // A Brainstorm session's card (P4 Task 8): before a Worker's Question, as it needs no live
    // batch (a Brainstorm Item is often loose).
    if super::brainstorm::is_card(asked) {
        return take_brainstorm(state, inbox, (id, doc), question, asked, ctx);
    }
    // Issue #77: the QA decision card, before a Worker's Question (it has the Item's Worker).
    if qa_need::is_card(question, asked) {
        return take_qa_decision(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if let Some(item) = workers_question(state, asked).or_else(|| qa_question_of(state, asked)) {
        let board = board.of_workers(state);
        return to_the_items_worker(state, inbox, item, (id, doc), asked, board, ctx);
    }
    if is_old_generic_prompt_confirm(asked) {
        // Its answer writes a restart in `worker.pending`, which the Board commit hands out.
        if board.holds(state) {
            return None;
        }
        return Some(take_old_generic_prompt(
            state,
            inbox,
            (id, doc),
            question,
            asked,
            ctx,
        ));
    }
    if is_trust(asked) || is_reviewer(asked) {
        return take_repo_answer(state, inbox, id, doc, question, asked, *clarify, ctx, board);
    }
    if research::is_report(question, asked) {
        return take_report(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if design::is_route(asked) || design::is_pick(asked) {
        return take_design(state, inbox, (id, doc), question, asked, now, board);
    }
    if hold::is_proposal(asked) {
        return take_proposal(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if routing::is_ceiling_card(question, asked) {
        return take_ceiling(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if batch_report::is_end_card(question, asked) {
        return take_end_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if super::rules::own_steps::is_own_card(state, question, asked) {
        return take_own_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if ask_me::is_ask_card(question, asked) {
        return take_ask_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if if_fails::is_fail_card(question, asked) {
        return take_fail_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if review::is_review_card(question, asked) {
        return take_review_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if dispute::is_card(question, asked) {
        return take_dispute_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if split::is_card(question, asked) {
        return take_split_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if publish::is_branch_card(question, asked) {
        return take_branch_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if claim::is_claim_card(question, asked) {
        return take_claim_card(state, inbox, (id, doc), question, asked, ctx, board);
    }
    if routing::is_window_card(question, asked) {
        return take_window(state, inbox, (id, doc), question, asked, now, board);
    }
    // A followed PR's asks go on while a boarded Run's Board commit is awaited (3B-U6).
    let of_workers = board.of_workers(state);
    if pr_merge::is_merge_ask(question, asked) {
        return take_merge_ask(state, inbox, (id, doc), question, asked, ctx, of_workers);
    }
    if pr_merge::is_part_of(question, asked) {
        return take_part_of(state, inbox, (id, doc), question, asked, now, of_workers);
    }
    if clean_up::is_clean_up(question, asked) {
        return take_clean_up(state, inbox, (id, doc), question, asked, now, of_workers);
    }
    if umbrella::is_close_confirm(asked) {
        return take_umbrella_close(state, inbox, (id, doc), question, asked, now, of_workers);
    }
    let run_live = state.workspace.live().is_some();
    let awaits_board = of_workers.holds(state);
    if let Some((request, asking)) = asked_by(inbox, question) {
        if !run_live {
            return only(Some(NO_BATCH_IS_OPEN));
        }
        // A boarded Run that resumes stays `waiting` until its Board commit, and the hosts'
        // clones are not known before it: the answer waits whatever the Run's state (Ruling
        // B-T12c), and the actor takes it after the commit.
        if board == BoardCommit::Awaited {
            return None;
        }
        if *clarify {
            return only(None);
        }
        let mut patch = continue_request(state, inbox, request, asking, answer, ctx);
        patch.inbox.extend(taken(id, doc, now, None));
        return Some(Taking::Taken(patch));
    }
    if !is_continue(asked) {
        return only(None);
    }
    if awaits_board {
        return None;
    }
    let held = |item: &&ItemId| {
        state
            .items
            .get(*item)
            .is_some_and(|live| live.class == Class::Blocked)
    };
    let Some(item) = asked.item().filter(held) else {
        return only(Some(SUPERSEDED));
    };
    if !run_live {
        return only(Some(NO_BATCH_IS_OPEN));
    }
    // A clarify picks no option: it parks the Item (`park::parked`), nothing else.
    if *clarify {
        return only(None);
    }
    let said = YesNo::read(answer);
    if said == Some(YesNo::Yes)
        && let Some(patch) = resume_held(state, inbox, item, now)
    {
        let mut patch = patch;
        patch.inbox.extend(taken(id, doc, now, None));
        return Some(Taking::Taken(patch));
    }
    // The Class it had at the hold's Yes (an `in-review` Item keeps its PR and starts no
    // Worker beside it), else `todo` as in 1b.
    let before = state
        .items
        .get(item)
        .and_then(|held| held.class_before_hold);
    let (class, next_line) = match said {
        Some(YesNo::Yes) => (before.unwrap_or(Class::Todo), None),
        Some(YesNo::No) => (Class::Skipped, Some(STAYS_ON_HOLD.to_owned())),
        None => return only(Some(ANSWER_YES_OR_NO)),
    };
    let mut next = state.clone();
    if let Some(held) = next.items.get_mut(item) {
        held.class = class;
        held.next = next_line;
        held.class_before_hold = None;
    }
    // While a resumed Run awaits its Board commit (3B-U6) that commit rates it, with the board.
    let awaits_the_board = next.workspace.board_awaited();
    let work = to_rate(&next, &BTreeSet::new())
        .into_iter()
        .filter(|work| {
            !awaits_the_board && matches!(work, Work::Rate { item: rated, .. } if rated == item)
        })
        .collect();
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        work,
        ..Patch::default()
    }))
}

/// The continue `confirm`'s Yes on Item `id` whose Worker is `held` (2C-U13): that Worker is
/// resumed on its session and branch, never a new one: the Item's Class the one it had at
/// the hold's Yes (`item.classBeforeHold`; else `in-review` with a PR, `todo`), `next` `""`,
/// the Worker `working` with `delivered`, no longer `held`, and its resume in
/// `worker.pending` (no-flag, as a message's resume of an ended Worker, Ruling 2B-U4: in
/// place when its row is listed, a named copy in its worktree when gone; no stop: the Yes
/// stopped it) with [`hold::continue_after_hold`] and the docs queued for it while it was
/// held, each taken [`relay::resumed`]; the line "resumed <name>". No rating, no start
/// counted. None without a `held` Worker with a session: 1b's path.
fn resume_held(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    now: &Timestamp,
) -> Option<Patch> {
    let it = state.items.get(id)?;
    let worker = it.worker.as_ref().filter(|worker| worker.held)?;
    let session_id = worker.session_id.clone()?;
    let name = WorkerName::of_item(it)?;
    let refs = hold::held_refs(state, inbox, id, it);
    let queued = relay::queued(state, inbox, id);
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    item.class = item
        .class_before_hold
        .take()
        .unwrap_or(if item.pr.is_some() {
            Class::InReview
        } else {
            Class::Todo
        });
    item.next = Some(String::new());
    let worker = item.worker.as_mut()?;
    worker.state = WorkerState::Working;
    worker.held = false;
    worker.delivered = true;
    worker.pending = Some(PendingWork::Resume {
        stop: None,
        session_id,
        text: hold::continue_after_hold(&refs),
        since: u64::try_from(now.epoch_millis()).ok(),
        rule: None,
        docs: queued.iter().map(|(doc, _)| doc.clone()).collect(),
    });
    let work = pending_work(id, worker, false);
    item.add_line(now, relay::resumed(&name));
    let mut patch = Patch {
        state: Some(next),
        work: work.into_iter().collect(),
        ..Patch::default()
    };
    for (doc_id, queued) in queued {
        patch
            .inbox
            .extend(taken(&doc_id, queued, now, Some(relay::resumed(&name))));
    }
    Some(patch)
}

/// The note of an answer whose Question is not in the state as it was asked: [`ITEM_SKIPPED`]
/// for a Question of an Item the user skipped (its Questions went with the skip), else
/// [`SUPERSEDED`].
fn gone_note(state: &HudState, question: &QuestionId) -> &'static str {
    if !state.questions.contains_key(question) && of_a_skipped_item(state, question) {
        ITEM_SKIPPED
    } else {
        SUPERSEDED
    }
}

/// The `evidence` lead of the generic-prompt `confirm` the engine asked before spec §9.1,
/// before the name of the rules it could not load.
const OLD_GENERIC_PROMPT_LEAD: &str = "the clone cannot load the worker skill ";

/// Whether `question` is the generic-prompt `confirm` ("Run <repo>#<n> on the generic prompt?") of
/// a store written before spec §9.1: no Worker ends on it any more, so only an old store holds
/// one.
fn is_old_generic_prompt_confirm(question: &Question) -> bool {
    matches!(
        question,
        Question::Confirm { item: Some(_), evidence, .. } if evidence.starts_with(OLD_GENERIC_PROMPT_LEAD)
    )
}

/// What an answer (any text, a clarify too) to an old generic-prompt `confirm` (Ruling T3) does: it
/// is taken [`SUPERSEDED`] and the `confirm` is deleted. While its Item's Worker still waits on
/// it (`blocked`) in a live Run, the Item starts again once as a first start, as the old Yes
/// did ([`restart`] under [`restart_room`], [`StartKind::First`]): no class step and no
/// escalation counted; with no room it gets the held line, as any restart. With no live Run
/// it is taken [`NO_BATCH_IS_OPEN`], nothing else. A second answer finds the `confirm` gone and
/// starts nothing.
fn take_old_generic_prompt(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
) -> Taking {
    let now = ctx.wake.now;
    if answered_before(inbox, id, question, asked) {
        return noted(id, doc, now, Some(SUPERSEDED));
    }
    if state.workspace.live().is_none() {
        return noted(id, doc, now, Some(NO_BATCH_IS_OPEN));
    }
    let mut next = state.clone();
    next.questions.remove(question);
    let waits = asked.item().filter(|item| {
        state.items.get(*item).is_some_and(|it| {
            it.worker
                .as_ref()
                .is_some_and(|worker| worker.state == WorkerState::Blocked)
        })
    });
    let work: Vec<Work> = waits
        .and_then(|item_id| {
            let room = restart_room(state, inbox, item_id, ctx.write_guard, &ctx.places());
            let when = plan_rule_for(state, inbox, item_id);
            let item = next.items.get_mut(item_id)?;
            restart(item_id, item, StartKind::First, room, inbox, now, when)
        })
        .into_iter()
        .collect();
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, Some(SUPERSEDED.to_owned())),
        work,
        ..Patch::default()
    })
}

/// An answer to a Research Item's REPORT card (P4 Task 7, `research::is_report`), in
/// [`fixed_card_answer`]'s order (no live batch needed: a Research Item is often loose; a
/// second answer, or one to a card gone or asked again, [`SUPERSEDED`]; a clarify refused with
/// [`ONE_OF_ITS_OPTIONS`]): Make issues with its `ticked` steps, Post as a comment or Done, as
/// `research::answered` takes them, the card closed. An answer `research::read_answer` refuses
/// (`inbox.add` refused it `invalid` already; one that came in while the card changed) is
/// noted with its reasons, the card left as it was (R16, R17).
fn take_report(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) =
        match fixed_card_answer(state, inbox, (id, doc), question, asked, board, false) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    let InboxDoc::Answer { ticked, .. } = doc else {
        return None;
    };
    let item = state.items.get(item_id)?;
    let choice = match research::read_answer(item, answer, false, ticked) {
        Ok(choice) => choice,
        Err(reasons) => {
            let mut patch = Patch::default();
            patch.inbox.extend(taken(id, doc, now, Some(reasons)));
            return Some(Taking::Taken(patch));
        }
    };
    let patch = research::answered(state, item_id, choice, ctx.write_guard, now)?;
    Some(Taking::Taken(Patch {
        inbox: taken(id, doc, now, None),
        ..patch
    }))
}

/// What the `planAnswer` doc `doc` (id `id`) to an Item's Plan card does (user-flow spec §5.5,
/// §9.8 ruling 1), in [`items_answer`]'s order: an answer to a card gone or asked again since
/// (its Item skipped: [`ITEM_SKIPPED`]), a second answer, or one to an Item gone or ended, is
/// [`SUPERSEDED`]; with no live Run [`NO_BATCH_IS_OPEN`]; while a booting Run awaits its Board
/// commit it waits. A card whose plan no longer waits for the user (rewritten, dropped,
/// approved, under review or revision again) is [`SUPERSEDED`]. A remote device answers it as
/// the desktop does (spec §10 rule 7).
///
/// - Approve: its picks taken as the user's decisions (`plan_card::decisions`; picks that do
///   not fit the card are taken with [`plan_card::PICKS_DO_NOT_FIT`] and the card asked again),
///   the plan approved by the user, the line [`plan_review::APPROVED_BY_YOU`]: the commit's
///   dispatch starts the Item's Worker with the plan and the decisions staged. Its `text` is
///   the user's note (issue #87): kept on the plan, staged with the decisions, named in the
///   line ([`plan_review::approved_with_note`]); no new plan round. A note over
///   [`plan_card::MAX_NOTE`] is taken with [`plan_card::NOTE_TOO_LONG`] and the card asked
///   again. With Run after (issue #94) the plan keeps the Items the card names as changing
///   the same files (`plan_files::run_after`; none, or one that runs after this Item, is taken
///   with its note and the card asked again), and the dispatch holds the Worker until their
///   PRs merged.
/// - Change: the rounds and the shorten round start again and the text goes to the planner
///   ([`to_the_planner`]), taken with [`relay::sent_to`] the planner: it writes a new plan,
///   and a new card follows. No limit: each is the user's act. While the planner works it is
///   taken with [`plan_review::PLANNER_WORKS`], under the write guard with [`NOTHING_SENT`],
///   each asking the card again.
/// - Stop: the plan goes, the Item `blocked`, `next` [`planner::PLAN_REFUSED`] (a `retry`
///   plans again), the line [`plan_review::REFUSED_BY_YOU`].
#[expect(
    clippy::too_many_lines,
    reason = "one rule per verdict after the shared checks; each is short"
)]
pub(crate) fn take_plan_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let InboxDoc::PlanAnswer {
        question,
        verdict,
        text,
        picks,
        run_after,
        ..
    } = doc
    else {
        return None;
    };
    let only = |note: Option<&str>| Some(noted(id, doc, now, note));
    let Some(asked) = state
        .questions
        .get(question)
        .filter(|asked| answers(doc, question, asked))
    else {
        return only(Some(gone_note(state, question)));
    };
    let Question::Plan { card, .. } = asked else {
        return only(Some(SUPERSEDED));
    };
    if answered_before(inbox, id, question, asked) {
        return only(Some(SUPERSEDED));
    }
    let Some((item_id, item)) = asked.item().and_then(|item_id| {
        state
            .items
            .get(item_id)
            .filter(|item| !matches!(item.class, Class::Skipped | Class::Done))
            .map(|item| (item_id, item))
    }) else {
        return only(Some(SUPERSEDED));
    };
    if state.workspace.live().is_none() {
        return only(Some(NO_BATCH_IS_OPEN));
    }
    if board.holds(state) {
        return None;
    }
    let Some(plan) = item
        .plan
        .as_ref()
        .filter(|plan| !plan.is_approved() && plan.reviewing.is_none() && plan.revising.is_none())
    else {
        return only(Some(SUPERSEDED));
    };
    let prefix = plan_card::card_prefix(item_id);
    let again = |note: &str| asked_again(state, inbox, (id, doc), &prefix, asked, note, now);
    let mut next = state.clone();
    let it = next.items.get_mut(item_id)?;
    match verdict {
        PlanVerdictOfUser::Approve => {
            let decisions = match plan_card::decisions(card, picks) {
                Ok(decisions) => decisions,
                Err(note) => return again(note),
            };
            // Issue #94: Run after waits for the PRs of the Items the card names.
            let runs_after = if *run_after {
                match plan_files::run_after(state, item_id, &card.overlaps) {
                    Ok(first) => first,
                    Err(note) => return again(note),
                }
            } else {
                Vec::new()
            };
            // Issue #87: Approve's text is the user's note, which starts no new plan round.
            let user_note = text
                .as_deref()
                .map(str::trim)
                .filter(|note| !note.is_empty());
            if user_note.is_some_and(|note| note.len() > plan_card::MAX_NOTE) {
                return again(plan_card::NOTE_TOO_LONG);
            }
            let line = routing::RoutingEvent::Plan {
                item: item_id.clone(),
                round: plan.rounds,
                outcome: routing::PlanOutcome::Approved,
            }
            .at(now);
            let plan = it.plan.as_mut()?;
            plan.approved = Some(PlanApprover::User);
            plan.decisions = decisions;
            plan.runs_after = runs_after;
            plan.note = user_note.map(str::to_owned);
            // The card's own wait goes; any other `next` (a hold, the planner's block) stays
            // for `startable_once_approved` to read.
            if it.next.as_deref() == Some(WAITS_FOR_ANSWER) {
                it.next = None;
            }
            planner::startable_once_approved(item_id, it, &state.questions, inbox);
            it.add_line(
                now,
                user_note.map_or_else(
                    || plan_review::APPROVED_BY_YOU.to_owned(),
                    plan_review::approved_with_note,
                ),
            );
            Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, None),
                events: vec![line],
                ..Patch::default()
            }))
        }
        PlanVerdictOfUser::Change => {
            if ctx.write_guard {
                return again(NOTHING_SENT);
            }
            if planner_busy(item) {
                return again(plan_review::PLANNER_WORKS);
            }
            let name = WorkerName::of_item_as(it, Some(super::worker::Role::Plan));
            let plan = it.plan.as_mut()?;
            plan.rounds = 0;
            plan.shortened = false;
            plan.tools_sent_back = false;
            plan.size_sent_back = false;
            plan.reviewing = None;
            if it.next.as_deref() == Some(WAITS_FOR_ANSWER) {
                it.next = None;
            }
            it.add_line(now, plan_review::CHANGED_BY_YOU.to_owned());
            let words = text.as_deref().unwrap_or_default();
            let work = to_the_planner(item_id, it, plan_review::feedback_text(words), now);
            let note = name.map(|name| relay::sent_to(&name));
            Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, note),
                work,
                ..Patch::default()
            }))
        }
        PlanVerdictOfUser::Stop => {
            // The refused plan goes at once (whole-branch review I3): no later rule (a board's
            // line over "plan refused", a new Run's carry) can send it to the reviewer or a
            // Worker, and the Item's next start is its planner's, a fresh plan.
            it.plan = None;
            it.class = Class::Blocked;
            it.next = Some(planner::PLAN_REFUSED.to_owned());
            it.add_line(now, plan_review::REFUSED_BY_YOU.to_owned());
            Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, None),
                ..Patch::default()
            }))
        }
    }
}

/// What the answer `doc` (id `id`) to an Item's design route or pick `choice` `question`
/// (`asked`) does (spec §7), in [`take_hand_off`]'s order ([`items_answer`]: skipped, gone,
/// asked again or answered before, no live Run, a booting Run's awaited Board commit, a
/// clarify). The route: Generate, the Worker's own design or an `http(s)` URL is taken, nothing
/// else (the dispatch reads it: Generate starts the design Agent after the Yes, the others
/// fill `{design}`, `design::design_value`); [`design::EXISTING`] itself, or any other text,
/// is taken with [`design::NOT_A_URL`] and the route asked again under a new id (2C-U10).
/// The pick: an option (an artboard's name, issue #26), an `http(s)` URL or `Revise: <feedback>`
/// is taken (`design::pick_of`), nothing else (the dispatch reads it: a design starts the
/// Item's own Worker with it, a revise the design Agent again, issue #3); any other text, the revise option itself too, is taken
/// with [`design::NOT_A_PICK`] and the pick asked again under a new id.
fn take_design(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
    board: BoardCommit,
) -> Option<Taking> {
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let refused = if design::is_route(asked) {
        design::route_of(answer).err()
    } else {
        design::pick_of(asked, answer).err()
    };
    match refused {
        None => Take::Plain.taking(id, doc, now),
        Some(note) => asked_again(state, inbox, (id, doc), item_id.as_str(), asked, note, now),
    }
}

/// What the answer `doc` (id `id`) to an Item's On Hold proposal `question` (`asked`) does
/// (spec §7, 2C-U11), in [`take_hand_off`]'s order ([`items_answer`]: skipped, gone, asked
/// again or answered before, no live Run, a booting Run's awaited Board commit, a clarify).
///
/// - Yes: every blocker the proposal names is an Item of the Run now `done` (closed before
///   the Yes): [`SUPERSEDED`], nothing written, its "waits for your answer" cleared; for a
///   Worker's `BLOCKED:` proposal whose Worker waits on it, that Worker is held
///   ([`hold_the_worker`]) and the continue `confirm` asked at once (2C-U13). Else taken,
///   and in the same patch the Item `blocked` with `next` [`hold::PUTTING_ON_HOLD`] (so
///   neither the dispatch nor a fresh board row's carry starts it,
///   `carry::blocked_by_the_batch`), the Class it had in `item.classBeforeHold` (cleared on
///   one `blocked` already), and [`Work::Hold`] of every half (`hold::hold_order`): under
///   the write guard too (the client holds each mutation and says so, 2C-U5); its live
///   Worker held ([`hold_the_worker`]).
/// - No: taken; the Item goes on as it was (its "waits for your answer" cleared). A
///   Worker's `BLOCKED:` proposal whose Worker waits on it runs the 2A path
///   (`rules::blocked_end`, Task 10).
/// - Any other text: taken with [`ANSWER_YES_OR_NO`], and the proposal asked again under a
///   new id.
#[expect(
    clippy::too_many_lines,
    reason = "one route per answer (Yes, No, any other text), each its own patch"
)]
fn take_proposal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let guarded = ctx.write_guard;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let said = YesNo::read(answer);
    let mut next = state.clone();
    let item = next.items.get_mut(item_id)?;
    let proposed = item
        .repo_name()
        .and_then(|repo| hold::proposed(asked, &repo));
    // A Worker's `BLOCKED:` proposal (Task 10), while its Worker still waits on it.
    let workers_reason = proposed
        .as_ref()
        .and_then(|proposed| match &proposed.source {
            BlockerSource::Worker(reason) => Some(reason.clone()),
            BlockerSource::DependsOn => None,
        })
        .filter(|_| {
            item.worker
                .as_ref()
                .is_some_and(|worker| worker.state == WorkerState::Blocked)
        });
    if said == Some(YesNo::Yes) {
        // Every blocker closed: nothing to hold on. One of several closed is the poll's to
        // drop (`HoldOrder::after_reads`), the rest still held.
        let closed = proposed.as_ref().is_none_or(|proposed| {
            !proposed.blockers.is_empty()
                && proposed.blockers.iter().all(|blocker| {
                    state
                        .items
                        .get(&ItemId::of_issue(&blocker.repo, blocker.number))
                        .is_some_and(|blocking| blocking.class == Class::Done)
                })
        });
        let proposed = proposed.filter(|_| !closed);
        let (Some(key), Some(proposed)) = (item.issue_key(), proposed) else {
            if workers_reason.is_none() {
                // Superseded: the Item goes on as a No leaves it.
                if item.next.as_deref() == Some(WAITS_FOR_ANSWER) {
                    item.next = None;
                }
                return Some(Taking::Taken(Patch {
                    state: Some(next),
                    inbox: taken(id, doc, now, Some(SUPERSEDED.to_owned())),
                    ..Patch::default()
                }));
            }
            // Superseded, its blockers closed before the Yes: the Worker that waits on them
            // is held and asked to continue at once (2C-U13), as when they close later.
            let work = hold_the_worker(item_id, item);
            item.class_before_hold = (item.class != Class::Blocked).then_some(item.class);
            item.class = Class::Blocked;
            item.next = None;
            let question = hold::continue_question(item_id, &item.n.to_string(), now);
            let again = ask(
                &mut next,
                &state.questions,
                inbox,
                item_id.as_str(),
                question,
            )?;
            return Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, Some(SUPERSEDED.to_owned())),
                asked: vec![again],
                work: work.into_iter().collect(),
                ..Patch::default()
            }));
        };
        let mut work = vec![Work::Hold(hold::hold_order(item_id, item, key, &proposed))];
        work.extend(hold_the_worker(item_id, item));
        // Written, or cleared: an earlier hold's Class is never given back by this one.
        item.class_before_hold = (item.class != Class::Blocked).then_some(item.class);
        item.class = Class::Blocked;
        item.next = Some(hold::PUTTING_ON_HOLD.to_owned());
        return Some(Taking::Taken(Patch {
            state: Some(next),
            inbox: taken(id, doc, now, None),
            work,
            ..Patch::default()
        }));
    }
    if said == Some(YesNo::No) {
        if item.next.as_deref() == Some(WAITS_FOR_ANSWER) {
            item.next = None;
        }
        // A Worker's No runs the 2A path as it ran before the proposal (2C-U11).
        let ended = match workers_reason {
            Some(reason) => blocked_end(
                state,
                inbox,
                item_id,
                &mut next,
                (Trigger::Blocked, &reason),
                now,
                (guarded, ctx.workspace.unwrap_or(state)),
            ),
            None => Patch::default(),
        };
        return Some(Taking::Taken(Patch {
            state: Some(next),
            inbox: taken(id, doc, now, None),
            ..ended
        }));
    }
    asked_again(
        state,
        inbox,
        (id, doc),
        item_id.as_str(),
        asked,
        ANSWER_YES_OR_NO,
        now,
    )
}

/// The Yes of an On Hold proposal on `item` (id `id`) holds its live Worker: `done` (its turn
/// ended; `commands::stop_live` would set it `failed`), its `delivered` and pending work
/// cleared, and stopped by a [`Work::Stop`] beside the hold, never as its `then` (the actor
/// refuses a stop under the guard and drops its `then`, while the hold runs). One with a
/// session is `held` (2C-U13): the continue Yes resumes it ([`resume_held`]), whichever
/// source found the blockers. Nothing for an Item with no live Worker.
fn hold_the_worker(id: &ItemId, item: &mut Item) -> Option<Work> {
    let worker = item
        .worker
        .as_mut()
        .filter(|worker| worker.state.is_live())?;
    worker.state = WorkerState::Done;
    worker.delivered = false;
    worker.pending = None;
    worker.held = worker.session_id.is_some();
    worker.id.clone().map(|job| Work::Stop {
        item: id.clone(),
        id: job,
        then: None,
    })
}

/// How an answer is taken that changes nothing but its own doc: an answer to an Item's own
/// Question (the design route or pick) not read for its words
/// ([`items_answer`]), or one whose words need nothing more.
enum Take {
    /// Taken with this note, nothing else.
    Noted(&'static str),
    /// Taken with no note, nothing else (a clarify; an accepted route or pick).
    Plain,
    /// Left untaken: a booting Run awaits its Board commit (the actor takes it after).
    Untaken,
}

impl Take {
    /// The taking of the answer `doc` (id `id`) at `now`.
    fn taking(self, id: &InboxId, doc: &InboxDoc, now: &Timestamp) -> Option<Taking> {
        match self {
            Take::Noted(note) => Some(noted(id, doc, now, Some(note))),
            Take::Plain => Some(noted(id, doc, now, None)),
            Take::Untaken => None,
        }
    }
}

/// The Item and the words of the answer `doc` (id `id`) to the Item's own Question
/// `question` (`asked`), in [`take_answer`]'s order: a second answer to it, or one to an
/// Item gone or ended, is [`SUPERSEDED`]; with no live Run [`NO_BATCH_IS_OPEN`]; while a
/// booting Run awaits its Board commit it waits; a clarify is taken, nothing else. (A
/// skipped Item's Questions went with the skip: `take_answer` notes [`ITEM_SKIPPED`] before.)
fn items_answer<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &'a InboxDoc),
    question: &QuestionId,
    asked: &'a Question,
    board: BoardCommit,
) -> Result<(&'a ItemId, &'a str), Take> {
    answer_of_an_item(state, inbox, (id, doc), question, asked, board, false)
}

/// [`items_answer`], where `after_done` lets a `done` or skipped Item take it (the "Part of"
/// `choice`, asked as its Item ends; a clean-up card, asked after a merge or a skip).
fn answer_of_an_item<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &'a InboxDoc),
    question: &QuestionId,
    asked: &'a Question,
    board: BoardCommit,
    after_done: bool,
) -> Result<(&'a ItemId, &'a str), Take> {
    let InboxDoc::Answer {
        answer, clarify, ..
    } = doc
    else {
        return Err(Take::Untaken);
    };
    if answered_before(inbox, id, question, asked) {
        return Err(Take::Noted(SUPERSEDED));
    }
    let ended = |item: &&ItemId| {
        state
            .items
            .get(*item)
            .is_none_or(|live| matches!(live.class, Class::Skipped | Class::Done) && !after_done)
    };
    let Some(item_id) = asked.item().filter(|item| !ended(item)) else {
        return Err(Take::Noted(SUPERSEDED));
    };
    let run_live = state.workspace.live().is_some();
    if !run_live {
        return Err(Take::Noted(NO_BATCH_IS_OPEN));
    }
    if board.holds(state) {
        return Err(Take::Untaken);
    }
    if *clarify {
        return Err(Take::Plain);
    }
    Ok((item_id, answer.as_str()))
}

/// The Item and the words of the answer `doc` (id `id`) to a card of fixed options `question`
/// (`asked`): an Ask me card, a failure card, an own step's card (Ruling R10 of P4). As
/// [`answer_of_an_item`], but a clarify is refused with [`ONE_OF_ITS_OPTIONS`] (it parks no
/// Item, `park::parked`), and no live batch is needed: the card acts on its Item alone, a loose
/// Item's or a running one's of a batch that ended too.
fn fixed_card_answer<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &'a InboxDoc),
    question: &QuestionId,
    asked: &'a Question,
    board: BoardCommit,
    after_done: bool,
) -> Result<(&'a ItemId, &'a str), Take> {
    let InboxDoc::Answer {
        answer, clarify, ..
    } = doc
    else {
        return Err(Take::Untaken);
    };
    if answered_before(inbox, id, question, asked) {
        return Err(Take::Noted(SUPERSEDED));
    }
    let ended = |item: &&ItemId| {
        state
            .items
            .get(*item)
            .is_none_or(|live| matches!(live.class, Class::Skipped | Class::Done) && !after_done)
    };
    let Some(item_id) = asked.item().filter(|item| !ended(item)) else {
        return Err(Take::Noted(SUPERSEDED));
    };
    if board.holds(state) {
        return Err(Take::Untaken);
    }
    if *clarify {
        return Err(Take::Noted(ONE_OF_ITS_OPTIONS));
    }
    Ok((item_id, answer.as_str()))
}

/// Whether `question` (id `qid`) is a card of fixed options: an Ask me card, a failure card or
/// an own step's card, a REPORT card (Rulings R10 and R17 of P4).
#[must_use]
pub(crate) fn is_fixed_card(state: &HudState, qid: &QuestionId, question: &Question) -> bool {
    ask_me::is_ask_card(qid, question)
        || if_fails::is_fail_card(qid, question)
        || research::is_report(qid, question)
        || super::rules::own_steps::is_own_card(state, qid, question)
}

/// An answer to an end card (P3 Task 6, `batch_report::is_end_card`), in [`items_answer`]'s
/// order (a second answer [`SUPERSEDED`]). "Leave it blocked": the Item counts as ended, left
/// blocked (`Item.leftBlocked`, the line [`batch_report::LEFT_BLOCKED_LINE`]), its worktrees
/// cleaned up as a skipped Item's (`rules::skip_clean_up`, bounded resources Task 3), and the
/// end pass of this commit may end its batch. "Retry": the Item's `retry`, as the command takes it
/// (`commands::take_command`), its note on this answer. Other text: noted
/// [`pr_merge::NOT_AN_OPTION`] and asked again under a new id.
fn take_end_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let words = answer.trim();
    if words.eq_ignore_ascii_case(batch_report::LEAVE_IT_BLOCKED) {
        return left_blocked(state, (id, doc), item_id, ctx);
    }
    if words.eq_ignore_ascii_case(batch_report::RETRY) {
        return retried_by_the_answer(state, inbox, (id, doc), item_id, ctx, board);
    }
    if words.eq_ignore_ascii_case(batch_report::MERGE_WITHOUT_A_REVIEWER)
        && matches!(asked, Question::Choice { options, .. } if options.iter().any(|option| option == batch_report::MERGE_WITHOUT_A_REVIEWER))
    {
        return merged_without_a_reviewer(state, (id, doc), item_id, now);
    }
    asked_again(
        state,
        inbox,
        (id, doc),
        &batch_report::end_prefix(item_id),
        asked,
        pr_merge::NOT_AN_OPTION,
        now,
    )
}

/// An end card's "Merge without a reviewer" (issue #141) on Item `item_id`: a line on its PR's
/// head (one per answer, so a new answer asks MERGE? again, `pr_merge::waived_after_the_ask`)
/// says the user waives the review there, and the PR is read again, whose read asks the
/// merge card's question (MERGE?, `pr_merge::readiness_with`). A PR gone meanwhile leaves the
/// answer superseded.
fn merged_without_a_reviewer(
    state: &HudState,
    (id, doc): (&InboxId, &InboxDoc),
    item_id: &ItemId,
    now: &Timestamp,
) -> Option<Taking> {
    let mut next = state.clone();
    let item = next.items.get_mut(item_id)?;
    let head12 = item
        .pr
        .as_ref()
        .and_then(|pr| pr.head.as_deref())
        .and_then(|head| head.get(..12))
        .map(str::to_owned);
    let key = item.pr_key(item_id).filter(|_| item.class.follows_a_pr());
    let (Some(head12), Some(key)) = (head12, key) else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    item.add_line(now, pr_merge::without_reviewer_line(&head12));
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        work: vec![Work::ReadPr {
            item: item_id.clone(),
            key,
        }],
        ..Patch::default()
    }))
}

/// The answer `doc` (id `id`) that is Item `item_id`'s `retry` (an end card's Retry, a failure
/// card's): the `retry` as the command takes it (`commands::take_command`), its note on this
/// answer.
fn retried_by_the_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    item_id: &ItemId,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let retry = InboxDoc::Command {
        flow: None,
        command: CommandType::Retry,
        item: Some(item_id.clone()),
        on: None,
        at: doc.at().clone(),
        done_at: None,
        note: None,
    };
    let note = |patch: &Patch| {
        patch.inbox.get(id).and_then(|taken| match taken {
            InboxDoc::Command { note, .. } => note.clone(),
            _ => None,
        })
    };
    Some(
        match super::commands::take_command(state, inbox, id, &retry, board, ctx)? {
            Taking::Taken(mut patch) => {
                let note = note(&patch);
                patch.inbox.extend(taken(id, doc, now, note));
                Taking::Taken(patch)
            }
            Taking::Stops(mut patch) => {
                let note = note(&patch);
                patch.inbox.extend(taken(id, doc, now, note));
                Taking::Stops(patch)
            }
            Taking::Begins { mut patch, begin } => {
                let note = note(&patch);
                patch.inbox.extend(taken(id, doc, now, note));
                Taking::Begins { patch, begin }
            }
        },
    )
}

/// An answer to an own step's card (P4 Task 5, `rules::own_steps`): the gate's (Go on, Stop),
/// the Ask me card's (Run it, Skip it, Stop), the failure card's (Retry, Skip this step, Leave
/// it blocked), in [`items_answer`]'s order (a second answer, or one to a card no record holds
/// any more, [`SUPERSEDED`]). A merged Item's card (after the merge) is taken once it is done.
/// Other text and a clarify: refused with [`ONE_OF_ITS_OPTIONS`] (Ruling R10 of P4).
fn take_own_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    // Only a card after the merge is answered on a done Item (review M3).
    let after_merge = asked
        .item()
        .and_then(|item| state.items.get(item))
        .and_then(|item| crate::domain::own_step::card_of(item, question))
        .is_some_and(|run| run.point == crate::domain::flow::OwnPoint::AfterMerge);
    let (item_id, answer) =
        match fixed_card_answer(state, inbox, (id, doc), question, asked, board, after_merge) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    match super::rules::own_steps::card_answered(
        state,
        inbox,
        (item_id, question),
        answer,
        (ctx.write_guard, now),
    ) {
        None => Some(noted(id, doc, now, Some(SUPERSEDED))),
        Some(Ok(patch)) => Some(Taking::Taken(Patch {
            inbox: taken(id, doc, now, None),
            ..cleaned_if_left_blocked(state, item_id, patch, ctx)
        })),
        // Ruling R10 of P4: no free answer; the card stays as it was asked.
        Some(Err(())) => Some(noted(id, doc, now, Some(ONE_OF_ITS_OPTIONS))),
    }
}

/// `patch` of an own step's card on Item `item_id` with the clean up of the Item when its
/// answer left it blocked (the card's "Leave it blocked": it ended, as on the end card,
/// [`left_blocked`]).
fn cleaned_if_left_blocked(
    state: &HudState,
    item_id: &ItemId,
    mut patch: Patch,
    ctx: &WorkContext<'_>,
) -> Patch {
    let was = state
        .items
        .get(item_id)
        .is_some_and(|item| item.left_blocked);
    if let Some(item) = patch
        .state
        .as_mut()
        .and_then(|next| next.items.get_mut(item_id))
        .filter(|item| item.left_blocked && !was)
    {
        patch.work.extend(skip_clean_up(state, item_id, item, ctx));
    }
    patch
}

/// "Leave it blocked" on Item `item_id`'s end card or failure card, the answer `doc` (`id`):
/// the Item counts as ended, left blocked (`Item.leftBlocked`, the line
/// [`batch_report::LEFT_BLOCKED_LINE`]), and its worktrees are cleaned up as a skipped Item's
/// (`rules::skip_clean_up`: a live Worker or Agent stopped first, work that is not pushed asks
/// Keep or Remove, the write guard writes "would clean up" only; bounded resources, Task 3).
fn left_blocked(
    state: &HudState,
    (id, doc): (&InboxId, &InboxDoc),
    item_id: &ItemId,
    ctx: &WorkContext<'_>,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let mut next = state.clone();
    let item = next.items.get_mut(item_id)?;
    item.left_blocked = true;
    item.add_line(now, batch_report::LEFT_BLOCKED_LINE.to_owned());
    let work = skip_clean_up(state, item_id, item, ctx);
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        work,
        ..Patch::default()
    }))
}

/// An answer to a failure card (P4 Task 4, D11, `rules::if_fails`), in [`items_answer`]'s order
/// (a second answer, or one to an Item no longer blocked by a step's fail, [`SUPERSEDED`]):
/// Retry is the Item's `retry` (it reads the flow again, D3); Skip this step (only where the
/// card offers it) goes on to the next step (`if_fails::skip_failed`); Leave it blocked counts
/// the Item as ended, as the end card's answer. Other text and a clarify: refused with
/// [`ONE_OF_ITS_OPTIONS`], the card left as it was (Ruling R10 of P4). No live batch is needed.
fn take_fail_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) =
        match fixed_card_answer(state, inbox, (id, doc), question, asked, board, false) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    let Some((step, skip)) = if_fails::open_failure(state, inbox, item_id) else {
        return Some(noted(id, doc, now, Some(SUPERSEDED)));
    };
    let words = answer.trim();
    let said = |option: &str| words.eq_ignore_ascii_case(option);
    if said(if_fails::RETRY) {
        return retried_by_the_answer(state, inbox, (id, doc), item_id, ctx, board);
    }
    if said(if_fails::LEAVE_IT_BLOCKED) {
        return left_blocked(state, (id, doc), item_id, ctx);
    }
    if skip && said(if_fails::SKIP_THIS_STEP) {
        let mut next = state.clone();
        let item = next.items.get_mut(item_id)?;
        let why = SkipWhy::Failed(item.next.clone().unwrap_or_default());
        if step == BuiltInStep::Review {
            if_fails::rule_on_failed_review(state, inbox, item);
        }
        let work = if_fails::skip_failed(state, inbox, (item_id, item), (step, why), ctx)?;
        return Some(Taking::Taken(Patch {
            state: Some(next),
            inbox: taken(id, doc, now, None),
            work,
            ..Patch::default()
        }));
    }
    // Ruling R10 of P4: no free answer; the card stays as it was asked.
    Some(noted(id, doc, now, Some(ONE_OF_ITS_OPTIONS)))
}

/// An answer to an Ask me card (P4 Task 4, D10, `rules::ask_me`), in [`items_answer`]'s order
/// (a second answer, or one to a card its Item no longer waits on, [`SUPERSEDED`]): Run it, Skip
/// it (only where the card offers it) or Stop, as `ask_me::answered` takes them. Other text and
/// a clarify: refused with [`ONE_OF_ITS_OPTIONS`], the card left as it was (Ruling R10 of P4).
/// No live batch is needed.
fn take_ask_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    // Step 14's card is asked on a merged Item (Ruling R7): its answer is taken once it is done.
    let after_done = ask_me::card_step(question, asked) == Some(BuiltInStep::AfterMerge);
    let (item_id, answer) =
        match fixed_card_answer(state, inbox, (id, doc), question, asked, board, after_done) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    let Some((step, skip)) = ask_me::open_card(state, inbox, item_id, question) else {
        return Some(noted(id, doc, now, Some(SUPERSEDED)));
    };
    let words = answer.trim();
    let said = |option: &str| words.eq_ignore_ascii_case(option);
    let choice = if said(ask_me::RUN_IT) {
        ask_me::Answer::RunIt
    } else if skip && said(ask_me::SKIP_IT) {
        ask_me::Answer::SkipIt
    } else if said(ask_me::STOP) && step != BuiltInStep::AfterMerge {
        ask_me::Answer::Stop
    } else {
        // Ruling R10 of P4: no free answer; the card stays as it was asked.
        return Some(noted(id, doc, now, Some(ONE_OF_ITS_OPTIONS)));
    };
    let patch = ask_me::answered(state, inbox, item_id, choice, ctx)?;
    Some(Taking::Taken(Patch {
        inbox: taken(id, doc, now, None),
        ..patch
    }))
}

/// The answer to Item `id`'s reviewer card (`review-<item>-<k>`, P2 Task 7: a reviewer of the
/// Review step did not run twice): Yes goes on without it, No blocks the Item
/// (`rules::review_card_answered`). A second answer, an Item gone, or a card the step no
/// longer asks is [`SUPERSEDED`]; any other text [`ANSWER_YES_OR_NO`].
fn take_review_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let yes = match YesNo::read(answer) {
        Some(YesNo::Yes) => true,
        Some(YesNo::No) => false,
        None => return Take::Noted(ANSWER_YES_OR_NO).taking(id, doc, now),
    };
    let Some(mut patch) = review_card_answered(state, inbox, item_id, yes, ctx) else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    patch.inbox.extend(taken(id, doc, now, None));
    Some(Taking::Taken(patch))
}

/// The answer to Item `id`'s split card (`split-<item>-<k>`, issue #37: the user's part of a
/// blocked Item as a sub-issue), in [`items_answer`]'s order: "Yes, make the sub-issue", "No,
/// wait for the blocker", or the user's own text (the sub-issue's title, and on the next lines
/// what it covers), `rules::splits::answered`'s. An empty answer is refused with
/// [`split::EMPTY_ANSWER`], the card left as it was; a card whose draft holds no proposal, or an
/// Item gone, is [`SUPERSEDED`].
fn take_split_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let Some(said) = split::Said::read(answer) else {
        return Take::Noted(split::EMPTY_ANSWER).taking(id, doc, now);
    };
    let Some(mut patch) = split::proposal_of(asked)
        .and_then(|proposal| splits::answered(state, item_id, &proposal, said, now))
    else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    patch.inbox.extend(taken(id, doc, now, None));
    Some(Taking::Taken(patch))
}

/// The answer to Item `id`'s dispute card (`dispute-<item>-<k>`, issue #31: the Worker disputes
/// a review finding): "Worker is right: drop this finding", "Reviewer is right: apply it" or the
/// user's own words, its ruling (`rules::disputes::answered`). As a card of fixed options it
/// needs no live batch; a clarify is refused with [`dispute::NO_CLARIFY`] and an empty answer
/// with [`dispute::EMPTY_ANSWER`], the card left as it was. A second answer, an Item gone, or a
/// card no longer waiting (a newer end's) is [`SUPERSEDED`].
fn take_dispute_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) =
        match fixed_card_answer(state, inbox, (id, doc), question, asked, board, false) {
            Ok(found) => found,
            Err(Take::Noted(ONE_OF_ITS_OPTIONS)) => {
                return Take::Noted(dispute::NO_CLARIFY).taking(id, doc, now);
            }
            Err(take) => return take.taking(id, doc, now),
        };
    let Some(ruling) = dispute::Ruling::read(answer) else {
        return Take::Noted(dispute::EMPTY_ANSWER).taking(id, doc, now);
    };
    let Some(mut patch) = disputes::answered(state, inbox, (item_id, question), ruling, ctx) else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    patch.inbox.extend(taken(id, doc, now, None));
    Some(Taking::Taken(patch))
}

/// An answer to a branch card (`branch-<item>-<k>`, P2 Task 9: a stale remote branch), in
/// [`items_answer`]'s order: Yes or No goes to `rules::branch_card_answered`; other text is
/// noted [`ANSWER_YES_OR_NO`]; an Item that no longer waits on it notes [`SUPERSEDED`].
fn take_branch_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let yes = match YesNo::read(answer) {
        Some(YesNo::Yes) => true,
        Some(YesNo::No) => false,
        None => return Take::Noted(ANSWER_YES_OR_NO).taking(id, doc, now),
    };
    let Some(mut patch) = publish::card_head(asked)
        .and_then(|(branch, _)| branch_card_answered(state, item_id, branch, yes, ctx))
    else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    patch.inbox.extend(taken(id, doc, now, None));
    Some(Taking::Taken(patch))
}

/// An answer to the QA decision card (`<item>-qa-need-<k>`, issue #77), in [`items_answer`]'s
/// order: Skip QA or Run QA anyway goes to `rules::qa_decision::answered`; any other text is
/// noted [`ONE_OF_ITS_OPTIONS`], the card left open; a card whose decision moved on
/// [`SUPERSEDED`].
fn take_qa_decision(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let Some(choice) = QaChoice::read(answer) else {
        return Some(noted(id, doc, now, Some(ONE_OF_ITS_OPTIONS)));
    };
    let Some(mut patch) = qa_decision::answered(state, inbox, item_id, question, choice, ctx)
    else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    patch.inbox.extend(taken(id, doc, now, None));
    Some(Taking::Taken(patch))
}

/// An answer to a claim card (`claim-<item>-<k>`, issue #12: another person's issue), in
/// [`items_answer`]'s order: Yes or No goes to `rules::claim_card_answered`; other text is noted
/// [`ANSWER_YES_OR_NO`].
fn take_claim_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let yes = match YesNo::read(answer) {
        Some(YesNo::Yes) => true,
        Some(YesNo::No) => false,
        None => return Take::Noted(ANSWER_YES_OR_NO).taking(id, doc, now),
    };
    let others = claim::card_others(asked);
    let Some(mut patch) = claim_card_answered(state, item_id, &others, yes, now) else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    patch.inbox.extend(taken(id, doc, now, None));
    Some(Taking::Taken(patch))
}

/// An answer to an older store's ceiling card (spec §8.6, `routing::is_ceiling_card`), in
/// [`items_answer`]'s order (a second answer [`SUPERSEDED`]; it waits while a booting Run
/// awaits its Board commit). Issue #108: no session goes past the ceiling, so whatever it says
/// the offer goes (`Route::decline`), nothing starts and the Item stays `blocked`; any answer
/// but "Leave it blocked" is noted [`CEILING_REFUSED`]. It is not the end card's "Leave it
/// blocked" (`Item.leftBlocked` stays unset). An offer the Item moved on from is
/// [`SUPERSEDED`].
fn take_ceiling(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let leave = routing::is_leave_it_blocked(answer);
    let offered = state
        .items
        .get(item_id)
        .and_then(|item| item.route.as_ref())
        .and_then(|route| route.offered().map(routing::PendingEscalation::target));
    let Some(tier) = offered else {
        return Take::Noted(SUPERSEDED).taking(id, doc, now);
    };
    let mut next = state.clone();
    next.items.get_mut(item_id)?.route.as_mut()?.decline();
    let event = routing::RoutingEvent::Card {
        item: item_id.clone(),
        card: routing::CardKind::Ceiling,
        tier,
        answer: Some(routing::CardAnswer::No),
    }
    .at(now);
    let note = (!leave).then(|| CEILING_REFUSED.to_owned());
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, note),
        events: vec![event],
        ..Patch::default()
    }))
}

/// The note of an answer that asks an older store's ceiling card for a session past the
/// ceiling (issue #108).
pub(crate) const CEILING_REFUSED: &str =
    "refused: no session goes above the highest model; raise it in Settings to go higher";

/// An answer to a window card (spec §8.7, `routing::is_window_card`), in [`items_answer`]'s
/// order (a second answer [`SUPERSEDED`]; it waits while a booting Run awaits its Board
/// commit). Yes: the start it held passes the ask rule once, at its cell (`Route::pass_window`;
/// the dispatch, or the window's own step after the commit, starts it); the hold rule still
/// binds it (D16: "hold all starts above"), and it starts once the usage is back under it.
/// No ("No, wait for the reset", or an older card's "No"; `routing::window_answer`): the Item
/// waits until the window resets (`Route::hold_for_window`, the reading's reset,
/// else `routing::WINDOW_FRESH` on), its `next` [`routing::waits_for_the_window`]; the Run
/// wakes then and the rule applies afresh, as a `retry` makes it. Other text: noted
/// [`ANSWER_YES_OR_NO`] and asked again under a new id. Each answer's routing line.
fn take_window(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
    board: BoardCommit,
) -> Option<Taking> {
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    let Some(said) = routing::window_answer(answer) else {
        return asked_again(
            state,
            inbox,
            (id, doc),
            &routing::window_prefix(item_id),
            asked,
            ANSWER_YES_OR_NO,
            now,
        );
    };
    let mut next = state.clone();
    let item = next.items.get_mut(item_id)?;
    let bounds = bounds_of(inbox, &item.repo);
    // The card's line names the cell the held start runs on: the route's next start, never
    // the cell an ended Worker's session ran on, which the Item shows (`worker::shown_tier`).
    let tier = item
        .route
        .as_ref()
        .map(|route| route.next_start(&bounds).0)
        .or(item.tier)
        .or_else(|| item.rating.as_ref().map(|rating| rating.tier));
    if item.route.is_none()
        && let Some(rated) = item.rating.as_ref().map(|rating| rating.tier)
    {
        // A first start's route is made at its commit; the card's answer is kept on it now.
        item.route = Some(Route::new(rated, &bounds));
    }
    let route = item.route.as_mut()?;
    let answer = if said == YesNo::Yes {
        route.pass_window();
        routing::CardAnswer::Yes
    } else {
        let agent = state.workspace.usage.as_ref();
        let named = agent.and_then(|agent| match routing::window_of_card(asked) {
            Some(routing::WindowName::FiveHour) => agent.five_hour.as_ref(),
            _ => agent.seven_day.as_ref(),
        });
        let until = named
            .map(|window| window.resets_at.clone())
            .filter(|until| until.epoch_millis() > now.epoch_millis())
            .unwrap_or_else(|| held_for_a_while(now));
        route.hold_for_window(until.clone());
        item.next = Some(routing::waits_for_the_window(&routing::resets_text(&until)));
        routing::CardAnswer::No
    };
    let events = tier
        .map(|tier| {
            routing::RoutingEvent::Card {
                item: item_id.clone(),
                card: routing::CardKind::Window,
                tier,
                answer: Some(answer),
            }
            .at(now)
        })
        .into_iter()
        .collect();
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, None),
        events,
        ..Patch::default()
    }))
}

/// An answer to a merge `choice` (Plan 3A Task 12, `pr_merge::is_merge_ask`), in
/// [`items_answer`]'s order. "Merge now…": taken, and the Item's PR read again
/// ([`Work::ReadPr`]): the read merges at the head the Question's id binds
/// (`pr_merge::bound_head`) when it is still the head, else asks again on the new one.
/// "Wait…": taken, nothing else. Other text: noted [`pr_merge::NOT_AN_OPTION`] and asked
/// again under a new id that keeps its head (`merge-<item id>-<head12>-<k>`).
fn take_merge_ask(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let (item_id, answer) = match items_answer(state, inbox, (id, doc), question, asked, board) {
        Ok(found) => found,
        Err(take) => return take.taking(id, doc, now),
    };
    match pr_merge::merge_answer(answer, asked) {
        MergeAnswer::MergeNow => {
            let read = state
                .items
                .get(item_id)
                .filter(|item| item.class.follows_a_pr())
                .and_then(|item| item.pr_key(item_id))
                .map(|key| Work::ReadPr {
                    item: item_id.clone(),
                    key,
                });
            Some(Taking::Taken(Patch {
                inbox: taken(id, doc, now, None),
                work: read.into_iter().collect(),
                ..Patch::default()
            }))
        }
        MergeAnswer::Wait => Take::Plain.taking(id, doc, now),
        // The cherry-pick PR's No (3A-U1): its merge is the user's, and the Item is done.
        MergeAnswer::No => {
            let mut next = state.clone();
            let Some((item, number)) = next
                .items
                .get_mut(item_id)
                .filter(|item| item.class == Class::CherryPick)
                .and_then(|item| {
                    let number = item.pr.as_ref()?.number;
                    Some((item, number))
                })
            else {
                // Its cherry-pick PR is gone meanwhile (closed, blocked): nothing to leave.
                return Take::Noted(SUPERSEDED).taking(id, doc, now);
            };
            let work = super::rules::left_to_you((state, inbox), (item_id, item), number, ctx);
            Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, None),
                work,
                ..Patch::default()
            }))
        }
        MergeAnswer::Other => {
            let base = pr_merge::ask_base(question, item_id)?;
            asked_again(
                state,
                inbox,
                (id, doc),
                &base,
                asked,
                pr_merge::NOT_AN_OPTION,
                now,
            )
        }
    }
}

/// An answer to a "Part of" `choice` (Plan 3A Task 13, `pr_merge::is_part_of`), in
/// [`items_answer`]'s order but for a `done` Item, which takes it. "Close it": taken, and
/// the issue closed ([`Work::CloseIssue`]); "Leave it open": taken, nothing else. Other
/// text: noted [`pr_merge::NOT_AN_OPTION`] and asked again under a new id.
fn take_part_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
    board: BoardCommit,
) -> Option<Taking> {
    let (item_id, answer) =
        match answer_of_an_item(state, inbox, (id, doc), question, asked, board, true) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    match pr_merge::part_of_answer(answer) {
        pr_merge::PartOfAnswer::Close => {
            let item = state.items.get(item_id)?;
            let key = item.issue_key()?;
            Some(Taking::Taken(Patch {
                inbox: taken(id, doc, now, None),
                work: vec![Work::CloseIssue {
                    item: item_id.clone(),
                    key,
                    comment: None,
                }],
                ..Patch::default()
            }))
        }
        pr_merge::PartOfAnswer::Leave => Take::Plain.taking(id, doc, now),
        pr_merge::PartOfAnswer::Other => asked_again(
            state,
            inbox,
            (id, doc),
            question.as_str(),
            asked,
            pr_merge::NOT_AN_OPTION,
            now,
        ),
    }
}

/// An answer to a clean-up `choice` (spec §5.6, `clean_up::is_clean_up`), in
/// [`items_answer`]'s order but for a `done` Item, which takes it. The card asks about one
/// worktree, its facts' (`clean_up::card_name`: the Worker's or an Agent's, P1 Task 16; the
/// Item's Worker for a card with none). "Keep": taken, the line `kept the worktree of <name>`,
/// and the clean up's step ended once every worktree's ended; "Remove": taken, and that
/// worktree's clean up sent again with `force` ([`Work::CleanUp`]: the work is removed all
/// the same). Other text:
/// noted [`clean_up::ANSWER_KEEP_OR_REMOVE`] and asked again under a new id. A remote device's
/// Remove never comes here: the protocol's gate refuses it (§10 rule 7).
fn take_clean_up(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
    board: BoardCommit,
) -> Option<Taking> {
    let (item_id, answer) =
        match answer_of_an_item(state, inbox, (id, doc), question, asked, board, true) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    let item = state.items.get(item_id)?;
    let name = clean_up::card_name(asked).or_else(|| WorkerName::of_item_as(item, None));
    match clean_up::answer_of(answer) {
        CleanUpAnswer::Keep => {
            let mut next = state.clone();
            let it = next.items.get_mut(item_id)?;
            if let Some(name) = &name {
                it.add_line(now, clean_up::kept(name));
            }
            if clean_ups_ended(&next, item_id, &next.items[item_id], false) {
                enter_step(next.items.get_mut(item_id)?, None, now);
            }
            Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, None),
                ..Patch::default()
            }))
        }
        CleanUpAnswer::Remove => Some(Taking::Taken(Patch {
            inbox: taken(id, doc, now, None),
            work: name
                .and_then(|name| clean_up_work_of(item_id, item, &name, true))
                .into_iter()
                .collect(),
            ..Patch::default()
        })),
        CleanUpAnswer::Other => asked_again(
            state,
            inbox,
            (id, doc),
            &clean_up::prefix(item_id),
            asked,
            clean_up::ANSWER_KEEP_OR_REMOVE,
            now,
        ),
    }
}

/// An answer to an umbrella's close `confirm` (Plan 3A Task 14, `umbrella::is_close_confirm`),
/// in [`answer_of_an_item`]'s order. Yes: taken, and the umbrella's children read again
/// ([`Work::ReadUmbrella`]: that read closes it with a fresh comment, once every child is
/// still closed); No: taken, nothing more this Run; other text:
/// noted [`ANSWER_YES_OR_NO`] and asked again under a new id.
fn take_umbrella_close(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
    board: BoardCommit,
) -> Option<Taking> {
    let (item_id, answer) =
        match answer_of_an_item(state, inbox, (id, doc), question, asked, board, false) {
            Ok(found) => found,
            Err(take) => return take.taking(id, doc, now),
        };
    let said = YesNo::read(answer);
    if said == Some(YesNo::Yes) {
        let item = state.items.get(item_id)?;
        let key = item.issue_key()?;
        return Some(Taking::Taken(Patch {
            inbox: taken(id, doc, now, None),
            work: vec![Work::ReadUmbrella {
                item: item_id.clone(),
                key,
            }],
            ..Patch::default()
        }));
    }
    if said == Some(YesNo::No) {
        return Take::Plain.taking(id, doc, now);
    }
    asked_again(
        state,
        inbox,
        (id, doc),
        item_id.as_str(),
        asked,
        ANSWER_YES_OR_NO,
        now,
    )
}

/// The answer `doc` (id `id`) taken with `note`, and its Question `asked` asked again under
/// a new id of `prefix` (`Question::ask_again`): the HUD closes an answered card.
pub(super) fn asked_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    prefix: &str,
    asked: &Question,
    note: &str,
    now: &Timestamp,
) -> Option<Taking> {
    let mut next = state.clone();
    let mut asking = asked.clone();
    asking.ask_again(now);
    let again = ask(&mut next, &state.questions, inbox, prefix, asking)?;
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, Some(note.to_owned())),
        asked: vec![again],
        ..Patch::default()
    }))
}

/// What a start card's answer `answer` does to the live batch (see [`take_answer`]): a
/// `start` Question's Start or Not now, or the old gate's Yes or No ([`start_card::said`]).
///
/// - A clarify picks no option: the batch waits on, its card open.
/// - Past the first Start, a later card (Ruling 3B-P6): Start admits its rows but the left-out
///   ones (the dispatch starts the Items), Not now leaves them all out ([`LEFT_OUT_ALL`]) and the
///   batch goes on (3B-U5). Either way each PR row it lists is read again (final review I4).
/// - The first Start opens the batch: its PRs and umbrellas are read again.
/// - Any Start sets `Item.startOn` of each kept row the answer's `rows` changed (D14): the
///   dispatch starts it on that Tier and machine.
/// - The first card's Not now starts nothing: the card is answered, the batch stays open, its
///   Items `todo` (Ruling 4a-1). The old gate's No closes the batch with [`STOPPED_AT_GATE`]
///   (`Taking::Stops`; its Items leave it as a close's do, Ruling R16).
/// - Any other text is taken with [`ANSWER_START_OR_NOT_NOW`] (the old gate's
///   [`ANSWER_YES_OR_NO`]) and the card is asked again under a new id.
fn take_gate(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    asked: &Question,
    ctx: &WorkContext<'_>,
) -> Taking {
    let now = ctx.wake.now;
    let only = |note: Option<&str>| noted(id, doc, now, note);
    let InboxDoc::Answer {
        question,
        answer,
        clarify,
        left_out,
        rows,
        ..
    } = doc
    else {
        return only(None);
    };
    let Some(stopped) = stopped(state, now) else {
        return only(Some(NO_BATCH_IS_OPEN));
    };
    if *clarify {
        return only(None);
    }
    let said = start_card::said(asked, answer);
    // The Reviews start card (Review desk Task 6a): Start opens its rows but the left-out ones;
    // Not now and a row left out leave the item for the next card, with no note.
    if let (Some(said), true) = (said, review_start::is_reviews(state)) {
        let mut working = state.clone();
        let start = said == start_card::Said::Start;
        review_start::answered(&mut working, (question, asked), start, left_out, now);
        review_start::drop_answered_cards(&mut working, inbox);
        if let Some(batch) = working.workspace.live_mut() {
            batch.state = BatchState::Open;
        }
        return Taking::Taken(Patch {
            state: (working != *state).then_some(working),
            inbox: taken(id, doc, now, None),
            ..Patch::default()
        });
    }
    let listed = start_card::listed(asked).unwrap_or_default();
    let mut working = state.clone();
    // D14's chips are a start card's: an old gate's answer sets no `startOn` (its `rows` never
    // passed `start_card::rows_refusal`, which checks a `start` card's only).
    let mut picked = Vec::new();
    if said == Some(start_card::Said::Start) && matches!(asked, Question::Start { .. }) {
        picked = chosen_rows(&mut working, inbox, &listed, left_out, rows);
    }
    // A card asked after the first Start is a later card (Ruling 3B-P6; this doc is untaken, so
    // it does not count): either way each PR row it lists is read again (final review I4): a
    // read is what ends one merged by hand while the card was open, as `follow::merged_step`
    // then says.
    if passed(state, inbox) && said.is_some() {
        let mut work: Vec<Work> = followed_prs(state)
            .into_iter()
            .filter(|(item, _)| listed.contains(item))
            .map(|(item, key)| Work::ReadPr { item, key })
            .collect();
        work.extend(picked);
        let note = (said == Some(start_card::Said::NotNow)).then(|| LEFT_OUT_ALL.to_owned());
        return Taking::Taken(Patch {
            state: (working != *state).then_some(working),
            inbox: taken(id, doc, now, note),
            work,
            ..Patch::default()
        });
    }
    match said {
        Some(start_card::Said::Start) => {
            if let Some(batch) = working.workspace.live_mut() {
                batch.state = BatchState::Open;
            }
            // Past the Start the app follows each PR (Plan 3A): its facts are read again now,
            // and each umbrella's children (Task 14): one whose children closed before it.
            let mut work = pr_reads(&working);
            work.extend(umbrella_reads(&working, inbox, ctx.write_guard, |_, _| {
                true
            }));
            work.extend(picked);
            Taking::Taken(Patch {
                state: Some(working),
                inbox: taken(id, doc, now, None),
                work,
                ..Patch::default()
            })
        }
        Some(start_card::Said::NotNow) if matches!(asked, Question::Start { .. }) => only(None),
        Some(start_card::Said::NotNow) => Taking::Stops(Patch {
            state: Some(stopped),
            inbox: taken(id, doc, now, Some(STOPPED_AT_GATE.to_owned())),
            ..Patch::default()
        }),
        None => {
            // Neither: the card is asked again under a new id, so the HUD shows a fresh card
            // (as `repo_asks` asks a trust `confirm` again).
            let note = if matches!(asked, Question::Start { .. }) {
                ANSWER_START_OR_NOT_NOW
            } else {
                ANSWER_YES_OR_NO
            };
            asked_again(
                state,
                inbox,
                (id, doc),
                &start_card::gate_prefix(state),
                asked,
                note,
                now,
            )
            .unwrap_or_else(|| only(Some(note)))
        }
    }
}

/// What a loose Item's start card's answer does (D5; Rulings R12, R33): Start clears the
/// Item's `heldForYes` and sets its `startOn` from the answer's `rows` (D14), so the commit's
/// dispatch starts it (an orphan start adopts the row of a start a close took back, Ruling
/// I-8); Not now, or a Start that leaves the row out, starts nothing: the Item stays loose and
/// held, and no card is asked again (`start_card::loose_cards`). A clarify changes nothing. Any other
/// text is taken with [`ANSWER_START_OR_NOT_NOW`] and the card is asked again under a new id.
/// Any device may answer it (§10 rule 7).
fn take_loose_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    asked: &Question,
    now: &Timestamp,
) -> Taking {
    let only = |note: Option<&str>| noted(id, doc, now, note);
    let InboxDoc::Answer {
        answer,
        clarify,
        left_out,
        rows,
        ..
    } = doc
    else {
        return only(None);
    };
    let Some(item) = asked.item() else {
        return only(None);
    };
    if *clarify {
        return only(None);
    }
    match start_card::said(asked, answer) {
        Some(start_card::Said::Start) if !left_out.contains(item) => {
            let mut next = state.clone();
            let work = chosen_rows(&mut next, inbox, std::slice::from_ref(item), left_out, rows);
            if let Some(held) = next.items.get_mut(item) {
                held.held_for_yes = false;
                // The user started it: the loose group's reads decide its Class now (R36).
                held.kept_from_batch = false;
            }
            Taking::Taken(Patch {
                state: (next != *state).then_some(next),
                inbox: taken(id, doc, now, None),
                work,
                ..Patch::default()
            })
        }
        Some(_) => only(None),
        None => asked_again(
            state,
            inbox,
            (id, doc),
            &start_card::loose_prefix(item),
            asked,
            ANSWER_START_OR_NOT_NOW,
            now,
        )
        .unwrap_or_else(|| only(Some(ANSWER_START_OR_NOT_NOW))),
    }
}

/// What the rate card's answer does to the live batch (spec §5.4): "Rate all" (an old card's
/// Rate) rates its Items, "Rate <n>" rates them just in time, at most `n` rated ahead of their
/// start (issue #13: the batch's `pace.ahead`; the dispatch paces both in waves,
/// `rating_pace`); Not now closes the batch (`Taking::Stops`, its Items loose as a close's,
/// Ruling R16) with [`RATE_NOT_NOW`]; a clarify changes nothing; other text is taken with
/// [`ANSWER_RATE_OR_NOT_NOW`] and the card asked again under a new id.
fn take_rate(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    asked: &Question,
    ctx: &WorkContext<'_>,
) -> Taking {
    let now = ctx.wake.now;
    let only = |note: Option<&str>| noted(id, doc, now, note);
    let InboxDoc::Answer {
        answer, clarify, ..
    } = doc
    else {
        return only(None);
    };
    let Some(stopped) = stopped(state, now) else {
        return only(Some(NO_BATCH_IS_OPEN));
    };
    if *clarify {
        return only(None);
    }
    let words = answer.trim();
    if let Some(rate) = start_card::RateAnswer::of(words) {
        let mut next = state.clone();
        if let Some(batch) = next.workspace.live_mut() {
            batch.pace.ahead = rate.ahead();
        }
        return Taking::Taken(Patch {
            inbox: taken(id, doc, now, None),
            work: to_rate(state, &crate::domain::park::parked(state, inbox)),
            state: (next != *state).then_some(next),
            ..Patch::default()
        });
    }
    if words.eq_ignore_ascii_case(start_card::NOT_NOW) {
        return Taking::Stops(Patch {
            state: Some(stopped),
            inbox: taken(id, doc, now, Some(RATE_NOT_NOW.to_owned())),
            ..Patch::default()
        });
    }
    let prefix = format!("{}-rate", start_card::gate_prefix(state));
    asked_again(
        state,
        inbox,
        (id, doc),
        &prefix,
        asked,
        ANSWER_RATE_OR_NOT_NOW,
        now,
    )
    .unwrap_or_else(|| only(Some(ANSWER_RATE_OR_NOT_NOW)))
}

/// Each row of `listed` the answer kept (not in `left_out`) whose model or machine chip the
/// user changed (`rows`, D14) starts on that choice: its `Item.startOn`, which the dispatch
/// reads first; a row that carries a flow takes it as the user's pick (P4 Task 6), the
/// proposal's own too, while the Item has not started and its repository has the flow; a change
/// to Research reads the issue's comments first, as a Change flow does (the work returned). A row the card does
/// not list, or left out, is ignored; a choice of none clears nothing.
fn chosen_rows(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    listed: &[ItemId],
    left_out: &[ItemId],
    rows: &[RowChoice],
) -> Vec<Work> {
    let mut work = Vec::new();
    for chosen in rows {
        if !listed.contains(&chosen.item) || left_out.contains(&chosen.item) {
            continue;
        }
        let known = state.items.get(&chosen.item).is_some_and(|item| {
            chosen.flow.as_ref().is_some_and(|flow| {
                super::flow::has_flow(state, inbox, &item.repo, flow)
                    && super::flow::flow_refusal_for(item, flow).is_none()
            })
        });
        let Some(item) = state.items.get_mut(&chosen.item) else {
            continue;
        };
        // A chip sent back as the proposal is the user's pick too (review m2): a later rating
        // then keeps the flow the user saw at Start.
        if let Some(flow) = chosen
            .flow
            .as_ref()
            .filter(|_| known && super::flow::flow_may_change(item))
        {
            let changed = item.flow.as_ref() != Some(flow);
            super::flow::pick(item, flow);
            if changed {
                work.extend(super::research::research_reads(
                    state,
                    inbox,
                    Some(&chosen.item),
                ));
            }
            let Some(again) = state.items.get_mut(&chosen.item) else {
                continue;
            };
            start_on(again, chosen);
            continue;
        }
        start_on(item, chosen);
    }
    work
}

/// `item` starts on the row's changed model or machine chip, `chosen` (D14); a row with neither
/// changes nothing.
fn start_on(item: &mut Item, chosen: &RowChoice) {
    if chosen.tier.is_none() && chosen.host.is_none() {
        return;
    }
    let mut choice = item.start_on.clone().unwrap_or_default();
    if chosen.tier.is_some() {
        choice.tier = chosen.tier;
    }
    if chosen.host.is_some() {
        choice.host.clone_from(&chosen.host);
    }
    item.start_on = Some(choice);
}

/// Whether another answer doc than `id` to the Question `question` as it was asked
/// ([`answers`]) was taken already, a clarify aside (it picks no option) and an answer whose
/// note relayed nothing (`relay::relayed_nothing`: it left its Question open): a second
/// answer to it (a double submit, a stale card) is then [`SUPERSEDED`].
pub(super) fn answered_before(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    question: &QuestionId,
    asked: &Question,
) -> bool {
    inbox.iter().any(|(other, earlier)| {
        other != id
            && earlier.done_at().is_some()
            && !matches!(earlier, InboxDoc::Answer { clarify: true, .. })
            && !matches!(earlier, InboxDoc::Answer { note, .. }
                if relay::relayed_nothing(note.as_deref()))
            && answers(earlier, question, asked)
    })
}

/// Whether `question` was asked before the newest batch began: before `batch.beganAt`, the
/// engine's clock when it took the batch's doc. Not the doc's `doneAt`: `inbox::take_time` can
/// stamp it later than the clock (W3). A batch a store of schema 7 held with no `beganAt`
/// reads 0: it began before anything it holds.
pub(super) fn asked_before_the_batch(state: &HudState, question: &Question) -> bool {
    let Some(batch) = state.workspace.last() else {
        return false;
    };
    let began = i64::try_from(batch.began_at)
        .ok()
        .map(Timestamp::from_epoch_millis);
    began.is_some_and(|began| *question.asked_at() < began)
}

/// An answer to a Brainstorm session's card (P4 Task 8, `brainstorm::is_card`), with no live
/// batch needed: a DESIGN card's next step (one string of its `next`, Ruling R15) is taken and
/// starts that step ([`brainstorm::answered`]: Make issues, or Start a Feature flow, whose new
/// loose request Item on Feature is rated); a refused answer (`Approve`, an empty one, a
/// clarify; `brainstorm::read_answer`) is taken with its reason, the card left as it was. A
/// question's or an approaches card's answer and a DESIGN card's change go back to the session:
/// queued for it ([`to_the_worker`]; under the write guard, [`nothing_sent`]).
fn take_brainstorm(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, doc): (&InboxId, &InboxDoc),
    qid: &QuestionId,
    asked: &Question,
    ctx: &WorkContext<'_>,
) -> Option<Taking> {
    use super::brainstorm::{self, NextStep};
    let now = ctx.wake.now;
    let only = |note: Option<&str>| Some(noted(id, doc, now, note));
    let InboxDoc::Answer {
        answer, clarify, ..
    } = doc
    else {
        return None;
    };
    let Some(item_id) = asked.item().filter(|item| state.items.contains_key(*item)) else {
        return only(Some(SUPERSEDED));
    };
    let item = state.items.get(item_id)?;
    if brainstorm::is_design_card(qid, asked) {
        match brainstorm::read_answer(item, asked, answer, *clarify) {
            Err(reason) => return only(Some(&reason)),
            Ok(brainstorm::Answer::Next(step)) => {
                let design = item.brainstorm.as_ref()?.design.as_ref()?;
                let feature = (step == NextStep::StartAFeatureFlow).then(|| {
                    let repo = item.repo_name()?;
                    let (new_id, mut new) = super::request::new_request_item(
                        state,
                        inbox,
                        &repo,
                        item.title.clone(),
                        now,
                    );
                    brainstorm::as_feature(&mut new, item_id, design, now);
                    Some((new_id, new))
                });
                let feature = match feature {
                    Some(None) => return only(Some(SUPERSEDED)),
                    Some(Some(made)) => Some(made),
                    None => None,
                };
                let new_id = feature.as_ref().map(|(new_id, _)| new_id.clone());
                let mut patch =
                    brainstorm::answered(state, item_id, step, feature, ctx.write_guard, now)?;
                if let (Some(new_id), Some(next)) = (new_id, patch.state.as_ref()) {
                    patch.work.extend(
                        to_rate(next, &super::park::parked(next, inbox))
                            .into_iter()
                            .filter(
                                |work| matches!(work, Work::Rate { item, .. } if *item == new_id),
                            ),
                    );
                }
                patch.inbox = taken(id, doc, now, None);
                return Some(Taking::Taken(patch));
            }
            Ok(brainstorm::Answer::Change) => {}
        }
    } else if *clarify {
        return only(Some(
            "a brainstorm question takes an answer, not a clarify: write it as a free answer",
        ));
    }
    if ctx.write_guard {
        return nothing_sent(state, item_id, (id, doc), now);
    }
    to_the_worker(state, item_id, None)
}

/// The Item of a Worker's `QUESTION:` (a Worker's `text` Question, or its `choice` of issue
/// #62, as `relay::queued` reads it, on an Item with a Worker); none for any other Question.
fn workers_question<'a>(state: &HudState, asked: &'a Question) -> Option<&'a ItemId> {
    asked
        .item()
        .filter(|_| is_workers_question(asked))
        .filter(|item| state.items.get(*item).is_some_and(|it| it.worker.is_some()))
}

/// The Item of a `qa` Question (Task 7's plan, on an Item with a Worker); none for any other
/// Question.
fn qa_question_of<'a>(state: &HudState, asked: &'a Question) -> Option<&'a ItemId> {
    asked
        .item()
        .filter(|_| matches!(asked, Question::Qa { .. }))
        .filter(|item| state.items.get(*item).is_some_and(|it| it.worker.is_some()))
}

/// The answer (its id and doc) to Item `item`'s Worker's `text` Question or its `qa`
/// Question `asked` (see [`take_answer`]). For a `qa` Question, a second answer to an answered
/// one is [`SUPERSEDED`] and one `relay::qa_lines` does not read is taken
/// [`relay::NOT_A_QA_RESULT`]; else it goes as a Worker's `text` Question's answer does
/// ([`to_a_workers_question`]).
fn to_the_items_worker(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    (id, doc): (&InboxId, &InboxDoc),
    asked: &Question,
    board: BoardCommit,
    ctx: &WorkContext<'_>,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let InboxDoc::Answer {
        question,
        answer,
        clarify,
        ..
    } = doc
    else {
        return None;
    };
    // A clarify is taken bare, as on a Worker's `text` Question, whatever was answered.
    let note = if *clarify || !matches!(asked, Question::Qa { .. }) {
        let waiting = (!*clarify).then(|| WaitingAnswer {
            answer,
            asked_at: asked.asked_at(),
            now,
        });
        return to_a_workers_question(state, item, (id, doc), board, ctx, waiting);
    } else if answered_before(inbox, id, question, asked) {
        SUPERSEDED
    } else if relay::qa_lines(answer).is_err() && !qa_need::is_skip(answer) {
        relay::NOT_A_QA_RESULT
    } else {
        return to_a_workers_question(state, item, (id, doc), board, ctx, None);
    };
    Some(noted(id, doc, now, Some(note)))
}

/// The answer `answer` (its id and doc) to the Worker's `text` Question of Item `item`
/// (see [`take_answer`]): a clarify is taken with no note, with no live Run it is taken with
/// [`NO_BATCH_IS_OPEN`], while a booting Run awaits its Board commit it waits; under the write
/// guard it is taken at once with [`NOTHING_SENT`] ([`nothing_sent`]); else
/// [`to_the_worker`], with `waiting` the answer's history line while it waits for the
/// Worker's turn (issue #143).
fn to_a_workers_question(
    state: &HudState,
    item: &ItemId,
    (id, doc): (&InboxId, &InboxDoc),
    board: BoardCommit,
    ctx: &WorkContext<'_>,
    waiting: Option<WaitingAnswer<'_>>,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let only = |note: Option<&str>| Some(noted(id, doc, now, note));
    if matches!(doc, InboxDoc::Answer { clarify: true, .. }) {
        return only(None);
    }
    let run_live = state.workspace.live().is_some();
    if !run_live {
        return only(Some(NO_BATCH_IS_OPEN));
    }
    if board.holds(state) {
        return None;
    }
    if ctx.write_guard {
        return nothing_sent(state, item, (id, doc), now);
    }
    to_the_worker(state, item, waiting)
}

/// An answer to a Worker's Question that may have to wait for the Worker's turn to end
/// (issue #143): its words, when its Question was asked (its history line is written once
/// since then) and now.
#[derive(Clone, Copy)]
struct WaitingAnswer<'a> {
    answer: &'a str,
    asked_at: &'a Timestamp,
    now: &'a Timestamp,
}

/// A doc for Item `item`'s Worker (an answer to its Question, a QA result, a message, an
/// approval) taken under the write guard (Ruling 3B-P7): no Worker runs under it, so the doc
/// is taken at once with [`NOTHING_SENT`], nothing is queued, and the Item's history holds
/// [`guard::would_message`] once since `run.beganAt`.
///
/// What it takes: the doc `(id, doc)`, noted `NOTHING_SENT` in the patch's inbox. What it
/// leaves: the Item's Class, Worker and `next` as they were (the line does not hold the Item;
/// no `Work`, no Question); the patch's state is none when the Item already holds the line
/// since `run.beganAt`. `None` when the Item is gone or names no Worker (`WorkerName::of_item`
/// none): the caller takes the doc as it does with no live Run.
fn nothing_sent(
    state: &HudState,
    item: &ItemId,
    (id, doc): (&InboxId, &InboxDoc),
    now: &Timestamp,
) -> Option<Taking> {
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    let it = next.items.get_mut(item)?;
    let name = WorkerName::of_item(it)?;
    it.add_once(now, guard::would_message(&name), began_at);
    Some(Taking::Taken(Patch {
        state: (next != *state).then_some(next),
        inbox: taken(id, doc, now, Some(NOTHING_SENT.to_owned())),
        ..Patch::default()
    }))
}

/// A doc queued for Item `item`'s Worker (an answer to its Question, a message): it stays
/// untaken (no text is lost; `relay::queued` finds it), and the Worker's turn decides when it
/// goes (D10). A Worker whose turn ended (`blocked`, `done`, or `failed`, Ruling 2B-U4) with a
/// session gets a fresh row and tail read ([`Work::Tail`]), whose ended turn delivers the
/// queue; one that works, or is starting, makes the Item's `next` say
/// [`relay::waits_for_turn`] and, for an answer to its Question (`waiting`), writes
/// [`relay::answer_waits_line`] once since the Question was asked (issue #143: the history
/// shows the answer waits to be sent); none once both are there: nothing to commit. Any other
/// Worker, a `held` one too (its queue goes with the resume that continues it, 2C-U13), leaves
/// the doc queued, nothing else.
fn to_the_worker(
    state: &HudState,
    item: &ItemId,
    waiting: Option<WaitingAnswer<'_>>,
) -> Option<Taking> {
    let it = state.items.get(item)?;
    // A held Worker's queue goes with the resume that continues it (2C-U13).
    let worker = it.worker.as_ref().filter(|worker| !worker.held)?;
    let ended = matches!(
        worker.state,
        WorkerState::Blocked | WorkerState::Done | WorkerState::Failed
    );
    if ended && worker.session_id.is_some() {
        return Some(Taking::Taken(Patch {
            work: vec![Work::Tail { item: item.clone() }],
            ..Patch::default()
        }));
    }
    if !worker.state.is_live() {
        return None;
    }
    let name = WorkerName::of_item(it)?;
    let mut next = state.clone();
    let it = next.items.get_mut(item)?;
    it.next = Some(relay::waits_for_turn(&name));
    if let Some(WaitingAnswer {
        answer,
        asked_at,
        now,
    }) = waiting
    {
        let since = u64::try_from(asked_at.epoch_millis()).ok();
        it.add_once(now, relay::answer_waits_line(answer, &name), since);
    }
    (next != *state).then(|| {
        Taking::Taken(Patch {
            state: Some(next),
            ..Patch::default()
        })
    })
}

/// What taking the `message` doc `id` does, at `ctx.wake.now` (spec §4, Messages); `None` for
/// any other doc, and while it waits.
///
/// - An Item the state does not hold: taken with [`NO_SUCH_ITEM`]; a `skipped` one with
///   [`ITEM_SKIPPED`]. With no live Run: [`NO_BATCH_IS_OPEN`]. While a booting Run awaits its
///   Board commit, it waits (`None`).
/// - An Item whose Worker has a session, or is live: queued for it, as an answer to its
///   Question is ([`to_the_worker`]); but never to an ended session that ran on the ceiling
///   card's grant ([`granted_and_ended`], review I2 of Task 6d): a new Worker on its PR's
///   branch takes it, as below, else it is taken with [`GRANT_SPENT`].
/// - No Worker session, the Item `in-review` or `resume` with the rating's `resumeBranch`
///   (Ruling 2B-P16): a new Worker on that branch ([`StartKind::Branch`]), written at once as a
///   `retry`'s start is (`working`, no id: counted under Max starts and `maxWorkers`,
///   `restart_room`), the Item's Class kept until the Worker's result line; taken with
///   [`relay::new_agent`]. No room: taken with that [`Held`](super::dispatch::Held)'s line;
///   but an ended granted session's message waits, untaken, with that line as `next` until room
///   frees, and one whose PR's branch no read found yet with [`relay::waits_for_its_branch`]
///   (final wave T4).
///   Past the first Yes, on an Item with a PR, a row a gate left out or still decides is taken
///   with `start_card::held_by_the_gate`'s line, and another's PR under `otherPRs` other than `follow`
///   with `follow::no_new_worker`'s (final review M3): no Worker starts. `otherPRs` is read
///   through `review_items::other_prs`, so a review item's PR, or a PR a review item holds,
///   never gets a Worker.
/// - Neither: taken with [`NO_WORKER_NO_BRANCH`].
///
/// Every take of a message that waited to start (for the gate or a dev server,
/// [`waits_to_start`]) clears that `next` in the same patch, whatever it noted.
#[must_use]
pub(crate) fn take_message(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let mut taking = message_taken(state, inbox, id, doc, ctx, board)?;
    let (Taking::Taken(patch) | Taking::Begins { patch, .. } | Taking::Stops(patch)) = &mut taking;
    if let (true, InboxDoc::Message { item, .. }) = (patch.inbox.contains_key(id), doc) {
        let base = patch.state.as_ref().unwrap_or(state);
        // An ended granted session's message waited for room or its branch read with that
        // line (T4): its take ends that wait too.
        let granted = state
            .items
            .get(item)
            .and_then(|it| it.worker.as_ref())
            .is_some_and(granted_and_ended);
        let waited = |next: &str| {
            waits_to_start(next)
                || (granted && (Held::for_room(next) || next.starts_with(relay::BRANCH_WAIT)))
        };
        if base
            .items
            .get(item)
            .is_some_and(|it| it.next.as_deref().is_some_and(waited))
        {
            let mut next = base.clone();
            if let Some(it) = next.items.get_mut(item) {
                it.next = None;
            }
            patch.state = Some(next);
        }
    }
    Some(taking)
}

/// The branch a message's new Worker on Item `it` starts on, and its fork: an ended granted
/// session's (`granted`) its PR's head branch as the PR's read found it; else the rating's
/// `resumeBranch` of an `in-review` or `resume` Item (Ruling 2B-P16) on its flow `flow`
/// (`publish::resumed_branch`: none where step 11 says `new`).
fn message_branch<'a>(
    it: &'a Item,
    flow: &super::flow::ResolvedFlow,
    granted: bool,
) -> (Option<&'a str>, Option<RepoName>) {
    let on_its_pr = it
        .pr
        .as_ref()
        .filter(|_| granted)
        .and_then(|pr| Some((pr.head_ref.as_deref()?, pr.head_repo.clone())));
    let (pr_branch, fork) = on_its_pr.map_or((None, None), |(branch, fork)| (Some(branch), fork));
    let branch = pr_branch.or_else(|| {
        super::publish::resumed_branch(it, flow)
            .filter(|_| matches!(it.class, Class::InReview | Class::Resume))
    });
    (branch, fork)
}

/// The note of a message to an Item whose ended session ran on the ceiling card's grant, with no
/// PR branch to start a new session on (review I2 of Task 6d): the grant was for that session.
pub(crate) const GRANT_SPENT: &str =
    "its session ran once on the ceiling card's grant: `retry` to go on";

/// Whether `worker` is an ended session that ran on the ceiling card's grant
/// (`worker.granted`, `done` or `failed`): a message never resumes it (review I2 of Task 6d).
#[must_use]
pub(crate) fn granted_and_ended(worker: &Worker) -> bool {
    worker.granted && matches!(worker.state, WorkerState::Done | WorkerState::Failed)
}

/// Whether `next` is the line of a message that waits to start a Worker on its Item's branch:
/// for the gate (Ruling 2B-U11), or for a dev server that did not start.
#[must_use]
pub(crate) fn waits_to_start(next: &str) -> bool {
    next == relay::WAITS_FOR_THE_GATE
        || (next.starts_with(DEV_SERVER_DOWN) && !super::qa::waits_for_server(next))
}

/// A message that stays queued, untaken, while Item `item`'s `next` says `line`; none once it
/// says so: nothing to commit.
fn waits_with(state: &HudState, item: &ItemId, line: &str) -> Option<Taking> {
    let mut next = state.clone();
    let it = next.items.get_mut(item)?;
    if it.next.as_deref() == Some(line) {
        return None;
    }
    it.next = Some(line.to_owned());
    Some(Taking::Taken(Patch {
        state: Some(next),
        ..Patch::default()
    }))
}

/// [`take_message`] before the gate line is cleared.
fn message_taken(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let InboxDoc::Message { item, text, .. } = doc else {
        return None;
    };
    let only = |note: &str| Some(noted(id, doc, now, Some(note)));
    // A message to a live Worker goes on while a boarded Run's Board commit is awaited (3B-U6);
    // a new Worker on its branch waits for it, below.
    if board.of_workers(state).holds(state) {
        return None;
    }
    let run_live = state.workspace.live().is_some();
    let Some(it) = state.items.get(item) else {
        return only(NO_SUCH_ITEM);
    };
    if it.class == Class::Skipped {
        return only(ITEM_SKIPPED);
    }
    if !run_live {
        return only(NO_BATCH_IS_OPEN);
    }
    // The ceiling card's grant was for one session (review I2 of Task 6d): a message is no Yes
    // on the card, so an ended granted session is never resumed for one; a new session on the
    // PR's branch takes it, on the fix round's cell (`worker::routes_committed`).
    let granted = it.worker.as_ref().is_some_and(granted_and_ended);
    let queued = !granted
        && it
            .worker
            .as_ref()
            .is_some_and(|worker| worker.session_id.is_some() || worker.state.is_live());
    if queued {
        if ctx.write_guard {
            return nothing_sent(state, item, (id, doc), now);
        }
        return to_the_worker(state, item, None);
    }
    // A new Worker waits, untaken, for the Board commit: the actor takes the doc again then.
    if state.workspace.board_awaited() {
        return None;
    }
    // Its On Hold step (a read, the writes, their check after a restart) decides the Item:
    // no Worker starts on its branch meanwhile.
    if it.next.as_deref().is_some_and(hold::holds_the_item) {
        return only(hold::WAITS_ON_HOLD_STEP);
    }
    // Its PR's branch not read yet (the read its `PR:` line sent): the message waits, untaken,
    // its `next` saying so (final wave T4), and the dispatch after that read's commit takes it
    // again. Not once a read ended its PR (merged: `done`; closed: `PR_CLOSED`) or the Item
    // ended: no read sets that branch any more, so the message is taken below with
    // `GRANT_SPENT` (whole-branch review M7). A Run-blocked Item on an open PR still waits: its
    // Open read writes the branch (Ruling 3B-P11).
    let pr_ended = matches!(it.class, Class::Done | Class::Skipped)
        || it.next.as_deref() == Some(follow::PR_CLOSED);
    if granted
        && !pr_ended
        && let Some(pr) = it.pr.as_ref().filter(|pr| pr.head_ref.is_none())
    {
        return waits_with(state, item, &relay::waits_for_its_branch(pr.number));
    }
    let flow = super::flow::of_item(state, inbox, it);
    let (branch, fork) = message_branch(it, &flow, granted);
    // The new Worker on the branch is the Item's own, whatever Agent the Item held before.
    let (Some(branch), Some(name)) = (branch, WorkerName::of_item_as(it, None)) else {
        return only(if granted {
            GRANT_SPENT
        } else {
            NO_WORKER_NO_BRANCH
        });
    };
    // Before this Run's gate Yes no Worker starts (Ruling 2B-U11): the message waits, and
    // the dispatch past the Yes starts it (`rules::dispatched`).
    if !passed(state, inbox) {
        return waits_with(state, item, relay::WAITS_FOR_THE_GATE);
    }
    // A new Worker on a PR's branch pays and pushes: not on a PR row a gate left out or still
    // decides, nor on another's PR the setting keeps Workers off (final review M3, as `retry`
    // since Task 7). A branch with no PR is no row a gate lists, so it waits for none.
    if it.pr.is_some() {
        if let Some(held) = start_card::held_by_the_gate(state, inbox, item) {
            return only(held);
        }
        let began_at = state.workspace.began_at();
        // The Item's own flow, its copy once it started (D3, P4 Task 4).
        let other_prs = super::review_items::other_prs(ctx.workspace.unwrap_or(state), it, &flow);
        let refused = follow::no_new_worker(follow::is_own(it, began_at), other_prs);
        if let Some(note) = refused {
            return only(note);
        }
    }
    // A taken-over PR's new Worker is pinned as every start on its bot's branch is (Task 18b).
    let kind = StartKind::Branch {
        head: super::take_over::pinned_head(it),
        take_over: false,
        branch: branch.to_owned(),
        text: text.clone(),
        doc: Some(id.clone()),
        fork,
    };
    match start_on_branch(state, inbox, item, kind, ctx) {
        Ok((next, work)) => Some(Taking::Taken(Patch {
            state: Some(next),
            inbox: taken(id, doc, now, Some(relay::new_agent(&name, branch))),
            work: work.into_iter().collect(),
            ..Patch::default()
        })),
        // A dev server that did not start holds the message, queued: the dispatch takes it
        // again once the server is up (`rules::dispatched`).
        Err(held @ Held::DevServer(_)) => waits_with(state, item, &held.next()),
        // Under the write guard (U18) the Worker on the branch would start: the Item's
        // "would start" line, the message taken with nothing sent.
        Err(held @ Held::Guarded { .. }) => {
            let mut next = state.clone();
            let it = next.items.get_mut(item)?;
            let since = state.workspace.began_at();
            guard::hold(it, held.next(), since, now);
            Some(Taking::Taken(Patch {
                state: Some(next),
                inbox: taken(id, doc, now, Some(NOTHING_SENT.to_owned())),
                ..Patch::default()
            }))
        }
        // A new session for an ended granted session's message waits for room, untaken (final
        // wave T4), as its branch read does: the dispatch takes it again at each commit
        // (`rules::message_starts_a_worker`) until room frees.
        Err(held) if granted => waits_with(state, item, &held.next()),
        Err(held) => only(&held.next()),
    }
}

/// `state` with a Worker started on Item `item`'s branch as `kind` (a [`StartKind::Branch`]),
/// written at once as a `retry`'s start is (`working`, no id, under `restart_room`), its port
/// a dispatch's ([`start_port`]), the Item's Class kept until the Worker's result line; and
/// the start's work. A [`Held`] when there is no room, no port, or its dev server is down.
pub(super) fn start_on_branch(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    kind: StartKind,
    ctx: &WorkContext<'_>,
) -> Result<(HudState, Option<Work>), Held> {
    if let Some(held) = restart_room(state, inbox, item, ctx.write_guard, &ctx.places()) {
        return Err(held);
    }
    let mut next = state.clone();
    let Some(live) = next.items.get_mut(item) else {
        return Ok((next, None));
    };
    let port = start_port(state, inbox, live, ctx.ports)?;
    let class = live.class;
    on_port(live, port);
    let when = plan_rule_for(state, inbox, item);
    let work = restart(item, live, kind, None, inbox, ctx.wake.now, when);
    // The Item stays as it was (`in-review`, `resume`) until the Worker's result line.
    live.class = class;
    Ok((next, work))
}

/// What taking the `approval` doc `id` does (spec §4, Ruling 2B-P1), in `take_answer`'s
/// order: a Question gone with its Item's `skip` is taken with [`ITEM_SKIPPED`]; a Question
/// gone, not as it was asked ([`approves`]), not a `permission` one, decided already (another
/// approval of it taken, but one whose Always was refused) or of no Item, with [`SUPERSEDED`].
/// An `always` (user-flow P2 Task 6, D6) is refused, noted `held_call::not_added` with why,
/// nothing added and nothing relayed, the Question left open: from a paired device (its
/// `via`, spec §10 rule 7; the actor refuses it first) unless the desktop's switch "Paired
/// devices can change commands and instructions" let it through when it came (its engine-only
/// `alwaysBy`, issue #10), on a Deny, on a Question with no
/// `always`, or a text that is not that command or its first words
/// (`held_call::always_entry`). With no live Run, it is taken with [`NO_BATCH_IS_OPEN`]; while a
/// booting Run awaits its Board commit it waits (`None`). Else it stays untaken and the
/// commit's work reads the Worker's row ([`Work::Relay`]): the decision lands on the row as it
/// is then (`rules`' `WorkerEvent::Relay`). An Always is added in the same commit, at once
/// ([`with_always`]), before the Allow is relayed. The engine approves nothing on its own:
/// only this doc's `allow` makes an Allow.
#[must_use]
pub(crate) fn take_approval(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    let guarded = ctx.write_guard;
    let InboxDoc::Approval {
        question,
        decision,
        always,
        via,
        always_by,
        ..
    } = doc
    else {
        return None;
    };
    let only = |note: &str| Some(noted(id, doc, now, Some(note)));
    let Some(asked) = state.questions.get(question).filter(|asked| {
        matches!(asked, Question::Permission { .. }) && approves(doc, question, asked)
    }) else {
        return only(gone_note(state, question));
    };
    let Some(item) = asked
        .item()
        .filter(|_| !decided_before(inbox, id, question, asked))
    else {
        return only(SUPERSEDED);
    };
    let entry = match always.as_deref().map(|typed| {
        always_of(
            asked,
            *decision,
            via.is_some() && always_by.is_none(),
            typed,
        )
    }) {
        Some(Err(why)) => return only(&held_call::not_added(&why)),
        Some(Ok(entry)) => Some(entry),
        None => None,
    };
    let run_live = state.workspace.live().is_some();
    if !run_live {
        return only(NO_BATCH_IS_OPEN);
    }
    // An Allow or a Deny reaches a Worker during a board outage too (3B-U6).
    if board.of_workers(state).holds(state) {
        return None;
    }
    let taking = if guarded {
        nothing_sent(state, item, (id, doc), now)?
    } else {
        Taking::Taken(Patch {
            work: vec![Work::Relay {
                item: item.clone(),
                question: question.clone(),
                inbox: id.clone(),
                decision: *decision,
            }],
            ..Patch::default()
        })
    };
    let Some(entry) = entry else {
        return Some(taking);
    };
    let Taking::Taken(patch) = taking else {
        return Some(taking);
    };
    Some(Taking::Taken(with_always(
        state,
        inbox,
        (item, id),
        &entry,
        now,
        patch,
    )))
}

/// Whether another `approval` of `question` (as `asked`) than `id` was taken: it decided the
/// Question, but one whose Always was refused (`held_call::refused_always`), which decided
/// nothing.
pub(crate) fn decided_before(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    question: &QuestionId,
    asked: &Question,
) -> bool {
    inbox.iter().any(|(other, earlier)| {
        let refused = matches!(earlier, InboxDoc::Approval { note, .. }
            if held_call::refused_always(note.as_deref()));
        other != id && earlier.done_at().is_some() && !refused && approves(earlier, question, asked)
    })
}

/// The allow list entry an Always of `typed` adds, on `asked` decided `decision`, from a
/// paired device when `remote`; why not as the note's text.
fn always_of(
    asked: &Question,
    decision: Decision,
    remote: bool,
    typed: &str,
) -> Result<AllowEntry, String> {
    if remote {
        return Err(held_call::ALWAYS_AT_THE_DESKTOP.to_owned());
    }
    if decision == Decision::Deny {
        return Err(DENY_ADDS_NOTHING.to_owned());
    }
    let Question::Permission {
        always: Some(held), ..
    } = asked
    else {
        return Err(NO_ALWAYS.to_owned());
    };
    held_call::always_entry(held, typed).map_err(|why| why.to_string())
}

/// Why an Always on a Deny adds nothing.
const DENY_ADDS_NOTHING: &str = "a Deny adds nothing";

/// Why an Always on a call with no Always field adds nothing (D6, D12: entries are commands;
/// a glob or a line break has none).
const NO_ALWAYS: &str = "this call has no Always";

/// `patch` with the Always `entry` of the `approval` doc `approval` on Item `item` added at
/// `now` (user-flow P2 Task 6, D6): a new `repoSetup` doc of the Item's repository, taken at
/// once, the newest layer (`repo_setup::with_always`: every row set here kept, the entry set
/// here and granted; its `doneAt` after the repository's newest layer, `inbox::take_time`), and
/// the Item's history line `always allowed in <repo>: <entry>`.
/// Nothing when the list grants that command already, or this approval added it before (a
/// take again after a restart).
fn with_always(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (item, approval): (&ItemId, &InboxId),
    entry: &AllowEntry,
    now: &Timestamp,
    mut patch: Patch,
) -> Patch {
    let tag = format!("-always-{approval}");
    if inbox.keys().any(|doc| doc.as_str().ends_with(&tag)) {
        return patch;
    }
    let Some(repo) = state.items.get(item).and_then(Item::repo_name) else {
        return patch;
    };
    let Some(rows) = repo_setup::with_always(state, inbox, &repo, entry) else {
        return patch;
    };
    let mut doc = InboxDoc::RepoSetup {
        repo: repo.as_str().to_owned(),
        rows: Box::new(rows),
        via: None,
        at: now.clone(),
        done_at: None,
        note: None,
    };
    // Stamped as a `repoSetup` take is (`take_time`): after the newest layer of the
    // repository, so it is the newest even when the clock stepped back.
    let taken_at = take_time(inbox, &doc, now);
    let Ok(doc_id) = InboxId::new(format!("{}-repoSetup{tag}", taken_at.epoch_millis())) else {
        return patch;
    };
    doc.take(&taken_at, None);
    let mut next = patch.state.take().unwrap_or_else(|| state.clone());
    if let Some(it) = next.items.get_mut(item) {
        it.add_line(now, format!("always allowed in {repo}: {}", entry.text));
    }
    patch.state = Some(next);
    patch.inbox.insert(doc_id, doc);
    patch
}

/// What taking the `dismiss` doc `id` does, at `now`: the user handled a `permission` or an
/// input-wait `text` Question (`worker::is_input_wait`) in a terminal, or closed APPROVE n's
/// confirm card (`lane_approval`), which approves nothing. One that matches its
/// Question as it was asked is taken with no note and deletes the Question (the next agents
/// poll reads where the Worker is); any other is taken with [`SUPERSEDED`]. A `permission` Question's approval that
/// still waits (its row read gave up) is taken [`SUPERSEDED`] with it, and the Item's
/// `relay::relay_unread` line goes back to the wait's.
#[must_use]
pub(crate) fn take_dismiss(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    now: &Timestamp,
) -> Option<Taking> {
    let InboxDoc::Dismiss {
        question,
        question_asked_at,
        ..
    } = doc
    else {
        return None;
    };
    // APPROVE n's confirm card: its Esc is its Back, and a new APPROVE n asks it again.
    let dismissed = state.questions.get(question).filter(|asked| {
        (matches!(asked, Question::Permission { .. })
            || is_input_wait(asked)
            || super::lane_approval::is_card(question, asked))
            && asked.asked_at().as_str() == question_asked_at.as_str()
    });
    if dismissed.is_none() {
        return Some(noted(id, doc, now, Some(SUPERSEDED)));
    }
    let mut next = state.clone();
    next.questions.remove(question);
    let mut notes = taken(id, doc, now, None);
    if let Some(asked @ Question::Permission { .. }) = dismissed {
        // An approval of it whose row read gave up waits for a poll that no longer hands it
        // out: it ends here, and so does the Item's "tries again" line.
        for (waiting, approval) in inbox.iter().filter(|(other, approval)| {
            *other != id && approval.done_at().is_none() && approves(approval, question, asked)
        }) {
            notes.extend(taken(waiting, approval, now, Some(SUPERSEDED.to_owned())));
        }
        if let Some(item) = asked.item().and_then(|item| next.items.get_mut(item))
            && let Some(name) = WorkerName::of_item(item)
            && item.next.as_deref() == Some(relay::relay_unread(&name).as_str())
        {
            item.next = Some(WAITS_FOR_PERMISSION.to_owned());
        }
    }
    Some(Taking::Taken(Patch {
        state: Some(next),
        inbox: notes,
        ..Patch::default()
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use std::collections::BTreeMap;

    use super::take_answer;
    use crate::domain::board::HELD_BLOCKERS_CLOSED;
    use crate::domain::carry::examples::{item, question, rated, state};
    use crate::domain::examples::{at, cell, item_id};
    use crate::domain::rules::{
        BoardCommit, Patch, RatingSubject, Taking, Work, in_context, in_context_guarded,
    };
    use crate::domain::workspace::BatchState;
    use crate::domain::{
        Class, HudState, InboxDoc, InboxId, IssueKey, ItemId, Question, QuestionId, RepoName,
        Timestamp,
    };

    const NOW: &str = "2026-11-01T12:00:00.000Z";
    /// When the Questions of these examples were asked.
    const ASKED: &str = "2026-11-01T11:00:00.000Z";
    const ANSWER: &str = "1793534400000-answer-a1";
    /// The live Run's start doc, taken (the Run began) at [`STARTED`].
    const START: &str = "1793530000000-start-a1";
    const STARTED: &str = "2026-11-01T10:30:00.000Z";
    /// Before [`STARTED`]: when the Run before asked its gate.
    const BEFORE_START: &str = "2026-11-01T10:00:00.000Z";

    fn now() -> Timestamp {
        at(NOW)
    }

    /// `take_answer` at [`NOW`], with no clone on any host.
    fn answer_now(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        id: &InboxId,
        doc: &InboxDoc,
        board: BoardCommit,
    ) -> Option<Taking> {
        in_context(&now(), &[], |ctx| {
            take_answer(state, inbox, id, doc, ctx, board)
        })
    }

    fn id(text: &str) -> InboxId {
        InboxId::new(text).unwrap()
    }

    fn answer_doc(question: &str, asked_at: &str, answer: &str) -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "answer", "question": question, "questionAskedAt": asked_at,
            "answer": answer, "attachments": [], "at": "2026-11-01T11:59:00.000Z",
            "doneAt": null, "note": null
        }))
        .unwrap()
    }

    fn confirm(item: Option<&str>, evidence: &str) -> Question {
        serde_json::from_value(json!({
            "kind": "confirm", "item": item, "question": "Go on?", "recommended": null,
            "evidence": evidence, "options": ["Yes", "No"], "draft": null, "askedAt": ASKED
        }))
        .unwrap()
    }

    fn gate() -> Question {
        let mut gate =
            serde_json::to_value(confirm(None, crate::domain::start_card::GATE_EVIDENCE)).unwrap();
        gate["repo"] = json!("");
        gate["draft"] = json!("1. acme/demo#7 Issue 7: not rated");
        serde_json::from_value(gate).unwrap()
    }

    fn rating_question() -> Question {
        let mut asked = serde_json::to_value(question(Some("acme-demo-7"))).unwrap();
        asked["askedAt"] = json!(ASKED);
        serde_json::from_value(asked).unwrap()
    }

    /// A Run in `run_state`, with Item 7 rated (and its rating Question), Item 13 held and
    /// asked to continue, and the gate.
    fn waiting(run_state: BatchState) -> HudState {
        let mut held = item("acme/demo", 13, "blocked");
        held.next = Some("waits for your answer".to_owned());
        let mut state = state(
            vec![
                (
                    "acme-demo-7",
                    rated(
                        item("acme/demo", 7, "todo"),
                        "sonnet/high",
                        "standard",
                        None,
                    ),
                ),
                ("acme-demo-13", held),
            ],
            vec![
                ("acme-demo-7-1", rating_question()),
                (
                    "acme-demo-13-1",
                    confirm(Some("acme-demo-13"), HELD_BLOCKERS_CLOSED),
                ),
                ("run-1", gate()),
            ],
        );
        let batch = crate::domain::examples::put_batch(&mut state);
        batch.state = run_state;
        batch.began_at = u64::try_from(at(STARTED).epoch_millis()).unwrap();
        state
    }

    /// The inbox: the live Run's start doc, taken at [`STARTED`].
    fn inbox() -> BTreeMap<InboxId, InboxDoc> {
        let start: InboxDoc = serde_json::from_value(json!({
            "kind": "newBatch", "source": {"type": "iteration", "project": "acme/6"},
            "name": null, "agentsAtOnce": 2, "newItems": "ask",
            "at": STARTED, "doneAt": STARTED, "note": null
        }))
        .unwrap();
        BTreeMap::from([(id(START), start)])
    }

    /// Takes the answer once the live Run's Board commit has landed.
    fn take(state: &HudState, question: &str, asked_at: &str, answer: &str) -> Option<Taking> {
        take_at(state, BoardCommit::Landed, question, asked_at, answer)
    }

    fn take_at(
        state: &HudState,
        board: BoardCommit,
        question: &str,
        asked_at: &str,
        answer: &str,
    ) -> Option<Taking> {
        answer_now(
            state,
            &inbox(),
            &id(ANSWER),
            &answer_doc(question, asked_at, answer),
            board,
        )
    }

    /// `state` with its gate asked before the live Run began: the Run before's.
    fn with_old_gate(mut state: HudState) -> HudState {
        let mut old = serde_json::to_value(gate()).unwrap();
        old["askedAt"] = json!(BEFORE_START);
        state.questions.insert(
            QuestionId::new("run-1").unwrap(),
            serde_json::from_value(old).unwrap(),
        );
        state
    }

    /// The taken answer doc's note, and the patch's new state, of a `Taken` patch.
    fn taken(taking: Option<Taking>) -> (Option<String>, Patch) {
        let Some(Taking::Taken(patch)) = taking else {
            panic!("{taking:?}");
        };
        (note_of(&patch), patch)
    }

    fn note_of(patch: &Patch) -> Option<String> {
        let doc = &patch.inbox[&id(ANSWER)];
        assert_eq!(doc.done_at(), Some(&now()), "the answer is taken now");
        let InboxDoc::Answer { note, .. } = doc else {
            panic!("{doc:?}");
        };
        note.clone()
    }

    /// Issue #15: the test data card is answered with no live batch, whatever the board.
    #[test]
    fn keep_it_on_the_test_data_card_drops_the_mark_with_no_batch() {
        use crate::domain::seeded::{self, SeededMark};
        let mut state = HudState::default();
        state
            .questions
            .insert(QuestionId::new("acme-demo-7-1").unwrap(), rating_question());
        state.seeded = Some(SeededMark::of(&state, []));
        let card_state = seeded::at_release_start(&state, &BTreeMap::new(), &now())
            .state
            .unwrap();
        let card = &card_state.questions[&QuestionId::new(seeded::CARD).unwrap()];
        let asked = card.asked_at().as_str().to_owned();
        let (note, patch) = taken(take_at(
            &card_state,
            BoardCommit::Awaited,
            seeded::CARD,
            &asked,
            seeded::KEEP_IT,
        ));
        assert_eq!(note, None);
        let after = patch.state.unwrap();
        assert_eq!(after.seeded, None);
        assert_eq!(after.questions, state.questions);
    }

    #[test]
    fn an_answer_to_a_question_not_in_the_state_is_superseded() {
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(take(&state, "acme-demo-7-9", ASKED, "Name"));
        assert_eq!(note.as_deref(), Some("superseded"));
        assert_eq!(patch.state, None);
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    #[test]
    fn an_answer_to_the_same_id_asked_at_another_time_is_superseded() {
        let state = waiting(BatchState::Open);
        // The same instant written another way is another `askedAt`: the match is exact.
        for asked_at in ["2026-11-01T10:00:00.000Z", "2026-11-01T11:00:00Z"] {
            for question in ["acme-demo-13-1", "run-1", "acme-demo-7-1"] {
                let (note, patch) = taken(take(&state, question, asked_at, "Yes"));
                assert_eq!(note.as_deref(), Some("superseded"), "{question} {asked_at}");
                assert_eq!(patch.state, None);
                assert_eq!(patch.work, Vec::<Work>::new());
            }
        }
    }

    /// The answer doc of [`ANSWER`] to the gate, `answer`, taken in a context with the write
    /// guard `guarded`.
    fn answer_gate(state: &HudState, answer: &str, guarded: bool) -> Option<Taking> {
        in_context_guarded(&now(), &[], guarded, |ctx| {
            take_answer(
                state,
                &inbox(),
                &id(ANSWER),
                &answer_doc("run-1", ASKED, answer),
                ctx,
                BoardCommit::Landed,
            )
        })
    }

    /// D18: Yes (as free text too, in any case) makes the Run `working`, the answer taken with
    /// no note; the Items and Questions stay, and no Item gets a history line.
    #[test]
    fn yes_makes_the_run_working() {
        for yes in ["Yes", " yes "] {
            let state = waiting(BatchState::Open);
            let (note, patch) = taken(answer_gate(&state, yes, false));
            assert_eq!(note, None, "{yes:?}");
            let working = patch.state.unwrap();
            let run = working.workspace.last().unwrap();
            assert_eq!(run.state, BatchState::Open, "{yes:?}");
            assert_eq!(working.items, state.items, "no history line on any Item");
            assert_eq!(
                working.questions, state.questions,
                "the answered gate stays"
            );
            assert_eq!(patch.work, Vec::<Work>::new(), "Task 8 dispatches");
            assert_eq!(patch.asked, Vec::<QuestionId>::new());
        }
    }

    /// U18, 3B-U2 (replaces phase 2's stop, D23): under the write guard Yes is a Yes: the
    /// Run `working`, the answer taken with no note; the dispatch holds each start.
    #[test]
    fn a_guarded_yes_goes_on_working() {
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(answer_gate(&state, "Yes", true));
        assert_eq!(note, None);
        let working = patch.state.unwrap();
        assert_eq!(working.workspace.last().unwrap().state, BatchState::Open);
        assert_eq!(working.items, state.items);
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    /// D18: No (as free text too, in any case) stops the Run with "stopped at the gate" on
    /// the answer doc (the card shows it, Ruling B-T14e), guarded or not, from `waiting` or
    /// `working`.
    #[test]
    fn no_stops_the_run_at_the_gate_with_the_note_on_the_doc() {
        for state_now in [BatchState::Open, BatchState::Open] {
            for (answer, guarded) in [("No", false), ("No", true), (" no ", false)] {
                let state = waiting(state_now);
                let taking = answer_gate(&state, answer, guarded);
                let Some(Taking::Stops(patch)) = taking else {
                    panic!("{answer}: {taking:?}");
                };
                assert_eq!(
                    patch.work,
                    Vec::<Work>::new(),
                    "{answer}: the No sends nothing"
                );
                assert_eq!(
                    note_of(&patch).as_deref(),
                    Some("stopped at the gate"),
                    "{answer}"
                );
                let stopped = patch.state.unwrap();
                let run = stopped.workspace.last().unwrap();
                assert_eq!(run.state, BatchState::Closed);
                assert_eq!(
                    stopped.questions, state.questions,
                    "the answered gate stays"
                );
                assert_eq!(stopped.items, state.items);
            }
        }
    }

    /// Ruling R5: the gate's No with a start in flight (a Worker with no id yet: a dispatch
    /// whose `Started` has not landed) takes it back, marks the Item's `startTakenBackAt` and
    /// sends nothing: the batch's task ends, and no `--bg` lands in a closed batch.
    #[test]
    fn no_at_the_gate_takes_back_a_start_in_flight() {
        let mut state = waiting(BatchState::Open);
        state.items[&item_id("acme-demo-7")].worker = Some(crate::domain::item::Worker::new(
            crate::domain::item::WorkerState::Working,
            None,
        ));
        let Some(Taking::Stops(patch)) = answer_gate(&state, "No", false) else {
            panic!("the No closes the batch");
        };
        assert_eq!(patch.work, Vec::<Work>::new());
        let stopped = patch.state.unwrap();
        let item = &stopped.items[&item_id("acme-demo-7")];
        assert_eq!(item.worker, None, "the start in flight is taken back");
        assert_eq!(
            item.start_taken_back_at,
            u64::try_from(now().epoch_millis()).ok()
        );
        assert_eq!(stopped.workspace.last().unwrap().state, BatchState::Closed);
    }

    #[test]
    fn an_answer_to_the_gate_of_a_stopped_run_changes_nothing() {
        let state = waiting(BatchState::Closed);
        let (note, patch) = taken(take(&state, "run-1", ASKED, "Yes"));
        assert_eq!(note.as_deref(), Some("no batch is open"));
        assert_eq!(patch.state, None);
    }

    #[test]
    fn continue_yes_makes_the_item_todo_and_rates_it() {
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, "Yes"));
        assert_eq!(note, None);
        let next = patch.state.unwrap();
        let held = &next.items[&item_id("acme-demo-13")];
        assert_eq!(held.class, Class::Todo);
        assert_eq!(held.next, None);
        assert_eq!(
            patch.work,
            [Work::Rate {
                item: item_id("acme-demo-13"),
                subject: RatingSubject::Issue(IssueKey {
                    repo: RepoName::new("acme/demo").unwrap(),
                    number: 13,
                }),
            }]
        );
        assert_eq!(
            next.workspace, state.workspace,
            "the workspace is as it was"
        );
        assert_eq!(
            next.questions, state.questions,
            "the answered confirm stays"
        );
        assert_eq!(
            next.items[&item_id("acme-demo-7")],
            state.items[&item_id("acme-demo-7")]
        );
    }

    /// Ruling B-T7a: a rating is kept while its text is unchanged, so a continued Item that
    /// carries one is not rated again; the Run settles again from the commit (`work/queue`).
    #[test]
    fn continue_yes_on_a_rated_item_makes_it_todo_and_rates_nothing() {
        let mut state = waiting(BatchState::Open);
        let held = item_id("acme-demo-13");
        let carried = rated(
            state.items[&held].clone(),
            "sonnet/medium",
            "standard",
            Some("h13"),
        );
        state.items.insert(held.clone(), carried);
        let (_, patch) = taken(take(&state, "acme-demo-13-1", ASKED, "Yes"));
        let next = patch.state.unwrap();
        assert_eq!(next.items[&held].class, Class::Todo);
        assert_eq!(next.items[&held].tier, Some(cell("c2/medium")));
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    /// Ruling B-T7c: a gate asked before the live Run began is the Run before's, whatever
    /// the live Run's state: its answer is superseded and stops nothing.
    #[test]
    fn an_answer_to_a_gate_asked_before_the_run_began_is_superseded() {
        for run_state in [
            BatchState::Booting,
            BatchState::Open,
            BatchState::Open,
            BatchState::Closed,
        ] {
            let state = with_old_gate(waiting(run_state));
            for board in [BoardCommit::Awaited, BoardCommit::Landed] {
                let (note, patch) = taken(take_at(&state, board, "run-1", BEFORE_START, "Yes"));
                assert_eq!(note.as_deref(), Some("superseded"), "{run_state:?}");
                assert_eq!(patch.state, None);
            }
        }
    }

    /// W3: the Run began at `run.beganAt`, the engine's clock at its start doc's take; the start
    /// doc's `doneAt` can be later (stamped after a `settings` doc taken at or after that
    /// clock, a clock that stepped back). A gate asked between the two is this Run's.
    #[test]
    fn a_gate_asked_after_the_run_began_is_this_runs_whatever_the_start_docs_stamp() {
        let mut state = waiting(BatchState::Open);
        state.workspace.last_mut().unwrap().began_at =
            u64::try_from(at(STARTED).epoch_millis()).unwrap();
        let mut inbox = inbox();
        let stamped: InboxDoc = serde_json::from_value(json!({
            "kind": "newBatch", "source": {"type": "iteration", "project": "acme/6"},
            "name": null, "agentsAtOnce": 2, "newItems": "ask",
            "at": STARTED, "doneAt": "2026-11-01T11:30:00.000Z", "note": null
        }))
        .unwrap();
        inbox.insert(id(START), stamped);
        let taking = answer_now(
            &state,
            &inbox,
            &id(ANSWER),
            &answer_doc("run-1", ASKED, "Yes"),
            BoardCommit::Landed,
        );
        let (note, patch) = taken(taking);
        assert_eq!(note, None, "the gate's Yes is taken");
        assert_eq!(
            patch
                .state
                .unwrap()
                .workspace
                .last()
                .cloned()
                .unwrap()
                .state,
            BatchState::Open
        );
    }

    /// 3B-U6 M2: a continue Yes with no held Worker during a resumed Run's wait makes the Item
    /// `todo` and rates nothing yet: the rating has no board's project, and the commit rates it.
    #[test]
    fn a_continue_rates_nothing_until_the_board_commit() {
        let mut state = waiting(BatchState::Open);
        state.workspace.last_mut().unwrap().board_awaited = true;
        let (_, patch) = taken(take_at(
            &state,
            BoardCommit::Awaited,
            "acme-demo-13-1",
            ASKED,
            "Yes",
        ));
        assert_eq!(
            patch.clone().state.unwrap().items[&item_id("acme-demo-13")].class,
            Class::Todo
        );
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    /// Ruling B-T7c: while a booting Run awaits its Board commit, the state is the Run
    /// before's: a continue answer waits, untaken, and is taken against the commit. A resumed
    /// Run's does too (`BoardCommit::holds`).
    #[test]
    fn a_continue_answer_waits_while_the_board_commit_is_awaited() {
        let booting = waiting(BatchState::Booting);
        for answer in ["Yes", "No"] {
            assert_eq!(
                take_at(
                    &booting,
                    BoardCommit::Awaited,
                    "acme-demo-13-1",
                    ASKED,
                    answer
                ),
                None,
                "{answer}"
            );
        }
        let (_, landed) = taken(take_at(
            &booting,
            BoardCommit::Landed,
            "acme-demo-13-1",
            ASKED,
            "Yes",
        ));
        assert_eq!(
            landed.state.unwrap().items[&item_id("acme-demo-13")].class,
            Class::Todo
        );
        // A resumed batch's task owes the commit too, whatever its state (3B Task 8).
        let mut resumed = waiting(BatchState::Open);
        resumed.workspace.last_mut().unwrap().boarded = true;
        assert_eq!(
            take_at(
                &resumed,
                BoardCommit::Awaited,
                "acme-demo-13-1",
                ASKED,
                "No"
            ),
            None
        );
        // An open batch the engine cannot resume (no Board commit here) has no task to owe it.
        let no_task = waiting(BatchState::Open);
        let (_, acted) = taken(take_at(
            &no_task,
            BoardCommit::Awaited,
            "acme-demo-13-1",
            ASKED,
            "No",
        ));
        assert!(acted.state.is_some());
    }

    /// A confirm carried from an earlier Run (`-1`) and a new one (`-2`) on one Item: an
    /// answer to the new id with the old one's `askedAt` is superseded; one with its own
    /// `askedAt` takes it.
    #[test]
    fn of_two_continue_confirms_on_one_item_an_answer_takes_only_its_own() {
        let mut state = waiting(BatchState::Open);
        let mut newer =
            serde_json::to_value(confirm(Some("acme-demo-13"), HELD_BLOCKERS_CLOSED)).unwrap();
        newer["askedAt"] = json!(NOW);
        state.questions.insert(
            QuestionId::new("acme-demo-13-2").unwrap(),
            serde_json::from_value(newer).unwrap(),
        );
        let (note, patch) = taken(take(&state, "acme-demo-13-2", ASKED, "Yes"));
        assert_eq!(note.as_deref(), Some("superseded"), "13-2 was asked at NOW");
        assert_eq!(patch.state, None);
        let (note, patch) = taken(take(&state, "acme-demo-13-2", NOW, "No"));
        assert_eq!(note, None);
        assert_eq!(
            patch.state.unwrap().items[&item_id("acme-demo-13")].class,
            Class::Skipped
        );
    }

    #[test]
    fn continue_no_skips_the_item_and_it_stays_on_hold() {
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, "No"));
        assert_eq!(note, None);
        let next = patch.state.unwrap();
        let held = &next.items[&item_id("acme-demo-13")];
        assert_eq!(held.class, Class::Skipped);
        assert_eq!(held.next.as_deref(), Some("stays On Hold"));
        assert_eq!(patch.work, Vec::<Work>::new());
        assert_eq!(next.workspace, state.workspace);
        assert_eq!(next.questions, state.questions);
    }

    #[test]
    fn a_continue_answer_while_no_run_is_live_changes_nothing() {
        let mut without_run = waiting(BatchState::Open);
        without_run.workspace = crate::domain::Workspace::default();
        for state in [waiting(BatchState::Closed), without_run] {
            for answer in ["Yes", "No"] {
                let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, answer));
                assert_eq!(note.as_deref(), Some("no batch is open"), "{answer}");
                assert_eq!(patch.state, None);
                assert_eq!(patch.work, Vec::<Work>::new());
            }
        }
    }

    /// Ruling B-F5: the HUD offers free text on a confirm; text that is no Yes or No is
    /// taken with a note saying so, and changes nothing.
    #[test]
    fn a_continue_answered_in_free_text_is_taken_with_a_note_and_changes_nothing() {
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, "after the release"));
        assert_eq!(note.as_deref(), Some("answer Yes or No"));
        assert_eq!(patch.state, None);
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    /// Ruling B-F5: free text that reads yes or no, trimmed and in any case, is that option.
    #[test]
    fn a_continue_answered_yes_or_no_in_free_text_takes_that_option() {
        for (text, class) in [
            ("yes", Class::Todo),
            ("  YES \n", Class::Todo),
            ("no", Class::Skipped),
            (" No ", Class::Skipped),
        ] {
            let state = waiting(BatchState::Open);
            let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, text));
            assert_eq!(note, None, "{text:?}");
            assert_eq!(
                patch.state.unwrap().items[&item_id("acme-demo-13")].class,
                class,
                "{text:?}"
            );
        }
    }

    /// Ruling B-F3: a continue confirm carried onto an Item the board no longer holds (it
    /// reads in-review now) is superseded: the answer acts on a blocked Item only.
    #[test]
    fn a_continue_whose_item_is_no_longer_blocked_is_superseded() {
        for answer in ["Yes", "No"] {
            let mut state = waiting(BatchState::Open);
            state.items.get_mut(&item_id("acme-demo-13")).unwrap().class = Class::InReview;
            let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, answer));
            assert_eq!(note.as_deref(), Some("superseded"), "{answer}");
            assert_eq!(patch.state, None, "the Class stays in-review");
            assert_eq!(patch.work, Vec::<Work>::new());
        }
    }

    /// Issue #14: a clarify picks no option, whatever its text: it is taken with no note and
    /// changes no state (it parks the Item, `park::parked`). To a continue confirm it waits
    /// for the Board commit as any answer to one does.
    #[test]
    fn a_clarify_answer_is_taken_and_changes_nothing() {
        let clarify = |question: &str, text: &str| {
            let mut doc = serde_json::to_value(answer_doc(question, ASKED, text)).unwrap();
            doc["clarify"] = json!(true);
            serde_json::from_value::<InboxDoc>(doc).unwrap()
        };
        let state = waiting(BatchState::Open);
        for (question, text) in [
            ("acme-demo-13-1", "Yes"),
            ("acme-demo-13-1", ""),
            ("acme-demo-7-1", ""),
        ] {
            let doc = clarify(question, text);
            let taking = answer_now(&state, &inbox(), &id(ANSWER), &doc, BoardCommit::Landed);
            let (note, patch) = taken(taking);
            assert_eq!(note, None, "{question} {text:?}");
            assert_eq!(patch.state, None, "{question} {text:?}");
            assert_eq!(patch.work, Vec::<Work>::new());
        }
        let booting = waiting(BatchState::Booting);
        let doc = clarify("acme-demo-13-1", "");
        assert_eq!(
            answer_now(&booting, &inbox(), &id(ANSWER), &doc, BoardCommit::Awaited),
            None
        );
    }

    /// The user's ruling (2026-11-04): an answer that reads neither Yes nor No is taken with
    /// "answer Yes or No", and the gate is asked again under a new id, with `notify`, so the
    /// HUD shows a fresh card; the answered one stays, and the Run still waits.
    #[test]
    fn another_answer_to_the_gate_asks_it_again() {
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(answer_gate(&state, "not now", false));
        assert_eq!(note.as_deref(), Some("answer Yes or No"));
        let [again] = patch.asked.as_slice() else {
            panic!("{:?}", patch.asked);
        };
        assert!(again.as_str().starts_with("run-") && again.as_str() != "run-1");
        let next = patch.state.unwrap();
        assert_eq!(next.workspace.last().unwrap().state, BatchState::Open);
        let asked = &next.questions[again];
        assert!(crate::domain::start_card::is_gate(again, asked));
        assert_eq!(asked.asked_at(), &now(), "a new card");
        assert_eq!(
            next.questions[&QuestionId::new("run-1").unwrap()],
            state.questions[&QuestionId::new("run-1").unwrap()],
            "the answered gate stays"
        );
        assert_eq!(next.items, state.items);
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    /// Task 7's re-review: after a re-ask the answered gate stays in the state, so a second
    /// answer doc to it (a double submit, a stale card) is superseded: a Yes starts nothing
    /// through the old gate, and other text asks no third gate while the second is open.
    #[test]
    fn a_second_answer_to_an_answered_gate_is_superseded() {
        let state = waiting(BatchState::Open);
        let mut first = answer_doc("run-1", ASKED, "not now");
        first.take(&now(), Some("answer Yes or No".to_owned()));
        let mut inbox = inbox();
        inbox.insert(id("1793534300000-answer-a0"), first);
        for second in ["Yes", "No", "later"] {
            let (note, patch) = taken(answer_now(
                &state,
                &inbox,
                &id(ANSWER),
                &answer_doc("run-1", ASKED, second),
                BoardCommit::Landed,
            ));
            assert_eq!(note.as_deref(), Some("superseded"), "{second}");
            assert_eq!(patch.state, None, "{second}");
            assert_eq!(patch.asked, Vec::<QuestionId>::new(), "{second}");
            assert_eq!(patch.work, Vec::<Work>::new(), "{second}");
        }
    }

    /// The user's ruling (2026-11-04): a clarify on the gate is taken with no note and
    /// changes nothing: the Run waits, its gate open.
    #[test]
    fn a_clarify_on_the_gate_is_taken_and_changes_nothing() {
        let mut doc = serde_json::to_value(answer_doc("run-1", ASKED, "Yes")).unwrap();
        doc["clarify"] = json!(true);
        let doc: InboxDoc = serde_json::from_value(doc).unwrap();
        let state = waiting(BatchState::Open);
        let (note, patch) = taken(answer_now(
            &state,
            &inbox(),
            &id(ANSWER),
            &doc,
            BoardCommit::Landed,
        ));
        assert_eq!(note, None);
        assert_eq!(patch.state, None);
        assert_eq!(patch.asked, Vec::<QuestionId>::new());
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    /// A clarify on a continue confirm with no live Run is taken with "no batch is open"
    /// and still parks its Item, since `park::parked` reads the doc, not its note.
    #[test]
    fn a_clarify_with_no_live_run_is_noted_and_still_parks() {
        let clarify = |question: &str| {
            let mut doc = serde_json::to_value(answer_doc(question, ASKED, "")).unwrap();
            doc["clarify"] = json!(true);
            serde_json::from_value::<InboxDoc>(doc).unwrap()
        };
        let stopped = waiting(BatchState::Closed);
        let doc = clarify("acme-demo-13-1");
        let (note, patch) = taken(answer_now(
            &stopped,
            &inbox(),
            &id(ANSWER),
            &doc,
            BoardCommit::Landed,
        ));
        assert_eq!(note.as_deref(), Some("no batch is open"));
        assert_eq!(patch.state, None);
        let inbox = BTreeMap::from([(id(ANSWER), patch.inbox[&id(ANSWER)].clone())]);
        assert_eq!(
            crate::domain::park::parked(&stopped, &inbox),
            std::collections::BTreeSet::from([item_id("acme-demo-13")]),
            "the noted clarify still parks its Item"
        );
    }

    #[test]
    fn a_continue_whose_item_is_gone_is_superseded() {
        let mut state = waiting(BatchState::Open);
        state.items.shift_remove(&item_id("acme-demo-13"));
        let (note, patch) = taken(take(&state, "acme-demo-13-1", ASKED, "Yes"));
        assert_eq!(note.as_deref(), Some("superseded"));
        assert_eq!(patch.state, None);
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    #[test]
    fn an_answer_to_a_rating_question_is_taken_and_changes_nothing_else() {
        for run_state in [BatchState::Open, BatchState::Closed] {
            let state = waiting(run_state);
            let (note, patch) = taken(take(&state, "acme-demo-7-1", ASKED, "Name"));
            assert_eq!(note, None);
            assert_eq!(patch.state, None, "the Question stays for phase 2");
            assert_eq!(patch.work, Vec::<Work>::new());
            assert_eq!(patch.asked, Vec::<QuestionId>::new());
            assert_eq!(patch.inbox.len(), 1);
        }
    }

    // Plan 2B Task 8: the `qa` answer.

    const QA: &str = "acme-demo-7-2";

    /// A working Run whose Item 7's Worker (gh-7) waits at its `QA:` line on the `qa`
    /// Question [`QA`].
    fn at_qa() -> HudState {
        let mut state = waiting(BatchState::Open);
        let it = state.items.get_mut(&item_id("acme-demo-7")).unwrap();
        it.worker = Some(
            serde_json::from_value(json!({"state": "blocked", "port": null,
                "id": "fake-acme-demo-7", "sessionId": "session-acme-demo-7"}))
            .unwrap(),
        );
        it.next = Some(crate::domain::relay::WAITS_FOR_YOUR_QA.to_owned());
        let test = |k: u32| {
            json!({"id": format!("QA{k}"), "criterion": "c", "role": "developer",
                "title": "t", "steps": ["Open /"], "expected": "e", "result": null})
        };
        let qa: Question = serde_json::from_value(json!({
            "kind": "qa", "item": "acme-demo-7", "question": "Test it: 2 tests",
            "recommended": null, "evidence": "the diff", "options": [], "draft": null,
            "env": {"url": "n/a", "sha": "4f2c1ab", "login": ""}, "round": 1,
            "tests": [test(1), test(2)], "askedAt": ASKED
        }))
        .unwrap();
        state.questions.insert(QuestionId::new(QA).unwrap(), qa);
        state
    }

    /// [`inbox`] with an earlier answer to [`QA`], taken with `note`.
    fn answered_with(note: &str) -> BTreeMap<InboxId, InboxDoc> {
        let mut inbox = inbox();
        let mut earlier = serde_json::to_value(answer_doc(QA, ASKED, "QA1 PASS")).unwrap();
        earlier["doneAt"] = json!("2026-11-01T11:59:30.000Z");
        earlier["note"] = json!(note);
        inbox.insert(
            id("1793534300000-answer-a0"),
            serde_json::from_value(earlier).unwrap(),
        );
        inbox
    }

    fn take_qa(inbox: &BTreeMap<InboxId, InboxDoc>, answer: &str) -> Option<Taking> {
        answer_now(
            &at_qa(),
            inbox,
            &id(ANSWER),
            &answer_doc(QA, ASKED, answer),
            BoardCommit::Landed,
        )
    }

    /// The Tail read of Item 7, the answer left untaken: the Worker's ended turn relays it.
    fn reads_the_tail() -> Taking {
        Taking::Taken(Patch {
            work: vec![Work::Tail {
                item: item_id("acme-demo-7"),
            }],
            ..Patch::default()
        })
    }

    #[test]
    fn a_qa_answer_reads_the_workers_tail_and_stays_queued() {
        assert_eq!(
            take_qa(&inbox(), "QA1 PASS\nQA2 FAIL: no \"Export\" button"),
            Some(reads_the_tail())
        );
    }

    #[test]
    fn a_bad_qa_answer_is_noted_and_the_question_stays() {
        let (note, patch) = taken(take_qa(&inbox(), "looks good"));

        assert_eq!(note.as_deref(), Some(crate::domain::relay::NOT_A_QA_RESULT));
        assert_eq!(patch.state, None, "the Question stays open");
        assert_eq!(patch.work, Vec::new());
    }

    #[test]
    fn a_second_qa_answer_is_superseded() {
        let (note, patch) = taken(take_qa(
            &answered_with("sent to gh-7"),
            "QA1 PASS\nQA2 PASS",
        ));

        assert_eq!(note.as_deref(), Some(super::SUPERSEDED));
        assert_eq!(patch.work, Vec::new());
    }

    #[test]
    fn a_good_qa_answer_after_a_bad_one_is_not_superseded() {
        assert_eq!(
            take_qa(
                &answered_with(crate::domain::relay::NOT_A_QA_RESULT),
                "QA1 PASS\nQA2 PASS"
            ),
            Some(reads_the_tail())
        );
    }

    /// A Worker carried into a new Run at its plan: the answer the stopped Run took
    /// [`super::NO_BATCH_IS_OPEN`] relayed nothing.
    #[test]
    fn a_good_qa_answer_after_one_taken_while_stopped_is_relayed() {
        assert_eq!(
            take_qa(
                &answered_with(super::NO_BATCH_IS_OPEN),
                "QA1 PASS\nQA2 PASS"
            ),
            Some(reads_the_tail())
        );
    }

    #[test]
    fn a_clarify_after_an_answered_qa_question_is_taken_bare() {
        let mut doc = serde_json::to_value(answer_doc(QA, ASKED, "what is QA2?")).unwrap();
        doc["clarify"] = json!(true);
        let doc: InboxDoc = serde_json::from_value(doc).unwrap();

        let taking = answer_now(
            &at_qa(),
            &answered_with("sent to gh-7"),
            &id(ANSWER),
            &doc,
            BoardCommit::Landed,
        );

        assert_eq!(taken(taking).0, None);
    }

    #[test]
    fn a_clarify_on_a_qa_question_is_taken_and_relays_nothing() {
        let mut doc = serde_json::to_value(answer_doc(QA, ASKED, "what is QA2?")).unwrap();
        doc["clarify"] = json!(true);
        let doc: InboxDoc = serde_json::from_value(doc).unwrap();

        let taking = answer_now(&at_qa(), &inbox(), &id(ANSWER), &doc, BoardCommit::Landed);

        let (note, patch) = taken(taking);
        assert_eq!(note, None);
        assert_eq!(patch.work, Vec::new());
    }

    // Plan 3B Task 5: later gates (Ruling 3B-P6, 3B-U5).

    /// A later gate `run-2` listing Item 7 and the in-review Item 21 (PR #31), asked past
    /// the first gate's Yes: the state and the inbox (the Yes taken).
    fn past_the_first_yes() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let mut state = waiting(BatchState::Open);
        let mut review = item("acme/demo", 21, "in-review");
        review.pr = Some(crate::domain::item::Pr::opened(31));
        state
            .items
            .insert(ItemId::new("acme-demo-21").unwrap(), review);
        let mut later = gate();
        if let Question::Confirm {
            items, question, ..
        } = &mut later
        {
            *items = Some(vec![
                ItemId::new("acme-demo-7").unwrap(),
                ItemId::new("acme-demo-21").unwrap(),
            ]);
            *question = crate::domain::start_card::LATER_GATE_QUESTION.to_owned();
        }
        state
            .questions
            .insert(QuestionId::new("run-2").unwrap(), later);
        let mut inbox = inbox();
        let mut yes = serde_json::to_value(answer_doc("run-1", ASKED, "Yes")).unwrap();
        yes["doneAt"] = json!("2026-11-01T11:30:00.000Z");
        inbox.insert(
            id("1793534300000-answer-y"),
            serde_json::from_value(yes).unwrap(),
        );
        assert!(crate::domain::start_card::passed(&state, &inbox));
        (state, inbox)
    }

    fn take_later(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        answer: &str,
        left_out: &[&str],
    ) -> Option<Taking> {
        let mut doc = serde_json::to_value(answer_doc("run-2", ASKED, answer)).unwrap();
        doc["leftOut"] = json!(left_out);
        answer_now(
            state,
            inbox,
            &id(ANSWER),
            &serde_json::from_value(doc).unwrap(),
            BoardCommit::Landed,
        )
    }

    /// Whether `work` is the one read of acme-demo-21's PR #31.
    fn reads_pr_31(work: &[Work]) -> bool {
        matches!(work, [Work::ReadPr { item, key }]
            if item.as_str() == "acme-demo-21" && key.number == 31)
    }

    /// A later gate's Yes is taken with no note, the Run as it was, and every PR row it lists
    /// is read again, a left-out one too (final review I4): a PR merged by hand while the gate
    /// was open ends by that read, and only a read clears a stale wait.
    #[test]
    fn a_later_gates_yes_reads_every_pr_it_lists() {
        let (state, inbox) = past_the_first_yes();
        let (note, patch) = taken(take_later(&state, &inbox, "Yes", &[]));
        assert_eq!(note, None);
        assert_eq!(patch.state, None);
        assert!(reads_pr_31(&patch.work), "{:?}", patch.work);
        let (_, patch) = taken(take_later(&state, &inbox, "Yes", &["acme-demo-21"]));
        assert!(reads_pr_31(&patch.work), "left out: {:?}", patch.work);
    }

    /// 3B-U5: a later gate's No leaves its rows out, the Run unchanged; final review I4: its PR
    /// rows are read again, so one merged by hand ends.
    #[test]
    fn a_later_gates_no_leaves_its_rows_out_and_the_run_goes_on() {
        let (state, inbox) = past_the_first_yes();
        let (note, patch) = taken(take_later(&state, &inbox, "No", &[]));
        assert_eq!(note.as_deref(), Some("left out; the batch goes on"));
        assert_eq!(patch.state, None);
        assert!(reads_pr_31(&patch.work), "{:?}", patch.work);
        let mut after = inbox;
        after.extend(patch.inbox);
        assert_eq!(
            crate::domain::start_card::admission(
                &state,
                &after,
                &ItemId::new("acme-demo-7").unwrap()
            ),
            crate::domain::start_card::Admission::LeftOut
        );
        assert!(crate::domain::start_card::passed(&state, &after));
    }

    /// D18 stands: the first gate's No stops the Run.
    #[test]
    fn the_first_gates_no_still_stops_the_run() {
        let state = waiting(BatchState::Open);
        let taking = take(&state, "run-1", ASKED, "No");
        let Some(Taking::Stops(patch)) = taking else {
            panic!("{taking:?}");
        };
        assert_eq!(
            patch
                .state
                .unwrap()
                .workspace
                .last()
                .cloned()
                .unwrap()
                .state,
            BatchState::Closed
        );
    }

    /// Review Focus 3: an answer to a later gate the Settled replaced (a new row came) is
    /// superseded; the Run goes on at the new one.
    #[test]
    fn an_answer_to_a_replaced_gate_is_superseded() {
        let (mut state, inbox) = past_the_first_yes();
        let replaced = state
            .questions
            .remove(&QuestionId::new("run-2").unwrap())
            .unwrap();
        state
            .questions
            .insert(QuestionId::new("run-3").unwrap(), replaced);
        let (note, patch) = taken(take_later(&state, &inbox, "Yes", &[]));
        assert_eq!(note.as_deref(), Some("superseded"));
        assert_eq!(patch.state, None);
        assert_eq!(patch.work, Vec::<Work>::new());
    }

    #[test]
    fn only_an_answer_is_taken_here() {
        let state = waiting(BatchState::Open);
        let stop: InboxDoc = serde_json::from_value(json!({
            "kind": "command", "type": "pause", "item": null,
            "at": "2026-11-01T12:01:00Z", "doneAt": null, "note": null
        }))
        .unwrap();
        assert!(answer_now(&state, &inbox(), &id(ANSWER), &stop, BoardCommit::Landed).is_none());
    }
}
