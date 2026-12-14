//! The rules of a batch, and of the loose group: what a start card's answer, a doc or a `pause`
//! command does to it, and what each result of its I/O ([`WorkResult`]) commits. Pure: the
//! actor applies each decision in one commit, and `work/` only does the I/O that produces the
//! results.
//!
//! Any number of batches are open at once (user-flow P3 Task 3, `views`): [`take_with`] and
//! [`apply_with`] decide each doc and result on the view of its batch or of the loose group
//! (`batch_view`), where the rules below see one batch ([`take_in_view`], [`apply_in_view`]),
//! and every other focus then dispatches again. A doc no single batch owns (a setup, trust or
//! reviewer card's answer, a `repoSetup` or `repoSettings` doc, Ruling R17) is decided on the
//! workspace whole instead ([`take_on_workspace`], with the [`WorkspaceFacts`] `views` reads).
//!
//! At every end of an Item it also sends the clean up of the Item's Worker ([`Work::CleanUp`],
//! after its stop) and of the Item's other worktrees (its Agents', a cherry-pick's first
//! Worker's: P1 Task 16, at once): a merge, a skip (P3 Task 6), and since bounded resources
//! Task 3 a merge only shown or ended on GitHub before the Yes, a cherry-pick PR's merge outside
//! the follow-up or one left to the user, a PR closed or read failed while its issue reads
//! done, an open PR whose issue was closed by hand, an umbrella's close, an Item gone from the
//! scope, and "Leave it blocked". A failed start sends none, and an Item with no own Worker
//! cleans up its own worktree only after a start refused as not trusted ([`refused_untrusted`],
//! Ruling R7): a failed or taken-back start's `--bg` may have run, so the sweep takes it, and
//! so does it take the worktree of a Worker kept `failed` after a failed start or resume until a
//! session of it lands ([`start_may_have_run`], Ruling R9). It writes what came of each ([`WorkOutcome::CleanedUp`], which also closes the
//! record); the argvs, the lines, the card and the leftovers are `clean_up`'s.
//!
//! A repository's flow file (user-flow P4 Task 11, [`file_card`]): each Board commit sends
//! [`Work::ReadFlowFile`] for each of its repositories, and a base fetch that landed one after
//! it; [`WorkOutcome::FlowFileRead`] offers a new blob on the flow file card, never applies it.
//!
//! A repository's Setup (user-flow P1, `setup_card`): each commit of a live Run connects the
//! repository of a new Item before its dispatch (its read, [`Work::ReadSetup`], in the same
//! commit), the Board commit reads again what no task reads, and the read lands as
//! [`WorkOutcome::SetupRead`], which proposes the Setup and asks its card. A `repoSetup` doc
//! connects its repository, or confirms a `proposed` one.
//!
//! The Checks step (user-flow P1 Task 9, `checks`): a Worker's `READY:`, `FIXED:` or `QA:` end
//! sends [`Work::RunChecks`], and [`WorkOutcome::ChecksRan`] goes on (the engine's QA server,
//! [`Work::ServeQa`], or the QA, the publish, a PR's follow), resumes the same session with a
//! fix round, escalates, or blocks. Bounded resources Task 11: the engine runs the QA's dev
//! server ([`WorkOutcome::QaServed`] writes the `QA:` line), and stops it ([`Work::StopQa`]) at
//! the QA card's answer; a production preview or more instances still ask the session
//! (`qa_preview`).
//!
//! A Worker's session stops when its turn ends (bounded resources Task 12): the `READY:`,
//! `QA:`, `FIXED:`, `QUESTION:` or `BLOCKED:` end lands with one [`Work::Stop`] of its job, after
//! the queue's delivery ([`commands::turn_end_stop`]); the next round resumes it by its
//! sessionId as before. Not for a usage cut, an open permission card, a resume in flight, nor a
//! session that serves QA ([`commands::serves_qa_from_its_session`]: a preview, or its own QA card
//! open, ruling R21).
//!
//! The Review step (user-flow P2 Task 7, `review`): the checks' pass sends [`Work::RunReview`]
//! (none set: skipped; under the write guard a "would review" line), and
//! [`WorkOutcome::Reviewed`] goes on (the QA, the publish, a PR's push), sends the blocking
//! findings to the same session as a fix round, escalates, blocks, or asks whether to go on
//! without a reviewer that did not run. With no blocking finding, the findings below the
//! step's blocks-on go back to the same session once per Item before the PR (the notes round,
//! issue #88: no review round), whose `Reply N<k>:` blocks are each kept note's reason. An
//! end at the reviewed commit gets the same findings back (no reviewer runs again), and a fix round's end whose text repeats the last one acted
//! on is acted on once its new turn is known to have run (`FixTurn`). A `FIXED:` whose
//! `Dispute R<k>:` blocks dispute the round's findings asks the dispute cards instead, no round
//! counted; a finding the user dropped stays dropped for the Item, and a finding that names one
//! of the user's decisions does not block ([`disputes`], issues #31 and #80). An Item another person's open issue blocks is read for the user's part, and its
//! split card's Yes makes that part a sub-issue ([`splits`], issue #37).
//!
//! Step verdicts (user-flow P4 Task 3, Review Focus 2): each step's entry asks its verdict
//! (`flow::step_verdict`, `flow::plan_rule_for`) and reads no switch itself; a skip the user
//! chose writes `skipped <step>: <why>` once ([`skipped_once`]) and the flow goes on (the
//! Checks to the Review, the Review to the QA, the QA to the publish). Steps 12 to 14 off
//! (Ruling R3): the follow sends no fix round, resolve or re-request; no MERGE? card or merge,
//! the user merges or closes the PR on GitHub; no card move, close or cherry-pick after the
//! merge. [`WorkOutcome::ChecksRan`] keeps the diff's paths on the Item with their commit
//! (`Item.changed_paths`), which a step's Run when reads for that commit only.
//!
//! Ask me, If it fails and the flow an Item keeps (user-flow P4 Task 4, D3, D10, D11): the
//! commit that gives an Item its first step takes its copy of the flow
//! (`flow::freeze_first_starts`, in `pause::held_out`); [`ask_me`] holds the work of a step set
//! to Ask me behind its card (the last router of `held_out`); [`if_fails`] decides what follows
//! a step that failed after its fix rounds and its escalation (a pass over each work result's
//! commit, in `views`).
//!
//! The QA decision (issue #77, `qa_need`): `checks_go_on` judges at step 10 whether the change
//! needs manual QA before any QA work; [`qa_decision`] asks the decision card (a router in
//! `held_out`) and goes on from its answer.
//!
//! Own steps (user-flow P4 Task 5, D13, [`own_steps`]): each of the five points enters its own
//! steps before the built-in step after it: the agent's commit before the Checks
//! (`to_checks`), the end of `checks_go_on` before the first publish, the follow's merge or
//! MERGE? at the PR's head (`followed`), the merge's follow-up (`merged_read`), and the first
//! start (the router in `pause::held_out`). Their work is [`Work::RunOwnCommand`],
//! [`Work::AskFreshAgent`] and [`Work::RunOwnReview`]; their results land in `own_steps`.
//!
//! The publish (user-flow P1 Task 10, `publish`): the checks' pass (or a QA'd commit's) sends
//! [`Work::Push`]; [`WorkOutcome::Pushed`] sends [`Work::OpenPr`], blocks, or, with no commit
//! and the Worker's report of a result that is not code, ends the Item done without a PR
//! (issue #90); [`WorkOutcome::PrOpened`]
//! makes the Item in review on its PR, or blocks. A reconcile sends a publish the engine died in
//! again; the Worker's queue waits while it runs. A first push refused for the branch's other
//! commits reads that branch ([`Work::ReadBranch`], [`WorkOutcome::BranchRead`], P2 Task 9): an
//! open PR of it blocks, else the branch card asks to replace it (`branch-<item>-<k>`). After the
//! merge of a PR the engine opened, its head branch goes ([`Work::DeleteBranch`],
//! [`WorkOutcome::BranchDeleted`]).
//!
//! A PR's fix round (user-flow P1 Task 11, spec step 12, `fix_round`): the follow's fix sends a
//! text with the round's facts (a checks round reads its GitHub Actions logs first,
//! [`Work::ReadLogs`]), lists the round on the PR and keeps its key map; the Worker's `FIXED:`
//! takes its `Reply <key>:` blocks; the Checks step, then [`Work::Push`] onto the PR's branch (a
//! conflict round with a lease), then one [`Work::Reply`] per reply ([`WorkOutcome::Replied`]),
//! then the round's end: the people answered asked again ([`Work::RequestReviews`]) and the PR
//! read. A restart in the replies reads the PR first and posts only those GitHub does not show.
//! The session logs (P1 Task 16b, `log_purge`): each Run result's commit keeps the record of the
//! sessions and the job ids (P2 Task 10) each Worker and Agent had, and each Board commit sends [`Work::PurgeLog`] for those
//! whose worktree was cleaned up 14 days before; [`WorkOutcome::LogPurged`] writes what came of it.
//!
//! A Worker's session that is gone (no row in the agents list, issue #132) is read as an ended
//! turn: its transcript's new end goes through the result rules, a transcript not found or one
//! that ends on the text already acted on with nothing in flight takes the resume once (then
//! "worker failed twice"), and a resume that landed but never ran blocks after its bound. A
//! resume still pending (one the usage limit holds until the reset) is left to that resume.
//!
//! Spec §3, Start step 1 and "Ordering": a result carries data, never a state. It is
//! applied against the state as it is when the result arrives, and the result of a Run
//! that is not the live one (another id, or a Run stopped since) commits nothing.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::HudState;
use super::agents::{
    AdoptedRow, AgentRow, ReconcileOn, Reconciled, Turn, reconcile, turn, turn_told,
};
use super::ai_reviewer::AiReviewer;
use super::answers::{
    SUPERSEDED, approves, decided_before, granted_and_ended, start_on_branch, take_answer,
    take_approval, take_dismiss, take_message, take_plan_answer, waits_to_start,
};
use super::archive;
use super::asked::{ask, next_question_id};
use super::board::{self, CloneCandidate};
use super::board::{BoardIds, FirstState, IssueKey, Row, UmbrellaChild, first_state};
use super::card_catch_up::{self, Missed};
use super::carry::{CarryMode, FROM_THE_HUD, carry, dropped_workers, to_rate};
use super::checks::{self, ChecksResult};
use super::ci_start;
use super::claim::{self, Assigned, BesideOthers};
use super::clean_up::{self, CleanUp, IgnoredAtChecks, IgnoredRead};
use super::cli_agent::CliAgent;
use super::commands::{
    ITEM_SKIPPED, escalate, held_line, idle_session_stop, may_escalate, of_a_skipped_item,
    pending_work, queue_ended, restart, restart_room, stop_live, take_command, turn_end_stop,
    waits_for_its_plan,
};
use super::design_check::{self, CheckOutcome, Compared, DesignVerdict};
use super::dispatch::{
    BOARD_READ_RETRY, DEV_SERVER_DOWN, DEV_SERVER_RETRY, DispatchFacts, Held, Places, PortFacts,
    REPO_ANSWERED_RETRY, WAITS_FOR_ANSWER, WAITS_FOR_PORT, WAITS_FOR_THE_BOARD,
    WAITS_FOR_THE_WINDOW_CARD, WRITES_THE_TRUST, WindowCheck, WindowFacts, ask_window_card,
    before_the_gate, dispatch_again, qa_parts, runs_a_dev_server, start_cell, start_port,
    takes_the_design_route, trust_writes, window_room,
};
use super::fix_round::{self, OpenRound};
use super::flow::{self, OwnPoint, SkipWhy, plan_rule_for};
use super::flow_step::{BuiltInStep, FlowStep};
use super::follow::{self, AskAgain, Fix, MergedStep};
use super::github::{FoundIssue, Opened, WriteOutcome};
use super::held_call::{self, Grant, HeldCall};
use super::hold::NewIssue;
use super::hold::{
    self, BlockedLine, BlockerSource, Blockers, HoldAgain, HoldFound, HoldMove, HoldOrder,
    HoldOutcome, HoldWrites, IssueRef, answered, continue_questions, held_with_blockers_closed,
    is_continue,
};
use super::host::{HostName, Machine};
use super::ids::{
    BatchId, InboxId, ItemId, OwnStepId, PrNodeId, QuestionId, RepoName, ReviewerId, ThreadId,
    Timestamp,
};
use super::inbox::{Decision, InboxDoc, UsageRules, keeps_worktrees, take_time};
use super::issue_draft;
use super::item::Link;
use super::item::{
    Class, FixTurn, Item, PendingWork, ResumeTurn, Worker, WorkerState, has_live_worker,
};
use super::item::{GateWord, Gates, Pr, RoundCause};
use super::park::parked;
use super::plan_card;
use super::plan_files;
use super::plan_review;
use super::planner::{self, StartPlan, WorkPlan};
use super::pr_actions;
use super::pr_branch;
use super::pr_facts::{MergeMethod, PrBasis, PrFacts, PrRead, hud_of_with};
use super::pr_merge::{self, BranchDeletion, MergeAsk, MergeOrder, MergeOutcome};
use super::pr_template;
use super::probe::{
    BoardChange, GONE_CLOSED, GONE_FROM_THE_BOARD, GONE_LEFT_THE_SCOPE, GoneAs, PrKey,
    followed_prs, reads_its_pr,
};
use super::publish::{self, IssueLink, PrOpening, PushOutcome, RemoteBranch};
use super::qa::{self, NO_URL, QA_AUTHOR_FAILED, QaOutcome};
use super::qa_need;
use super::qa_port;
use super::qa_preview;
use super::qa_ready;
use super::qa_run;
use super::question::{MergeFacts, Question, YesNo};
use super::rating::{Decided, Design, Rating, TextHash, derived_tier, rating_entry};
use super::relay::{self, Approval};
use super::repo_asks::{
    Asker, RepoFacts, block_untrusted, repo_answer, repo_read, taken_answer, taken_answer_doc,
    trust_again, trust_held_on, trusted, waits_on_repo,
};
use super::repo_settings::{ConflictWay, bounds_of, settings_of};
use super::repo_setup::{ResolvedSetup, SetupProposal, setup_of};
use super::request::{RequestNumber, request_read, take_add_work, take_request};
use super::review::{self, ReviewRecord, ReviewResult, ReviewStatus};
use super::review_write::{ReviewEvent, ReviewThread, SendError, SendOutcome};
use super::routing::{self, FailStep, Route, RoutingEvent, RoutingLine, Trigger};
use super::scope::scope_errors;
use super::setup_card;
use super::shots;
use super::start_card::{self, CardFacts, GateStep, gate, later_gate, passed};
use super::step_strip::enter_step;
use super::token_use;
use super::transcript::TranscriptTail;
use super::worker::{
    CONTINUE, INPUT_WAIT_LEAD, Role, StartKind, WAITS_FOR_PERMISSION, WorkerName, WorkerResult,
    is_input_wait, last_line, worker_line,
};
use super::workspace::{Batch, BatchState, Source, Usage};
use super::{
    brainstorm, by_hand, design, dispute, epic, guard, log_purge, research, review_decisions,
    split, umbrella, worker, worker_question, worker_tools,
};

/// The history line of an Item whose start in flight the batch's close took back, before the
/// Worker's name (Ruling I-8, [`stopped`]).
const STOP_TOOK_BACK: &str = "the stop took back the start of ";

/// The start of the `next` of an Item whose rating failed, before the reason.
const RATING_FAILED: &str = "rating failed: ";

/// The history line of a Question asked about an Item.
fn asked_line(question: &Question) -> String {
    format!("asked: {}", question.text())
}

/// When a commit happens: its time. (User-flow P3 dropped the stored wakes.)
pub(crate) struct Wake<'a> {
    /// The commit's time.
    pub now: &'a Timestamp,
}

/// What a batch's rules read beside the store (spec §3, Requests): the commit's time and every
/// host's clones, in host order (a request's repository). Every rule reads a repository's Setup
/// (`repo_setup`).
pub(crate) struct WorkContext<'a> {
    /// The commit's time.
    pub wake: Wake<'a>,
    /// Each host's clones, the hosts in order and each host's in scan order.
    pub clones: &'a [CloneCandidate],
    /// Whether the engine runs under `--write-guard` (U18): the Run goes on past the gate, and
    /// each Worker step is held as its "would …" line (a start, a fix, a doc for a Worker);
    /// no Worker's work is run but the design check (3B-U2).
    pub write_guard: bool,
    /// What the Run last read of the dev servers (Task 15): the Worker ports that listen, and
    /// the repositories whose dev server did not start.
    pub ports: &'a PortFacts,
    /// What the engine remembers of the usage window's probe (spec §8.7); the actor always
    /// passes it. None only in the rules' own tests that predate the window rule: no start
    /// there asks it.
    pub windows: Option<&'a WindowFacts>,
    /// The whole state while the rules run on one batch's view (`rules::views`, Ruling R11):
    /// what the batches share (the Items another batch merged) is read on it. None: the rules'
    /// state is the whole one.
    pub workspace: Option<&'a HudState>,
    /// Each machine in the user's order, with its agents at once and whether it is up (P3
    /// Task 7): a start needs a free place on its machine, counted on the whole workspace (the
    /// one limit, issue #35). Empty in the rules' own tests that predate it: no limit binds
    /// there, but one their seam sets (`one_place_for_tests`).
    pub machines: &'a [Machine],
    /// The clones that failed and wait for Try again (P5-R39); empty in the rules' own tests.
    pub failed_clones: &'a [crate::domain::dispatch::FailedClone],
    /// The Items whose session the engine read idle (issues #102, #132): they take no agent place
    /// whatever their Worker's stored state says. Empty in the rules' own tests.
    pub idle_sessions: &'a [ItemId],
}

impl<'a> WorkContext<'a> {
    /// What the agents at once count on in this context: its machines and clones, and the whole
    /// workspace while the rules run on one view.
    #[must_use]
    pub(crate) fn places(&self) -> Places<'a> {
        Places {
            machines: self.machines,
            clones: self.clones,
            whole: self.workspace,
            failed: self.failed_clones,
            idle: self.idle_sessions,
        }
    }
}

#[cfg(test)]
thread_local! {
    /// The one machine the rules' tests' contexts run on, if a test set it
    /// ([`one_place_for_tests`]): its agents at once and the repositories it holds a clone of.
    static TEST_MACHINE: std::cell::RefCell<Option<(u8, Vec<RepoName>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs the rules' tests' contexts of this thread on one machine, `local`, ticked and up, with
/// `agents` agents at once and a clone of each of `repos` (issue #35: the machine's agents at
/// once is the one limit, so a test that fills every agent place sets it; the contexts of the
/// rules' tests know no machine otherwise, and no limit binds there). None: no machine again.
#[cfg(test)]
pub(crate) fn one_place_for_tests(machine: Option<(u8, Vec<RepoName>)>) {
    TEST_MACHINE.with(|cell| *cell.borrow_mut() = machine);
}

/// The machines and clones of the rules' tests' contexts: [`one_place_for_tests`]'s machine and
/// its clones (`clones` when a test passes its own), else none and `clones`.
#[cfg(test)]
fn test_places(clones: &[CloneCandidate]) -> (Vec<Machine>, Vec<CloneCandidate>) {
    let Some((agents, repos)) = TEST_MACHINE.with(|cell| cell.borrow().clone()) else {
        return (Vec::new(), clones.to_vec());
    };
    let Ok(local) = HostName::new("local") else {
        return (Vec::new(), clones.to_vec());
    };
    let machine = Machine {
        name: local.clone(),
        agents_at_once: agents,
        up: true,
        ticked: true,
        account: super::host::AccountFit::Same,
        low: None,
    };
    let held = if clones.is_empty() {
        repos
            .into_iter()
            .map(|repo| CloneCandidate {
                folder: repo.as_str().replace('/', "-"),
                repo,
                host: local.clone(),
            })
            .collect()
    } else {
        clones.to_vec()
    };
    (vec![machine], held)
}

/// Runs `rules` with a context at `now` and `clones`.
/// For the tests of the rules.
#[cfg(test)]
pub(crate) fn in_context<R>(
    now: &Timestamp,
    clones: &[CloneCandidate],
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    in_context_guarded(now, clones, false, rules)
}

/// [`in_context`] with the write guard `write_guard`.
#[cfg(test)]
pub(crate) fn in_context_guarded<R>(
    now: &Timestamp,
    clones: &[CloneCandidate],
    write_guard: bool,
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    in_context_full(now, clones, write_guard, &PortFacts::default(), rules)
}

/// [`in_context`] on `machines` (P5-R38: the Tie's clone on the first ticked machine up).
#[cfg(test)]
pub(crate) fn in_context_on<R>(
    now: &Timestamp,
    clones: &[CloneCandidate],
    machines: &[Machine],
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    rules(&WorkContext {
        wake: Wake { now },
        clones,
        write_guard: false,
        ports: &PortFacts::default(),
        windows: None,
        workspace: None,
        machines,
        failed_clones: &[],
        idle_sessions: &[],
    })
}

/// [`in_context`] while the agents poll reads the sessions of `idle` idle (issues #132, #136).
#[cfg(test)]
pub(crate) fn in_context_idle<R>(
    now: &Timestamp,
    idle: &[ItemId],
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    let (machines, clones) = test_places(&[]);
    rules(&WorkContext {
        wake: Wake { now },
        clones: &clones,
        write_guard: false,
        ports: &PortFacts::default(),
        windows: None,
        workspace: None,
        machines: &machines,
        failed_clones: &[],
        idle_sessions: idle,
    })
}

/// [`in_context_guarded`] with the usage window rule on, its probe's memory `windows`.
#[cfg(test)]
pub(crate) fn in_context_windowed<R>(
    now: &Timestamp,
    write_guard: bool,
    windows: &WindowFacts,
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    let (machines, clones) = test_places(&[]);
    rules(&WorkContext {
        wake: Wake { now },
        clones: &clones,
        write_guard,
        ports: &PortFacts::default(),
        windows: Some(windows),
        workspace: None,
        machines: &machines,
        failed_clones: &[],
        idle_sessions: &[],
    })
}

/// [`in_context_guarded`] with the dev-server facts `ports`.
#[cfg(test)]
pub(crate) fn in_context_full<R>(
    now: &Timestamp,
    clones: &[CloneCandidate],
    write_guard: bool,
    ports: &PortFacts,
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    let (machines, clones) = test_places(clones);
    rules(&WorkContext {
        wake: Wake { now },
        clones: &clones,
        write_guard,
        ports,
        windows: None,
        workspace: None,
        machines: &machines,
        failed_clones: &[],
        idle_sessions: &[],
    })
}

/// What the start step's board read found: the classified rows in dispatch order and what
/// the first state holds beside them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRead {
    /// The scope's rows, classified, in dispatch order (`rows_of`).
    pub rows: Vec<Row>,
    /// The project's iteration title; a project scope only.
    pub iteration: Option<String>,
    /// The repositories of the scope.
    pub repos: BTreeSet<RepoName>,
    /// The board's ids, for a Status move; a project scope with a `Status` field only.
    pub board: Option<BoardIds>,
    /// The On Hold moves the read made, each with what came of it.
    pub holds: Vec<HoldMove>,
    /// The text hash of each rated Item the read read again (`Begin::rated`): an Item
    /// without an entry was not read, so its rating is kept (`carry`).
    pub hashes: BTreeMap<ItemId, TextHash>,
    /// Whether the read resumes the live Run (Task 11) rather than begins a new one: the
    /// carry-over is then [`CarryMode::Live`].
    pub resumed: bool,
    /// How each Item the resumed Run watched (`Begin::watched`) and the read no longer names
    /// left the scope while the engine was down, from its issue read again (Ruling B-T11e).
    /// Empty for a new Run's read.
    pub gone: BTreeMap<ItemId, GoneAs>,
    /// The live background rows a new Run's board step found by each Item's Worker name,
    /// their cwd under the Item's clone (I12; never under the write guard, nor for a resumed
    /// Run, whose reconcile follows its own Workers): written on the Items as their Workers.
    pub adopted: BTreeMap<ItemId, AdoptedRow>,
}

/// What a Run's I/O has to do next, from a commit: the actor hands it to the Run's task. It is
/// stored (engine-only) while the workspace's pause holds it (`workspace.paused.held`, user-flow
/// P3 Task 5, [`pause`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "work",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Work {
    /// Rate an Item.
    Rate {
        /// The Item.
        item: ItemId,
        /// What it is rated on.
        subject: RatingSubject,
    },
    /// Read the issue a request names (Task 12), or an Add work link names (P3).
    ReadRequest {
        /// The request doc, or the `addWork` doc.
        request: InboxId,
        /// The issue it names.
        key: IssueKey,
        /// An Add work link's: its doc's "Hold for my Yes", so the read lands as its loose Item
        /// though the doc is withdrawn meanwhile (Task 8 fix round 1, I2); `None` for a
        /// request's issue, whose read lands only while its doc waits. Absent: `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold: Option<bool>,
    },
    /// Write the trust entry of a repository's clone on its host (spec §9.1: with the commit
    /// that first holds a start in it for the entry, `dispatch::trust_writes`; or the trust
    /// `confirm`'s Yes, D4): the clone the board step read, found again as a rating finds it.
    Trust {
        /// The repository whose clone to trust.
        repo: RepoName,
        /// The machine whose clone the trust card named (its `Untrusted` start's, P3 Task 7: a
        /// start on the second machine is trusted there); none: the first that holds the clone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<HostName>,
    },
    /// Clone a repository onto a machine it is tied to that has no clone of it (user-flow P5,
    /// D11): into the machine's first clone folder, by the helper's own recipe. The actor runs
    /// it on a task of its own (no batch needs to run) and tells its state as a live fact; it
    /// passes the pause and runs under the write guard (a read of the code host), takes no
    /// agent place and no usage hold.
    CloneRepo {
        /// The repository.
        repo: RepoName,
        /// The tied machine with no clone of it.
        host: HostName,
    },
    /// Write the trust entry of a repository's clone on one tied, ticked machine at a connect
    /// the user made with a `repoSetup` doc (user-flow P5, D12, P5-R14: the connect is the
    /// consent). The actor runs it at once, no batch needed; it passes the pause, and the write
    /// guard holds it as it holds [`Work::Trust`]. A failed write leaves the first start's.
    TrustAtConnect {
        /// The repository.
        repo: RepoName,
        /// The machine whose clone to trust.
        host: HostName,
    },
    /// Read a repository's push right at its connect (user-flow P5, D13): GitHub's
    /// `viewerPermission`, which `setup_card::access_read` keeps as `RepoEntry.access`. The
    /// actor runs it at once, no batch needed; it passes the pause and runs under the write
    /// guard (a read), takes no agent place and no usage hold.
    ReadAccess {
        /// The repository.
        repo: RepoName,
    },
    /// Start a Worker on an Item (Task 8 gives it, Task 10 fills it, Task 11 runs it). A
    /// Worker's work: under the write guard the actor refuses it ([`Work::runs_a_worker`]).
    Dispatch {
        /// The Item.
        item: ItemId,
        /// The dev-server port its Worker takes (`dispatch::free_port`); none without a
        /// `devServer`.
        port: Option<u16>,
        /// The `worker.id` the Item held before this dispatch wrote its new Worker: the one
        /// rule never adopts that row (I5).
        stored: Option<String>,
        /// Whether it starts again an Item whose Worker a resumed Run found without an id (a
        /// dispatch the engine died in, Task 11 review): its `--bg` may have run, so a row the
        /// one rule adopts is the paid start's own.
        orphan: bool,
        /// Which start: it shapes the prompt (an escalation, a generic-prompt start).
        kind: StartKind,
    },
    /// Stop a Worker by its job id (`claude stop <id>`), then read the agents list until its
    /// row shows no live process: only then is `then`, the work that depends on the stop (a
    /// start in the same worktree, a resume), handed out (I5). A Worker's work.
    Stop {
        /// The Item.
        item: ItemId,
        /// The Worker's job id.
        id: String,
        /// What runs once the stop is confirmed.
        then: Option<Box<Work>>,
    },
    /// Resume a Worker's session with `text` on stdin (the resume once, `CONTINUE`): its
    /// stopped row goes on under its id, a gone one is resumed as a named copy in its
    /// worktree. A Worker's work.
    Resume {
        /// The Item.
        item: ItemId,
        /// The session to resume.
        session_id: String,
        /// What goes on stdin.
        text: String,
        /// When the resume was committed (epoch ms, `PendingWork::Resume.since`): its one
        /// rule adopts no row that started before it.
        since: Option<u64>,
        /// An Allow's grant: the resume is then a named copy in the worktree with
        /// `--allowedTools <r1> <r2> --`, or in Safe auto (`relay::relay_argv`); none for every
        /// other resume.
        rule: Option<Grant>,
        /// The queued inbox docs the resume delivers (Plan 2B Task 6); empty until then.
        docs: Vec<InboxId>,
        /// Whether a relaunch hands it out again ([`resuming`], Ruling P5-R53): its call may
        /// have run, so a recent copy of the Worker is its own and is adopted. On its first
        /// hand-out (false) it has made no call: a recent copy is a stray, which the executor
        /// stops before it runs its own `--resume`. Stored only when true; a store without it
        /// reads false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        orphan: bool,
    },
    /// Read a Worker's row and transcript tail for the user's `approval` of its `permission`
    /// Question (spec §4 step 2, Ruling 2B-P1): the Run answers with
    /// [`WorkerEvent::Relay`], and the doc stays untaken until it lands. A Worker's work.
    Relay {
        /// The Item.
        item: ItemId,
        /// The `permission` Question decided.
        question: QuestionId,
        /// The `approval` doc.
        inbox: InboxId,
        /// The user's decision.
        decision: Decision,
    },
    /// Read a Worker's row and transcript tail now, as the agents poll reads it (Task 14:
    /// after a resumed Run's reconcile), so its result lands before the first poll. A
    /// Worker's work.
    Tail {
        /// The Item.
        item: ItemId,
    },
    /// See that the dev servers of a repository listen, and start each that nothing listens
    /// on (a Worker's `QA:` line: the URL it names must lead somewhere, Ruling 2A-P23; a
    /// reconcile's repository with a live Worker, Ruling 2A-P9): the whole repository's, then
    /// the servers of `parts` (issue #7, `ResolvedSetup::qa_servers`). The Run's Worker side
    /// runs it (`workers::ensure_dev_server`, a no-op for a Setup with none of them) and sends
    /// [`WorkOutcome::DevServer`].
    Serve {
        /// The repository whose dev server.
        repo: RepoName,
        /// The machine it runs on: the Item's (`Item::machine`, P3 Task 7); none: the first
        /// machine that holds the clone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<HostName>,
        /// The folders of the Parts whose dev servers the QA uses too
        /// (`ResolvedSetup::qa_parts`); none: the whole repository's server alone (a store
        /// written before issue #7).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        parts: Vec<String>,
    },
    /// Start the QA server of an Item whose checks passed at `sha` (bounded resources, Task
    /// 11): the repository's dev server command (`qa_server_of`), run by the engine through the
    /// helper's `serve` in the Item's worktree on `port` (its Worker's, or the fixed QA port,
    /// `qa_port::serve_port`), with the Setup's environment values `env` filled with `port`. The
    /// executor keeps the server under the Item (`workers::DevServers`) until a
    /// [`Work::StopQa`], until the Item leaves its QA step (`qa_port::qa_servers_wanted`), or
    /// its clean up; a second one for the same Item replaces it. It sends
    /// [`WorkOutcome::QaServed`]. A Worker's work: the actor hands it with the Item's
    /// repository and server.
    ServeQa {
        /// The Item.
        item: ItemId,
        /// The machine it runs on: the Item's (`Item::machine`); none: the first machine that
        /// holds the clone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<HostName>,
        /// The Item's worktree, relative to the clone (`worker::worktree_of`).
        worktree: PathBuf,
        /// The port the server listens on.
        port: u16,
        /// The commit it serves.
        sha: String,
        /// The Setup's environment values (`qa_port::ServerEnvValue`), `{port}` still in them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        env: Vec<qa_port::ServerEnvValue>,
        /// Whose QA it serves (Task 17d): the Item's own, or its deep review's in `worktree`.
        #[serde(default, skip_serializing_if = "qa_port::QaFor::is_item")]
        target: qa_port::QaFor,
    },
    /// Stop the QA server the engine started for an Item ([`Work::ServeQa`]): at the answer of
    /// its QA card, and before a production preview takes its port; a deep review's at its QA's
    /// end. Nothing when none runs.
    StopQa {
        /// The Item.
        item: ItemId,
        /// Whose QA server: the Item's own or its deep review's (Task 17d).
        #[serde(default, skip_serializing_if = "qa_port::QaFor::is_item")]
        target: qa_port::QaFor,
    },
    /// Run the QA author for a Worker's `QA:` line (spec §4, Manual QA): one `claude -p` on
    /// Sonnet in the Worker's worktree on its host (`work/qa.rs`), answered with
    /// [`WorkOutcome::Qa`]. A Worker's work: a `-p` call on the Worker's host, so the write
    /// guard refuses it.
    Qa {
        /// The Item.
        item: ItemId,
        /// The `QA:` line's URL, or `n/a`.
        url: String,
        /// The `QA:` line's commit.
        sha: String,
        /// Whose QA it plans (Task 17d): a deep review's runs in `gh-<n>-deep`.
        #[serde(default, skip_serializing_if = "qa_port::QaFor::is_item")]
        target: qa_port::QaFor,
    },
    /// Run the tests of Item `item`'s open `qa` Question `question` in a browser (issue #67,
    /// `qa_run`): one `claude -p` on the Item's machine (`work/qa_run.rs`), answered with
    /// [`WorkOutcome::QaRan`]. `at` is when the user pressed Run automated QA, the run's key. A
    /// paid call on the Worker's host, as the QA author's: the usage hold, the pause and the
    /// write guard hold it.
    RunQa {
        /// The Item.
        item: ItemId,
        /// Its open `qa` Question.
        question: QuestionId,
        /// When the run was asked.
        at: Timestamp,
    },
    /// Run the tests the QA author wrote for review item `item`'s deep review at `head` in a
    /// browser (Task 17d, `deep_review::qa::authored`): the automated QA run of [`Work::RunQa`]
    /// in `gh-<n>-deep`, its url, commit and tests from `deep.qa`, not a Question. Answered with
    /// [`WorkOutcome::DeepQaRan`]. A paid call: the usage hold, the pause and the write guard
    /// hold it as they hold [`Work::RunQa`].
    RunDeepQa {
        /// The review item.
        item: ItemId,
        /// The full oid of the head its deep review read.
        head: String,
        /// When the run was asked: the key of its work folder.
        at: Timestamp,
    },
    /// Check that the QA server of Item `item`'s open `qa` Question `question` is ready (issue
    /// #84, `qa_ready`): one request to the card's address with the Setup's readiness check
    /// (`work/qa_ready.rs`), answered with [`WorkOutcome::QaReadyChecked`]. `at` is when the check
    /// was asked, its key. A read: the pause, the usage hold and the write guard let it pass.
    /// Handed to the Worker side, as it reads the Worker's worktree (the saved session).
    CheckQaReady {
        /// The Item.
        item: ItemId,
        /// Its open `qa` Question.
        question: QuestionId,
        /// When the check was asked.
        at: Timestamp,
    },
    /// Read the comments of a Research Item's issue for the engine's report comment
    /// (`research::REPORT_MARKER`): before its session starts, and after a restart lost a
    /// report comment's result. The poll's task runs it (a read: under the write guard too)
    /// and sends [`WorkOutcome::ReportRead`].
    ReadReport {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Post a Research Item's report on its issue (the REPORT card's Post as a comment): the
    /// poll's task reads the issue's node id and comments through `GithubClient::mutate` (held
    /// under the write guard: "would comment"), and sends [`WorkOutcome::Commented`]. The pause
    /// holds it.
    Comment {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The comment: the report's text with its marker (`research::text`).
        body: String,
    },
    /// Make one issue per ticked next step of a Research Item's report (the REPORT card's Make
    /// issues, P4 Task 7): the poll's task opens each in turn (`RepoCheck`, a read, then
    /// `createIssue`, held under the write guard: "would create <n> issues") and sends a
    /// [`WorkOutcome::IssueMade`] as each lands (Ruling R24). The pause holds it; no
    /// agent place, no usage hold.
    CreateIssues {
        /// The Item.
        item: ItemId,
        /// Each issue with the index of its next step.
        issues: Vec<(usize, NewIssue)>,
    },
    /// Read the issues of `repo` the engine's login made since `since` (Ruling R24: REST
    /// `GET /repos/{o}/{r}/issues?creator=<login>&since=<since>&state=all`, which has no search
    /// lag; pull requests skipped), after a restart lost a Make issues write's results: the
    /// poll's task runs it (a read: under the write guard too, and while paused) and sends
    /// [`WorkOutcome::IssuesFound`].
    FindIssues {
        /// The Item.
        item: ItemId,
        /// The repository the issues were made in.
        repo: RepoName,
        /// When the user answered Make issues.
        since: Timestamp,
    },
    /// Read which issues of a rating's `dependsOn` still block its Item (2C-U11): the poll's
    /// task reads them (a read: under the write guard too) and sends
    /// [`WorkOutcome::Blockers`].
    ReadDepends {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The rating's `dependsOn`, numbers in the Item's repository (Ruling 2C-P5).
        numbers: Vec<u32>,
    },
    /// Read what a Worker's `BLOCKED:` line names (Task 10, 2C-U11): the poll's task keeps
    /// the open issues the token can read that its Item's `blockedBy` does not hold, and with
    /// none the repository a new blocking issue opens in (the one the line names when it
    /// reads with issues on, else the Item's own, Ruling 2C-P10; reads: under the write guard
    /// too), and sends [`WorkOutcome::Blockers`].
    ReadBlocker {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// What the line names.
        line: BlockedLine,
    },
    /// The On Hold proposal's Yes, or a `retry` of what failed: the poll's task opens,
    /// links, moves and comments (each mutation held under the write guard) and sends
    /// [`WorkOutcome::Held`].
    Hold(HoldOrder),
    /// Read what landed of On Hold writes the engine died in (a resumed Board commit, or a
    /// `retry` of a check that did not read): the poll's task reads the issue's comments for
    /// `hold::HOLD_MARKER`, its `blockedBy`, and its card's Status (reads: under the write
    /// guard too), and sends [`WorkOutcome::HoldChecked`].
    CheckHold {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Read the facts of a followed PR (Plan 3A): the poll's task reads it within the read
    /// budget (`github::pr_reads_now`; a read: under the write guard too) and sends
    /// [`WorkOutcome::PrRead`]. Sent at the gate's Yes and a resumed Board commit for each
    /// followed Item ([`pr_reads`]); the poll also reads a PR whose probe line moved.
    ReadPr {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
    },
    /// Resolve the agreed threads of a followed PR, then ask the AI reviewer that opened one
    /// again (Plan 3A Task 10, rule 4): the poll's task runs each through
    /// `GithubClient::mutate` (held under the write guard) and sends
    /// [`WorkOutcome::Resolved`].
    Resolve {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id.
        pr: PrNodeId,
        /// The threads.
        threads: Vec<ThreadId>,
        /// The AI reviewer to ask again once a thread is resolved.
        ask_again: Option<AskAgain>,
    },
    /// Ask again the people whose approval is of an older head (Task 10, the stale
    /// re-request): the poll's task sends `requestReviews` through `GithubClient::mutate`
    /// and [`WorkOutcome::ReviewsRequested`].
    RequestReviews {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id.
        pr: PrNodeId,
        /// The head they are asked on (12 characters).
        head: String,
        /// Each login and its node id.
        reviewers: Vec<(String, ReviewerId)>,
    },
    /// Check a followed PR at `head` against its Item's design (Plan 3A Task 11, rule 7):
    /// one `claude -p` on the clone's host (`work/design_check.rs`), which holds no slot and
    /// counts no start (Ruling 3A-P1), answered with [`WorkOutcome::DesignChecked`]. A
    /// Worker's work: a `-p` call, so the write guard refuses it.
    DesignCheck {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The head's full oid.
        head: String,
    },
    /// Merge a followed PR at its head (Plan 3A Task 12): the poll's task reads the PR again,
    /// merges only while `pr_merge::recheck` reads the same head ready, with
    /// `expectedHeadOid`, through `GithubClient::mutate` (held under the write guard), and
    /// sends [`WorkOutcome::MergeTried`].
    Merge {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// What to merge, and how.
        order: MergeOrder,
    },
    /// Claim an Item's issue before its first start (spec §9.1, §10 rule 3): the poll's task
    /// adds the user to its assignees when it is not among them (never removing anyone), then,
    /// when the Setup has a board, moves its card to the in-progress Status, and sends
    /// [`WorkOutcome::Claimed`]. Handed out beside a first start ([`dispatch::dispatch_again`])
    /// and again at a resumed Board commit ([`claims_again`]); never under the write guard,
    /// which holds the start itself. An issue other people have is not assigned: the claim
    /// asks first (issue #12, [`Assigned::AsksFirst`]), and the user's Yes on the claim card
    /// sends it again with `beside` [`BesideOthers::Allowed`].
    Claim {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// Whether the user may be added beside other people who have the issue.
        #[serde(default, skip_serializing_if = "BesideOthers::is_ask")]
        beside: BesideOthers,
    },
    /// Move the card of an Item whose PR merged to its Setup's done Status (Plan 3A Task
    /// 13): the poll's task moves it (held under the write guard) and sends
    /// [`WorkOutcome::Moved`].
    MoveDone {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Move the card of an umbrella whose every open sub-issue is in review to its Setup's
    /// review Status (issue #42, `umbrella::goes_to_review`): the poll's task moves it (held
    /// under the write guard) and sends [`WorkOutcome::Moved`].
    MoveReview {
        /// The umbrella Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Move the card of an Item whose claim's or PR's move did not land to where Jarvis would
    /// have put it (issue #44, [`card_catch_up::missed`]): the poll's task moves it to the
    /// Status `missed` names under the Setup's words (held under the write guard) and sends
    /// [`WorkOutcome::CardCaughtUp`].
    CatchUpCard {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The move it missed.
        missed: Missed,
    },
    /// Close an Item's issue (Task 13: the "Part of" `choice`'s "Close it"), with a comment
    /// first when one is given (Task 14's umbrella): the poll's task closes it (held under the
    /// write guard) and sends [`WorkOutcome::IssueClosed`].
    CloseIssue {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The comment posted before the close; none for a plain close.
        comment: Option<String>,
    },
    /// Read the children of an umbrella Item (Plan 3A Task 14): the poll's task reads them
    /// (`UmbrellaChildren`, a read: under the guard too) and sends
    /// [`WorkOutcome::UmbrellaRead`].
    ReadUmbrella {
        /// The umbrella Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Read an Item's issue again and classify its row as the board read would now
    /// ([`clones_found`]: an Item `blocked` for no local clone whose repository a host now
    /// holds a clone of). The poll's task makes it part of a probe's change at once, a
    /// [`WorkOutcome::Changed`] naming the Item, so the gates, caps and asks of any board change
    /// decide it. A read: under the guard too.
    ClassifyAgain {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Read the user's part of an Item another person's open issue blocks (issue #37,
    /// `split::your_part`): the poll's task reads its issue's comments (its body is the board
    /// read's) and sends [`WorkOutcome::YourPartRead`]. A read: under the guard too.
    ReadYourPart {
        /// The blocked Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// Make the user's part of a blocked Item a sub-issue (issue #37, the split card's Yes):
    /// the poll's task opens it assigned to the user, links it as a sub-issue, adds it to the
    /// project of the parent's card with its iteration and Todo Status (each write held under
    /// the write guard) and sends [`WorkOutcome::Split`]. The pause holds it: a code-host
    /// write.
    Split(split::SplitOrder),
    /// The usage window's probe (spec §8.7): one `-p` call on `c1/low`, no tools, no schema, a
    /// $0.10 cap, on the rating host of `repo` (a start of it waits for the reading), whose
    /// stream writes `workspace.usage` ([`WorkOutcome::WindowsRead`]). The Run runs one at a time.
    /// No Worker's: the write guard holds it all the same, as no start runs under it.
    ReadWindows {
        /// The repository whose start waits for it.
        repo: RepoName,
    },
    /// Draft an issue from a `text` request's words (D12, board 4.2, [`super::issue_draft`]):
    /// one read-only `claude -p` call on the rating host of `repo`'s clone, on its rater's model
    /// and effort as the usage window lowers it, `--json-schema {title, what, doneWhen}`
    /// (`engine/prompts/draft.md`, the words fenced as data); the executor sends
    /// [`WorkOutcome::Drafted`]. A one-shot paid call (§10 rule 9): no Worker's, and the pause
    /// holds it; no rule hands it out under the write guard (the words become a request Item
    /// with the line "would draft the issue"), and the guard holds it as the backstop.
    DraftIssue {
        /// The `request` doc.
        request: InboxId,
        /// The repository the issue would be in.
        repo: RepoName,
        /// The request's words.
        text: String,
    },
    /// Create the issue of the user's Create on the draft card (board 4.2): the executor reads
    /// the repository (`RepoCheck`, a read: under the guard too), then sends `createIssue`
    /// through `GithubClient::mutate` (held under the write guard: "would create the issue"),
    /// and sends [`WorkOutcome::IssueCreated`]. The pause holds it: a code-host write.
    CreateIssue {
        /// The `request` doc.
        request: InboxId,
        /// The `issueDraft` doc that asked it.
        draft: InboxId,
        /// The repository.
        repo: RepoName,
        /// The issue's title.
        title: String,
        /// The issue's body (`issue_draft::issue_body`).
        body: String,
    },
    /// Create the issue of a taken-over review item's Issue step (the Review desk, Task 18c,
    /// `issue_draft::take_over_step`): the user's Create on its draft card, or its flow's
    /// create at once. Sent once, as [`Work::CreateIssue`], and answered by
    /// [`WorkOutcome::TakeOverIssueCreated`]; it makes no Item. The pause holds it: a
    /// code-host write.
    CreateTakeOverIssue {
        /// The review item taken over.
        item: ItemId,
        /// When the take over that asked it was taken (`TakeOver.at`): its outcome reaches that
        /// take over only, never a later one of the same PR.
        taken_at: Timestamp,
        /// The repository.
        repo: RepoName,
        /// The issue's title.
        title: String,
        /// The issue's body (`issue_draft::issue_body`).
        body: String,
    },
    /// Read a connected repository's Setup (user-flow spec §5.3; `work::setup`): on the first
    /// host that holds its clone (waited for while it is down), its tracked paths, the files
    /// `setup_detect::files_to_read` names, `setup_detect::detect`, then one read-only
    /// `claude -p` call for the `gaps` ([`super::setup_call`]), on the rater's model and effort
    /// as the usage window lowers it; the Run sends [`WorkOutcome::SetupRead`]. A one-shot call
    /// (§10 rule 9): no Worker's, and it runs under the write guard, as it writes nothing.
    ReadSetup {
        /// The repository.
        repo: RepoName,
    },
    /// Read a repository's flow file (P4 Task 11, D18, Ruling R31; `work::flow_file`): on the
    /// first host that holds its clone, the default branch's name from GitHub, one hardened
    /// fetch of it (`publish::fetch_argv`) unless `after` names it (a publish's base fetch just
    /// ran; another base reads nothing), then the blob of `origin/<default>:.jarvis/flows.json`
    /// and, when it is not `known`, its text: one [`WorkOutcome::FlowFileRead`]. A read: it runs
    /// under the write guard too, and nothing waits for it.
    ReadFlowFile {
        /// The repository.
        repo: RepoName,
        /// The blob the engine read last; none: never read.
        known: Option<String>,
        /// The base a publish fetched just before; none: the read fetches the default branch.
        after: Option<String>,
    },
    /// A wake at `at`, when the window card's No holds an Item until its window resets (spec
    /// §8.7): the Run sends [`WorkOutcome::WindowWake`] then, and the rule applies afresh.
    WakeAt {
        /// When.
        at: Timestamp,
    },
    /// Clean up after the merge (spec §5.6 "Clean up") or a Research Item's Done: on the clone's
    /// host, stop each session row of the worktree of Worker or Agent `name`
    /// (`clean_up::session_ids`), read the worktree (`clean_up::status_argv`,
    /// `clean_up::ahead_argv` past `base`) and, when it holds nothing that is not pushed (or
    /// `force`, the card's Remove), remove each session row (`clean_up::rm_answer`), the
    /// worktree and its branch; the Run sends [`WorkOutcome::CleanedUp`]. A Worker's work: the
    /// Item's Worker's handed out after its confirmed stop, another worktree's at once (P1
    /// Task 16); held by the write guard (its line `would clean up <name>`).
    CleanUp {
        /// The Item.
        item: ItemId,
        /// The Worker whose worktree (`<clone>/.claude/worktrees/<name>`) and branch
        /// (`worktree-<name>`) go.
        name: WorkerName,
        /// The Item's live Worker's job id, when it is that Worker; the session logs' record
        /// adds every other (`clean_up::session_ids`, read as the work is handed out).
        id: Option<String>,
        /// What its commits are judged against.
        base: clean_up::Base,
        /// The card's Remove: no reads, the work is removed all the same.
        force: bool,
    },
    /// Purge the session logs of Item `item`'s Worker or Agent `name` (spec §5.6, fact F13,
    /// [`super::log_purge`]): [`super::log_purge::LOG_DAYS`] after its worktree's clean up, on
    /// the clone's host of `repo`, the helper deletes each of `session_ids`' transcript files
    /// (and own folders) in the slug folder of its worktree (`<clone>/.claude/worktrees/<name>`,
    /// the sessions' `cwd`, which the Run resolves as the clean up does); the Run sends
    /// [`WorkOutcome::LogPurged`]. A Worker's work (its host's files), held by the write guard
    /// (its line `would purge the session logs of <name>`).
    PurgeLog {
        /// The Item.
        item: ItemId,
        /// Its repository: the record keeps it, as the Item may be gone.
        repo: RepoName,
        /// The Worker or Agent whose worktree the sessions ran in.
        name: WorkerName,
        /// The sessions' ids.
        session_ids: Vec<String>,
        /// The machine the sessions ran on (the record's, P3 Task 7); none: the first machine
        /// with the clone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<HostName>,
    },
    /// The plan reviewer's call on Item `item`'s work plan of round `round` (spec §4), handed
    /// out by its planner's `PLAN: done` ([`crate::domain::planner`]); Task 8 runs it.
    ReviewPlan {
        /// The Item.
        item: ItemId,
        /// The plan's round (`plan.reviewing`): a verdict of another round changes nothing.
        round: u8,
    },
    /// Run the repository's install and Checks on Item `item`'s change at `sha` (user-flow
    /// step 8, P1 Task 9, `work::checks`): on the clone's host, in the Worker's worktree, under
    /// the agent's session lock, the commands `checks::commands_for` names for the diff, one by
    /// one, each at most `checks::CHECK_TIMEOUT`, stopping at the first fail; the Run sends
    /// [`WorkOutcome::ChecksRan`]. A Worker's work (its worktree), handed with its Worker's name;
    /// the write guard does not hold it (the commands write nothing outside the worktree).
    RunChecks {
        /// The Item.
        item: ItemId,
        /// The commit the agent named (`READY:`, `QA:`, `FIXED:`).
        sha: String,
        /// How many checks failed in a row before this run (`checks::fails_in_a_row`).
        round: u8,
    },
    /// Run the Review step's reviewers on Item `item`'s change at `sha` (user-flow step 9, P2
    /// Task 7, `work::review`): on the clone's host, in the Worker's worktree, under the agent's
    /// session lock, each reviewer of the Setup's `review` row but the PR bots, one after
    /// another, each tried twice; the Run sends [`WorkOutcome::Reviewed`]. With `known` (an end at
    /// the commit whose blocking findings went back to the agent: the same findings come back)
    /// no reviewer runs, and the Run sends `known` as the outcome. A Worker's work (its
    /// worktree), handed with its Worker's name; the write guard holds it (no reviewer call
    /// runs under the guard: the rule writes "would review" instead).
    RunReview {
        /// The Item.
        item: ItemId,
        /// The reviewed commit (12 characters).
        sha: String,
        /// How many review rounds went to the agent in a row before this run
        /// (`review::rounds_in_a_row`).
        round: u8,
        /// The result the run sends without running a reviewer.
        known: Option<ReviewResult>,
    },
    /// Run the own command step `step` of Item `item` at `sha` (user-flow P4 Task 5, D13,
    /// `work::checks`): the Checks' run with the one command (the Setup's install and files to
    /// copy kept, its Checks and Parts left out), on the clone's host, in the Worker's worktree,
    /// under the agent's session lock; the Run sends [`WorkOutcome::OwnCommandRan`]. A read: the
    /// write guard does not hold it, and it takes no agent place.
    RunOwnCommand {
        /// The Item.
        item: ItemId,
        /// The own step.
        step: OwnStepId,
        /// The commit it runs at (12 characters).
        sha: String,
    },
    /// Ask a fresh read-only agent the own step `step` of Item `item` (P4 Task 5, D13,
    /// `work::review`): one `claude -p` on the step's model, in the Worker's worktree (the clone
    /// with none), whose last line is `PASS` or `FAIL: <reason>`; the Run sends
    /// [`WorkOutcome::FreshAgentAnswered`]. Under the write guard the rule writes "would run
    /// <name>" instead; no agent place; it waits above the usage hold.
    AskFreshAgent {
        /// The Item.
        item: ItemId,
        /// The own step.
        step: OwnStepId,
        /// The commit it checks; none after the plan.
        sha: Option<String>,
    },
    /// Run the review own step `step` of Item `item` at `sha` (P4 Task 5, `work::review`): the
    /// Review step's run with the step's own `ReviewSetup`; the Run sends
    /// [`WorkOutcome::OwnReviewed`]. Under the write guard the rule writes "would review"
    /// instead; no agent place; it waits above the usage hold, as the Review does.
    RunOwnReview {
        /// The Item.
        item: ItemId,
        /// The own step.
        step: OwnStepId,
        /// The reviewed commit (12 characters).
        sha: String,
    },
    /// Push Item `item`'s Worker's commit (user-flow step 11, P1 Task 10, `work::publish`): on the
    /// clone's host, in the Worker's worktree, `HEAD` checked to be `sha`, then
    /// `publish::push_argv` (that commit onto `onto` of `origin`, never the branch the worktree's
    /// `HEAD` names, Ruling R41, and never the repository's default branch, which the Run reads
    /// from GitHub before the push, Rulings R45 and R47b; no hook, `gh`
    /// as the credential helper for an `https` origin, outside the session lock, at most
    /// `publish::PUSH_TIMEOUT`); the Run sends [`WorkOutcome::Pushed`]. A Worker's work (its
    /// worktree), handed with its Worker's name; under the write guard the Run pushes nothing
    /// (`PushOutcome::Guarded`), so the guard does not hold the work itself.
    Push {
        /// The Item.
        item: ItemId,
        /// The commit the checks passed on (the agent's `READY:` one): what is pushed, and what
        /// the worktree's `HEAD` must still be (Ruling R35).
        sha: String,
        /// The head the remote branch must still have (`--force-with-lease`): only after a
        /// conflict round under `rebase` (Task 11); none for a plain push.
        expect: Option<String>,
        /// The branch pushed onto, always the engine's own record, never the branch the
        /// worktree's `HEAD` names (Ruling R41): the Item's own branch `worktree-<Worker name>`
        /// for a first publish (`publish::own_branch`), a PR's head branch for a fix round (P1
        /// Task 11: a Worker started on the PR's branch works in a worktree of its own name).
        onto: String,
    },
    /// Open the PR of Item `item`'s pushed `branch` (P1 Task 10, facts F4, F12): the poll's task
    /// reads the repository's id and default branch (once per Run), takes the head's open PR
    /// when it has one, else creates it (ready, not draft) onto `base` (the default branch when
    /// none), then asks the Setup's reviewers minus the user and the AI reviewer `ai` by their
    /// logins (`requestReviewsByLogin`, F15) and, with a board, moves the card of `key` to the
    /// review word; each write through `GithubClient::mutate` (held under
    /// the write guard). It sends [`WorkOutcome::PrOpened`].
    OpenPr {
        /// The Item.
        item: ItemId,
        /// Its repository.
        repo: RepoName,
        /// Its issue, whose card moves; none for a request's Item.
        key: Option<IssueKey>,
        /// The pushed branch: the PR's head.
        branch: String,
        /// The branch the PR goes onto: a cherry-pick's; none for the default branch.
        base: Option<String>,
        /// The PR's title.
        title: String,
        /// The PR's body.
        body: String,
        /// The AI reviewer asked beside the Setup's reviewers (the rating's `copilot`; none for a
        /// cherry-pick's PR).
        ai: Option<AiReviewer>,
    },
    /// Edit the title and body of Item `item`'s open PR (`key`, its head branch `head`) after
    /// its Worker wrote its PR text again for a red check on it (issue #32), or wrote new PR
    /// text in a commit's end on its open PR (issue #115): the poll's task
    /// reads the PR's node id (`PullRequestOfHead`, a read) and sends `UpdatePullRequest`
    /// (held under the write guard), then [`WorkOutcome::PrEdited`]. No code changes, no push.
    EditPr {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's head branch.
        head: String,
        /// The new title.
        title: String,
        /// The new body.
        body: String,
    },
    /// Start CI that did not start on Item `item`'s PR (`key`, node id `pr`) at `head` (its 12
    /// characters; issue #152, `ci_start`): the poll's task closes and reopens the PR
    /// (`ClosePullRequest`, `ReopenPullRequest`; held under the write guard), which keeps its
    /// approvals and runs the workflows a reopen runs, then [`WorkOutcome::CiStarted`]. Once
    /// per head.
    StartCi {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id.
        pr: PrNodeId,
        /// The head CI did not start on (12 characters).
        head: String,
    },
    /// Send review item `item`'s review on its PR (`key`, node id `pr`) at `commit`, the full
    /// oid the rules' read found (the Review desk, `review_write::at_read`): the poll's task
    /// reads the head again and sends `AddPullRequestReview` once, never again on a failure,
    /// then [`WorkOutcome::ReviewSent`]. Under the write guard it sends nothing and answers
    /// `Guarded`, which writes the "would" line.
    SubmitReview {
        /// The review item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id, from the read.
        pr: PrNodeId,
        /// The full oid the review is for.
        commit: String,
        /// What the review says.
        event: ReviewEvent,
        /// Its text.
        body: String,
        /// Its line comments.
        threads: Vec<ReviewThread>,
        /// A deep review's draft: its Comment or Request changes goes at the reviewed `commit`
        /// after the head moved; any other review goes only at the head.
        draft: bool,
    },
    /// Push the screenshots Item `item`'s PR text names (issue #131, `domain::shots`) to the
    /// orphan branch `assets/pr-<n>` of its PR (`key`), from its Worker's worktree's
    /// `shots::SHOTS_DIR`, on the clone's host with the host user's credentials and no hook, as
    /// the push (`work::shots`); the Run sends [`WorkOutcome::ShotsPushed`], whose rule edits the
    /// PR to `title` and `body` with each marker an image ([`Work::EditPr`]). Under the write
    /// guard nothing is pushed.
    PushShots {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's head branch.
        head: String,
        /// The PR's title.
        title: String,
        /// The PR's body, its markers as written.
        body: String,
        /// The markers of `body` that name a screenshot of the QA run (issue #131): its bytes
        /// come from the HUD's asset store, not from the worktree.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        qa: Vec<shots::QaShot>,
    },
    /// Read Item `item`'s `branch` on GitHub after its first push git refused for the
    /// branch's other commits (P2 Task 9, `publish::other_commits`): the poll's task reads its
    /// head (`RefOf`) and its open PR in the repository itself (`PullRequestOfHead`), and sends
    /// [`WorkOutcome::BranchRead`]. Reads: under the write guard too.
    ReadBranch {
        /// The Item.
        item: ItemId,
        /// Its repository.
        repo: RepoName,
        /// The worktree's branch git refused.
        branch: String,
    },
    /// Delete the head `branch` of Item `item`'s merged PR (P2 Task 9,
    /// `pr_merge::head_to_delete`): the poll's task reads the repository's
    /// `deleteBranchOnMerge` and default branch, the branch and the open PRs based on it
    /// (`RefOf`), and deletes it (`DeleteRef`, through `GithubClient::mutate`: held under the
    /// write guard) unless the repository does it itself, it is gone, it is the default branch,
    /// an open PR is based on it (Ruling R39) or its head is no longer `head`; it sends
    /// [`WorkOutcome::BranchDeleted`].
    DeleteBranch {
        /// The Item.
        item: ItemId,
        /// Its repository.
        repo: RepoName,
        /// The merged PR's head branch.
        branch: String,
        /// The merged PR's head (full oid): the branch must still be at it.
        head: String,
    },
    /// Fetch the PR's base branch into the clone's `origin/<base>` before a conflict round is
    /// sent (P1 Task 11, Ruling R42: the agent's `gh` is signed out, so it cannot fetch a private
    /// https origin): on the clone's host, with the host user's credentials and no hook
    /// (`publish::fetch_argv`); the Run sends [`WorkOutcome::BaseFetched`]. Under the write guard
    /// too: it writes nothing outside the clone's remote-tracking refs.
    FetchBase {
        /// The Item.
        item: ItemId,
        /// Its repository: the host of its clone fetches.
        repo: RepoName,
        /// The PR's base branch.
        base: String,
        /// The PR's head (12 characters) the round is for.
        head: String,
    },
    /// Read a followed PR's facts with the last lines of each failing GitHub Actions check's job
    /// log (P1 Task 11, fact F11): a checks round's text carries them. The poll's task reads it
    /// as [`Work::ReadPr`] does, then each log (REST, a read: under the write guard too), and
    /// sends [`WorkOutcome::PrRead`].
    ReadLogs {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
    },
    /// Move Item `item`'s card (its issue `key`) to its Setup's hold word (D9), the On Hold move
    /// a reader reported while the workspace was paused ([`HoldOutcome::Paused`], P3 Task 5):
    /// the pause holds it until Resume, then the poll's task moves the card as its On Hold
    /// step does (held under the write guard) and sends [`WorkOutcome::HoldMoved`].
    HoldCard {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// Why it waits: its row's `why` (the blocker it names).
        why: String,
    },
    /// Post the Worker's reply `body` on the review `thread` of Item `item`'s PR (P1 Task 11,
    /// fact F5): the poll's task sends `addPullRequestReviewThreadReply` through
    /// `GithubClient::mutate` (held under the write guard) and [`WorkOutcome::Replied`].
    Reply {
        /// The Item.
        item: ItemId,
        /// The thread.
        thread: ThreadId,
        /// The reply.
        body: String,
    },
    /// Read a review item's change facts at its head (the Review desk): a GitHub read with no
    /// token, sent by a reader's read before Start too (`rules::quick_read::with_change_reads`).
    ReadChanges {
        /// The review item.
        item: ItemId,
        /// The full oid of the head to read.
        head: String,
    },
    /// The quick read of a review item at its head (step V1): one read-only `-p` call on the
    /// machine of its Tie that holds its clone (`rules::quick_read::reads`).
    QuickRead {
        /// The review item.
        item: ItemId,
        /// The full oid of the head it reads.
        head: String,
        /// The machine whose clone it reads.
        host: HostName,
    },
    /// The deep review of review item `item` at `head` (a full oid; the Review desk, Task 17a,
    /// `deep_review::take`): `reviewers` on the PR's head in the worktree `worker`
    /// (`gh-<n>-deep`), then, only when `runs_code`, the install and the Checks; then
    /// [`WorkOutcome::DeepReviewed`]. The domain decided `reviewers` and `runs_code`: the work
    /// layer runs exactly them. "Deep review again" names the same `worker` while the first
    /// worktree may still exist: the run resets an existing `gh-<n>-deep` worktree and its branch
    /// to `head`, which is safe because a deep review never writes in it.
    DeepReview {
        /// The review item.
        item: ItemId,
        /// The full oid of the head it reviews.
        head: String,
        /// Its worktree's name.
        worker: WorkerName,
        /// The reviewers that run, in order.
        reviewers: Vec<super::review::ReviewerSpec>,
        /// Whether the head may run code: the install and the Checks.
        runs_code: bool,
    },
    /// Delete the ref a review item's PR head was fetched into (`pr_ref::pr_head_ref`) from
    /// every clone of its repository, once the item ended (its clean up): the ref pins the
    /// PR's objects from git's gc. A local git call that writes nothing others see.
    DropPrRef {
        /// The review item.
        item: ItemId,
        /// Its repository.
        repo: RepoName,
        /// Its PR's number.
        n: u32,
    },
}

impl Work {
    /// The Item this work is for; none for a repository's or the workspace's work (a trust
    /// write, a dev server, a Setup read, a usage probe, a wake) and a request's read, whose Item
    /// does not exist yet. The actor hands it to that Item's batch's task (`batch_view`).
    #[must_use]
    pub(crate) fn item(&self) -> Option<&ItemId> {
        match self {
            Self::Rate { item, .. }
            | Self::Dispatch { item, .. }
            | Self::Stop { item, .. }
            | Self::Resume { item, .. }
            | Self::Relay { item, .. }
            | Self::Tail { item, .. }
            | Self::Qa { item, .. }
            | Self::ServeQa { item, .. }
            | Self::StopQa { item, .. }
            | Self::RunQa { item, .. }
            | Self::RunDeepQa { item, .. }
            | Self::CheckQaReady { item, .. }
            | Self::ReadReport { item, .. }
            | Self::FindIssues { item, .. }
            | Self::Comment { item, .. }
            | Self::CreateIssues { item, .. }
            | Self::ReadDepends { item, .. }
            | Self::ReadBlocker { item, .. }
            | Self::CheckHold { item, .. }
            | Self::ReadPr { item, .. }
            | Self::Resolve { item, .. }
            | Self::RequestReviews { item, .. }
            | Self::DesignCheck { item, .. }
            | Self::Merge { item, .. }
            | Self::Claim { item, .. }
            | Self::MoveDone { item, .. }
            | Self::MoveReview { item, .. }
            | Self::CatchUpCard { item, .. }
            | Self::CloseIssue { item, .. }
            | Self::ReadUmbrella { item, .. }
            | Self::ReadYourPart { item, .. }
            | Self::ClassifyAgain { item, .. }
            | Self::CleanUp { item, .. }
            | Self::PurgeLog { item, .. }
            | Self::ReviewPlan { item, .. }
            | Self::RunChecks { item, .. }
            | Self::RunReview { item, .. }
            | Self::RunOwnCommand { item, .. }
            | Self::AskFreshAgent { item, .. }
            | Self::RunOwnReview { item, .. }
            | Self::Push { item, .. }
            | Self::OpenPr { item, .. }
            | Self::EditPr { item, .. }
            | Self::StartCi { item, .. }
            | Self::SubmitReview { item, .. }
            | Self::ReadBranch { item, .. }
            | Self::DeleteBranch { item, .. }
            | Self::FetchBase { item, .. }
            | Self::PushShots { item, .. }
            | Self::ReadLogs { item, .. }
            | Self::HoldCard { item, .. }
            | Self::Reply { item, .. }
            | Self::ReadChanges { item, .. }
            | Self::QuickRead { item, .. }
            | Self::DeepReview { item, .. }
            | Self::DropPrRef { item, .. }
            | Self::CreateTakeOverIssue { item, .. } => Some(item),
            Self::Hold(order) => Some(&order.item),
            Self::Split(order) => Some(&order.item),
            Self::ReadRequest { .. }
            | Self::DraftIssue { .. }
            | Self::CreateIssue { .. }
            | Self::Trust { .. }
            | Self::CloneRepo { .. }
            | Self::TrustAtConnect { .. }
            | Self::ReadAccess { .. }
            | Self::Serve { .. }
            | Self::ReadWindows { .. }
            | Self::ReadSetup { .. }
            | Self::ReadFlowFile { .. }
            | Self::WakeAt { .. } => None,
        }
    }

    /// The read of PR #`number` of `repo`, followed by Item `id`.
    #[must_use]
    pub(crate) fn read_pr(id: &ItemId, repo: RepoName, number: u32) -> Self {
        Self::ReadPr {
            item: id.clone(),
            key: PrKey {
                repo,
                number,
                item: id.clone(),
            },
        }
    }

    /// Whether this work reaches a Worker (a `claude --bg`, `agents`, `stop` or `--resume`
    /// call, or the design check's `-p`). The write guard holds all of it but the design
    /// check ([`Work::held_by_the_guard`]).
    #[must_use]
    pub(crate) fn runs_a_worker(&self) -> bool {
        match self {
            Self::Dispatch { .. }
            | Self::Stop { .. }
            | Self::Resume { .. }
            | Self::Tail { .. }
            | Self::Relay { .. }
            | Self::Qa { .. }
            // Bounded resources, Task 11: a server in the Item's worktree, which the actor
            // hands with the Item's repository and server.
            | Self::ServeQa { .. }
            | Self::StopQa { .. }
            | Self::RunQa { .. }
            | Self::RunDeepQa { .. }
            // It reads the Worker's worktree (the saved session): the Worker side's.
            | Self::CheckQaReady { .. }
            | Self::DesignCheck { .. }
            | Self::CleanUp { .. }
            | Self::PurgeLog { .. }
            | Self::ReviewPlan { .. }
            | Self::RunChecks { .. }
            | Self::RunReview { .. }
            | Self::RunOwnCommand { .. }
            | Self::AskFreshAgent { .. }
            | Self::RunOwnReview { .. }
            | Self::Push { .. }
            // A host's git call in the clone, as the push: handed with the Worker's work.
            | Self::FetchBase { .. }
            // Issue #131: a host's git calls in the worktree and a push, as the push.
            | Self::PushShots { .. }
            // The Review desk: the actor hands each with what the store holds of its item (the
            // PR's number, its base, step V1's call), and the executor dedupes them.
            | Self::ReadChanges { .. }
            | Self::QuickRead { .. }
            // Task 17a: a worktree on the clone's machine and its reviewers' calls, as the review.
            | Self::DeepReview { .. } => true,
            // A dev server is no `claude` call: it reaches no Worker, nor GitHub.
            Self::Rate { .. }
            | Self::ReadRequest { .. }
            | Self::Trust { .. }
            | Self::CloneRepo { .. }
            | Self::TrustAtConnect { .. }
            | Self::ReadAccess { .. }
            | Self::Serve { .. }
            // GitHub's, not a Worker's: reads, and writes the client's guard holds.
            | Self::ReadReport { .. }
            | Self::FindIssues { .. }
            | Self::Comment { .. }
            | Self::CreateIssues { .. }
            | Self::ReadDepends { .. }
            | Self::ReadBlocker { .. }
            | Self::Hold(_)
            | Self::CheckHold { .. }
            | Self::ReadPr { .. }
            | Self::Resolve { .. }
            | Self::RequestReviews { .. }
            | Self::Reply { .. }
            | Self::ReadLogs { .. }
            | Self::Merge { .. }
            | Self::Claim { .. }
            | Self::MoveDone { .. }
            | Self::MoveReview { .. }
            | Self::CatchUpCard { .. }
            | Self::CloseIssue { .. }
            | Self::ReadUmbrella { .. }
            | Self::ReadYourPart { .. }
            | Self::Split(_)
            | Self::ClassifyAgain { .. }
            | Self::HoldCard { .. }
            | Self::ReadWindows { .. }
            | Self::WakeAt { .. }
            | Self::OpenPr { .. }
            | Self::EditPr { .. }
            | Self::StartCi { .. }
            | Self::SubmitReview { .. }
            | Self::ReadBranch { .. }
            | Self::DeleteBranch { .. }
            // A read-only `-p` call in the clone: no Worker's.
            | Self::ReadSetup { .. }
            // A fetch and a read of the clone: no Worker's.
            | Self::ReadFlowFile { .. }
            | Self::DraftIssue { .. }
            // GitHub's: a write the client's guard holds.
            | Self::CreateIssue { .. }
            | Self::CreateTakeOverIssue { .. }
            // The Review desk: a local git call in each clone, which needs nothing of the store.
            | Self::DropPrRef { .. } => false,
        }
    }

    /// Whether the actor refuses this work under the write guard (U18, Ruling 3B-P7): a
    /// Worker's work ([`Work::runs_a_worker`]) but the design check, a read-only `-p` call
    /// that runs under the guard as without it (3B-U2), and the trust write (final review M4,
    /// no Worker's, and a write to the host's `.claude.json`). No rule hands such work under
    /// the guard (a start is a "would start" line, a fix a "would send fix" line, a trust Yes a
    /// "would trust" line, a doc for a Worker is taken with `guard::NOTHING_SENT`): the refusal
    /// is the backstop.
    #[must_use]
    pub(crate) fn held_by_the_guard(&self) -> bool {
        match self {
            Self::Dispatch { .. }
            | Self::Stop { .. }
            | Self::Resume { .. }
            | Self::Tail { .. }
            | Self::Relay { .. }
            | Self::Qa { .. }
            // No dev server runs under the write guard (Ruling 3B-P7); its rule writes "would
            // send" instead.
            | Self::ServeQa { .. }
            | Self::RunQa { .. }
            | Self::RunDeepQa { .. }
            | Self::Trust { .. }
            | Self::TrustAtConnect { .. }
            | Self::ReadWindows { .. }
            | Self::CleanUp { .. }
            | Self::PurgeLog { .. }
            | Self::ReviewPlan { .. }
            | Self::RunReview { .. }
            // An own step's paid call (P4 Task 5): the rule writes "would …" instead.
            | Self::AskFreshAgent { .. }
            | Self::RunOwnReview { .. }
            // The draft's paid call: no rule hands it out under the guard.
            | Self::DraftIssue { .. }
            // Its rule writes "would run a deep review" instead.
            | Self::DeepReview { .. } => true,
            Self::DesignCheck { .. }
            // Issue #84: the QA readiness check is a read.
            | Self::CheckQaReady { .. }
            // A stop starts nothing.
            | Self::StopQa { .. }
            // A clone and the push right's read are reads of the code host (user-flow P5, D11,
            // D13).
            | Self::CloneRepo { .. }
            | Self::ReadAccess { .. }
            | Self::RunChecks { .. }
            // An own command is a read, as the Checks (P4 Task 5).
            | Self::RunOwnCommand { .. }
            // The Run holds the push itself (it reads the branch, sends nothing), and the open's
            // writes go through the client's guard.
            | Self::Push { .. }
            | Self::FetchBase { .. }
            | Self::PushShots { .. }
            | Self::OpenPr { .. }
            | Self::EditPr { .. }
            | Self::StartCi { .. }
            | Self::SubmitReview { .. }
            | Self::ReadBranch { .. }
            | Self::DeleteBranch { .. }
            | Self::Rate { .. }
            | Self::ReadRequest { .. }
            | Self::Serve { .. }
            | Self::ReadReport { .. }
            | Self::FindIssues { .. }
            | Self::Comment { .. }
            | Self::CreateIssues { .. }
            | Self::ReadDepends { .. }
            | Self::ReadBlocker { .. }
            | Self::Hold(_)
            | Self::CheckHold { .. }
            | Self::ReadPr { .. }
            | Self::Resolve { .. }
            | Self::RequestReviews { .. }
            | Self::Reply { .. }
            | Self::ReadLogs { .. }
            | Self::Merge { .. }
            | Self::Claim { .. }
            | Self::MoveDone { .. }
            | Self::MoveReview { .. }
            | Self::CatchUpCard { .. }
            | Self::CloseIssue { .. }
            | Self::ReadUmbrella { .. }
            | Self::ReadYourPart { .. }
            | Self::Split(_)
            | Self::ClassifyAgain { .. }
            | Self::HoldCard { .. }
            | Self::WakeAt { .. }
            | Self::ReadSetup { .. }
            // A read: it runs under the guard too (P4 Task 11).
            | Self::ReadFlowFile { .. }
            // Its write goes through the client's guard: "would create the issue".
            | Self::CreateIssue { .. }
            | Self::CreateTakeOverIssue { .. }
            // Reads: the quick read writes nothing, so it runs under the guard as without it.
            | Self::ReadChanges { .. }
            | Self::QuickRead { .. }
            // It deletes only the ref a quick read run under the guard made too.
            | Self::DropPrRef { .. } => false,
        }
    }
}

/// What an Item is rated on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "on", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RatingSubject {
    /// Its issue.
    Issue(IssueKey),
    /// A request's text, in its repository.
    Request {
        /// The repository the request is for.
        repo: RepoName,
        /// The Item's `req-<k>`.
        number: RequestNumber,
        /// The request's text: the Item's title.
        text: String,
    },
}

/// What one rating came to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one per rating, moved once into the actor's apply: never held in bulk"
)]
pub enum RatingOutcome {
    /// The rater's object passed its rules.
    Done {
        /// The rater's object.
        rating: Rating,
        /// The hash of the text it rated.
        hash: TextHash,
        /// What the engine decided beside it: the copilot rule and the checked branches.
        decided: Decided,
    },
    /// Both tries failed, or no host holds the clone.
    Failed {
        /// The last try's reason.
        reason: String,
    },
}

/// What one piece of a Run's I/O came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkOutcome {
    /// The board is read: the first state is committed.
    Board(BoardRead),
    /// A review item's change facts read ([`Work::ReadChanges`]): what GitHub listed at a
    /// head, or why the read failed.
    ChangesRead {
        /// The review item.
        item: ItemId,
        /// The read, or why there is none.
        outcome: Result<super::change_facts::PrFiles, String>,
    },
    /// A review item's quick read ended ([`Work::QuickRead`]): the read of `head`, or why the
    /// call gave none.
    QuickRead {
        /// The review item.
        item: ItemId,
        /// The full oid of the head it read.
        head: String,
        /// The read, or why there is none.
        outcome: Result<super::quick_read::QuickRead, String>,
    },
    /// A review item's deep review ended ([`Work::DeepReview`]): what it found at `head`, or why
    /// it found nothing.
    DeepReviewed {
        /// The review item.
        item: ItemId,
        /// The full oid of the head it reviewed.
        head: String,
        /// Its findings and checks, or why it failed.
        outcome: Result<super::deep_review::DeepRun, String>,
    },
    /// A QA tunnel's `ssh` ended while it was wanted (spec §4.8): `reason` is a line on the Items
    /// it serves, once per Question round, and QA can still be answered.
    TunnelFailed {
        /// The tunnel.
        key: qa::TunnelKey,
        /// Why, as `ssh` said it.
        reason: String,
    },
    /// A board read failed for good (3B-U4, Ruling 3B-P13): the Run keeps its state and
    /// shows `reason` as `run.boardError`, and the board is read again at each poll.
    BoardUnread {
        /// Why the board does not read.
        reason: String,
    },
    /// One Item's rating finished, failed or was capped.
    Rated {
        /// The Item.
        item: ItemId,
        /// What came of it.
        outcome: RatingOutcome,
    },
    /// Every rating of the Run is done: the gate is asked and the Run waits.
    Settled,
    /// A probe of the source saw no change since the last one (or it is the first, the
    /// baseline): it commits nothing (Ruling B13; user-flow P3 stores no probe times).
    Probed {
        /// When the probe's answer was in.
        at: Timestamp,
    },
    /// A probe saw a change, and the poll read what changed (D7): applied in one commit.
    Changed(BoardChange),
    /// The issue a request names is read (Task 12): its row, classified, or why not.
    RequestRead {
        /// The request doc, or the `addWork` doc.
        request: InboxId,
        /// The issue's row, or the reason the read failed.
        outcome: Result<Row, String>,
        /// The work's `hold` ([`Work::ReadRequest`]): an Add work link's, `None` for a
        /// request's issue.
        hold: Option<bool>,
        /// The issue read (an Add work link's read that failed leaves its doc's `items` by it).
        key: IssueKey,
    },
    /// The issue draft's call for a request ended (D12): its draft, or why there is none.
    Drafted {
        /// The request doc.
        request: InboxId,
        /// The repository the issue would be in.
        repo: RepoName,
        /// The draft, or the reason the call gave none.
        outcome: Result<super::issue_draft::DraftText, String>,
    },
    /// The issue draft's call for a request waits for its machine, which is down, or for a
    /// model place on it (`place`, bounded resources), or no longer (`host` none; P4 Task 6,
    /// P3's M6): said on the request's note.
    DraftWaits {
        /// The request doc.
        request: InboxId,
        /// The machine it waits for; none once it does not wait.
        host: Option<HostName>,
        /// It waits for a model place on `host`, not for `host` itself.
        place: bool,
    },
    /// The create of a draft's issue ended (board 4.2): the issue, the write guard's hold, or
    /// GitHub's words.
    IssueCreated {
        /// The request doc.
        request: InboxId,
        /// The `issueDraft` doc that asked it.
        draft: InboxId,
        /// The repository.
        repo: RepoName,
        /// The issue's title.
        title: String,
        /// The issue's body.
        body: String,
        /// What came of it.
        outcome: Result<Opened, String>,
    },
    /// The create of a taken-over review item's issue ended (Task 18c): the issue, the write
    /// guard's hold, or GitHub's words.
    TakeOverIssueCreated {
        /// The review item taken over.
        item: ItemId,
        /// When the take over that asked it was taken.
        taken_at: Timestamp,
        /// The repository.
        repo: RepoName,
        /// The issue's title.
        title: String,
        /// What came of it.
        outcome: Result<Opened, String>,
    },
    /// What the board step read of one repository with a Todo Item (D4, the reviewers),
    /// once per Run, right after the Board commit.
    RepoRead(RepoFacts),
    /// The agents list of a host the Run's Workers name, read once before the agents poll
    /// follows them there (Task 14, D7): the reconcile of each Item's Worker on that host.
    Reconciled {
        /// The host.
        host: HostName,
        /// Its rows.
        rows: Vec<AgentRow>,
        /// Each repository's clone on that host, by which a row's cwd is matched.
        clones: BTreeMap<RepoName, PathBuf>,
        /// Whether this Run reconciled the host before, on a connection it lost since: a
        /// mid-Run reconcile ([`agents::ReconcileOn::Reconnect`]), not a Run's first.
        again: bool,
    },
    /// What a Worker's start came to (Task 11).
    Worker {
        /// The Item.
        item: ItemId,
        /// What came of its start.
        event: WorkerEvent,
    },
    /// The dev server of a repository listens (its port) or did not start (why; the end of
    /// its stderr in it) (Task 15, D19): checked before the repository's first Worker of the
    /// Run, at a reconcile and at a `QA:` line ([`Work::Serve`]).
    DevServer {
        /// The repository.
        repo: RepoName,
        /// Its port, or why it did not start.
        outcome: Result<u16, String>,
    },
    /// What a [`Work::ServeQa`] of Item `item` at `sha` came to (bounded resources, Task 11):
    /// the address a person opens once the server listens, or why it did not start (its last
    /// output in it).
    QaServed {
        /// The Item.
        item: ItemId,
        /// The commit it serves.
        sha: String,
        /// Whose QA it serves (Task 17d).
        target: qa_port::QaFor,
        /// The server's address, or why it did not start.
        outcome: Result<String, String>,
    },
    /// What a [`Work::RunReview`] came to at the commit `sha` (P2 Task 7).
    Reviewed {
        /// The Item.
        item: ItemId,
        /// The reviewed commit, as the work named it.
        sha: String,
        /// Each reviewer's findings, or why it did not run.
        result: ReviewResult,
        /// The findings the user dropped, each at its line at `sha` or marked changed (issues
        /// #31 and #80, `dispute::moved`); none when the run read none (a known result, a run
        /// that stopped): the Item's waivers stay.
        waivers: Option<Vec<dispute::Waiver>>,
    },
    /// What a [`Work::RunOwnCommand`] came to at the commit `sha` (P4 Task 5).
    OwnCommandRan {
        /// The Item.
        item: ItemId,
        /// The own step.
        step: OwnStepId,
        /// The commit it ran at, as the work named it.
        sha: String,
        /// What came of it: a Check's result.
        result: ChecksResult,
        /// The worktree's ignored files before and after the command (Ruling R46).
        ignored: Option<IgnoredRead>,
    },
    /// What a [`Work::AskFreshAgent`] came to (P4 Task 5): its verdict, or why the call gave
    /// none.
    FreshAgentAnswered {
        /// The Item.
        item: ItemId,
        /// The own step.
        step: OwnStepId,
        /// The commit it checked, as the work named it.
        sha: Option<String>,
        /// `PASS`, `FAIL: <reason>`, or why the call failed.
        outcome: Result<super::own_step::FreshVerdict, String>,
    },
    /// What a [`Work::RunOwnReview`] came to at the commit `sha` (P4 Task 5).
    OwnReviewed {
        /// The Item.
        item: ItemId,
        /// The own step.
        step: OwnStepId,
        /// The reviewed commit, as the work named it.
        sha: String,
        /// Each reviewer's findings, or why it did not run.
        result: ReviewResult,
    },
    /// What a [`Work::RunChecks`] came to at the commit `sha` (P1 Task 9).
    ChecksRan {
        /// The Item.
        item: ItemId,
        /// The commit the checks ran at, as the work named it.
        sha: String,
        /// What came of it.
        result: ChecksResult,
        /// The worktree's ignored files before and after the commands (Ruling R46); none when
        /// they did not read.
        ignored: Option<IgnoredRead>,
        /// The paths the change touches against the default branch, as the run's diff read
        /// them (user-flow P4 Task 3: a Run when "paths" or "a part" reads them); none when it
        /// did not read.
        changed: Option<Vec<String>>,
    },
    /// What a [`Work::Push`] came to (P1 Task 10).
    Pushed {
        /// The Item.
        item: ItemId,
        /// What came of it.
        outcome: PushOutcome,
    },
    /// What a [`Work::OpenPr`] came to (P1 Task 10): the PR (opened, found open, held by the
    /// guard, or why not), the reviewers asked and what came of it (none: no one to ask, or no
    /// PR), and the card's move to the review word (none: no board, no card, or no PR).
    PrOpened {
        /// The Item.
        item: ItemId,
        /// The branch the PR is for.
        branch: String,
        /// The PR, or why GitHub did not open it.
        opened: Result<PrOpening, String>,
        /// The logins asked, and what came of it.
        reviewers: Option<(Vec<String>, Result<WriteOutcome, String>)>,
        /// The AI reviewer asked, and what came of it (a refusal is a line, never a block).
        ai: Option<(AiReviewer, Result<WriteOutcome, String>)>,
        /// The review word, and what came of the card's move.
        moved: Option<(String, HoldOutcome)>,
        /// What came of the user added to the PR's assignees (issue #32); none when no PR
        /// opened or the user's id did not read.
        assigned: Option<Result<WriteOutcome, String>>,
        /// What came of the PR added to its issue's project (issue #32): only with Board words
        /// and a card of the issue.
        project: Option<Result<WriteOutcome, String>>,
    },
    /// What a [`Work::StartCi`] came to (issue #152).
    CiStarted {
        /// The Item.
        item: ItemId,
        /// Its PR's number.
        number: u32,
        /// The head CI did not start on (12 characters).
        head: String,
        /// What came of the close and reopen, or GitHub's words.
        outcome: Result<WriteOutcome, String>,
    },
    /// What a [`Work::SubmitReview`] came to (the Review desk).
    ReviewSent {
        /// The review item.
        item: ItemId,
        /// The full oid the review was for.
        commit: String,
        /// What the review says.
        event: ReviewEvent,
        /// What GitHub did, or why it was not sent.
        result: Result<SendOutcome, SendError>,
    },
    /// What a [`Work::EditPr`] came to (issue #32).
    PrEdited {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The title sent.
        title: String,
        /// What came of it, or GitHub's words.
        outcome: Result<WriteOutcome, String>,
    },
    /// What a [`Work::PushShots`] came to (issue #131): its order's PR, title and body back,
    /// and what came of the push.
    ShotsPushed {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's head branch.
        head: String,
        /// The PR's title.
        title: String,
        /// The PR's body, its markers as written.
        body: String,
        /// What came of the push.
        outcome: shots::ShotsOutcome,
    },
    /// What a [`Work::ReadBranch`] came to (P2 Task 9): the branch (none: gone), or why it did
    /// not read.
    BranchRead {
        /// The Item.
        item: ItemId,
        /// The branch read.
        branch: String,
        /// The branch on GitHub, or why not.
        read: Result<Option<RemoteBranch>, String>,
    },
    /// What a [`Work::DeleteBranch`] came to (P2 Task 9).
    BranchDeleted {
        /// The Item.
        item: ItemId,
        /// The branch.
        branch: String,
        /// What came of it, or GitHub's words.
        outcome: Result<BranchDeletion, String>,
    },
    /// What the QA author's call for a Worker's `QA:` line came to ([`Work::Qa`]): a plan, no
    /// test possible, or why it failed.
    Qa {
        /// The Item.
        item: ItemId,
        /// The `QA:` line's URL, or `n/a`.
        url: String,
        /// The `QA:` line's commit.
        sha: String,
        /// The round the author planned.
        round: u32,
        /// Whose QA it planned (Task 17d).
        target: qa_port::QaFor,
        /// What came of it.
        outcome: QaOutcome,
    },
    /// What the automated QA run of Item `item`'s `qa` Question `question`, asked at `at`, came
    /// to ([`Work::RunQa`], issue #67): each test the run answered, with its screenshot's bytes
    /// the actor stores before the commit, or why it failed.
    QaRan {
        /// The Item.
        item: ItemId,
        /// Its `qa` Question.
        question: QuestionId,
        /// When the run was asked.
        at: Timestamp,
        /// What came of it.
        outcome: Result<Vec<qa_run::RanTest>, String>,
    },
    /// What the automated QA run of review item `item`'s deep review at `head`, asked at `at`,
    /// came to ([`Work::RunDeepQa`], Task 17d): each test the run answered, or why it failed.
    DeepQaRan {
        /// The review item.
        item: ItemId,
        /// The full oid of the head its deep review read.
        head: String,
        /// When the run was asked.
        at: Timestamp,
        /// What came of it.
        outcome: Result<Vec<qa_run::RanTest>, String>,
    },
    /// What the QA readiness check of Item `item`'s `qa` Question `question`, asked at `at`, read
    /// ([`Work::CheckQaReady`], issue #84). A read of an earlier check changes nothing.
    QaReadyChecked {
        /// The Item.
        item: ItemId,
        /// Its `qa` Question.
        question: QuestionId,
        /// When the check was asked.
        at: Timestamp,
        /// What it read.
        read: qa_ready::QaReadyRead,
    },
    /// The plan reviewer's verdict on Item `item`'s work plan of round `round` whose text
    /// hashed `hash` ([`Work::ReviewPlan`], spec §4), or why it could not check it (two tries
    /// failed). A verdict of another round or another text changes nothing.
    PlanReviewed {
        /// The Item.
        item: ItemId,
        /// The plan's round the reviewer read (`plan.reviewing`).
        round: u8,
        /// The hash of the plan's text the reviewer read: a message to a done planner rewrites
        /// the plan under the same round.
        hash: TextHash,
        /// The verdict, or why the reviewer failed.
        outcome: Result<crate::domain::plan_review::PlanVerdict, String>,
    },
    /// What a [`Work::CleanUp`] came to on the clone's host: removed, or not pushed (nothing
    /// removed), or `Err` with why it did not run (nothing removed).
    CleanedUp {
        /// The Item.
        item: ItemId,
        /// The Worker whose worktree it was.
        name: WorkerName,
        /// What came of it.
        outcome: Result<CleanUp, String>,
        /// The lines of the session rows that stayed (`clean_up::rm_refused`), written first.
        refused: Vec<String>,
    },
    /// What a [`Work::PurgeLog`] came to on the clone's host: done, with the count of sessions
    /// whose log it held and deleted (0: none was there), or `Err` with why not.
    LogPurged {
        /// The Item.
        item: ItemId,
        /// The Worker or Agent whose session logs they were.
        name: WorkerName,
        /// What came of it.
        outcome: Result<u32, String>,
    },
    /// The trust entry of a repository's clone was written on its host, or why not.
    Trusted {
        /// The repository.
        repo: RepoName,
        /// The host and the clone the write tried; none when no host holds a clone now.
        place: Option<(HostName, PathBuf)>,
        /// `Err` with the reason when the entry is not in the file.
        written: Result<(), String>,
    },
    /// The comments of a Research Item's issue were read ([`Work::ReadReport`]): whether the
    /// engine's report comment is among them, or why the read failed.
    ReportRead {
        /// The Item.
        item: ItemId,
        /// Whether the report comment is on the issue, or why the read failed.
        posted: Result<bool, String>,
    },
    /// A Research Item's report comment ([`Work::Comment`]) was posted, held by the write
    /// guard, or refused.
    Commented {
        /// The Item.
        item: ItemId,
        /// Its issue's number.
        number: u32,
        /// What GitHub did, or why it did not.
        outcome: Result<WriteOutcome, String>,
    },
    /// One issue of a Research Item's Make issues ([`Work::CreateIssues`]) was made, held by
    /// the write guard, or refused (Ruling R24: one per issue, as it lands).
    IssueMade {
        /// The Item.
        item: ItemId,
        /// The index of its next step.
        index: usize,
        /// What GitHub did, or why it did not.
        outcome: Result<Opened, String>,
        /// Whether it is the loop's last.
        last: bool,
    },
    /// The issues the engine's login made since a Make issues answer ([`Work::FindIssues`]),
    /// or why the read failed.
    IssuesFound {
        /// The Item.
        item: ItemId,
        /// The issues found, each with its body.
        found: Result<Vec<FoundIssue>, String>,
    },
    /// What blocks an Item, as the poll read it ([`Work::ReadDepends`]; Task 10's
    /// `BLOCKED:` line): the open issues, or why the read failed.
    Blockers {
        /// The Item.
        item: ItemId,
        /// What found them.
        source: BlockerSource,
        /// The open blocking issues, or why they did not read.
        open: Result<Vec<IssueRef>, String>,
        /// With none open, the repository a new blocking issue opens in (Task 10).
        open_in: Option<RepoName>,
        /// The repository the Worker named that cannot be read: `open_in` is the Item's own
        /// instead (Ruling 2C-P10).
        unreadable: Option<RepoName>,
    },
    /// What the On Hold writes ([`Work::Hold`]) came to.
    Held {
        /// The Item.
        item: ItemId,
        /// Each half that ran, with its outcome.
        writes: HoldWrites,
    },
    /// A rater's or QA author's `claude -p` call ended with the account's windows on its
    /// stream (claim 10, D17 lifted): `workspace.usage`, stamped with the commit's clock (the Run
    /// has none). A call whose stream carried no `rate_limit_event` sends none, unless it has
    /// tokens to count for its Item (`spent`, issue #96).
    Agent {
        /// The call's `--model` word.
        model: String,
        /// The model's id, as the stream's `init` line named it; else the `--model` word.
        model_id: String,
        /// The call's `--effort`; none without one (the stream names none).
        effort: Option<String>,
        /// The five-hour window, when the event named it.
        five_hour: Option<super::workspace::UsageWindow>,
        /// The seven-day window, when the event named it.
        seven_day: Option<super::workspace::UsageWindow>,
        /// The call's tokens for its Item's step (issue #96, `token_use`): a one-shot call of
        /// an Item counts them wherever its stream named a window or not (an Agent with no
        /// window then changes no reading).
        spent: Option<super::token_use::Spent>,
    },
    /// The usage window's probe landed ([`Work::ReadWindows`], spec §8.7): `workspace.usage` its
    /// stream carried (an [`WorkOutcome::Agent`]; a call that ended at its rate limit reads the
    /// limited window as used up), and why it read no week (none when it read one). The actor
    /// keeps the probe's time and reason (`dispatch::WindowFacts`); the next is tried
    /// `routing::WINDOW_FRESH` later.
    WindowsRead {
        /// The `workspace.usage` the stream carried; none without a `rate_limit_event`.
        agent: Option<Box<WorkOutcome>>,
        /// Why the probe read no week; none when it read one.
        failed: Option<String>,
    },
    /// The time a [`Work::WakeAt`] named came: the rule applies afresh to the Items the
    /// window card's No held.
    WindowWake,
    /// Item `item`'s rating call, asked on `from` (`c4`), ran on `to` (`c3`), the week at 60
    /// percent or more (spec §8.7, call 26): its routing line, sent before the rating.
    WindowLowered {
        /// The Item rated.
        item: ItemId,
        /// The cell the settings asked.
        from: routing::Tier,
        /// The cell it ran on.
        to: routing::Tier,
    },
    /// A repository's flow file was read ([`Work::ReadFlowFile`]): what the read found.
    FlowFileRead {
        /// The repository.
        repo: RepoName,
        /// What it found.
        read: file_card::FileRead,
    },
    /// A repository's Setup was read ([`Work::ReadSetup`]): the proposal, its gaps filled
    /// as far as the setup call did (a failed call or a refused value leaves a row empty), or
    /// why there is none (no host holds the clone, its host cannot run the call, its tracked
    /// paths did not list).
    SetupRead {
        /// The repository.
        repo: RepoName,
        /// The proposal, or why the read failed.
        outcome: Result<SetupProposal, String>,
    },
    /// What landed of On Hold writes the engine died in ([`Work::CheckHold`]), or why the
    /// check did not read.
    HoldChecked {
        /// The Item.
        item: ItemId,
        /// What the check read.
        found: Result<HoldFound, String>,
    },
    /// One read of a followed PR's facts ([`Work::ReadPr`], or a moved probe line), or why
    /// it did not read (Plan 3A).
    PrRead {
        /// The Item.
        item: ItemId,
        /// The PR's number.
        number: u32,
        /// What the read found, or why it failed.
        read: Result<PrRead, String>,
    },
    /// What a [`Work::FetchBase`] came to (P1 Task 11).
    BaseFetched {
        /// The Item.
        item: ItemId,
        /// The base branch.
        base: String,
        /// The PR's head (12 characters) the round is for.
        head: String,
        /// Fetched, or why not.
        outcome: Result<(), String>,
    },
    /// What a [`Work::Reply`] came to (P1 Task 11).
    Replied {
        /// The Item.
        item: ItemId,
        /// The thread.
        thread: ThreadId,
        /// What GitHub did, or why it did not.
        outcome: Result<WriteOutcome, String>,
    },
    /// What a [`Work::Resolve`] came to (Task 10).
    Resolved {
        /// The Item.
        item: ItemId,
        /// The PR's number.
        number: u32,
        /// Each thread and what GitHub did, or why it did not.
        threads: Vec<(ThreadId, Result<WriteOutcome, String>)>,
        /// The AI reviewer asked again and what came of it; none when not asked.
        ask_again: Option<(AiReviewer, Result<WriteOutcome, String>)>,
    },
    /// What a [`Work::RequestReviews`] came to (Task 10).
    ReviewsRequested {
        /// The Item.
        item: ItemId,
        /// The PR's number.
        number: u32,
        /// The logins asked.
        logins: Vec<String>,
        /// The head they were asked on (12 characters).
        head: String,
        /// What GitHub did, or why it did not.
        outcome: Result<WriteOutcome, String>,
    },
    /// What a [`Work::DesignCheck`] came to (Task 11).
    DesignChecked {
        /// The Item.
        item: ItemId,
        /// The PR's number.
        number: u32,
        /// The head it checked (the full oid).
        head: String,
        /// The file name of a local copy the check fetched by URL (3A-U6), kept as
        /// `pr.designCopy`; none when it fetched none.
        fetched: Option<String>,
        /// The local copy the check read (issue #138); none when it read none.
        compared: Option<Compared>,
        /// The verdict, a skip for want of a local copy, or why it failed.
        outcome: CheckOutcome,
    },
    /// What a [`Work::Merge`] came to (Task 12): GitHub's outcome, or none when the job's own
    /// read found the PR no longer ready on that head (no call was made).
    MergeTried {
        /// The Item.
        item: ItemId,
        /// The PR's number.
        number: u32,
        /// The head it was to merge (the full oid).
        head: String,
        /// What came of it; none when not tried.
        outcome: Option<MergeOutcome>,
    },
    /// What a [`Work::Claim`] came to (spec §9.1): the login the claim assigned, what the
    /// assign did, and the card's move to the in-progress Status (the Status word and what came
    /// of it); none when the Setup has no board.
    Claimed {
        /// The Item.
        item: ItemId,
        /// The user's login.
        login: String,
        /// What the assign did.
        assigned: Assigned,
        /// The card's move, when the Setup has a board.
        moved: Option<(String, HoldOutcome)>,
    },
    /// What a [`Work::MoveDone`] came to (Task 13): the Status it was moved to and GitHub's
    /// outcome (moved, held by the guard, or not moved and why).
    Moved {
        /// The Item.
        item: ItemId,
        /// The done Status word.
        status: String,
        /// What came of it.
        outcome: HoldOutcome,
    },
    /// What a [`Work::CatchUpCard`] came to (issue #44): the Status it was moved to and
    /// GitHub's outcome.
    CardCaughtUp {
        /// The Item.
        item: ItemId,
        /// The Status word.
        status: String,
        /// The move it missed.
        missed: Missed,
        /// What came of it.
        outcome: HoldOutcome,
    },
    /// What a [`Work::CloseIssue`] came to (Task 13).
    IssueClosed {
        /// The Item.
        item: ItemId,
        /// The issue's number.
        number: u32,
        /// What GitHub did, or why it did not.
        outcome: Result<WriteOutcome, String>,
    },
    /// What a [`Work::ReadUmbrella`] read (Task 14): the umbrella's children, or why not.
    UmbrellaRead {
        /// The umbrella Item.
        item: ItemId,
        /// Its children, each with its state and the merged PR that closed it.
        children: Result<Vec<UmbrellaChild>, String>,
    },
    /// What a [`Work::ReadYourPart`] found (issue #37): the user's part of the Item's issue
    /// (`split::your_part`), none when no line names the user, or why the read failed.
    YourPartRead {
        /// The blocked Item.
        item: ItemId,
        /// The user's part.
        part: Result<Option<split::YourPart>, String>,
    },
    /// What a [`Work::Split`] came to (issue #37): each write of the order, in order.
    Split {
        /// The order.
        order: split::SplitOrder,
        /// Each write's result.
        writes: split::SplitWrites,
    },
    /// What a [`Work::HoldCard`] came to (P3 Task 5): the Item's history line, as the On Hold
    /// step's.
    HoldMoved {
        /// The Item.
        item: ItemId,
        /// The move.
        hold: HoldMove,
    },
}

/// What a Worker's start came to, or a poll read of it ([`WorkOutcome::Worker`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerEvent {
    /// Its row is in the agents list: the one rule adopted a live row (`adopted`, no start
    /// paid), or the `--bg` started it and its row showed.
    Started {
        /// The job id.
        id: String,
        /// The session's id.
        session_id: String,
        /// The host it runs on.
        host: HostName,
        /// Its dev-server port.
        port: Option<u16>,
        /// Its name.
        name: WorkerName,
        /// Whether the one rule adopted a row this start did not make.
        adopted: bool,
        /// The conflict way the start's prompt was filled with (Ruling 3B-P2); none for an
        /// adopted row, whose prompt this start did not fill.
        conflict: Option<ConflictWay>,
    },
    /// The `--bg` said "Workspace not trusted": the clone's trust `confirm` is asked again.
    Untrusted {
        /// The repository.
        repo: RepoName,
        /// The clone's host.
        host: HostName,
        /// The clone.
        clone: PathBuf,
    },
    /// The start failed (the fill, the `--bg`, or the row wait), with why: no user text.
    StartFailed {
        /// Why.
        reason: String,
    },
    /// The start waited for room or a build place, and the state no longer wanted it when the
    /// wait ended (a Skip, a Stop, a close's take-back or the Item's end meanwhile,
    /// `dispatch::starts_wanted`): nothing ran, no worktree and no session were made (final
    /// review I8). The rules change nothing: what took the start back already said so.
    TakenBack,
    /// The Worker's stop is confirmed (its row shows no live process, or it is gone): `then`
    /// is handed out ([`Work::Stop`]).
    Stopped {
        /// The work that waited on the stop.
        then: Option<Box<Work>>,
    },
    /// The Worker's stop was not confirmed: its row still showed a live process after the
    /// wait, or the stop could not run. The work that waited on it is not handed out.
    StopFailed {
        /// The job id the stop was for.
        id: String,
        /// Why.
        reason: String,
        /// The work that waited on the stop.
        then: Option<Box<Work>>,
    },
    /// The Worker's session was resumed ([`Work::Resume`]): the row it goes on under (a
    /// gone row's resume is a copy with a new id and sessionId).
    Resumed {
        /// The job id.
        id: String,
        /// The session's id.
        session_id: String,
    },
    /// The Worker's row and tail as an `approval` found them ([`Work::Relay`]): the rules
    /// relay the decision, or note why not (`relay::on_approval`).
    Relay {
        /// The `approval` doc.
        inbox: InboxId,
        /// The `permission` Question it decides.
        question: QuestionId,
        /// The user's decision.
        decision: Decision,
        /// The row the Worker's stored id, else sessionId, names; none: gone.
        row: Option<AgentRow>,
        /// Its transcript's tail; none when it did not read.
        tail: Option<TranscriptTail>,
        /// The `needs` of the row's job state (`<config>/jobs/<id>/state.json`, F8), read when
        /// the row waits and the tail holds no pending call; none otherwise, or when absent.
        needs: Option<String>,
    },
    /// The row read of an `approval` ([`Work::Relay`]) gave up (its host lost, a list or tail
    /// that did not read): the approval stays untaken, and the next poll reads it again.
    RelayUnread {
        /// The `approval` doc.
        inbox: InboxId,
        /// The `permission` Question it decides.
        question: QuestionId,
    },
    /// What the agents poll read of a followed Worker (Task 12): its row (none: gone), and
    /// its transcript's tail when its turn ended or it waits on the user (none when it was
    /// not read).
    Row {
        /// The row the Worker's stored id, else sessionId, names.
        row: Option<AgentRow>,
        /// The tail of its transcript.
        tail: Option<TranscriptTail>,
        /// The `needs` of the row's job state (F8: where a held call is when the transcript
        /// holds none), read when the row waits and the tail holds no pending call.
        needs: Option<String>,
    },
}

/// The start of the `next` of an Item whose Worker could not start, before the reason.
pub(crate) const COULD_NOT_START: &str = "worker could not start: ";

/// The history line of an Item whose `--bg` said "Workspace not trusted".
const NOT_TRUSTED_LINE: &str = "worker could not start: Workspace not trusted";

/// Whether Item `item`'s last start ended refused as not trusted ([`WorkerEvent::Untrusted`]:
/// `claude` ran no session), with no start failed, taken back or landed since (its line, or
/// `start_taken_back_at`): the one case where an end cleans up the Item's own worktree while it
/// has no own Worker (Ruling R7, `clean_up::others_of`). A failed or taken-back start's `--bg`
/// may have run; the sweep, which reads the real rows, takes those.
pub(crate) fn refused_untrusted(item: &Item) -> bool {
    item.start_taken_back_at.is_none()
        && newest_start_outcome(item).is_some_and(|line| line == NOT_TRUSTED_LINE)
}

/// Whether the last start or resume of Item `item`'s Worker may have run a session Jarvis never
/// saw (Rulings R7 and R9): the typed fact `Worker::start_unconfirmed`, set when it failed or
/// was taken back and cleared when a session of it lands. Its `--bg` may have run, so no end
/// cleans up its worktree: the sweep, which reads the real rows, does.
pub(crate) fn start_may_have_run(item: &Item) -> bool {
    item.worker
        .as_ref()
        .is_some_and(|worker| worker.start_unconfirmed)
}

/// The newest line of `item` that says how a start of its Worker ended: it could not start
/// (refused as not trusted too), a stop or a down dev server took it back, or it landed
/// (`worker <name> started`, `worker <name> adopted`).
fn newest_start_outcome(item: &Item) -> Option<&String> {
    item.history.values().rev().find(|line| {
        line.starts_with(COULD_NOT_START)
            || line.starts_with(STOP_TOOK_BACK)
            || line.starts_with(DEV_SERVER_DOWN)
            || line.strip_prefix("worker ").is_some_and(|rest| {
                rest.ends_with(" started")
                    || rest.contains(" started on :")
                    || rest.ends_with(" adopted")
            })
    })
}

/// A result of a batch's I/O, sent to the actor: the batch it belongs to and what it came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkResult {
    /// The batch that started the I/O.
    pub batch: BatchId,
    /// What it came to.
    pub outcome: WorkOutcome,
}

/// One commit's changes: a new HUD state, and the inbox docs Jarvis took or noted. An inbox
/// doc it does not name stays as the live store has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patch {
    /// The new HUD state; `None` leaves it as it is.
    pub state: Option<HudState>,
    /// Each doc Jarvis wrote, whole, by its id.
    pub inbox: BTreeMap<InboxId, InboxDoc>,
    /// The Questions the new state asks that the live one did not: each raises `notify`.
    pub asked: Vec<QuestionId>,
    /// What the Run's I/O does next (read by the actor, as `asked`; the store ignores it).
    pub work: Vec<Work>,
    /// The routing log's lines this commit decided (spec §8.10), each at its rule's `now`,
    /// beside its work: the store appends them to `routing.jsonl` once the commit landed, and
    /// never stores them.
    pub events: Vec<RoutingLine>,
    /// Each doc the commit deletes from the inbox once its own docs went in: a closed batch's
    /// Remove (issue #14, `batch_remove`). The store applies it; nothing else writes it.
    pub dropped: BTreeSet<InboxId>,
    /// The ended work that moves to the archive (bounded resources, Task 5, `archive::due`),
    /// named by the Board commit. The state still holds it: the store writes its archive line
    /// first, then takes it out of the state in the same commit (`archive::take_out`), and when
    /// the line cannot be written it leaves the work in the state for the next Board commit.
    pub archive: archive::Due,
}

impl Patch {
    /// Folds `other`, a rule's patch decided on this one's state, into this one: its docs (and
    /// the docs it drops), its Questions to notify, its work and its routing lines. Its state,
    /// if any, is returned for the caller to go on from.
    fn fold(&mut self, other: Self) -> Option<HudState> {
        self.inbox.extend(other.inbox);
        self.dropped.extend(other.dropped);
        self.asked.extend(other.asked);
        self.work.extend(other.work);
        self.events.extend(other.events);
        self.archive.extend(other.archive);
        other.state
    }
}

/// What a new batch's task begins with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Begin {
    /// The batch's id.
    pub batch: BatchId,
    /// What it covers.
    pub scope: Source,
    /// Each live Item's `ratedHash`: the Items whose text the read reads again.
    pub rated: BTreeMap<ItemId, TextHash>,
    /// Whether it resumes the live Run (Task 11).
    pub resumed: bool,
    /// The issues of the resumed Run's Items still in play (not ended): one the board read
    /// no longer names left the scope while the engine was down, and its issue is read again
    /// to end it (Ruling B-T11e). A request-born Item is not watched: no board names it, and
    /// the Run carries it as it is (Task 12). Empty for a new Run, and for a Run resumed before its
    /// Board commit, whose board drops what it does not name.
    pub watched: Vec<IssueKey>,
    /// The review items of the resumed batch that have not ended, each with its PR's number: one
    /// the resumed read does not list counts as missed once, so a request taken back while the
    /// engine was down is withdrawn at one more complete read. Empty for a new batch.
    pub reviews: Vec<(ItemId, u32)>,
}

/// Why the store's batch is not resumed after a restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NotResumed {
    /// No batch, or one that ended: nothing to resume.
    #[error("no batch is live")]
    NotLive,
    /// An open batch with no Board commit, which every open batch the engine made has: a
    /// seeded store's picture (`--seed`), which no task serves. (Until user-flow P3 Task 9 its
    /// mark was a batch with no `toggles`, R20.)
    #[error("the open batch has no Board commit, which an open batch the engine made always has")]
    NotBoarded,
}

/// Whether the live Run's Board commit has landed. Before it, a booting Run's state still
/// holds the Items and Questions of the Run before it (a start copies them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoardCommit {
    /// The Run's task has not had its Board commit yet (or there is no task).
    Awaited,
    /// The Board commit is in the state.
    Landed,
}

impl BoardCommit {
    /// Whether what `state`'s Run does now waits for this commit, which its task owes: a
    /// booting Run's state is the Run before's, and a resumed Run's task reads no command
    /// until its board landed, where `orphans` hands out every start or stop in flight
    /// again (3B-U4: that wait has no end while the board fails). Never a done or closed batch,
    /// nor one the engine cannot resume (`resume`: open with no Board commit), which has no
    /// task to owe it.
    pub(super) fn holds(self, state: &HudState) -> bool {
        self == Self::Awaited
            && state
                .workspace
                .live()
                .is_some_and(|batch| match batch.state {
                    BatchState::Done | BatchState::Closed => false,
                    BatchState::Booting => true,
                    BatchState::Open => batch.boarded,
                })
    }

    /// What a doc that only follows the Run's Workers and PRs sees (3B-U6): a Run that was
    /// boarded and resumed goes on with them while its Board commit is awaited (`run.boardAwaited`,
    /// its task reads its commands at once), so it holds nothing. A doc whose rule needs the
    /// board's rows, or that starts a Worker, stays under [`Self::holds`].
    pub(super) fn of_workers(self, state: &HudState) -> Self {
        if state.workspace.board_awaited() {
            Self::Landed
        } else {
            self
        }
    }
}

/// What taking a doc does to the live batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Taking {
    /// The doc is taken, and the batches are as they were: a bad source, or a `newBatch` doc
    /// while another batch is live.
    Taken(Patch),
    /// A new batch begins, booting.
    Begins {
        /// The commit: the booting batch and the taken doc.
        patch: Patch,
        /// What the new batch's task begins with.
        begin: Begin,
    },
    /// The live batch closes (its start card's No); results of it that come later are stale.
    Stops(Patch),
}

/// What taking the inbox doc `id` does, at `ctx.wake.now`; `None` for a doc Jarvis has taken
/// already or one these rules do not take (a `request`, which `request::take_request` takes,
/// a done one too while it waits for its Question's answer).
///
/// A `newBatch` doc with a bad source is taken with `note: "bad scope: <errors>"` and makes no
/// batch. Any other `newBatch` doc begins batch `b<k>` (`workspace.batchIds`), booting, beside
/// the open ones (user-flow P3 Task 3), with the doc's source, name (else the source's label)
/// and rule for new Items; the doc names the batch. A `settings` doc
/// is taken with no note. An `addWork` doc reads its links (`request::take_add_work`); a
/// `batchSettings` doc changes or closes its batch (`views::take_batch_settings`); an
/// `issueDraft` doc carries its draft on (`issue_draft::take`).
///
/// A doc taken on a live batch dispatches again ([`dispatched`]): an answer can free a slot or
/// a condition.
#[must_use]
pub(crate) fn take_in_view(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let now = ctx.wake.now;
    match take_doc(state, inbox, id, doc, ctx, board)? {
        // The Board commit dispatches, on the state it lands on.
        Taking::Taken(patch) if board.holds(state) => {
            Some(Taking::Taken(routed(state, inbox, patch, ctx)))
        }
        Taking::Taken(patch) => {
            let patch = if setup_card::a_task_reads(state) {
                setup_card::connected(state, inbox, patch, (now, false), ctx.workspace)
            } else {
                patch
            };
            let patch = dispatched(state, inbox, patch, ctx);
            Some(Taking::Taken(routed(state, inbox, patch, ctx)))
        }
        other => Some(other),
    }
}

/// Whether an untaken message to `item` starts a Worker on its branch once taken again: it waited
/// for the gate or a dev server ([`waits_to_start`]), or its Worker's session ran on the ceiling
/// card's grant and has ended, with no work pending ([`granted_and_ended`], review I2 of Task
/// 6d: never resumed for it).
fn message_starts_a_worker(item: &Item) -> bool {
    item.next.as_deref().is_some_and(waits_to_start)
        || item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.pending.is_none() && granted_and_ended(worker))
}

/// `patch` with the routes its starts commit, the Tiers its settings show and the try clocks
/// the sessions read idle in `ctx` stop ([`worker::routes_committed`], issue #136), judged on
/// the state and the inbox as `patch` leaves them against `state`, the state before it. Every commit of [`take`] and [`apply`] ends with it,
/// after the dispatch.
fn routed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mut patch: Patch,
    ctx: &WorkContext<'_>,
) -> Patch {
    let now = ctx.wake.now;
    let docs = with_patch_docs(inbox, &patch);
    let mut next = patch.state.as_ref().unwrap_or(state).clone();
    // The tries this commit ended first: a start it made writes the next try's kind.
    let (ended, tried) = worker::tries_ended(state, &mut next, &docs, now);
    let routed = worker::routes_committed(state, &mut next, &docs, ctx.idle_sessions, now);
    // The record of what landed (`log_purge::noted`); what is about to be made is recorded as
    // the work leaves `held_out` (`log_purge::made_by`).
    let logs = next.session_logs.clone();
    log_purge::noted(state, &mut next, now);
    let recorded = next.session_logs != logs;
    if routed || tried || recorded {
        patch.state = Some(next);
    }
    patch.events.extend(ended);
    patch
}

/// `inbox` with `patch`'s docs over it, and without the docs it drops.
fn with_patch_docs<'a>(
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    patch: &Patch,
) -> Cow<'a, BTreeMap<InboxId, InboxDoc>> {
    if patch.inbox.is_empty() && patch.dropped.is_empty() {
        return Cow::Borrowed(inbox);
    }
    let mut docs = inbox.clone();
    docs.extend(patch.inbox.clone());
    docs.retain(|id, _| !patch.dropped.contains(id));
    Cow::Owned(docs)
}

/// What taking the doc does before the dispatch (see [`take`]).
#[expect(
    clippy::too_many_lines,
    reason = "one arm per doc kind; `Start` writes the new Run whole"
)]
fn take_doc(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    board: BoardCommit,
) -> Option<Taking> {
    let wake = &ctx.wake;
    let now = wake.now;
    if let InboxDoc::Request { .. } = doc {
        return take_request(state, inbox, id, doc, ctx, board);
    }
    if doc.done_at().is_some() {
        return None;
    }
    // A doc that sets what an earlier one set is taken after it (W3), whatever the clock says.
    let taken_at = take_time(inbox, doc, now);
    let taken = |note: Option<String>| taken(id, doc, &taken_at, note);
    match doc {
        InboxDoc::NewBatch {
            source,
            name,
            new_items,
            ..
        } => {
            let errors = scope_errors(source);
            if !errors.is_empty() {
                let note = format!("bad scope: {}", errors.join("; "));
                return Some(Taking::Taken(only_inbox(taken(Some(note)))));
            }
            let (batch, k) = state.workspace.next_batch_id();
            let booting = Batch {
                id: batch.clone(),
                name: name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map_or_else(|| source.label(), str::to_owned),
                mark: source.mark(None),
                source: source.clone(),
                iteration: None,
                state: BatchState::Booting,
                new_items: *new_items,
                repos: BTreeSet::new(),
                began_at: u64::try_from(now.epoch_millis()).unwrap_or_default(),
                done_at: None,
                boarded: false,
                board_awaited: false,
                board_error: None,
                elsewhere: BTreeMap::new(),
                // The week's rise counts from the reading before it began (Task 6 fix M2).
                usage_marks: state
                    .workspace
                    .usage
                    .as_ref()
                    .map(|usage| super::batch_report::UsageMarks::default().read(usage)),
                pace: super::rating_pace::RatePace::default(),
                status_options: Vec::new(),
            };
            let mut next = state.clone();
            next.workspace.batch_ids = k;
            // A new batch reads each clone's trust again, as a new Run did; but not under an
            // open batch, whose trust writes may be in flight (Ruling R28: open loose work does
            // not keep it, as an ended loose Item would for ever).
            if next
                .workspace
                .batches
                .values()
                .all(|batch| !batch.is_live())
            {
                next.workspace.trusted.clear();
                next.workspace.trusting.clear();
            }
            next.workspace.batches.insert(batch.clone(), booting);
            let mut named = doc.clone();
            if let InboxDoc::NewBatch { batch: made, .. } = &mut named {
                *made = Some(batch.clone());
            }
            let rated = rated_hashes(state);
            Some(Taking::Begins {
                patch: Patch {
                    state: Some(next),
                    inbox: self::taken(id, &named, &taken_at, None),
                    ..Patch::default()
                },
                begin: Begin {
                    batch,
                    scope: source.clone(),
                    rated,
                    resumed: false,
                    watched: Vec::new(),
                    reviews: Vec::new(),
                },
            })
        }
        InboxDoc::AddWork { .. } => Some(Taking::Taken(take_add_work(state, id, doc, &taken_at))),
        InboxDoc::BatchSettings {
            batch,
            new_items,
            close,
            start_again,
            drop_questions,
            remove,
            approve_lane: true,
            ..
        } => {
            let alone =
                !(*close || *start_again || *drop_questions || *remove || new_items.is_some());
            Some(lane_approval::take_approve_lane(
                (state, inbox),
                (id, doc),
                (batch, alone),
                &taken_at,
                ctx,
            ))
        }
        InboxDoc::BatchSettings { .. } => {
            views::take_batch_settings(state, inbox, id, doc, &taken_at, ctx)
        }
        InboxDoc::IssueDraft { .. } => Some(Taking::Taken(issue_draft::take(
            state,
            inbox,
            (id, doc),
            &taken_at,
            ctx,
        ))),
        InboxDoc::Command { .. } => take_command(state, inbox, id, doc, board, ctx),
        InboxDoc::Answer { .. } => take_answer(state, inbox, id, doc, ctx, board),
        InboxDoc::Dismiss { .. } => take_dismiss(state, inbox, id, doc, now),
        InboxDoc::Approval { .. } => take_approval(state, inbox, id, doc, ctx, board),
        // A `myDefaults` doc is taken at once with no note: `flow::flow_of`, `setup_of` and
        // `bounds_of` read it from then on.
        InboxDoc::Settings { .. } | InboxDoc::MyDefaults { .. } => {
            Some(Taking::Taken(only_inbox(taken(None))))
        }
        // A `flows` doc too, and a repository's PRs are read under its new flows (user-flow
        // P4), as under a `repoSettings` doc.
        InboxDoc::RepoSettings { .. } | InboxDoc::Flows { .. } => Some(Taking::Taken(Patch {
            work: settings_taken(state, doc, board),
            ..only_inbox(taken(None))
        })),
        // Taken at once with no note, Run or not: `repo_setup::setup_of` reads it from then on.
        // It connects a repository with no entry, and confirms a `proposed` one (`setup_card`).
        InboxDoc::RepoSetup { .. } => {
            // With no work open no Board commit is to come: read now (the first launch, P5-C10).
            let reads = crate::domain::batch_view::nothing_open(state)
                || (setup_card::a_task_reads(state) && !board.holds(state));
            let connects = doc.repo_setup().and_then(|(repo, rows)| {
                setup_card::doc_taken(
                    state,
                    &repo,
                    rows,
                    (now, reads, doc.via().is_some()),
                    (ctx.machines, ctx.clones),
                )
            });
            Some(Taking::Taken(match connects {
                Some((next, work)) => Patch {
                    state: Some(next),
                    work,
                    ..only_inbox(taken(None))
                },
                None => only_inbox(taken(None)),
            }))
        }
        InboxDoc::Message { .. } => take_message(state, inbox, id, doc, ctx, board),
        InboxDoc::PlanAnswer { .. } => take_plan_answer(state, inbox, id, doc, ctx, board),
        InboxDoc::ReviewAnswer { .. } => Some(review_card::take_answer(state, inbox, id, doc, ctx)),
        InboxDoc::Request { .. } => None,
    }
}

/// What the workspace knows for a doc no single batch owns (Ruling R17, `views`): when the
/// oldest open batch or loose group began, and whether any of them has its Board commit (the
/// hosts' clones known).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WorkspaceFacts {
    /// When the oldest open batch or loose group began, epoch milliseconds.
    pub(crate) began: Option<u64>,
    /// [`BoardCommit::Landed`] when any open batch or the loose group has its Board commit.
    pub(crate) board: BoardCommit,
}

/// What taking a doc no single batch owns does, decided on the workspace whole (Ruling R17,
/// `views` dispatches every batch and the loose group after it): the answer to a setup card
/// (`setup_card::take_setup_answer`), to a trust or reviewer card (`repo_asks::repo_answer`:
/// superseded only when asked before the oldest open work began, waiting only while no open
/// work has its Board commit), a `repoSetup` doc (read now when any open work has its Board
/// commit) and a `repoSettings` doc (taken; each batch's PR reads are `views`'). `None` for a
/// doc taken already, or one of another kind.
#[must_use]
pub(crate) fn take_on_workspace(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
    ctx: &WorkContext<'_>,
    facts: WorkspaceFacts,
) -> Option<Taking> {
    if doc.done_at().is_some() {
        return None;
    }
    let now = ctx.wake.now;
    let taken_at = take_time(inbox, doc, now);
    match doc {
        InboxDoc::Answer {
            question, clarify, ..
        } => {
            let asked = state.questions.get(question)?;
            if setup_card::is_setup_card(asked) {
                return Some(setup_card::take_setup_answer(
                    state,
                    (id, doc),
                    question,
                    asked,
                    now,
                ));
            }
            if file_card::is_file_card(asked) {
                return Some(file_card::take_file_answer(
                    state,
                    inbox,
                    (id, doc),
                    question,
                    asked,
                    now,
                ));
            }
            let began = facts
                .began
                .and_then(|began| i64::try_from(began).ok())
                .map(Timestamp::from_epoch_millis);
            let who = Asker {
                open: true,
                superseded: began.is_some_and(|began| *asked.asked_at() < began),
                board: facts.board,
            };
            repo_answer(state, inbox, (id, doc), question, asked, *clarify, ctx, who)
        }
        InboxDoc::RepoSettings { .. } | InboxDoc::Flows { .. } | InboxDoc::MyDefaults { .. } => {
            Some(Taking::Taken(only_inbox(taken(id, doc, &taken_at, None))))
        }
        InboxDoc::RepoSetup { .. } => {
            let reads = facts.board == BoardCommit::Landed;
            let connects = doc.repo_setup().and_then(|(repo, rows)| {
                setup_card::doc_taken(
                    state,
                    &repo,
                    rows,
                    (now, reads, doc.via().is_some()),
                    (ctx.machines, ctx.clones),
                )
            });
            let inbox = only_inbox(taken(id, doc, &taken_at, None));
            Some(Taking::Taken(match connects {
                Some((next, work)) => Patch {
                    state: Some(next),
                    work,
                    ..inbox
                },
                None => inbox,
            }))
        }
        _ => None,
    }
}

/// `patch` with what it frees on the live Run (see `dispatch::dispatch_again`), judged on the
/// state and the inbox as `patch` leaves them: every `todo` Item of a repository whose trust
/// `confirm` this Run answered No is `blocked` (and not rated), and past the gate's Yes the
/// Items that can start get their Worker and a [`Work::Dispatch`], the others their `next`,
/// the Run its state. Idempotent: on a state it already dispatched it adds nothing. Under the
/// write guard (`ctx.write_guard`, U18) the dispatch runs too, but each start it would make
/// is held as one "would start <name>" line ([`Held::Guarded`]): no Worker is written, no
/// slot held, no work sent.
#[expect(
    clippy::too_many_lines,
    reason = "the dispatch's steps in their order: the held branch starts, the waiting messages, the dispatch, the window"
)]
fn dispatched(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mut patch: Patch,
    ctx: &WorkContext<'_>,
) -> Patch {
    let base = patch.state.as_ref().unwrap_or(state);
    let overlaid;
    let docs = if patch.inbox.is_empty() {
        inbox
    } else {
        let mut docs = inbox.clone();
        docs.extend(patch.inbox.clone());
        overlaid = docs;
        &overlaid
    };
    // Spec §5.4: while the batch's rate card waits for Rate, no rating runs.
    if start_card::rating_held(base, docs) {
        patch.work.retain(|work| !matches!(work, Work::Rate { .. }));
    } else if !base.workspace.board_awaited() {
        // Issue #13: a batch rates in waves, and a wave rings once (`rating_pace`).
        let parked_now = parked(base, docs);
        if let Some(paced) =
            super::rating_pace::pace(base, docs, &parked_now, &mut patch.work, &mut patch.asked)
        {
            patch.state = Some(paced);
        }
    }
    let base = patch.state.as_ref().unwrap_or(state);
    // While a resumed Run awaits its Board commit (3B-U6) its results and docs still commit, but
    // nothing new starts: that commit dispatches, on the state it lands on.
    if base
        .workspace
        .live()
        .is_none_or(|batch| batch.board_awaited)
    {
        return patch;
    }
    let mut next = base.clone();
    let blocked = block_untrusted(&mut next, docs);
    patch
        .work
        .retain(|work| !matches!(work, Work::Rate { item, .. } if blocked.contains(item)));
    let parked = parked(&next, docs);
    // P5-R38: an Item whose repository no machine holds waits for its clone before its rating,
    // and its Tie clones it, behind the rate card as its rating would be (not past the first Yes
    // only: a rating comes before the Yes).
    if !start_card::rating_held(&next, docs) {
        patch.work.extend(crate::domain::dispatch::clone_waits(
            &mut next,
            docs,
            &parked,
            &ctx.places(),
        ));
    }
    // A review item connects nothing before Start, and its Setup read needs the clone first.
    for work in crate::domain::review_connect::steps(&mut next, docs, &ctx.places(), ctx.wake.now) {
        if !patch.work.contains(&work) {
            patch.work.push(work);
        }
    }
    // After the connect: a quick read needs the repository connected and its clone.
    for work in quick_read::reads(&mut next, docs, &ctx.places(), ctx.wake.now) {
        if !patch.work.contains(&work) {
            patch.work.push(work);
        }
    }
    // After the reads: a read stored in this commit makes its item due for a Review card.
    review_card::close_moved(&mut next, docs);
    for work in review_card::card_reads(state, &next, docs) {
        if !patch.work.contains(&work) {
            patch.work.push(work);
        }
    }
    // After the reads: a lane row whose read landed in this commit may be approved by itself.
    for work in lane_approval::after_commit(&mut next, docs, ctx) {
        if !patch.work.contains(&work) {
            patch.work.push(work);
        }
    }
    let facts = DispatchFacts {
        parked: &parked,
        ports: ctx.ports,
        guarded: ctx.write_guard.then_some(ctx.wake.now),
        window: window_check(ctx, docs),
        now: ctx.wake.now,
        places: ctx.places(),
    };
    if passed(&next, docs) {
        // A message that waited for the gate (Ruling 2B-U11) or a dev server to start a Worker
        // on its Item's branch starts now, before the dispatch counts the slots; so does one
        // queued for a session that ran on the ceiling card's grant and has ended (review I2 of
        // Task 6d: never resumed for it).
        let waiting: Vec<(InboxId, InboxDoc)> = docs
            .iter()
            .filter(|(_, doc)| matches!(doc, InboxDoc::Message { .. }) && doc.done_at().is_none())
            .filter(|(_, doc)| {
                doc.item()
                    .and_then(|item| next.items.get(item))
                    .is_some_and(message_starts_a_worker)
            })
            .map(|(id, doc)| (id.clone(), doc.clone()))
            .collect();
        // A message's branch start that a down dev server took back (its Worker `failed`
        // with the start pending, [`dev_served`]) starts again; held, its `next` says why.
        // Only on an Item that still wants a Worker on its branch: a skipped or ended one
        // (a skip, `end_gone`) never gets one, nor one whose issue the board reads done while
        // it waits for its PR read (`follow::board_read_done`): every read of it ends it.
        let kept: Vec<(ItemId, StartKind)> = next
            .items
            .iter()
            .filter(|(_, item)| item.class.follows_a_pr() || item.class == Class::Resume)
            .filter(|(_, item)| !follow::board_read_done(item, next.workspace.began_at()))
            .filter_map(|(id, item)| {
                let worker = item.worker.as_ref().filter(|w| !w.state.is_live())?;
                Some((id.clone(), branch_start_of(worker)?.clone()))
            })
            .collect();
        for (id, kind) in kept {
            match start_on_branch(&next, docs, &id, kind, ctx) {
                Ok((started, work)) => {
                    next = started;
                    patch.work.extend(work);
                }
                Err(Held::DevServer(_)) => {}
                Err(held) => {
                    if let Some(item) = next.items.get_mut(&id) {
                        item.next = Some(held.next());
                    }
                }
            }
        }
        for (id, doc) in waiting {
            if let Some(Taking::Taken(started)) =
                take_message(&next, docs, &id, &doc, ctx, BoardCommit::Landed)
                && started.inbox.contains_key(&id)
                && let Some(state) = patch.fold(started)
            {
                next = state;
            }
        }
    }
    if let Some((started, work)) = dispatch_again(&next, docs, &facts) {
        next = started;
        patch.work.extend(work);
    }
    // Issue #83: each Item that waits for a fixed QA port gets its turn, or waits on.
    patch.work.extend(qa_port_turns(
        &mut next,
        (docs, ctx.workspace),
        (ctx.write_guard, ctx.wake.now),
    ));
    // An open start card's live facts (each row's `startsNow`, its machine, the usage note)
    // follow the commit; its Items, id and `askedAt` stay (Ruling R22).
    let fresh = next.clone();
    start_card::refresh(&mut next, docs, &card_facts(&fresh, docs, ctx, &facts));
    // The loose group's start cards (D5, R33): a held loose Item asks its one-row card once it
    // is ready, here at each commit (a close makes held Items in no Settled of the loose group).
    let fresh = next.clone();
    patch.asked.extend(start_card::loose_cards(
        &mut next,
        docs,
        &parked,
        &card_facts(&fresh, docs, ctx, &facts),
        ctx.wake.now,
    ));
    if let Some(check) = window_check(ctx, docs) {
        window_pass(state, docs, &mut next, &mut patch, (check, &ctx.places()));
    }
    if passed(&next, docs) {
        patch
            .work
            .extend(reads_again(state, inbox, &mut next, docs, ctx));
        // Spec §9.1: a repository's trust entry is written at its first start (final review 1).
        if !ctx.write_guard {
            patch
                .work
                .extend(trust_writes(state, &next, docs, &ctx.places()));
        }
        // Review I2: an Item that waits for its clone asks for it at each dispatch (the actor
        // clones once; a clone that failed waits for Try again).
        // A review item's clone went out with its connect step already (`review_connect`).
        for clone in crate::domain::dispatch::clone_writes(&next) {
            if !patch.work.contains(&clone) {
                patch.work.push(clone);
            }
        }
    }
    // Before the Yes, an answer can make an Item wait for the gate (a route's Generate, D23);
    // a booting Run's Settled writes it with the gate.
    if next
        .workspace
        .last()
        .is_some_and(|batch| batch.state != BatchState::Booting)
        && !passed(&next, docs)
    {
        next = before_the_gate(&next, docs);
    }
    // The base again: a fold above takes the patch whole, so no borrow of it is held across.
    if next != *patch.state.as_ref().unwrap_or(state) {
        patch.state = Some(next);
    }
    patch
}

/// What `result` commits against the live `state` and `inbox`, at `ctx.wake.now`; `None` when it
/// commits nothing: a result of another batch than the live one, or of a closed batch.
///
/// The board commits the Run's first state, with the live Run's scope, toggles, rating cap,
/// ratings used and Question ids, the live ratings it carries over (`carry`:
/// [`CarryMode::NewBatch`], or [`CarryMode::Live`] when the read resumed a boarded Run, which
/// then keeps what the Run wrote and ends the Items that left the scope, as a change does), each On
/// Hold
/// move's history line, and the `confirm` of each held Item whose blockers closed. The Run
/// stays booting; the commit's `work` rates each Item that waits for a rating (`to_rate`).
///
/// A rating that is done writes its entry (`rating_entry`, its Question ids from
/// `next_question_id` of the Item), each branch-check line the engine decided at the next
/// free millisecond after the rated line, and asks each rating Question; a failed one makes
/// the Item `blocked` with `next: "rating failed: <reason>"`. Once the ratings settle, the
/// gate is asked (`gate`) and the batch is open.
///
/// A board read that failed for good shows its reason as `run.boardError` and changes nothing
/// else (3B-U4, [`board_unread`]); the Board commit and a probe that reads clear it. A
/// request's read adds its Item or rejects the request (`request::request_read`). Each commit
/// on a live Run then dispatches again ([`dispatched`]).
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one arm per Run result, each a call into its own rule"
)]
pub(crate) fn apply_in_view(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let wake = &ctx.wake;
    let run = state.workspace.live()?;
    if run.id != result.batch {
        return None;
    }
    let now = wake.now;
    let patch = match &result.outcome {
        WorkOutcome::Board(read) => Some(quick_read::with_change_reads(
            state,
            boarded(state, inbox, read, ctx),
        )),
        WorkOutcome::ChangesRead { item, outcome } => {
            quick_read::changes_read(state, item, outcome, now)
        }
        WorkOutcome::QuickRead {
            item,
            head,
            outcome,
        } => quick_read::landed(state, item, head, outcome, now),
        WorkOutcome::DeepReviewed {
            item,
            head,
            outcome,
        } => super::deep_review::landed((state, inbox), item, head, outcome, now).map(
            |(next, work)| Patch {
                state: Some(next),
                work,
                ..Patch::default()
            },
        ),
        WorkOutcome::TunnelFailed { key, reason } => {
            qa::tunnel_failed_on(state, inbox, key, reason, now).map(|next| Patch {
                state: Some(next),
                ..Patch::default()
            })
        }
        WorkOutcome::Rated { item, outcome } => Some(rated(state, inbox, item, outcome, now)),
        WorkOutcome::Settled => settled(state, inbox, ctx),
        // Not dispatched: a resumed Run's Workers wait for its Board commit (Ruling 3B-P13).
        WorkOutcome::BoardUnread { reason } => return board_unread(state, run, reason),
        WorkOutcome::SetupRead { repo, outcome } => {
            setup_card::setup_read(state, inbox, repo, outcome, now)
        }
        WorkOutcome::FlowFileRead { repo, read } => {
            file_card::file_read(state, inbox, repo, read, now)
        }
        // A probe sends again a change facts read that failed.
        WorkOutcome::Probed { .. } => {
            let patch = quick_read::with_change_reads(state, probed(state).unwrap_or_default());
            (patch != Patch::default()).then_some(patch)
        }
        WorkOutcome::Changed(change) => Some(quick_read::with_change_reads(
            state,
            changed(state, inbox, change, ctx),
        )),
        WorkOutcome::RequestRead {
            request,
            outcome,
            hold,
            key,
        } => request_read(state, inbox, (request, key), outcome, *hold, ctx),
        WorkOutcome::Drafted {
            request,
            repo,
            outcome,
        } => issue_draft::drafted(state, inbox, request, repo, outcome, ctx),
        WorkOutcome::DraftWaits {
            request,
            host,
            place,
        } => issue_draft::machine_waits(inbox, request, host.as_ref(), *place, now),
        WorkOutcome::IssueCreated {
            request,
            draft,
            repo,
            title,
            body,
            outcome,
        } => issue_draft::created(
            state,
            inbox,
            (request, draft),
            (repo, title, body),
            outcome,
            ctx,
        ),
        WorkOutcome::TakeOverIssueCreated {
            item,
            taken_at,
            repo,
            title,
            outcome,
        } => issue_draft::take_over_created(state, (item, taken_at), (repo, title), outcome, now),
        WorkOutcome::RepoRead(facts) => repo_read(state, inbox, facts, ctx),
        WorkOutcome::Reconciled {
            host,
            rows,
            clones,
            again,
        } => reconciled(state, inbox, host, rows, clones, *again, now),
        WorkOutcome::Worker { item, event } => worker_event(
            state,
            inbox,
            item,
            event,
            now,
            (ctx.write_guard, ctx.workspace.unwrap_or(state)),
        ),
        WorkOutcome::DevServer { repo, outcome } => Some(dev_served(state, repo, outcome, now)),
        // Task 17d: a deep review's QA outcomes are its own, never the Item's QA rules'.
        WorkOutcome::QaServed {
            item,
            target: qa_port::QaFor::Deep { head },
            outcome,
            ..
        } => deep_qa_patch(super::deep_review::qa::served(
            state, item, head, outcome, now,
        )),
        WorkOutcome::Qa {
            item,
            target: qa_port::QaFor::Deep { head },
            outcome,
            ..
        } => deep_qa_patch(super::deep_review::qa::authored(
            state, item, head, outcome, now,
        )),
        WorkOutcome::DeepQaRan {
            item,
            head,
            outcome,
            ..
        } => deep_qa_patch(super::deep_review::qa::ran(state, item, head, outcome, now)),
        WorkOutcome::Qa {
            item,
            url,
            sha,
            round,
            target: qa_port::QaFor::Item,
            outcome,
        } => qa_landed(
            state,
            inbox,
            item,
            (url, sha),
            *round,
            outcome,
            (ctx.write_guard, now),
        ),
        WorkOutcome::QaRan {
            item,
            question,
            at,
            outcome,
        } => qa_run::landed(state, inbox, (item, question, at), outcome, now).map(|next| Patch {
            state: Some(next),
            ..Patch::default()
        }),
        WorkOutcome::QaReadyChecked {
            item,
            question,
            at,
            read,
        } => qa_ready::landed(state, inbox, (item, question, at), read, now).map(|next| Patch {
            state: Some(next),
            ..Patch::default()
        }),
        WorkOutcome::QaServed {
            item,
            sha,
            target: qa_port::QaFor::Item,
            outcome,
        } => qa_served(state, inbox, (item, sha), outcome, ctx),
        WorkOutcome::ChecksRan {
            item,
            sha,
            result,
            ignored,
            changed,
        } => checks_ran(
            state,
            inbox,
            item,
            sha,
            (result, ignored.as_ref(), changed.as_deref()),
            ctx,
        ),
        WorkOutcome::Reviewed {
            item,
            sha,
            result,
            waivers,
        } => review_ran(state, inbox, item, (sha, waivers.clone()), result, ctx),
        WorkOutcome::OwnCommandRan {
            item,
            step,
            sha,
            result,
            ignored,
        } => own_steps::command_ran(
            state,
            inbox,
            (item, step, sha),
            (result, ignored.as_ref()),
            ctx,
        ),
        WorkOutcome::FreshAgentAnswered {
            item,
            step,
            sha,
            outcome,
        } => own_steps::fresh_answered(state, inbox, (item, step, sha.as_deref()), outcome, ctx),
        WorkOutcome::OwnReviewed {
            item,
            step,
            sha,
            result,
        } => own_steps::review_ran(state, inbox, (item, step, sha), result, ctx),
        WorkOutcome::Pushed { item, outcome } => pushed(state, inbox, item, outcome, ctx),
        WorkOutcome::BranchRead { item, branch, read } => {
            branch_read(state, inbox, item, branch, read, now)
        }
        WorkOutcome::BranchDeleted {
            item,
            branch,
            outcome,
        } => branch_deleted(state, item, branch, outcome, now, ctx.write_guard),
        WorkOutcome::PrOpened {
            item,
            branch,
            opened,
            reviewers,
            ai,
            moved,
            assigned,
            project,
        } => pr_opened(
            (state, inbox),
            item,
            branch,
            opened,
            &OpenWrites {
                reviewers: reviewers.as_ref(),
                ai: ai.as_ref(),
                moved: moved.as_ref(),
                stays: card_stays(state, inbox, item).as_deref(),
                assigned: assigned.as_ref(),
                project: project.as_ref(),
            },
            now,
        ),
        WorkOutcome::PrEdited {
            item,
            key,
            title,
            outcome,
        } => pr_edited(state, item, key, title, outcome, now),
        WorkOutcome::CiStarted {
            item,
            number,
            head,
            outcome,
        } => ci_started(state, item, (*number, head), outcome, now),
        WorkOutcome::ReviewSent {
            item,
            commit,
            event,
            result,
        } => review_items::review_sent(state, item, (commit, *event), result, now),
        WorkOutcome::ShotsPushed {
            item,
            key,
            head,
            title,
            body,
            outcome,
        } => shots_pushed(state, item, (key, head), (title, body), outcome, now),
        WorkOutcome::PlanReviewed {
            item,
            round,
            hash,
            outcome,
        } => plan_reviewed(state, inbox, item, (*round, hash), outcome, now),
        WorkOutcome::Trusted {
            repo,
            place,
            written,
        } => trusted(state, inbox, repo, place.as_ref(), written, now),
        WorkOutcome::CleanedUp {
            item,
            name,
            outcome,
            refused,
        } => cleaned_up(state, inbox, item, name, (outcome, refused), now),
        WorkOutcome::LogPurged {
            item,
            name,
            outcome,
        } => log_purge::purged(state, item, name, outcome, now),
        WorkOutcome::ReportRead { item, posted } => research::report_read(state, item, posted, now),
        WorkOutcome::Commented {
            item,
            number,
            outcome,
        } => research::commented(state, item, *number, outcome, now),
        // A Make issues of a DESIGN card (P4 Task 8) or of a REPORT card (Task 7): one write.
        WorkOutcome::IssueMade {
            item,
            index,
            outcome,
            last,
        } => {
            if state
                .items
                .get(item)
                .is_some_and(brainstorm::write_in_flight)
            {
                brainstorm::issue_made(state, item, *index, outcome, *last, ctx.write_guard, now)
            } else {
                research::issue_made(state, item, *index, outcome, *last, now)
            }
        }
        WorkOutcome::IssuesFound { item, found } => {
            if state
                .items
                .get(item)
                .is_some_and(brainstorm::write_in_flight)
            {
                brainstorm::issues_found(state, item, found, ctx.write_guard, now)
            } else {
                research::issues_found(state, item, found, now)
            }
        }
        read @ WorkOutcome::Blockers { .. } => blockers_of(
            state,
            inbox,
            read,
            now,
            (ctx.write_guard, ctx.workspace.unwrap_or(state)),
        ),
        WorkOutcome::Held { item, writes } => {
            held(state, inbox, item, writes, now, ctx.write_guard)
        }
        seen @ WorkOutcome::Agent { .. } => agent_seen(state, seen, now),
        WorkOutcome::WindowsRead { agent, .. } => {
            Some(windows_read(state, inbox, agent.as_deref(), now))
        }
        WorkOutcome::WindowWake => Some(Patch::default()),
        WorkOutcome::WindowLowered { item, from, to } => Some(Patch {
            events: vec![
                RoutingEvent::WindowLowered {
                    item: item.clone(),
                    from: *from,
                    to: *to,
                }
                .at(now),
            ],
            ..Patch::default()
        }),
        WorkOutcome::HoldChecked { item, found } => {
            hold_checked(state, inbox, item, found, now, ctx.write_guard)
        }
        WorkOutcome::PrRead { item, number, read } => {
            pr_read(state, inbox, item, *number, read, ctx)
        }
        WorkOutcome::Replied {
            item,
            thread,
            outcome,
        } => replied(state, item, thread, outcome, now),
        WorkOutcome::BaseFetched {
            item,
            base,
            head,
            outcome,
        } => pr_branch_fetched(state, item, base, outcome, now)
            .or_else(|| base_fetched(state, item, (base, head), outcome, now)),
        WorkOutcome::Resolved {
            item,
            number,
            threads,
            ask_again,
        } => resolved(state, item, *number, threads, ask_again.as_ref(), now),
        WorkOutcome::ReviewsRequested {
            item,
            number,
            logins,
            head,
            outcome,
        } => reviews_requested(state, item, *number, logins, head, outcome, now),
        checked @ WorkOutcome::DesignChecked { .. } => design_checked(state, checked, now),
        tried @ WorkOutcome::MergeTried { .. } => merge_tried(state, tried, now),
        WorkOutcome::Claimed {
            item,
            login,
            assigned,
            moved,
        } => claimed(state, inbox, item, (login, assigned), moved.as_ref(), now),
        WorkOutcome::Moved {
            item,
            status,
            outcome,
        } => moved_done(state, item, status, outcome, now, ctx.write_guard),
        WorkOutcome::CardCaughtUp {
            item,
            status,
            missed,
            outcome,
        } => card_caught_up(state, item, status, *missed, outcome, now),
        WorkOutcome::IssueClosed {
            item,
            number,
            outcome,
        } => issue_closed(state, inbox, item, *number, outcome, ctx),
        WorkOutcome::UmbrellaRead { item, children } => {
            umbrella_read(state, inbox, item, children, ctx)
        }
        WorkOutcome::YourPartRead { item, part } => {
            splits::part_read(state, inbox, item, part.as_ref(), now)
        }
        WorkOutcome::Split { order, writes } => splits::landed(state, order, writes, now),
        WorkOutcome::HoldMoved { item, hold } => {
            let mut next = state.clone();
            write_line(&mut next, item, now, hold.history_line());
            Some(Patch {
                state: Some(next),
                ..Patch::default()
            })
        }
    }?;
    // A new Item connects its repository before the dispatch holds it (`setup_card`); the
    // Board commit reads again what no task reads.
    // While a booting or resumed Run waits for its Board commit nothing connects, as `take`
    // connects nothing then: that commit does.
    let at_board = matches!(result.outcome, WorkOutcome::Board(_));
    let awaits_its_board = run.board_awaited || !run.boarded;
    let patch = if at_board || !awaits_its_board {
        setup_card::connected(state, inbox, patch, (now, at_board), ctx.workspace)
    } else {
        patch
    };
    // A result can free a slot or a condition (a rating landed, a Worker that ended, an
    // unpark the Run settled on).
    let patch = dispatched(state, inbox, patch, ctx);
    let patch = routed(state, inbox, patch, ctx);
    let patch = log_purges_due(state, patch, at_board, ctx);
    (patch != Patch::default()).then_some(patch)
}

/// The purges that are due at a Board commit (`at_board`, [`log_purge::due`]), added to `patch`
/// with the record's state on `next`. The record itself is kept by [`routed`]
/// ([`log_purge::noted`]), which every commit ends with. The same pass trims the history of each
/// Item that ended and whose clean up is over to its newest 500 lines
/// ([`clean_up::trim_ended_histories`], bounded resources Task 4).
fn log_purges_due(
    state: &HudState,
    mut patch: Patch,
    at_board: bool,
    ctx: &WorkContext<'_>,
) -> Patch {
    if !at_board {
        return patch;
    }
    let had = patch.state.is_some();
    let mut next = patch.state.take().unwrap_or_else(|| state.clone());
    let began_at = next.workspace.began_at();
    let due = log_purge::due(&mut next, ctx.wake.now, ctx.write_guard, began_at);
    clean_up::trim_ended_histories(&mut next);
    patch.work.extend(due);
    patch.state = (had || next != *state).then_some(next);
    patch
}

/// The read of the `dependsOn` of Item `id` in `state` (2C-U11), whose rating names some and
/// that is not `done` or `skipped`: its `next` [`hold::DEPENDS_READING`], which the dispatch
/// holds, and a [`Work::ReadDepends`]; none for a request's Item (no repository numbers).
fn depends_read(state: &mut HudState, id: &ItemId) -> Option<Work> {
    let item = state.items.get_mut(id)?;
    let numbers = item.rating.as_ref()?.depends_on.clone();
    if numbers.is_empty() || matches!(item.class, Class::Done | Class::Skipped) {
        return None;
    }
    let key = item.issue_key()?;
    item.next = Some(hold::DEPENDS_READING.to_owned());
    Some(Work::ReadDepends {
        item: id.clone(),
        key,
        numbers,
    })
}

/// The `dependsOn` reads of the Board commit: each rated Item not `blocked` (On Hold, or
/// blocked by the board already), `done` or `skipped` whose rating names some and that has
/// no proposal in the state yet (a carried rating; a read the engine died in, whose line the
/// carry does not keep over a fresh row). An Item asked once, whatever it answered, is not
/// asked again in the Run.
fn depends_reads(state: &mut HudState) -> Vec<Work> {
    let lost: Vec<ItemId> = state
        .items
        .iter()
        .filter(|(id, item)| {
            item.tier.is_some()
                && matches!(item.class, Class::Todo | Class::Resume | Class::InReview)
                && item
                    .rating
                    .as_ref()
                    .is_some_and(|rating| !rating.depends_on.is_empty())
                && !hold::proposed_before(state, id)
        })
        .map(|(id, _)| id.clone())
        .collect();
    lost.iter()
        .filter_map(|id| depends_read(state, id))
        .collect()
}

/// The read of what each Worker's `BLOCKED:` line names that the engine died in (Task 10), at
/// a resumed Board commit: a `blocked` Worker whose Item's `next` still says
/// `hold::checking_blocker`, its reason read back from that line: [`Work::ReadBlocker`] again.
fn blocker_reads(state: &HudState) -> Vec<Work> {
    state
        .items
        .iter()
        .filter(|(_, item)| {
            item.worker
                .as_ref()
                .is_some_and(|worker| worker.state == WorkerState::Blocked)
        })
        .filter_map(|(id, item)| {
            let reason = hold::checking_reason(item.next.as_deref()?)?;
            let key = item.issue_key()?;
            Some(Work::ReadBlocker {
                item: id.clone(),
                line: hold::blocked_line(reason, &key.repo),
                key,
            })
        })
        .collect()
}

/// The line of a PR read that failed: "could not read PR #<p>: <reason>".
#[must_use]
fn could_not_read_pr(number: u32, reason: &str) -> String {
    format!("could not read PR #{number}: {reason}")
}

/// The work of a `repoSettings` doc taken at once with no note, Run or not (Ruling 3B-P1): a
/// Run past its Board commit reads the repository's followed PRs again ([`settings_reads`]),
/// and the actor's `WorkCommand::Work` then settles it again, so the gate's plan and the
/// dispatch see the new value. A Board commit still awaited, a booting or a resumed Run's, reads
/// every followed PR itself.
fn settings_taken(state: &HudState, doc: &InboxDoc, board: BoardCommit) -> Vec<Work> {
    let live = !board.of_workers(state).holds(state)
        && state
            .workspace
            .live()
            .is_some_and(|batch| batch.state == BatchState::Open);
    // A `flows` doc moves step 12's to 14's values (user-flow P4): its repository's PRs are
    // read under them as a `repoSettings` doc's were.
    let repo = doc
        .repo_overrides()
        .map(|(repo, _)| repo)
        .or_else(|| match doc {
            InboxDoc::Flows { repo, .. } => RepoName::new(repo.as_str()).ok(),
            _ => None,
        });
    repo.filter(|_| live)
        .map(|repo| settings_reads(state, &repo))
        .unwrap_or_default()
}

/// A facts read ([`Work::ReadPr`]) of each PR `state` follows in `repo` (Plan 3B, U14): a
/// taken `repoSettings` doc's, so an unchanged PR is read under the new value at once.
#[must_use]
fn settings_reads(state: &HudState, repo: &RepoName) -> Vec<Work> {
    followed_prs(state)
        .into_iter()
        .filter(|(_, key)| key.repo == *repo)
        .map(|(item, key)| Work::ReadPr { item, key })
        .collect()
}

/// A facts read ([`Work::ReadPr`]) of each PR `state` follows ([`followed_prs`]): at the
/// gate's Yes and at every Board commit.
#[must_use]
pub(crate) fn pr_reads(state: &HudState) -> Vec<Work> {
    followed_prs(state)
        .into_iter()
        .map(|(item, key)| Work::ReadPr { item, key })
        .collect()
}

/// What one read of Item `id`'s PR `#number` commits (Plan 3A, Task 6): dropped unless the
/// Run still reads that PR ([`reads_its_pr`]: `in-review` on it, or blocked by the Run on it),
/// read or not. On a Run-blocked Item (Ruling 3B-P11) `Merged` and `Closed` act as below and end
/// the block, and `Open` writes its gates, wait and head only ([`pr_facts_read`]). Not read: the
/// line
/// [`could_not_read_pr`], once per distinct reason (a PR the token cannot see fails the same
/// way at every read), and nothing else, but over a `done` row ([`follow::board_read_done`]) the
/// Item ends `done`, its Worker stopped: such a read comes for good, and nothing reads it
/// again. Read: [`PrRead::Open`] writes `pr.review`, `pr.gates`, `pr.wait`,
/// `pr.head` and `pr.fork` (nothing when nothing changed), a draft `next`
/// [`follow::PR_IS_A_DRAFT`]; [`PrRead::Merged`] as [`follow::merged_step`] says (the
/// follow-up is Task 13's); [`PrRead::Closed`] `blocked` [`follow::PR_CLOSED`], the Worker
/// kept, or `done` when the board read the issue done before ([`follow::board_read_done`]);
/// an `Open` read then is `done` too, its line [`follow::pr_stays_open`] (the issue closed
/// by hand). An `Open` read then takes the follow's step ([`followed`], Task 9); a second read of
/// its head with zero checks writes its line, and where CI did not start Jarvis starts it once
/// or asks the CI card ([`zero_checks_read_twice`], [`ci_waits`], issue #152), which also asks an
/// approved PR that waited on CI for over an hour; a `Closed` read while Jarvis's start of CI
/// goes is its own close, dropped ([`ci_start_goes`]). A review item's read goes through its own
/// rule first (`review_items::read`, the Review desk): the user's review on GitHub taken, and its
/// end by its PR; the follow reads what stays.
/// A read of closed review item `id`'s PR #`number` (`review_items::may_reopen`): open again,
/// the item comes back as a fresh review item that waits for its Start card, by the same rule
/// as a listing after its end (`carry::review_listed_again`). A read still closed or merged,
/// or one that failed, changes nothing and writes no line: it comes at each move of the PR.
fn reopened(
    state: &HudState,
    id: &ItemId,
    number: u32,
    read: &Result<PrRead, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let on_its_pr = state.items.get(id)?.pr.as_ref()?.number == number;
    if !on_its_pr || !matches!(read, Ok(PrRead::Open(_))) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    super::carry::review_listed_again(item, Class::InReview, None, now);
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

fn pr_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    number: u32,
    read: &Result<PrRead, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let was = state.items.get(id)?;
    if super::review_items::may_reopen(was) {
        return reopened(state, id, number, read, now);
    }
    // A read of a PR the Item no longer follows is stale, failed or not: an Item now on
    // another PR gets no "could not read PR #<old>" line.
    let follows = reads_its_pr(was) && was.pr.as_ref().is_some_and(|pr| pr.number == number);
    if !follows {
        return None;
    }
    let began_at = state.workspace.began_at();
    let read = match read {
        Ok(read) => read,
        Err(reason) => {
            let line = could_not_read_pr(number, reason);
            let written = was.has_line_since(&line, None);
            // Failed for good, and nothing reads it again: the board's word stands.
            let ends = follow::board_read_done(was, began_at);
            let checking = was.next.as_deref() == Some(fix_round::ANSWERS_CHECKING)
                && !was.has_line_since(fix_round::WAIT_FOR_A_READ, None);
            if written && !ends && !checking {
                return None;
            }
            let mut next = state.clone();
            let item = next.items.get_mut(id)?;
            if !written {
                item.add_line(now, line);
            }
            let mut work = Vec::new();
            if ends {
                // Bounded resources, Task 3: this end cleans up too, a live Worker stopped first;
                // its line is where the clean up counts from (`clean_up::sent_at`).
                item.add_line(now, follow::PR_UNREAD_ISSUE_DONE.to_owned());
                work.extend(skip_clean_up(state, id, item, ctx));
                item.class = Class::Done;
                item.next = Some(String::new());
            } else if checking {
                // No read to check against: nothing is posted on a guess; the next read decides.
                item.add_once(now, fix_round::WAIT_FOR_A_READ.to_owned(), None);
            }
            return Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            });
        }
    };
    match review_items::read((state, inbox), id, read, ctx) {
        review_items::ReviewRead::Ends(patch) => Some(patch),
        review_items::ReviewRead::Stale => None,
        review_items::ReviewRead::Took(taken, sends, asked) => {
            match followed_pr_read(&taken, inbox, id, number, read, ctx) {
                Some(mut patch) => {
                    patch.state.get_or_insert(taken);
                    patch.work.extend(sends);
                    patch.asked.extend(asked);
                    Some(patch)
                }
                None => Some(Patch {
                    state: Some(taken),
                    work: sends,
                    asked,
                    ..Patch::default()
                }),
            }
        }
        review_items::ReviewRead::Goes => followed_pr_read(state, inbox, id, number, read, ctx),
    }
}

/// [`pr_read`] of a read that came: the follow's part, after a review item's own.
fn followed_pr_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    number: u32,
    read: &PrRead,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let was = state.items.get(id)?;
    let began_at = state.workspace.began_at();
    if let PrRead::Merged { closes, .. } = read {
        return merged_read(state, inbox, id, number, closes, ctx);
    }
    let basis = pr_basis(state, inbox, (id, &was.repo), read);
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut work = Vec::new();
    match read {
        // The issue closed by hand, its PR left open: the Item is done, the PR not touched.
        PrRead::Open(_) if follow::board_read_done(item, began_at) => {
            work.extend(skip_clean_up(state, id, item, ctx));
            item.class = Class::Done;
            item.next = Some(String::new());
            item.add_line(now, follow::pr_stays_open(number));
        }
        // A block of the Run's stands (Ruling 3B-P11): its PR's facts are written, its `next`
        // is why it is blocked, and no step is taken.
        PrRead::Open(facts) if item.class == Class::Blocked => {
            pr_facts_read(item, (facts, &basis), now);
        }
        // A restart in a fix round's replies (P1 Task 11): the read says which landed.
        PrRead::Open(facts) if item.next.as_deref() == Some(fix_round::ANSWERS_CHECKING) => {
            pr_facts_read(item, (facts, &basis), now);
            work = answers_checked(id, item, facts, now);
        }
        PrRead::Open(facts) => {
            let no_checks_seen = pr_merge::no_checks_read_before(was.pr.as_ref(), facts);
            opened_read(item, (facts, &basis), now);
            if let Some(pr) = item.pr.as_mut() {
                ci_start::track_wait(was.pr.as_ref(), pr, facts, now);
            }
            let ci_did_not_start = zero_checks_read_twice(item, facts, no_checks_seen, now);
            // A close and reopen of a PR a review item follows is a write on a teammate's PR
            // the user never asked for, and a closed Dependabot PR may be dropped by the bot.
            let you_review = crate::domain::review_items::on_a_pr_you_review(
                ctx.workspace.unwrap_or(state),
                item,
            );
            let no_ci_start = crate::domain::review_items::is_review_item(item) || you_review;
            // Nothing of Jarvis's pushes to a PR the user was asked to review.
            let stopped = you_review
                .then(|| stopped_for_review(id, item, number, now))
                .flatten();
            let read = FollowedRead {
                number,
                facts,
                // Where CI should run, zero checks never asks MERGE? "No checks ran.": the CI
                // card asks instead. With no CI card, its MERGE? says it.
                no_checks_seen: no_checks_seen && (no_ci_start || facts.ci_workflows.is_empty()),
            };
            let (mut followed, mut work, mut asked) = followed(next, inbox, id, &read, ctx)?;
            work.extend(stopped);
            if !no_ci_start {
                ci_waits(
                    &mut followed,
                    inbox,
                    id,
                    (number, facts, ci_did_not_start),
                    (&mut work, &mut asked),
                    now,
                );
            }
            merge_step(&mut followed, inbox, id, (&facts.head, &work), now);
            // A read that changed only an open MERGE? card's facts is a commit too.
            if work.is_empty()
                && asked.is_empty()
                && followed.items.get(id) == state.items.get(id)
                && followed.questions == state.questions
            {
                return None;
            }
            return Some(Patch {
                state: Some(followed),
                work,
                asked,
                ..Patch::default()
            });
        }
        PrRead::Merged { .. } => return None,
        // Issue #152: Jarvis closes and reopens the PR to start CI; a read between the two is
        // its own close.
        PrRead::Closed if ci_start_goes(item, number, now) => return None,
        // Step 13 off: the user closed the PR on GitHub (Ruling R3).
        PrRead::Closed => {
            work = closed(state, inbox, (id, item), ctx);
            pr_merge::drop_open_asks(&mut next.questions, inbox, id);
        }
    }
    if work.is_empty() && next == *state {
        return None;
    }
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// A `Closed` read of Item `id`'s PR ([`closed_read`]); while its step 13 is skipped
/// (Ruling R3) the user closed it on GitHub, so the Item is skipped, its line written once,
/// and cleaned up (step 15).
fn closed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    if !step_is_off(state, inbox, id, BuiltInStep::Merge) {
        return closed_read(state, (id, item), ctx);
    }
    item.add_once(ctx.wake.now, follow::PR_CLOSED.to_owned(), None);
    item.class = Class::Skipped;
    item.next = Some(String::new());
    skip_clean_up(state, id, item, ctx)
}

/// What the HUD's view of Item `id`'s PR on `repo` reads beside its facts: whether Jarvis fixes
/// ([`jarvis_follows`], the PR's fixes are the user's move with step 12 off) and the Setup's
/// reviewers (with none, a review GitHub requires has no one to name, issue #141).
fn pr_basis(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, repo): (&ItemId, &str),
    read: &PrRead,
) -> PrBasis {
    PrBasis {
        follow: jarvis_follows(state, inbox, id, read),
        reviewers: setup_of(state, inbox, repo).reviewers.value,
    }
}

/// Whether Jarvis fixes Item `id`'s PR on this `read` (`pr_read`): not with step 12 off (Ruling
/// R3), nor at a head whose round the user skipped on step 12's Ask me card (P4 Task 4).
fn jarvis_follows(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    read: &PrRead,
) -> bool {
    let skipped_round = match read {
        PrRead::Open(facts) => state
            .items
            .get(id)
            .is_some_and(|item| ask_me::round_skipped(item, &facts.head)),
        _ => false,
    };
    !step_is_off(state, inbox, id, BuiltInStep::Follow) && !skipped_round
}

/// Step 14 of Item `id` (`item`, merged) skipped for `why` (Ruling R3's off path, or the Skip
/// it of its Ask me card): the line once, the head branch deleted, the clean up at once, and
/// the Item `done`; no card move, no issue or umbrella close, no cherry-pick.
pub(super) fn after_merge_skipped(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    item: &mut Item,
    (why, began_at): (&SkipWhy, Option<u64>),
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    skipped_once(item, BuiltInStep::AfterMerge, why, ctx.wake.now);
    let mut work: Vec<Work> = delete_head(id, item, ctx.write_guard).into_iter().collect();
    work.extend(after_merge_clean_up(
        (state, inbox),
        id,
        item,
        began_at,
        ctx,
    ));
    item.class = Class::Done;
    item.next = Some(String::new());
    work
}

/// Whether step `step` of Item `id`'s flow is skipped (switched off, or its Run when does not
/// hold).
fn step_is_off(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    step: BuiltInStep,
) -> bool {
    state.items.get(id).is_some_and(|item| {
        flow::step_verdict(state, inbox, (Some(id), item), step, None)
            .skipped()
            .is_some()
    })
}

/// Why step 14 of Item `id`'s flow is skipped; none when it runs.
fn after_merge_off(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<SkipWhy> {
    let item = state.items.get(id)?;
    flow::step_verdict(
        state,
        inbox,
        (Some(id), item),
        BuiltInStep::AfterMerge,
        None,
    )
    .skipped()
    .cloned()
}

/// What the read of Item `id`'s PR (`facts`) after a restart in its fix round's replies commits
/// (P1 Task 11, Review Focus 2): each waiting reply whose thread GitHub shows answered by the
/// user's account with the reply's own text (`PrFacts::last_comments`: it landed before the
/// restart, on any thread, the user's own too) leaves with its
/// "replied on <place>" line, never posted twice; the rest are posted ([`answers_begin`]).
fn answers_checked(id: &ItemId, item: &mut Item, facts: &PrFacts, now: &Timestamp) -> Vec<Work> {
    // With no login read nothing tells the user's reply: none is posted again on a guess; the
    // next read with the login decides.
    if facts.me.is_none() {
        item.add_once(now, fix_round::WAIT_FOR_THE_LOGIN.to_owned(), None);
        return Vec::new();
    }
    let me = facts.me.as_deref().unwrap_or_default();
    let landed: Vec<String> = item
        .pr
        .as_mut()
        .and_then(|pr| pr.open_round.as_mut())
        .map(|round| round.landed_in(&facts.last_comments, me))
        .unwrap_or_default();
    for place in landed {
        item.add_line(now, fix_round::replied(&place));
    }
    answers_begin(id, item, now)
}

/// What a `Closed` read of `item`'s (`id`) PR writes (`state` the commit's state before it).
/// The board read its issue done: `done`, and the Item ends cleaned up as a skipped one
/// ([`skip_clean_up`]: a Worker still live stopped first; bounded resources, Task 3). A Run's
/// On Hold stands (a read after the Yes): the line once, its `next` and held Worker kept, so
/// no `retry` starts a Worker past the hold. A block on the closed PR is read again at each
/// poll: nothing. Else a live Worker is stopped (nothing follows it now) and the Item `blocked`
/// with [`follow::PR_CLOSED`].
fn closed_read(
    state: &HudState,
    (id, item): (&ItemId, &mut Item),
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let now = ctx.wake.now;
    if follow::board_read_done(item, state.workspace.began_at()) {
        item.add_line(now, follow::PR_CLOSED_ISSUE_DONE.to_owned());
        let work = skip_clean_up(state, id, item, ctx);
        item.class = Class::Done;
        item.next = Some(String::new());
        return work;
    }
    let next = item.next.as_deref().unwrap_or_default();
    if item.class == Class::Blocked && hold::held_by_the_batch(next) {
        item.add_once(now, follow::PR_CLOSED.to_owned(), None);
        return Vec::new();
    }
    if item.class == Class::Blocked && next == follow::PR_CLOSED {
        return Vec::new();
    }
    let work = stop_live(id, item).into_iter().collect();
    item.class = Class::Blocked;
    item.next = Some(follow::PR_CLOSED.to_owned());
    item.add_line(now, follow::PR_CLOSED.to_owned());
    work
}

/// What a `Merged` read of Item `id`'s PR #`number` commits (Task 13, U17, 3A-U1). The
/// cherry-pick PR's own merge (`cherryPickOf` set, another number): the line
/// [`pr_merge::CHERRY_PICK_MERGED`], the clean up ([`merge_clean_up`], only where
/// [`follow::merged_step`] runs the follow-up; else the Worker's stop alone) and `done`. Else by
/// [`follow::merged_step`]: another's PR under `showOnly`, or a left-out Item's, the line
/// [`follow::MERGED_SHOWN`] and `done` only; before the gate's Yes the line
/// [`follow::MERGED_ON_GITHUB`] and `done` only (issue #133: a Run-blocked Item too); else the
/// follow-up, each half by
/// its own landed line or
/// Question ([`merge_follow_up`]). A Worker still live on the merged PR is stopped (the
/// cherry-pick's restart stops the old one itself).
#[expect(
    clippy::too_many_lines,
    reason = "one arm per merge step, each a call or the lines it writes"
)]
fn merged_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    number: u32,
    closes: &[IssueKey],
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let began_at = state.workspace.began_at();
    let step = {
        let item = state.items.get(id)?;
        let other_prs = flow::of_item(state, inbox, item).other_prs();
        let own = follow::is_own(item, began_at);
        follow::merged_step(own, other_prs, start_card::admission(state, inbox, id))
    };
    let mut next = state.clone();
    // The PR merged: an own step after CI is green has nothing left to gate (review M3); its
    // card goes with it.
    if let Some(card) = next
        .items
        .get_mut(id)
        .and_then(|item| own_steps::take_at(item, OwnPoint::AfterCiGreen))
        .and_then(|run| run.card)
    {
        next.questions.remove(&card);
    }
    let item = next.items.get_mut(id)?;
    by_hand::note_merge(item, number, now);
    let mut work = Vec::new();
    let mut asked = Vec::new();
    let mut follow_up = false;
    if item.cherry_pick_of.is_some_and(|merged| merged != number) {
        // Its worktrees are cleaned up now (P1 Task 16): the cherry-pick Worker's, the first
        // Worker's and the Agents'; only where the merge's follow-up runs (the other arm's
        // rule), else its Worker is stopped alone.
        if step == MergedStep::FollowUp {
            enter_step(item, Some(FlowStep::AfterMerge), now);
            work.extend(delete_head(id, item, ctx.write_guard));
            work.extend(after_merge_clean_up(
                (state, inbox),
                id,
                item,
                began_at,
                ctx,
            ));
        } else {
            // Bounded resources, Task 3: this end cleans up too.
            work.extend(ended_merge_clean_up((state, inbox), id, item, ctx));
        }
        item.add_once(now, pr_merge::CHERRY_PICK_MERGED.to_owned(), began_at);
        item.class = Class::Done;
        item.next = Some(String::new());
    } else {
        match step {
            MergedStep::LineOnly => work.extend(merged_line_only(
                (state, inbox),
                (id, item),
                follow::MERGED_SHOWN,
                ctx,
            )),
            MergedStep::EndedOnGitHub => work.extend(merged_line_only(
                (state, inbox),
                (id, item),
                follow::MERGED_ON_GITHUB,
                ctx,
            )),
            MergedStep::FollowUp => {
                // The own steps after the merge run first (P4 Task 5): their pass reads the PR
                // again, and this arm follows it up then; one that failed (or a gate's Stop)
                // takes the step-14-off path, as a merged Item cannot block (Ruling R7).
                match own_steps::enter(
                    state,
                    inbox,
                    (id, item),
                    OwnPoint::AfterMerge,
                    None,
                    (ctx.write_guard, now),
                ) {
                    own_steps::Entry::GoOn => {
                        own_steps::forget(item, OwnPoint::AfterMerge);
                        follow_up = true;
                    }
                    own_steps::Entry::Work(own) => work.extend(own),
                    own_steps::Entry::Waits => {
                        if let Some(reason) = own_steps::failed_after_merge(item) {
                            own_steps::forget(item, OwnPoint::AfterMerge);
                            work.extend(after_merge_skipped(
                                (state, inbox),
                                id,
                                item,
                                (&SkipWhy::Failed(reason), began_at),
                                ctx,
                            ));
                        }
                    }
                }
            }
        }
    }
    if follow_up {
        (work, asked) = merge_follow_up(state, inbox, &mut next, id, number, closes, ctx)?;
        // A child's merge may close its umbrella (Task 14): Items hold no parent, so each
        // umbrella's children are read; not with step 14 off (Ruling R3).
        if after_merge_off(state, inbox, id).is_none()
            && !ask_me::after_merge_waits(&next, inbox, id)
        {
            work.extend(umbrella_reads(&next, inbox, ctx.write_guard, |_, _| true));
        }
    }
    // The PR ended: a merge card on it has nothing left to ask (final review I6).
    pr_merge::drop_open_asks(&mut next.questions, inbox, id);
    if work.is_empty() && asked.is_empty() && next == *state {
        return None;
    }
    Some(Patch {
        state: Some(next),
        work,
        asked,
        ..Patch::default()
    })
}

/// A merged PR another's `showOnly` repository shows (3A-U1), a left-out Item's (Plan 3B), or
/// an Item no card has admitted yet (issue #133): `line` once ([`follow::MERGED_SHOWN`] or
/// [`follow::MERGED_ON_GITHUB`]), `done`, and its worktrees cleaned up
/// ([`ended_merge_clean_up`], its Worker stopped first; bounded resources, Task 3); nothing
/// else (no card move, no "Part of", no cherry-pick; a resume re-sends nothing: Ruling 3B-P10).
fn merged_line_only(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    (id, item): (&ItemId, &mut Item),
    line: &str,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    item.add_once(ctx.wake.now, line.to_owned(), state.workspace.began_at());
    let work = ended_merge_clean_up((state, inbox), id, item, ctx);
    item.class = Class::Done;
    item.next = Some(String::new());
    work
}

/// The clean up of Item `id` (`item` the commit's) whose PR merged where the merge's follow-up
/// does not run (a merge only shown, one GitHub ended before the Yes, a cherry-pick PR's
/// outside the follow-up; bounded resources, Task 3): with "Keep worktrees after merge" on, as
/// after the follow-up ([`after_merge_clean_up`]: each kept, no card); else as a skip's
/// ([`skip_clean_up`]: the merge's clean up, a live Agent stopped first), so the write guard,
/// the unpushed-work rule and the Keep or Remove card hold as after any merge.
fn ended_merge_clean_up(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    item: &mut Item,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    if keeps_worktrees(inbox) {
        return after_merge_clean_up((state, inbox), id, item, state.workspace.began_at(), ctx);
    }
    skip_clean_up(state, id, item, ctx)
}

/// The follow-up of Item `id`'s merged PR #`number` in `next` (Task 13, spec "The merge"):
/// the line [`follow::MERGED`] once this Run; the card's move to the done Status when the
/// Setup names a board, the PR closes the Item's issue (issue #42) and no move landed
/// ([`move_done`]); the "Part of" `choice` when the
/// PR does not close the Item's issue (`closes`) and none was asked for that PR; then, with a
/// `cherryPick` in the rating and no cherry-pick yet, the cherry-pick Worker's start
/// (`item.cherryPickOf` = `number`, Class `cherry-pick`, `pr` none until its `PR:`), under
/// `restart_room` (no room: `blocked` with the held line, `retry` starts it); else `done`.
fn merge_follow_up(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    next: &mut HudState,
    id: &ItemId,
    number: u32,
    closes: &[IssueKey],
    ctx: &WorkContext<'_>,
) -> Option<(Vec<Work>, Vec<QuestionId>)> {
    let now = ctx.wake.now;
    let began_at = state.workspace.began_at();
    let (setup, when) = state.items.get(id).map(|item| {
        (
            setup_of(state, inbox, &item.repo),
            flow::plan_rule_for(state, inbox, id),
        )
    })?;
    let room = restart_room(state, inbox, id, ctx.write_guard, &ctx.places());
    let mut work = Vec::new();
    let mut asked = Vec::new();
    let off = after_merge_off(state, inbox, id);
    let item = next.items.get_mut(id)?;
    item.add_once(now, follow::MERGED.to_owned(), began_at);
    // The merge landed (spec §6.2 step 14); the clean up's start enters its own step.
    enter_step(item, Some(FlowStep::AfterMerge), now);
    // Step 14 off (Ruling R3): no card move, no issue or umbrella close, no cherry-pick; the
    // clean up runs at once.
    if let Some(why) = off {
        work.extend(after_merge_skipped(
            (state, inbox),
            id,
            item,
            (&why, began_at),
            ctx,
        ));
        return Some((work, asked));
    }
    // Step 14 set to Ask me (P4 Task 4, Ruling R7): its card asks in the merge's commit, and
    // nothing of the step goes before its answer (`ask_me::after_merge`).
    if ask_me::after_merge_waits(next, inbox, id) {
        asked.extend(ask_me::after_merge(
            next,
            (&state.questions, inbox),
            id,
            (number, closes),
            now,
        ));
        return Some((work, asked));
    }
    let item = next.items.get_mut(id)?;
    // The card's move needs the board's cards (3B-U6), under the guard too: the Board commit's
    // `follow_ups` sends it. A PR that leaves the issue open ("Part of") moves no card: the
    // close that "Close it" sends moves it (issue #42, [`issue_closed`]).
    let closes_its_issue = item.issue_key().is_none_or(|key| closes.contains(&key));
    if !state.workspace.board_awaited() && closes_its_issue {
        work.extend(move_done(id, item, &setup, began_at, ctx.write_guard));
    }
    // The head branch of a PR the engine opened goes (P2 Task 9), before a cherry-pick's start
    // takes the PR's place.
    work.extend(delete_head(id, item, ctx.write_guard));
    let repo = item.repo_name()?;
    // Through `issue_key`, the one seam: a review item's number is a PR's, so its merge asks
    // no "close the issue" card.
    let part_of = item
        .issue_key()
        .filter(|key| !closes.contains(key))
        .map(|key| key.number)
        .filter(|_| !pr_merge::part_of_asked(state, inbox, id, number));
    let cherry = item
        .cherry_pick_of
        .is_none()
        .then(|| pr_merge::cherry_pick_branch_of(item).map(str::to_owned))
        .flatten();
    if let Some(branch) = cherry {
        item.cherry_pick_of = Some(number);
        // The cherry-pick Worker's own route (spec §8.6): on `c2/medium` clamped, never the
        // Item's earlier route's grant; its start commits it (`worker::routes_committed`).
        item.route = Some(Route::cherry_pick(&settings_of(inbox, &repo).bounds()));
        // The first Worker's and the Agents' worktrees are cleaned up after the cherry-pick
        // PR's merge, judged against this PR's head (P1 Task 16).
        item.merged_head = item.pr.as_ref().and_then(|pr| pr.head.clone());
        item.pr = None;
        item.add_line(now, pr_merge::cherry_pick_line(number, &branch));
        let kind = pr_merge::cherry_pick_start(item)?;
        // No room blocks the Item; the guard's hold (a "would start" line) keeps it a
        // cherry-pick that waits, as a start in flight would; so does a Board commit awaited
        // (3B-U6), whose `held_cherry_picks` starts it.
        let held = room
            .as_ref()
            .is_some_and(|held| !matches!(held, Held::Guarded { .. } | Held::Board));
        if let Some(Held::Board) = room {
            work.extend(stop_live(id, item));
            item.next = Some(Held::Board.next());
        } else {
            work.extend(restart(id, item, kind, room, inbox, now, when));
        }
        if !held {
            item.class = Class::CherryPick;
        }
    } else {
        work.extend(after_merge_clean_up(
            (state, inbox),
            id,
            item,
            began_at,
            ctx,
        ));
        item.class = Class::Done;
        item.next = Some(String::new());
    }
    if let Some(n) = part_of {
        let question = pr_merge::part_of_choice(id, number, n, now);
        let qid = QuestionId::new(pr_merge::part_of_prefix(id, number)).ok()?;
        next.questions.insert(qid.clone(), question);
        asked.push(qid);
    }
    Some((work, asked))
}

/// What Item `id`'s merge does with its worktrees (`item` the commit's): with "Keep worktrees
/// after merge" on ([`keeps_worktrees`], issue #114) its live Worker is stopped and each of its
/// worktrees ([`clean_up_names`]) kept, the line `kept the worktree of <name>` once, no card
/// asked and the step ended; else [`merge_clean_up`].
fn after_merge_clean_up(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    item: &mut Item,
    began_at: Option<u64>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    if !keeps_worktrees(inbox) {
        return merge_clean_up(state, id, item, began_at, ctx);
    }
    for name in clean_up_names(state, id, item) {
        item.add_once(ctx.wake.now, clean_up::kept(&name), began_at);
    }
    // Every worktree ended kept: the step ends, as after the card's Keep.
    enter_step(item, None, ctx.wake.now);
    // A Worker whose turn ended (`done`) leaves its session idle and alive: the merge stops it
    // too, or it would stay in the agents list for ever (issue #132).
    let idle = if ctx.write_guard {
        None
    } else {
        idle_session_stop(id, item)
    };
    let mut work: Vec<Work> = stop_live(id, item).or(idle).into_iter().collect();
    // The end of every item passes here or through `merge_clean_up`: a review item's PR ref
    // goes with it.
    work.extend(super::pr_ref::drop_work(id, item));
    super::review_write::forget_sends(item);
    work
}

/// The clean up after Item `id`'s last merge (spec §5.6: its PR's, or its cherry-pick PR's),
/// `item` the commit's: its Worker stopped and each of its worktrees whose clean up did not
/// begin in this Run ([`clean_up_names`]) sent by [`clean_up_after`].
fn merge_clean_up(
    state: &HudState,
    id: &ItemId,
    item: &mut Item,
    began_at: Option<u64>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let live = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.state.is_live());
    let begun = |item: &Item, work: &Work| clean_up_begun(item, work, began_at, ctx.write_guard);
    let clean = clean_up_work(id, item, false).filter(|work| !begun(item, work));
    let others: Vec<Work> = clean_up::others_of(state, id, item)
        .into_iter()
        .map(|name| clean_up::other_work(id, item, name, false))
        .filter(|work| !begun(item, work))
        .collect();
    let stop = stop_live(id, item);
    let mut work = clean_up_after(item, clean, others, stop, live, began_at, ctx);
    // The end of every item passes here or through `after_merge_clean_up`'s kept worktrees: a
    // review item's PR ref goes with it.
    work.extend(super::pr_ref::drop_work(id, item));
    super::review_write::forget_sends(item);
    work
}

/// The clean up of a skipped Item `id` (P3 Task 6, P2's gap "no clean up for a skipped Item"),
/// `item` the commit's: as after a merge ([`merge_clean_up`]), its live Worker stopped first and
/// each of its worktrees sent, so work that is not pushed asks Keep or Remove and the batch's
/// report says truly what was left behind.
pub(super) fn skip_clean_up(
    state: &HudState,
    id: &ItemId,
    item: &mut Item,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    // A live Agent (a planner, the design Agent or the Research session) is no clean up of its own Worker and
    // not one of `clean_up::others_of` (it leaves the live one out): its worktree goes after its
    // stop (Task 6 fix I2).
    let agent = item
        .worker
        .as_ref()
        .filter(|worker| worker.role.is_some() && worker.state.is_live())
        .and_then(|worker| WorkerName::of_item_as(item, worker.role));
    let mut work = merge_clean_up(state, id, item, state.workspace.began_at(), ctx);
    let Some(agent) = agent.filter(|_| !ctx.write_guard) else {
        if ctx.write_guard
            && let Some(worker) = item.worker.as_ref().filter(|worker| worker.role.is_some())
            && let Some(name) = WorkerName::of_item_as(item, worker.role)
        {
            item.add_once(
                ctx.wake.now,
                clean_up::would_clean_up(&name),
                state.workspace.began_at(),
            );
            enter_step(item, Some(FlowStep::CleanUp), ctx.wake.now);
        }
        return work;
    };
    let clean = clean_up::other_work(id, item, agent, false);
    for stop in &mut work {
        if let Work::Stop { then, .. } = stop
            && then.is_none()
        {
            *then = Some(Box::new(clean.clone()));
            enter_step(item, Some(FlowStep::CleanUp), ctx.wake.now);
            sends_its_clean_up(item);
            return work;
        }
    }
    work
}

/// The clean up of a merged PR's Worker (spec §5.6, [`merge_clean_up`]): `clean`, sent as the
/// `then` of its Worker's `stop` when it was live, else at once; `others` (the Agents' and a
/// cherry-pick's first Worker's worktrees, `clean_up::others_of`, P1 Task 16) at once, as
/// nothing of them runs; under the write guard the line `would clean up <name>` for each and
/// nothing sent. A Worker live with no job id yet (its start in flight) is not cleaned up:
/// nothing would stop it first, and its line says so. `item.step` is [`FlowStep::CleanUp`]
/// while a clean up runs or waits for its card.
fn clean_up_after(
    item: &mut Item,
    clean: Option<Work>,
    others: Vec<Work>,
    stop: Option<Work>,
    live: bool,
    began_at: Option<u64>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    if ctx.write_guard {
        for work in clean.iter().chain(&others) {
            if let Work::CleanUp { name, .. } = work {
                item.add_once(ctx.wake.now, clean_up::would_clean_up(name), began_at);
                enter_step(item, Some(FlowStep::CleanUp), ctx.wake.now);
            }
        }
        return stop.into_iter().collect();
    }
    if !others.is_empty() {
        enter_step(item, Some(FlowStep::CleanUp), ctx.wake.now);
    }
    let mut work = workers_clean_up(item, clean, stop, live, began_at, ctx.wake.now);
    work.extend(others);
    work
}

/// The clean up of the merged PR's own Worker ([`clean_up_after`]), the write guard off.
fn workers_clean_up(
    item: &mut Item,
    clean: Option<Work>,
    stop: Option<Work>,
    live: bool,
    began_at: Option<u64>,
    now: &Timestamp,
) -> Vec<Work> {
    let Some(clean) = clean else {
        return stop.into_iter().collect();
    };
    match stop {
        Some(Work::Stop { item: of, id, .. }) => {
            enter_step(item, Some(FlowStep::CleanUp), now);
            sends_its_clean_up(item);
            vec![Work::Stop {
                item: of,
                id,
                then: Some(Box::new(clean)),
            }]
        }
        Some(other) => vec![other],
        None if !live => {
            enter_step(item, Some(FlowStep::CleanUp), now);
            sends_its_clean_up(item);
            vec![clean]
        }
        None => {
            if let Work::CleanUp { name, .. } = &clean {
                let starting = clean_up::could_not(name, clean_up::STILL_STARTING);
                item.add_once(now, starting, began_at);
            }
            Vec::new()
        }
    }
}

/// `item`'s Worker once an end sent the clean up of its worktree (Ruling R9): that clean up is
/// one of the Item's until it ends, whatever the Worker's last start, so a resumed batch sends
/// it again (`clean_ups_again` reads `clean_up_names`) and its outcome ends the step.
fn sends_its_clean_up(item: &mut Item) {
    if let Some(worker) = item.worker.as_mut() {
        worker.start_unconfirmed = false;
    }
}

/// The clean up of Item `id`'s merged PR's Worker ([`Work::CleanUp`], `force` the card's
/// Remove): its name (`gh-<n>`, or `gh-<n>-cherry-pick` on a cherry-pick: the Worker of the
/// cherry-pick PR, P1 Task 16; never an Agent's), its job id when the Item's Worker is still
/// that Worker, and the PR's last pushed head. None for an Item with no Worker of its own (an
/// Agent's worktree is one of `clean_up::others_of`), and for an own Worker that is not live
/// whose last start may have run unseen ([`start_may_have_run`]: a failed or taken-back start
/// it was kept `failed` after): its worktree is the sweep's, which reads the real rows
/// (bounded resources, Ruling R7).
pub(crate) fn clean_up_work(id: &ItemId, item: &Item, force: bool) -> Option<Work> {
    let worker = item
        .worker
        .as_ref()
        .filter(|worker| worker.role.is_none())
        .filter(|worker| worker.state.is_live() || !start_may_have_run(item))?;
    Some(Work::CleanUp {
        item: id.clone(),
        name: WorkerName::of_item_as(item, None)?,
        id: worker.id.clone(),
        // An Item that never had a PR (one skipped before it, P3 Task 6) is judged against the
        // clone's own `HEAD`, as an Agent's worktree with no PR is (`clean_up::other_work`).
        base: if item.pr.is_none() && item.cherry_pick_of.is_none() {
            clean_up::Base::CloneHead
        } else {
            clean_up::Base::PrHead(
                item.pr
                    .as_ref()
                    .and_then(|pr| pr.head.clone())
                    .unwrap_or_default(),
            )
        },
        force,
    })
}

/// Whether the clean up `work` of Item `item` began in this Run (since `began_at`): the Item's
/// clean up is in flight or waits for a card ([`FlowStep::CleanUp`]), or one of its worktree's
/// lines landed (a "would" line only while the guard is on, `guarded`).
fn clean_up_begun(item: &Item, work: &Work, began_at: Option<u64>, guarded: bool) -> bool {
    let Work::CleanUp { name, .. } = work else {
        return false;
    };
    item.step == Some(FlowStep::CleanUp) || clean_up::ended_of(item, name, began_at, guarded)
}

/// The worktrees of Item `id`'s clean up after its merge (P1 Task 16): its own Worker's (when
/// it has one, [`clean_up_work`]) and the others (`clean_up::others_of`).
fn clean_up_names(state: &HudState, id: &ItemId, item: &Item) -> Vec<WorkerName> {
    let own = clean_up_work(id, item, false).and_then(|work| match work {
        Work::CleanUp { name, .. } => Some(name),
        _ => None,
    });
    own.into_iter()
        .chain(clean_up::others_of(state, id, item))
        .collect()
}

/// Whether every worktree of Item `id`'s clean up ended on `item` since it was last sent (the
/// newest merge line, or a `retry`'s line for it: `clean_up::sent_at`; a card that waits is no
/// end): its step ends then, in any Run.
pub(crate) fn clean_ups_ended(state: &HudState, id: &ItemId, item: &Item, guarded: bool) -> bool {
    clean_up_names(state, id, item)
        .iter()
        .all(|name| clean_up::ended_of(item, name, clean_up::sent_at(item, name), guarded))
}

/// The clean up of Item `id`'s worktree `name` (`force` the card's Remove): its own Worker's
/// ([`clean_up_work`]) or another's (`clean_up::other_work`).
pub(crate) fn clean_up_work_of(
    id: &ItemId,
    item: &Item,
    name: &WorkerName,
    force: bool,
) -> Option<Work> {
    match clean_up_work(id, item, force) {
        Some(Work::CleanUp { name: own, .. }) if own != *name => {
            Some(clean_up::other_work(id, item, name.clone(), force))
        }
        None => Some(clean_up::other_work(id, item, name.clone(), force)),
        own => own,
    }
}

/// The clean ups of Item `id` (`item`) that `wanted` names, each its own Worker's stopped first
/// when its job id is known (a stop that did not land, or did not stop it, may leave it
/// running; a stopped row's stop is no failure), the others at once.
pub(crate) fn clean_ups_of(
    state: &HudState,
    id: &ItemId,
    item: &Item,
    wanted: impl Fn(&WorkerName) -> bool,
) -> Vec<Work> {
    let job = item.worker.as_ref().and_then(|worker| worker.id.clone());
    let own = clean_up_work(id, item, false);
    clean_up_names(state, id, item)
        .into_iter()
        .filter(|name| wanted(name))
        .filter_map(|name| {
            let clean = clean_up_work_of(id, item, &name, false)?;
            Some(match &job {
                Some(job) if own.as_ref() == Some(&clean) => Work::Stop {
                    item: id.clone(),
                    id: job.clone(),
                    then: Some(Box::new(clean)),
                },
                _ => clean,
            })
        })
        .collect()
}

/// The clean ups a resumed Run's Board commit sends again (spec §5.6): for each Item whose
/// clean up began ([`FlowStep::CleanUp`]) and was sent since `run.beganAt` (a `merged` line,
/// the cherry-pick PR's [`pr_merge::CHERRY_PICK_MERGED`], or a `retry`'s line:
/// `clean_up::sent_at`), each of its
/// worktrees ([`clean_up_names`]) with no clean-up line and no clean-up card open; its Worker
/// stopped first when its job id is known (a stop the engine died in may not have landed; a
/// stopped row's stop is no failure). None under the write guard, which sends no Worker's work.
fn clean_ups_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    guarded: bool,
) -> Vec<Work> {
    if guarded {
        return Vec::new();
    }
    let began_at = state.workspace.began_at();
    let asking = |id: &ItemId, name: &WorkerName| {
        state.questions.iter().any(|(qid, question)| {
            clean_up::is_clean_up(qid, question)
                && question.item() == Some(id)
                && clean_up::card_name(question).as_ref() == Some(name)
                && !super::hold::answered(qid, question, inbox)
        })
    };
    state
        .items
        .iter()
        .filter(|(id, item)| {
            item.step == Some(FlowStep::CleanUp)
                && clean_up_names(state, id, item).iter().any(|name| {
                    clean_up::sent_at(item, name).is_some_and(|at| at >= began_at.unwrap_or(0))
                })
        })
        .flat_map(|(id, item)| {
            clean_ups_of(state, id, item, |name| {
                let sent = clean_up::sent_at(item, name);
                !clean_up::ended_of(item, name, sent, guarded) && !asking(id, name)
            })
        })
        .collect()
}

/// What a [`Work::CleanUp`] of Item `id`'s worktree `name` came to (spec §5.6): removed, the
/// line [`clean_up::cleaned_up`]; not pushed, the Keep or Remove card ([`clean_up::question`],
/// `clean-up-<item id>` the first time, a number after it for the next worktree's) with
/// `notify`, nothing removed; failed, the line [`clean_up::could_not`] once per reason since
/// the worktree's clean up was sent (`clean_up::sent_at`), nothing removed. The step is cleared once every worktree's clean up ended ([`clean_ups_ended`]).
/// Each session row that stayed (`refused`) is its line first. A removed worktree takes its
/// list of ignored files with it (R46, user-flow P2 Task 10): the worktree a later start makes
/// under the same name starts with none, so an old list never judges it. A removal closes the
/// worktree's record by itself (its `cleaned_at`, the key of its line; bounded resources,
/// Ruling R6): a record whose Item left the state (a leftover) is closed too, at `now`. A
/// removal that left something it made (`refused`: a session row, a stage folder; final review
/// I7, Ruling R24) is the line [`clean_up::could_not`] with [`clean_up::left_over`] in place of
/// the cleaned-up line: the step ends, the record stays open (the sweep lists it as a
/// leftover, the purge keeps it, a batch's Remove and the archive wait for it), and a `retry`
/// runs the clean up again.
fn cleaned_up(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    name: &WorkerName,
    (outcome, refused): (&Result<CleanUp, String>, &[String]),
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let Some(item) = next.items.get_mut(id) else {
        if matches!(outcome, Ok(CleanUp::Removed)) && refused.is_empty() {
            let at = u64::try_from(now.epoch_millis()).unwrap_or_default();
            log_purge::closed(&mut next, id, name, at);
        }
        return (next != *state).then(|| Patch {
            state: Some(next),
            ..Patch::default()
        });
    };
    let mut asked = Vec::new();
    for line in refused {
        item.add_line(now, line.clone());
    }
    match outcome {
        Ok(CleanUp::Removed) => {
            if item
                .checked_ignored
                .as_ref()
                .is_some_and(|list| list.worktree == name.as_str())
            {
                item.checked_ignored = None;
            }
            // Something it made stayed (Ruling R24): its record stays open, the step ends.
            if refused.is_empty() {
                let line = clean_up::cleaned_up(name);
                item.add_line(now, line.clone());
                let at = item
                    .history
                    .iter()
                    .rev()
                    .find(|(_, written)| **written == line)
                    .map(|(key, _)| *key);
                if let Some(at) = at {
                    log_purge::closed(&mut next, id, name, at);
                }
            } else {
                let sent = clean_up::sent_at(item, name);
                let reason = clean_up::left_over(refused.len());
                item.add_once(now, clean_up::could_not(name, &reason), sent);
            }
        }
        Ok(CleanUp::NotPushed {
            files,
            commits,
            numstat,
            worktree,
        }) => {
            let head = clean_up::head_of(item, name);
            let facts = clean_up::facts_of(name, worktree, files, numstat.as_deref(), *commits);
            let question = clean_up::question(id, name, &head, files, facts, now);
            let first = QuestionId::new(clean_up::prefix(id)).ok()?;
            let named = |qid: &QuestionId| qid == &first;
            let qid = if state.questions.keys().any(named)
                || inbox.values().filter_map(InboxDoc::question).any(named)
            {
                ask(&mut next, &state.questions, inbox, first.as_str(), question)?
            } else {
                next.questions.insert(first.clone(), question);
                first
            };
            asked.push(qid);
        }
        Err(reason) => {
            // Once per reason since it was sent: a `retry` that fails the same way says so.
            let sent = clean_up::sent_at(item, name);
            item.add_once(now, clean_up::could_not(name, reason), sent);
        }
    }
    // The step ends with the Item's last clean up (P1 Task 16: its Agents' too).
    if let Some(item) = next.items.get(id)
        && clean_ups_ended(&next, id, item, false)
        && let Some(item) = next.items.get_mut(id)
    {
        enter_step(item, None, now);
    }
    if asked.is_empty() && next == *state {
        return None;
    }
    Some(Patch {
        state: Some(next),
        asked,
        ..Patch::default()
    })
}

/// The PR read again ([`Work::ReadPr`]) of each followed Item with no live Worker whose fix
/// was held ([`holds_a_fix`]: a slot or start, a port, a dev server down) once a branch start
/// has room again (`restart_room` and the port [`start_on_branch`] takes), its `next`
/// cleared in the same patch so the read goes once: the read decides again (and holds it
/// again when the room went meanwhile).
fn held_fixes_again(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let freed: Vec<(ItemId, PrKey)> = followed_prs(state)
        .into_iter()
        .filter(|(id, _)| {
            let item = &state.items[id];
            item.class.follows_a_pr()
                && item.next.as_deref().is_some_and(holds_a_fix)
                && !has_live_worker(item)
                && start_card::admits(state, inbox, id)
                && restart_room(state, inbox, id, ctx.write_guard, &ctx.places()).is_none()
                && start_port(state, inbox, item, ctx.ports).is_ok()
        })
        .collect();
    freed
        .into_iter()
        .map(|(item, key)| {
            if let Some(waiting) = state.items.get_mut(&item) {
                waiting.next = Some(String::new());
            }
            Work::ReadPr { item, key }
        })
        .collect()
}

/// What a commit's end of a repository's hold frees (Ruling 3C-P14): a repository in
/// [`waits_on_repo`] before the commit (`state`, `inbox`) and not after it (`next`, `docs`: the
/// trust entry written, the clone read trusted, the reviewer answered) has each followed PR read
/// again ([`settings_reads`]), since nothing else reads an unchanged PR and a fix it held wrote
/// no line. Its Items with no live Worker and no Question of their own open lose the hold's
/// [`WAITS_FOR_ANSWER`] or [`WRITES_THE_TRUST`]: one that follows a PR for `""` (a read that finds nothing to fix would
/// leave the line standing), a `blocked` one for [`REPO_ANSWERED_RETRY`], the start only a
/// `retry` makes. The line is no [`holds_a_fix`]: a Worker's `QUESTION:` and an On Hold proposal
/// write it too.
fn released_reads(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    next: &mut HudState,
    docs: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<Work> {
    let still = waits_on_repo(next, docs);
    let before = waits_on_repo(state, inbox);
    let released: Vec<&String> = before.difference(&still).collect();
    let asking: BTreeSet<ItemId> = next
        .questions
        .iter()
        .filter(|(qid, question)| !answered(qid, question, docs))
        .filter_map(|(_, question)| question.item().cloned())
        .collect();
    for (id, item) in &mut next.items {
        let waits = released.iter().any(|repo| item.repo == repo.as_str())
            && !asking.contains(id)
            && !has_live_worker(item)
            && matches!(
                item.next.as_deref(),
                Some(WAITS_FOR_ANSWER | WRITES_THE_TRUST)
            );
        if waits && item.class.follows_a_pr() {
            item.next = Some(String::new());
        } else if waits && item.class == Class::Blocked {
            item.next = Some(REPO_ANSWERED_RETRY.to_owned());
        }
    }
    released
        .iter()
        .filter_map(|repo| RepoName::new(repo.as_str()).ok())
        .flat_map(|repo| settings_reads(next, &repo))
        .collect()
}

/// The PR reads a commit past the first Yes frees: [`held_fixes_again`]'s, and
/// [`released_reads`]' with none twice. Under the write guard only the first: `restart_room`
/// answers [`Held::Guarded`] before the repository's hold, so that hold held nothing.
fn reads_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    next: &mut HudState,
    docs: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let mut work = held_fixes_again(next, docs, ctx);
    if !ctx.write_guard {
        for read in released_reads(state, inbox, next, docs) {
            if !work.contains(&read) {
                work.push(read);
            }
        }
    }
    work
}

/// Whether `line` is a `next` [`send_fix`] writes on a fix it held:
/// [`follow::FIX_WAITS_FOR_A_SLOT`]
/// (no start or slot), [`Held::Port`]'s, [`Held::Board`]'s, or [`Held::DevServer`]'s (not the QA
/// plan's wait for a dev server, which starts the same).
fn holds_a_fix(line: &str) -> bool {
    line == follow::FIX_WAITS_FOR_A_SLOT
        || line == WAITS_FOR_PORT
        || line == WAITS_FOR_THE_BOARD
        || (line.starts_with(DEV_SERVER_DOWN) && line.ends_with(DEV_SERVER_RETRY))
}

/// The follow's step on Item `id`'s open PR #`number` (Task 9), on `next`, the state its read
/// left: [`follow::step`] decides, and this applies it. A `Block` makes the Item `blocked`
/// with its `next` and line (its later reads are dropped: the Item no longer follows the PR
/// until a `retry`). A `Fix` is sent ([`send_fix`]). Past the gate's Yes, a read with no
/// login writes [`follow::NO_LOGIN`] once per Run and sends nothing. Under the write guard
/// (U18) every step is taken as without it: the GitHub writes go to the client, which holds
/// each as its "would …" line; a fix is one "would send fix" line ([`send_fix`]); the design
/// check runs (3B-U2). Task 12: a `Merge` is the poll's [`Work::Merge`] at the head; an
/// `Ask` the merge `choice` under its head-bound id ([`merge_asked`]).
#[expect(
    clippy::too_many_lines,
    reason = "one arm per step of the follow, each a call or the work it names"
)]
fn followed(
    mut next: HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    read: &FollowedRead<'_>,
    ctx: &WorkContext<'_>,
) -> Option<(HudState, Vec<Work>, Vec<QuestionId>)> {
    let FollowedRead {
        number,
        facts,
        no_checks_seen,
    } = *read;
    let now = ctx.wake.now;
    let item = next.items.get(id)?;
    let repo = item.repo_name()?;
    let flow = flow::of_item(&next, inbox, item);
    let mut settings = flow.follow_settings();
    // A review item of another batch holds a PR too: its view lacks it.
    let whole = ctx.workspace.unwrap_or(&next);
    settings.other_prs = crate::domain::review_items::other_prs(whole, item, &flow);
    let held_approved = crate::domain::review_items::on_a_pr_you_review(whole, item).then(|| {
        !crate::domain::review_items::merge_lacks_your_approval(whole, item, &facts.head_oid)
    });
    let review = item
        .requested_review
        .as_ref()
        .map(|review| follow::ReviewFollow {
            approved: crate::domain::review_items::approved_at_head(item, &facts.head_oid),
            taken_over: review.taken_over.is_some(),
            trusted_bot: crate::domain::review_items::is_trusted_bot(review, &facts.head_oid),
        });
    // A take over whose Worker has not started (Task 18c: its issue draft card is open) has no
    // commit of Jarvis's on the branch yet to fix or merge.
    if item
        .requested_review
        .as_ref()
        .and_then(|review| review.taken_over.as_ref())
        .is_some_and(|taken| taken.worker_waits)
    {
        return Some((next, Vec::new(), Vec::new()));
    }
    let began_at = next.workspace.began_at();
    // Past the first Yes a gate decides each Item (Ruling 3B-P4): a read of one a gate
    // holds, or left out, writes why and takes no step (its gates were written).
    if let Some(held) = start_card::held_by_the_gate(&next, inbox, id) {
        let item = next.items.get_mut(id)?;
        item.next = Some(held.to_owned());
        return Some((next, Vec::new(), Vec::new()));
    }
    // Admitted since it waited (a later card's Yes): the wait goes,
    // as a draft's line does once it is ready; a step below writes its own `next`.
    if next.items.get(id)?.next.as_deref() == Some(start_card::WAITS_FOR_A_GATE) {
        next.items.get_mut(id)?.next = Some(String::new());
    }
    // An open MERGE? card shows this read's facts and where QA stands now (final review 1).
    let qa = qa::facts_of(&next, inbox, id);
    pr_merge::refresh_open_confirm(&mut next, inbox, id, facts, qa);
    let gate_passed = start_card::admits(&next, inbox, id);
    if gate_passed && !facts.draft && facts.me.is_none() {
        no_login_once(&mut next, id, began_at, now);
    }
    // A PR bot that could not run says so in a review with no thread (fact F5): a line, never
    // an approval.
    follow::note_bots_not_reviewed(next.items.get_mut(id)?, facts, now);
    let item = next.items.get(id)?;
    // A cherry-pick PR carries the merged PR's changes: its design was checked there.
    let designed = item.cherry_pick_of.is_none()
        && design_check::design_of(item, design::design_value(&next, inbox, id)).is_some();
    let setup = setup_of(&next, inbox, &item.repo);
    // Issue #128: the HUD's Merge binds the head it was pressed on, as a "Merge now" does.
    let bound = pr_merge::bound_head(&next, inbox, id).or_else(|| pr_actions::merge_bound(item));
    let fix_escalation_left = fix_escalation_left(item, &bounds_of(inbox, &item.repo));
    let context = follow::FollowContext {
        item,
        facts,
        settings,
        own: follow::is_own(item, began_at),
        gate_passed,
        designed,
        merge_method: flow.merge_method(),
        merge_ask: flow.merge_asks(),
        bound: bound.as_deref(),
        // A "Merge without a reviewer" newer than the cards asked on the head asks MERGE? again.
        asked: pr_merge::asked_on(&next, inbox, id, &facts.head)
            && !pr_merge::waived_after_the_ask(&next, id, item, &facts.head),
        open_confirm: pr_merge::open_confirm_evidence(&next, inbox, id, &facts.head),
        no_checks_seen,
        nothing_tested: checks::nothing_tested(&setup),
        guarded: ctx.write_guard,
        fix_escalation_left,
        pr_text_checks: &setup.pr_text_checks.value,
        title_pattern: setup.pr_title_pattern.value.as_deref(),
        review: review.as_ref(),
        held_approved,
    };
    let step = follow::step(&context);
    // A fork's PR gets no fix (the engine cannot push it): one line says so (P1 Task 11).
    let fork_line = (gate_passed
        && !facts.draft
        && follow::may_fix(context.own, settings.other_prs)
        && !has_live_worker(item)
        && follow::fork_wants_a_fix(facts))
    .then(|| follow::fork_no_fix(number, facts));
    let waits_for_login = step.is_none()
        && gate_passed
        && !facts.draft
        && facts.me.is_none()
        && follow::design_unread(item, facts, designed);
    let none = |next| Some((next, Vec::new(), Vec::new()));
    let key = PrKey {
        repo,
        number,
        item: id.clone(),
    };
    if let Some(line) = fork_line {
        next.items.get_mut(id)?.add_once(now, line, began_at);
    }
    // Steps 12 and 13's verdicts (P4 Task 3, Ruling R3): off, Jarvis sends no fix round, asks
    // for no re-review and resolves nothing (step 12), and asks no MERGE? card and merges
    // nothing (step 13); it still reads the PR.
    let off = |next: &HudState, step| {
        let item = next.items.get(id)?;
        flow::step_verdict(next, inbox, (Some(id), item), step, None)
            .skipped()
            .cloned()
    };
    let (follow_off, merge_off) = (
        off(&next, BuiltInStep::Follow),
        off(&next, BuiltInStep::Merge),
    );
    match (&step, &follow_off, &merge_off) {
        (Some(follow::Step::Fix(fix) | follow::Step::EscalatedFix { fix, .. }), Some(why), _) => {
            let item = next.items.get_mut(id)?;
            item.next = Some(follow::fails_while_off(fix));
            skipped_once(item, BuiltInStep::Follow, why, now);
            return none(next);
        }
        (Some(follow::Step::Resolve { .. } | follow::Step::Rerequest { .. }), Some(why), _) => {
            skipped_once(next.items.get_mut(id)?, BuiltInStep::Follow, why, now);
            return none(next);
        }
        (Some(follow::Step::Merge { .. } | follow::Step::Ask(_)), _, Some(why)) => {
            let item = next.items.get_mut(id)?;
            item.next = Some(follow::MERGE_SWITCHED_OFF.to_owned());
            skipped_once(item, BuiltInStep::Merge, why, now);
            return none(next);
        }
        _ => {}
    }
    // Step 12's round limits at a head whose fixes If it fails left to the user (P4 Task 4):
    // no block, the PR waits on the user.
    if let Some(follow::Step::Block(_)) = &step
        && next
            .items
            .get(id)
            .is_some_and(|item| ask_me::round_skipped(item, &facts.head))
    {
        next.items.get_mut(id)?.next = Some(super::rules::if_fails::FIXES_LEFT_TO_YOU.to_owned());
        return none(next);
    }
    // If it fails' own Retry of step 12 read the PR once more (P4 Task 4): a round it would send
    // now is its fail, and it stops.
    if let Some(follow::Step::Fix(fix) | follow::Step::EscalatedFix { fix, .. }) = &step
        && next
            .items
            .get(id)
            .is_some_and(|item| item.retried_steps.contains(&BuiltInStep::Follow))
    {
        let reason = match fix {
            Fix::Review { .. } => follow::BOT_ROUNDS_STOPPED,
            Fix::Design(_) => follow::DESIGN_STILL_DIFFERS,
            _ => follow::CHECKS_STILL_RED,
        };
        let item = next.items.get_mut(id)?;
        let line = follow::block_detail(reason, facts, item).unwrap_or_else(|| reason.to_owned());
        item.class = Class::Blocked;
        item.next = Some(reason.to_owned());
        item.add_line(now, line);
        return none(next);
    }
    // Step 12 set to Ask me (P4 Task 4, Ruling R7): its card asks before each fix round; one
    // Run it covers one round, Skip it leaves the round at this head to the user.
    if let Some(follow::Step::Fix(fix) | follow::Step::EscalatedFix { fix, .. }) = &step {
        match ask_me::round(&next, inbox, id, &facts.head) {
            ask_me::Round::Goes => {}
            ask_me::Round::Waits => return none(next),
            ask_me::Round::Skipped => {
                let item = next.items.get_mut(id)?;
                item.next = Some(follow::fails_you_skipped(fix));
                return none(next);
            }
            ask_me::Round::Asks => {
                let live = next.questions.clone();
                let asked = ask_me::ask_round(&mut next, (&live, inbox), id, &facts.head, now);
                return Some((next, Vec::new(), asked.into_iter().collect()));
            }
        }
    }
    // Nothing left to fix: step 12 passed at this head, which ends If it fails' spent Retry of
    // the step (Task 4 re-review); the own steps after CI is green run at the head before the
    // merge or its card (P4 Task 5).
    if matches!(
        step,
        Some(follow::Step::Merge { .. } | follow::Step::Ask(_))
    ) {
        let before = next.clone();
        let item = next.items.get_mut(id)?;
        item.retried_steps
            .retain(|step| *step != BuiltInStep::Follow);
        match own_steps::enter(
            &before,
            inbox,
            (id, item),
            OwnPoint::AfterCiGreen,
            Some(&facts.head),
            (ctx.write_guard, now),
        ) {
            own_steps::Entry::GoOn => {}
            own_steps::Entry::Work(work) => return Some((next, work, Vec::new())),
            own_steps::Entry::Waits => return none(next),
        }
    }
    match step {
        None if waits_for_login => {
            let item = next.items.get_mut(id)?;
            item.next = Some(follow::DESIGN_WAITS_FOR_LOGIN.to_owned());
            item.add_once(now, follow::DESIGN_WAITS_FOR_LOGIN.to_owned(), None);
            none(next)
        }
        None => none(next),
        Some(follow::Step::Block(reason)) => {
            let item = next.items.get_mut(id)?;
            item.class = Class::Blocked;
            let line = follow::block_detail(&reason, facts, item).unwrap_or_else(|| reason.clone());
            item.next = Some(reason);
            item.add_line(now, line);
            none(next)
        }
        Some(follow::Step::Fix(fix)) => {
            let (next, work) = fixed(next, inbox, (id, key), facts, (&fix, None), ctx)?;
            Some((next, work, Vec::new()))
        }
        Some(follow::Step::EscalatedFix { fix, limit }) => {
            let (next, work) = fixed(next, inbox, (id, key), facts, (&fix, Some(&limit)), ctx)?;
            Some((next, work, Vec::new()))
        }
        Some(follow::Step::Resolve {
            pr,
            threads,
            ask_again,
        }) => {
            let work = Work::Resolve {
                item: id.clone(),
                key,
                pr,
                threads,
                ask_again,
            };
            Some((next, vec![work], Vec::new()))
        }
        Some(follow::Step::Rerequest {
            pr,
            head,
            reviewers,
        }) => {
            let work = Work::RequestReviews {
                item: id.clone(),
                key,
                pr,
                head,
                reviewers,
            };
            Some((next, vec![work], Vec::new()))
        }
        Some(follow::Step::DesignCheck { head }) => {
            let (next, work) = design_check_asked(next, key, head)?;
            Some((next, work, Vec::new()))
        }
        Some(follow::Step::Merge { head, method }) => {
            let work = Work::Merge {
                item: id.clone(),
                key,
                order: MergeOrder {
                    pr: PrNodeId::new(facts.id.clone()),
                    head,
                    method,
                    settings,
                    bound,
                    merge_ask: flow.merge_asks(),
                    without_reviewer: next
                        .items
                        .get(id)
                        .is_some_and(|item| pr_merge::waived_review(item, &facts.head)),
                },
            };
            Some((next, vec![work], Vec::new()))
        }
        Some(follow::Step::Ask(ask)) => {
            let asked = Asked {
                number,
                facts,
                ask: &ask,
                merge_method: flow.merge_method(),
            };
            merge_asked(next, inbox, id, &asked, now)
        }
        Some(follow::Step::LeftToYou) => {
            let before = next.clone();
            let item = next.items.get_mut(id)?;
            let work = left_to_you((&before, inbox), (id, item), number, ctx);
            Some((next, work, Vec::new()))
        }
    }
}

/// [`follow::NO_LOGIN`] on Item `id` unless an Item of this Run (since `began_at`) holds it.
fn no_login_once(next: &mut HudState, id: &ItemId, began_at: Option<u64>, now: &Timestamp) {
    let written = next
        .items
        .values()
        .any(|item| item.has_line_since(follow::NO_LOGIN, began_at));
    if let Some(item) = next.items.get_mut(id).filter(|_| !written) {
        item.add_line(now, follow::NO_LOGIN.to_owned());
    }
}

/// The line of a second read of `facts`' head with zero checks (`no_checks_seen`, Ruling R47's
/// bound), written once on `item`: no CI runs on it ([`pr_merge::no_checks_line`]), unless the
/// head's workflows run on a push to a PR: then CI did not start (issue #152,
/// [`pr_merge::ci_did_not_start_line`]). Whether CI did not start.
fn zero_checks_read_twice(
    item: &mut Item,
    facts: &PrFacts,
    no_checks_seen: bool,
    now: &Timestamp,
) -> bool {
    if !no_checks_seen || !pr_merge::ran_no_checks(facts) {
        return false;
    }
    if facts.ci_workflows.is_empty() {
        item.add_once(now, pr_merge::no_checks_line(&facts.head), None);
        return false;
    }
    let line = pr_merge::ci_did_not_start_line(&facts.head, &facts.ci_workflows);
    item.add_once(now, line, None);
    true
}

/// The CI card of Item `id` on PR #`number` at `facts`' head for its `cause` (issue #152,
/// [`pr_merge::ci_card`]), asked on `next` once per head and never past a gate that holds the
/// Item: its id, to notify.
fn ci_card_asked(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (number, facts, cause): (u32, &PrFacts, pr_merge::CiCause<'_>),
    now: &Timestamp,
) -> Option<QuestionId> {
    if start_card::held_by_the_gate(next, inbox, id).is_some()
        || pr_merge::ci_card_asked(next, inbox, id, &facts.head)
    {
        return None;
    }
    let (card, question) = pr_merge::ci_card(id, (number, &facts.head), cause, now)?;
    next.questions.insert(card.clone(), question);
    Some(card)
}

/// `patch`, a commit on `state` (the whole workspace), with no [`Work::Push`] onto a PR the
/// user was asked to review (`review_items::on_a_pr_you_review`): such an Item is blocked with
/// the stop's line instead. A fix round's checks can run for minutes and pass after the review
/// request landed, with no PR read in between and no live Worker left to stop, so the read's
/// stop alone does not keep the push off a teammate's PR. Every commit passes here
/// (`pause::held_out`), whatever path made the push.
pub(super) fn pushes_held_for_review(state: &HudState, patch: &mut Patch, now: &Timestamp) {
    let after = patch.state.as_ref().unwrap_or(state);
    let held: Vec<(ItemId, u32)> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Push { item, .. } => after.items.get(item).and_then(|it| {
                it.pr
                    .as_ref()
                    .filter(|_| crate::domain::review_items::on_a_pr_you_review(after, it))
                    .map(|pr| (item.clone(), pr.number))
            }),
            _ => None,
        })
        .collect();
    if held.is_empty() {
        return;
    }
    patch.work.retain(
        |work| !matches!(work, Work::Push { item, .. } if held.iter().any(|(id, _)| id == item)),
    );
    let next = patch.state.get_or_insert_with(|| state.clone());
    for (id, number) in held {
        if let Some(item) = next.items.get_mut(&id) {
            publish_block(
                item,
                &crate::domain::review_items::stopped_for_review(number),
                now,
            );
        }
    }
}

/// The live Worker of Item `id` (`item`) on PR #`number`, which the user was just asked to
/// review, stopped with its line: a fix round's push would land on a teammate's PR.
fn stopped_for_review(id: &ItemId, item: &mut Item, number: u32, now: &Timestamp) -> Option<Work> {
    let stop = stop_live(id, item)?;
    item.add_line(now, crate::domain::review_items::stopped_for_review(number));
    Some(stop)
}

/// What an open read of Item `id`'s PR #`number` with `facts` does about CI on `next` (issue
/// #152, [`ci_start`]), beside the follow's `work` and `asked`:
///
/// - where CI did not start (`ci_did_not_start`, [`zero_checks_read_twice`]): Jarvis starts it
///   once per head ([`Work::StartCi`], its line [`ci_start::starting_line`]) where a reopen
///   runs a workflow, then, past [`ci_start::START_WAIT`] with still no check (at once with no
///   start), the CI card asks;
/// - an approved PR that waited on CI past [`ci_start::APPROVED_WAIT`] asks the CI card, unless
///   a Question of the Item is open (it shows in NEED YOU already);
/// - the PR card's wait says [`ci_start::CI_DID_NOT_START`] once that is known
///   ([`ci_start::wait_of`]);
/// - a wake at the end of the CI wait ([`ci_start::deadline`]) while the read commits anyway.
///
/// Nothing goes past a gate that holds the Item. Never called on a PR a review item follows
/// (Review desk Task 5).
fn ci_waits(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (number, facts, ci_did_not_start): (u32, &PrFacts, bool),
    (work, asked): (&mut Vec<Work>, &mut Vec<QuestionId>),
    now: &Timestamp,
) {
    let held = start_card::held_by_the_gate(next, inbox, id).is_some();
    let Some(item) = next.items.get(id) else {
        return;
    };
    let reopen_runs = !facts.ci_on_reopen.is_empty();
    if ci_did_not_start && !held {
        match ci_start::next_move(item, (number, &facts.head), reopen_runs, now) {
            ci_start::CiMove::Start => {
                let key = item.pr_key(id);
                if let (Some(item), Some(key)) = (next.items.get_mut(id), key) {
                    item.add_once(now, ci_start::starting_line(number, &facts.head), None);
                    work.push(Work::StartCi {
                        item: id.clone(),
                        key,
                        pr: PrNodeId::new(facts.id.clone()),
                        head: facts.head.clone(),
                    });
                }
            }
            ci_start::CiMove::Wait => {}
            ci_start::CiMove::Ask => asked.extend(ci_card_asked(
                next,
                inbox,
                id,
                (
                    number,
                    facts,
                    pr_merge::CiCause::DidNotStart(&facts.ci_workflows),
                ),
                now,
            )),
        }
    } else if !ci_did_not_start
        && item
            .pr
            .as_ref()
            .is_some_and(|pr| ci_start::waited_too_long(pr, now))
        && !next
            .questions
            .values()
            .any(|question| question.item() == Some(id))
    {
        let cause = if pr_merge::ran_no_checks(facts) {
            pr_merge::CiCause::NoCheckForAnHour
        } else {
            pr_merge::CiCause::RunForAnHour
        };
        asked.extend(ci_card_asked(next, inbox, id, (number, facts, cause), now));
    }
    if let Some(wait) = ci_start::wait_of(next, inbox, id, facts)
        && let Some(pr) = next.items.get_mut(id).and_then(|item| item.pr.as_mut())
    {
        pr.wait = Some(wait);
    }
    let pending = ci_start::deadline(next, inbox, id).filter(|at| *at > now.epoch_millis());
    if let Some(at) = pending {
        work.push(Work::WakeAt {
            at: Timestamp::from_epoch_millis(at),
        });
    }
}

/// Whether Jarvis's start of CI on `item`'s PR #`number` goes out now ([`ci_start::starting`]).
fn ci_start_goes(item: &Item, number: u32, now: &Timestamp) -> bool {
    item.pr
        .as_ref()
        .and_then(|pr| pr.head.as_deref()?.get(..12))
        .is_some_and(|head12| ci_start::starting(item, (number, head12), now))
}

/// What a [`Work::StartCi`] of Item `id`'s PR #`number` at `head12` came to (issue #152): the
/// line [`ci_start::started_line`], [`ci_start::would_start_line`] under the guard, each with a
/// wake at the end of [`ci_start::START_WAIT`], whose read asks the CI card while no check
/// started; or [`ci_start::could_not_start_line`] and the PR read again, whose read asks it at
/// once. None when the Item no longer follows that PR.
fn ci_started(
    state: &HudState,
    id: &ItemId,
    (number, head12): (u32, &str),
    outcome: &Result<WriteOutcome, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if was.pr.as_ref().map(|pr| pr.number) != Some(number) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let (line, work) = match outcome {
        Ok(sent) => {
            let wait = i64::try_from(ci_start::START_WAIT.as_millis()).unwrap_or(i64::MAX);
            let wake = Work::WakeAt {
                at: Timestamp::from_epoch_millis(now.epoch_millis().saturating_add(wait)),
            };
            let line = match sent {
                WriteOutcome::Sent => ci_start::started_line(number, head12),
                WriteOutcome::Guarded => ci_start::would_start_line(number, head12),
            };
            (line, wake)
        }
        Err(reason) => (
            ci_start::could_not_start_line(head12, reason),
            Work::read_pr(id, item.repo_name()?, number),
        ),
    };
    item.add_line(now, line);
    Some(Patch {
        state: Some(next),
        work: vec![work],
        ..Patch::default()
    })
}

/// The reads a wake (`WorkOutcome::WindowWake`) at `now` makes (issue #152): each followed PR
/// whose CI wait ended ([`ci_start::deadline`]) is read again, its read deciding afresh, and a
/// wake at the next end of one; a head no CI reports on moves no probe line.
pub(crate) fn ci_wakes(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> Vec<Work> {
    let mut work = Vec::new();
    let mut next_wake: Option<i64> = None;
    for (id, item) in &state.items {
        if !item.class.follows_a_pr() {
            continue;
        }
        let Some(at) = ci_start::deadline(state, inbox, id) else {
            continue;
        };
        if at > now.epoch_millis() {
            next_wake = Some(next_wake.map_or(at, |was| was.min(at)));
        } else if let Some(key) = item.pr_key(id) {
            work.push(Work::ReadPr {
                item: id.clone(),
                key,
            });
        }
    }
    work.extend(next_wake.map(|at| Work::WakeAt {
        at: Timestamp::from_epoch_millis(at),
    }));
    work
}

/// One open read of an Item's PR #`number` that [`followed`] takes a step on: its `facts`, and
/// whether the read before found this head with zero checks (`pr_merge::no_checks_read_before`).
#[derive(Clone, Copy)]
struct FollowedRead<'a> {
    number: u32,
    facts: &'a PrFacts,
    no_checks_seen: bool,
}

/// What [`merge_asked`] asks: on PR #`number` of `facts`, the merge ask `ask`, MERGE?
/// naming the Setup's `merge_method`.
#[derive(Clone, Copy)]
struct Asked<'a> {
    number: u32,
    facts: &'a PrFacts,
    ask: &'a MergeAsk,
    merge_method: MergeMethod,
}

/// The merge `choice` `ask` of Item `id` on PR #`number` at its read head (Task 12), under
/// the id `merge-<item id>-<head12>` (Ruling 3A-P4), so it is asked once per head and a
/// "Merge now" binds that head; a MERGE? asked again on its head (its words changed, final
/// review 2) under that id's next number, `merge-<item id>-<head12>-<k>`; it raises `notify`. It takes the place of the Item's unanswered
/// asks, so merge cards never pile up (final review I6). MERGE? (spec §5.6) is
/// [`pr_merge::confirm_choice`] by the method the follow read (it blocked on none).
fn merge_asked(
    mut next: HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    asked: &Asked<'_>,
    now: &Timestamp,
) -> Option<(HudState, Vec<Work>, Vec<QuestionId>)> {
    let Asked {
        number,
        facts,
        ask,
        merge_method,
    } = *asked;
    let question = match ask {
        MergeAsk::MissingApprovals(who) => pr_merge::missing_approvals_choice(
            id,
            who,
            approval_facts(number, facts, merge_method, ask, &next, inbox, id),
            now,
        ),
        MergeAsk::NoReview => pr_merge::no_review_choice(
            id,
            approval_facts(number, facts, merge_method, ask, &next, inbox, id),
            now,
        ),
        MergeAsk::CheckHeld(red) => pr_merge::check_held_choice(
            id,
            red,
            approval_facts(number, facts, merge_method, ask, &next, inbox, id),
            now,
        ),
        MergeAsk::CherryPick => {
            let item = next.items.get(id)?;
            let branch = pr_merge::cherry_pick_branch_of(item).unwrap_or_default();
            pr_merge::cherry_pick_confirm(id, number, branch, &facts.head, now)
        }
        MergeAsk::Confirm { .. } | MergeAsk::AfterConflictFix { .. } => {
            let method = pr_merge::method_of(merge_method, facts.merge_methods).ok()?;
            let qa = qa::facts_of(&next, inbox, id);
            pr_merge::confirm_choice(id, number, facts, method, ask, qa, now)
        }
    };
    let prefix = pr_merge::ask_prefix(id, &facts.head);
    // A card asked on this head before (its words changed, final review 2) is replaced under
    // the head's next numbered id: an id never comes back (`asked`).
    let again = pr_merge::asked_on(&next, inbox, id, &facts.head);
    let live = next.questions.clone();
    pr_merge::drop_open_asks(&mut next.questions, inbox, id);
    let asked = if again {
        super::asked::ask(&mut next, &live, inbox, &prefix, question)?
    } else {
        let asked = QuestionId::new(prefix).ok()?;
        next.questions.insert(asked.clone(), question);
        asked
    };
    Some((next, Vec::new(), vec![asked]))
}

/// The MERGE? card's facts a merge ask about an approval carries (issue #134), so the HUD shows
/// it in the merge card. The method is the repository's single one; where it leaves a choice
/// (the merge will block on [`pr_merge::no_method`]) the Setup's `wanted` stands in.
fn approval_facts(
    number: u32,
    facts: &PrFacts,
    wanted: MergeMethod,
    ask: &MergeAsk,
    next: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> MergeFacts {
    let method = pr_merge::method_of(wanted, facts.merge_methods).unwrap_or(wanted);
    let qa = qa::facts_of(next, inbox, id);
    pr_merge::merge_facts(number, facts, method, ask, qa)
}

/// The card move of Item `id` to its Setup's done Status after its PR merged (Task 13):
/// a [`Work::MoveDone`] when the Setup names a board and no move to that Status landed
/// this Run (`began_at`; one the write guard held only while `guarded`) nor failed since (a
/// failed one is `retry`'s); none for a request's Item (no issue).
fn move_done(
    id: &ItemId,
    item: &Item,
    setup: &ResolvedSetup,
    began_at: Option<u64>,
    guarded: bool,
) -> Option<Work> {
    if !setup.moves_cards() {
        return None;
    }
    let done = &setup.status_words().done;
    if pr_merge::move_landed(item, done, began_at, guarded)
        || pr_merge::move_failed(item, done, began_at, guarded)
    {
        return None;
    }
    Some(Work::MoveDone {
        item: id.clone(),
        key: item.issue_key()?,
    })
}

/// The halves of a merge's follow-up the engine died in, at a resumed Board commit (Review
/// Focus 2): for each Item whose follow-up ran this Run (its [`follow::MERGED`] line since
/// `beganAt`, past the gate's Yes and admitted; a merge only shown writes [`follow::MERGED_SHOWN`],
/// Ruling 3B-P10), the card's move when
/// no line of it landed ([`move_done`]), and the close a "Part of" "Close it" asked when no
/// line of it landed. The "Part of" `choice` and the cherry-pick's start are in the
/// follow-up's own commit (the start's pending work runs again as any restart's). A half the
/// write guard held ("would …") landed only while `guarded`: a Run resumed without the
/// guard sends it (Ruling 3B-P3).
fn follow_ups(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, guarded: bool) -> Vec<Work> {
    if !passed(state, inbox) {
        return Vec::new();
    }
    let began_at = state.workspace.began_at();
    let mut work = Vec::new();
    for (id, item) in &state.items {
        if !item.has_line_since(follow::MERGED, began_at) || !start_card::admits(state, inbox, id) {
            continue;
        }
        // Step 14's Ask me card waits (P4 Task 4): nothing of the step goes before its answer.
        if ask_me::after_merge_waits(state, inbox, id) {
            continue;
        }
        // Step 14 off (Ruling R3): no card move and no close.
        if after_merge_off(state, inbox, id).is_some() {
            work.extend(delete_head(id, item, guarded));
            continue;
        }
        let setup = setup_of(state, inbox, &item.repo);
        if !left_open_by_part_of(state, id, item, guarded) {
            work.extend(move_done(id, item, &setup, began_at, guarded));
        }
        work.extend(delete_head(id, item, guarded));
        if let Some(close) = close_asked(state, inbox, id, item, guarded) {
            work.push(close);
        }
    }
    work
}

/// Whether Item `id`'s merged PR left its issue open ("Part of": its `choice` was asked) and no
/// close of it landed (issue #42): its card moves to done only with the close.
fn left_open_by_part_of(state: &HudState, id: &ItemId, item: &Item, guarded: bool) -> bool {
    let asked = state
        .questions
        .iter()
        .any(|(qid, question)| pr_merge::is_part_of(qid, question) && question.item() == Some(id));
    asked
        && item
            .n
            .int()
            .is_none_or(|number| !pr_merge::close_landed(item, number, guarded))
}

/// The close of Item `id`'s issue a taken "Part of" "Close it" asked whose line never
/// landed nor failed (a failed one is `retry`'s).
fn close_asked(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    guarded: bool,
) -> Option<Work> {
    let number = item.n.int()?;
    if pr_merge::close_landed(item, number, guarded)
        || pr_merge::close_failed(item, number, guarded)
    {
        return None;
    }
    let closes = state.questions.iter().any(|(qid, question)| {
        pr_merge::is_part_of(qid, question)
            && question.item() == Some(id)
            && taken_answer_doc(qid, question, inbox).is_some_and(|(_, doc)| {
                matches!(doc, InboxDoc::Answer { answer, .. }
                    if pr_merge::part_of_answer(answer.as_str()) == pr_merge::PartOfAnswer::Close)
            })
    });
    if !closes {
        return None;
    }
    Some(Work::CloseIssue {
        item: id.clone(),
        key: item.issue_key()?,
        comment: None,
    })
}

/// The cherry-pick PR #`number` of Item `id` left to the user (`cherryPickMerge: never`, or
/// a No under `ask`; 3A-U1): the line [`pr_merge::left_to_you`] once, Class `done`, and its
/// worktrees cleaned up as after the merge that started it ([`ended_merge_clean_up`], a live
/// Worker stopped first; bounded resources, Task 3). `state` and `inbox` are the commit's
/// before it.
pub(super) fn left_to_you(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    (id, item): (&ItemId, &mut Item),
    number: u32,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let line = pr_merge::left_to_you(number);
    item.add_once(ctx.wake.now, line, None);
    let work = ended_merge_clean_up((state, inbox), id, item, ctx);
    item.class = Class::Done;
    item.next = Some(String::new());
    work
}

/// What a [`Work::Claim`] commits on Item `id` (spec §9.1): its lines, and its flow step
/// `Claim` made `Implement`. A claim that asks first ([`Assigned::AsksFirst`], issue #12: other
/// people have the issue) also asks the claim card ([`claim::claim_card`], one per Item, an
/// open one replaced); the start goes on whatever the user answers.
fn claimed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (login, assigned): (&str, &Assigned),
    moved: Option<&(String, HoldOutcome)>,
    now: &Timestamp,
) -> Option<Patch> {
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let before = item.history.len();
    let was = item.step;
    item.add_once(now, claim::line_of(login, assigned), began_at);
    match moved {
        Some((status, outcome)) => item.add_once(now, move_line(status, outcome), began_at),
        // Issue #44: no move was sent, as the Setup has no Board words (an issue other people
        // have moves nothing before the claim card's Yes, and its line says so).
        None if !matches!(assigned, Assigned::AsksFirst(_)) => {
            item.add_once(now, card_catch_up::NO_BOARD_WORDS.to_owned(), began_at);
        }
        None => {}
    }
    // The claim is done, landed or not: the Worker implements, and no resume sends it again.
    if item.step == Some(FlowStep::Claim) {
        enter_step(item, Some(FlowStep::Implement), now);
    }
    let changed = item.history.len() != before || item.step != was;
    let Assigned::AsksFirst(others) = assigned else {
        return changed.then(|| Patch {
            state: Some(next),
            ..Patch::default()
        });
    };
    if item.history.len() == before {
        // Asked already: the same line was there.
        return changed.then(|| Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    let key = item.issue_key()?;
    let setup = setup_of(state, inbox, key.repo.as_str());
    let in_progress = setup
        .moves_cards()
        .then(|| setup.status_words().in_progress);
    let question = claim::claim_card(id, key.number, login, others, in_progress.as_deref(), now);
    next.questions.retain(|qid, asked| {
        !(claim::is_claim_card(qid, asked)
            && asked.item() == Some(id)
            && !hold::answered(qid, asked, inbox))
    });
    let qid = ask(
        &mut next,
        &state.questions,
        inbox,
        &claim::claim_card_prefix(id),
        question,
    )?;
    Some(Patch {
        state: Some(next),
        asked: vec![qid],
        ..Patch::default()
    })
}

/// The user's answer `yes` on Item `id`'s claim card (issue #12); none when the Item has no
/// issue. Yes: the claim again with [`BesideOthers::Allowed`] (the user added beside them, the
/// card moved). No: the line [`claim::left_as_they_are`], nothing sent.
pub(super) fn claim_card_answered(
    state: &HudState,
    id: &ItemId,
    others: &[String],
    yes: bool,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let key = item.issue_key()?;
    if yes {
        return Some(Patch {
            work: vec![Work::Claim {
                item: id.clone(),
                key,
                beside: BesideOthers::Allowed,
            }],
            ..Patch::default()
        });
    }
    item.add_once(
        now,
        claim::left_as_they_are(key.number, others),
        state.workspace.began_at(),
    );
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The claims a resumed Board commit sends again (spec §9.1): one per Item whose first start's
/// claim is in flight ([`FlowStep::Claim`]: the dispatch sent it and its outcome never landed;
/// an outcome makes the step `Implement`, so a Worker carried from an earlier Run whose claim
/// landed is never claimed again), whose Worker lives (no Agent's role, no cherry-pick), with
/// no PR (a fix round's Worker is no first start), and whose claim line never landed in this
/// Run ([`claim::due`]). None under the write guard, which holds every start, so no claim was
/// due.
fn claims_again(state: &HudState, guarded: bool) -> Vec<Work> {
    if guarded {
        return Vec::new();
    }
    let began_at = state.workspace.began_at();
    state
        .items
        .iter()
        .filter(|(_, item)| {
            item.step == Some(FlowStep::Claim)
                && item.pr.is_none()
                && item.cherry_pick_of.is_none()
                && item
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.state.is_live() && worker.role.is_none())
                && claim::due(item, began_at)
        })
        .filter_map(|(id, item)| {
            Some(Work::Claim {
                item: id.clone(),
                key: item.issue_key()?,
                beside: BesideOthers::Ask,
            })
        })
        .collect()
}

/// The line of a card's move to `status` that came to `outcome`: [`pr_merge::moved_to`],
/// [`pr_merge::would_move_to`] under the write guard, else [`pr_merge::could_not_move_to`]
/// with why.
fn move_line(status: &str, outcome: &HoldOutcome) -> String {
    match outcome {
        HoldOutcome::Moved => pr_merge::moved_to(status),
        HoldOutcome::Guarded => pr_merge::would_move_to(status),
        HoldOutcome::NoSuchStatus => {
            pr_merge::could_not_move_to(status, "the board has no such Status")
        }
        HoldOutcome::NotLinked => pr_merge::could_not_move_to(status, "the card is not linked"),
        HoldOutcome::Paused => pr_merge::could_not_move_to(status, "the workspace is paused"),
        HoldOutcome::Refused(reason) => pr_merge::could_not_move_to(status, reason),
    }
}

/// What a [`Work::CatchUpCard`] commits on Item `id` (issue #44): its one line
/// ([`card_catch_up::line`]), written once.
fn card_caught_up(
    state: &HudState,
    id: &ItemId,
    status: &str,
    missed: Missed,
    outcome: &HoldOutcome,
    now: &Timestamp,
) -> Option<Patch> {
    let line = card_catch_up::line(status, missed, outcome);
    if state
        .items
        .get(id)?
        .lines_since(None)
        .any(|written| written == line)
    {
        return None;
    }
    let mut next = state.clone();
    next.items.get_mut(id)?.add_line(now, line);
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The card moves the board's `rows` show `next` (a board read after its carry) missed
/// (issue #44, [`card_catch_up::missed`]): one [`Work::CatchUpCard`] per Item whose Setup has
/// Board words and whose card is behind, none for a parked Item.
fn card_catch_ups(
    next: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    rows: &[Row],
    parked: &BTreeSet<ItemId>,
    guarded: bool,
) -> Vec<Work> {
    rows.iter()
        .filter(|row| !parked.contains(&row.id))
        .filter_map(|row| {
            let item = next.items.get(&row.id)?;
            let setup = setup_of(next, inbox, &item.repo);
            if !setup.moves_cards() {
                return None;
            }
            let missed = card_catch_up::missed(item, row, &setup.status_words(), guarded)?;
            Some(Work::CatchUpCard {
                item: row.id.clone(),
                key: item.issue_key()?,
                missed,
            })
        })
        .collect()
}

/// The reads a change of the Setups asks (issue #44): each Item of `seen` (a view of the state
/// after the change) whose card a catch-up may move, in a repository whose Board words
/// [`card_catch_up::words_changed`] from `state` and `inbox` (before) to `next` and `docs`
/// (after), read again ([`Work::ClassifyAgain`]), so the board read that follows catches its
/// card up.
pub(super) fn reads_for_new_words(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    (next, docs): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    seen: &HudState,
) -> Vec<Work> {
    let mut changed: BTreeMap<&str, bool> = BTreeMap::new();
    seen.items
        .iter()
        .filter(|(_, item)| card_catch_up::may_catch_up(item))
        .filter(|(_, item)| {
            *changed.entry(item.repo.as_str()).or_insert_with(|| {
                card_catch_up::words_changed(
                    &setup_of(state, inbox, &item.repo),
                    &setup_of(next, docs, &item.repo),
                )
            })
        })
        .filter_map(|(id, item)| {
            Some(Work::ClassifyAgain {
                item: id.clone(),
                key: item.issue_key()?,
            })
        })
        .collect()
}

/// What a [`Work::MoveDone`] commits on Item `id` (Task 13), whatever its Class now: the
/// line [`pr_merge::moved_to`], [`pr_merge::would_move_to`] under the write guard, or
/// [`pr_merge::could_not_move_to`] once per reason (`retry` sends it again).
fn moved_done(
    state: &HudState,
    id: &ItemId,
    status: &str,
    outcome: &HoldOutcome,
    now: &Timestamp,
    guarded: bool,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let line = move_line(status, outcome);
    let landed = !matches!(
        outcome,
        HoldOutcome::NoSuchStatus | HoldOutcome::NotLinked | HoldOutcome::Refused(_)
    );
    let began_at = state.workspace.began_at();
    if landed && pr_merge::move_landed(item, status, began_at, guarded) {
        return None;
    }
    // A failure is written again only after a later attempt (a `retry`) landed nothing new.
    if !landed
        && pr_merge::move_failed(item, status, began_at, guarded)
        && item.newest_line_is(&line)
    {
        return None;
    }
    item.add_line(now, line);
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// What a [`Work::CloseIssue`] commits on Item `id` (Task 13): the line
/// [`pr_merge::closed_issue`], [`pr_merge::would_close`] under the write guard, or
/// [`pr_merge::could_not_close`] (`retry` sends it again). A close that landed (or the guard
/// held) moves the card to the done word with it (issue #42, [`move_done`]: a "Part of" merge
/// moved none).
fn issue_closed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    number: u32,
    outcome: &Result<WriteOutcome, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let (now, guarded) = (ctx.wake.now, ctx.write_guard);
    // After the first `Sent` the class is `Done`: its close line (any line, in any Run and
    // mode: the Item's kind, not a once-guard) still says it was an umbrella.
    let item = state.items.get(id)?;
    if item.class == Class::Umbrella || umbrella::names_a_close(item, number) {
        return umbrella_closed(state, inbox, id, number, outcome, ctx);
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let line = match outcome {
        Ok(WriteOutcome::Sent) => pr_merge::closed_issue(number),
        Ok(WriteOutcome::Guarded) => pr_merge::would_close(number),
        Err(reason) => pr_merge::could_not_close(number, reason),
    };
    if pr_merge::close_landed(item, number, guarded) {
        return None;
    }
    if item.newest_line_is(&line) {
        return None;
    }
    item.add_line(now, line);
    let work = closed_moves_done(state, inbox, id, item, outcome, guarded);
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The card move to the done word of Item `id` (`item`) whose close came to `outcome` (issue
/// #42): [`move_done`] once the close landed or the guard held it; none for a failed close.
fn closed_moves_done(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    outcome: &Result<WriteOutcome, String>,
    guarded: bool,
) -> Vec<Work> {
    if outcome.is_err() {
        return Vec::new();
    }
    let setup = setup_of(state, inbox, &item.repo);
    move_done(id, item, &setup, state.workspace.began_at(), guarded)
        .into_iter()
        .collect()
}

/// What a [`Work::CloseIssue`] of the umbrella Item `id` (#`number`) commits (Task 14): the
/// line [`umbrella::closed_umbrella`] and `done`, [`umbrella::would_close_umbrella`] under
/// the write guard (each the once-guard), or [`umbrella::could_not_close_umbrella`] once
/// per reason, which `next` carries as a stop ([`umbrella::stopped`]: only a `retry` reads
/// again). Nothing once it closed. A close that landed (or the guard held) moves its card to
/// the done word with it (issue #42, [`closed_moves_done`]). A close that landed ends the
/// umbrella: its worktrees, if it had any before it was read an umbrella, are cleaned up
/// ([`skip_clean_up`]; bounded resources, Task 3).
fn umbrella_closed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    number: u32,
    outcome: &Result<WriteOutcome, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let (now, guarded) = (ctx.wake.now, ctx.write_guard);
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    if umbrella::closed_once(item, number, began_at, guarded) {
        return None;
    }
    let mut cleaned = Vec::new();
    let line = match outcome {
        Ok(WriteOutcome::Sent) => {
            cleaned = skip_clean_up(state, id, item, ctx);
            item.class = Class::Done;
            item.next = Some(String::new());
            umbrella::closed_umbrella(number)
        }
        Ok(WriteOutcome::Guarded) => umbrella::would_close_umbrella(number),
        Err(reason) => {
            let line = umbrella::could_not_close_umbrella(number, reason);
            item.next = Some(line.clone());
            line
        }
    };
    if outcome.is_err() && item.newest_line_is(&line) {
        return None;
    }
    item.add_line(now, line);
    let mut work = closed_moves_done(state, inbox, id, item, outcome, guarded);
    work.extend(cleaned);
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The children's read of each umbrella Item in `state` (Task 14) for which `only` holds:
/// none once its close landed ([`umbrella::closed_once`]) or after a No to its close
/// `confirm` this Run. No start card holds it (Ruling R37: an umbrella starts no Worker). A
/// close the write guard held this Run holds the read only while `guarded`.
pub(crate) fn umbrella_reads(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    guarded: bool,
    only: impl Fn(&ItemId, &Item) -> bool,
) -> Vec<Work> {
    let began_at = state.workspace.began_at();
    state
        .items
        .iter()
        .filter(|(id, item)| item.class == Class::Umbrella && only(id, item))
        .filter(|(id, _)| umbrella::asked(state, inbox, id) != umbrella::Asked::No)
        .filter_map(|(id, item)| {
            let number = item.n.int()?;
            if umbrella::closed_once(item, number, began_at, guarded)
                || umbrella::stopped(item, number)
            {
                return None;
            }
            Some(Work::ReadUmbrella {
                item: id.clone(),
                key: item.issue_key()?,
            })
        })
        .collect()
}

/// The umbrellas a board change names (Task 14): an umbrella row that changed, the parent
/// of each changed row, by its issue's URL, and an umbrella row that reads every child
/// closed ([`super::board::reads_all_children_closed`]: a child closed out of the scope's
/// sight) while its close `confirm` is not open in `state`.
fn umbrellas_changed<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    change: &'a BoardChange,
) -> impl Fn(&ItemId, &Item) -> bool + 'a {
    move |id, item| {
        let all_closed = change.rows.iter().any(|row| {
            row.id == *id
                && row.class == Class::Umbrella
                && row
                    .why
                    .as_deref()
                    .is_some_and(super::board::reads_all_children_closed)
        });
        (all_closed && !matches!(umbrella::asked(state, inbox, id), umbrella::Asked::Open(_)))
            || change.changed.contains(id)
            || change.rows.iter().any(|row| {
                change.changed.contains(&row.id)
                    && row.parent.as_ref().is_some_and(|parent| {
                        item.n.int() == Some(parent.number)
                            && parent
                                .url
                                .ends_with(&format!("/{}/issues/{}", item.repo, parent.number))
                    })
            })
    }
}

/// What a read of the umbrella Item `id`'s children commits (Task 14, spec "The merge"),
/// past the gate's Yes: not read, the line [`umbrella::could_not_read_umbrella`] once per
/// reason; read, [`umbrella::close_rule`]: [`umbrella::Close::Now`] closes it with its
/// comment ([`Work::CloseIssue`]), an open close `confirm` dropped; [`umbrella::Close::Ask`]
/// asks the `confirm` "Close umbrella #<n>?" once per Run, and a Yes to it (a restart after
/// the Yes) closes it. No close: its card's move to the review word
/// ([`Work::MoveReview`]) once [`umbrella::goes_to_review`] says so and its Setup moves cards
/// (issue #42).
fn umbrella_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    children: &Result<Vec<UmbrellaChild>, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    // An umbrella is admitted with no start card (Ruling R37).
    if !start_card::admits(state, inbox, id) {
        return None;
    }
    let now = ctx.wake.now;
    let item = state
        .items
        .get(id)
        .filter(|item| item.class == Class::Umbrella)?;
    let number = item.n.int()?;
    if umbrella::stopped(item, number) {
        return None;
    }
    let children = match children {
        Ok(children) => children,
        Err(reason) => {
            let line = if reason == umbrella::MORE_THAN_A_PAGE_OF_CHILDREN {
                umbrella::too_many_children(number)
            } else {
                umbrella::could_not_read_umbrella(number, reason)
            };
            if item.newest_line_is(&line) {
                return None;
            }
            let mut next = state.clone();
            let stopped = next.items.get_mut(id)?;
            stopped.next = Some(line.clone());
            stopped.add_line(now, line);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
    };
    let began_at = state.workspace.began_at();
    // A child another batch merged counts too (R11).
    let merged = umbrella::merged_since(ctx.workspace.unwrap_or(state), began_at);
    let key = item.issue_key()?;
    let Some(close) = umbrella::close_rule(item, children, &merged, began_at, ctx.write_guard)
    else {
        // Not every child closed: the card goes to the review word with its last open child
        // in review (issue #42), when the Setup moves cards.
        let setup = setup_of(state, inbox, &item.repo);
        let review = setup.moves_cards()
            && umbrella::goes_to_review(
                item,
                children,
                &setup.status_words(),
                began_at,
                ctx.write_guard,
            );
        return review.then(|| Patch {
            work: vec![Work::MoveReview {
                item: id.clone(),
                key,
            }],
            ..Patch::default()
        });
    };
    let close_with = |body: String| Work::CloseIssue {
        item: id.clone(),
        key: key.clone(),
        comment: Some(body),
    };
    match (close, umbrella::asked(state, inbox, id)) {
        (umbrella::Close::Now(body), asked) => {
            let mut next = state.clone();
            if let umbrella::Asked::Open(open) = asked {
                next.questions.remove(&open);
            }
            Some(Patch {
                state: (next != *state).then_some(next),
                work: vec![close_with(body)],
                ..Patch::default()
            })
        }
        (umbrella::Close::Ask(body), umbrella::Asked::Yes) => Some(Patch {
            work: vec![close_with(body)],
            ..Patch::default()
        }),
        (umbrella::Close::Ask(body), umbrella::Asked::Not) => {
            let mut next = state.clone();
            let question = umbrella::close_confirm(id, number, body, now);
            let qid = ask(&mut next, &state.questions, inbox, id.as_str(), question)?;
            Some(Patch {
                state: Some(next),
                asked: vec![qid],
                ..Patch::default()
            })
        }
        (umbrella::Close::Ask(_), umbrella::Asked::Open(_) | umbrella::Asked::No) => None,
    }
}

/// What a [`Work::Merge`] commits on Item `id` (Task 12), while it follows PR #`number`
/// (whatever head a later read wrote: the line names its own). Merged: the PR read again
/// ([`Work::ReadPr`]), whose `MERGED` drives the follow-up (spec "Failures and restarts"); a
/// review item keeps that its Merge step merged it (`review_round`'s report).
/// Held by the write guard: [`pr_merge::would_merge`]. Refused: one
/// [`pr_merge::merge_refused`] line per head (again after a `retry`), and no merge is tried
/// on that head again but by `retry`. Not tried (the job's read found it no longer ready, or
/// failed: [`pr_merge::merge_not_tried`] once per reason, no head held): the PR read again, so
/// the rules decide on the fresh facts.
fn merge_tried(state: &HudState, tried: &WorkOutcome, now: &Timestamp) -> Option<Patch> {
    let WorkOutcome::MergeTried {
        item: id,
        number,
        head,
        outcome,
    } = tried
    else {
        return None;
    };
    let number = *number;
    let repo = following(state, id, number)?.repo_name()?;
    let head12: String = head.chars().take(12).collect();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let read = match outcome.as_ref() {
        Some(MergeOutcome::Merged) => {
            if let Some(review) = item.requested_review.as_mut() {
                review.merged_by_merge_step = true;
            }
            true
        }
        None => true,
        Some(MergeOutcome::Guarded) => {
            item.add_once(now, pr_merge::would_merge(number, &head12), None);
            false
        }
        // Once per head: a refusal after a `retry` lands again, so the head is held again.
        // Not tried: the job's read failed. A line once per reason, no head held, and the PR
        // read again, so the rules decide on fresh facts (final review I5).
        Some(MergeOutcome::Unread(reason)) => {
            item.add_once(now, pr_merge::merge_not_tried(number, reason), None);
            true
        }
        Some(MergeOutcome::Refused(reason)) => {
            if pr_merge::refused_head(item).as_deref() != Some(head12.as_str()) {
                item.add_line(now, pr_merge::merge_refused(&head12, reason));
            }
            false
        }
    };
    let work: Vec<Work> = read
        .then(|| Work::read_pr(id, repo, number))
        .into_iter()
        .collect();
    (next.items.get(id) != state.items.get(id) || !work.is_empty()).then_some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The design check of the followed PR `key` at `head` (rule 7): G4 `run`, `pr.designHead`
/// that head (so it is asked once per head), the earlier table dropped, and the
/// [`Work::DesignCheck`].
fn design_check_asked(
    mut next: HudState,
    key: PrKey,
    head: String,
) -> Option<(HudState, Vec<Work>)> {
    let pr = next.items.get_mut(&key.item)?.pr.as_mut()?;
    pr.design_head = Some(head.clone());
    pr.design_rows = None;
    pr.design_against = None;
    if let Gates::Words(words) = &mut pr.gates {
        words[3] = GateWord::Run;
    }
    let work = Work::DesignCheck {
        item: key.item.clone(),
        key,
        head,
    };
    Some((next, vec![work]))
}

/// What a [`Work::DesignCheck`] commits on Item `id` (Task 11), only while it follows PR
/// #`number` at `head` (`pr.head`: a check of an older head is dropped). A copy the check
/// `fetched` is kept as `pr.designCopy` (fetched once, 3A-U6). `Pass`: G4 `ok`, the line
/// [`design_check::passed`], the PR read again (the merge may wait on nothing else).
/// `Differs`: G4 `differs`, the table kept as `pr.designRows`, the line
/// [`design_check::differs`], the PR read again so the follow sends the design fix. No copy:
/// G4 `na`, the line [`design_check::NO_LOCAL_COPY`] once, the PR read again. Failed: G4
/// `run` kept, `next` and the line [`design_check::failed`] (`retry` checks again).
fn design_checked(state: &HudState, checked: &WorkOutcome, now: &Timestamp) -> Option<Patch> {
    let WorkOutcome::DesignChecked {
        item: id,
        number,
        head,
        fetched,
        compared,
        outcome,
    } = checked
    else {
        return None;
    };
    let (number, head) = (*number, head.as_str());
    let was = following(state, id, number)?;
    if was.pr.as_ref()?.head.as_deref() != Some(head) {
        return None;
    }
    let repo = was.repo_name()?;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let pr = item.pr.as_mut()?;
    if let Some(file) = fetched {
        pr.design_copy = Some(file.clone());
    }
    // A verdict (or no copy) is this head's: `designHead` is written again, as a `retry`
    // that ran while the check was in flight cleared it, so its read asks no second check.
    let set_g4 = |pr: &mut Pr, word: GateWord| {
        if let Gates::Words(words) = &mut pr.gates {
            words[3] = word;
        }
        pr.design_head = Some(head.to_owned());
    };
    let read = match outcome {
        CheckOutcome::Verdict(DesignVerdict::Pass) => {
            set_g4(pr, GateWord::Ok);
            pr.design_rows = None;
            pr.design_against = None;
            if let Some(compared) = compared {
                item.add_line(now, compared.line());
            }
            item.add_line(now, design_check::passed(head));
            true
        }
        CheckOutcome::Verdict(DesignVerdict::Differs(rows)) => {
            set_g4(pr, GateWord::Differs);
            pr.design_rows = Some(rows.clone());
            pr.design_against = compared.as_ref().map(Compared::fix_note);
            // Issue #138: before the differs line, which `differences` must follow.
            if let Some(compared) = compared {
                item.add_line(now, compared.line());
            }
            item.add_line(now, design_check::differs(head));
            // Issue #137: the differs line stays as the rules match it; this one says what.
            item.add_line(now, design_check::differences(rows));
            true
        }
        CheckOutcome::NoCopy => {
            set_g4(pr, GateWord::Na);
            pr.design_rows = None;
            pr.design_against = None;
            item.add_once(now, design_check::NO_LOCAL_COPY.to_owned(), None);
            true
        }
        CheckOutcome::Failed(reason) => {
            let line = design_check::failed(reason);
            item.next = Some(line.clone());
            item.add_line(now, line);
            false
        }
    };
    let work = read
        .then(|| Work::read_pr(id, repo, number))
        .into_iter()
        .collect();
    (next.items.get(id) != state.items.get(id)).then_some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The Item `id` while it follows PR #`number` (`in-review` on it); none else, so a write's
/// outcome for a PR it no longer follows is dropped.
fn following<'a>(state: &'a HudState, id: &ItemId, number: u32) -> Option<&'a Item> {
    state
        .items
        .get(id)
        .filter(|item| item.class.follows_a_pr())
        .filter(|item| item.pr.as_ref().is_some_and(|pr| pr.number == number))
}

/// What a [`Work::Resolve`] commits on Item `id` (Task 10), while it follows PR #`number`:
/// the line [`follow::resolved`] naming each thread GitHub resolved (never sent again),
/// [`follow::would_resolve`] for those the write guard held, [`follow::could_not_resolve`]
/// once per head and reason (since a `retry`), and the AI reviewer's line. A write that landed,
/// that the guard held, or a newly written refusal reads the PR again ([`Work::ReadPr`]): the
/// next step may need no change on the PR to fire, and [`follow::resolved_ids`] and
/// [`follow::resolve_refused`] read those lines, so the read goes on and cannot loop.
fn resolved(
    state: &HudState,
    id: &ItemId,
    number: u32,
    threads: &[(ThreadId, Result<WriteOutcome, String>)],
    ask_again: Option<&(AiReviewer, Result<WriteOutcome, String>)>,
    now: &Timestamp,
) -> Option<Patch> {
    let repo = following(state, id, number)?.repo_name()?;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let sent: Vec<ThreadId> = threads
        .iter()
        .filter(|(_, outcome)| *outcome == Ok(WriteOutcome::Sent))
        .map(|(thread, _)| thread.clone())
        .collect();
    let held: Vec<ThreadId> = threads
        .iter()
        .filter(|(_, outcome)| *outcome == Ok(WriteOutcome::Guarded))
        .map(|(thread, _)| thread.clone())
        .collect();
    if !sent.is_empty() {
        item.add_line(now, follow::resolved(&sent));
    }
    if !held.is_empty() {
        item.add_line(now, follow::would_resolve(&held));
    }
    let head12: String = item
        .pr
        .as_ref()
        .and_then(|pr| pr.head.as_deref())
        .unwrap_or_default()
        .chars()
        .take(12)
        .collect();
    let mut read_again = !sent.is_empty() || !held.is_empty();
    for (thread, outcome) in threads {
        if let Err(reason) = outcome {
            let line = follow::could_not_resolve(thread, &head12, reason);
            read_again |= follow::write_refused(item, now, line, follow::RETRY_RESOLVE);
        }
    }
    if let Some((reviewer, outcome)) = ask_again {
        match outcome {
            Ok(WriteOutcome::Sent) => {
                read_again = true;
                item.add_line(now, reviewer.asked_again());
            }
            Ok(WriteOutcome::Guarded) => item.add_line(now, reviewer.would_ask_again()),
            Err(why) => item.add_once(now, reviewer.not_asked_again(why), None),
        }
    }
    let work = read_again
        .then(|| Work::read_pr(id, repo, number))
        .into_iter()
        .collect();
    (next.items.get(id) != state.items.get(id)).then_some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// What a [`Work::RequestReviews`] commits on Item `id` (Task 10), while it follows PR
/// #`number`: per login [`follow::re_requested`] at `head` (never asked again on it),
/// [`follow::would_re_request`] under the write guard, or [`follow::could_not_re_request`]
/// once per head, login and reason (since a `retry`). A request that landed, that the guard
/// held, or a newly written refusal reads the PR again, as [`resolved`]: `follow`'s step reads
/// those lines, so the read goes on to the merge and cannot loop.
fn reviews_requested(
    state: &HudState,
    id: &ItemId,
    number: u32,
    logins: &[String],
    head: &str,
    outcome: &Result<WriteOutcome, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let repo = following(state, id, number)?.repo_name()?;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut read_again = outcome.is_ok();
    for login in logins {
        match outcome {
            Ok(WriteOutcome::Sent) => item.add_once(now, follow::re_requested(login, head), None),
            Ok(WriteOutcome::Guarded) => {
                item.add_once(now, follow::would_re_request(login, head), None);
            }
            Err(reason) => {
                let line = follow::could_not_re_request(login, head, reason);
                read_again |= follow::write_refused(item, now, line, follow::RETRY_RE_REQUEST);
            }
        }
    }
    let work = read_again
        .then(|| Work::read_pr(id, repo, number))
        .into_iter()
        .collect();
    (next.items.get(id) != state.items.get(id)).then_some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The delivery of a `fix:` message `text` to Item `id` (Task 9), its "fix sent" `line`
/// written with it. A Worker with work pending keeps it: nothing is sent nor written. A
/// `done` or `failed` Worker with a session gets it as the QA author's `none` is delivered
/// (its row stopped while it lives, then its session resumed with `text`, kept in
/// `worker.pending`; `working`, `delivered`, `next` `""`; a `failed` one its resume once
/// cleared and the line [`relay::resumed`], Ruling 2B-U12). With no session (or no
/// Worker) a new Worker starts on the PR's head branch ([`StartKind::Branch`], no doc; a
/// fork's branch names the fork, 3A-U4) under `restart_room`; with no room or start left the
/// Item's `next` is [`follow::FIX_WAITS_FOR_A_SLOT`], nothing is sent and no line written
/// (`dispatched` reads the PR again once a slot frees); another hold its own `next`: under its
/// repository's open trust `confirm` or reviewer `choice` (Ruling 3C-P14) "waits for your
/// answer", and [`released_reads`] reads the PR again at the hold's end.
///
/// Task 6d (spec §8.6): a session the ceiling card's "Try once" started is never resumed: its
/// fix starts a new session, on the fix round's cell (`worker::routes_committed`). A round past
/// its `limit` is the PR's one fix escalation: never a resume, a new session whose route waits
/// on that escalation ([`Route::fix_failed`], trigger [`Trigger::RoundLimit`], the reason the
/// limit's line), written only on a start made, so a held round leaves the route as it was and
/// the read once room frees takes it then.
fn send_fix(
    mut next: HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    facts: &PrFacts,
    (text, line, limit): (String, String, Option<&str>),
    ctx: &WorkContext<'_>,
) -> Option<(HudState, Vec<Work>)> {
    let now = ctx.wake.now;
    if ctx.write_guard {
        // Under the guard (U18) the fix is one "would send fix" line per head and fact, and
        // nothing else: no Worker resumes or starts, no "fix sent" line (the fix goes once
        // the guard lifts), `next` untouched. `follow::last_fix` reads the line as the fix
        // while guarded, so the read `followed` asks after it goes on to the later rules.
        let began_at = next.workspace.began_at();
        let item = next.items.get_mut(id)?;
        item.add_once(now, guard::would_send(&line), began_at);
        return Some((next, Vec::new()));
    }
    let name = WorkerName::of_item(next.items.get(id)?);
    let item = next.items.get_mut(id)?;
    // Work already pending on the Worker (a message's branch start a down dev server took
    // back) goes first: the fix waits, unwritten, so the next read sends it.
    if item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.pending.is_some())
    {
        return Some((next, Vec::new()));
    }
    // A session the ceiling card's "Try once" started is never resumed for a fix: the fix is a
    // new session on the fix round's cell (spec §8.6), so a "try once" runs once, in a later Run
    // too (the Worker's mark outlives the route's grant).
    let granted = item.worker.as_ref().is_some_and(|worker| worker.granted);
    let session = item
        .worker
        .as_ref()
        .filter(|worker| matches!(worker.state, WorkerState::Done | WorkerState::Failed))
        .filter(|_| !granted && limit.is_none())
        .and_then(|worker| worker.session_id.clone());
    // The old Worker's last message, for an escalated round's hand-over: the new Worker on the
    // branch replaces it.
    let last = item
        .worker
        .as_ref()
        .and_then(|worker| worker.last_message.clone());
    if let Some(session_id) = session {
        // The fix round's try starts its clock again (spec §8.9), and the Item shows the cell
        // the resumed session runs on, not the next start's: the cell it ran on, within the
        // bounds now (issue #108, `worker::resumed_tier_of`).
        let bounds = super::repo_settings::bounds_of(inbox, &item.repo);
        if let Some(route) = item.route.as_mut() {
            route.fix_resumed();
            item.tier = Some(routing::limit(route.ran_on(), &bounds));
        }
        let worker = item.worker.as_mut()?;
        let failed = worker.state == WorkerState::Failed;
        // The resume once again, as on a fresh start (Ruling 2B-U12), as a delivery does.
        worker.resumed &= !failed;
        worker.pending = Some(PendingWork::Resume {
            stop: worker.id.clone(),
            session_id,
            text,
            since: u64::try_from(now.epoch_millis()).ok(),
            rule: None,
            docs: Vec::new(),
        });
        worker.state = WorkerState::Working;
        worker.delivered = true;
        let work = pending_work(id, worker, false).into_iter().collect();
        item.next = Some(String::new());
        if let Some(name) = name.filter(|_| failed) {
            item.add_line(now, relay::resumed(&name));
        }
        item.add_line(now, line);
        return Some((next, work));
    }
    // A taken-over PR's new session is pinned as its take over's start is (Task 18b): the
    // executor's head check stops it before `--bg` on a branch the bot moved.
    let kind = StartKind::Branch {
        head: super::take_over::pinned_head(item),
        take_over: false,
        branch: facts.head_ref_name.clone(),
        text,
        doc: None,
        fork: facts
            .is_cross_repository
            .then(|| facts.head_repo.clone())
            .flatten(),
    };
    match start_on_branch(&next, inbox, id, kind, ctx) {
        Ok((mut started, work)) => {
            let item = started.items.get_mut(id)?;
            if let Some(limit) = limit {
                escalated_round(item, limit, last.as_deref().unwrap_or(limit), inbox);
            }
            item.next = Some(String::new());
            item.add_line(now, line);
            Some((started, work.into_iter().collect()))
        }
        Err(held) => {
            // A start or slot hold reads as the fix's own line; a port or a dev server keeps
            // the dispatch's. `held_fixes_again` reads each again once it frees.
            let waits = match held {
                Held::Machine(_) => follow::FIX_WAITS_FOR_A_SLOT.to_owned(),
                other => other.next(),
            };
            next.items.get_mut(id)?.next = Some(waits);
            Some((next, Vec::new()))
        }
    }
}

/// Whether `item`'s PR's one fix escalation is left under `bounds` (spec §8.6,
/// [`routing::fix_escalation`]): not spent on that PR, and a cell one ESCALATE step above the
/// one its last session ran on under the ceiling (for an Item whose Worker never ran, its
/// rated route's). False with no PR, or with no route and no rating (a Worker adopted with no
/// rating has no route, call 29).
fn fix_escalation_left(item: &Item, bounds: &routing::Bounds) -> bool {
    let Some(pr) = item.pr.as_ref().map(|pr| u64::from(pr.number)) else {
        return false;
    };
    let route = match (&item.route, &item.rating) {
        (Some(route), _) => Cow::Borrowed(route),
        (None, Some(rating)) => Cow::Owned(Route::new(rating.tier, bounds)),
        (None, None) => return false,
    };
    routing::fix_escalation(&route, pr, route.ran_on(), bounds).is_some()
}

/// The follow's `fix` on Item `id`'s open PR (`key`, its `facts`) sent ([`send_fix`]): its text
/// under the Worker's conflict way and its "fix sent" line; with `limit`, the round past that
/// limit, sent as the PR's one fix escalation. A fix the guard held reads the PR again.
fn fixed(
    next: HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, key): (&ItemId, PrKey),
    facts: &PrFacts,
    (fix, limit): (&Fix, Option<&str>),
    ctx: &WorkContext<'_>,
) -> Option<(HudState, Vec<Work>)> {
    // A conflict round's base is fetched first (Ruling R42), once per head: its read again
    // sends the round, whether the fetch landed or not (its line says which).
    if matches!(fix, Fix::Conflict)
        && !facts.base.is_empty()
        && !fix_round::base_fetched(next.items.get(id)?, &facts.base, &facts.head)
    {
        return Some((
            next,
            vec![Work::FetchBase {
                item: id.clone(),
                repo: key.repo,
                base: facts.base.clone(),
                head: facts.head.clone(),
            }],
        ));
    }
    // A checks round carries its GitHub Actions logs: the PR is read again with them first.
    if matches!(fix, Fix::Checks(_) | Fix::PrText { .. }) && !ctx.write_guard && facts.needs_logs()
    {
        return Some((
            next,
            vec![Work::ReadLogs {
                item: id.clone(),
                key,
            }],
        ));
    }
    let item = next.items.get(id)?;
    let way = follow::conflict_way(item, flow::of_item(&next, inbox, item).follow_settings());
    // A conflict round says whether its base fetch landed (Ruling R42); with no base read none
    // ran.
    let fetch = fix_round::base_fetch(item, &facts.base, &facts.head)
        .unwrap_or(fix_round::BaseFetch::NotFetched);
    let text = follow::fix_text(fix, key.number, facts, way, fetch);
    let line = follow::fix_sent_line(fix, &facts.head, facts.newest_review_at.as_ref());
    let lines = item.history.len();
    let round = OpenRound::of(fix, facts, &text, way);
    let (mut next, mut work) = send_fix(next, inbox, id, facts, (text, line, limit), ctx)?;
    // A round sent (its "fix sent" line written, P1 Task 11): listed on the PR, its key map and
    // lease kept until its end. A held or guarded fix is no round, nor is a PR text ask (issue
    // #32): its answer edits the PR, and no code changes.
    let item = next.items.get_mut(id)?;
    if !ctx.write_guard
        && !matches!(fix, Fix::PrText { .. })
        && item.history.len() != lines
        && let Some(pr) = item.pr.as_mut()
    {
        fix_round::add_round(
            pr,
            fix_round::cause_of(fix),
            fix_round::by_of(fix, facts),
            ctx.wake.now,
        );
        pr.open_round = Some(round);
        // Step 12's Run it covers this one round (P4 Task 4, Ruling R7).
        item.granted_steps
            .retain(|step| *step != BuiltInStep::Follow);
    }
    // A fix the guard held starts nothing whose `PR:` line would read the PR again.
    if ctx.write_guard && next.items.get(id)?.history.len() != lines {
        work.push(Work::ReadPr {
            item: id.clone(),
            key,
        });
    }
    Some((next, work))
}

/// The route of `item`, whose round past its `limit` starts now (spec §8.6): it waits on the
/// PR's one fix escalation ([`Route::fix_failed`], trigger [`Trigger::RoundLimit`], the
/// limit's line its reason, `last` the old Worker's last message), so the start's commit runs
/// it one ESCALATE step up and its landing spends it. A rated Item with no route gets one.
fn escalated_round(item: &mut Item, limit: &str, last: &str, inbox: &BTreeMap<InboxId, InboxDoc>) {
    let bounds = bounds_of(inbox, &item.repo);
    let Some(pr) = item.pr.as_ref().map(|pr| u64::from(pr.number)) else {
        return;
    };
    if item.route.is_none()
        && let Some(rated) = item.rating.as_ref().map(|rating| rating.tier)
    {
        item.route = Some(Route::new(rated, &bounds));
    }
    if let Some(route) = item.route.as_mut() {
        route.fix_failed(pr, Trigger::RoundLimit, limit, last, &bounds);
    }
}

/// What an open PR's `facts` write on its `item`: `pr.review` (GitHub's word as a string at
/// this boundary), G1 to G3 and `pr.wait` as [`hud_of_with`] gives them (the wait the user's
/// while step 12 is off, `basis.follow` false), G4 `na` for an Item with
/// no design (else as it stood: Task 11 writes it), `pr.head` and `pr.fork`; `next`
/// [`follow::PR_IS_A_DRAFT`] while a draft, cleared once it is not.
fn opened_read(item: &mut Item, (facts, basis): (&PrFacts, &PrBasis), now: &Timestamp) {
    pr_facts_read(item, (facts, basis), now);
    // The PR the publish opened is read: the follow's step (P1 Task 10).
    if item.step == Some(FlowStep::Publish) {
        enter_step(item, Some(FlowStep::Follow), now);
    }
    if facts.draft {
        item.next = Some(follow::PR_IS_A_DRAFT.to_owned());
    } else if item.next.as_deref() == Some(follow::PR_IS_A_DRAFT) {
        item.next = Some(String::new());
    }
}

/// The merge step of Item `id` after a read of its open PR at `head12` that took `work`
/// (spec §6.2 step 13): a MERGE? card asked on that head (answered or not) or a merge sent
/// enters it, while no Worker of the Item lives; a merge step with neither (a new head
/// dropped the card) goes back to the follow.
fn merge_step(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (head12, work): (&str, &[Work]),
    now: &Timestamp,
) {
    let sends = work.iter().any(|work| matches!(work, Work::Merge { .. }));
    let merging = pr_merge::asked_on(next, inbox, id, head12) || sends;
    let Some(item) = next.items.get_mut(id) else {
        return;
    };
    // Issue #154: a merge Jarvis sent is its own; one a read finds with none sent is not.
    if let Some(pr) = item.pr.as_mut().filter(|_| sends) {
        pr.merge_sent = true;
    }
    if merging && !has_live_worker(item) {
        enter_step(item, Some(FlowStep::Merge), now);
    } else if !merging && item.step == Some(FlowStep::Merge) {
        enter_step(item, Some(FlowStep::Follow), now);
    }
}

/// What an open PR's `facts` write on `item`'s `pr`, its `next` untouched ([`opened_read`]):
/// also its head branch, and a fork's name, which an escalation in a fix round starts on
/// (3B-U3).
fn pr_facts_read(item: &mut Item, (facts, basis): (&PrFacts, &PrBasis), now: &Timestamp) {
    let hud = hud_of_with(facts, basis);
    let designed = item
        .rating
        .as_ref()
        .is_some_and(|rating| rating.design != Design::None);
    let Some(pr) = item.pr.as_mut() else { return };
    let g4 = match &pr.gates {
        Gates::Words(words) if designed => words[3],
        Gates::Words(_) | Gates::Legacy(_) => GateWord::Na,
    };
    let [g1, g2, g3] = hud.gates;
    pr.review = facts
        .review
        .and_then(|review| serde_json::to_value(review).ok())
        .and_then(|word| word.as_str().map(str::to_owned));
    pr.gates = Gates::Words([g1, g2, g3, g4]);
    pr.wait = Some(hud.wait);
    pr.head = Some(facts.head_oid.clone());
    pr.fork = facts.is_cross_repository;
    pr.head_ref = Some(facts.head_ref_name.clone());
    pr.head_repo = facts
        .is_cross_repository
        .then(|| facts.head_repo.clone())
        .flatten();
    // Issue #154: each head the reads find, for the report's "Done by hand".
    by_hand::note_head(item, &facts.head, now);
}

/// The check of each Item whose On Hold writes the engine died in, at a resumed Board
/// commit: its `next` [`hold::PUTTING_ON_HOLD`], or that check in flight
/// ([`hold::HOLD_CHECKING`]: it died again). Nothing is sent on a guess: its issue is read
/// ([`Work::CheckHold`]), and [`hold_checked`] writes what landed and sends only the rest.
fn hold_checks(state: &mut HudState) -> Vec<Work> {
    let mut work = Vec::new();
    for (id, item) in &mut state.items {
        let lost = matches!(
            item.next.as_deref(),
            Some(hold::PUTTING_ON_HOLD | hold::HOLD_CHECKING)
        );
        let Some(key) = item.issue_key() else {
            continue;
        };
        if lost {
            item.next = Some(hold::HOLD_CHECKING.to_owned());
            work.push(Work::CheckHold {
                item: id.clone(),
                key,
            });
        }
    }
    work
}

/// What the check of Item `id`'s lost On Hold writes ([`Work::CheckHold`]) commits, while the
/// Item still waits on it (`next` [`hold::HOLD_CHECKING`]; else nothing). Read: a line for
/// each half that landed (`hold::write_found`), then the halves left sent
/// ([`Work::Hold`], `next` [`hold::PUTTING_ON_HOLD`]), or with none left `blocked` "On Hold
/// until …". Not read: the line "could not check its On Hold writes: <reason>" and `next`
/// [`hold::HOLD_INTERRUPTED`], which `retry` checks again; nothing sent.
fn hold_checked(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    found: &Result<HoldFound, String>,
    now: &Timestamp,
    guarded: bool,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if was.next.as_deref() != Some(hold::HOLD_CHECKING) {
        return None;
    }
    let key = was.issue_key()?;
    let yes = hold::hold_yes(state, inbox, id, was, guarded);
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut work = Vec::new();
    match (found, &yes) {
        (Ok(found), Some(yes)) => match hold::write_found(id, item, key, yes, found, now) {
            HoldAgain::Order(order) => {
                item.next = Some(hold::PUTTING_ON_HOLD.to_owned());
                work.push(Work::Hold(order));
            }
            HoldAgain::Check(_) | HoldAgain::Note(_) => {
                item.class = Class::Blocked;
                item.next = Some(hold::on_hold_until(&yes.waits_on(item)));
            }
        },
        (Err(reason), _) => {
            item.add_line(now, hold::could_not_check(reason));
            item.next = Some(hold::HOLD_INTERRUPTED.to_owned());
        }
        (Ok(_), None) => {
            item.add_line(
                now,
                hold::could_not_check("its On Hold proposal does not read"),
            );
            item.next = Some(hold::HOLD_INTERRUPTED.to_owned());
        }
    }
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// What the poll's read of what blocks an Item commits ([`blockers_read`] of its
/// [`WorkOutcome::Blockers`], under the write guard while `guarded`).
fn blockers_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    read: &WorkOutcome,
    now: &Timestamp,
    ends: (bool, &HudState),
) -> Option<Patch> {
    let WorkOutcome::Blockers {
        item,
        source,
        open,
        open_in,
        unreadable,
    } = read
    else {
        return None;
    };
    let found = open.as_ref().map(|open| Blockers {
        source: source.clone(),
        open: open.clone(),
        open_in: open_in.clone(),
        unreadable: unreadable.clone(),
    });
    blockers_read(
        state,
        inbox,
        item,
        found.as_ref().map_err(|why| why.as_str()),
        now,
        ends,
    )
}

/// What the poll's read of what blocks Item `id` commits ([`WorkOutcome::Blockers`]: what it
/// `found`, or why it did not read), on an Item not `done` or `skipped` (2C-U11; else
/// nothing): the reading line cleared; with blockers, the On Hold proposal asked
/// (`hold::proposal`, one `confirm` naming all, 2C-U3), which replaces an open one of the
/// Item, `next` "waits for your answer" and the line "blockers found: …"; with none, nothing
/// more; a `dependsOn` read that failed writes why, and the Item goes on (no number guessed,
/// Ruling 2C-P5). A Worker's `BLOCKED:` line (Task 10) is read only while its Worker still
/// waits on it (`blocked`: one a message resumed meanwhile asks nothing); a read of it that
/// failed writes why, and the line goes as a No to its proposal would ([`blocked_end`]: the
/// 2A path, whose escalation the write guard holds as a "would start" line while `guarded`,
/// U18), so the Worker is never left on a check nothing drives.
fn blockers_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    found: Result<&Blockers, &str>,
    now: &Timestamp,
    (guarded, whole): (bool, &HudState),
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if matches!(was.class, Class::Done | Class::Skipped) {
        return None;
    }
    let workers = found.map_or_else(|_| None, |found| Some(&found.source));
    let worker_line = matches!(workers, Some(BlockerSource::Worker(_)))
        || was
            .next
            .as_deref()
            .is_some_and(|next| hold::checking_reason(next).is_some());
    if worker_line
        && was
            .worker
            .as_ref()
            .is_some_and(|worker| worker.state != WorkerState::Blocked)
    {
        return None;
    }
    let mut next = state.clone();
    let mut asked = Vec::new();
    if let (Err(why), Some(reason)) = (found, was.next.as_deref().and_then(hold::checking_reason)) {
        let reason = hold::blocked_line(reason, &was.repo_name()?).reason;
        let item = next.items.get_mut(id)?;
        item.next = None;
        item.add_line(now, hold::could_not_read_blocker(why));
        let ended = blocked_end(
            state,
            inbox,
            id,
            &mut next,
            (Trigger::Blocked, &reason),
            now,
            (guarded, whole),
        );
        return Some(Patch {
            state: Some(next),
            ..ended
        });
    }
    let proposing = found.ok().filter(|blockers| !blockers.is_empty());
    if let Some(blockers) = &proposing {
        for old in hold::open_proposals(state, inbox, id) {
            next.questions.remove(&old);
        }
        let question = hold::proposal(was, id, blockers, now);
        let qid = ask(&mut next, &state.questions, inbox, id.as_str(), question)?;
        asked.push(qid);
    }
    let item = next.items.get_mut(id)?;
    if item.next.as_deref() == Some(hold::DEPENDS_READING)
        || item
            .next
            .as_deref()
            .is_some_and(|next| hold::checking_reason(next).is_some())
    {
        item.next = None;
    }
    match (found, &proposing) {
        (Err(reason), _) => item.add_line(now, hold::could_not_read_depends(reason)),
        (Ok(_), Some(blockers)) => {
            let keys: Vec<IssueKey> = blockers.open.iter().map(IssueRef::key).collect();
            let found = match (&blockers.open_in, keys.is_empty()) {
                (Some(repo), true) => format!("none with an issue; one opens in {repo}"),
                _ => hold::refs_text(&item.repo, &keys),
            };
            // Never over another step's line (a Research Item's comment read, 2C-U14): past
            // the gate the dispatch writes the open proposal's hold itself.
            if item.next.is_none() {
                item.next = Some(WAITS_FOR_ANSWER.to_owned());
            }
            item.add_line(now, hold::blockers_found(&found));
        }
        (Ok(_), None) => {}
    }
    Some(Patch {
        state: Some(next),
        asked,
        ..Patch::default()
    })
}

/// A FAIL of Item `id`'s own Worker (spec §8.6: its `BLOCKED: <reason>` once its On Hold
/// proposal's No, a No answered before for the same reason, or a blocker read that failed
/// passed it on; or no result after the one resume, `stalled`), written into `next`, the state
/// `state` became, with `trigger` and `reason`. Its last message is the one its `BLOCKED:` turn
/// left (`worker.lastMessage`), else the reason.
///
/// It blocks the Item with the reason, its Worker `failed` (its turn ended: nothing live is
/// left to follow, count or stop), with no step: right after the user's Deny
/// (`worker.blocked_after_deny`, Ruling 2B-U7), on a PR that takes no Worker's push now
/// (`commands::may_escalate`, read on `whole`, the whole workspace: a review item of another
/// batch may hold the PR), and for a Worker adopted with no rating (no route, call 29).
/// An Item with a PR takes its PR's one fix escalation (`Route::fix_failed`), else blocks.
/// Any other asks the route ([`Route::failed`]): one ESCALATE step under the ceiling is the
/// escalation (`commands::escalate` under `restart_room`, the Item's open `qa` Questions
/// dropped); at the ceiling, or once the Item's two escalations are spent, the Item is
/// `blocked` "<reason> (stopped at <cell>)", with no card past the ceiling (issue #108). Its
/// work and its routing line, on a patch with no state.
pub(super) fn blocked_end(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    next: &mut HudState,
    (trigger, reason): (Trigger, &str),
    now: &Timestamp,
    (guarded, whole): (bool, &HudState),
) -> Patch {
    let mut patch = Patch::default();
    let when = plan_rule_for(state, inbox, id);
    let HudState {
        items, questions, ..
    } = next;
    let Some(item) = items.get_mut(id) else {
        return patch;
    };
    let Some(worker) = item.worker.as_mut() else {
        return patch;
    };
    let after_deny = std::mem::take(&mut worker.blocked_after_deny);
    // Kept on the failed Worker until a new session lands (its `Started` builds a new one):
    // a `retry` after "Leave it blocked", or after a Deny's block, hands it over (review I2).
    let last = worker
        .last_message
        .clone()
        .unwrap_or_else(|| reason.to_owned());
    let bounds = bounds_of(inbox, &item.repo);
    if item.route.is_none()
        && let Some(rated) = item.rating.as_ref().map(|rating| rating.tier)
    {
        // A Worker adopted with a rating (a new Run's board step) runs on its rated cell.
        item.route = Some(Route::new(rated, &bounds));
    }
    // Another's PR under `showOnly` or `mergeOnly` takes no new Worker's push.
    // The whole workspace: a review item of another batch may hold the PR.
    let steps = !after_deny && may_escalate(whole, inbox, item);
    let pr = item.pr.as_ref().map(|pr| u64::from(pr.number));
    let step = match item.route.as_mut().filter(|_| steps) {
        None => None,
        Some(route) => match pr {
            Some(pr) => route
                .fix_failed(pr, trigger, reason, &last, &bounds)
                .map(FailStep::Escalate),
            None => Some(route.failed(trigger, reason, &last, &bounds)),
        },
    };
    match step {
        Some(FailStep::Escalate(_)) => {
            // The Worker that failed frees its own place and its escalation takes it back on
            // the same machine in this commit (the dispatch counts after it): no agents at once
            // is read here (issue #35: a batch has none of its own).
            let room = restart_room(state, inbox, id, guarded, &Places::NONE);
            patch.events.extend(held_line(id, item, room.as_ref(), now));
            patch.work = escalate(id, item, reason, room, inbox, now, when);
            // Under the guard nothing escalates: the Worker that asked its `qa` Question runs on.
            if !guarded {
                qa::drop_open_qa(state, inbox, id, item, questions, now);
            }
            return patch;
        }
        // Issue #108: at the ceiling the Item stops, with no card past it.
        Some(FailStep::Stopped) => {
            let at = item.route.as_ref().map(Route::ran_on);
            let line = at.map_or_else(
                || reason.to_owned(),
                |at| routing::stopped_at(reason, &CliAgent::Claude.tier_text(at)),
            );
            set_worker_state(item, WorkerState::Failed);
            item.class = Class::Blocked;
            item.next = Some(line);
        }
        None => {
            if let Some(route) = item.route.as_mut() {
                route.blocked_for(reason);
            }
            set_worker_state(item, WorkerState::Failed);
            item.class = Class::Blocked;
            item.next = Some(reason.to_owned());
        }
    }
    patch
}

/// What the On Hold writes ([`Work::Hold`]) commit on Item `id`: `hold::write_held`, by
/// its Yes'd proposal (`hold::hold_yes`): what the Item still waits on, or that the hold is
/// off.
fn held(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    writes: &HoldWrites,
    now: &Timestamp,
    guarded: bool,
) -> Option<Patch> {
    let yes = hold::hold_yes(state, inbox, id, state.items.get(id)?, guarded);
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let mut asked = Vec::new();
    // Its blockers closed before the writes and its Worker is held: asked to continue,
    // as when they close later (2C-U13).
    if hold::write_held(item, writes, yes.as_ref(), now) {
        let question = hold::continue_question(id, &item.n.to_string(), now);
        let qid = ask(&mut next, &state.questions, inbox, id.as_str(), question)?;
        asked.push(qid);
    }
    Some(Patch {
        state: Some(next),
        asked,
        ..Patch::default()
    })
}

/// What a dev server's check commits (Task 15). `Ok`: nothing of its own (the actor cleared
/// the repository's `down` fact, so the dispatch that follows starts its Items again). `Err`:
/// each start of the repository in flight (a live Worker with no id: its start was the one
/// that checked) loses its Worker (a message's branch Worker on an Item of any Class too, its
/// `next` the line: the message was taken, so the user sends it again), and each rated `todo`
/// Item of the repository gets the
/// history line "dev server did not start: <reason>", once while it waits on it; the
/// dispatch that follows holds them with that `next` (`PortFacts::down`, which the actor
/// wrote before this commit).
fn dev_served(
    state: &HudState,
    repo: &RepoName,
    outcome: &Result<u16, String>,
    now: &Timestamp,
) -> Patch {
    let mut next = state.clone();
    let Err(reason) = outcome else {
        // The Items whose plan waited on it wait for the plan again.
        for item in next.items.values_mut() {
            if item.repo.as_str() == repo.as_str()
                && item.next.as_deref().is_some_and(qa::waits_for_server)
            {
                item.next = Some(relay::WAITS_FOR_QA_PLAN.to_owned());
            }
        }
        return Patch {
            work: qa_after_serve(state, repo),
            state: (next != *state).then_some(next),
            ..Patch::default()
        };
    };
    let line = format!("{DEV_SERVER_DOWN}{reason}");
    let plan_line = qa::plan_waits_for_server(reason);
    for item in next.items.values_mut() {
        if item.repo.as_str() != repo.as_str() {
            continue;
        }
        // An Agent runs no dev server (2C-U8): its start, in flight or not, is not the one
        // that checked, and it waits on no server.
        if item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.role.is_some())
        {
            continue;
        }
        // A Worker that waits for its QA plan: the author waits for the server (final
        // review I1), and the Item says so once while it waits.
        if waits_for_the_plan(item) {
            if !item.next.as_deref().is_some_and(qa::waits_for_server) {
                item.next = Some(plan_line.clone());
                item.add_line(now, plan_line.clone());
            }
            continue;
        }
        let in_flight = item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.state.is_live() && worker.id.is_none());
        // A start in flight outside the dispatch (a message's Worker on an in-review Item's
        // branch) is taken back too, whatever its Class: nothing else would release it.
        if in_flight && item.class != Class::Todo {
            take_back_start(item);
            item.next = Some(line.clone());
            item.add_line(now, line.clone());
            continue;
        }
        if item.class != Class::Todo || item.tier.is_none() {
            continue;
        }
        if has_live_worker(item) && !in_flight {
            continue;
        }
        if in_flight {
            item.worker = None;
        }
        if !item
            .next
            .as_deref()
            .is_some_and(|next| next.starts_with(DEV_SERVER_DOWN))
        {
            item.add_line(now, line.clone());
        }
    }
    Patch {
        state: (next != *state).then_some(next),
        ..Patch::default()
    }
}

/// Takes back `item`'s start in flight (a live Worker with no id), at a down dev server
/// ([`dev_served`]) or a Stop ([`stopped`]): a message's branch start keeps its start, the
/// Worker `failed` (no slot held): the message was taken, and the dispatch starts it again
/// once it may. An Item with a PR keeps a Worker, `failed`, so the carry keeps the PR (Bug
/// A). Any other Item loses its Worker, and its port with it.
pub(super) fn take_back_start(item: &mut Item) {
    match item.worker.as_mut() {
        Some(worker) if branch_start_of(worker).is_some() || item.pr.is_some() => {
            worker.state = WorkerState::Failed;
            // The start's `--bg` may have run (Ruling R9).
            worker.start_unconfirmed = true;
            // Issue #128: a `failed` Worker is the HUD's BLOCKED, which always says why.
            if item.next.as_deref().unwrap_or_default().is_empty() {
                item.next = Some(START_TAKEN_BACK.to_owned());
            }
        }
        _ => item.worker = None,
    }
}

/// The `next` of an Item whose Worker's start was taken back before it ran, its Worker kept
/// `failed` ([`take_back_start`], issue #128): the HUD's BLOCKED names it.
pub(super) const START_TAKEN_BACK: &str =
    "its Worker's start was taken back before it ran: Retry or a message starts it again";

/// The branch start a message asked that `worker` keeps while its dev server is down
/// ([`dev_served`]): its pending [`StartKind::Branch`].
pub(super) fn branch_start_of(worker: &Worker) -> Option<&StartKind> {
    match &worker.pending {
        Some(PendingWork::Restart {
            start: kind @ StartKind::Branch { .. },
            ..
        }) => Some(kind),
        _ => None,
    }
}

/// The QA author's call of each Item of `repo` whose Worker waits at its `QA:` line for the
/// plan (`blocked`, [`relay::WAITS_FOR_QA_PLAN`]): its dev server is up now, so the plan's
/// URL leads somewhere (spec §2). The line's URL and commit are its history's
/// ([`qa::qa_line_of`]). An author already running for the same Item and commit is the Run's
/// to keep to one (`work/qa.rs`).
fn qa_after_serve(state: &HudState, repo: &RepoName) -> Vec<Work> {
    state
        .items
        .iter()
        .filter(|(_, item)| item.repo.as_str() == repo.as_str() && waits_for_the_plan(item))
        .filter_map(|(id, item)| {
            let (url, sha) = qa::qa_line_of(item)?;
            Some(item_qa(id, url, sha))
        })
        .collect()
}

/// The work a `QA: <url> @ <sha>` line of Item `id` asks (at the line, and at a `retry` of
/// its failed author): the dev servers' check ([`Work::Serve`], Ruling 2A-P23: the whole
/// repository's and those of the Parts its change at `sha` touches, issue #7) and, with no
/// dev server or a URL `n/a`, the author at once ([`Work::Qa`]). With one, the plan's URL
/// must lead somewhere (spec §2): its check's `Ok` asks the author ([`dev_served`]). None
/// for a repository name that is none.
pub(super) fn qa_asks(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    url: String,
    sha: String,
) -> Option<Vec<Work>> {
    let mut work = vec![Work::Serve {
        repo: item.repo_name()?,
        host: item.machine().cloned(),
        parts: qa_parts(state, inbox, item, &sha),
    }];
    if url == NO_URL || !runs_a_dev_server(state, inbox, item, &sha) {
        work.push(item_qa(id, url, sha));
    }
    Some(work)
}

/// The Checks step of Item `id` (`item`, in the commit's state; `state` the state before it)
/// for the agent's commit `sha`, its result line written (P1 Task 9, spec §6.2 step 8): the
/// Worker `blocked` (its turn ended, the session kept for a fix round). A Setup with no Check
/// (`checks::has_checks`) writes [`checks::NO_CHECKS_SET`] and goes on at once, as does a
/// commit whose checks passed before (a `READY:` after the QA of that commit); else the Item
/// is at [`FlowStep::Checks`], `next` `checks::running`, and the work is one
/// [`Work::RunChecks`]. Under the write guard too: the commands write nothing outside the
/// worktree. On ([`checks_go_on`]): the QA, the publish, or the PR's follow.
fn checks_begin(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &mut Item,
    sha: &str,
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    set_worker_state(item, WorkerState::Blocked);
    // Step 8's verdict (P4 Task 3): switched off, or its Run when does not hold: the history
    // says why, once, and the flow goes on.
    // Its change is read for this commit only (fix round 1, I2): another commit's paths make
    // a paths rule depend on the change, and the Checks run.
    let checks = flow::step_verdict(
        state,
        inbox,
        (Some(id), item),
        BuiltInStep::Checks,
        Some(sha),
    );
    if let Some(why) = checks.skipped() {
        skipped_once(item, BuiltInStep::Checks, why, now);
        return checks_go_on(state, inbox, id, item, sha, (guarded, now));
    }
    let setup = setup_of(state, inbox, item.repo.as_str());
    if !checks::has_checks(&setup) {
        // Once per commit: not again at the `QA:` end at the commit a `READY:` named.
        if !checks::seen_before(item, sha) {
            item.add_line(now, checks::NO_CHECKS_SET.to_owned());
        }
        return checks_go_on(state, inbox, id, item, sha, (guarded, now));
    }
    if checks::passed_at(item, sha) {
        return checks_go_on(state, inbox, id, item, sha, (guarded, now));
    }
    enter_step(item, Some(FlowStep::Checks), now);
    item.next = Some(checks::running(sha));
    // One spelling of the commit (its 12-character form) from here on, as a reconcile's.
    vec![Work::RunChecks {
        item: id.clone(),
        sha: worker::sha12(sha).to_owned(),
        round: u8::try_from(checks::fails_in_a_row(item)).unwrap_or(u8::MAX),
    }]
}

/// The line `skipped <step>: <why>` on `item`, once in its history, for a skip the user chose
/// (a switch, a Run when, "Plan first"; `SkipWhy::is_a_choice`): today's reasons keep their
/// own ways (no dev server is silent, no reviewer has its line).
pub(super) fn skipped_once(item: &mut Item, step: BuiltInStep, why: &SkipWhy, now: &Timestamp) {
    if why.is_a_choice() {
        item.add_once(now, flow::skipped_line(step, why), None);
    }
}

/// What comes after Item `id`'s (`item`'s) checks passed at `sha`, or after a Setup with none
/// (spec §6.2: step 8, then 9, then 10; Ruling R28):
///
/// - the Review step when it is not done at `sha` ([`review_begin`]), then, once it passed:
/// - an Item with a PR (a fix round's `FIXED:`, P1 Task 11): the push of `sha` onto the PR's
///   branch ([`publish_begin`]), then its replies and the round's end ([`answers_begin`]);
/// - an Item in its QA (`checks::qa_serving`) whose newest `QA:` line is at `sha`: today's QA
///   path, at [`FlowStep::Qa`], `next` [`relay::WAITS_FOR_QA_PLAN`] and the work of
///   [`qa_asks`] at that line's commit (under the write guard `next` [`guard::QA_HELD`], no
///   work);
/// - an Item whose QA was asked at `sha` (`READY:` after `qa: pass` or `qa: none`), or one
///   whose repository runs no dev server for QA ([`runs_a_dev_server`], spec §5.5), and a
///   cherry-pick's: the publish ([`publish_begin`]: at [`FlowStep::Publish`], `next` `pushes
///   the branch`, one [`Work::Push`] of `sha`); one whose Worker has no port or no session the
///   same, after the line "QA skipped: <reason>";
/// - else the QA's serve ([`qa_serve`]): the same session is asked to serve `sha`.
fn checks_go_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &mut Item,
    sha: &str,
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    // The Review step (P2 Task 7) comes first, on a PR's fix round's commit too.
    if let Some(work) = review_begin(state, inbox, id, item, sha, (guarded, now)) {
        return work;
    }
    // A fix round's commit on a PR (P1 Task 11): the engine pushes it, then answers.
    if item.pr.is_some() {
        return publish_begin(id, item, sha, now);
    }
    let served = qa::qa_line_of(item)
        .filter(|(_, at)| checks::qa_serving(item) && checks::same_commit(at, sha));
    if let Some((url, at)) = served {
        enter_step(item, Some(FlowStep::Qa), now);
        if guarded {
            item.next = Some(guard::QA_HELD.to_owned());
            return Vec::new();
        }
        item.next = Some(relay::WAITS_FOR_QA_PLAN.to_owned());
        return qa_asks(state, inbox, id, item, url, at).unwrap_or_default();
    }
    // A cherry-pick's Worker serves no QA: its change was tested on the merged PR. Step 10's
    // verdict (P4 Task 3): no dev server goes on silently, as before; switched off, or a Run
    // when that does not hold, says why, once.
    let cherry_pick = item.cherry_pick_of.is_some();
    let qa = flow::step_verdict(state, inbox, (Some(id), item), BuiltInStep::Qa, Some(sha));
    if let Some(why) = qa.skipped()
        && !cherry_pick
    {
        skipped_once(item, BuiltInStep::Qa, why, now);
    }
    // Issue #77: whether the change needs manual QA, judged before any QA work (the serve, the
    // fixed port's wait, the author): no manual QA waits for the user's decision card.
    let gate = if !cherry_pick && !checks::qa_at(item, sha) && qa.skipped().is_none() {
        qa_need::gate(item, sha, now)
    } else {
        qa_need::Gate::Skips
    };
    if gate == qa_need::Gate::Waits {
        return Vec::new();
    }
    if gate == qa_need::Gate::Runs {
        let port = item.worker.as_ref().and_then(|worker| worker.port);
        let skipped = match port {
            Some(port) => {
                // Issue #83: with a fixed QA port the Item waits for its turn on it, which this
                // commit's dispatch gives it at once when the port is free over the whole
                // workspace (`qa_port_turns`).
                let setup = setup_of(state, inbox, item.repo.as_str());
                if let Some(line) = qa_port::unused_port_line(&setup) {
                    item.add_once(now, line, None);
                }
                if let Some(fixed) = qa_port::fixed_port(&setup) {
                    enter_step(item, Some(FlowStep::Qa), now);
                    item.next = Some(qa_port::waits_next(fixed, None));
                    item.add_line(now, qa_port::wait_line(fixed, sha));
                    return Vec::new();
                }
                let by_engine = qa_port::engine_serves(state, inbox, item, sha);
                match qa_serve(
                    id,
                    item,
                    sha,
                    (port, &setup.server_env.value, by_engine),
                    (guarded, now),
                ) {
                    Some(work) => return work,
                    None => "the Worker has no session",
                }
            }
            None => "the Worker has no port",
        };
        item.add_line(now, format!("{}{skipped}", checks::QA_SKIPPED));
    }
    // The own steps before the PR (P4 Task 5), then the publish.
    own_steps::go_on_at(
        state,
        inbox,
        (id, item),
        OwnPoint::BeforePr,
        Some(sha),
        (guarded, now),
    )
}

/// The publish of Item `id` (`item`; user-flow step 11, P1 Task 10) of its Worker's commit
/// `sha` (the checks passed on it): at [`FlowStep::Publish`], `next` [`publish::PUSHES`], one
/// [`Work::Push`] onto the Item's own branch (`publish::own_branch`, Ruling R41), or a fix
/// round's onto its PR's head branch (blocked while that is not known); the Worker stays `blocked` (its turn ended, its session
/// kept) until the PR is open. Under the write guard too: the Run reads the branch and pushes
/// nothing ([`PushOutcome::Guarded`]).
pub(super) fn publish_begin(id: &ItemId, item: &mut Item, sha: &str, now: &Timestamp) -> Vec<Work> {
    enter_step(item, Some(FlowStep::Publish), now);
    // A fix round's push goes onto the PR's head branch, a conflict round's with a lease on the
    // head it was sent at (P1 Task 11). A fork's branch is not `origin`'s: the engine pushes
    // there never, so the round blocks (the user pushes it, or `retry` once it is the repo's).
    if let Some(pr) = item.pr.as_ref() {
        let onto = pr.head_ref.clone().filter(|branch| !branch.is_empty());
        // A taken-over PR's branch is the bot's: each push leases on the head Jarvis last knew
        // (Review desk Task 18b), whatever the round's own way.
        let expect = super::take_over::pinned_head(item)
            .or_else(|| pr.open_round.as_ref().and_then(|round| round.lease.clone()));
        let fork = pr.fork.then(|| {
            pr.head_repo
                .as_ref()
                .map_or_else(|| "a fork".to_owned(), |repo| format!("the fork {repo}"))
        });
        let number = pr.number;
        if let Some(fork) = fork {
            publish_block(
                item,
                &publish::push_did_not_run(&format!(
                    "PR #{number}'s branch is in {fork}, which the engine does not push to"
                )),
                now,
            );
            return Vec::new();
        }
        let Some(onto) = onto else {
            publish_block(
                item,
                &publish::push_did_not_run(&format!("PR #{number}'s head branch is not known")),
                now,
            );
            return Vec::new();
        };
        item.next = Some(publish::PUSHES.to_owned());
        return vec![Work::Push {
            item: id.clone(),
            sha: worker::sha12(sha).to_owned(),
            expect,
            onto,
        }];
    }
    // Ruling R41: a first publish goes onto the Item's own branch, whatever branch the
    // worktree's `HEAD` names (an agent on `main` must never push there); a resumed PR's branch
    // when the Item resumes one (Ruling R44), so the open step takes that PR.
    let Some(onto) = publish::publish_branch(item, &publish::publish_flow(item)) else {
        publish_block(
            item,
            &publish::push_did_not_run("the Item's Worker has no name for its branch"),
            now,
        );
        return Vec::new();
    };
    item.next = Some(publish::PUSHES.to_owned());
    vec![Work::Push {
        item: id.clone(),
        sha: worker::sha12(sha).to_owned(),
        expect: None,
        onto,
    }]
}

/// What a [`Work::Push`] of Item `id` came to (P1 Task 10); none when the Item no longer pushes
/// (`next` is not [`publish::PUSHES`]: a skip, a stop, a second outcome), so a late push
/// changes nothing.
///
/// - `Pushed`: the line "pushed <branch> at <head12>", `next` [`publish::opening`], and the
///   [`Work::OpenPr`] of [`open_pr_work`].
/// - `Guarded`: the line "would push <branch>" (once per Run), then the same open, whose writes
///   the client's guard holds.
/// - `Refused` of a first push (no PR) of the Item's own branch (`publish::own_branch`, Ruling
///   R40) for the branch's other commits (`publish::other_commits`, P2 Task 9): the line "the branch <b> on GitHub has other
///   commits: <reason>", `next` still [`publish::PUSHES`], and one [`Work::ReadBranch`]
///   ([`branch_read`] goes on).
/// - `NoCommits` (issue #90): done without a PR, or blocked, by its Worker's report
///   ([`no_commits`]).
/// - `Refused`, `NotRun` and `Moved`: blocked ([`publish_block`]) with "push refused: <git's
///   reason>", "push did not run: <reason>" or "HEAD moved since the checks: <head12>, not
///   <sha12>": no fix round and no escalation; `retry` publishes again.
fn pushed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    outcome: &PushOutcome,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let was = state.items.get(id)?;
    if was.next.as_deref() != Some(publish::PUSHES) {
        return None;
    }
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let branch = match outcome {
        PushOutcome::Pushed {
            branch,
            head,
            committed_on,
            template,
        } => {
            item.add_line(now, publish::pushed_line(branch, head));
            // Issue #88: the PR's open, and a later edit of its text, fit its body to the
            // template the pushed commit holds.
            if item.pr.is_none() {
                item.pr_template = template.as_deref().map(pr_template::outline);
            }
            if let Some(own) = committed_on {
                item.add_line(now, publish::committed_on_line(own, branch));
            }
            if let Some(pr) = item.pr.as_mut() {
                fix_round::pushed(pr, head);
            }
            super::take_over::pushed(item, head);
            branch
        }
        PushOutcome::Guarded { branch } => {
            item.add_once(now, publish::would_push(branch), began_at);
            branch
        }
        _ => return Some(not_pushed((state, next), id, outcome, ctx)),
    };
    // A fix round's push (P1 Task 11): its replies, then its end; no second PR. Under the write
    // guard each reply is a "would reply" line and the round waits, its replies kept, so a
    // `retry` once the guard is off pushes and posts them.
    if item.pr.is_some() {
        if matches!(outcome, PushOutcome::Guarded { .. }) {
            let places: Vec<String> = item
                .pr
                .as_ref()
                .filter(|_| !flow::taken_over(item))
                .and_then(|pr| pr.open_round.as_ref())
                .map(|round| {
                    round
                        .replies
                        .iter()
                        .map(|reply| reply.thread.place.clone())
                        .collect()
                })
                .unwrap_or_default();
            for place in places {
                item.add_once(now, fix_round::would_reply(&place), began_at);
            }
            item.next = Some(publish::FIX_ROUND_HELD.to_owned());
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        let work = answers_begin(id, item, now);
        return Some(Patch {
            state: Some(next),
            work,
            ..Patch::default()
        });
    }
    // Issue #32: the PR's title against the repository's title rule before it opens.
    let work = pr_title_asks(state, inbox, (id, item), outcome, now).unwrap_or_else(|| {
        item.next = Some(publish::opening(branch));
        open_pr_work(state, inbox, id, item, branch)
            .map(shots_pending)
            .into_iter()
            .collect()
    });
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The push of Item `id` that pushed nothing ([`pushed`]'s `Refused`, `NotRun`, `Moved` and
/// `NoCommits`), on `next`, the state the result is applied to (`state` before it).
fn not_pushed(
    (state, mut next): (&HudState, HudState),
    id: &ItemId,
    outcome: &PushOutcome,
    ctx: &WorkContext<'_>,
) -> Patch {
    let now = ctx.wake.now;
    let Some(item) = next.items.get_mut(id) else {
        return Patch {
            state: Some(next),
            ..Patch::default()
        };
    };
    let work = match outcome {
        PushOutcome::Refused { branch, reason } => {
            // A first push the branch's other commits refused reads that branch first (P2
            // Task 9): an earlier try's branch asks, an open PR of it blocks (Ruling R38).
            // Only the Item's own engine-made branch is "an earlier try" (Ruling R40).
            if item.pr.is_none()
                && publish::other_commits(reason)
                && publish::own_branch(item).as_deref() == Some(branch.as_str())
                && let Some(repo) = item.repo_name()
            {
                item.add_line(now, publish::other_commits_line(branch, reason));
                vec![Work::ReadBranch {
                    item: id.clone(),
                    repo,
                    branch: branch.clone(),
                }]
            } else if super::take_over::lease_refused(item, reason) {
                let stop = super::commands::stop_live(id, item);
                super::take_over::dropped(item, super::take_over::HEAD_MOVED_NOT_PUSHED, now);
                stop.into_iter().collect()
            } else if item.pr.is_some() && pr_branch::has_new_commits(reason) {
                pr_branch_moved(id, item, (branch, reason), now)
            } else {
                publish_block(item, &publish::push_refused(reason), now);
                Vec::new()
            }
        }
        PushOutcome::NotRun(reason) => {
            publish_block(item, &publish::push_did_not_run(reason), now);
            Vec::new()
        }
        PushOutcome::Moved { head, sha } => {
            publish_block(item, &publish::head_moved(head, sha), now);
            Vec::new()
        }
        PushOutcome::NoCommits { branch } => no_commits((state, &mut next), id, branch, ctx),
        PushOutcome::Pushed { .. } | PushOutcome::Guarded { .. } => Vec::new(),
    };
    Patch {
        state: Some(next),
        work,
        ..Patch::default()
    }
}

/// Issue #128: the push of Item `id`'s (`item`'s) PR fix onto its PR branch `branch` that git
/// refused for the branch's new commits (`reason`). The first time in this round or since a
/// `retry` ([`pr_branch::merged_once`]): the line [`pr_branch::new_commits_line`], `next`
/// [`pr_branch::FETCHES_THE_PR_BRANCH`] and one [`Work::FetchBase`] of that branch at the
/// pushed commit ([`pr_branch_fetched`] goes on). Again: blocked
/// [`pr_branch::refused_again`]; `retry` publishes again.
fn pr_branch_moved(
    id: &ItemId,
    item: &mut Item,
    (branch, reason): (&str, &str),
    now: &Timestamp,
) -> Vec<Work> {
    let sha = checks::result_sha_of(item);
    let (Some(repo), Some(sha), false) =
        (item.repo_name(), sha, pr_branch::merged_once(item, branch))
    else {
        publish_block(item, &pr_branch::refused_again(branch, reason), now);
        return Vec::new();
    };
    item.add_line(now, pr_branch::new_commits_line(branch, reason));
    item.next = Some(pr_branch::FETCHES_THE_PR_BRANCH.to_owned());
    vec![Work::FetchBase {
        item: id.clone(),
        repo,
        base: branch.to_owned(),
        head: worker::sha12(&sha).to_owned(),
    }]
}

/// Issue #128: what the fetch of Item `id`'s PR branch `branch` ([`pr_branch_moved`]) came to;
/// none unless the Item still waits for it (`next` [`pr_branch::FETCHES_THE_PR_BRANCH`]).
/// Fetched: the Worker's session resumed with [`pr_branch::merge_text`], the line
/// [`pr_branch::merge_sent`], the open round's lease dropped (the merge is a fast-forward of the
/// remote head, so the push again is a plain one) and its replies kept; its `FIXED:` runs the
/// Checks, then the push. Not fetched, or no session to resume: blocked
/// [`pr_branch::not_fetched`].
fn pr_branch_fetched(
    state: &HudState,
    id: &ItemId,
    branch: &str,
    outcome: &Result<(), String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if was.next.as_deref() != Some(pr_branch::FETCHES_THE_PR_BRANCH) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let work = match outcome {
        Ok(()) => {
            if let Some(round) = item.pr.as_mut().and_then(|pr| pr.open_round.as_mut()) {
                round.lease = None;
            }
            if let Some(work) = resume_for_checks(id, item, pr_branch::merge_text(branch), now) {
                item.add_line(now, pr_branch::merge_sent(branch));
                work
            } else {
                let reason = "the Worker has no session to resume";
                publish_block(item, &pr_branch::not_fetched(branch, reason), now);
                Vec::new()
            }
        }
        Err(reason) => {
            publish_block(item, &pr_branch::not_fetched(branch, reason), now);
            Vec::new()
        }
    };
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// Item `id`'s branch `branch` has no commit beyond the default branch (issue #90). Its
/// Worker's report decides whether the Item expected code (`worker::NoCodeReport`, the one
/// source: the flow is a code flow for an epic that only files issues, and a plan is absent on
/// most Items):
///
/// - a first publish whose Worker reported a result that is not code ends the Item `done`
///   without a PR: the line and `next` "done without a PR: <why>", a line "wrote <what>" per
///   write and "ticked <task>" per task box, the report kept (`Item.noCode`, its batch's report
///   row lists the writes), the rating marked `noCode`, and its worktrees cleaned up as after a
///   merge (its Worker's and its Agents', [`merge_clean_up`]);
/// - else it expected code and has none: blocked, "no commits on <branch>: …", which a `retry`
///   publishes again ([`publish::is_publish_block`]).
///
/// The write guard never gets here: a guarded push reads no commit (`PushOutcome::Guarded`).
fn no_commits(
    (state, next): (&HudState, &mut HudState),
    id: &ItemId,
    branch: &str,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    let now = ctx.wake.now;
    let began_at = next.workspace.began_at();
    let Some(item) = next.items.get_mut(id) else {
        return Vec::new();
    };
    let report = item
        .worker
        .as_ref()
        .and_then(|worker| worker.pr_text.as_deref())
        .and_then(worker::NoCodeReport::read)
        .filter(|_| item.pr.is_none());
    let Some(report) = report else {
        publish_block(item, &publish::no_commits(branch), now);
        return Vec::new();
    };
    let done = publish::done_without_pr(&report.why);
    item.add_line(now, done.clone());
    for write in &report.writes {
        item.add_line(now, publish::wrote_line(write));
    }
    for task in &report.ticked {
        item.add_line(now, publish::ticked_line(task));
    }
    item.retried_steps
        .retain(|step| *step != BuiltInStep::Publish);
    set_worker_state(item, WorkerState::Done);
    if let Some(route) = item.route.as_mut() {
        route.moved_on();
    }
    if let Some(rating) = item.rating.as_mut() {
        rating.no_code = true;
    }
    item.class = Class::Done;
    item.next = Some(done);
    item.no_code = Some(report);
    // Its own Worker's worktree too, judged against the clone's `HEAD` as an Item with no PR
    // is (`clean_up_work`), and its Agents': as after a merge.
    merge_clean_up(state, id, item, began_at, ctx)
}

/// What a [`Work::ReadBranch`] of Item `id`'s `branch` came to (P2 Task 9); none when the
/// Item no longer pushes (`next` is not [`publish::PUSHES`], or it has a PR now), so a late
/// read changes nothing.
///
/// - The repository's default branch: blocked "push refused: <git's reason>" as before (Ruling
///   R40).
/// - An open PR of the branch: blocked [`publish::has_an_open_pr`] (Ruling R38): no PR the
///   engine did not open is taken; `retry` publishes again.
/// - No open PR, and the user's newest answer on the Item's branch card (`branch-<item>-<k>`)
///   said Yes to this branch at this head ([`publish::yes_for`]): the push again onto that
///   branch with a lease on that head's full oid (`--force-with-lease=<b>:<oid>`); a branch that
///   moved since refuses with `stale info` and asks again. With no commit the checks passed on,
///   blocked [`publish::no_checked_commit`].
/// - No open PR otherwise: the branch card ([`publish::branch_card`], the line "asked: …", an
///   open card of the Item replaced), `next` [`WAITS_FOR_ANSWER`].
/// - Gone, or not read: blocked ([`publish::branch_gone`], [`publish::branch_unread`]);
///   `retry` publishes again.
fn branch_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    branch: &str,
    read: &Result<Option<RemoteBranch>, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if was.next.as_deref() != Some(publish::PUSHES) || was.pr.is_some() {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let remote = match read {
        Ok(Some(remote)) => remote,
        Ok(None) => {
            publish_block(item, &publish::branch_gone(branch), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        Err(reason) => {
            publish_block(item, &publish::branch_unread(branch, reason), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
    };
    let blocked = if remote.default {
        let reason = publish::other_commits_reason(item, branch)
            .unwrap_or("[rejected] (non-fast-forward)")
            .to_owned();
        Some(publish::push_refused(&reason))
    } else {
        remote
            .open_pr
            .map(|number| publish::has_an_open_pr(branch, number))
    };
    if let Some(reason) = blocked {
        publish_block(item, &reason, now);
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    let answered = branch_cards(state, inbox, id);
    if publish::yes_for(answered, branch, &remote.oid) {
        // Ruling R45: a Yes replaces only the Item's own branch.
        if publish::own_branch(item).as_deref() != Some(branch) {
            publish_block(item, &publish::not_own(branch), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        let Some(sha) = checks::result_sha_of(item) else {
            publish_block(item, &publish::no_checked_commit(), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        };
        return Some(Patch {
            state: Some(next),
            work: vec![Work::Push {
                item: id.clone(),
                sha: worker::sha12(&sha).to_owned(),
                expect: Some(remote.oid.clone()),
                onto: branch.to_owned(),
            }],
            ..Patch::default()
        });
    }
    let question = publish::branch_card(id, branch, remote, now);
    item.add_line(now, asked_line(&question));
    item.next = Some(WAITS_FOR_ANSWER.to_owned());
    // One card per Item: an open one of an earlier read is replaced.
    next.questions.retain(|qid, asked| {
        !(publish::is_branch_card(qid, asked)
            && asked.item() == Some(id)
            && !hold::answered(qid, asked, inbox))
    });
    let qid = ask(
        &mut next,
        &state.questions,
        inbox,
        &publish::branch_card_prefix(id),
        question,
    )?;
    Some(Patch {
        state: Some(next),
        asked: vec![qid],
        ..Patch::default()
    })
}

/// Item `id`'s answered branch cards in `state`, each with the user's Yes or No.
fn branch_cards<'a>(
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    id: &'a ItemId,
) -> impl Iterator<Item = (&'a Question, YesNo)> + 'a {
    state
        .questions
        .iter()
        .filter(move |(qid, asked)| publish::is_branch_card(qid, asked) && asked.item() == Some(id))
        .filter_map(move |(qid, asked)| {
            let (_, doc) = taken_answer_doc(qid, asked, inbox)?;
            let InboxDoc::Answer { answer, .. } = doc else {
                return None;
            };
            Some((asked, YesNo::read(answer)?))
        })
}

/// The user's answer `yes` on Item `id`'s branch card (`branch-<item>-<k>`, P2 Task 9), which
/// asked about `branch`; none when the Item no longer waits on it (a skip, a newer push).
///
/// - Yes: `next` [`publish::PUSHES`] and the branch read again ([`Work::ReadBranch`]): its
///   outcome pushes with a lease on the head the card named, or asks again on a new one. Under
///   the write guard the line "would replace the branch <b>" and the publish again
///   ([`publish_begin`]), whose push the guard holds.
/// - No: blocked "push refused: an old branch <b> is on GitHub"; `retry` publishes again.
pub(super) fn branch_card_answered(
    state: &HudState,
    id: &ItemId,
    branch: &str,
    yes: bool,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let was = state.items.get(id)?;
    if was.next.as_deref() != Some(WAITS_FOR_ANSWER)
        || was.pr.is_some()
        || was.step != Some(FlowStep::Publish)
    {
        return None;
    }
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    // Ruling R45: a Yes replaces only the Item's own branch.
    if yes && publish::own_branch(item).as_deref() != Some(branch) {
        publish_block(item, &publish::not_own(branch), now);
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    if !yes {
        publish_block(item, &publish::old_branch(branch), now);
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    if ctx.write_guard {
        let Some(sha) = checks::result_sha_of(item) else {
            publish_block(item, &publish::no_checked_commit(), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        };
        item.add_once(now, publish::would_replace(branch), began_at);
        let work = publish_begin(id, item, &sha, now);
        return Some(Patch {
            state: Some(next),
            work,
            ..Patch::default()
        });
    }
    item.next = Some(publish::PUSHES.to_owned());
    let repo = item.repo_name()?;
    Some(Patch {
        state: Some(next),
        work: vec![Work::ReadBranch {
            item: id.clone(),
            repo,
            branch: branch.to_owned(),
        }],
        ..Patch::default()
    })
}

/// What a [`Work::DeleteBranch`] of Item `id`'s merged head `branch` came to (P2 Task 9),
/// whatever its Class: its line ([`pr_merge::deletion_line`]) once, a refusal written again
/// only after a later attempt; never a block.
fn branch_deleted(
    state: &HudState,
    id: &ItemId,
    branch: &str,
    outcome: &Result<BranchDeletion, String>,
    now: &Timestamp,
    guarded: bool,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if pr_merge::delete_landed(was, branch, guarded) {
        return None;
    }
    let line = pr_merge::deletion_line(branch, outcome);
    if was.newest_line_is(&line) {
        return None;
    }
    let mut next = state.clone();
    next.items.get_mut(id)?.add_line(now, line);
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The delete of Item `id`'s merged PR's head branch (P2 Task 9,
/// [`pr_merge::head_to_delete`]) when no delete of it landed nor failed (a failed one is
/// `retry`'s); a "would delete" line counts only while `guarded`.
fn delete_head(id: &ItemId, item: &Item, guarded: bool) -> Option<Work> {
    let (branch, head) = pr_merge::head_to_delete(item)?;
    if pr_merge::delete_landed(item, branch, guarded)
        || pr_merge::delete_failed(item, branch, guarded)
    {
        return None;
    }
    Some(Work::DeleteBranch {
        item: id.clone(),
        repo: item.repo_name()?,
        branch: branch.to_owned(),
        head: head.to_owned(),
    })
}

/// What a [`Work::FetchBase`] of Item `id`'s PR base at `head` came to (P1 Task 11, Ruling
/// R42): its line once ("fetched origin/<base> @ <head12>", or "could not fetch origin/<base> @
/// <head12>: <reason>": the round goes anyway, the agent may hold a base fresh enough), and its
/// PR read again, whose conflict step then sends the round. None for an Item with no PR.
fn base_fetched(
    state: &HudState,
    id: &ItemId,
    (base, head): (&str, &str),
    outcome: &Result<(), String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    let number = was.pr.as_ref()?.number;
    let repo = was.repo_name()?;
    if fix_round::base_fetched(was, base, head) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    item.add_line(
        now,
        match outcome {
            Ok(()) => fix_round::fetched(base, head),
            Err(reason) => fix_round::could_not_fetch(base, head, reason),
        },
    );
    let mut work = vec![Work::read_pr(id, repo.clone(), number)];
    // The flow file after the publish's base fetch (D18, Ruling R31): read only when that base
    // is the default branch, which the work side knows.
    if outcome.is_ok() {
        work.push(file_card::read_work(&next, &repo, Some(base.to_owned())));
    }
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The answers of Item `id`'s (`item`'s) fix round once its push landed (P1 Task 11, spec step
/// 12): one [`Work::Reply`] per reply of its open round, `next` [`fix_round::ANSWERS`]; with
/// none, the round's end ([`round_ends`]).
fn answers_begin(id: &ItemId, item: &mut Item, now: &Timestamp) -> Vec<Work> {
    let replies = reply_work(id, item);
    if replies.is_empty() {
        return round_ends(id, item, now);
    }
    item.next = Some(fix_round::ANSWERS.to_owned());
    replies
}

/// One [`Work::Reply`] per reply of `item`'s open round; none on a taken-over PR, whose
/// threads are its author's and reviewers', never answered by Jarvis (Review desk Task 18b).
fn reply_work(id: &ItemId, item: &Item) -> Vec<Work> {
    if flow::taken_over(item) {
        return Vec::new();
    }
    item.pr
        .as_ref()
        .and_then(|pr| pr.open_round.as_ref())
        .map(|round| {
            round
                .replies
                .iter()
                .map(|reply| Work::Reply {
                    item: id.clone(),
                    thread: ThreadId::new(reply.thread.id.clone()),
                    body: fix_round::posted_body(&reply.body),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The end of Item `id`'s (`item`'s) fix round on its PR #<n>, its push and replies landed (P1
/// Task 11): its open round gone, the Worker `done`, the Item `in-review` (`cherry-pick` for a
/// cherry-pick's) at [`FlowStep::Follow`], `next` `""`, the line "fix round ended: PR #<n>";
/// each person whose thread got a reply asked to review again ([`Work::RequestReviews`], at the
/// pushed head), then the PR read again.
fn round_ends(id: &ItemId, item: &mut Item, now: &Timestamp) -> Vec<Work> {
    let Some(pr) = item.pr.as_mut() else {
        return Vec::new();
    };
    let number = pr.number;
    let round = pr.open_round.take();
    let head = pr
        .rounds
        .iter()
        .rev()
        .find_map(|round| round.head.clone())
        .or_else(|| pr.head.clone())
        .unwrap_or_default();
    set_worker_state(item, WorkerState::Done);
    if let Some(route) = item.route.as_mut() {
        route.moved_on();
    }
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else {
        Class::InReview
    };
    enter_step(item, Some(FlowStep::Follow), now);
    item.next = Some(String::new());
    item.add_line(now, follow::fix_round_ended(number));
    let Some(repo) = item.repo_name() else {
        return Vec::new();
    };
    let mut work = Vec::new();
    // A taken-over PR asks no reviewer again: a re-request is a write on the PR beside the push.
    let taken_over = flow::taken_over(item);
    if let Some(round) = round.filter(|round| !round.answered.is_empty() && !taken_over) {
        work.push(Work::RequestReviews {
            item: id.clone(),
            key: PrKey {
                repo: repo.clone(),
                number,
                item: id.clone(),
            },
            pr: PrNodeId::new(round.pr_id),
            head: worker::sha12(&head).to_owned(),
            reviewers: round
                .answered
                .into_iter()
                .map(|(login, node)| (login, ReviewerId::new(node)))
                .collect(),
        });
    }
    work.push(Work::read_pr(id, repo, number));
    work
}

/// What a [`Work::Reply`] on `thread` of Item `id` came to (P1 Task 11): none unless the Item
/// answers its threads ([`fix_round::ANSWERS`]) and a reply waits on `thread`, so a late or
/// second outcome changes nothing. The reply leaves the open round with its line (`replied on
/// <place>`, `would reply on <place>` under the guard, `could not reply on <place>: <reason>`,
/// never a block), in one commit, so a restart sends only the rest; once none is left, the
/// round's end ([`round_ends`]).
fn replied(
    state: &HudState,
    id: &ItemId,
    thread: &ThreadId,
    outcome: &Result<WriteOutcome, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    // A reply in flight across a reconcile (a host's reconnect) lands while its PR is read:
    // it is marked too, so the read sends it never again.
    if !fix_round::answering(was.next.as_deref()) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let round = item.pr.as_mut()?.open_round.as_mut()?;
    let asked = outcome.is_ok();
    let place = round.landed(thread.as_str(), asked)?;
    let left = round.replies.len();
    item.add_line(
        now,
        match outcome {
            Ok(WriteOutcome::Sent) => fix_round::replied(&place),
            Ok(WriteOutcome::Guarded) => fix_round::would_reply(&place),
            Err(reason) => fix_round::could_not_reply(&place, reason),
        },
    );
    let work = if left == 0 {
        round_ends(id, item, now)
    } else {
        Vec::new()
    };
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// An Item's `next` while the engine edits its PR's title and body (issue #32).
pub(crate) const EDITS_THE_PR: &str = "edits the PR's title and body";

/// The [`Work::OpenPr`] of Item `id` (`item`) for its pushed `branch`: the title and body of
/// its Worker's PR text (`publish::pr_text`, the Item's title without a `Title:` line), the
/// body closing its issue and holding its QA results (`publish::body_of`,
/// `publish::manual_qa`); an issue with unfinished work (`Item.unfinished`, issue #42) only
/// `Part of` it, with no card to move (the PR's open writes [`epic::stays_line`]); a
/// cherry-pick's onto its branch (`pr_merge::cherry_pick_branch_of`), closing nothing, with no
/// QA and no card to move; the Setup's footer line (`prFooter`, issue #130) last. None for
/// a repository name that is none.
fn open_pr_work(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    branch: &str,
) -> Option<Work> {
    let repo = item.repo_name()?;
    let cherry_pick = item.cherry_pick_of.is_some();
    let (title, body) = pr_title_and_body(state, inbox, id, item);
    let (link, qa, key, base) = if cherry_pick {
        let base = pr_merge::cherry_pick_branch_of(item).map(str::to_owned);
        (None, None, None, base)
    } else {
        let qa = publish::manual_qa(state, inbox, id);
        // Issue #42: an issue with unfinished work is only part of the PR, and its card stays.
        match item.unfinished {
            Some(_) => (item.n.int().map(IssueLink::PartOf), qa, None, None),
            None => (
                item.n.int().map(IssueLink::Closes),
                qa,
                item.issue_key(),
                None,
            ),
        }
    };
    // The Review step's findings that do not block (P2 Task 7): the PR's review notes.
    let review_setup = flow::of_item(state, inbox, item).review();
    let notes = item
        .review
        .as_ref()
        .filter(|record| record.status == ReviewStatus::Passed && !cherry_pick)
        .and_then(|record| review::review_notes(&record.notes(&review_setup), &item.notes_round));
    // The worker prompt promised the AI reviewer when the rating asks it (`worker::copilot_text`);
    // not while step 9 is skipped (its PR bot is a reviewer of the step: P4 Task 3, m1).
    let review_runs = flow::step_verdict(state, inbox, (Some(id), item), BuiltInStep::Review, None)
        .skipped()
        .is_none_or(|why| *why == SkipWhy::NoReviewer);
    let ai = item
        .rating
        .as_ref()
        .filter(|rating| rating.copilot && !cherry_pick && review_runs)
        .map(|_| AiReviewer::Copilot);
    // Issue #130: the Setup's footer line replaces the template's.
    let footer = setup_of(state, inbox, &item.repo).pr_footer.value;
    Some(Work::OpenPr {
        item: id.clone(),
        repo,
        key,
        branch: branch.to_owned(),
        base,
        title,
        body: publish::body_of(
            &body,
            link,
            (qa.as_deref(), notes.as_deref()),
            item.pr_template.as_ref(),
            footer.as_deref(),
        ),
        ai,
    })
}

/// The title and agent's body of Item `item`'s PR (issue #32): its Worker's PR text
/// (`publish::pr_text`), with no `Title:` line a conventional title of its flow and its title
/// (`publish::conventional_title`); the body before `publish::body_of` adds its links.
fn pr_title_and_body(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> (String, String) {
    let text = item
        .worker
        .as_ref()
        .and_then(|worker| worker.pr_text.as_deref());
    let (named, body) = publish::pr_text(text);
    let title = named.unwrap_or_else(|| {
        publish::conventional_title(&flow::of_item(state, inbox, item).id, &item.title)
    });
    // Issue #131: the QA run's screenshots are the "after" shots when the Worker named none.
    (title, publish::with_qa_shots(state, inbox, id, &body))
}

/// The PR title of Item `id` (`item`) before its PR opens, against its repository's title rule
/// (issue #32; the Setup's `prTitlePattern`): with no `Title:` line in its PR text the line
/// [`publish::no_title_line`] (once per Run); a title that breaks the rule asks the same
/// session for its PR text again (`publish::pr_text_message`, the line
/// [`publish::pr_text_asked`]) once per commit the checks passed on (`pushed`'s head), so its
/// `READY:` publishes again; under the write guard (no head pushed) the line
/// [`publish::would_ask_pr_text`] and the open goes on; asked once already (or with no session)
/// the line
/// [`publish::opens_with_misfit`] and the open goes on. A cherry-pick's PR has no rule. Some
/// work when the session was asked.
fn pr_title_asks(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    pushed: &PushOutcome,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    if item.cherry_pick_of.is_some() {
        return None;
    }
    let head = match pushed {
        PushOutcome::Pushed { head, .. } => Some(head.as_str()),
        _ => None,
    };
    let began_at = state.workspace.began_at();
    let (title, body) = pr_title_and_body(state, inbox, id, item);
    let text = item
        .worker
        .as_ref()
        .and_then(|worker| worker.pr_text.as_deref());
    if publish::pr_text(text).0.is_none() {
        item.add_once(now, publish::no_title_line(&title), began_at);
    }
    let setup = setup_of(state, inbox, &item.repo);
    let pattern = setup.pr_title_pattern.value.as_deref();
    // Issue #88: the body's headings against the template's, checked with the title (one
    // `pr-text:` message per commit); the open fits the body to the template whatever the
    // Worker answers. Issue #130: with the summary above the template and the Setup's footer
    // line.
    let misfits = publish::body_misfits(
        item.pr_template.as_ref(),
        setup.pr_footer.value.as_deref(),
        &body,
    );
    // Issue #131: a change that renders, and a PR text with no image, in a template with a
    // Screenshots section: the same one ask.
    let why = publish::title_misfit(pattern, &title)
        .into_iter()
        .chain(misfits)
        .chain(publish::screenshot_misfit(item, &body, head))
        .collect::<Vec<_>>()
        .join("; ");
    if why.is_empty() {
        return None;
    }
    let Some(head) = head else {
        item.add_once(now, publish::would_ask_pr_text(&why), began_at);
        return None;
    };
    if !publish::pr_text_asked_at(item, head)
        && let Some(work) =
            resume_for_checks(id, item, publish::pr_text_message(&why, pattern), now)
    {
        item.add_line(now, publish::pr_text_asked(head, &why));
        return Some(work);
    }
    item.add_once(now, publish::opens_with_misfit(&why), began_at);
    None
}

/// The line of Item `id`'s card that stays at its in-progress word when its PR opens (issue
/// #42, [`epic::stays_line`]): its issue's work is unfinished and its Setup moves cards; none
/// for a cherry-pick's PR (it moves no card), and none with no Board words (no card moves).
fn card_stays(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<String> {
    let item = state.items.get(id)?;
    let unfinished = item.unfinished.as_ref()?;
    let setup = setup_of(state, inbox, &item.repo);
    (item.cherry_pick_of.is_none() && setup.moves_cards())
        .then(|| epic::stays_line(&setup.status_words().in_progress, unfinished))
}

/// The logins a PR's open asked to review, and what came of it.
type AskedReviewers = (Vec<String>, Result<WriteOutcome, String>);

/// The AI reviewer a PR's open asked, and what came of it.
type AskedAi = (AiReviewer, Result<WriteOutcome, String>);

/// A card's move to a Status word, and what came of it.
type CardMove = (String, HoldOutcome);

/// What a PR's open wrote beside the open itself ([`pr_opened`]): the reviewers asked, the AI
/// reviewer, the card's move or the line of a card that stays (issue #42), the user added to the
/// PR's assignees and the PR added to its issue's project (issue #32).
#[derive(Clone, Copy)]
struct OpenWrites<'a> {
    reviewers: Option<&'a AskedReviewers>,
    ai: Option<&'a AskedAi>,
    moved: Option<&'a CardMove>,
    stays: Option<&'a str>,
    assigned: Option<&'a Result<WriteOutcome, String>>,
    project: Option<&'a Result<WriteOutcome, String>>,
}

impl OpenWrites<'_> {
    /// The lines of PR #`number`'s writes, in order: the reviewers asked, the AI reviewer, the
    /// card's move or the line of a card that stays, the assignee and the project.
    fn lines(&self, number: u32) -> Vec<String> {
        let said = |outcome: &Result<WriteOutcome, String>,
                    sent: String,
                    held: String,
                    refused: &dyn Fn(&str) -> String| match outcome {
            Ok(WriteOutcome::Sent) => sent,
            Ok(WriteOutcome::Guarded) => held,
            Err(reason) => refused(reason),
        };
        let mut lines = Vec::new();
        if let Some((logins, outcome)) = self.reviewers {
            lines.push(said(
                outcome,
                publish::requested_line(logins),
                publish::would_request(logins),
                &|reason| publish::could_not_request(logins, reason),
            ));
        }
        if let Some((reviewer, outcome)) = self.ai {
            lines.push(said(
                outcome,
                reviewer.asked(),
                reviewer.would_ask(),
                &|reason| reviewer.not_asked(reason),
            ));
        }
        lines.extend(self.moved.map(|(word, outcome)| move_line(word, outcome)));
        lines.extend(self.stays.map(str::to_owned));
        if let Some(outcome) = self.assigned {
            lines.push(said(
                outcome,
                publish::assigned_line(number),
                publish::WOULD_ASSIGN.to_owned(),
                &|reason| publish::could_not_assign(number, reason),
            ));
        }
        if let Some(outcome) = self.project {
            lines.push(said(
                outcome,
                publish::added_to_project(number),
                publish::WOULD_ADD_TO_PROJECT.to_owned(),
                &|reason| publish::could_not_add_to_project(number, reason),
            ));
        }
        lines
    }

    /// The "would …" lines of the writes the guard held with the open, in the same order.
    fn held_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        lines.extend(
            self.reviewers
                .map(|(logins, _)| publish::would_request(logins)),
        );
        lines.extend(self.ai.map(|(reviewer, _)| reviewer.would_ask()));
        lines.extend(self.moved.map(|(word, outcome)| move_line(word, outcome)));
        lines.extend(self.stays.map(str::to_owned));
        lines.extend(self.assigned.map(|_| publish::WOULD_ASSIGN.to_owned()));
        lines.extend(
            self.project
                .map(|_| publish::WOULD_ADD_TO_PROJECT.to_owned()),
        );
        lines
    }
}

/// What a [`Work::EditPr`] of Item `id`'s PR (`key`) with `title` came to (issue #32): the line
/// [`publish::edited_line`], [`publish::would_edit`] under the guard, or
/// [`publish::could_not_edit`] (never a block: the PR waits on the user), `next` `""` when it
/// was [`EDITS_THE_PR`] (issue #115: an edit beside the checks leaves theirs), and the PR read
/// again. None when the Item no longer follows that PR.
fn pr_edited(
    state: &HudState,
    id: &ItemId,
    key: &PrKey,
    title: &str,
    outcome: &Result<WriteOutcome, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if was.pr.as_ref().map(|pr| pr.number) != Some(key.number) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    item.add_line(
        now,
        match outcome {
            Ok(WriteOutcome::Sent) => publish::edited_line(key.number, title),
            Ok(WriteOutcome::Guarded) => publish::would_edit(key.number),
            Err(reason) => publish::could_not_edit(key.number, reason),
        },
    );
    // Issue #115: an edit beside a turn's checks leaves their `next` as it is.
    if item.next.as_deref() == Some(EDITS_THE_PR) {
        item.next = Some(String::new());
    }
    Some(Patch {
        state: Some(next),
        work: vec![Work::read_pr(id, key.repo.clone(), key.number)],
        ..Patch::default()
    })
}

/// What a [`Work::OpenPr`] of Item `id` for `branch` came to (P1 Task 10); none when the Item no
/// longer opens that PR (`publish::opening_branch`), so a late open changes nothing.
///
/// - Opened or found open (a restart after the create): the line "PR #<n> opened: <url>", the
///   reviewers' line and the card's line ([`move_line`]); the Worker `done`, the Item
///   `in-review` (`cherry-pick` for a cherry-pick's) with `pr` PR #<n> (no review, every gate
///   `na`), `next` `""`, the AI reviewer's line ("asked Copilot to review", or why not: never a
///   block), still at [`FlowStep::Publish`] until its PR is read
///   ([`Work::ReadPr`] at once).
/// - Held by the write guard: the lines "would open a PR for <branch>", "would request
///   <logins>" and "would move to <word>", once per Run, and `next` [`publish::PUBLISH_HELD`].
/// - Not opened (GitHub refused it for good; a limit is waited out first): blocked with "PR not
///   opened: <reason>" ([`publish_block`]).
///
/// A card that stays (`stays`, [`card_stays`]: its issue's work is unfinished, issue #42) gets
/// its line where a move's would be.
fn pr_opened(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    branch: &str,
    opened: &Result<PrOpening, String>,
    writes: &OpenWrites<'_>,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if publish::opening_branch(was) != Some(branch) {
        return None;
    }
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let (number, line) = match opened {
        Ok(PrOpening::Created { number, url } | PrOpening::Found { number, url }) => {
            // The publish passed: If it fails' spent Retry of it ends (P4 Task 4).
            item.retried_steps
                .retain(|step| *step != BuiltInStep::Publish);
            (*number, publish::opened_line(*number, url))
        }
        Ok(PrOpening::Guarded) => {
            item.add_once(now, publish::would_open(branch), began_at);
            for line in writes.held_lines() {
                item.add_once(now, line, began_at);
            }
            item.next = Some(publish::PUBLISH_HELD.to_owned());
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        Err(reason) => {
            publish_block(item, &publish::not_opened(reason), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
    };
    item.add_line(now, line);
    for line in writes.lines(number) {
        item.add_line(now, line);
    }
    set_worker_state(item, WorkerState::Done);
    if let Some(route) = item.route.as_mut() {
        route.moved_on();
    }
    item.class = if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else {
        Class::InReview
    };
    item.next = Some(String::new());
    if item.pr.as_ref().is_none_or(|pr| pr.number != number) {
        item.pr = Some(Pr::opened(number));
    }
    let work = item
        .repo_name()
        .map(|repo| Work::read_pr(id, repo, number))
        .into_iter()
        .chain(opened_shots(state, inbox, (id, was), branch, number))
        .collect();
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The [`Work::OpenPr`] `work` with each screenshot marker of its body a plain line (issue
/// #131, [`shots::pending`]): the PR opens with no `shot:` link, and its images come with the
/// edit after their push ([`opened_shots`]).
fn shots_pending(work: Work) -> Work {
    match work {
        Work::OpenPr {
            item,
            repo,
            key,
            branch,
            base,
            title,
            body,
            ai,
        } => Work::OpenPr {
            item,
            repo,
            key,
            branch,
            base,
            title,
            body: shots::pending(&body),
            ai,
        },
        other => other,
    }
}

/// The push of the screenshots Item `id`'s (`item`'s) PR text names (issue #131), once its PR
/// #`number` of `branch` opened: one [`Work::PushShots`] of the title and body it opened with,
/// its markers as written; none when the body names no file to upload.
fn opened_shots(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &Item),
    branch: &str,
    number: u32,
) -> Option<Work> {
    let Work::OpenPr {
        repo, title, body, ..
    } = open_pr_work(state, inbox, id, item, branch)?
    else {
        return None;
    };
    (!shots::files(&body).is_empty()).then(|| Work::PushShots {
        item: id.clone(),
        key: PrKey {
            repo,
            number,
            item: id.clone(),
        },
        head: branch.to_owned(),
        qa: qa_named_by(state, inbox, id, &body),
        title,
        body,
    })
}

/// The QA run's screenshots of Item `id` that `body` names with a marker (issue #131).
fn qa_named_by(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    body: &str,
) -> Vec<shots::QaShot> {
    let mut qa = publish::qa_shots(state, inbox, id);
    qa.retain(|shot| body.contains(&format!("(shot:{})", shot.file)));
    qa
}

/// What a [`Work::PushShots`] of Item `id`'s PR (`key`) came to (issue #131): the line
/// [`shots::line`], and the [`Work::EditPr`] of `title` and `body` with each pushed marker an
/// image and each other a plain line ([`shots::rewritten`]: never a `shot:` link, under the
/// guard and after a failed push too). None when the Item no longer follows that PR.
fn shots_pushed(
    state: &HudState,
    id: &ItemId,
    (key, head): (&PrKey, &str),
    (title, body): (&str, &str),
    outcome: &shots::ShotsOutcome,
    now: &Timestamp,
) -> Option<Patch> {
    let was = state.items.get(id)?;
    if was.pr.as_ref().map(|pr| pr.number) != Some(key.number) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    item.add_line(
        now,
        shots::line(key.number, shots::files(body).len(), outcome),
    );
    Some(Patch {
        state: Some(next),
        work: vec![Work::EditPr {
            item: id.clone(),
            key: key.clone(),
            head: head.to_owned(),
            title: title.to_owned(),
            body: shots::rewritten(body, &key.repo, key.number, outcome),
        }],
        ..Patch::default()
    })
}

/// `item` blocked in its publish with `reason` ([`step_block`]), still at
/// [`FlowStep::Publish`]; `retry` publishes again ([`publish::is_publish_block`]).
fn publish_block(item: &mut Item, reason: &str, now: &Timestamp) {
    step_block(item, reason, now);
}

/// `item` blocked in its Checks step or its publish with `reason` (its line too), one rule with
/// or without a PR (P1 Task 11, as [`blocked_end`] blocks): the Worker `failed` (it holds no
/// slot; its session stays), the Item `blocked`, so its PR is not followed meanwhile (a read
/// writes its facts only and keeps the reason, Ruling 3B-P11) and nothing merges a head whose
/// fix did not pass; `retry` runs the checks or the publish again and makes it `in-review` again.
fn step_block(item: &mut Item, reason: &str, now: &Timestamp) {
    set_worker_state(item, WorkerState::Failed);
    item.class = Class::Blocked;
    item.next = Some(reason.to_owned());
    item.add_line(now, reason.to_owned());
}

/// The QA's serve after the checks passed at `sha` (Ruling R28; bounded resources, Task 11):
/// on `port` (its Worker's, or the fixed QA port, issue #83) with the Setup's server
/// environment values `env`, the Item at [`FlowStep::Qa`]. None when the Worker has no session
/// (the QA's answer goes to it) or no name.
///
/// - `by_engine` (`qa_port::engine_serves`: its dev server's command names its port): the
///   engine starts the QA server itself ([`Work::ServeQa`] in the Item's worktree); no message
///   goes to the session. The line "QA server starts at <sha12>" (`checks::qa_server_line`),
///   `next` [`relay::WAITS_FOR_QA_PLAN`] (the HUD's WORKING · QA PLAN); the server's
///   [`WorkOutcome::QaServed`] then writes its `QA:` line ([`qa_served`]). Under the write
///   guard the line "would start the QA server at <sha12>".
/// - Else (ruling R15: a command with no port word, whose port the engine cannot set) the
///   session is resumed with `checks::qa_serve_text` and the values filled with the port
///   (`qa_port::env_sentence`), the line "qa-serve sent at <sha12>"; its `QA:` end then leads
///   to the QA. Under the write guard the line "would send qa-serve at <sha12>".
///
/// Under the write guard `next` is [`checks::HELD_BY_THE_GUARD`] and no work goes (`retry` once
/// the guard is off runs the checks again).
fn qa_serve(
    id: &ItemId,
    item: &mut Item,
    sha: &str,
    (port, env, by_engine): (u16, &[qa_port::ServerEnvValue], bool),
    (guarded, now): (bool, &Timestamp),
) -> Option<Vec<Work>> {
    if guarded {
        enter_step(item, Some(FlowStep::Qa), now);
        item.next = Some(checks::HELD_BY_THE_GUARD.to_owned());
        let line = if by_engine {
            format!("would start the QA server at {}", worker::sha12(sha))
        } else {
            format!("would send {}", checks::qa_serve_line(sha))
        };
        item.add_line(now, line);
        return Some(Vec::new());
    }
    if !by_engine {
        let text = match qa_port::env_sentence(env, port) {
            Some(sentence) => format!("{} {sentence}", checks::qa_serve_text(sha, port)),
            None => checks::qa_serve_text(sha, port),
        };
        let work = resume_for_checks(id, item, text, now)?;
        item.add_line(now, checks::qa_serve_line(sha));
        enter_step(item, Some(FlowStep::Qa), now);
        return Some(work);
    }
    item.worker.as_ref()?.session_id.as_ref()?;
    let work = qa_port::serve_qa_work(id, item, sha, port, env)?;
    item.add_line(now, checks::qa_server_line(sha));
    enter_step(item, Some(FlowStep::Qa), now);
    // The HUD's WORKING · QA PLAN: Jarvis prepares the QA (its server, then the author).
    item.next = Some(relay::WAITS_FOR_QA_PLAN.to_owned());
    Some(vec![work])
}

/// The QA author's call for Item `id`'s own `QA: <url> @ <sha>` line.
fn item_qa(id: &ItemId, url: String, sha: String) -> Work {
    Work::Qa {
        item: id.clone(),
        url,
        sha,
        target: qa_port::QaFor::Item,
    }
}

/// The stop of Item `id`'s QA server (bounded resources, Task 11).
fn stop_qa(id: &ItemId) -> Work {
    Work::StopQa {
        item: id.clone(),
        target: qa_port::QaFor::Item,
    }
}

/// The QA card of Item `id` answered at the `QA:` line `at_qa` (its URL and commit): when the
/// engine runs its QA server, the line "QA answered at <sha12>" (`checks::qa_answered_line`,
/// ruling R19: the one fact that the Item no longer wants that server, `qa_port::holds_the_port`
/// and `checks::engine_qa_line` read it) and the server's stop. None otherwise.
fn answered_qa(
    id: &ItemId,
    item: &mut Item,
    at_qa: Option<(String, String)>,
    now: &Timestamp,
) -> Option<Work> {
    let (_, sha) = at_qa.filter(|_| checks::engine_serves_qa(item))?;
    item.add_line(now, checks::qa_answered_line(&sha));
    Some(stop_qa(id))
}

/// What a [`Work::ServeQa`] of Item `id` at `sha` came to (bounded resources, Task 11); none
/// when the Item no longer waits for that server (`checks::qa_server_starts_at`: a message, a
/// stop, a newer commit), so a late outcome changes nothing.
///
/// - `Ok(url)`: the line `QA: <url> @ <sha>`, the same line a Worker's `QA:` end writes, and on
///   from it as that end goes ([`to_checks_at`]: the checks passed at `sha`, so the QA's
///   dev servers' check and its author, [`qa_asks`]).
/// - `Err(reason)`: the way a Worker's `BLOCKED:` end of its QA serve goes ([`blocked_end`],
///   [`Trigger::Blocked`]): the line "blocked: the QA server did not start: <reason>", then the
///   escalation, or the block at the ceiling.
fn qa_served(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, sha): (&ItemId, &str),
    outcome: &Result<String, String>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let item = state.items.get(id)?;
    let waits = checks::qa_server_starts_at(item)
        .is_some_and(|at| checks::same_commit(at, sha) && has_live_worker(item));
    if !waits {
        return qa_served_again(state, inbox, (id, sha), outcome, now);
    }
    let mut next = state.clone();
    match outcome {
        Ok(url) => {
            let item = next.items.get_mut(id)?;
            item.add_line(now, format!("QA: {url} @ {sha}"));
            let work = to_checks_at(state, inbox, (id, item), sha, (ctx.write_guard, now));
            Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            })
        }
        Err(reason) => {
            let reason = checks::qa_server_failed(reason);
            let item = next.items.get_mut(id)?;
            item.add_line(now, format!("{}{reason}", hold::BLOCKED_LINE));
            let mut patch = blocked_end(
                state,
                inbox,
                id,
                &mut next,
                (Trigger::Blocked, &reason),
                now,
                (ctx.write_guard, ctx.workspace.unwrap_or(state)),
            );
            patch.state = Some(next);
            Some(patch)
        }
    }
}

/// What a [`Work::ServeQa`] of Item `id` at `sha` came to when its QA server already had its
/// `QA:` line (`checks::engine_qa_line` at `sha`; [`qa_server_again`]: an engine restart or a
/// helper's loss ended it, or the QA card's Restart the QA server), while the Item is still in
/// its QA. A quiet restore: no second `QA:` line and no author. `Err(reason)` writes the line
/// "the QA server did not start again: <reason>" (`checks::QA_SERVER_NOT_AGAIN`). A QA card
/// whose restart waited ([`qa_ready::after_restart`]) is checked again. None when nothing
/// changes: an `Ok` with no card to check, or an Item that left its QA.
fn qa_served_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, sha): (&ItemId, &str),
    outcome: &Result<String, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let item = state.items.get(id)?;
    let again = checks::engine_qa_line(item).is_some_and(|(_, at)| checks::same_commit(&at, sha))
        && in_its_qa(item);
    if !again {
        return None;
    }
    let mut next = state.clone();
    if let Err(reason) = outcome {
        next.items
            .get_mut(id)?
            .add_line(now, format!("{}{reason}", checks::QA_SERVER_NOT_AGAIN));
    }
    let work: Vec<Work> = qa_ready::after_restart(&mut next, inbox, id, now)
        .into_iter()
        .collect();
    (outcome.is_err() || !work.is_empty()).then(|| Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// Whether `item` is in its QA with its QA port held (`qa_port::qa_servers_wanted`).
fn in_its_qa(item: &Item) -> bool {
    item.step == Some(FlowStep::Qa) && qa_port::holds_the_port(item) && has_live_worker(item)
}

/// The start again of Item `id`'s QA server (bounded resources, Task 11), for a reconcile (an
/// engine restart or a helper's loss ended the servers it ran): an Item whose start ran
/// (`checks::qa_server_starts_at`) starts it again on its QA port (`qa_port::serve_port`), and
/// so does one in its QA whose server had its `QA:` line (`checks::engine_qa_line`), on that
/// line's port. None for any other Item, and for an Agent's.
fn qa_server_again(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> Option<Work> {
    // An Agent runs no dev server (2C-U8).
    let worker = item
        .worker
        .as_ref()
        .filter(|worker| worker.role.is_none())?;
    let setup = setup_of(state, inbox, item.repo.as_str());
    let worker_port = worker.port;
    let env = &setup.server_env.value;
    if let Some(sha) = checks::qa_server_starts_at(item) {
        let port = qa_port::serve_port(&setup, worker_port?);
        return qa_port::serve_qa_work(id, item, sha, port, env);
    }
    let (url, sha) = checks::engine_qa_line(item).filter(|_| in_its_qa(item))?;
    let port = qa_port::port_of_qa(&setup, &url, worker_port)?;
    qa_port::serve_qa_work(id, item, &sha, port, env)
}

/// The patch of a deep review's QA outcome (Task 17d): its state and work, none when stale.
fn deep_qa_patch(landed: Option<(HudState, Vec<Work>)>) -> Option<Patch> {
    landed.map(|(next, work)| Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// Issue #83: each Item of the view `next` that waits for a fixed QA port (`qa_port::turns`,
/// over the whole `workspace`): the one whose turn it is gets its QA server ([`qa_serve`] on
/// the fixed port, which the pause's router holds as it holds a step's next work); each other
/// one waits on, its `next` naming the Item that holds the port.
fn qa_port_turns(
    next: &mut HudState,
    (docs, workspace): (&BTreeMap<InboxId, InboxDoc>, Option<&HudState>),
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    let mut work = Vec::new();
    for (id, kind, port, sha, turn) in qa_port::turns((next, workspace), docs) {
        let Some(repo) = next.items.get(&id).map(|item| item.repo.clone()) else {
            continue;
        };
        let setup = setup_of(next, docs, repo.as_str());
        // Task 17d: a deep review's QA asks no Worker and writes no `next`.
        if kind == qa_port::QaKind::Deep {
            if let (qa_port::Turn::Serve, Some(item)) = (turn, next.items.get_mut(&id)) {
                work.extend(super::deep_review::qa::serve(
                    &id,
                    item,
                    port,
                    &setup.server_env.value,
                    now,
                ));
            }
            continue;
        }
        let by_engine = next
            .items
            .get(&id)
            .is_some_and(|item| qa_port::engine_serves(next, docs, item, &sha));
        let Some(item) = next.items.get_mut(&id) else {
            continue;
        };
        match turn {
            qa_port::Turn::Wait(waits) => {
                if item.next.as_deref() != Some(waits.as_str()) {
                    item.next = Some(waits);
                }
            }
            qa_port::Turn::Serve => {
                match qa_serve(
                    &id,
                    item,
                    &sha,
                    (port, &setup.server_env.value, by_engine),
                    (guarded, now),
                ) {
                    Some(served) => work.extend(served),
                    None => item.add_line(
                        now,
                        format!("{}the Worker has no session", checks::QA_SKIPPED),
                    ),
                }
            }
        }
    }
    work
}

/// What a [`Work::RunChecks`] of Item `id` at `sha` came to (P1 Task 9, §10 rule 6); none when
/// the Item no longer runs its checks at that commit (`checks::running_at`: a message resumed
/// its Worker, a skip, a newer end), so a late run changes nothing.
///
/// - `Passed`: the line "checks passed at <sha12>", then [`checks_go_on`].
/// - `Failed` and `Uncommitted`: the line "check failed: <command> (round <n>)" (`n` the fails
///   in a row, `checks::fails_in_a_row`), then [`checks_failed`].
/// - `NotRun(reason)`: blocked at once, no fix round ([`checks_block`], "checks did not run:
///   <reason>"): nothing the agent can fix (Review Focus 3).
fn checks_ran(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    sha: &str,
    (result, ignored, changed): (&ChecksResult, Option<&IgnoredRead>, Option<&[String]>),
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let item = state.items.get(id)?;
    let live = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.state.is_live());
    if !live || checks::running_at(item) != Some(worker::sha12(sha)) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    // What the agent left and what the engine's commands wrote (Ruling R46): the clean up
    // after the merge counts the agent's ignored files only.
    item.checked_ignored = WorkerName::of_item(item)
        .map(|name| IgnoredAtChecks::after(item.checked_ignored.as_ref(), &name, ignored));
    // The paths the change touches, which a later step's Run when reads (P4 Task 3); none
    // when the diff did not read, so such a step runs (a change is never let through
    // unchecked for a read that failed).
    item.changed_paths = changed.map(|paths| super::item::ChangedPaths {
        sha: worker::sha12(sha).to_owned(),
        paths: paths.to_vec(),
    });
    let (what, text) = match result {
        ChecksResult::Passed => {
            item.add_line(now, checks::passed_line(sha));
            // A pass ends If it fails' spent Retry of the step (P4 Task 4).
            item.retried_steps
                .retain(|step| *step != BuiltInStep::Checks);
            let work = checks_go_on(state, inbox, id, item, sha, (ctx.write_guard, now));
            return Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            });
        }
        ChecksResult::NotRun(reason) => {
            checks_block(item, &checks::did_not_run(reason), now);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        ChecksResult::Failed {
            command,
            code,
            tail,
        } => (
            command.as_str(),
            checks::fix_text(command, sha, *code, tail),
        ),
        ChecksResult::Uncommitted { head, dirty } => {
            (checks::UNCOMMITTED, checks::commit_text(head, sha, dirty))
        }
    };
    checks_failed(state, inbox, id, next, (what, text), ctx)
}

/// A fail of `what` (a command, or [`checks::UNCOMMITTED`]) on Item `id` in `next`, its fix
/// round's text `text` (§10 rule 6): the line "check failed: <what> (round <n>)" (`n` counted
/// in the current session, Ruling R27) and the text kept as the Worker's last message (an
/// escalation's hand-over note carries it). Rounds 1 to [`checks::FIX_ROUNDS`] resume the same
/// session with `text` ([`resume_for_checks`], the Item at [`FlowStep::FixRound`]); under the
/// write guard the line "would send fix: <that line>" and `next`
/// [`checks::HELD_BY_THE_GUARD`] instead, so the checks no longer run. A fail past them is
/// [`blocked_end`]'s, by the route's escalation state (trigger [`Trigger::RoundLimit`], the
/// reason "checks still fail: <what>"): an escalation when the Item has one left and the
/// ceiling allows it (its new session gets its own rounds), or the block,
/// which `retry` runs the checks again on. At most one escalation for the same failing checks
/// (Ruling R29, `checks::escalated_for_checks`): past the escalated session's rounds, the
/// block.
fn checks_failed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    mut next: HudState,
    (what, text): (&str, String),
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let item = next.items.get_mut(id)?;
    let round = checks::fails_in_a_row(item) + 1;
    let line = checks::failed_line(what, round);
    item.add_line(now, line.clone());
    if let Some(worker) = item.worker.as_mut() {
        worker.last_message = Some(text.clone());
    }
    let reason = checks::still_fail(what);
    // No longer at the checks: a second outcome of this run changes nothing.
    item.next = Some(reason.clone());
    // If it fails' own Retry ran the Checks once more (P4 Task 4): its first fail stops, no new
    // chain of fix rounds.
    if item.retried_steps.contains(&BuiltInStep::Checks) {
        checks_block(item, &reason, now);
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    if round <= checks::FIX_ROUNDS {
        if ctx.write_guard {
            item.next = Some(checks::HELD_BY_THE_GUARD.to_owned());
            item.add_line(
                now,
                guard::would_send(&format!("{}{line}", follow::FIX_SENT)),
            );
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        if let Some(work) = resume_for_checks(id, item, text, now) {
            enter_step(item, Some(FlowStep::FixRound), now);
            // On a PR, a Check's fail is a fix round of its own (Ruling R37: `by` the Check).
            if let Some(pr) = item.pr.as_mut() {
                fix_round::add_round(pr, RoundCause::Checks, Some(what.to_owned()), now);
            }
            return Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            });
        }
        // No session to resume (an adopted row with none): blocked, as after the rounds.
        checks_block(item, &reason, now);
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    // At most one escalation for the same failing checks (Ruling R29): the escalated
    // session's rounds spent, the Item blocks, and `retry` starts a fresh count.
    if checks::escalated_for_checks(item) {
        checks_block(item, &reason, now);
        return Some(Patch {
            state: Some(next),
            ..Patch::default()
        });
    }
    // The checks' one escalation (or the block at the ceiling or when none is left): the
    // session it starts counts its own rounds, and the next spent rounds block.
    item.add_line(now, checks::escalated_line(what));
    let mut patch = blocked_end(
        state,
        inbox,
        id,
        &mut next,
        (Trigger::RoundLimit, &reason),
        now,
        (ctx.write_guard, ctx.workspace.unwrap_or(state)),
    );
    patch.state = Some(next);
    Some(patch)
}

/// The agent's commit `sha` of Item `id` (`item`) on to its Checks: the own steps after
/// implement first on every agent commit, a PR's fix round's too (Ruling R14 of P4), not a
/// cherry-pick's (its change was checked on the merged PR), then [`checks_begin`]. The end of
/// a review dispute whose rulings were drops alone goes on so too (issue #31).
fn to_checks_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &mut Item),
    sha: &str,
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    if item.cherry_pick_of.is_none() {
        return own_steps::go_on_at(
            state,
            inbox,
            (id, item),
            OwnPoint::AfterImplement,
            Some(sha),
            (guarded, now),
        );
    }
    checks_begin(state, inbox, id, item, sha, (guarded, now))
}

/// A fix round's resume of `item`'s own Worker landed at `now` (its `Resumed`): its turn stamps
/// the landing (`FixTurn::landed_at`), so a repeated end past the grace is acted on.
fn fix_turn_landed(item: &mut Item, now: &Timestamp) {
    if let Some(turn) = item
        .worker
        .as_mut()
        .filter(|worker| worker.delivered)
        .and_then(|worker| worker.fix_turn.as_mut())
    {
        turn.landed_at = Some(now.clone());
    }
}

/// `item`'s (`id`'s) Worker's session resumed with `text` (its row stopped first, as a
/// delivery's), kept in `worker.pending`: the Worker `working` with `delivered`, its try's
/// clock started again from zero (spec §8.9), stopped until the resume lands (issue #136),
/// `next` `""`. None when the Worker has no session.
fn resume_for_checks(
    id: &ItemId,
    item: &mut Item,
    text: String,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    let session_id = item.worker.as_ref()?.session_id.clone()?;
    if let Some(route) = item.route.as_mut() {
        route.fix_resumed();
    }
    let worker = item.worker.as_mut()?;
    worker.pending = Some(PendingWork::Resume {
        stop: worker.id.clone(),
        session_id,
        text,
        since: u64::try_from(now.epoch_millis()).ok(),
        rule: None,
        docs: Vec::new(),
    });
    worker.state = WorkerState::Working;
    worker.delivered = true;
    // Its next ended turn is acted on once known to be new, though its text may repeat the last
    // (an end at the same commit, Review Focus 4).
    worker.fix_turn = Some(FixTurn::default());
    let work = pending_work(id, worker, false);
    item.next = Some(String::new());
    Some(work.into_iter().collect())
}

/// A Worker's `question` about a fact it can read (issue #79, [`worker_question::asks_a_fact`])
/// sent back to `item`'s (`id`'s) Worker with a `read:` message, the line
/// [`worker_question::sent_back_line`] written: no card. None (the card asks) for any other
/// question, for one asked right after a send-back, and for a Worker with no session.
fn send_back_fact(
    id: &ItemId,
    item: &mut Item,
    question: &str,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    if !worker_question::asks_a_fact(question) || worker_question::sent_back_last(item) {
        return None;
    }
    let work = resume_for_checks(id, item, worker_question::read_it_message(question), now)?;
    item.add_line(now, worker_question::sent_back_line(question));
    Some(work)
}

/// The new PR text of a commit's end `result` (`READY:`, `QA:` or `FIXED:`; the turn's last
/// text `text`) that edits `item`'s open PR (issue #115, [`publish::edited_pr_text`]).
fn new_pr_text(item: &Item, result: &WorkerResult, text: &str) -> Option<String> {
    matches!(
        result,
        WorkerResult::Ready { .. } | WorkerResult::Qa { .. } | WorkerResult::Fixed { .. }
    )
    .then(|| publish::edited_pr_text(item, text))
    .flatten()
}

/// A Worker's question (its `line`) sent back to it with no card: one about a fact it can read
/// ([`send_back_fact`], issue #79), else one about writing its PR ([`send_back_pr_write`],
/// issue #115: Jarvis writes it).
fn send_back(
    id: &ItemId,
    item: &mut Item,
    line: &worker_question::QuestionLine,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    let question = &line.text;
    send_back_fact(id, item, question, now).or_else(|| send_back_pr_write(id, item, question, now))
}

/// A Worker's `question` about writing its PR (issue #115,
/// [`worker_question::asks_a_pr_write`]) sent back to `item`'s (`id`'s) Worker with a `pr-edit:`
/// message, the line [`worker_question::pr_write_sent_back_line`] written: no card. None (the
/// card asks) for any other question, for one asked right after a send-back, and for a Worker
/// with no session.
fn send_back_pr_write(
    id: &ItemId,
    item: &mut Item,
    question: &str,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    if !worker_question::asks_a_pr_write(question) || worker_question::sent_back_last(item) {
        return None;
    }
    let work = resume_for_checks(id, item, worker_question::pr_write_message(), now)?;
    item.add_line(now, worker_question::pr_write_sent_back_line(question));
    Some(work)
}

/// `item` blocked by its checks with `reason` ([`step_block`]): one with a PR too is `blocked`,
/// its PR still read as a Run's block (a merge by hand still ends it, Ruling 3B-P11), as the
/// checks' escalation step blocks it ([`blocked_end`]; P1 Task 11 made the two one rule).
fn checks_block(item: &mut Item, reason: &str, now: &Timestamp) {
    step_block(item, reason, now);
}

/// The Review step of Item `id` (`item`, in the commit's state; `state` the state before it) at
/// the commit `sha` its checks passed on (user-flow spec §6.2 step 9, P2 Task 7); none when it
/// does not run there, and the Item goes on ([`checks_go_on`]):
///
/// - a cherry-pick's change (it was reviewed on the merged PR), and a commit whose review is
///   done ([`review::done_at`]: passed, or held while the guard is on) go on;
/// - a Setup with no reviewer the step runs (`ReviewSetup::runs`: the PR bots act in the
///   follow) writes [`review::NO_REVIEWERS_SET`] once per commit and goes on, the step skipped;
/// - under the write guard the line "would review <sha12> with <names>" and the step held
///   ([`ReviewStatus::Held`]), and the Item goes on: no reviewer call runs under the guard;
/// - an end at the commit whose blocking findings went back to the agent (a `FIXED:` or a
///   `READY:` with no change, Review Focus 4): one [`Work::RunReview`] with those findings
///   `known`, so the round counts and the next round or the block follows, never a wait;
/// - else the Item is at [`FlowStep::Review`], `next` `review::running`, and the work is one
///   [`Work::RunReview`].
fn review_begin(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &mut Item,
    sha: &str,
    (guarded, now): (bool, &Timestamp),
) -> Option<Vec<Work>> {
    if item.cherry_pick_of.is_some() || review::done_at(item, sha, guarded) {
        return None;
    }
    let sha12 = worker::sha12(sha).to_owned();
    let skipped = |status| ReviewRecord {
        sha: sha12.clone(),
        status,
        findings: Vec::new(),
        ran: Vec::new(),
        not_run: Vec::new(),
    };
    // Step 9's verdict (P4 Task 3): no reviewer set keeps today's line; switched off, or a
    // Run when that does not hold, says why, once.
    let verdict = flow::step_verdict(
        state,
        inbox,
        (Some(id), item),
        BuiltInStep::Review,
        Some(sha),
    );
    if let Some(why) = verdict.skipped() {
        if *why == SkipWhy::NoReviewer {
            item.add_line(now, review::NO_REVIEWERS_SET.to_owned());
        } else {
            skipped_once(item, BuiltInStep::Review, why, now);
        }
        item.review = Some(skipped(ReviewStatus::Passed));
        return None;
    }
    let reviewers = flow::of_item(state, inbox, item).review().runs();
    if guarded {
        let names: Vec<String> = reviewers.iter().map(review::ReviewerSpec::name).collect();
        item.add_line(now, review::would_line(sha, &names));
        item.review = Some(skipped(ReviewStatus::Held));
        return None;
    }
    enter_step(item, Some(FlowStep::Review), now);
    item.next = Some(review::running(sha));
    Some(vec![review_work(id, item, &sha12)])
}

/// The review of Item `id` (`item`) at `sha` that the write guard held, now run (a `retry` of
/// the held publish once the guard is off, `commands::publish_again`): at
/// [`FlowStep::Review`], `next` `review::running`, one [`Work::RunReview`].
pub(super) fn review_held_again(
    id: &ItemId,
    item: &mut Item,
    sha: &str,
    now: &Timestamp,
) -> Vec<Work> {
    item.review = None;
    enter_step(item, Some(FlowStep::Review), now);
    item.next = Some(review::running(sha));
    vec![review_work(id, item, sha)]
}

/// The [`Work::RunReview`] of Item `id` (`item`) at `sha`: with the findings `known` of a
/// review at that commit whose blocking findings went back to the agent (no reviewer runs
/// again, Review Focus 4), unless the user answered a disputed finding in their own words.
fn review_work(id: &ItemId, item: &Item, sha: &str) -> Work {
    // The user's own answer to a disputed finding goes to the next run (issue #31): the
    // reviewers run afresh to read it.
    let known = item
        .review
        .as_ref()
        .filter(|record| record.at(sha) && record.status == ReviewStatus::Blocking)
        .filter(|_| item.disputes.answers.iter().all(|note| note.read))
        .map(ReviewRecord::as_result);
    Work::RunReview {
        item: id.clone(),
        sha: worker::sha12(sha).to_owned(),
        round: u8::try_from(review::rounds_in_a_row(item)).unwrap_or(u8::MAX),
        known,
    }
}

/// What a [`Work::RunReview`] of Item `id` at `sha` came to (P2 Task 7); none when the Item no
/// longer runs its review at that commit (`review::running_at`: a message resumed its Worker, a
/// skip, a newer end), so a late run changes nothing.
///
/// - A reviewer that did not run (after its one retry, Review Focus 4): the step's "if it fails"
///   (board 3.6's default, Ask me): the `confirm` `review-<item>-<k>` "The reviewer <name> did
///   not run: <reason>. Go on without it?", the Item waiting on it, the result kept
///   ([`ReviewStatus::Asks`]) so the answer after a restart still has the other reviewers'
///   findings ([`review_card_answered`]). The card recommends No (issue #78).
/// - A reviewer that did not run while the reading shows the usage limit (issue #78,
///   `usage_hold::limit_resets`: its call failed on the limit) asks no card: the line
///   "review hit the usage limit: …" and the same [`Work::RunReview`] again, which the usage
///   hold keeps until the reset.
/// - Else the findings land ([`review_landed`]).
fn review_ran(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (sha, waivers): (&str, Option<Vec<dispute::Waiver>>),
    result: &ReviewResult,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let item = state.items.get(id)?;
    let live = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.state.is_live());
    if !live || review::running_at(item) != Some(worker::sha12(sha)) {
        return None;
    }
    if !result.not_run().is_empty() && usage_hold::limit_resets(state, now).is_some() {
        let mut next = state.clone();
        let item = next.items.get_mut(id)?;
        item.add_line(now, usage_hold::hit_the_limit("review"));
        let work = vec![review_work(id, item, worker::sha12(sha))];
        return Some(Patch {
            state: Some(next),
            work,
            ..Patch::default()
        });
    }
    let decisions = review_decisions::of_item(state, inbox, id).len();
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    // Issue #31: a finding at a place the user dropped one does not block (nor go to the PR's
    // notes) while the code there stays as it was.
    let in_force = disputes::read_waivers(item, sha, (waivers, !result.ran().is_empty()), now);
    // Issue #80: a finding that names one of the user's decisions does not block; one that
    // reopens a dropped finding ends that ruling, and counts.
    let judged = review_decisions::judge(result.findings(), decisions, item.disputes.waivers.len());
    for (finding, key) in &judged.held {
        item.add_line(now, review_decisions::held_line(*key, finding));
    }
    let indexes: Vec<usize> = judged.reopened.iter().map(|(index, _)| *index).collect();
    let ended = item.disputes.reopen(&indexes);
    for (waiver, (_, fact)) in ended.iter().zip(&judged.reopened) {
        item.add_line(now, review_decisions::reopened_line(waiver, fact));
    }
    let in_force: Vec<dispute::Waiver> = in_force
        .into_iter()
        .filter(|waiver| !ended.contains(waiver))
        .collect();
    let (findings, waived) = dispute::split(judged.findings, &in_force);
    if !waived.is_empty() {
        item.add_line(now, dispute::waived_line(waived.len(), sha));
    }
    let record = ReviewRecord {
        sha: worker::sha12(sha).to_owned(),
        status: ReviewStatus::Blocking,
        findings,
        ran: result.ran(),
        not_run: Vec::new(),
    };
    let not_run = result.not_run();
    if not_run.is_empty() {
        return review_landed(state, inbox, id, next, record, ctx);
    }
    let question = Question::yes_no(
        id,
        review::card_question(&not_run),
        "the Review step's reviewer did not run twice".to_owned(),
        None,
        YesNo::No.because(review::CARD_WHY),
        now,
    );
    let item = next.items.get_mut(id)?;
    item.add_line(now, asked_line(&question));
    item.next = Some(WAITS_FOR_ANSWER.to_owned());
    item.review = Some(ReviewRecord {
        status: ReviewStatus::Asks,
        not_run,
        ..record
    });
    // One card per Item: a card of an earlier run that waits is replaced.
    next.questions.retain(|qid, asked| {
        !(review::is_review_card(qid, asked)
            && asked.item() == Some(id)
            && !hold::answered(qid, asked, inbox))
    });
    let qid = ask(
        &mut next,
        &state.questions,
        inbox,
        &review::card_prefix(id),
        question,
    )?;
    Some(Patch {
        state: Some(next),
        asked: vec![qid],
        ..Patch::default()
    })
}

/// The reviewers' findings `record` (merged, of the reviewers that ran) land on Item `id` in
/// `next`: the line "review found <n> (<k> blocking) at <sha12>" when there are findings; with
/// no blocking one (a severity of the Setup's `blocksOn`) the line "review passed at <sha12>
/// (<names>)" (none when no reviewer ran), the step passed, and the Item goes on
/// ([`checks_go_on`]: the QA, the publish, a PR's push), its notes kept for the PR body; else
/// the step is [`ReviewStatus::Blocking`] and [`review_failed`] sends the round.
fn review_landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    mut next: HudState,
    mut record: ReviewRecord,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let setup = flow::of_item(state, inbox, next.items.get(id)?).review();
    let blocking = record.blocking(&setup);
    let sha = record.sha.clone();
    let item = next.items.get_mut(id)?;
    if !record.findings.is_empty() {
        item.add_line(
            now,
            review::found_line(record.findings.len(), blocking.len(), &sha),
        );
    }
    if blocking.is_empty() {
        if !record.ran.is_empty() {
            item.add_line(now, review::passed_line(&sha, &record.ran));
            item.retried_steps
                .retain(|step| *step != BuiltInStep::Review);
        }
        record.status = ReviewStatus::Passed;
        let notes = record.notes(&setup);
        item.review = Some(record);
        if let Some(work) = notes_round(id, item, (&sha, &notes), (ctx.write_guard, now)) {
            return Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            });
        }
        let work = checks_go_on(state, inbox, id, item, &sha, (ctx.write_guard, now));
        return Some(Patch {
            state: Some(next),
            work,
            ..Patch::default()
        });
    }
    record.status = ReviewStatus::Blocking;
    item.review = Some(record);
    review_failed(state, inbox, id, next, (&sha, &blocking), (&setup, ctx))
}

/// The Item's one round on its review `notes` at `sha` (issue #88): the findings below the
/// step's blocks-on go back to the same session once, before the PR (`review::notes_text`: fix
/// each one, or give one sentence why it stays in a `Reply N<k>:` block), the line "review
/// notes sent at <sha12>", the Item at [`FlowStep::FixRound`]. The review passed at `sha`
/// already, so a `FIXED:` there goes on to the QA and the publish, and a new commit is checked
/// and reviewed again. It is no review round: it spends none of the step's fix rounds and
/// leads to no escalation. None, and the Item goes on, with no note, with a PR, once sent, under
/// the write guard (the line "would send fix: review notes …") or with no session to resume.
fn notes_round(
    id: &ItemId,
    item: &mut Item,
    (sha, notes): (&str, &[review::Finding]),
    (guarded, now): (bool, &Timestamp),
) -> Option<Vec<Work>> {
    if notes.is_empty()
        || item.pr.is_some()
        || item.cherry_pick_of.is_some()
        || item.notes_round.sent_at.is_some()
    {
        return None;
    }
    let line = review::notes_sent_line(sha);
    if guarded {
        item.add_line(
            now,
            guard::would_send(&format!("{}{line}", follow::FIX_SENT)),
        );
        return None;
    }
    let work = resume_for_checks(id, item, review::notes_text(sha, notes), now)?;
    item.notes_round = review::NotesRound::sent(sha, notes);
    item.add_line(now, line);
    enter_step(item, Some(FlowStep::FixRound), now);
    Some(work)
}

/// The `blocking` findings at `sha` on Item `id` in `next` (§10 rule 6), its fix round's text
/// `review::fix_text` kept as the Worker's last message (an escalation's hand-over note
/// carries it). Rounds 1 to the Setup's `fixRounds` (counted in the current session,
/// `review::rounds_in_a_row`) resume the same session with it ([`resume_for_checks`]), the
/// line "review round <n> sent", the Item at [`FlowStep::FixRound`] (a round on a PR is listed
/// on it, `RoundCause::Reviewer` by the reviewers' names); the agent ends `FIXED:`, then the
/// Checks, then the Review again. Under the write guard the line "would send fix: …" and `next`
/// [`review::HELD_BY_THE_GUARD`] instead. Past them: at most one escalation for the same
/// findings ([`blocked_end`], trigger [`Trigger::RoundLimit`], when the Item has one left and
/// the ceiling allows it; its session gets the rounds again), then the block "review still
/// finds: <first blocking finding>", which `retry` reviews again on.
fn review_failed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    mut next: HudState,
    (sha, blocking): (&str, &[review::Finding]),
    (setup, ctx): (&review::ReviewSetup, &WorkContext<'_>),
) -> Option<Patch> {
    let now = ctx.wake.now;
    let item = next.items.get_mut(id)?;
    let first = blocking.first()?;
    let round = review::rounds_in_a_row(item) + 1;
    let text = review::fix_text(sha, blocking);
    if let Some(worker) = item.worker.as_mut() {
        worker.last_message = Some(text.clone());
    }
    let reason = review::still_finds(first);
    // No longer at the review: a second outcome of this run changes nothing.
    item.next = Some(reason.clone());
    let only = |next: HudState| {
        Some(Patch {
            state: Some(next),
            ..Patch::default()
        })
    };
    // If it fails' own Retry ran the Review once more (P4 Task 4): its first fail stops.
    if item.retried_steps.contains(&BuiltInStep::Review) {
        step_block(item, &reason, now);
        return only(next);
    }
    if round <= usize::from(setup.fix_rounds) {
        let line = review::round_line(round);
        if ctx.write_guard {
            item.next = Some(review::HELD_BY_THE_GUARD.to_owned());
            item.add_line(
                now,
                guard::would_send(&format!("{}{line}", follow::FIX_SENT)),
            );
            return only(next);
        }
        if let Some(work) = resume_for_checks(id, item, text, now) {
            item.add_line(now, line);
            enter_step(item, Some(FlowStep::FixRound), now);
            if let Some(pr) = item.pr.as_mut() {
                let mut names: Vec<String> = Vec::new();
                for name in blocking.iter().flat_map(|finding| &finding.reviewers) {
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
                fix_round::add_round(pr, RoundCause::Reviewer, Some(names.join(", ")), now);
            }
            return Some(Patch {
                state: Some(next),
                work,
                ..Patch::default()
            });
        }
        // No session to resume (an adopted row with none): blocked, as after the rounds.
        step_block(item, &reason, now);
        return only(next);
    }
    // At most one escalation for the same findings (§10 rule 6): the escalated session's rounds
    // spent, the Item blocks, and `retry` starts a fresh count.
    if review::escalated_for_review(item) {
        step_block(item, &reason, now);
        return only(next);
    }
    let line = review::escalated_line(first);
    let mut patch = blocked_end(
        state,
        inbox,
        id,
        &mut next,
        (Trigger::RoundLimit, &reason),
        now,
        (ctx.write_guard, ctx.workspace.unwrap_or(state)),
    );
    // Only an escalation that starts (or that the guard holds) writes its line: a block (at the
    // ceiling too) leaves the Item `blocked`.
    if let Some(item) = next
        .items
        .get_mut(id)
        .filter(|item| item.class != Class::Blocked)
    {
        item.add_line(now, line);
    }
    patch.state = Some(next);
    Some(patch)
}

/// The user's answer `yes` on Item `id`'s reviewer card (`review-<item>-<k>`, P2 Task 7); none
/// when the step no longer asks it ([`ReviewStatus::Asks`]): a newer end, a skip.
///
/// - Yes: the line "review goes on without <names>", and the other reviewers' findings land
///   as they would have ([`review_landed`]); with none that ran, the step is skipped.
/// - No: blocked "review did not run: <name>: <reason>", which `retry` reviews again on.
pub(super) fn review_card_answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    yes: bool,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let record = state
        .items
        .get(id)?
        .review
        .clone()
        .filter(|record| record.status == ReviewStatus::Asks)?;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let names: Vec<&str> = record.not_run.iter().map(|run| run.name.as_str()).collect();
    if yes {
        item.add_line(
            now,
            format!("{}{}", review::GOES_ON_WITHOUT, names.join(", ")),
        );
        let record = ReviewRecord {
            not_run: Vec::new(),
            ..record
        };
        return review_landed(state, inbox, id, next, record, ctx);
    }
    let first = record.not_run.first()?;
    item.review = None;
    step_block(
        item,
        &review::did_not_run(&format!("{}: {}", first.name, first.reason)),
        now,
    );
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// Keeps `text`, the message above a `READY:` or `QA:` line, as `item`'s Worker's PR text
/// (P1 Task 10): the publish opens the PR with it. An empty one keeps the last.
fn keep_pr_text(item: &mut Item, text: String) {
    if let Some(worker) = item.worker.as_mut()
        && !text.trim().is_empty()
    {
        worker.pr_text = Some(text);
    }
}

/// Whether `item`'s Worker waits at its `QA:` line for the author's plan. An Item whose QA
/// server the engine still starts (`checks::qa_server_starts_at`, bounded resources Task 11)
/// has no `QA:` line of this round yet: it waits for that server, not for a plan.
fn waits_for_the_plan(item: &Item) -> bool {
    item.next
        .as_deref()
        .is_some_and(|next| next == relay::WAITS_FOR_QA_PLAN || qa::waits_for_server(next))
        && checks::qa_server_starts_at(item).is_none()
        && item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.state == WorkerState::Blocked)
}

/// What the QA author's call for Item `id`'s `QA: <url> @ <sha>` line commits (spec §4,
/// Manual QA); none when the Item's Worker no longer waits for that plan (another `QA:`
/// line since, a skip, an answer in the terminal), so a late call changes nothing.
///
/// - `Plan`: the `qa` Question ([`qa::qa_question`], asked now, with `notify`), the Item's
///   `next` [`relay::WAITS_FOR_YOUR_QA`] and the line "QA plan: <N> tests, round <round>";
///   a queued message reads the Worker's tail ([`Work::Tail`]), which delivers it at the open
///   card (issue #86).
/// - `None(sentence)`: relayed at once as a delivery (the Worker waits at its prompt, its
///   turn ended: no fresh read): its row stopped, then its session resumed with
///   [`relay::qa_none_text`] and the Item's held queue (Ruling 2B-U1), kept in
///   `worker.pending`; each held doc taken `relay::sent_to`; the Worker `working` with
///   `delivered`, `next` `""`, the line "QA: none, <sentence>".
/// - `Failed(reason)`: the Worker stays `blocked`; `next` and one history line
///   "QA author failed: <reason>", which `retry` runs the author again on (Ruling 2B-U2).
fn qa_landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (url, sha): (&str, &str),
    round: u32,
    outcome: &QaOutcome,
    (guarded, now): (bool, &Timestamp),
) -> Option<Patch> {
    let item = state.items.get(id)?;
    if !waits_for_the_plan(item)
        || qa::qa_line_of(item).is_none_or(|(at, of)| at != url || of != sha)
        || round != qa::round_of(state, id)
    {
        return None;
    }
    let mut next = state.clone();
    let mut patch = Patch::default();
    match outcome {
        QaOutcome::Plan(plan) => {
            let tests = plan.tests.len();
            let mut question = qa::qa_question(id, plan.clone(), url, sha, round, now);
            // Issue #77: the card shows the decision on the change's QA and its reason.
            if let Question::Qa { qa_decision, .. } = &mut question {
                *qa_decision = qa_need::card_line(item, sha);
            }
            let qid = ask(&mut next, &state.questions, inbox, id.as_str(), question)?;
            let item = next.items.get_mut(id)?;
            item.next = Some(relay::WAITS_FOR_YOUR_QA.to_owned());
            item.add_line(now, format!("QA plan: {tests} tests, round {round}"));
            // Issue #85: a plan that needs a production preview (or more instances) is served
            // first, at its open card; the readiness check then runs after that serve.
            if let Some(served) =
                qa_preview::after_plan(&mut next, inbox, (id, &qid), (guarded, now))
            {
                patch.work.extend(served);
            } else {
                // Issue #84: the QA server's readiness check, before the card says it is ready.
                patch
                    .work
                    .extend(qa_ready::first_check(&mut next, inbox, id, &qid, now));
                // Issue #86: a message that waited for the card goes now, at its open card:
                // the tail read delivers it (`WorkerRead::delivered`).
                if !relay::queued(state, inbox, id).is_empty() {
                    patch.work.push(Work::Tail { item: id.clone() });
                }
            }
            patch.asked.push(qid);
        }
        QaOutcome::None(sentence) => {
            let item = next.items.get_mut(id)?;
            let name = WorkerName::of_item(item)?;
            let docs: Vec<InboxId> = relay::queued(state, inbox, id)
                .into_iter()
                .map(|(doc, _)| doc)
                .collect();
            let worker = item.worker.as_mut()?;
            let Some(session_id) = worker.session_id.clone() else {
                let line = format!("{QA_AUTHOR_FAILED}{QA_NO_SESSION}");
                item.next = Some(line.clone());
                item.add_line(now, line);
                patch.state = Some(next);
                return Some(patch);
            };
            worker.pending = Some(PendingWork::Resume {
                stop: worker.id.clone(),
                session_id,
                text: relay::qa_none_text(sentence),
                since: u64::try_from(now.epoch_millis()).ok(),
                rule: None,
                docs: docs.clone(),
            });
            worker.state = WorkerState::Working;
            worker.delivered = true;
            patch.work.extend(pending_work(id, worker, false));
            item.next = Some(String::new());
            item.add_line(now, format!("QA: none, {sentence}"));
            let note = relay::sent_to(&name);
            for doc in docs {
                if let Some(queued) = inbox.get(&doc) {
                    patch
                        .inbox
                        .extend(taken(&doc, queued, now, Some(note.clone())));
                }
            }
        }
        // Issue #78: a call that failed while the reading shows the usage limit failed on it:
        // the same call again, which the usage hold keeps until the reset.
        QaOutcome::Failed(_) if usage_hold::limit_resets(state, now).is_some() => {
            next.items
                .get_mut(id)?
                .add_line(now, usage_hold::hit_the_limit("the QA author"));
            patch.work.push(item_qa(id, url.to_owned(), sha.to_owned()));
        }
        QaOutcome::Failed(reason) => {
            let item = next.items.get_mut(id)?;
            let line = format!("{QA_AUTHOR_FAILED}{reason}");
            item.next = Some(line.clone());
            item.add_line(now, line);
        }
    }
    patch.state = Some(next);
    Some(patch)
}

/// Notes in `serves` a dev servers' check of a repository on a machine with the Parts
/// `parts` (issue #7): one check per repository and machine, naming each Part once.
fn serve_once(
    serves: &mut Vec<(RepoName, Option<HostName>, Vec<String>)>,
    (repo, host): (RepoName, Option<HostName>),
    parts: Vec<String>,
) {
    match serves
        .iter_mut()
        .find(|(was, on, _)| *was == repo && *on == host)
    {
        Some((_, _, named)) => {
            for part in parts {
                if !named.contains(&part) {
                    named.push(part);
                }
            }
        }
        None => serves.push((repo, host, parts)),
    }
}

/// What the reconcile of `host`'s `rows` commits (Task 14, D7): each Item whose live Worker
/// runs on `host` is reconciled against its repository's clone there (`agents::reconcile`):
/// an adopted row's id and sessionId go on the Worker, with the line "adopted <id>"
/// (`lastResult` kept: a copy's tail starts with the original's), but never for a Worker whose
/// resume is pending: that resume's executor decides (Ruling P5-R53). Each such Worker's tail is
/// read now ([`Work::Tail`]), as a poll's, so a result that landed while the engine was down
/// goes through the result rules at once; a gone row's is the resume once. The QA server the
/// engine started or ran for an Item in its QA starts again ([`qa_server_again`], bounded
/// resources Task 11): the old helper ended it. Rows no Item names are left alone. None when no
/// Item's Worker runs on `host`.
fn reconciled(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    host: &HostName,
    rows: &[AgentRow],
    clones: &BTreeMap<RepoName, PathBuf>,
    again: bool,
    now: &Timestamp,
) -> Option<Patch> {
    let on = if again {
        ReconcileOn::Reconnect {
            began_at: state.workspace.began_at(),
        }
    } else {
        ReconcileOn::FirstConnect
    };
    let mut next = state.clone();
    let mut work = Vec::new();
    let mut serves: Vec<(RepoName, Option<HostName>, Vec<String>)> = Vec::new();
    let mut authors = Vec::new();
    let mut adopted = false;
    let mut republished = false;
    for (id, item) in &state.items {
        // An own step the engine died in runs again, whatever the Worker's state (P4 Task 5).
        authors.extend(own_steps::sent_again(state, inbox, (id, item), host));
        let Some(worker) = item.worker.as_ref().filter(|worker| worker.state.is_live()) else {
            continue;
        };
        if worker.host.as_ref() != Some(host) || worker.session_id.is_none() {
            continue;
        }
        let Some(clone) = item.repo_name().and_then(|repo| clones.get(&repo)) else {
            continue;
        };
        // A Worker whose resume is pending is left to that resume (Ruling P5-R53): its own
        // executor tells its copy (handed out again) from a stray (first hand-out), which a
        // newer row here cannot.
        let resume_pending = matches!(worker.pending, Some(PendingWork::Resume { .. }));
        if !resume_pending
            && let Reconciled::Adopt {
                id: job,
                session_id,
            } = reconcile(item, rows, clone, on)
            && let Some(live) = next.items.get_mut(id)
            && let Some(worker) = live.worker.as_mut()
        {
            worker.id = Some(job.clone());
            worker.session_id = Some(session_id);
            live.add_line(now, format!("adopted {job}"));
            adopted = true;
        }
        work.push(Work::Tail { item: id.clone() });
        // An Item whose checks the engine died in runs them again (P1 Task 9).
        if let Some(sha) = checks::running_at(item) {
            authors.push(Work::RunChecks {
                item: id.clone(),
                sha: sha.to_owned(),
                round: u8::try_from(checks::fails_in_a_row(item)).unwrap_or(u8::MAX),
            });
        }
        // An Item whose review the engine died in runs it again (P2 Task 7).
        if let Some(sha) = review::running_at(item) {
            authors.push(review_work(id, item, sha));
        }
        // An Item whose fix round's replies the engine died in (P1 Task 11, Review Focus 2):
        // its PR is read first, and only the replies GitHub does not show yet are posted.
        if fix_round::answering(item.next.as_deref())
            && let Some(live) = next.items.get_mut(id)
            && let Some((repo, number)) = live.repo_name().zip(live.pr.as_ref().map(|pr| pr.number))
        {
            live.next = Some(fix_round::ANSWERS_CHECKING.to_owned());
            authors.push(Work::read_pr(id, repo, number));
            republished = true;
        }
        // An Item whose publish the engine died in pushes again (P1 Task 10): the same commit
        // pushed twice is harmless, and the open takes the head's open PR (Review Focus 2).
        if publish::publishing(item)
            && let Some(sha) = checks::result_sha_of(item)
            && let Some(live) = next.items.get_mut(id)
        {
            authors.extend(publish_begin(id, live, &sha, now));
            republished = true;
        }
        // A Worker that waits for its QA plan: the author the engine died in runs again, at
        // once with no dev server (with one, its check's `Ok` asks it, [`dev_served`]).
        if waits_for_the_plan(item)
            && let Some((url, sha)) = qa::qa_line_of(item)
            && (url == NO_URL || !runs_a_dev_server(state, inbox, item, &sha))
        {
            authors.push(item_qa(id, url, sha));
        }
        // An automated QA run the engine died in runs again (issue #67); so does the QA server
        // the engine started or ran (bounded resources, Task 11), gone with the old helper.
        authors.extend(qa_run::running_again(state, inbox, id));
        authors.extend(qa_server_again(state, inbox, id, item));
        // An Agent runs no dev server (2C-U8): only a Worker's repository is checked, on the
        // machine its Worker runs on (P3 Task 7), with the Parts whose servers its QA uses
        // while it is in its QA (issue #7).
        if worker.role.is_none()
            && let Some(repo) = item.repo_name()
        {
            let parts = checks::result_sha_of(item)
                .filter(|_| checks::qa_serving(item))
                .map(|sha| qa_parts(state, inbox, item, &sha))
                .unwrap_or_default();
            serve_once(&mut serves, (repo, worker.host.clone()), parts);
        }
    }
    // The dev servers of each repository with a live Worker here: after a relaunch the ones
    // the engine started are gone with the old helper (Task 15, Ruling 2A-P9). Before the
    // tails, so a `QA:` line among them finds them up.
    let tails = std::mem::take(&mut work);
    work.extend(
        serves
            .into_iter()
            .map(|(repo, host, parts)| Work::Serve { repo, host, parts }),
    );
    work.extend(tails);
    work.extend(authors);
    let changed = adopted || republished;
    (changed || !work.is_empty()).then(|| Patch {
        state: changed.then_some(next),
        work,
        ..Patch::default()
    })
}

/// What a Worker's start commits (Task 11). `Started`: the Item's Worker is filled in
/// (`working`, its port, id, sessionId and host), its `next` cleared, the history line
/// `worker_line`; `startsUsed` rises by one when the start was paid (not for an adopted
/// row). `Untrusted`: the Worker is cleared, a fix it carried loses its "fix sent" line
/// ([`follow::void_refused_fix`]), the Run forgets the clone's trust and asks it again
/// (`repo_asks::trust_again`), and the Item waits for that answer. `StartFailed`: the
/// Worker is cleared and the Item is `blocked` with `next: "worker could not start:
/// <reason>"` and that history line (the controller's ruling: a failed start is not tried
/// again at once; Task 13's `retry` starts it again), so no slot, port or start is held; on
/// an Item with a PR, and for a relay's resume, the Worker is kept `failed` instead
/// ([`kept_failed`], final review C1 and I4). `StopFailed` with work after it: the same.
/// `guarded`: the write guard is on (U18), so a row's escalation is held as a "would start"
/// line and a `QA:` line asks no author; `whole`: the whole workspace ([`WorkerFacts::whole`]).
fn worker_event(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    event: &WorkerEvent,
    now: &Timestamp,
    (guarded, whole): (bool, &HudState),
) -> Option<Patch> {
    let read = WorkerFacts {
        now,
        whole,
        guarded,
    };
    // A start a close took back (Ruling I-8) whose result lands after it (the one executor
    // performs it to its end, R18) on an Item held for the user's Yes (R12) changes nothing:
    // the Item keeps no Worker and its mark, so its start card's Start adopts that row.
    let taken_back = state.items.get(id).is_some_and(|item| {
        item.held_for_yes && item.start_taken_back_at.is_some() && item.worker.is_none()
    });
    if taken_back
        && matches!(
            event,
            WorkerEvent::Started { .. } | WorkerEvent::StartFailed { .. }
        )
    {
        return None;
    }
    let mut next = state.clone();
    let mut asked = Vec::new();
    let mut work = Vec::new();
    match event {
        WorkerEvent::Started { adopted, .. } => {
            let queued = !relay::queued(state, inbox, id).is_empty();
            work.extend(land_start(&mut next, id, event, queued, now)?);
            // A new session: no Allow's rule is in it (final review I1).
            if !adopted {
                forget_relayed(&mut next, state, inbox, id);
            }
        }
        WorkerEvent::Untrusted { repo, host, clone } => {
            let item = next.items.get_mut(id)?;
            follow::void_refused_fix(item);
            item.worker = None;
            item.next = Some(WAITS_FOR_ANSWER.to_owned());
            item.add_line(now, NOT_TRUSTED_LINE.to_owned());
            asked.extend(trust_again(&mut next, inbox, repo, host, clone, now));
        }
        WorkerEvent::StartFailed { reason } => {
            start_failed(next.items.get_mut(id)?, reason, now)?;
        }
        WorkerEvent::TakenBack => return None,
        WorkerEvent::Row { row, tail, needs } => {
            let seen = RowRead {
                row: row.as_ref(),
                tail: tail.as_ref(),
                needs: needs.as_deref(),
            };
            // Issue #96: the read's tokens count on the step the turn ran on.
            let patch = worker_row(state, inbox, id, seen, &read);
            return token_use::counted(state, inbox, id, tail.as_ref(), patch);
        }
        WorkerEvent::Relay { .. } => return relay_landed(state, inbox, id, event, &read),
        WorkerEvent::RelayUnread {
            inbox: doc,
            question,
        } => return relay_unread(state, inbox, id, doc, question, now),
        WorkerEvent::Stopped { then } => return stopped_then(state, id, then.as_deref()),
        WorkerEvent::StopFailed {
            id: job,
            reason,
            then,
        } => {
            let item = next.items.get_mut(id)?;
            let line = format!("worker could not stop: {reason}");
            match then.as_deref() {
                // A clean up never removes the worktree of a Worker that may still run.
                Some(Work::CleanUp { name, .. }) => {
                    let why = format!("its Worker did not stop: {reason}");
                    item.add_line(now, clean_up::could_not(name, &why));
                    enter_step(item, None, now);
                }
                // What waited on the stop does not run: the Item waits for a `retry`, which
                // stops the Worker again.
                Some(then) => {
                    let relay = match then {
                        Work::Resume { text, rule, .. } => {
                            relay::relayed_decision(text, rule.as_ref())
                        }
                        _ => None,
                    };
                    // An Item with no Worker left to keep (a down dev server took its start
                    // back meanwhile) still says the stop failed; its `next` stays. A skipped
                    // or ended one is left as it ended.
                    if !kept_failed(item, Some(job), relay, reason, line.clone(), now)
                        && !matches!(item.class, Class::Skipped | Class::Done)
                    {
                        item.add_line(now, line);
                    }
                }
                None => item.add_line(now, line),
            }
        }
        WorkerEvent::Resumed {
            id: job,
            session_id,
        } => work.extend(worker_resumed(
            &mut next,
            (state, inbox),
            id,
            (job.as_str(), session_id.as_str()),
            now,
        )?),
    }
    Some(Patch {
        state: Some(next),
        asked,
        work,
        ..Patch::default()
    })
}

/// Item `item` after its Worker's start failed (`reason`): the Worker cleared and the Item
/// `blocked` with "worker could not start: <reason>", but kept `failed` ([`kept_failed`]) on
/// an Item with a PR or after a relay's resume. `None`, nothing written, on a `skipped` or
/// `done` Item: a start that fails after a skip or the Item's end released its Worker
/// leaves the Item as it ended (re-review Minor 2); and when [`kept_failed`] finds no Worker
/// to keep (Plan 2B ledger 3): no commit for a no-op.
fn start_failed(item: &mut Item, reason: &str, now: &Timestamp) -> Option<()> {
    if matches!(item.class, Class::Skipped | Class::Done) {
        return None;
    }
    if super::take_over::start_failed(item, reason, now) {
        return Some(());
    }
    let line = format!("{COULD_NOT_START}{reason}");
    let relay = match item
        .worker
        .as_ref()
        .and_then(|worker| worker.pending.as_ref())
    {
        Some(PendingWork::Resume { text, rule, .. }) => {
            relay::relayed_decision(text, rule.as_ref())
        }
        _ => None,
    };
    if relay.is_some() || item.pr.is_some() {
        // No Worker left to keep (a late failure after its release) changes nothing.
        let kept = kept_failed(item, None, relay, reason, line, now);
        // A take over's start waits for the user's `retry`, not on its PR as a fix round does.
        if kept && super::flow::taken_over(item) {
            item.class = Class::Blocked;
        }
        // Its `--bg` (or `--bg --resume`) may have run (Ruling R9): no end cleans up its
        // worktree until a session of it lands.
        if kept && let Some(worker) = item.worker.as_mut() {
            worker.start_unconfirmed = true;
        }
        return kept.then_some(());
    }
    item.worker = None;
    item.class = Class::Blocked;
    item.next = Some(line.clone());
    item.add_line(now, line);
    Some(())
}

/// The landing of a Worker's resume ([`WorkerEvent::Resumed`]) on `next`: the row `job` and
/// session `session_id` it goes on under; the stop of a session a released Worker woke; the
/// Item's relayed decisions forgotten when the resume relayed none ([`forget_relayed`]). None
/// when nothing changes.
fn worker_resumed(
    next: &mut HudState,
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    (job, session_id): (&str, &str),
    now: &Timestamp,
) -> Option<Vec<Work>> {
    // The id and sessionId only: a copy's transcript starts with the original's
    // entries, so `lastResult` stays, and the old result line is not acted on again
    // (Task 12 review).
    let mut work = Vec::new();
    let worker = next.items.get_mut(id)?.worker.as_mut()?;
    if worker.id.as_deref() == Some(job)
        && worker.session_id.as_deref() == Some(session_id)
        && worker.state.is_live()
        && worker.pending.is_none()
    {
        return None;
    }
    // A resume that relays no decision (a fix round, a QA result, a message) runs a
    // new copy without any Allow's rule (fact F1, final review I1).
    let no_relay = matches!(&worker.pending, Some(PendingWork::Resume { text, rule, .. })
        if relay::relayed_decision(text, rule.as_ref()).is_none());
    worker.id = Some(job.to_owned());
    worker.session_id = Some(session_id.to_owned());
    // A session of it landed: its worktree is an end's to clean up again (Ruling R9).
    worker.start_unconfirmed = false;
    // Every resume that lands is stamped, so one that never runs a turn ends in a block
    // ([`ResumeTurn::never_ran`]) and a `retry` can send it again.
    worker.resume_turn = worker
        .pending
        .take()
        .filter(|sent| matches!(sent, PendingWork::Resume { .. }))
        .map(|sent| ResumeTurn {
            landed_at: now.clone(),
            working: false,
            sent,
        });
    if !worker.state.is_live() {
        // The Worker was released while its resume ran (a skip, an Item that left):
        // the session the resume woke is stopped (review of Task 13).
        work.push(Work::Stop {
            item: id.clone(),
            id: job.to_owned(),
            then: None,
        });
    }
    // A planner's delivered resume: its plan stamps the landing (Task 7); a fix round's
    // resume of the Item's own Worker stamps its turn (`FixTurn`, P2 Task 7).
    if let Some(item) = next.items.get_mut(id) {
        planner::resume_landed(item, now);
        fix_turn_landed(item, now);
    }
    if no_relay {
        forget_relayed(next, state, inbox, id);
    }
    Some(work)
}

/// `next` without Item `id`'s decided `permission` Questions whose decision was relayed (as
/// `state` holds them, `relay::relayed_questions`), once a session runs that no relay of them
/// started: a new start, or a resume that relays no decision (final review I1). An Allow's
/// rule lives only in the copy its relay started (fact F1), so the same call held in a later
/// copy is a first hold, asked with its rule and its Always, never [`relay::HELD_AGAIN`]; and
/// a `BLOCKED:` there is no longer "right after a Deny" (`relay::denied_last`).
fn forget_relayed(
    next: &mut HudState,
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) {
    for (qid, _) in relay::relayed_questions(state, inbox, id) {
        next.questions.remove(&qid);
    }
}

/// Item `item` after the stop or the resume of its Worker failed (`reason`, the history line
/// `line`): the Worker kept, `failed` under its job id (`job`, a stop's), with no work in
/// flight, so the carry still reads an in-review Item's Worker and PR (Bug A) and a message
/// resumes it (Ruling 2B-U4). An Item with a PR stays `in-review`, any other is `blocked`.
/// A stop or resume that relayed the user's `relay` decision says so in `next` and history
/// ([`relay::did_not_reach`]): the approval's note "allowed, <name> resumed" stands. Else
/// `next` and the history line are `line`. An Item that was skipped or ended, or whose
/// Worker was released meanwhile (a late outcome), is left as it is: no stray `failed`
/// Worker, its `next` kept (re-review Minor 2). Whether it wrote anything.
#[must_use]
fn kept_failed(
    item: &mut Item,
    job: Option<&String>,
    relay: Option<Decision>,
    reason: &str,
    line: String,
    now: &Timestamp,
) -> bool {
    if matches!(item.class, Class::Skipped | Class::Done) {
        return false;
    }
    let line = match (relay, WorkerName::of_item(item)) {
        (Some(decision), Some(name)) => relay::did_not_reach(decision, &name, reason),
        _ => line,
    };
    // The relay is read from the Worker's pending resume: with no Worker there is none.
    let Some(worker) = item.worker.as_mut() else {
        return false;
    };
    worker.state = WorkerState::Failed;
    if let Some(job) = job {
        worker.id = Some(job.clone());
    }
    worker.pending = None;
    worker.delivered = false;
    if item.pr.is_none() {
        item.class = Class::Blocked;
    }
    item.next = Some(line.clone());
    item.add_line(now, line);
    true
}

/// What a `Started` of Item `id` writes on `next`: the Worker of the start in flight (see
/// [`worker_event`]), its `next` cleared but while a doc is `queued` for it
/// ([`relay::waits_for_turn`]). Only the start in flight takes the row: on a slot released
/// meanwhile
/// (a skip, an Item that left) the row is written `failed` and its session stopped (review
/// of Task 13), so no copy runs that nothing follows. The stop, if any; `None` when `event` is no `Started` or the state holds no such Item.
fn land_start(
    next: &mut HudState,
    id: &ItemId,
    event: &WorkerEvent,
    queued: bool,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    let WorkerEvent::Started {
        id: job,
        session_id,
        host,
        port,
        name,
        conflict,
        ..
    } = event
    else {
        return None;
    };
    let item = next.items.get_mut(id)?;
    // The start landed: a start the Stop took back is no longer in question (Ruling I-8).
    item.start_taken_back_at = None;
    let in_flight = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.state.is_live() && worker.id.is_none());
    let state = if in_flight {
        WorkerState::Working
    } else {
        WorkerState::Failed
    };
    // R46 (user-flow P2 Task 10, review minor): a start that is no escalation may make its
    // worktree anew (one removed by hand, or whose git step failed after the discard). The
    // engine cannot tell a made worktree from a reused one: `--worktree <name>` reuses one that
    // is there, and the start reads no folder. So its old list goes, and every ignored file
    // counts at the clean up (a card more, never a file lost). An escalation (its route holds a
    // pending start: counted, a retry's step, a grant, the PR's fix) is a new session in the
    // same worktree, which keeps the list.
    let escalation = item
        .route
        .as_ref()
        .is_some_and(|route| route.pending().is_some());
    if in_flight
        && !escalation
        && item
            .checked_ignored
            .as_ref()
            .is_some_and(|list| list.worktree == name.as_str())
    {
        item.checked_ignored = None;
    }
    // The row is the start's: an Agent's start stays the Agent (its name, Tier and result
    // rule follow its role, Ruling 2C-P7).
    let role = item.worker.as_ref().and_then(|worker| worker.role);
    // An Agent's one escalation step (a `retry`'s) is its own Worker's flag (spec §8.6): its
    // row keeps it.
    let escalated = item.worker.as_ref().is_some_and(|worker| worker.escalated);
    item.worker = Some(Worker {
        id: Some(job.clone()),
        session_id: Some(session_id.clone()),
        host: Some(host.clone()),
        role,
        escalated,
        conflict: *conflict,
        ..Worker::new(state, *port)
    });
    let stop = if in_flight {
        // A doc queued for the Worker while it started keeps its line (final review M3).
        item.next = if queued {
            WorkerName::of_item(item).map(|name| relay::waits_for_turn(&name))
        } else {
            None
        };
        item.add_line(now, worker_line(name, *port));
        Vec::new()
    } else {
        vec![Work::Stop {
            item: id.clone(),
            id: job.clone(),
            then: None,
        }]
    };
    Some(stop)
}

/// What a confirmed stop of Item `id`'s Worker commits: the work that waited on it, when it
/// still fits the Item (I5): a start whose slot the Item still holds (a live Worker with no
/// id), a resume of the session its live Worker still has. None else: the Item moved on.
fn stopped_then(state: &HudState, id: &ItemId, then: Option<&Work>) -> Option<Patch> {
    let worker = state.items.get(id)?.worker.as_ref()?;
    let then = then?;
    let fits = match then {
        Work::Dispatch { item, .. } => item == id && worker.state.is_live() && worker.id.is_none(),
        Work::Resume {
            item, session_id, ..
        } => {
            item == id
                && worker.state.is_live()
                && worker.session_id.as_deref() == Some(session_id.as_str())
        }
        // The merged PR's Worker stopped (it is no longer live): its clean up goes.
        Work::CleanUp { item, .. } => item == id,
        Work::Rate { .. }
        | Work::ReadRequest { .. }
        | Work::ReadChanges { .. }
        | Work::QuickRead { .. }
        | Work::DeepReview { .. }
        | Work::DropPrRef { .. }
        | Work::Trust { .. }
        | Work::CloneRepo { .. }
        | Work::TrustAtConnect { .. }
        | Work::ReadAccess { .. }
        | Work::Stop { .. }
        | Work::Tail { .. }
        | Work::Relay { .. }
        | Work::Serve { .. }
        | Work::Qa { .. }
        | Work::ServeQa { .. }
        | Work::StopQa { .. }
        | Work::RunQa { .. }
        | Work::RunDeepQa { .. }
        | Work::CheckQaReady { .. }
        | Work::ReadReport { .. }
        | Work::FindIssues { .. }
        | Work::Comment { .. }
        | Work::CreateIssues { .. }
        | Work::ReadDepends { .. }
        | Work::ReadBlocker { .. }
        | Work::Hold(_)
        | Work::HoldCard { .. }
        | Work::CheckHold { .. }
        | Work::ReadPr { .. }
        | Work::Resolve { .. }
        | Work::RequestReviews { .. }
        | Work::Reply { .. }
        | Work::ReadLogs { .. }
        | Work::FetchBase { .. }
        | Work::PushShots { .. }
        | Work::DesignCheck { .. }
        | Work::Merge { .. }
        | Work::Claim { .. }
        | Work::MoveDone { .. }
        | Work::MoveReview { .. }
        | Work::CatchUpCard { .. }
        | Work::CloseIssue { .. }
        | Work::ReadUmbrella { .. }
        | Work::ReadYourPart { .. }
        | Work::Split(_)
        | Work::ClassifyAgain { .. }
        | Work::ReadWindows { .. }
        | Work::WakeAt { .. }
        | Work::PurgeLog { .. }
        | Work::ReviewPlan { .. }
        | Work::RunChecks { .. }
        | Work::RunReview { .. }
        | Work::RunOwnCommand { .. }
        | Work::AskFreshAgent { .. }
        | Work::RunOwnReview { .. }
        | Work::Push { .. }
        | Work::OpenPr { .. }
        | Work::EditPr { .. }
        | Work::StartCi { .. }
        | Work::SubmitReview { .. }
        | Work::ReadBranch { .. }
        | Work::DeleteBranch { .. }
        | Work::ReadSetup { .. }
        | Work::ReadFlowFile { .. }
        | Work::DraftIssue { .. }
        | Work::CreateIssue { .. }
        | Work::CreateTakeOverIssue { .. } => false,
    };
    fits.then(|| Patch {
        work: vec![then.clone()],
        ..Patch::default()
    })
}

/// What the poll read of a followed Worker ([`WorkerEvent::Row`]): its row (none: gone), its
/// transcript's tail (none: not read), and its job state's `needs` (F8).
#[derive(Clone, Copy)]
struct RowRead<'a> {
    row: Option<&'a AgentRow>,
    tail: Option<&'a TranscriptTail>,
    needs: Option<&'a str>,
}

/// What a poll's read of Item `id`'s Worker commits (Task 12), by where its turn is
/// (`agents::turn`); none when the Item has no live Worker, the row is another session's,
/// or nothing is new.
///
/// - **Ended**: the tail's last text is hashed (`TextHash::of_text`); equal to
///   `worker.lastResult`, nothing (I1: the same tail twice, a copy's old result line). Else
///   by `WorkerResult::parse`, the hash stored in the same commit: `PR:` makes the Worker
///   `done` and the Item `in-review` with its PR (D16: no review, every gate `na`), `next`
///   `""`, the line "PR #<n> opened: <url>"; `QUESTION:` asks a `text` Question with the
///   Worker's own `recommended` (D29), or a `choice` of its options or of Yes and No
///   (`worker_question`, issue #62), the Worker `blocked`, `next` "waits for your answer",
///   with `notify`; `READY:`, `FIXED:` and `QA:` write their line ("ready at <sha12>", "fixed
///   at <sha12>", "QA: <url> @ <sha>"; a `QA:` with no `qa-serve:` before it reads as `READY:`,
///   Ruling R28), make the Worker `blocked` and go to the Checks step (P1 Task 9,
///   [`checks_begin`]): one [`Work::RunChecks`], whose pass ([`checks_go_on`]) asks a `QA:`
///   end's QA ([`Work::Serve`] of its repository and, with no dev server or a URL `n/a`,
///   [`Work::Qa`] at once; `next` [`relay::WAITS_FOR_QA_PLAN`]), starts the engine's QA server
///   ([`qa_serve`]), goes to the publish, or ends a PR's fix round. Any other end
///   (`BLOCKED:`, none) is Task 13's: nothing, nothing stored.
/// - **Waits on the user** with no `waitingFor` word and no pending call in the tail: the turn
///   ended (claude 2.1.318 shows an ended turn `blocked`/`idle`), read as an end.
/// - **A resume that ran**: once a resume's row was read busy (`ResumeTurn::working`), the
///   ended turn read next is that resume's, acted on even when its text repeats the one acted
///   on before (issue #143: the Worker asks its question again after the answer), never a
///   Worker left `working` with its session idle and its queue waiting for a turn that ended.
/// - **Waits on the user** otherwise: a wait Question (`waits`: a `permission` Question, with
///   no rule when none clears the call, or an input-wait `text` Question; `held_call::held`,
///   the tail's pending call else the job state's `needs`, tells a permission wait from an
///   input wait), the Worker `blocked`, asked once per wait: the wait's text and held call are
///   hashed into
///   `worker.lastResult`, so the same wait is not asked again, also after a `dismiss`; a
///   Worker a working row freed meanwhile is `blocked` again on the same wait, no Question.
/// - **Settled** (`working`/`idle`: booting or ended): an ended turn as above when the tail
///   ended with no call pending, but for a delivered or resumed-once Worker's row over the
///   text acted on (a resume booting over the old end; a planner's whose new turn was read
///   `working` is acted on); the no-result path when its transcript is not found (sent only
///   past the start timeout); else nothing. Any resume whose row stays so with no new end in
///   its tail, or reads ended over the text acted on (issue #143), never read busy, for
///   [`ResumeTurn::NO_TURN_MS`] never ran: the Item is
///   `blocked` ([`WorkerRead::no_new_turn`], the P2 try 2).
/// - **Gone** (no row) over the text acted on, with no resume or restart in flight and no
///   resume waiting for its bound: an end with no result line, so the resume once, then "worker
///   failed twice" ([`WorkerRead::gone_with_no_new_turn`], issue #132): never `working` for ever
///   with no agent.
/// - **Working**: a `blocked` Worker works again (the user answered in the terminal):
///   `working`, `next` cleared, its open wait Question gone (a dismissed one too).
///
/// After the result rule of an ended turn (also one with nothing new), the Item's queue is
/// delivered (Plan 2B Task 6, [`WorkerRead::delivered`]); a `done` or `failed` Worker's row
/// (a [`Work::Tail`] after a message) is read for its queue alone.
fn worker_row(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    RowRead { row, tail, needs }: RowRead<'_>,
    facts: &WorkerFacts<'_>,
) -> Option<Patch> {
    let Some(read) = WorkerRead::of(state, inbox, id, row, facts) else {
        // A `done` or `failed` Worker is read only for its queue (a `Work::Tail` after a
        // message, Ruling 2B-U4): its ended turn delivers it, nothing else.
        let read = WorkerRead::of_ended(state, inbox, id, row, facts)?;
        if turn_told(row, tail, false) != Turn::Ended {
            // Its row works or waits on a call: the queue waits for its turn (final review M5).
            return read.waits_for_turn();
        }
        return Some(read.delivered(Patch::default(), row, tail))
            .filter(|patch| *patch != Patch::default());
    };
    let worker = read.worker;
    // A relay in flight (an Allow's or a Deny's stop and resume) is the Worker's next step:
    // the row it leaves behind (held on the decided call, then stopped with no result line
    // in its tail) is not read until the resume's row lands (`Resumed` clears `pending`).
    // The resume once needs no such guard: its ended text's hash is stored already.
    if worker.delivered && matches!(worker.pending, Some(PendingWork::Resume { .. })) {
        return None;
    }
    // Any resume whose row stays `working`/`idle`, or reads ended (a `done` row, the stopped
    // row its sessionId still names, issue #143), with no new end in its tail (booting, a
    // copy's first tail over the held call, or the old turn's end over the text acted on) and
    // was never read busy within its bound never ran: blocked, never a silent wait (the P2 try
    // 2 waited 61 minutes so, issue #143 55 minutes on an answer's relay). A tail that ended on
    // a new text is that resume's turn, read below; a transcript not found takes the
    // no-result path.
    let over_old_text = tail
        .and_then(|tail| tail.last_text.as_deref())
        .map(TextHash::of_text)
        .as_ref()
        == read.last_result;
    let new_end = tail.is_some_and(TranscriptTail::settled_ended) && !over_old_text;
    let no_new_end = match turn(row) {
        Turn::Settled => !new_end,
        _ => turn_told(row, tail, false) == Turn::Ended && over_old_text,
    };
    if no_new_end
        && tail.is_some_and(|tail| tail.found)
        && worker
            .resume_turn
            .as_ref()
            .is_some_and(|turn| turn.never_ran(read.now))
    {
        return read.no_new_turn();
    }
    // A busy row after a resume: its turn runs, so the bound above no longer applies.
    let runs = turn(row) == Turn::Working
        && row.is_some_and(|row| row.status.is_some())
        && worker
            .resume_turn
            .as_ref()
            .is_some_and(|turn| !turn.working);
    let patch = match turn_told(row, tail, false) {
        // A try past twice its wall-clock budget is stopped (spec §8.9): FAIL `over time`.
        Turn::Working if read.over_time() => read.stopped_over_time(),
        // A planner's delivered resume works: its next ended turn is a new one (Task 7).
        Turn::Working if planner::marks_its_resume(worker, read.plan()) => read.resume_works(),
        // So does a fix round's resume of the Item's own Worker (P2 Task 7, `FixTurn`).
        Turn::Working if worker.fix_turn.as_ref().is_some_and(|turn| !turn.working) => {
            read.fix_turn_works()
        }
        Turn::Working => (worker.state == WorkerState::Blocked)
            .then(|| read.works_again())
            .flatten(),
        Turn::WaitsOnUser(_) => read.waits(row, tail?, needs),
        // A settled row's tail read as any end (claude 2.1.318 left an ended turn
        // `working`/`idle` in the 2B try; the result rule dedupes its text, and a re-read still
        // delivers the queue or a `qa` answer). But a delivered Worker's row, or a resume
        // once's (`resumed`, after an end with no result line), over the text acted on boots a
        // resume over the old end: not yet. A planner's resume whose new turn was read
        // `working` is past booting: its end is that turn's, also when it repeats the plan.
        Turn::Ended
            if turn(row) == Turn::Settled
                && (worker.delivered || worker.resumed)
                && !read.fix_turn_is_new()
                && !read.resume_turn_ran(row)
                && !planner::new_turn_seen(worker, read.plan())
                && over_old_text =>
        {
            None
        }
        // A turn that ended: a row that says so, a wait with no word and no pending call (it sits
        // at its prompt: claude 2.1.318 shows an ended turn `blocked`/`idle`, the 2A real try)
        // or a settled row whose tail ended (`turn_told`).
        Turn::Ended => read.ended_tail(tail, row),
        // A transcript not found: the poll sends it only once the start timeout passed (a
        // session that never wrote one, final review I3): the no-result path.
        Turn::Settled if tail.is_some_and(|tail| !tail.found) => read.ended_tail(tail, row),
        // A booting session's, which frees no `blocked` Worker: only a busy row does.
        Turn::Settled => None,
    };
    // Issue #132: a session gone with no new end, which no rule above moves, is never left
    // `working` with no agent.
    let patch = patch.or_else(|| read.gone_with_no_new_turn(row, tail, over_old_text));
    if runs {
        Some(read.resume_runs(patch))
    } else {
        patch
    }
}

/// What the Worker's row and tail, read for the user's `approval` of a `permission` Question
/// (`event`, a [`WorkerEvent::Relay`]), commit (spec §4 step 2). Nothing
/// once the doc is taken (a second read of it). A Question gone or asked again is
/// `superseded` (`item skipped` after a skip); a Worker no longer live, or whose row is gone,
/// mid-turn, ended or waits on no call is noted `"<name> no longer waits"`, nothing else; a
/// Worker held on another call is noted `"<name> now waits on another call"`, the decided
/// Question removed (its call was never relayed) and that call asked ([`WorkerRead::waits`]).
/// Else the decision is relayed: the Worker's row is stopped, then its session resumed with
/// `relay::approved_text` and the call's grant (a named copy, `relay::relay_argv`: its rules,
/// or Safe auto until the next step for a Question asked with no rule, D12) or with
/// `relay::denied_text` and no grant (in place), kept in `worker.pending` so a relay the
/// engine dies in runs once; the doc is noted `allowed_note` or `denied_note`, the answered
/// Question stays (the HUD shows it Allowed or Denied), the Worker `working` with
/// `delivered`, the Item's `next` `""` and the line "allowed: <command>", "allowed in safe
/// auto until the next step: <command>" or "denied: <command>" (with " (remote: <device>)"
/// for a paired device's, `relay::decided_line`). The held call is the tail's pending call,
/// else the job state's `needs` (`held_call::held`, F8).
fn relay_landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    event: &WorkerEvent,
    facts: &WorkerFacts<'_>,
) -> Option<Patch> {
    let now = facts.now;
    let WorkerEvent::Relay {
        inbox: inbox_id,
        question: qid,
        decision,
        row,
        tail,
        needs,
    } = event
    else {
        return None;
    };
    let (decision, row, tail, needs) = (*decision, row.as_ref(), tail.as_ref(), needs.as_deref());
    let doc = inbox.get(inbox_id).filter(|doc| doc.done_at().is_none())?;
    let noted = |note: &str| Patch {
        inbox: taken(inbox_id, doc, now, Some(note.to_owned())),
        ..Patch::default()
    };
    let Some(asked) = state
        .questions
        .get(qid)
        .filter(|asked| approves(doc, qid, asked))
    else {
        return Some(noted(gone_note(state, qid)));
    };
    // Another approval relayed while this one's read ran (two cards) decided the call.
    if decided_before(inbox, inbox_id, qid, asked) {
        return Some(noted(SUPERSEDED));
    }
    let name = state.items.get(id).and_then(WorkerName::of_item)?;
    // No longer waits: nothing relayed. The Question stays, so the HUD shows the note, but
    // as an open wait (`open_waits`), which the Worker's next Row event (a working row
    // that frees it, or an ended turn) removes (M4).
    let moved_on = || noted(&relay::no_longer_waits(&name));
    // The read's row is a snapshot: a Worker the state already has working again (a poll's
    // row that landed first), or with a resume in flight, no longer waits on the call.
    let Some(read) = WorkerRead::of(state, inbox, id, row, facts).filter(|read| {
        read.worker.state == WorkerState::Blocked
            && !matches!(read.worker.pending, Some(PendingWork::Resume { .. }))
    }) else {
        return Some(moved_on());
    };
    let turn = row.map_or(Turn::Ended, |row| turn(Some(row)));
    let held = tail.and_then(|tail| held_call::held(row, tail, needs));
    let worktree = worktree_of_row(row);
    match relay::on_approval(asked, &turn, held.as_ref(), decision, &worktree) {
        Approval::MovedOn => Some(moved_on()),
        Approval::AnotherCall => {
            let mut patch = tail
                .and_then(|tail| read.waits(row, tail, needs))
                .unwrap_or_default();
            // The decided Question goes, also when the other call's wait was asked already.
            patch
                .state
                .get_or_insert_with(|| state.clone())
                .questions
                .remove(qid);
            patch.inbox = noted(&relay::now_waits_on_another_call(&name)).inbox;
            Some(patch)
        }
        Approval::Relay { command, grant } => {
            let via = match doc {
                InboxDoc::Approval { via, .. } => via.as_ref(),
                _ => None,
            };
            let line = relay::decided_line(decision, grant.as_ref(), &command, via);
            let (text, note) = match decision {
                Decision::Allow => (relay::approved_text(&command), relay::allowed_note(&name)),
                Decision::Deny => (relay::denied_text(&command), relay::denied_note(&name)),
            };
            let (next, work) = relayed_to_worker(state, id, row, text, grant, line, now)?;
            Some(Patch {
                state: Some(next),
                inbox: noted(&note).inbox,
                work: work.into_iter().collect(),
                ..Patch::default()
            })
        }
    }
}

/// `state` with Item `id`'s Worker resumed with `text` (and an Allow's grant, `rule`): its row
/// stopped first while it lives (`row`), the resume kept in `worker.pending`, the Worker
/// `working` with `delivered`, the Item's `next` `""` and the history line `line`; and that
/// work. None without a Worker or a session.
fn relayed_to_worker(
    state: &HudState,
    id: &ItemId,
    row: Option<&AgentRow>,
    text: String,
    rule: Option<Grant>,
    line: String,
    now: &Timestamp,
) -> Option<(HudState, Option<Work>)> {
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let worker = item.worker.as_mut()?;
    worker.state = WorkerState::Working;
    worker.delivered = true;
    worker.pending = Some(PendingWork::Resume {
        stop: worker
            .id
            .clone()
            .filter(|_| row.is_some_and(AgentRow::is_live)),
        session_id: worker.session_id.clone()?,
        text,
        since: u64::try_from(now.epoch_millis()).ok(),
        rule,
        docs: Vec::new(),
    });
    let work = pending_work(id, worker, false);
    item.next = Some(String::new());
    item.add_line(now, line);
    Some((next, work))
}

/// The note of an `approval` whose Question `qid` is gone or asked again: `item skipped`
/// after its Item's skip, else `superseded`.
fn gone_note(state: &HudState, qid: &QuestionId) -> &'static str {
    if of_a_skipped_item(state, qid) {
        ITEM_SKIPPED
    } else {
        SUPERSEDED
    }
}

/// What a row read of the `approval` `doc` that gave up commits: while the doc waits, its
/// Question stands as asked and the Worker lives, the Item's `next` says
/// [`relay::relay_unread`], and the next poll of the Worker's wait hands the read out again
/// ([`WorkerRead::waits`]); a Question gone or asked again takes the doc `superseded`
/// (`item skipped` after a skip); nothing else.
fn relay_unread(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    doc: &InboxId,
    qid: &QuestionId,
    now: &Timestamp,
) -> Option<Patch> {
    let waiting = inbox.get(doc).filter(|doc| doc.done_at().is_none())?;
    let as_asked = state
        .questions
        .get(qid)
        .is_some_and(|asked| approves(waiting, qid, asked));
    if !as_asked {
        // The Question went meanwhile (a dismiss, a later wait): no poll hands the read out
        // again, so the approval ends here.
        return Some(Patch {
            inbox: taken(doc, waiting, now, Some(gone_note(state, qid).to_owned())),
            ..Patch::default()
        });
    }
    let mut next = state.clone();
    let item = next
        .items
        .get_mut(id)
        .filter(|item| has_live_worker(item))?;
    let line = relay::relay_unread(&WorkerName::of_item(item)?);
    if item.next.as_deref() == Some(line.as_str()) {
        return None;
    }
    item.next = Some(line);
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The untaken `approval`s of Item `id`'s `permission` Questions as asked, each with its
/// Question and decision: those row reads that gave up left waiting, all of them (the relay
/// of the first supersedes a later one of the same Question).
fn waiting_approvals(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<Work> {
    wait_questions(state, id)
        .into_iter()
        .filter_map(|qid| Some((state.questions.get(&qid)?, qid)))
        .flat_map(|(asked, qid)| {
            inbox.iter().filter_map(move |(doc_id, doc)| match doc {
                InboxDoc::Approval { decision, .. }
                    if doc.done_at().is_none() && approves(doc, &qid, asked) =>
                {
                    Some(Work::Relay {
                        item: id.clone(),
                        question: qid.clone(),
                        inbox: doc_id.clone(),
                        decision: *decision,
                    })
                }
                _ => None,
            })
        })
        .collect()
}

/// The last text [`WorkerRead::ended_tail`] reads when a Worker's turn ended with no text to
/// read: a gone row whose transcript is not found, or a transcript with no assistant text.
const NO_TEXT: &str = "no text in its transcript";

/// Why a QA author's `none` cannot be relayed: the Worker has no session to resume.
const QA_NO_SESSION: &str = "the Worker has no session to resume with qa: none";

/// Whether `row` is `worker`'s: its stored job id, else its sessionId.
fn owns_row(worker: &Worker, row: &AgentRow) -> bool {
    worker.id.as_deref() == Some(row.id.as_str())
        || (row.session_id.is_some() && worker.session_id == row.session_id)
}

/// What a Worker's event is read under, beside the state and the inbox: the commit's clock
/// and whether the write guard is on.
#[derive(Clone, Copy)]
struct WorkerFacts<'a> {
    now: &'a Timestamp,
    /// The whole workspace while the rules run on one view: a review item of another batch may
    /// hold the Item's PR (`commands::may_escalate`).
    whole: &'a HudState,
    /// The write guard is on (U18): an escalation is held as a "would start" line, and a
    /// `QA:` line asks no author ([`guard::QA_HELD`]).
    guarded: bool,
}

/// What [`worker_row`] reads one followed Worker against.
struct WorkerRead<'a> {
    state: &'a HudState,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    id: &'a ItemId,
    name: WorkerName,
    last_result: Option<&'a TextHash>,
    worker_state: WorkerState,
    worker: &'a Worker,
    now: &'a Timestamp,
    /// The write guard is on (U18).
    guarded: bool,
    /// As [`WorkerFacts::whole`].
    whole: &'a HudState,
}

impl<'a> WorkerRead<'a> {
    /// The read of Item `id`'s live Worker against `row`; none when the Item has no live
    /// Worker, or `row` is another session's.
    fn of(
        state: &'a HudState,
        inbox: &'a BTreeMap<InboxId, InboxDoc>,
        id: &'a ItemId,
        row: Option<&AgentRow>,
        facts: &WorkerFacts<'a>,
    ) -> Option<Self> {
        let live = state.items.get(id)?;
        let worker = live
            .worker
            .as_ref()
            .filter(|worker| worker.state.is_live())?;
        if !row.is_none_or(|row| owns_row(worker, row)) {
            return None;
        }
        Some(WorkerRead {
            state,
            inbox,
            id,
            name: WorkerName::of_item(live)?,
            last_result: worker.last_result.as_ref(),
            worker_state: worker.state,
            worker,
            now: facts.now,
            guarded: facts.guarded,
            whole: facts.whole,
        })
    }
}

impl<'a> WorkerRead<'a> {
    /// The read of Item `id`'s ended Worker (`done` or `failed`) with a session, against
    /// `row`, for its queue alone; none when the Item has no such Worker, nothing is queued
    /// for it, or `row` is another session's.
    fn of_ended(
        state: &'a HudState,
        inbox: &'a BTreeMap<InboxId, InboxDoc>,
        id: &'a ItemId,
        row: Option<&AgentRow>,
        facts: &WorkerFacts<'a>,
    ) -> Option<Self> {
        let live = state.items.get(id)?;
        let worker = live.worker.as_ref().filter(|worker| {
            matches!(worker.state, WorkerState::Done | WorkerState::Failed)
                && worker.session_id.is_some()
        })?;
        if relay::queued(state, inbox, id).is_empty() {
            return None;
        }
        if !row.is_none_or(|row| owns_row(worker, row)) {
            return None;
        }
        Some(WorkerRead {
            state,
            inbox,
            id,
            name: WorkerName::of_item(live)?,
            last_result: worker.last_result.as_ref(),
            worker_state: worker.state,
            worker,
            now: facts.now,
            guarded: facts.guarded,
            whole: facts.whole,
        })
    }
}

impl WorkerRead<'_> {
    /// `question` asked of the Item in `next`, under its next id.
    fn ask(&self, next: &mut HudState, question: Question) -> Option<QuestionId> {
        ask(
            next,
            &self.state.questions,
            self.inbox,
            self.id.as_str(),
            question,
        )
    }

    /// The Item's `next` [`relay::waits_for_turn`] while its queue waits for the Worker's
    /// turn to end; none when it says so already.
    fn waits_for_turn(&self) -> Option<Patch> {
        let line = relay::waits_for_turn(&self.name);
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        item.next = Some(line);
        self.note_waiting_answers(item);
        (next != *self.state).then(|| Patch {
            state: Some(next),
            ..Patch::default()
        })
    }

    /// The history line of each answer to the Worker's Question that waits for its turn to end
    /// ([`relay::answer_waits_line`], issue #143), once since the Question was asked: an answer
    /// whose first step was a tail read finds the Worker busy here, not in the take of its doc.
    fn note_waiting_answers(&self, item: &mut Item) {
        for (_, doc) in relay::queued(self.state, self.inbox, self.id) {
            let InboxDoc::Answer {
                question, answer, ..
            } = doc
            else {
                continue;
            };
            let Some(asked) = self.state.questions.get(question) else {
                continue;
            };
            let since = u64::try_from(asked.asked_at().epoch_millis()).ok();
            item.add_once(
                self.now,
                relay::answer_waits_line(answer, &self.name),
                since,
            );
        }
    }

    /// The queued docs a delivery after `patch` carries: those `patch` did not take, but a
    /// message to an ended session that ran on the ceiling card's grant, which is no Yes on the
    /// card (review I2 of Task 6d): it stays queued for a new session on the PR's branch, which
    /// the dispatch after this commit starts ([`dispatched`]).
    fn deliverable(&self, patch: &Patch) -> Vec<InboxId> {
        let granted = patch
            .state
            .as_ref()
            .unwrap_or(self.state)
            .items
            .get(self.id)
            .and_then(|item| item.worker.as_ref())
            .is_some_and(granted_and_ended);
        relay::queued(self.state, self.inbox, self.id)
            .into_iter()
            .map(|(doc, _)| doc)
            .filter(|doc| !patch.inbox.contains_key(doc))
            .filter(|doc| {
                !(granted && matches!(self.inbox.get(doc), Some(InboxDoc::Message { .. })))
            })
            .collect()
    }

    /// `patch`, the ended turn's (its row `row`, its tail `tail`), with the Item's queue
    /// delivered (spec §4, D10, Ruling 2B-P4): the docs `relay::queued` finds, in order, as
    /// one stop and one resume. A turn ended on `QA:` holds the queue (Ruling 2B-U1) until
    /// that plan's `qa` answer waits (`relay::qa_relay`, Task 8): then the resume's text is
    /// `relay::qa_answer_text` of its lines, the queue after it, the answer taken
    /// `relay::sent_to` and any other answer to the plan that waited `SUPERSEDED`, and the
    /// engine's QA server stopped ([`Work::StopQa`], bounded resources Task 11); the `qa`
    /// Question stays in the state (answered, as `qa::round_of` counts it). Once that `qa`
    /// Question is asked and no answer waits (issue #86), the queue goes at once behind
    /// `relay::qa_wait_text`, the Worker marked `answers_at_qa`: its reply ends at that card
    /// again ([`WorkerRead::replied_at_qa`]). Nothing is
    /// delivered when the queue is empty and no `qa` answer waits, the turn ended
    /// on `QA:` with none while its plan is written, the Worker has work in flight, or
    /// the patch replaced, stopped or restarts it (an escalation: the new Worker gets the
    /// queue at its first ended turn). The resume once this patch makes takes the docs along
    /// (one resume: `CONTINUE` then the words). Else the Worker's row is stopped while it
    /// lives, then its session resumed with the docs (`Work::Resume { text: "", docs }`), kept
    /// in `worker.pending`; the Worker `working` with `delivered`, the Item's `next` `""`.
    /// Each doc is taken `relay::sent_to`, or `relay::resumed` for a `done` or `failed`
    /// Worker, and a `failed` one also gets the history line "resumed <name>" (Ruling
    /// 2B-U4) and loses its resume-once mark (Ruling 2B-U12); its Class stays.
    fn delivered(
        &self,
        mut patch: Patch,
        row: Option<&AgentRow>,
        tail: Option<&TranscriptTail>,
    ) -> Patch {
        // A `QA:` end holds the queue for the `qa:` relay (2B-U1), which goes once its plan's
        // `qa` answer waits (Task 8).
        let result = self.result_line(tail);
        let at_qa = self.qa_end(&patch, result.as_ref());
        let qa = at_qa.as_ref().and_then(|(url, sha)| {
            relay::qa_relay(self.state, self.inbox, self.id, url, sha)
                .filter(|relay| !patch.inbox.contains_key(&relay.doc))
        });
        // Issue #86: at its open QA card the queue goes before the verdict, behind
        // `relay::qa_wait_text`; while the plan is written it still waits (the plan lands on a
        // `blocked` Worker only).
        let at_card = at_qa.is_some() && qa.is_none() && self.waits_at_its_qa_card(&patch);
        let held = match result {
            _ if at_qa.is_some() => qa.is_none() && !at_card,
            Some(WorkerResult::Blocked(_)) => self.checks_the_blocker(&patch),
            _ => false,
        };
        // While its checks run or it publishes, the queue waits (a resume would race them).
        if held || self.runs_its_checks(&patch) || self.worker.held || self.worker.pending.is_some()
        {
            return patch;
        }
        let docs = self.deliverable(&patch);
        if docs.is_empty() && qa.is_none() {
            return patch;
        }
        let restarts = patch.work.iter().any(|work| match work {
            Work::Dispatch { .. } => true,
            Work::Stop { then, .. } => !matches!(then.as_deref(), Some(Work::Resume { .. })),
            _ => false,
        });
        if restarts {
            return patch;
        }
        let mut next = patch.state.take().unwrap_or_else(|| self.state.clone());
        // The Worker works again: its open On Hold proposal goes (Review Focus 3).
        hold::drop_worker_proposals(&mut next, self.inbox, self.id);
        let Some(item) = next.items.get_mut(self.id) else {
            patch.state = Some(next);
            return patch;
        };
        let Some(worker) = item.worker.as_mut() else {
            patch.state = Some(next);
            return patch;
        };
        let ended = matches!(worker.state, WorkerState::Done | WorkerState::Failed);
        let failed = worker.state == WorkerState::Failed;
        // The resume once again, as on a fresh start (Ruling 2B-U12).
        worker.resumed &= !failed;
        let once = match worker.pending.as_mut() {
            // The resume once this patch made: one resume serves it and the queue.
            Some(PendingWork::Resume {
                rule: None,
                docs: along,
                ..
            }) if along.is_empty() && qa.is_none() && !at_card => {
                along.clone_from(&docs);
                true
            }
            Some(_) => {
                patch.state = Some(next);
                return patch;
            }
            None => false,
        };
        if !once {
            let Some(session_id) = worker.session_id.clone() else {
                patch.state = Some(next);
                return patch;
            };
            worker.pending = Some(PendingWork::Resume {
                stop: worker
                    .id
                    .clone()
                    .filter(|_| row.is_some_and(AgentRow::is_live)),
                session_id,
                text: match (&qa, &at_qa) {
                    (Some(relay), _) => relay::qa_relay_text(relay),
                    (None, Some((url, sha))) if at_card => relay::qa_wait_text(url, sha),
                    _ => String::new(),
                },
                since: u64::try_from(self.now.epoch_millis()).ok(),
                rule: None,
                docs: docs.clone(),
            });
        }
        worker.answers_at_qa |= at_card;
        worker.state = WorkerState::Working;
        worker.delivered = true;
        let work = pending_work(self.id, worker, false);
        // The resume once's own work is replaced by the one that carries the docs.
        patch
            .work
            .retain(|work| !matches!(work, Work::Resume { .. } | Work::Stop { then: Some(_), .. }));
        // Bounded resources, Task 11: the QA card is answered, so its QA server stops.
        let stop = answered_qa(self.id, item, at_qa.filter(|_| qa.is_some()), self.now);
        patch.work.extend(work.into_iter().chain(stop));
        item.next = Some(String::new());
        let note = if ended {
            relay::resumed(&self.name)
        } else {
            relay::sent_to(&self.name)
        };
        if failed {
            item.add_line(self.now, relay::resumed(&self.name));
        }
        self.answer_lines(item, &docs);
        self.take_delivered(&mut patch, qa, docs, &note);
        patch.state = Some(next);
        patch
    }

    /// Each answer among the delivered `docs` written on `item`'s history as
    /// [`relay::answer_sent_line`] (issue #143): the history shows the answer went to the Worker.
    fn answer_lines(&self, item: &mut Item, docs: &[InboxId]) {
        for answer in docs.iter().filter_map(|doc| match self.inbox.get(doc) {
            Some(InboxDoc::Answer { answer, .. }) => Some(answer),
            _ => None,
        }) {
            item.add_line(self.now, relay::answer_sent_line(answer, &self.name));
        }
    }

    /// Whether the Item's `next` in `patch` (else in the state) says what its Worker's
    /// `BLOCKED:` line names is read (Task 10): its queue waits for that read, whose outcome
    /// asks the proposal of a Worker that still waits; once it is asked, a delivery resumes
    /// the Worker and drops it. (A held Worker's queue waits for the resume that continues it.)
    fn checks_the_blocker(&self, patch: &Patch) -> bool {
        patch
            .state
            .as_ref()
            .unwrap_or(self.state)
            .items
            .get(self.id)
            .and_then(|item| item.next.as_deref())
            .is_some_and(|next| hold::checking_reason(next).is_some())
    }

    /// The Item (in `patch`, else in the state) as this read leaves it.
    fn item_after<'p>(&'p self, patch: &'p Patch) -> Option<&'p Item> {
        patch
            .state
            .as_ref()
            .unwrap_or(self.state)
            .items
            .get(self.id)
    }

    /// The URL and commit of the turn's `QA:` end (`result`) when it is a QA end, after a
    /// `qa-serve:` message (Ruling R28); none for one read as `READY:`, and any other end. A
    /// Worker that waits at its open QA card after its reply to a message (issue #86) ended on
    /// that reply: its wait is the Item's last `QA:` line (`qa::qa_line_of`).
    fn qa_end(&self, patch: &Patch, result: Option<&WorkerResult>) -> Option<(String, String)> {
        match result {
            Some(WorkerResult::Qa { url, sha, .. })
                if self.item_after(patch).is_some_and(checks::qa_serving) =>
            {
                Some((url.clone(), sha.clone()))
            }
            _ if self.waits_at_its_qa_card(patch) => {
                self.item_after(patch).and_then(qa::qa_line_of)
            }
            _ => None,
        }
    }

    /// Whether the Item (in `patch`, else in the state) waits at its open QA card: `next`
    /// [`relay::WAITS_FOR_YOUR_QA`] after a `qa-serve:` message.
    fn waits_at_its_qa_card(&self, patch: &Patch) -> bool {
        self.item_after(patch).is_some_and(|item| {
            item.next.as_deref() == Some(relay::WAITS_FOR_YOUR_QA) && checks::qa_serving(item)
        })
    }

    /// Issue #86: the Worker's turn after a message that reached it at its open QA card
    /// (`answers_at_qa`, which this turn clears), ended on `text` with `result`. No result line,
    /// or its same `QA:` line, is its reply: the line "<name>: <reply>", the Worker `blocked`
    /// at that card again, `next` [`relay::WAITS_FOR_YOUR_QA`]; no Checks, no QA author. Any
    /// other result line goes the result rules (false).
    fn replied_at_qa(&self, item: &mut Item, text: &str, result: Option<&WorkerResult>) -> bool {
        if !item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.answers_at_qa)
        {
            return false;
        }
        let waits_again = replies_at_its_card(item, result);
        let Some(worker) = item.worker.as_mut() else {
            return false;
        };
        worker.answers_at_qa = false;
        if !waits_again {
            return false;
        }
        worker.delivered = false;
        worker.resumed = false;
        worker.state = WorkerState::Blocked;
        item.add_line(
            self.now,
            format!("{}: {}", self.name, relay::reply_line(text)),
        );
        item.next = Some(relay::WAITS_FOR_YOUR_QA.to_owned());
        true
    }

    /// The result line the turn that ended with the last text `text` ended on, when it stops
    /// its session (bounded resources, Task 12): the Item's own Worker (no Agent), a
    /// result line ([`WorkerResult::parse`]) that is no reply at its open QA card
    /// ([`replies_at_its_card`]) and no usage cut (the agent tool's own message, or a
    /// `BLOCKED: usage limit`: the Worker is resumed after the reset).
    fn ends_on_a_result(&self, text: &str) -> Option<WorkerResult> {
        if self.worker.role.is_some() || usage_hold::cut_at_the_limit(text) {
            return None;
        }
        let result = WorkerResult::parse(text)?;
        let at_its_card = self.worker.answers_at_qa
            && self
                .state
                .items
                .get(self.id)
                .is_some_and(|item| replies_at_its_card(item, Some(&result)));
        let limit = matches!(&result, WorkerResult::Blocked(reason) if usage_hold::reports_the_limit(reason));
        (!at_its_card && !limit).then_some(result)
    }

    /// `patch`, the commit of a turn that ended on a result line ([`Self::ends_on_a_result`]),
    /// with the stop of the Worker's session ([`turn_end_stop`]) added: so an idle session holds
    /// no memory, and the next round resumes it by its session id as before. Not while one of
    /// the Item's permission cards is open (the call it holds is the user's to decide), nor
    /// when the commit already stops, restarts or resumes the Worker (an escalation, a send-back,
    /// a delivery, the checks' own message): those carry the session on.
    fn stopped_at_turn_end(&self, mut patch: Patch, result: &WorkerResult) -> Patch {
        let carried_on = patch.work.iter().any(|work| {
            matches!(
                work,
                Work::Stop { .. } | Work::Dispatch { .. } | Work::Resume { .. }
            )
        });
        let permission_open = open_waits(self.state, self.inbox, self.id)
            .iter()
            .any(|qid| {
                matches!(
                    self.state.questions.get(qid),
                    Some(Question::Permission { .. })
                )
            });
        if carried_on || permission_open {
            return patch;
        }
        let stop = self
            .state
            .items
            .get(self.id)
            .zip(self.item_after(&patch))
            .and_then(|pair| {
                turn_end_stop(self.id, pair, matches!(result, WorkerResult::Qa { .. }))
            });
        patch.work.extend(stop);
        patch
    }

    /// Whether the Item (in `patch`, else in the state) runs its checks
    /// (`checks::running_at`) or publishes (`publish::publishing`, P1 Task 10).
    fn runs_its_checks(&self, patch: &Patch) -> bool {
        self.item_after(patch).is_some_and(|item| {
            checks::running_at(item).is_some()
                || publish::publishing(item)
                || fix_round::answering(item.next.as_deref())
        })
    }

    /// Takes the docs a delivery sent into `patch`: the `qa` answer `qa` relays, noted
    /// `relay::sent_to` (Ruling 2B-P7), and the other answers to its plan that waited,
    /// `SUPERSEDED`; each queued doc of `docs` noted `note`.
    fn take_delivered(
        &self,
        patch: &mut Patch,
        qa: Option<relay::QaRelay>,
        docs: Vec<InboxId>,
        note: &str,
    ) {
        let (answer, later) = qa.map_or((None, Vec::new()), |relay| (Some(relay.doc), relay.later));
        let notes = answer
            .into_iter()
            .map(|doc| (doc, relay::sent_to(&self.name)))
            .chain(docs.into_iter().map(|doc| (doc, note.to_owned())))
            .chain(later.into_iter().map(|doc| (doc, SUPERSEDED.to_owned())));
        for (doc, note) in notes {
            if let Some(queued) = self.inbox.get(&doc) {
                patch
                    .inbox
                    .extend(taken(&doc, queued, self.now, Some(note)));
            }
        }
    }

    /// A `blocked` Worker whose row works again moves on: `working`, `next` cleared, and its
    /// open wait Question gone (`open_waits`; a dismissed one is gone already: the
    /// Worker moving on clears it all the same, the user's decision of 2026-11-04). A decided
    /// `permission` Question stays: the HUD shows it Allowed or Denied (until a session its
    /// relay did not start lands, `forget_relayed`).
    fn works_again(&self) -> Option<Patch> {
        let mut next = self.state.clone();
        for open in open_waits(self.state, self.inbox, self.id)
            .into_iter()
            .chain(hold::open_worker_proposals(self.state, self.inbox, self.id))
        {
            next.questions.remove(&open);
        }
        let item = next.items.get_mut(self.id)?;
        item.next = None;
        set_worker_state(item, WorkerState::Working);
        self.note_waiting_answers(item);
        Some(Patch {
            state: Some(next),
            ..Patch::default()
        })
    }

    /// A wait on the user: one Question per wait (user-flow P2 Task 6: no terminal). A held
    /// call (`held_call::held`: the tail's pending call, else the job state's `needs`, F8,
    /// Review Focus 1) asks the `permission` Question (`relay::permission_question`: its kind
    /// and target, its rules, its Always), with the history line "asked: permission <tool>:
    /// <command>". The same call held again after its relay (`relayed_wait`) asks a new card:
    /// after an Allow with no rule and no Always (`relay::HELD_AGAIN`, the next fallback: the
    /// rule did not clear it, F10, D12), after a Deny as at first. A row that waits on
    /// "permission prompt" whose call neither names (`HeldCall::Unread`, Ruling R32; the poll
    /// sends it after three reads that found none) asks a card with no rule and no Always, its
    /// reason `relay::unread_reason`. No held call (or
    /// `AskUserQuestion`) is an input wait: the `text` Question "<agent> asks: <its last text>"
    /// ([`input_wait`]), whose answer is queued for the Worker (`relay::queued`); a queued doc
    /// is delivered at once by a stop and a resume of the waiting session
    /// ([`WorkerRead::delivered`]). A wait asked already (its key in `worker.lastResult`) asks
    /// nothing: a dismissed card is not asked again, and a Worker a working row freed meanwhile
    /// waits again. Each Question names the Worker's current id (Ruling 2B-U8), and replaces
    /// the Item's Question of the wait before (open, or answered).
    fn waits(
        &self,
        row: Option<&AgentRow>,
        tail: &TranscriptTail,
        needs: Option<&str>,
    ) -> Option<Patch> {
        let held = held_call::held(row, tail, needs);
        if held.is_none()
            && let Some(delivery) = self.delivers_the_queue(row, tail)
        {
            return Some(delivery);
        }
        let key = wait_key_of(tail, held.as_ref());
        let next_line = if held.is_some() {
            WAITS_FOR_PERMISSION
        } else {
            WAITS_FOR_ANSWER
        };
        let relayed = held.as_ref().and_then(|held| self.relayed_wait(held));
        if relayed.is_none() && self.last_result == Some(&key) {
            if let Some(again) = self.read_again(next_line) {
                return Some(again);
            }
            // The same wait, asked already: no new Question (a dismissed card is not asked
            // again), but a Worker a working row freed meanwhile waits again (Task 12 review).
            if self.worker_state != WorkerState::Working {
                return None;
            }
            let mut next = self.state.clone();
            let item = next.items.get_mut(self.id)?;
            item.next = Some(next_line.to_owned());
            set_worker_state(item, WorkerState::Blocked);
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        let worktree = worktree_of_row(row);
        let (question, line) = if let Some(call) = &held {
            let pending = tail.pending.as_ref();
            let cwd = pending
                .and_then(|pending| pending.cwd.clone())
                .unwrap_or_else(|| worktree.to_string_lossy().into_owned());
            let reason = pending.and_then(|pending| relay::reason_of(&pending.input));
            let question = relay::permission_question(
                (self.id, &self.name, self.worker.id.as_deref()),
                call,
                (&cwd, &worktree),
                reason,
                relayed == Some(Decision::Allow),
                self.now,
            );
            let line = match (call.tool(), call.command()) {
                ("", _) => UNREAD_LINE.to_owned(),
                (tool, "") => format!("asked: permission {tool}"),
                (tool, command) => format!("asked: permission {tool}: {command}"),
            };
            (question, line)
        } else {
            let question = input_wait(
                self.id,
                &self.name,
                tail.last_text.as_deref(),
                &row.map_or_else(String::new, row_evidence),
                self.now,
            );
            let line = asked_line(&question);
            (question, line)
        };
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        item.next = Some(next_line.to_owned());
        item.add_line(self.now, line);
        set_worker_state(item, WorkerState::Blocked);
        if let Some(worker) = item.worker.as_mut() {
            worker.last_result = Some(key);
        }
        // One wait Question per Worker: a new wait's replaces the one before, answered or not.
        for before in wait_questions(self.state, self.id) {
            next.questions.remove(&before);
        }
        let qid = self.ask(&mut next, question)?;
        Some(Patch {
            state: Some(next),
            asked: vec![qid],
            ..Patch::default()
        })
    }

    /// The decision relayed on the call the Worker is held on again (Ruling 2B-P3): the Item's
    /// `permission` Question still in the state about the same call (`relay::same_call`)
    /// whose approval was relayed (`relay::relayed_questions`); none when there is none. Only
    /// the copy the relay started holds such a Question: a later session's landing removes
    /// it (`forget_relayed`, final review I1).
    fn relayed_wait(&self, held: &HeldCall) -> Option<Decision> {
        relay::relayed_questions(self.state, self.inbox, self.id)
            .into_iter()
            .find(|(qid, _)| {
                self.state
                    .questions
                    .get(qid)
                    .is_some_and(|asked| relay::same_call(asked, held))
            })
            .map(|(_, decision)| decision)
    }

    /// The delivery of the Item's queue to a Worker that waits for input (user-flow P2 Task
    /// 6): the answer to its input-wait Question, and any message, go at once as one stop and
    /// one resume of the waiting session ([`WorkerRead::delivered`]); none when nothing is
    /// queued or nothing can go yet.
    fn delivers_the_queue(&self, row: Option<&AgentRow>, tail: &TranscriptTail) -> Option<Patch> {
        if relay::queued(self.state, self.inbox, self.id).is_empty() {
            return None;
        }
        Some(self.delivered(Patch::default(), row, Some(tail)))
            .filter(|patch| *patch != Patch::default())
    }

    /// The same wait, its approval's row read given up ([`relay_unread`]): the read is handed
    /// out again, once per give-up (`next` back to the wait's `next_line`, so a read in flight
    /// is not handed out twice). None otherwise.
    fn read_again(&self, next_line: &str) -> Option<Patch> {
        let unread = relay::relay_unread(&self.name);
        let gave_up = self
            .state
            .items
            .get(self.id)
            .is_some_and(|item| item.next.as_deref() == Some(unread.as_str()));
        if self.worker_state != WorkerState::Blocked || !gave_up {
            return None;
        }
        let relays = waiting_approvals(self.state, self.inbox, self.id);
        if relays.is_empty() {
            return None;
        }
        let mut next = self.state.clone();
        next.items.get_mut(self.id)?.next = Some(next_line.to_owned());
        Some(Patch {
            state: Some(next),
            work: relays,
            ..Patch::default()
        })
    }

    /// An ended turn whose tail is `tail` (none: not read): its last text through
    /// [`WorkerRead::ended`]. With no text to read (a gone row whose transcript is not found,
    /// no assistant text) it ended with no result: the no-result path, once per resume
    /// (nothing while the resume once is in flight, `worker.pending`), so such a Worker is
    /// resumed once, then failed, and never followed as `working` for ever.
    fn ended_tail(&self, tail: Option<&TranscriptTail>, row: Option<&AgentRow>) -> Option<Patch> {
        if let Some(text) = tail
            .filter(|tail| tail.found)
            .and_then(|tail| tail.last_text.as_deref())
        {
            // The result rule first, then the queue (spec §4): a tail with nothing new still
            // delivers what waits.
            let landed = self.ended(text, row);
            let result_ends_it = landed.as_ref().and_then(|_| self.ends_on_a_result(text));
            let patch = self.delivered(landed.unwrap_or_default(), row, tail);
            // The stop comes after the delivery: a bare stop among the work would read as a
            // restart, and the queue would wait.
            let patch = match &result_ends_it {
                Some(result) => self.stopped_at_turn_end(patch, result),
                None => patch,
            };
            return Some(patch).filter(|patch| *patch != Patch::default());
        }
        if self.worker.pending.is_some() {
            return None;
        }
        let next = self.state.clone();
        let patch = self.no_result_end(next, NO_TEXT, TextHash::of_text(NO_TEXT), row)?;
        Some(self.delivered(patch, row, tail))
    }

    /// An ended turn whose last text is `text` (its row `row`): its result line, once. The
    /// text's hash is stored whatever it leads to, so the same tail (a copy's first tail
    /// holds the original's entries) is never acted on twice. An Agent's turn is read by its
    /// role's rule, before and instead of a Worker's result line (Ruling 2C-P7): its `QA:`,
    /// `PR:` or `QUESTION:` is no result. A Worker's turn the agent tool cut at the usage limit
    /// is [`Self::cut_at_the_limit`]'s (issue #128).
    fn ended(&self, text: &str, row: Option<&AgentRow>) -> Option<Patch> {
        let hash = TextHash::of_text(text);
        // The text acted on last is not acted on again, but a planner's after a resume
        // delivered to it (Task 8's revise): its revised plan may repeat the last one.
        if self.last_result == Some(&hash)
            && !planner::acts_again(self.worker, self.plan(), self.now)
            && !self.fix_turn_is_new()
            && !self.resume_turn_ran(row)
        {
            return None;
        }
        match self.worker.role {
            Some(_) => self.agent_ended(text, hash, row),
            None if usage_hold::cut_at_the_limit(text) => {
                self.cut_at_the_limit(self.state.clone(), text, hash)
            }
            None => self.worker_ended(text, hash, row),
        }
    }

    /// The Item's own Worker's ended turn, its last text `text` hashed `hash` (its row
    /// `row`): its result line ([`WorkerResult::parse`]), or the no-result path.
    fn worker_ended(&self, text: &str, hash: TextHash, row: Option<&AgentRow>) -> Option<Patch> {
        let result = WorkerResult::parse(text);
        let now = self.now;
        let mut next = self.state.clone();
        let mut asked = Vec::new();
        let mut work = Vec::new();
        let item = next.items.get_mut(self.id)?;
        if self.replied_at_qa(item, text, result.as_ref()) {
            return Some(self.ended_at_card(next, hash));
        }
        if self.after_delivery(item, text, result.is_some()) {
            return Some(self.ended_patch(next, hash, asked, work));
        }
        let Some(result) = result else {
            return self.no_result_end(next, text, hash, row);
        };
        // A result line lands: the resume-once mark goes (Ruling 2A-P8), and so does the last
        // message an earlier `BLOCKED:` turn left (a resumed Worker's turn is a new one; a
        // `BLOCKED:` writes its own below).
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
            worker.last_message = None;
        }
        // Right after the user's Deny of this Worker's call, a `BLOCKED:` is the Worker's
        // answer to it: the Item is blocked, no escalation (Ruling 2B-U7).
        let after_deny = self.worker.delivered
            && matches!(result, WorkerResult::Blocked(_))
            && relay::denied_last(self.state, self.inbox, self.id);
        // Issue #115: the new PR text of a commit's end edits the open PR beside its work.
        let (mut disputed, edited) = (None, new_pr_text(item, &result, text));
        match result {
            // Issue #62: a `choice` of the Worker's options, or of Yes and No, else free text,
            // unless the Worker can answer it itself (issues #79 and #115: [`send_back`]).
            WorkerResult::Question(line) if let Some(r) = send_back(self.id, item, &line, now) => {
                work.extend(r);
            }
            WorkerResult::Question(line) => {
                let question = line.asked(self.id, &self.name, now);
                set_worker_state(item, WorkerState::Blocked);
                item.next = Some(WAITS_FOR_ANSWER.to_owned());
                item.add_line(now, asked_line(&question));
                asked.push(self.ask(&mut next, question)?);
            }
            // The agent's commit goes to the Checks step (P1 Task 9), then on: its QA, the
            // publish (Task 10), or a PR's follow (Task 11 pushes and answers after it).
            // A `QA:` end is a QA end only after a `qa-serve:` message (Ruling R28); one
            // without it (an old prompt, an old store) reads as `READY:` at its commit.
            WorkerResult::Qa { url, sha, text } if checks::qa_serving(item) => {
                keep_pr_text(item, text);
                item.add_line(now, format!("QA: {url} @ {sha}"));
                work.extend(self.to_checks(item, &sha));
            }
            // In an open fix round a `READY:` end is the round's `FIXED:` end (the merge try,
            // P1: a Worker the round started ended so, its `Reply` blocks above): its replies are
            // taken as `FIXED:`'s, never dropped, so no paid round asks the same thread again.
            WorkerResult::Ready { sha, text }
                if item.pr.as_ref().is_some_and(|pr| pr.open_round.is_some()) =>
            {
                item.add_line(now, worker::ready_line(&sha));
                let replies = worker::replies_in(&text);
                if let Some(round) = item.pr.as_mut().and_then(|pr| pr.open_round.as_mut()) {
                    for line in round.take_replies(&replies) {
                        item.add_line(now, line);
                    }
                }
                work.extend(self.to_checks(item, &sha));
            }
            // Issue #32: the answer to a `pr-text:` message is the PR text again, no code:
            // before the PR opens, at the commit asked about, the publish again (the checks
            // passed on it); on an open PR, the PR's edit (no round); a new commit goes to the
            // checks as any.
            WorkerResult::Ready { sha, text } if publish::pr_text_waits(item).is_some() => {
                let asked = publish::pr_text_waits(item).flatten().map(str::to_owned);
                let old = item
                    .worker
                    .as_ref()
                    .and_then(|worker| worker.pr_text.clone());
                keep_pr_text(item, publish::retitled(old.as_deref(), &text));
                item.add_line(now, worker::ready_line(&sha));
                if item.pr.is_some() {
                    work.extend(self.edit_pr(item));
                } else if asked.is_some_and(|at| checks::same_commit(&at, &sha)) {
                    work.extend(publish_begin(self.id, item, &sha, now));
                } else {
                    work.extend(self.to_checks(item, &sha));
                }
            }
            // Issue #88: a `READY:` end of the notes round answers it as `FIXED:` would; its
            // text is the PR text only when it names a title.
            WorkerResult::Ready { sha, text } if item.notes_round.waits() => {
                item.notes_round.answer(&worker::replies_in(&text));
                if publish::pr_text(Some(&text)).0.is_some() {
                    keep_pr_text(item, text);
                }
                item.add_line(now, worker::ready_line(&sha));
                work.extend(self.to_checks(item, &sha));
            }
            WorkerResult::Qa { sha, text, .. } | WorkerResult::Ready { sha, text } => {
                keep_pr_text(item, text);
                item.add_line(now, worker::ready_line(&sha));
                work.extend(self.to_checks(item, &sha));
            }
            WorkerResult::Fixed {
                sha,
                replies,
                disputes: blocks,
            } => match self.fixed_end(item, &sha, &replies, &blocks) {
                Ok(checks) => work.extend(checks),
                Err(found) => disputed = Some((sha, found)),
            },
            WorkerResult::Blocked(reason) => {
                // Its FAIL may come later (the proposal's No, a blocker read that failed): the
                // hand-over carries this turn's last message (spec §8.6), and the proposal
                // shows the issue the Worker drafted in it (issue #151).
                if let Some(worker) = item.worker.as_mut() {
                    worker.last_message = Some(routing::kept_blocked(text).to_owned());
                }
                return self.blocked(next, &reason, after_deny, hash, asked);
            }
        }
        if let Some(end) = disputed {
            asked.extend(self.ask_disputes(&mut next, end));
        }
        work.extend(self.edit_with(&mut next, edited));
        Some(self.ended_patch(next, hash, asked, work))
    }

    /// The Item's Worker's `FIXED: <sha>` end with its `Reply <key>:` blocks `replies` and its
    /// `Dispute R<k>:` blocks `blocks`: the line "fixed at <sha12>", the replies kept for the
    /// push (P1 Task 11; a key the round did not give is a line), then its Checks; or, when a
    /// block disputes a blocking finding of the review's round (issue #31), the disputes, whose
    /// cards ask at once: the end is no fix round, and nothing runs until the user rules.
    fn fixed_end(
        &self,
        item: &mut Item,
        sha: &str,
        replies: &[(worker::ThreadKey, String)],
        blocks: &[(worker::ThreadKey, String)],
    ) -> Result<Vec<Work>, disputes::Found> {
        item.add_line(self.now, worker::fixed_line(sha));
        // Issue #88: the end of the notes round keeps each `Reply N<k>:` as a note's reason.
        let others;
        let replies = if item.notes_round.waits() {
            others = item.notes_round.answer(replies);
            others.as_slice()
        } else {
            replies
        };
        let dropped = match item.pr.as_mut().and_then(|pr| pr.open_round.as_mut()) {
            Some(round) => round.take_replies(replies),
            None => replies
                .iter()
                .map(|(key, _)| fix_round::unknown_key(&key.to_string()))
                .collect(),
        };
        for line in dropped {
            item.add_line(self.now, line);
        }
        match disputes::disputed(self.state, self.inbox, item, blocks, self.now) {
            Some(found) => Err(found),
            None => Ok(self.to_checks(item, sha)),
        }
    }

    /// The dispute cards of the Item's end at `sha` (`found`), asked in `next`
    /// (`disputes::ask_disputes`); none when one could not be asked.
    fn ask_disputes(
        &self,
        next: &mut HudState,
        (sha, found): (String, disputes::Found),
    ) -> Vec<QuestionId> {
        disputes::ask_disputes(
            self.state,
            self.inbox,
            (self.id, next),
            (&sha, found),
            self.now,
        )
        .unwrap_or_default()
    }

    /// The Item's Worker ended on `BLOCKED: <reason>` (`after_deny`: right after the user's
    /// Deny, Ruling 2B-U7; the turn's text hashed `hash`), into `next` (2C-U11, Task 10):
    /// its On Hold proposal first. The Worker `blocked` (its turn ended: it holds no slot,
    /// D24, and is carried as live), `worker.blocked_after_deny` kept for the No, the line
    /// "blocked: <reason>" (the ` | repo: ` part aside), `next` `hold::checking_blocker` and
    /// a [`Work::ReadBlocker`] of what the line names, whose outcome asks the proposal. A
    /// reason whose proposal of this Item the user answered No before (an Opus Worker after
    /// the Sonnet's No), or an Item with no issue (a request's), goes the 2A path at once
    /// ([`blocked_end`]).
    fn blocked(
        &self,
        mut next: HudState,
        reason: &str,
        after_deny: bool,
        hash: TextHash,
        asked: Vec<QuestionId>,
    ) -> Option<Patch> {
        let now = self.now;
        let item = next.items.get_mut(self.id)?;
        let repo = item.repo_name();
        let line = repo.as_ref().map(|repo| hold::blocked_line(reason, repo));
        let shown = line
            .as_ref()
            .map_or_else(|| reason.to_owned(), |line| line.reason.clone());
        set_worker_state(item, WorkerState::Blocked);
        if let Some(worker) = item.worker.as_mut() {
            worker.blocked_after_deny = after_deny;
        }
        item.add_line(now, format!("{}{shown}", hold::BLOCKED_LINE));
        // Issue #78: the usage limit blocks no Item: no On Hold proposal, no escalation. The
        // Worker is resumed after the reset; the probe reads the windows first when the
        // reading does not show the limit.
        if usage_hold::reports_the_limit(&shown) {
            let reads = repo.filter(|_| usage_hold::limit_resets(self.state, now).is_none());
            let work = if let Some(repo) = reads {
                item.next = Some(usage_hold::READS_THE_USAGE.to_owned());
                vec![Work::ReadWindows { repo }]
            } else {
                resume_after_the_limit(&mut next, self.inbox, self.id, now)?
            };
            return Some(self.ended_patch(next, hash, asked, work));
        }
        let read = item
            .issue_key()
            .zip(line)
            .filter(|(_, line)| !hold::answered_no(self.state, self.inbox, self.id, &line.reason));
        let Some((key, line)) = read else {
            // Under the write guard the escalation is a "would start" line (U18).
            let ended = blocked_end(
                self.state,
                self.inbox,
                self.id,
                &mut next,
                (Trigger::Blocked, &shown),
                now,
                (self.guarded, self.whole),
            );
            return Some(self.failed_patch(next, hash, asked, ended));
        };
        item.next = Some(hold::checking_blocker(reason));
        let work = vec![Work::ReadBlocker {
            item: self.id.clone(),
            key,
            line,
        }];
        Some(self.ended_patch(next, hash, asked, work))
    }

    /// The Worker result line `tail`'s last text ends on; none for an Agent's end, which is
    /// no Worker result line (nothing of it holds the queue).
    fn result_line(&self, tail: Option<&TranscriptTail>) -> Option<WorkerResult> {
        let text = tail.and_then(|tail| tail.last_text.as_deref())?;
        self.worker
            .role
            .is_none()
            .then(|| WorkerResult::parse(text))
            .flatten()
    }

    /// An Agent's ended turn (`worker.role`), its last text `text` hashed `hash` (its row
    /// `row`), read by the Agent's rule, never as a Worker's result line (Ruling 2C-P7).
    /// `BLOCKED: <reason>` blocks the Item at once with that reason, the Agent `failed`: no
    /// escalation step and no paid second start (the user's ruling of 2026-11-15; `retry` is
    /// the user's way to try a stronger model), never a card, and no On Hold proposal (its
    /// block is about its step, not the Item's work), Ruling 2C-P9. Any other end, a `QA:`, `PR:` or
    /// `QUESTION:` line too, is a turn with no result: the resume once, then "worker failed
    /// twice". The Research session's report (`research::parse`: above a last `REPORT: done`)
    /// is [`WorkerRead::reported`]; a report it refuses blocks the Item as its `BLOCKED:` does,
    /// both reading "research: <reason>". The design
    /// Agent's `PROPOSALS:` block (`design::parse`) is [`WorkerRead::proposed`]; a block it
    /// refuses blocks the Item as its `BLOCKED:` does, both reading "no proposals: <reason>".
    /// On a Research Item with a write made or in flight from its report
    /// (`research::may_report_again` false: a message resumed its done session), every end of
    /// the session is a reply ([`WorkerRead::replied`]).
    fn agent_ended(&self, text: &str, hash: TextHash, row: Option<&AgentRow>) -> Option<Patch> {
        let mut refused = None;
        match self.worker.role {
            Some(Role::Cause) => {
                let made = self
                    .state
                    .items
                    .get(self.id)
                    .is_some_and(|item| !research::may_report_again(item));
                if made {
                    return self.replied(text, hash);
                }
                match research::parse(text) {
                    Some(Ok(report)) => return self.reported(text, report, hash),
                    Some(Err(reason)) => refused = Some(reason),
                    None => {}
                }
            }
            // The Brainstorm session's turn (P4 Task 8): its last `QUESTION:`, `APPROACHES:` or
            // `DESIGN:` block asks its card; once the design is approved (a write made or in
            // flight, or the Item done) every end is a reply.
            Some(Role::Brainstorm) => {
                let approved = self
                    .state
                    .items
                    .get(self.id)
                    .is_some_and(|item| !brainstorm::may_ask_again(item));
                if approved {
                    return self.replied(text, hash);
                }
                match brainstorm::parse(text) {
                    Some(Ok(turn)) => return self.brainstormed(text, turn, hash),
                    Some(Err(reason)) => refused = Some(reason),
                    None => {}
                }
            }
            Some(Role::Design) => match design::parse(text) {
                Some(Ok(proposals)) => return self.proposed(text, &proposals, hash),
                Some(Err(reason)) => refused = Some(reason),
                None => {}
            },
            // The planner's plan (spec §4): above a last `PLAN: done`; one over 32 KiB, or
            // empty, blocks the Item as its `BLOCKED:` does, both "no plan: <reason>".
            // A plan over 32 KiB goes back to the planner once to shorten (issue #147).
            Some(Role::Plan) => match planner::parse(text) {
                Some(Ok(plan)) => return self.planned(text, plan, hash),
                Some(Err(planner::NoPlan::TooLarge(plan))) if !self.size_sent_back() => {
                    return self.too_large(text, plan, hash);
                }
                Some(Err(no_plan)) => refused = Some(no_plan.reason()),
                None => {}
            },
            None => {}
        }
        let blocked = refused.or_else(|| match WorkerResult::parse(text) {
            Some(WorkerResult::Blocked(reason)) => Some(reason),
            _ => None,
        });
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        if self.after_delivery(item, text, blocked.is_some()) {
            // A planner's reply leaves its plan as it was: a review the reply's turn may have
            // lost (a verdict dropped while it worked) is asked again. A plan whose card waits
            // has none under review (`reviewing` none), so it asks nothing.
            let review = item
                .plan
                .as_ref()
                .filter(|plan| !plan.is_approved())
                .and_then(|plan| plan.reviewing)
                .filter(|_| self.worker.role == Some(Role::Plan))
                .map(|round| Work::ReviewPlan {
                    item: self.id.clone(),
                    round,
                });
            return Some(self.ended_patch(next, hash, Vec::new(), review.into_iter().collect()));
        }
        let Some(reason) = blocked else {
            let work = self.no_result(item, text, row);
            return Some(self.ended_patch(next, hash, Vec::new(), work.into_iter().collect()));
        };
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Failed);
        item.class = Class::Blocked;
        item.next = Some(match self.worker.role {
            Some(Role::Cause) => research::research_blocked(&reason),
            Some(Role::Brainstorm) => brainstorm::brainstorm_blocked(&reason),
            Some(Role::Design) => design::no_proposals(&reason),
            Some(Role::Plan) => planner::no_plan(&reason),
            None => reason.clone(),
        });
        item.add_line(self.now, format!("{}{reason}", hold::BLOCKED_LINE));
        Some(self.ended_patch(next, hash, Vec::new(), Vec::new()))
    }

    /// The planner's turn ended on `plan` (its last text `text`, hashed `hash`, spec §4): the
    /// plan stored over the Item's (a revise round keeps its rounds, `WorkPlan::written`) with
    /// its round `reviewing`, the planner `done` with its session kept (a revise resumes it),
    /// `next` cleared, the line "plan written (<k> KiB)", and [`Work::ReviewPlan`] of that round.
    /// A card over its flow's word limit (`plan_card::PlanShape`, step 5's, P4 Task 9) whose
    /// plan had no shorten round yet gets it instead of the review (user-flow P2): the planner
    /// is resumed with
    /// [`planner::shorten_text`] (`to_the_planner`), nothing under review; its next plan is
    /// reviewed whatever its count. A plan that names a tool a Worker lacks
    /// (`worker_tools::named_in`, issue #93) gets one round of its own the same way, with
    /// [`worker_tools::tools_round_text`], once no shorten round is due; its next plan is reviewed
    /// whatever it names. Any open Plan card of the text this replaces goes. Under
    /// the write guard no shorten round and no review runs (the line
    /// [`plan_review::WOULD_REVIEW`]): the plan waits under review, and the first Board commit
    /// without the guard reviews it (`plan_review::reviews_again`).
    fn planned(&self, text: &str, plan: String, hash: TextHash) -> Option<Patch> {
        let flow = flow::of_item(self.state, self.inbox, self.state.items.get(self.id)?);
        let shape = plan_card::PlanShape::of(&flow);
        // Issue #148: a plan from a planner resumed on its block frees the Item.
        let freed = planner::freed_by_its_plan(
            self.id,
            self.state.items.get(self.id)?,
            &self.state.questions,
            self.inbox,
        );
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        if freed {
            item.class = Class::Todo;
        }
        // The reply's line after a delivery (a revise's resume); a result, so no resume once.
        self.after_delivery(item, text, true);
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Done);
        // The cell this planner ran on, before its Worker ends: its review reads it (T8).
        let ran_on = worker::tier_of(item, &bounds_of(self.inbox, &item.repo));
        let plan = WorkPlan {
            planner_ran_on: ran_on,
            ..WorkPlan::written(plan, item.plan.as_ref())
        };
        let round = plan.rounds;
        let words = plan_card::card_of(
            &plan.text,
            &item.title,
            plan_card::PlanReview::Approve { minor: 0 },
            shape,
        )
        .words;
        let shorten = !plan.shortened && shape.over(words);
        // Issue #93: one round for a tool a Worker lacks, after the shorten round.
        let lacks = if plan.tools_sent_back {
            Vec::new()
        } else {
            worker_tools::named_in(&plan.text)
        };
        item.add_line(self.now, planner::plan_written(&plan.text));
        item.plan = Some(plan);
        item.next = None;
        // A Plan card asked of the text this replaces goes: an Approve would start the Worker
        // on a plan the user never read (a message to the planner rewrote it).
        for open in plan_card::open_cards(self.state, self.inbox, self.id) {
            next.questions.remove(&open);
        }
        let work = if self.guarded {
            let item = next.items.get_mut(self.id)?;
            item.add_line(self.now, plan_review::WOULD_REVIEW.to_owned());
            Vec::new()
        } else if shorten {
            let item = next.items.get_mut(self.id)?;
            let plan = item.plan.as_mut()?;
            plan.shortened = true;
            plan.reviewing = None;
            item.add_line(self.now, plan_review::shortened(words));
            to_the_planner(
                self.id,
                item,
                planner::shorten_text(words, shape.word_limit),
                self.now,
            )
        } else if !lacks.is_empty() {
            let item = next.items.get_mut(self.id)?;
            let plan = item.plan.as_mut()?;
            plan.tools_sent_back = true;
            plan.reviewing = None;
            item.add_line(self.now, worker_tools::tools_sent_back(&lacks));
            to_the_planner(
                self.id,
                item,
                worker_tools::tools_round_text(&lacks),
                self.now,
            )
        } else {
            vec![Work::ReviewPlan {
                item: self.id.clone(),
                round,
            }]
        };
        let mut patch = self.ended_patch(next, hash, Vec::new(), work);
        patch.events.push(
            RoutingEvent::Plan {
                item: self.id.clone(),
                round,
                outcome: routing::PlanOutcome::Written,
            }
            .at(self.now),
        );
        Some(patch)
    }

    /// Whether the Item's plan had its size round already ([`WorkPlan::size_sent_back`]).
    fn size_sent_back(&self) -> bool {
        self.state
            .items
            .get(self.id)
            .and_then(|item| item.plan.as_ref())
            .is_some_and(|plan| plan.size_sent_back)
    }

    /// The planner's turn ended on `plan`, over [`planner::MAX_PLAN_BYTES`], and the plan had
    /// no size round yet (issue #147): the plan stored over the Item's, never under review, the
    /// line [`planner::size_sent_back`], and the planner resumed with [`planner::size_text`]
    /// (`to_the_planner`). A plan still over the limit after it blocks the Item, "no plan:
    /// <its size and the limit>". Under the write guard nothing is resumed: the Item blocks as
    /// after the round.
    fn too_large(&self, text: &str, plan: String, hash: TextHash) -> Option<Patch> {
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        self.after_delivery(item, text, true);
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Done);
        let bytes = plan.len();
        let plan = WorkPlan {
            size_sent_back: true,
            reviewing: None,
            ..WorkPlan::written(plan, item.plan.as_ref())
        };
        item.plan = Some(plan);
        item.next = None;
        for open in plan_card::open_cards(self.state, self.inbox, self.id) {
            next.questions.remove(&open);
        }
        let item = next.items.get_mut(self.id)?;
        if self.guarded {
            set_worker_state(item, WorkerState::Failed);
            item.class = Class::Blocked;
            let reason = planner::too_large(bytes);
            item.next = Some(planner::no_plan(&reason));
            item.add_line(self.now, format!("{}{reason}", hold::BLOCKED_LINE));
            return Some(self.ended_patch(next, hash, Vec::new(), Vec::new()));
        }
        item.add_line(self.now, planner::size_sent_back(bytes));
        let work = to_the_planner(self.id, item, planner::size_text(bytes), self.now);
        Some(self.ended_patch(next, hash, Vec::new(), work))
    }

    /// The Worker's resume never ran a turn ([`ResumeTurn::never_ran`]): the line "<name>: no
    /// new turn <k> minutes after its resume" and its row stopped, so the line and the state
    /// agree. A planner with a revision (`plan.revising`) rests `done` with its session and not
    /// `delivered`, `next` [`planner::NO_NEW_TURN`]: a `retry` sends the revision again, and
    /// plan-off frees the Item (`planner::blocked_by_its_planner_alone`). Any other Worker is
    /// `failed` with its resume kept (`resumeTurn.sent`), `next`
    /// [`super::item::NO_NEW_TURN`]: a `retry` sends that resume again
    /// (`commands::resume_again`). The Item is `blocked`; one with a PR stays `in-review`, as a
    /// stop that failed leaves it.
    fn no_new_turn(&self) -> Option<Patch> {
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        let minutes = ResumeTurn::NO_TURN_MS / 60_000;
        item.add_line(
            self.now,
            format!(
                "{}: no new turn {minutes} minutes after its resume",
                self.name
            ),
        );
        let revising = self.worker.role == Some(Role::Plan)
            && item
                .plan
                .as_ref()
                .is_some_and(|plan| plan.revising.is_some());
        let worker = item.worker.as_mut()?;
        if revising {
            worker.delivered = false;
            worker.resume_turn = None;
            worker.state = WorkerState::Done;
            item.next = Some(planner::NO_NEW_TURN.to_owned());
        } else {
            worker.state = WorkerState::Failed;
            item.next = Some(super::item::NO_NEW_TURN.to_owned());
        }
        if item.pr.is_none() {
            item.class = Class::Blocked;
        }
        let work = self
            .worker
            .id
            .clone()
            .map(|job| Work::Stop {
                item: self.id.clone(),
                id: job,
                then: None,
            })
            .into_iter()
            .collect();
        Some(Patch {
            state: Some(next),
            work,
            ..Patch::default()
        })
    }

    /// `patch` (none: the state as it is) with the Worker's resume marked as running a turn
    /// (`resumeTurn.working`): its row was read busy, so [`ResumeTurn::never_ran`] no longer
    /// holds.
    fn resume_runs(&self, patch: Option<Patch>) -> Patch {
        let mut patch = patch.unwrap_or_else(|| Patch {
            state: Some(self.state.clone()),
            ..Patch::default()
        });
        let next = patch.state.get_or_insert_with(|| self.state.clone());
        if let Some(turn) = next
            .items
            .get_mut(self.id)
            .and_then(|item| item.worker.as_mut())
            .and_then(|worker| worker.resume_turn.as_mut())
        {
            turn.working = true;
        }
        patch
    }

    /// The Item's work plan, as the state holds it.
    fn plan(&self) -> Option<&WorkPlan> {
        self.state.items.get(self.id)?.plan.as_ref()
    }

    /// A planner's delivered resume read `working` (Task 7): its plan marks it
    /// (`plan.resumeWorking`), so its next ended turn is acted on even when it repeats the last
    /// text (`planner::acts_again`). A blocked planner works again as any Worker.
    fn resume_works(&self) -> Option<Patch> {
        let mut patch = if self.worker.state == WorkerState::Blocked {
            self.works_again()?
        } else {
            Patch {
                state: Some(self.state.clone()),
                ..Patch::default()
            }
        };
        let plan = patch
            .state
            .as_mut()?
            .items
            .get_mut(self.id)?
            .plan
            .as_mut()?;
        plan.resume_working = true;
        Some(patch)
    }

    /// Whether the Item's own Worker's last resume ran a turn (its row read busy since it
    /// landed, `ResumeTurn::working`): the ended turn read now is that new turn, acted on even
    /// when its text repeats the last one acted on (issue #143: the Worker asks its question
    /// again after the answer). Its `ResumeTurn` goes once the turn is acted on, so the same
    /// tail is not acted on twice. Only while its row (`row`) is listed: a session gone over
    /// the old text was ended from outside (a restart, the usage limit) and takes the no-result
    /// path ([`Self::gone_with_no_new_turn`], issue #132).
    fn resume_turn_ran(&self, row: Option<&AgentRow>) -> bool {
        row.is_some()
            && self.worker.role.is_none()
            && self
                .worker
                .resume_turn
                .as_ref()
                .is_some_and(|turn| turn.working)
    }

    /// Whether the Item's own Worker's ended turn read now is a fix round's new turn
    /// (`FixTurn::is_new`): its end is acted on even when its text repeats the last one acted on
    /// (a `FIXED:` at the same commit, Review Focus 4).
    fn fix_turn_is_new(&self) -> bool {
        self.worker.role.is_none()
            && self.worker.delivered
            && self
                .worker
                .fix_turn
                .as_ref()
                .is_some_and(|turn| turn.is_new(self.now))
    }

    /// A fix round's resume of the Item's own Worker works (its row read `working`): its next
    /// ended turn is a new one (`FixTurn::working`). A blocked Worker works again as any.
    fn fix_turn_works(&self) -> Option<Patch> {
        let mut patch = if self.worker.state == WorkerState::Blocked {
            self.works_again()?
        } else {
            Patch {
                state: Some(self.state.clone()),
                ..Patch::default()
            }
        };
        let worker = patch
            .state
            .as_mut()?
            .items
            .get_mut(self.id)?
            .worker
            .as_mut()?;
        if let Some(turn) = worker.fix_turn.as_mut() {
            turn.working = true;
        }
        Some(patch)
    }

    /// The Research session's turn on an Item with a write made from its report ended (its
    /// last text `text`, hashed `hash`): a report or not, it is a reply. Its line after a
    /// delivery, the session `done`; the Item's Class, `next` and report kept, and no card
    /// asked: its answers would make a second issue or comment.
    fn replied(&self, text: &str, hash: TextHash) -> Option<Patch> {
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        self.after_delivery(item, text, true);
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Done);
        Some(self.ended_patch(next, hash, Vec::new(), Vec::new()))
    }

    /// The Research session's turn ended on `report` (its last text `text`, hashed `hash`):
    /// the session `done`, the report kept on the Item and its REPORT card asked
    /// (`research::reported`, the line "research: report ready"), `next` "waits for your
    /// answer".
    fn reported(&self, text: &str, report: research::Report, hash: TextHash) -> Option<Patch> {
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        // The reply's line after a delivery; a result, so no resume once.
        self.after_delivery(item, text, true);
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Done);
        let qid = research::reported(&mut next, self.id, report, self.now)?;
        Some(self.ended_patch(next, hash, vec![qid], Vec::new()))
    }

    /// The Brainstorm session's turn ended on `turn` (its last text `text`, hashed `hash`; P4
    /// Task 8): the session `done` with its session kept (the answer resumes it); every open
    /// card of its own goes but one an untaken answer waits on (one card at a time); a question
    /// or approaches turn asks its `choice` ([`brainstorm::choice_card`]), a design turn keeps
    /// the design and asks the DESIGN card ([`brainstorm::designed`]); `next` "waits for your
    /// answer".
    fn brainstormed(&self, text: &str, turn: brainstorm::Turn, hash: TextHash) -> Option<Patch> {
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        // The reply's line after a delivery; a result, so no resume once.
        self.after_delivery(item, text, true);
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Done);
        let name = WorkerName::of_item(item)?;
        item.add_line(self.now, brainstorm::asked_line(&turn));
        let waits_on_an_answer = |qid: &QuestionId, question: &Question| {
            self.inbox
                .values()
                .any(|doc| doc.done_at().is_none() && super::answers::answers(doc, qid, question))
        };
        next.questions.retain(|qid, question| {
            !(brainstorm::is_card(question) && question.item() == Some(self.id))
                || waits_on_an_answer(qid, question)
        });
        let qid = if let brainstorm::Turn::Design(design) = turn {
            brainstorm::designed(&mut next, self.id, design, self.now)?
        } else {
            let question = brainstorm::choice_card(self.id, name.as_str(), &turn, self.now)?;
            let HudState {
                workspace,
                items,
                questions,
                ..
            } = &mut next;
            let qid = next_question_id(
                self.id.as_str(),
                workspace,
                &self.state.questions,
                self.inbox,
            );
            questions.insert(qid.clone(), question);
            items.get_mut(self.id)?.next = Some(WAITS_FOR_ANSWER.to_owned());
            qid
        };
        Some(self.ended_patch(next, hash, vec![qid], Vec::new()))
    }

    /// The design Agent's turn ended on `proposals` (its last text `text`, hashed `hash`):
    /// their Design artifact's URL added to the Item's links once (issue #26; an older block's
    /// each proposal's URL under its title; 2C-U9: the HUD's Item panel shows them), the pick
    /// `choice` of the next round (`design::next_round`, issue #3) asked with one option per
    /// artboard name and the artifact as its `link` ([`WorkerRead::agent_asked`]), the line
    /// "design: <k> proposals" (from round 2 on ", round <r>").
    fn proposed(&self, text: &str, proposals: &design::Proposals, hash: TextHash) -> Option<Patch> {
        let round = design::next_round(self.state, self.inbox, self.id);
        self.agent_asked(text, hash, design::is_pick, |item| {
            let links = item.links.get_or_insert_with(Vec::new);
            for (label, url) in proposals.links() {
                if !links.iter().any(|link| link.url == url) {
                    links.push(Link {
                        label: label.to_owned(),
                        url: url.to_owned(),
                    });
                }
            }
            item.add_line(self.now, design::proposals_ready(proposals.len(), round));
            design::pick_choice(item, self.id, proposals, round, self.now)
        })
    }

    /// An Agent's turn ended on its result (its last text `text`, hashed `hash`): the Agent
    /// `done`, every open Question of the Item that `is_kind` names deleted (a new result
    /// after a message, 2C-U6: its answer is then superseded), the Question `ask` makes (it
    /// writes its own line on the Item) asked, `next` "waits for your answer".
    fn agent_asked(
        &self,
        text: &str,
        hash: TextHash,
        is_kind: fn(&Question) -> bool,
        ask: impl FnOnce(&mut Item) -> Question,
    ) -> Option<Patch> {
        let mut next = self.state.clone();
        let HudState {
            workspace: run,
            items,
            questions,
            ..
        } = &mut next;
        let item = items.get_mut(self.id)?;
        // The reply's line after a delivery; a result, so no resume once.
        self.after_delivery(item, text, true);
        if let Some(worker) = item.worker.as_mut() {
            worker.resumed = false;
        }
        set_worker_state(item, WorkerState::Done);
        questions.retain(|qid, question| {
            !(is_kind(question) && question.item() == Some(self.id))
                || answered(qid, question, self.inbox)
        });
        let question = ask(item);
        item.next = Some(WAITS_FOR_ANSWER.to_owned());
        let qid = next_question_id(self.id.as_str(), run, &self.state.questions, self.inbox);
        questions.insert(qid.clone(), question);
        Some(self.ended_patch(next, hash, vec![qid], Vec::new()))
    }
    /// The agent's commit `sha` (its `READY:`, `QA:` or `FIXED:` line, written already) goes
    /// to the Checks step ([`checks_begin`]).
    /// The edit of `item`'s open PR with its Worker's new PR text (issue #32): the Worker
    /// `done` (its turn ended; the follow goes on), `next` [`EDITS_THE_PR`], and one
    /// [`Work::EditPr`] of the title and body the PR would open with (`open_pr_work`'s). None
    /// without the PR's head branch.
    fn edit_pr(&self, item: &mut Item) -> Option<Work> {
        set_worker_state(item, WorkerState::Done);
        let work = self.edit_pr_work(item)?;
        item.next = Some(EDITS_THE_PR.to_owned());
        Some(work)
    }

    /// The Item's open PR edited to its Worker's new PR text `text` (issue #115,
    /// [`new_pr_text`]), kept as its PR text in `next`: one [`Work::EditPr`] beside the turn's own
    /// work. None without new text.
    fn edit_with(&self, next: &mut HudState, text: Option<String>) -> Option<Work> {
        let item = next.items.get_mut(self.id)?;
        keep_pr_text(item, text?);
        self.edit_pr_work(item)
    }

    /// The [`Work::EditPr`] of `item`'s open PR with the title and body the PR would open with
    /// (`open_pr_work`'s), and no change to the Item: issue #115's edit runs beside the turn's
    /// own work. None without the PR's head branch.
    fn edit_pr_work(&self, item: &Item) -> Option<Work> {
        let pr = item.pr.as_ref()?;
        let (number, head) = (pr.number, pr.head_ref.clone()?);
        let Work::OpenPr {
            repo, title, body, ..
        } = open_pr_work(self.state, self.inbox, self.id, item, &head)?
        else {
            return None;
        };
        let key = PrKey {
            repo,
            number,
            item: self.id.clone(),
        };
        // Issue #131: a text that names screenshots pushes them first; the edit follows.
        if !shots::files(&body).is_empty() {
            return Some(Work::PushShots {
                item: self.id.clone(),
                key,
                head,
                qa: qa_named_by(self.state, self.inbox, self.id, &body),
                title,
                body,
            });
        }
        Some(Work::EditPr {
            item: self.id.clone(),
            key,
            head,
            title,
            body: shots::pending(&body),
        })
    }

    fn to_checks(&self, item: &mut Item, sha: &str) -> Vec<Work> {
        // The agent's commit is step 7's pass: it ends If it fails' spent Retry of the step
        // (Task 4 re-review).
        item.retried_steps
            .retain(|step| *step != BuiltInStep::Implement);
        // An own step's `step:` message, or its fix round, ended (P4 Task 5); the own steps
        // after implement come first.
        own_steps::session_ended(self.state, self.inbox, item, self.now);
        to_checks_at(
            self.state,
            self.inbox,
            (self.id, item),
            sha,
            (self.guarded, self.now),
        )
    }

    /// Issue #128: a turn the agent tool cut at the usage limit (its last text `text`, hashed
    /// `hash`, the tool's own message: no reply and no result line), into `next`: read as the
    /// Worker's `BLOCKED: usage limit` (issue #78, [`Self::blocked`]), so a delivered fix round
    /// or message is resumed after the reset, never dropped as a reply.
    fn cut_at_the_limit(&self, mut next: HudState, text: &str, hash: TextHash) -> Option<Patch> {
        if let Some(worker) = next
            .items
            .get_mut(self.id)
            .and_then(|item| item.worker.as_mut())
        {
            worker.delivered = false;
        }
        let reason = format!("{}: {}", usage_hold::LIMIT_REPORT, last_line(text));
        self.blocked(next, &reason, false, hash, Vec::new())
    }

    /// The turn after a relay or a delivery (`worker.delivered`), its last text `text`
    /// (`result`: it ends on a result line): its reply goes to `item`'s history as
    /// "<name>: <last line>" (Ruling 2B-P15) and `delivered` is cleared. A delivered
    /// `in-review` Worker with a PR whose reply has no result line stays `done`, the reply's
    /// [`relay::reply_line`] its line (Ruling 2B-U10): true, the turn needs nothing more (no
    /// resume once).
    fn after_delivery(&self, item: &mut Item, text: &str, result: bool) -> bool {
        // A planner's reply to a message (its plan written, no revision sent to it): a reply,
        // never the resume once, as an in-review Worker's (review fix I1a).
        let in_review = (item.class.follows_a_pr() && item.pr.is_some())
            || (self.worker.role == Some(Role::Plan)
                && item
                    .plan
                    .as_ref()
                    .is_some_and(|plan| plan.revising.is_none()));
        let Some(worker) = item.worker.as_mut().filter(|worker| worker.delivered) else {
            return false;
        };
        worker.delivered = false;
        if !result && in_review {
            worker.state = WorkerState::Done;
            item.add_line(
                self.now,
                format!("{}: {}", self.name, relay::reply_line(text)),
            );
            return true;
        }
        item.add_line(self.now, format!("{}: {}", self.name, last_line(text)));
        false
    }

    /// Whether the Item's own Worker, `working` with no work in flight, ran past twice its
    /// try's wall-clock budget (spec §8.9, [`routing::over_budget`]): its clock counts only
    /// while it works, from its session's start (or its fix round's resume).
    fn over_time(&self) -> bool {
        if self.worker.role.is_some()
            || self.worker.state != WorkerState::Working
            || self.worker.pending.is_some()
            || self.worker.id.is_none()
        {
            return false;
        }
        self.state
            .items
            .get(self.id)
            .and_then(|item| item.route.as_ref())
            .is_some_and(|route| {
                routing::over_budget(route.try_clock(), route.ran_on().class, self.now)
                    == routing::BudgetStep::Stop
            })
    }

    /// The try ran past twice its budget (spec §8.6, §8.9): FAIL `over time` through
    /// [`blocked_end`] (no nudge mid-turn: the start prompt named the budget), its live row
    /// stopped (an escalation's stop hands out its new session; a block, at the ceiling too,
    /// stops it alone). The reason names the budget; there is no last message but it. Its
    /// line also names the time that counted (`routing::time_counted`, issue #136).
    fn stopped_over_time(&self) -> Option<Patch> {
        let route = self.state.items.get(self.id)?.route.as_ref()?;
        let class = route.ran_on().class;
        let reason = routing::over_time_reason(class);
        // Issue #136: the line names the time that counted, and the part since the resume.
        let counted = routing::time_counted(route.try_clock(), class, self.now);
        let mut next = self.state.clone();
        let item = next.items.get_mut(self.id)?;
        item.add_line(self.now, format!("{}: {reason}: {counted}", self.name));
        let ended = blocked_end(
            self.state,
            self.inbox,
            self.id,
            &mut next,
            (Trigger::OverTime, &reason),
            self.now,
            (self.guarded, self.whole),
        );
        let mut work = ended.work;
        let stops = work.iter().any(|work| matches!(work, Work::Stop { .. }));
        if !stops && let Some(job) = self.worker.id.clone() {
            work.insert(
                0,
                Work::Stop {
                    item: self.id.clone(),
                    id: job,
                    then: None,
                },
            );
        }
        Some(Patch {
            state: Some(next),
            asked: ended.asked,
            work,
            events: ended.events,
            ..Patch::default()
        })
    }

    /// The Item's own Worker's turn ended with no result line (`text` its last text, hashed
    /// `hash`, its row `row`), on `next`: after the resume once it is a FAIL `stalled` (spec
    /// §8.6, today's "worker failed twice: <the last line>", the line kept as the reason and in
    /// the history) through [`blocked_end`]; else [`WorkerRead::no_result`]. An Agent keeps
    /// "worker failed twice", no step: its `BLOCKED:` blocks at once too (the user's ruling of
    /// 2026-11-15), and only its `retry` steps it up once.
    fn no_result_end(
        &self,
        mut next: HudState,
        text: &str,
        hash: TextHash,
        row: Option<&AgentRow>,
    ) -> Option<Patch> {
        let item = next.items.get_mut(self.id)?;
        if self.worker.role.is_none() && item.worker.as_ref().is_some_and(|w| w.resumed) {
            let line = format!("worker failed twice: {}", last_line(text));
            item.add_line(self.now, line.clone());
            if let Some(worker) = item.worker.as_mut() {
                worker.last_message = Some(routing::kept_last(text).to_owned());
            }
            let ended = blocked_end(
                self.state,
                self.inbox,
                self.id,
                &mut next,
                (Trigger::Stalled, &line),
                self.now,
                (self.guarded, self.whole),
            );
            return Some(self.failed_patch(next, hash, Vec::new(), ended));
        }
        let work = self.no_result(item, text, row);
        Some(self.ended_patch(next, hash, Vec::new(), work.into_iter().collect()))
    }

    /// The Worker's session is gone (`row` none: no row in the agents list) and its transcript
    /// (`tail`, found) ends on the text already acted on (`over_old_text`), with nothing in
    /// flight: no resume or restart pending, and no resume that landed but has not run yet
    /// (that one is [`ResumeTurn::never_ran`]'s bound). Issue #132: a resume's turn that ran,
    /// then was cut by a restart or the usage limit before it wrote a new text, left the Item
    /// `working` for ever with no agent. It is read as an end with no result line
    /// ([`Self::no_result_end`]): the resume once, and a second time the Worker failed twice
    /// (blocked, then its escalation). None in any other case, or when the Worker is not
    /// `working`.
    fn gone_with_no_new_turn(
        &self,
        row: Option<&AgentRow>,
        tail: Option<&TranscriptTail>,
        over_old_text: bool,
    ) -> Option<Patch> {
        let worker = self.worker;
        let waits_for_its_resume = worker
            .resume_turn
            .as_ref()
            .is_some_and(|turn| !turn.working);
        if row.is_some()
            || !over_old_text
            || worker.state != WorkerState::Working
            || worker.pending.is_some()
            || waits_for_its_resume
        {
            return None;
        }
        let text = tail
            .filter(|tail| tail.found)
            .and_then(|tail| tail.last_text.as_deref())?;
        let patch = self.no_result_end(self.state.clone(), text, TextHash::of_text(text), row)?;
        Some(self.delivered(patch, row, tail))
    }

    /// A turn that ended with no result line (`text` its last text, `row` its row): the
    /// first time, the Worker is resumed once with [`CONTINUE`] (stopped first when its row
    /// still lives, so the resume goes on under its id), marked `resumed`, with the line
    /// "resumed <name>"; the second time it failed: `failed`, the Item `blocked` with
    /// "worker failed twice: <the last line>".
    fn no_result(&self, item: &mut Item, text: &str, row: Option<&AgentRow>) -> Option<Work> {
        let worker = item.worker.as_mut()?;
        if worker.resumed {
            let line = format!("worker failed twice: {}", last_line(text));
            worker.state = WorkerState::Failed;
            item.class = Class::Blocked;
            item.next = Some(line.clone());
            item.add_line(self.now, line);
            return None;
        }
        worker.resumed = true;
        let live = row.is_some_and(AgentRow::is_live);
        // Kept until the resume's row lands, so an engine that dies first resumes it then
        // (Task 13 review, I4): the hash stored now would leave the ended row unread.
        worker.pending = Some(PendingWork::Resume {
            stop: self.worker.id.clone().filter(|_| live),
            session_id: self.worker.session_id.clone()?,
            text: CONTINUE.to_owned(),
            since: u64::try_from(self.now.epoch_millis()).ok(),
            rule: None,
            docs: Vec::new(),
        });
        let work = pending_work(self.id, worker, false);
        item.add_line(self.now, format!("resumed {}", self.name));
        work
    }

    /// The patch of a turn that ended at the Worker's open QA card again
    /// ([`WorkerRead::replied_at_qa`]): [`Self::ended_patch`], and, after a restart of its QA
    /// server (issue #84), the card's readiness checked again.
    fn ended_at_card(&self, mut next: HudState, hash: TextHash) -> Patch {
        // Issue #85: a serve of the plan's mode ends with this turn.
        qa_preview::served(&mut next, self.inbox, self.id, self.now);
        let work = qa_ready::after_restart(&mut next, self.inbox, self.id, self.now);
        self.ended_patch(next, hash, Vec::new(), work.into_iter().collect())
    }

    /// The patch of an ended turn: `hash` stored as the Worker's `lastResult`, and the wait
    /// the Worker was asked about over.
    fn ended_patch(
        &self,
        mut next: HudState,
        hash: TextHash,
        asked: Vec<QuestionId>,
        work: Vec<Work>,
    ) -> Patch {
        if let Some(worker) = next
            .items
            .get_mut(self.id)
            .and_then(|item| item.worker.as_mut())
        {
            worker.last_result = Some(hash);
            // The fix round's turn is acted on: the next repeat of its text is the old tail.
            worker.fix_turn = None;
            // So is any resume's: its bound no longer applies.
            worker.resume_turn = None;
        }
        self.without_attach(Patch {
            state: Some(next),
            asked,
            work,
            ..Patch::default()
        })
    }

    /// The patch of an ended turn that failed (spec §8.6's FAIL: [`blocked_end`]'s `ended`, on `next`, `asked` the
    /// turn's own Questions): an escalation's new Worker is a new session, so no hash of the old
    /// one goes with it; else [`WorkerRead::ended_patch`].
    fn failed_patch(
        &self,
        next: HudState,
        hash: TextHash,
        mut asked: Vec<QuestionId>,
        ended: Patch,
    ) -> Patch {
        let restarts = ended.work.iter().any(|work| {
            matches!(
                work,
                Work::Stop { then: Some(_), .. } | Work::Dispatch { .. }
            )
        });
        asked.extend(ended.asked);
        let mut patch = if restarts {
            self.without_attach(Patch {
                state: Some(next),
                asked,
                work: ended.work,
                ..Patch::default()
            })
        } else {
            self.ended_patch(next, hash, asked, ended.work)
        };
        patch.events.extend(ended.events);
        patch
    }

    /// `patch` with the Item's open wait Questions gone ([`open_waits`]): the wait they asked
    /// about is over.
    fn without_attach(&self, mut patch: Patch) -> Patch {
        if let Some(next) = patch.state.as_mut() {
            for open in open_waits(self.state, self.inbox, self.id) {
                next.questions.remove(&open);
            }
        }
        patch
    }
}

/// Whether a Worker's turn, that ended on `result` (none: no result line), is a reply at the
/// open QA card of `item` (issue #86): no result line, or the same `QA:` line as the Item's
/// last (`qa::qa_line_of`). Any other result line goes the result rules.
fn replies_at_its_card(item: &Item, result: Option<&WorkerResult>) -> bool {
    match result {
        None => true,
        Some(WorkerResult::Qa { url, sha, .. }) => {
            qa::qa_line_of(item).is_some_and(|(at, of)| at == *url && of == *sha)
        }
        Some(_) => false,
    }
}

/// The `permission` and input-wait `text` ([`is_input_wait`]) Questions of Item `id`: the
/// Questions of its Worker's waits.
fn wait_questions(state: &HudState, id: &ItemId) -> Vec<QuestionId> {
    state
        .questions
        .iter()
        .filter(|(_, question)| {
            question.item() == Some(id)
                && (matches!(question, Question::Permission { .. }) || is_input_wait(question))
        })
        .map(|(qid, _)| qid.clone())
        .collect()
}

/// The open wait Questions of Item `id`: its input-wait `text` Question, and a `permission` one no
/// `approval` decided yet (a decided one stays, shown Allowed or Denied, until a later wait's
/// Question replaces it). An approval decides it while it waits for its relay or once it was
/// relayed (`relay::relays_the_decision`); one that relayed nothing ("gh-n no longer
/// waits", final review M4) leaves it open, so the next Row event the poll sends for the
/// Worker removes it: a working row (sent once its words change) that frees the `blocked`
/// Worker, or an ended turn, whichever comes first.
fn open_waits(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Vec<QuestionId> {
    wait_questions(state, id)
        .into_iter()
        .filter(|qid| {
            state
                .questions
                .get(qid)
                .is_some_and(|question| match question {
                    Question::Permission { agent, .. } => !inbox.values().any(|doc| {
                        approves(doc, qid, question) && relay::relays_the_decision(doc, agent)
                    }),
                    _ => true,
                })
        })
        .collect()
}

/// The history line of a `permission` Question on a call Jarvis cannot read (Ruling R32).
const UNREAD_LINE: &str = "asked: permission for a call Jarvis cannot read";

/// What identifies one wait on the user: the text before it and the call it holds (the
/// transcript's or the job state's, `held_call::held`), so the same wait is asked once and an
/// ended turn's text never equals it.
fn wait_key_of(tail: &TranscriptTail, held: Option<&HeldCall>) -> TextHash {
    let held = held
        .and_then(|held| serde_json::to_string(held).ok())
        .unwrap_or_default();
    let text = tail.last_text.as_deref().unwrap_or_default();
    TextHash::of_text(&format!("wait\n{text}\n{held}"))
}

/// The folder a Worker's row runs in, its worktree (`cwd`); empty when the row names none.
fn worktree_of_row(row: Option<&AgentRow>) -> PathBuf {
    row.and_then(|row| row.cwd.clone()).unwrap_or_default()
}

/// The input-wait `text` Question of Item `item`'s Worker `name` (`worker::is_input_wait`,
/// user-flow P2 Task 6): "<name> asks: <its last text>" ("<name> waits for your input." with
/// none), and the row's `evidence` after [`INPUT_WAIT_LEAD`], asked at `now`. Its answer is
/// the Worker's (`relay::is_workers_question`).
fn input_wait(
    item: &ItemId,
    name: &WorkerName,
    last_text: Option<&str>,
    evidence: &str,
    now: &Timestamp,
) -> Question {
    let question = match last_text.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => format!("{name} asks: {text}"),
        None => format!("{name} waits for your input."),
    };
    Question::Text {
        item: Some(item.clone()),
        repo: None,
        question,
        recommended: None,
        evidence: format!("{INPUT_WAIT_LEAD} {evidence}"),
        options: Vec::new(),
        draft: None,
        asked_at: now.clone(),
    }
}

/// The input-wait Question's evidence: what the row showed.
fn row_evidence(row: &AgentRow) -> String {
    let word = |field: Option<&String>| field.map_or("null", String::as_str).to_owned();
    format!(
        "status: {}, waitingFor: {}",
        word(row.status.as_ref()),
        word(row.waiting_for.as_ref())
    )
}

/// Sets the state of `item`'s Worker.
fn set_worker_state(item: &mut Item, state: WorkerState) {
    if let Some(worker) = item.worker.as_mut() {
        worker.state = state;
    }
}

/// What the live batch's task resumes with after an engine restart (D13): a `booting` or `open`
/// batch begins again where it stood, with its source and each Item's `ratedHash`. A batch
/// whose Board commit landed
/// (`boarded`) is `resumed`: its Board result is carried over in [`CarryMode::Live`], and the
/// issues of its Items in play are `watched`. One killed before it is not (Ruling B-T11c):
/// its state still holds the Run before's Items and Questions, so its board is carried over
/// as a new Run's is. The actor calls it once, as it starts.
///
/// # Errors
/// [`NotResumed`]: no live batch, or an open one the engine did not make (no Board commit).
pub(crate) fn resume(state: &HudState) -> Result<Begin, NotResumed> {
    let run = state.workspace.live().ok_or(NotResumed::NotLive)?;
    if run.state == BatchState::Open && !run.boarded {
        return Err(NotResumed::NotBoarded);
    }
    let watched = if run.boarded {
        state
            .items
            .values()
            .filter(|item| in_play(item) && item.source != FROM_THE_HUD)
            .filter_map(Item::issue_key)
            .collect()
    } else {
        Vec::new()
    };
    let reviews = if run.boarded {
        state
            .items
            .iter()
            .filter(|(_, item)| {
                crate::domain::review_items::is_review_item(item)
                    && !matches!(item.class, Class::Done | Class::Skipped)
            })
            .filter_map(|(id, item)| Some((id.clone(), item.pr.as_ref()?.number)))
            .collect()
    } else {
        Vec::new()
    };
    Ok(Begin {
        batch: run.id.clone(),
        scope: run.source.clone(),
        rated: rated_hashes(state),
        resumed: run.boarded,
        watched,
        reviews,
    })
}

/// Whether `item` has not ended: not `done`, and not skipped as one that left the scope.
fn in_play(item: &Item) -> bool {
    item.class != Class::Done
        && !(item.class == Class::Skipped
            && matches!(
                item.next.as_deref(),
                Some(GONE_CLOSED | GONE_LEFT_THE_SCOPE)
            ))
}

/// Each live Item's `ratedHash`: the Items whose text a board read reads again.
fn rated_hashes(state: &HudState) -> BTreeMap<ItemId, TextHash> {
    state
        .items
        .iter()
        .filter_map(|(item, rated)| Some((item.clone(), rated.rated_hash.clone()?)))
        .collect()
}

/// The rate card `start_card::ask_rate` asks over the Items `work` rates (spec §5.4), if any.
fn rate_first(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    work: &[Work],
    now: &Timestamp,
) -> Option<QuestionId> {
    let rating: Vec<ItemId> = work
        .iter()
        .filter_map(|work| match work {
            Work::Rate { item, .. } => Some(item.clone()),
            _ => None,
        })
        .collect();
    start_card::ask_rate(state, inbox, &rating, now)
}

/// What the board `read` of the live batch commits (see [`apply`]).
#[expect(
    clippy::too_many_lines,
    reason = "one step per thing the Board commit reads again or sends, in their order"
)]
fn boarded(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    read: &BoardRead,
    ctx: &WorkContext<'_>,
) -> Patch {
    let wake = &ctx.wake;
    let now = wake.now;
    let first = first_state(
        &read.rows,
        &FirstState {
            iteration: read.iteration.as_deref(),
            repos: &read.repos,
            workspace: &state.workspace,
        },
    );
    // Parked as the live state holds it: the Questions its answers name are the live ones.
    let parked = parked(state, inbox);
    let stops;
    let mut ended = BTreeMap::new();
    let (mode, mut first) = if read.resumed {
        // The same Run read again after a restart (D13): what it wrote and asked stays, as
        // at a poll's change. Nothing says which line changed while the engine was down, so
        // no failed rating is paid again.
        let mut first = carry_live(state, inbox, first, &read.hashes, &parked, ctx.wake.now);
        keep_unrated_lines(state, &mut first, &BTreeSet::new());
        keep_what_the_run_wrote(state, inbox, &mut first, &read.rows);
        // The board reads now (3B-U6): an escalation that waited for it says what starts it.
        for item in first.items.values_mut() {
            if item.class == Class::Blocked && item.next.as_deref() == Some(WAITS_FOR_THE_BOARD) {
                item.next = Some(BOARD_READ_RETRY.to_owned());
            }
        }
        (stops, ended) = end_gone(
            state,
            inbox,
            &mut first,
            (&read.gone, &BTreeSet::new()),
            ctx,
        );
        // The Review desk: a review send cut off by the restart is decided by the read below.
        review_items::sends_lost_at_restart(state, &mut first, ctx.wake.now);
        (CarryMode::Live, first)
    } else {
        let first = carry(
            first,
            state,
            &read.hashes,
            &parked,
            inbox,
            CarryMode::NewBatch,
            ctx.wake.now,
        );
        stops = dropped_workers(state, &first);
        (CarryMode::NewBatch, first)
    };
    // The carry keeps the workspace the read began on (its ids, its trust) with the live batch
    // as the read left it.
    first.workspace.clone_from(&state.workspace);
    // The guard lifted (final review M4): what it held trusted has no entry, so the
    // repository facts ask again before a `--bg` meets the refusal.
    if read.resumed && !ctx.write_guard {
        for repo in trust_held_on(state) {
            first.workspace.trusted.remove(&repo);
        }
    }
    let past_the_yes = read.resumed && passed(state, inbox);
    if let Some(next) = first.workspace.live_mut() {
        next.iteration = read
            .iteration
            .as_deref()
            .map(|title| super::workspace::Iteration::Title(title.to_owned()));
        next.mark = next.source.mark(next.iteration.as_ref());
        next.repos = read
            .repos
            .iter()
            .map(|repo| repo.as_str().to_owned())
            .collect();
        next.board_error = None;
        next.board_awaited = false;
        next.boarded = true;
        // Issue #30: its board's Status options, which a Setup read with no Board words of
        // its repositories proposes the words from.
        next.status_options = read
            .board
            .as_ref()
            .map(|board| board.options.keys().cloned().collect())
            .unwrap_or_default();
        // Booting until its Settled asks the gate; but a batch past its gate's Yes, read again
        // after a restart: its gate is answered, no Settled asks it again.
        next.state = if past_the_yes {
            BatchState::Open
        } else {
            BatchState::Booting
        };
    }

    follow_rows(state, &mut first, &read.rows, now);
    adopt_rows(state, &mut first, &read.adopted, now);
    let mut asked = board_lines(state, inbox, &mut first, &read.rows, &read.holds, now, mode);
    let mut work = to_rate(&first, &parked);
    // Spec §5.4: a batch that would rate more Items than the user's `rateAskAbove` (10) asks
    // "Rate these N Items?" first;
    // its ratings wait for Rate (`start_card::rating_held`, the dispatch's filter).
    if !past_the_yes {
        asked.extend(rate_first(&mut first, inbox, &work, now));
    }
    work.extend(depends_reads(&mut first));
    work.extend(research::research_reads(&mut first, inbox, None));
    // The facts of each followed PR, read at once (final review I1): a fresh Run's baseline
    // probe follows no PR yet, so its first read would else wait for the second probe; a
    // resumed one reads what moved while the engine was down. The poll's queue dedupes a
    // read the gate's Yes asks again.
    work.extend(pr_reads(&first));
    if read.resumed {
        // As at a change: an Item the cap left is not rated again, so it cannot take the
        // slot an Item whose rating was in flight at the restart freed (Ruling B-F2).
        work.extend(orphans(&first));
        // After `orphans`: a start this writes is in flight, and must not go out twice.
        work.extend(held_cherry_picks(&mut first, inbox, ctx));
        // On Hold writes whose result the engine never saw are not sent again on a guess (a
        // Research write's restart is `research::lost`, at the engine's first commit).
        work.extend(hold_checks(&mut first));
        work.extend(blocker_reads(&first));
        // A design check the engine died in is asked again: its `designHead` cleared, the
        // read below asks it (the run loop drops one still in flight).
        for item in first.items.values_mut() {
            design_check::ask_again(item);
        }
        // A merge's follow-up the engine died in: each half whose line never landed.
        work.extend(follow_ups(&first, inbox, ctx.write_guard));
        // A claim the engine died in: each first start's whose line never landed.
        work.extend(claims_again(&first, ctx.write_guard));
        // A clean up the engine died in: each whose line never landed and whose card is not open.
        work.extend(clean_ups_again(&first, inbox, ctx.write_guard));
    }
    // The card moves the Items it works on missed (issue #44), at a resumed and a new Board
    // commit alike.
    work.extend(card_catch_ups(
        &first,
        inbox,
        &read.rows,
        &parked,
        ctx.write_guard,
    ));
    // Each umbrella's children (Task 14), at a resumed and a new Board commit alike: an
    // umbrella starts no Worker, so no start card holds it (Ruling R37). A close the engine
    // may have died in is decided again (its comment is not posted twice: `work/writes`).
    work.extend(umbrella_reads(&first, inbox, ctx.write_guard, |_, _| true));
    // Issue #37: the user's part of each Item another person's open issue blocks.
    work.extend(splits::reads(&first, |_| true));
    // A plan whose verdict never landed (the engine died, or the Run stopped, while its reviewer
    // ran) is reviewed again, in a resumed Run and a new one alike (spec §4, Review Focus 3).
    work.extend(plan_review::reviews_again(&first, ctx.write_guard));
    // A clone a scan found while the board was read: no rule could read its Item again then.
    work.extend(clones_found(&first, BoardCommit::Landed, ctx.clones));
    // Each repository's flow file, once per batch at its Board commit (P4 Task 11, Ruling
    // R31): a read, which nothing waits for.
    work.extend(
        read.repos
            .iter()
            .map(|repo| file_card::read_work(&first, repo, None)),
    );
    work.extend(stops);
    Patch {
        state: Some(first),
        inbox: ended,
        asked,
        work,
        events: Vec::new(),
        dropped: BTreeSet::new(),
        ..Patch::default()
    }
}

/// What a clone found hands the live Run: each Item `blocked` for no local clone
/// ([`board::blocked_for_no_clone`], an old store's) or waiting for its clone
/// (`dispatch::waits_for_a_clone`, P5-R38) whose repository a host now holds a clone of
/// (`clones`) is
/// read again ([`Work::ClassifyAgain`]), as a probe's change on it would read it; a board
/// change's gates, caps and asks then decide it. The actor asks it at each host scan that
/// changed that host's facts, and so does the Board commit: stateless, it reads only Items the
/// board still shows blocked for no clone, so a scan that changes nothing for them reads nothing
/// and a read never loops. None with no live Run, and none while it awaits its Board commit
/// ([`BoardCommit::holds`]), which asks it itself.
#[must_use]
pub(crate) fn clones_found(
    state: &HudState,
    board: BoardCommit,
    clones: &[CloneCandidate],
) -> Vec<Work> {
    if state.workspace.live().is_none() || board.holds(state) {
        return Vec::new();
    }
    state
        .items
        .iter()
        .filter(|(_, item)| {
            board::blocked_for_no_clone(item)
                || crate::domain::dispatch::waits_for_a_clone(item) && item.source != FROM_THE_HUD
        })
        .filter_map(|(id, item)| {
            let key = item.issue_key()?;
            clones
                .iter()
                .any(|clone| clone.repo == key.repo)
                .then(|| Work::ClassifyAgain {
                    item: id.clone(),
                    key,
                })
        })
        .collect()
}

/// Writes each live row a new Run's board step `adopted` on its Item as its Worker (I12),
/// after the carry and before the ratings and any dispatch: the Item is then a live-Worker
/// Item (not rated, not dispatched, its Class the board's until its first result line), its
/// `next` cleared, with the line "worker <name> adopted". An Item that has a live Worker
/// already keeps it (the reconcile follows it), and a row whose id is the Item's stored
/// `worker.id` in `state` is not adopted: that session's result was already acted on (a
/// `done` Worker whose idle row lives on, I5).
fn adopt_rows(
    state: &HudState,
    first: &mut HudState,
    adopted: &BTreeMap<ItemId, AdoptedRow>,
    now: &Timestamp,
) {
    let stored = |id: &ItemId| {
        state
            .items
            .get(id)
            .and_then(|item| item.worker.as_ref()?.id.clone())
    };
    for (id, row) in adopted {
        if stored(id).as_deref() == Some(row.id.as_str()) {
            continue;
        }
        // An Item held for the user's Yes (R12, R33) adopts nothing before it: its start card's
        // Start dispatches it, whose orphan start adopts the row then.
        let Some(item) = first
            .items
            .get_mut(id)
            .filter(|item| !has_live_worker(item) && !item.held_for_yes)
        else {
            continue;
        };
        let Some(name) = WorkerName::of_item(item) else {
            continue;
        };
        // The port the Item's Worker held (an in-review Item's, carried) stays held: the
        // adopted session may serve on it, and `free_port` must not hand it out.
        let port = item.worker.as_ref().and_then(|worker| worker.port);
        item.worker = Some(Worker {
            id: Some(row.id.clone()),
            session_id: Some(row.session_id.clone()),
            host: Some(row.host.clone()),
            ..Worker::new(row.state, port)
        });
        item.next = None;
        item.start_taken_back_at = None;
        item.add_line(now, format!("worker {name} adopted"));
    }
}

/// What a resume of a Run that was boarded commits before its task runs (3B-U6, replacing
/// Ruling 3B-P13's "Workers wait"): `run.boardAwaited`, so its Workers and PRs are followed
/// through a board outage while no new Worker starts, and each live Worker's
/// [`PendingWork::Resume`] the engine committed and did not see land, handed out here and never
/// at the Board commit ([`orphans`]): one `--resume`, however that commit comes. Under the write
/// guard no such work is handed (Ruling 3B-P7). None for a Run that was not boarded: no Worker
/// of it is followed before its board.
#[must_use]
pub(crate) fn resuming(state: &HudState, write_guard: bool) -> Option<Patch> {
    state.workspace.live().filter(|batch| batch.boarded)?;
    let work = if write_guard {
        Vec::new()
    } else {
        state
            .items
            .iter()
            .filter_map(|(item, it)| {
                let worker = it.worker.as_ref().filter(|worker| worker.state.is_live())?;
                matches!(worker.pending, Some(PendingWork::Resume { .. }))
                    .then(|| pending_work(item, worker, true))
                    .flatten()
            })
            .collect()
    };
    let mut next = state.clone();
    if let Some(batch) = next.workspace.live_mut() {
        batch.board_awaited = true;
    }
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The Worker's work a resumed Run runs again at its Board commit (Task 11 review; Task 13
/// review, I4): each live Worker's pending restart ([`PendingWork::Restart`], its stop and
/// start), which the engine committed and did not see land; else each Item whose live Worker
/// has no id, dispatched by an engine that died before its `Started` landed. Its Worker keeps
/// the slot and the start in flight; the start runs again, so the one rule adopts the row a
/// `--bg` that ran left (by name and cwd, never a restart's old row), or starts one. A pending
/// resume is not here: [`resuming`] handed it out, and one committed since is in flight (3B-U6).
fn orphans(state: &HudState) -> Vec<Work> {
    state
        .items
        .iter()
        .filter_map(|(item, it)| {
            let worker = it.worker.as_ref().filter(|worker| worker.state.is_live())?;
            if matches!(worker.pending, Some(PendingWork::Resume { .. })) {
                return None;
            }
            if let Some(work) = pending_work(item, worker, true) {
                return Some(work);
            }
            worker.id.is_none().then(|| Work::Dispatch {
                item: item.clone(),
                port: worker.port,
                stored: None,
                orphan: true,
                kind: StartKind::first_of(worker.role),
            })
        })
        .collect()
}

/// The cherry-pick starts the write guard held (final review I5), at a resumed Board commit past
/// the first Yes and without the guard: each `cherry-pick` Item with no PR and no live Worker
/// starts under `restart_room` as [`merge_follow_up`] starts it (no room: `blocked` with the held
/// line, and `retry` starts it). Nothing else would: [`orphans`] needs a live Worker, and
/// [`follow_ups`] sends GitHub's halves only. Under the guard the Item stays as it is.
fn held_cherry_picks(
    first: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    if ctx.write_guard || !passed(first, inbox) {
        return Vec::new();
    }
    let held: Vec<ItemId> = first
        .items
        .iter()
        .filter(|(_, item)| {
            item.class == Class::CherryPick && item.pr.is_none() && !has_live_worker(item)
        })
        .map(|(id, _)| id.clone())
        .collect();
    let mut work = Vec::new();
    for id in held {
        let room = restart_room(first, inbox, &id, false, &ctx.places());
        let when = plan_rule_for(first, inbox, &id);
        let Some(item) = first.items.get_mut(&id) else {
            continue;
        };
        let Some(kind) = pr_merge::cherry_pick_start(item) else {
            continue;
        };
        let starts = room.is_none();
        work.extend(restart(&id, item, kind, room, inbox, ctx.wake.now, when));
        if starts {
            item.class = Class::CherryPick;
        }
    }
    work
}

/// What a board read commits beside its rows, the Board commit's and a poll's change alike:
/// each held Item whose blockers closed is asked to continue (`continue_questions`) and
/// waits for the answer, and each On Hold move and each Question asked leaves its line. The
/// Questions asked, which raise `notify`.
fn board_lines(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    first: &mut HudState,
    rows: &[Row],
    holds: &[HoldMove],
    now: &Timestamp,
    mode: CarryMode,
) -> Vec<QuestionId> {
    let next = &mut first.workspace;
    let asked = continue_questions(
        rows,
        &first.questions,
        inbox,
        now,
        &mut |item| next_question_id(item.as_str(), next, &state.questions, inbox),
        mode,
    );
    // A move the pause holds writes its line when it lands (`Work::HoldCard`, P3 Task 5).
    for hold in holds
        .iter()
        .filter(|hold| hold.outcome != HoldOutcome::Paused)
    {
        write_line(first, &hold.item, now, hold.history_line());
    }
    for (id, question) in &asked {
        if let Some(item) = question.item() {
            write_line(first, item, now, asked_line(question));
            if let Some(waiting) = first.items.get_mut(item) {
                waiting.next = Some(WAITS_FOR_ANSWER.to_owned());
            }
        }
        first.questions.insert(id.clone(), question.clone());
    }
    asked.into_iter().map(|(id, _)| id).collect()
}

/// The commit of a [`WorkOutcome::Agent`] (`seen`; none for another outcome): `workspace.usage` is
/// its call's model, model id, effort and windows at `now` (only when the stream named a
/// window), the five-hour reading goes to the token budget, and the call's tokens go to the
/// step of its Item (issue #96, `token_use::record`); nothing else changes.
fn agent_seen(state: &HudState, seen: &WorkOutcome, now: &Timestamp) -> Option<Patch> {
    let WorkOutcome::Agent {
        model,
        model_id,
        effort,
        five_hour,
        seven_day,
        spent,
    } = seen
    else {
        return None;
    };
    let mut next = state.clone();
    let mut patch = Patch::default();
    // The calls' tokens first: the reading below opens or settles the budget's span after them.
    let counted = spent
        .as_ref()
        .is_some_and(|spent| token_use::record(&mut next, spent));
    if five_hour.is_some() || seven_day.is_some() {
        let agent = Usage {
            model: model.clone(),
            model_id: model_id.clone(),
            effort: effort.clone(),
            five_hour: five_hour.clone(),
            seven_day: seven_day.clone(),
            at: now.clone(),
        };
        // The routing log's window reading (spec §8.10), as the rule reads it.
        let reading = routing::UsageReading::of_agent(&agent, now);
        if let Some(window) = &agent.five_hour {
            next.workspace.token_budget.read(window);
        }
        next.workspace.usage = Some(agent);
        patch.events = vec![
            RoutingEvent::Window {
                five_hour: reading.five_hour,
                seven_day: reading.seven_day,
            }
            .at(now),
        ];
    } else if !counted {
        return None;
    }
    patch.state = Some(next);
    Some(patch)
}

/// What the usage window's probe commits ([`WorkOutcome::WindowsRead`], spec §8.7): the
/// `workspace.usage` its stream carried, as any call's ([`agent_seen`]); with none, nothing but the
/// dispatch after it (the actor keeps the probe's time, so the held starts go unread). The
/// routing log's window line either way.
///
/// Issue #78: each Item whose Worker reported the usage limit the reading did not show
/// ([`usage_hold::READS_THE_USAGE`]) is resumed after the reset when the new reading shows
/// the limit, else now (also when the probe read nothing: a Worker still at the limit
/// reports it again) ([`resume_after_the_limit`]).
fn windows_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    agent: Option<&WorkOutcome>,
    now: &Timestamp,
) -> Patch {
    let mut patch = agent
        .and_then(|seen| agent_seen(state, seen, now))
        .unwrap_or_default();
    let reading: Vec<ItemId> = state
        .items
        .iter()
        .filter(|(_, item)| {
            item.next.as_deref() == Some(usage_hold::READS_THE_USAGE) && has_live_worker(item)
        })
        .map(|(id, _)| id.clone())
        .collect();
    if !reading.is_empty() {
        let mut next = patch.state.take().unwrap_or_else(|| state.clone());
        for id in &reading {
            if let Some(work) = resume_after_the_limit(&mut next, inbox, id, now) {
                patch.work.extend(work);
            }
        }
        patch.state = Some(next);
    }
    if patch.events.is_empty() {
        patch.events.push(
            RoutingEvent::Window {
                five_hour: None,
                seven_day: None,
            }
            .at(now),
        );
    }
    patch
}

/// Item `id`'s Worker, which reported the usage limit (issue #78), resumed with
/// [`usage_hold::LIMIT_RESET_TEXT`] in `next`: its resume pending (after a stop of its row),
/// the Worker `working` with `delivered`, `next` `""`; the resume held in the usage hold until
/// the reset while a window of `next`'s reading holds ([`usage_hold::held_until_reset`]), else
/// sent now. The work to send; none when the Item has no Worker's session.
fn resume_after_the_limit(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    now: &Timestamp,
) -> Option<Vec<Work>> {
    let item = next.items.get_mut(id)?;
    let worker = item.worker.as_mut()?;
    worker.pending = Some(PendingWork::Resume {
        stop: worker.id.clone(),
        session_id: worker.session_id.clone()?,
        text: usage_hold::LIMIT_RESET_TEXT.to_owned(),
        since: u64::try_from(now.epoch_millis()).ok(),
        rule: None,
        docs: Vec::new(),
    });
    worker.state = WorkerState::Working;
    worker.delivered = true;
    let work: Vec<Work> = pending_work(id, worker, false).into_iter().collect();
    item.next = Some(String::new());
    Some(usage_hold::held_until_reset(next, inbox, now, work.clone()).unwrap_or(work))
}

/// The window rule's clock, memory and the user's usage rules (D16, read from `inbox`) for
/// `ctx`'s commit; none under the write guard (no start runs, so no probe and no card, spec
/// §8.7) and in the rules' tests that predate the rule.
fn window_check<'a>(
    ctx: &'a WorkContext<'_>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<WindowCheck<'a>> {
    let facts = ctx.windows.filter(|_| !ctx.write_guard)?;
    Some(WindowCheck {
        now: ctx.wake.now,
        facts,
        rules: UsageRules::of_inbox(inbox),
    })
}

/// The Items a start the usage window held waits on (spec §8.7): `blocked`, their Worker not
/// live with its start pending ([`PendingWork::Restart`]), their `next` a window line. Each is
/// started again once the rule and the room let it ([`window_pass`]), known by its Worker's
/// engine-only mark (`worker.windowHeld`, set at the take-back); with no room its line is the
/// room's.
pub(super) fn window_taken_back(item: &Item) -> Option<&StartKind> {
    let worker = item
        .worker
        .as_ref()
        .filter(|worker| worker.window_held && !worker.state.is_live())?;
    match &worker.pending {
        Some(PendingWork::Restart { start, .. }) => Some(start),
        _ => None,
    }
}

/// The Class a window-held start of `item` (`kind`) gives back when it starts: a cherry-pick's,
/// an Item with a PR `in-review`, a branch start with none `resume`, else `todo` (as
/// `commands::escalate` and a message's branch start leave it).
fn class_of_start(item: &Item, kind: &StartKind) -> Class {
    if item.cherry_pick_of.is_some() {
        Class::CherryPick
    } else if item.pr.is_some() {
        Class::InReview
    } else if matches!(kind, StartKind::Branch { .. }) {
        Class::Resume
    } else {
        Class::Todo
    }
}

/// The usage window rule's part of a commit on a live Run (spec §8.7), on `next`, the state the
/// commit leaves `state` in, and `patch`'s work, after the dispatch:
///
/// - each start the window held ([`window_taken_back`]) starts once the rule and the room let
///   it, its Worker's pending start handed out again (the stop of the old Worker before it, the
///   note on its route kept);
/// - each `--bg` start this commit made (a first start, an escalation, a `retry`, a fix round's
///   or a message's new session, a cherry-pick, an Agent; not one in flight before, which may
///   have run)
///   asks the rule: one it holds is taken back (its dispatch dropped, the old Worker's stop
///   kept; its Worker `failed` with the start pending, the Item `blocked` with the hold's
///   line, the routing log's held line); one that goes after a probe that read no week writes
///   [`routing::started_unread`] once; one that goes drops the Item's open window card;
/// - an Item the hold rule holds loses its open window card (no notification);
/// - each Item that waits on its window card ([`WAITS_FOR_THE_WINDOW_CARD`]) has one asked
///   ([`ask_window_card`]); one probe goes out while a start waits for it
///   ([`Work::ReadWindows`]), and a wake at the earliest reset a card's No, or the hold rule,
///   holds an Item to ([`Work::WakeAt`]).
#[expect(
    clippy::too_many_lines,
    reason = "the rule's four steps in their order, each a loop over the Items or the work"
)]
fn window_pass(
    state: &HudState,
    docs: &BTreeMap<InboxId, InboxDoc>,
    next: &mut HudState,
    patch: &mut Patch,
    (check, places): (WindowCheck<'_>, &Places<'_>),
) {
    let now = check.now;
    // The starts the window held: again, once it lets them, and only past this Run's gate Yes
    // on an Item a gate admits (whole-branch review I1: a new Run keeps a held start, and no
    // paid `--bg` goes before its gate, D18).
    let past_the_gate = passed(next, docs);
    let held: Vec<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| window_taken_back(item).is_some())
        .filter(|(id, _)| past_the_gate && start_card::admits(next, docs, id))
        .map(|(id, _)| id.clone())
        .collect();
    for id in held {
        // No room: the room's line, so no probe or card is asked for a start that cannot go
        // (review C1: a probe each landing while Max starts holds it).
        if let Some(held) = restart_room(next, docs, &id, false, places) {
            let line = held.next();
            if let Some(item) = next.items.get_mut(&id)
                && item.next.as_deref() != Some(line.as_str())
            {
                item.next = Some(line);
            }
            continue;
        }
        let Some(item) = next.items.get(&id) else {
            continue;
        };
        let Some(kind) = window_taken_back(item).cloned() else {
            continue;
        };
        let room = start_cell(item, &kind, &bounds_of(docs, &item.repo))
            .map(|cell| window_room(next, (item, &kind), cell, check));
        let when = plan_rule_for(next, docs, &id);
        let Some(item) = next.items.get_mut(&id) else {
            continue;
        };
        if let Some(Err(held)) = room {
            let line = held.next();
            if item.next.as_deref() != Some(line.as_str()) {
                item.next = Some(line);
            }
        } else if planner::start_plan(when, docs, &id, item, &kind) == StartPlan::Held {
            // The one rule every start reads (Task 9): the Item's plan is no longer approved
            // (a new rating, a `plan` command): the held start goes, and the dispatch starts
            // what the plan says.
            if let Some(worker) = item.worker.as_mut() {
                worker.window_held = false;
            }
            patch.work.extend(waits_for_its_plan(&id, item, now));
        } else {
            item.class = class_of_start(item, &kind);
            item.next = None;
            // A start a Stop took back, or one with no Worker's job to stop (a `retry`'s first
            // start again), adopts its own row whatever its turn, as it would have.
            let unstopped = item.worker.as_ref().is_some_and(|worker| {
                matches!(
                    worker.pending,
                    Some(PendingWork::Restart { stop: None, .. })
                )
            });
            let orphan = item.start_taken_back_at.is_some() || unstopped;
            if let Some(worker) = item.worker.as_mut() {
                worker.state = WorkerState::Working;
                worker.window_held = false;
                patch.work.extend(pending_work(&id, worker, orphan));
            }
        }
    }
    // Each `--bg` start this commit made asks the rule.
    let mut kept = Vec::with_capacity(patch.work.len());
    for mut work in std::mem::take(&mut patch.work) {
        let Some((id, kind, stored)) = new_start(state, next, &work) else {
            kept.push(work);
            continue;
        };
        let Some(item) = next.items.get(&id) else {
            kept.push(work);
            continue;
        };
        let Some(cell) = start_cell(item, &kind, &bounds_of(docs, &item.repo)) else {
            kept.push(work);
            continue;
        };
        let room = window_room(next, (item, &kind), cell, check);
        let open = super::dispatch::open_window_card(next, docs, &id);
        let Some(item) = next.items.get_mut(&id) else {
            kept.push(work);
            continue;
        };
        match room {
            Ok(unread) => {
                if let Some(reason) = unread {
                    item.add_line(now, routing::started_unread(&reason));
                }
                // A start that goes spends the window card's Yes: an Agent's never commits the
                // route's start (`Route::start_made`).
                if let Some(route) = item.route.as_mut() {
                    route.window_spent();
                }
                if let Some(open) = open {
                    next.questions.remove(&open);
                }
                kept.push(work);
            }
            Err(held) => {
                let line = held.next();
                if item.next.as_deref() != Some(line.as_str()) {
                    patch.events.push(
                        RoutingEvent::Held {
                            item: id.clone(),
                            tier: cell,
                            held: routing::HeldBy::Window,
                        }
                        .at(now),
                    );
                }
                if let Some(worker) = item.worker.as_mut() {
                    worker.state = WorkerState::Failed;
                    worker.window_held = true;
                    if worker.pending.is_none() {
                        worker.pending = Some(PendingWork::Restart {
                            stop: stored,
                            start: kind,
                        });
                    }
                }
                item.class = Class::Blocked;
                item.next = Some(line);
                // The old Worker is stopped all the same; the start goes once the rule lets it.
                if let Work::Stop { then, .. } = &mut work {
                    *then = None;
                    kept.push(work);
                }
            }
        }
    }
    patch.work = kept;
    // The hold rule took over (D16, review I2 of Task 7b): an Item it holds keeps no open Usage
    // card, whose Yes would start nothing; the card goes unannounced. Past the reset the ask
    // rule asks again if it still applies.
    let usage_held: Vec<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| {
            item.next
                .as_deref()
                .is_some_and(routing::is_usage_hold_line)
        })
        .map(|(id, _)| id.clone())
        .collect();
    for id in usage_held {
        if let Some(open) = super::dispatch::open_window_card(next, docs, &id) {
            next.questions.remove(&open);
        }
    }
    // The cards, the probe, the wake.
    let waiting: Vec<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| item.next.as_deref() == Some(WAITS_FOR_THE_WINDOW_CARD))
        .map(|(id, _)| id.clone())
        .collect();
    for id in waiting {
        let Some(item) = next.items.get(&id) else {
            continue;
        };
        let kind = window_taken_back(item)
            .cloned()
            .unwrap_or_else(|| super::dispatch::start_kind(next, docs, &id, item));
        let Some(cell) = start_cell(item, &kind, &bounds_of(docs, &item.repo)) else {
            continue;
        };
        if let Err(held) = window_room(next, (item, &kind), cell, check)
            && let Some((qid, line)) = ask_window_card(next, docs, &id, &held, now)
        {
            patch.asked.push(qid);
            patch.events.push(line);
        }
    }
    // One probe while a start waits for it, never within `WINDOW_FRESH` of the last (review C1).
    let probe = next
        .items
        .values()
        .filter(|_| !check.facts.probed_recently(now))
        .filter(|item| item.next.as_deref() == Some(routing::READS_THE_WINDOW))
        .find_map(Item::repo_name);
    if let Some(repo) = probe {
        patch.work.push(Work::ReadWindows { repo });
    }
    let wake = next
        .items
        .values()
        .filter(|item| {
            item.next
                .as_deref()
                .is_some_and(super::dispatch::is_window_line)
        })
        .filter_map(|item| item.route.as_ref()?.window_held_until().cloned())
        .chain(usage_hold_wakes(next, now))
        .filter(|until| until.epoch_millis() > now.epoch_millis())
        .min_by_key(Timestamp::epoch_millis);
    if let Some(at) = wake {
        patch.work.push(Work::WakeAt { at });
    }
}

/// When a start the hold rule holds (D16, [`routing::usage_holds`]) is read again: at the reset
/// of the window that holds it (above the threshold its line names), since inside a window the
/// usage only rises (Task 7b fix round 1, M5: no probe every 15 minutes for days); with no such
/// window known, when the reading goes stale ([`routing::WINDOW_FRESH`] after it, so a probe
/// reads the usage afresh). A change of the rules runs the rule again at its own commit. None
/// while no Item waits on the rule.
fn usage_hold_wakes(next: &HudState, now: &Timestamp) -> Vec<Timestamp> {
    let Some(usage) = next.workspace.usage.as_ref() else {
        return Vec::new();
    };
    let fresh = i64::try_from(routing::WINDOW_FRESH.as_millis()).unwrap_or(i64::MAX);
    let stale = Timestamp::from_epoch_millis(usage.at.epoch_millis().saturating_add(fresh));
    next.items
        .values()
        .filter_map(|item| routing::usage_hold_threshold(item.next.as_deref()?))
        .map(|threshold| {
            [usage.five_hour.as_ref(), usage.seven_day.as_ref()]
                .into_iter()
                .flatten()
                .filter(|window| {
                    window
                        .used_percentage
                        .as_f64()
                        .is_some_and(|percent| percent > f64::from(threshold))
                })
                .map(|window| window.resets_at.clone())
                .filter(|reset| reset.epoch_millis() > now.epoch_millis())
                .min_by_key(Timestamp::epoch_millis)
                .unwrap_or_else(|| stale.clone())
        })
        .collect()
}

/// The `--bg` start `work` hands out, when this commit made it: its Item, kind and the job id
/// it never adopts. A dispatch, or the start a stop hands out after it, of an Item whose Worker
/// `next` holds in flight (live, no id) and `state` did not (or held another): none for the
/// start a confirmed stop hands out, nor a resumed Run's start in flight again (each was in
/// flight before, and may have run its `--bg`).
fn new_start(
    state: &HudState,
    next: &HudState,
    work: &Work,
) -> Option<(ItemId, StartKind, Option<String>)> {
    let dispatch = match work {
        Work::Stop { then, .. } => then.as_deref()?,
        dispatch @ Work::Dispatch { .. } => dispatch,
        _ => return None,
    };
    let Work::Dispatch {
        item, stored, kind, ..
    } = dispatch
    else {
        return None;
    };
    let in_flight = |state: &HudState| {
        state
            .items
            .get(item)
            .and_then(|it| it.worker.as_ref())
            .filter(|worker| worker.state.is_live() && worker.id.is_none())
            .cloned()
    };
    let now = in_flight(next)?;
    if in_flight(state).is_some_and(|was| was == now) {
        return None;
    }
    Some((item.clone(), kind.clone(), stored.clone()))
}

/// What a probe with no change commits: the board reads, so the live batch's `boardError`
/// goes; nothing else (Ruling B13; user-flow P3 dropped the stored wakes). None when it shows
/// none.
fn probed(state: &HudState) -> Option<Patch> {
    let mut next = state.clone();
    let batch = next.workspace.live_mut()?;
    batch.board_error.take()?;
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// What a board read that failed for good commits (3B-U4, Ruling 3B-P13): `reason` as the
/// Run's `boardError`, and nothing else: the Run keeps its state, a new one `booting`, a resumed
/// one `working` or `waiting`, and the start doc no note. None for the reason it already shows
/// (a resumed Run's read that fails as it did before the restart).
fn board_unread(state: &HudState, run: &Batch, reason: &str) -> Option<Patch> {
    if run.board_error.as_deref() == Some(reason) {
        return None;
    }
    let mut next = state.clone();
    next.workspace.live_mut()?.board_error = Some(reason.to_owned());
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The Run's repositories after a board change: the ones it had (a request's among them) and
/// each row's.
fn repos_with(run: &Batch, rows: &[Row]) -> BTreeSet<String> {
    let mut repos = run.repos.clone();
    repos.extend(
        rows.iter()
            .filter_map(|row| row.key.as_ref())
            .map(|key| key.repo.as_str().to_owned()),
    );
    repos
}

/// What a poll's `change` commits (D7; see [`apply`]): the rows as the Board commit would
/// write them, carried over in [`CarryMode::Live`] onto the live batch.
#[expect(
    clippy::too_many_lines,
    reason = "the rows' work filter names every kind of work, one line each"
)]
fn changed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    change: &BoardChange,
    ctx: &WorkContext<'_>,
) -> Patch {
    let (wake, guarded) = (&ctx.wake, ctx.write_guard);
    let now = wake.now;
    let empty = BTreeSet::new();
    let fresh = first_state(
        &change.rows,
        &FirstState {
            iteration: None,
            repos: &empty,
            workspace: &state.workspace,
        },
    );
    let parked = parked(state, inbox);
    let mut next = carry_live(state, inbox, fresh, &change.hashes, &parked, now);
    next.workspace = state.workspace.clone();
    if let Some(batch) = next.workspace.live_mut() {
        batch.board_error = None;
        batch.repos = repos_with(batch, &change.rows);
    }
    keep_unrated_lines(state, &mut next, &change.changed);
    keep_what_the_run_wrote(state, inbox, &mut next, &change.rows);
    said_the_board_read(state, &mut next, &change.rows, now);
    follow_rows(state, &mut next, &change.rows, now);
    let (stops, ended) = end_gone(
        state,
        inbox,
        &mut next,
        (&change.gone, &change.unlisted),
        ctx,
    );
    // An umbrella needs no start card (Ruling R37): its children are read at each change.
    let umbrellas = umbrella_reads(
        &next,
        inbox,
        guarded,
        umbrellas_changed(&next, inbox, change),
    );
    let asked = board_lines(
        state,
        inbox,
        &mut next,
        &change.rows,
        &change.holds,
        now,
        CarryMode::Live,
    );
    // The rows' Items only: a request Item and one that left are not the board's to rate.
    let work = to_rate(&next, &parked)
        .into_iter()
        .filter(|work| match work {
            Work::Rate { item, .. } => change.rows.iter().any(|row| row.id == *item),
            Work::ReadRequest { .. }
            | Work::ReadChanges { .. }
            | Work::QuickRead { .. }
            | Work::DeepReview { .. }
            | Work::DropPrRef { .. }
            | Work::Trust { .. }
            | Work::CloneRepo { .. }
            | Work::TrustAtConnect { .. }
            | Work::ReadAccess { .. }
            | Work::Dispatch { .. }
            | Work::Stop { .. }
            | Work::Resume { .. }
            | Work::Tail { .. }
            | Work::Relay { .. }
            | Work::Serve { .. }
            | Work::Qa { .. }
            | Work::ServeQa { .. }
            | Work::StopQa { .. }
            | Work::RunQa { .. }
            | Work::RunDeepQa { .. }
            | Work::CheckQaReady { .. }
            | Work::ReadReport { .. }
            | Work::FindIssues { .. }
            | Work::Comment { .. }
            | Work::CreateIssues { .. }
            | Work::ReadDepends { .. }
            | Work::ReadBlocker { .. }
            | Work::Hold(_)
            | Work::HoldCard { .. }
            | Work::CheckHold { .. }
            | Work::ReadPr { .. }
            | Work::Resolve { .. }
            | Work::RequestReviews { .. }
            | Work::Reply { .. }
            | Work::ReadLogs { .. }
            | Work::FetchBase { .. }
            | Work::PushShots { .. }
            | Work::DesignCheck { .. }
            | Work::Merge { .. }
            | Work::Claim { .. }
            | Work::MoveDone { .. }
            | Work::MoveReview { .. }
            | Work::CatchUpCard { .. }
            | Work::CloseIssue { .. }
            | Work::ReadUmbrella { .. }
            | Work::ReadYourPart { .. }
            | Work::Split(_)
            | Work::ClassifyAgain { .. }
            | Work::ReadWindows { .. }
            | Work::WakeAt { .. }
            | Work::CleanUp { .. }
            | Work::PurgeLog { .. }
            | Work::ReviewPlan { .. }
            | Work::RunChecks { .. }
            | Work::RunReview { .. }
            | Work::RunOwnCommand { .. }
            | Work::AskFreshAgent { .. }
            | Work::RunOwnReview { .. }
            | Work::Push { .. }
            | Work::OpenPr { .. }
            | Work::EditPr { .. }
            | Work::StartCi { .. }
            | Work::SubmitReview { .. }
            | Work::ReadBranch { .. }
            | Work::DeleteBranch { .. }
            | Work::ReadSetup { .. }
            | Work::ReadFlowFile { .. }
            | Work::DraftIssue { .. }
            | Work::CreateIssue { .. }
            | Work::CreateTakeOverIssue { .. } => true,
        })
        .chain(stops)
        .chain(umbrellas)
        .chain(splits::reads(&next, |id| change.changed.contains(id)))
        .chain(board_done_reads(state, &next))
        .chain(card_catch_ups(&next, inbox, &change.rows, &parked, guarded))
        .collect();
    Patch {
        state: Some(next),
        inbox: ended,
        asked,
        work,
        events: Vec::new(),
        dropped: BTreeSet::new(),
        ..Patch::default()
    }
}

/// A facts read of each PR whose Item the board has just read done
/// ([`follow::board_read_done`] in `next`, not in `state`): the read ends the Item, and a PR's
/// probe line need never move for it (an issue closed by hand).
fn board_done_reads(state: &HudState, next: &HudState) -> Vec<Work> {
    let began_at = next.workspace.began_at();
    let done = |of: &HudState, id: &ItemId| {
        of.items
            .get(id)
            .is_some_and(|item| follow::board_read_done(item, began_at))
    };
    followed_prs(next)
        .into_iter()
        .filter(|(id, _)| done(next, id) && !done(state, id))
        .map(|(item, key)| Work::ReadPr { item, key })
        .collect()
}

/// What the board's `rows` say of the PRs `next` (a board read after its carry) follows
/// (Plan 3A): an `in-review` Item follows [`follow::followed_pr`] of its row's open PRs (the
/// PR its own Worker opened while open, else the newest ready one; Ruling 3A-P9), keeping
/// what its reads wrote when the number is the one `state` follows, and links each other
/// open PR ("PR #<q>", once). An Item with a PR the Run reads whose row reads `done` (the carry
/// kept it, `carry::awaits_merge_read`; `in-review` or Run-blocked, never a cherry-pick) gets the
/// line [`follow::BOARD_READS_DONE`] once, which a `Closed` or `Open` read then takes as the
/// issue done.
fn follow_rows(state: &HudState, next: &mut HudState, rows: &[Row], now: &Timestamp) {
    let next_began = next.workspace.began_at();
    for row in rows {
        let Some(item) = next.items.get_mut(&row.id) else {
            continue;
        };
        let began_at = next_began;
        if row.class == Class::Done
            && reads_its_pr(item)
            && item.pr.is_some()
            && item.cherry_pick_of.is_none()
            && !follow::board_read_done(item, began_at)
        {
            item.add_line(now, follow::BOARD_READS_DONE.to_owned());
        }
        if item.class != Class::InReview {
            continue;
        }
        let was = state
            .items
            .get(&row.id)
            .filter(|was| was.class == Class::InReview);
        // The PR a Worker's `PR:` line stored (any Run's) wins while open (Ruling 3A-P9).
        let stored = was
            .filter(|was| was.worker.is_some())
            .and_then(|was| was.pr.as_ref());
        let Some((number, links)) = follow::followed_pr(stored, &row.prs) else {
            continue;
        };
        if item.pr.as_ref().is_none_or(|pr| pr.number != number) {
            item.pr = Some(
                was.and_then(|was| was.pr.clone())
                    .filter(|pr| pr.number == number)
                    .unwrap_or_else(|| Pr::opened(number)),
            );
        }
        if !links.is_empty() {
            let kept = item.links.get_or_insert_with(Vec::new);
            for link in links {
                if !kept.iter().any(|known| known.url == link.url) {
                    kept.push(link);
                }
            }
        }
    }
}

/// `fresh` carried over in [`CarryMode::Live`] onto the live batch, the same batch read
/// again (a poll's change, a resume).
fn carry_live(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    fresh: HudState,
    hashes: &BTreeMap<ItemId, TextHash>,
    parked: &BTreeSet<ItemId>,
    now: &Timestamp,
) -> HudState {
    carry(fresh, state, hashes, parked, inbox, CarryMode::Live, now)
}

/// An unrated Item the board reads as one to rate keeps what this batch's rating left on it:
/// a failed rating while its probe line is the same (not in `changed`) and the board reads it as `todo` still: a change
/// elsewhere on the board pays for no rating again, while a change of its own (its text,
/// its Status) rates it again, and a new Class from the board wins (Ruling B-T10g).
/// Issue #30: each Item of `rows` whose `retry` read the board again (its newest line in
/// `state` is [`board::READS_THE_BOARD_AGAIN`]) says in `next` what the read found, once
/// ([`board::read_again_line`]).
fn said_the_board_read(state: &HudState, next: &mut HudState, rows: &[Row], now: &Timestamp) {
    for row in rows {
        let asked = state.items.get(&row.id).is_some_and(|was| {
            was.history.values().next_back().map(String::as_str)
                == Some(board::READS_THE_BOARD_AGAIN)
        });
        if !asked {
            continue;
        }
        if let Some(item) = next.items.get_mut(&row.id) {
            let line = board::read_again_line(item);
            item.add_line(now, line);
        }
    }
}

fn keep_unrated_lines(state: &HudState, next: &mut HudState, changed: &BTreeSet<ItemId>) {
    for (id, item) in &mut next.items {
        let Some(was) = state.items.get(id).filter(|was| was.tier.is_none()) else {
            continue;
        };
        if item.tier.is_some()
            || !matches!(item.class, Class::Todo | Class::Resume | Class::InReview)
        {
            continue;
        }
        match was.next.as_deref() {
            Some(line)
                if line.starts_with(RATING_FAILED)
                    && item.class == Class::Todo
                    && !changed.contains(id) =>
            {
                item.class = was.class;
                item.next.clone_from(&was.next);
            }
            _ => {}
        }
    }
}

/// What the Run wrote on an Item stays when it reads the board again (a change, a resume):
/// its history (a carried rating brings its own); every `todo` Item of a repository whose
/// trust `confirm` this Run answered No is `blocked` "clone not trusted" (D4,
/// `repo_asks::block_untrusted`), a new one too; its wait on a continue confirm still open,
/// which `continue_questions` does not ask twice (Ruling B-T4c); and, while `rows` still hold
/// it On Hold with its blockers closed, what an answer to its continue confirm made of it
/// (`todo`, or `skipped` with "stays On Hold"), which is not asked again in
/// [`CarryMode::Live`] either (D13); and a fix held as `next` on an `in-review` Item.
fn keep_what_the_run_wrote(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    next: &mut HudState,
    rows: &[Row],
) {
    let (mut waiting, mut answered_by) = (Vec::new(), Vec::new());
    for (id, question) in next.questions.iter().filter(|(_, q)| is_continue(q)) {
        let Some(item) = question.item() else {
            continue;
        };
        if answered(id, question, inbox) {
            answered_by.push(item.clone());
        } else {
            waiting.push(item.clone());
        }
    }
    for (id, item) in &mut next.items {
        let Some(was) = state.items.get(id) else {
            continue;
        };
        if item.history.is_empty() {
            item.history.clone_from(&was.history);
        }
        // A loose Item from the HUD (a request, an Add work link) stays the HUD's when the
        // loose group's list reads its issue (Ruling R13): it starts on its own once rated.
        if was.source == FROM_THE_HUD
            && was.batch.is_none()
            && item.batch.as_ref().is_none_or(BatchId::is_loose)
        {
            FROM_THE_HUD.clone_into(&mut item.source);
        }
        if waiting.contains(id) && was.next.as_deref() == Some(WAITS_FOR_ANSWER) {
            item.next.clone_from(&was.next);
        }
        // A fix held for a slot, a port or a dev server waits as `next` alone: the hold stays
        // over the board's `in-review` row, so `held_fixes_again` reads the PR once room
        // frees (final review I2).
        if item.class == Class::InReview
            && was.class == Class::InReview
            && was.next.as_deref().is_some_and(holds_a_fix)
        {
            item.next.clone_from(&was.next);
        }
        // An Item whose `dependsOn` is read waits on that read still (2C-U11); one whose On
        // Hold writes are in flight, checked, or failed, on them, whatever the board reads
        // (a landed link makes the row `chained`): their result needs the line.
        if was.next.as_deref().is_some_and(hold::holds_the_item)
            && !matches!(item.class, Class::Done | Class::Skipped)
        {
            item.next.clone_from(&was.next);
            item.class_before_hold = was.class_before_hold;
        }
        // A carried Research Item whose issue's comments are read, or did not read, waits on
        // that read still: the dispatch must not start its session before it lands (2C-U14).
        if item.class == Class::Todo
            && item.tier.is_some()
            && research::is_research(state, inbox, item)
            && was.next.as_deref().is_some_and(research::waits_on_read)
        {
            item.next.clone_from(&was.next);
        }
        // An umbrella stopped on a failed close or children read stays stopped (Task 14): the
        // row's "N/N children closed" must not read as a reason to try again.
        if item.class == Class::Umbrella && item.n.int().is_some_and(|n| umbrella::stopped(was, n))
        {
            item.next.clone_from(&was.next);
        }
        let still_held = rows
            .iter()
            .any(|row| row.id == *id && held_with_blockers_closed(row));
        if answered_by.contains(id) && still_held {
            item.class = was.class;
            item.next.clone_from(&was.next);
        }
    }
    // A No to the clone's trust `confirm` holds for the Run (D4), whatever the board reads,
    // for a new Item of the repository too: derived from the Question and its answer.
    block_untrusted(next, inbox);
}

/// Each live Item no row names stays, after the rows' Items: one that left the scope now
/// ends as `gone` says, `done` or `skipped`, and its Questions go; one that left before
/// stays as it ended. A poll's change and a resume share it. An Item that ends now with a
/// live Worker has it stopped first (the Task 7 review: the Worker still runs while its row
/// left the board): its Worker `failed` and a [`Work::Stop`] of it, returned, and its
/// worktrees cleaned up as a skipped Item's ([`skip_clean_up`]; bounded resources, Task 3);
/// the docs queued for its Worker are taken `item skipped` (Review Focus 3), returned with it.
fn end_gone(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    next: &mut HudState,
    (gone, unlisted): (&BTreeMap<ItemId, GoneAs>, &BTreeSet<ItemId>),
    ctx: &WorkContext<'_>,
) -> (Vec<Work>, BTreeMap<InboxId, InboxDoc>) {
    let now = ctx.wake.now;
    let mut work = Vec::new();
    let mut notes = BTreeMap::new();
    let began_at = state.workspace.began_at();
    for (id, was) in &state.items {
        if next.items.contains_key(id) {
            continue;
        }
        let mut item = was.clone();
        // A review item lives by its PR: its PR's read ends it, never the search's rows.
        if crate::domain::review_items::is_review_item(was) {
            work.extend(review_items::left_the_search(id, &mut item, unlisted));
            next.items.insert(id.clone(), item);
            continue;
        }
        // A merged issue leaves a `repo` or `list` probe (Ruling 3A-P3, as
        // `carry::awaits_merge_read` keeps a `done` row): an Item with a PR the Run reads keeps
        // its Class, PR and Worker, and the PR read decides.
        if gone.get(id) == Some(&GoneAs::Done)
            && reads_its_pr(was)
            && was.pr.is_some()
            && was.cherry_pick_of.is_none()
        {
            if !follow::board_read_done(&item, began_at) {
                item.add_line(now, follow::BOARD_READS_DONE.to_owned());
            }
            next.items.insert(id.clone(), item);
            continue;
        }
        // Its merged issue leaves the probe; its cherry-pick PR decides (3A-U1).
        if gone.get(id) == Some(&GoneAs::Done)
            && was.cherry_pick_of.is_some()
            && !matches!(was.class, Class::Done | Class::Skipped)
        {
            next.items.insert(id.clone(), item);
            continue;
        }
        if let Some(how) = gone.get(id) {
            // The end's line, where its clean up counts from (`clean_up::sent_at`).
            let ended = match how {
                GoneAs::Done => "done",
                GoneAs::Closed => GONE_CLOSED,
                GoneAs::LeftScope => GONE_LEFT_THE_SCOPE,
            };
            item.add_line(now, format!("{GONE_FROM_THE_BOARD}{ended}"));
            // Before `start_taken_back_at` goes: a start taken back keeps its own worktree
            // for the sweep (Ruling R7).
            work.extend(skip_clean_up(state, id, &mut item, ctx));
            notes.extend(queue_ended(state, inbox, id, now));
            // Nothing starts an Item that ended (Ruling I-8), nor asks its Yes (R33).
            item.start_taken_back_at = None;
            item.held_for_yes = false;
            item.kept_from_batch = false;
        }
        match gone.get(id) {
            Some(GoneAs::Done) => {
                item.class = Class::Done;
                item.next = None;
            }
            Some(GoneAs::Closed) => {
                item.class = Class::Skipped;
                item.next = Some(GONE_CLOSED.to_owned());
            }
            Some(GoneAs::LeftScope) => {
                item.class = Class::Skipped;
                item.next = Some(GONE_LEFT_THE_SCOPE.to_owned());
            }
            None => {}
        }
        next.items.insert(id.clone(), item);
    }
    next.questions.retain(|_, question| {
        question.item().is_none_or(|item| {
            !gone.contains_key(item) || next.items.get(item).is_some_and(reads_its_pr)
        })
    });
    (work, notes)
}

/// What the Run's settled ratings commit: the gate, and the Run waits; `None` when that
/// changes nothing (the Run waits already, and the gate is kept). Past the first gate's Yes
/// (`start_card::passed`) a later gate (`start_card::later_gate`, Ruling 3B-P6) for the rows no answered
/// gate lists, or nothing but the dispatch.
fn settled(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    // Spec §5.4: no start card while the ratings wait for the rate card.
    if start_card::rating_held(state, inbox) {
        return None;
    }
    let rings = |step| match step {
        GateStep::Asked { id, notify: true } => vec![id],
        GateStep::Asked { notify: false, .. }
        | GateStep::Kept
        | GateStep::NoRun
        | GateStep::NoRows => Vec::new(),
    };
    // The loose group asks no start card of its own: each loose Item is admitted on its own
    // (`start_card::is_loose`); its Settled only dispatches (`apply`).
    if start_card::is_loose(state) {
        return Some(Patch::default());
    }
    // A Run past its first gate's Yes (D18), `working` or waiting on the user: an admitted
    // Item is dispatched without a new gate, a row under `gate` waits for a later one, and
    // the dispatch sets `run.state` from then on. The Settled still dispatches (`apply`): an
    // unpark, which commits nothing itself, settles.
    let parked = parked(state, inbox);
    let dispatch = DispatchFacts {
        parked: &parked,
        ports: ctx.ports,
        guarded: ctx.write_guard.then_some(now),
        window: window_check(ctx, inbox),
        now,
        places: ctx.places(),
    };
    let facts = card_facts(state, inbox, ctx, &dispatch);
    if passed(state, inbox) {
        let mut settled = state.clone();
        let step = later_gate(&mut settled, inbox, &parked, &facts, now);
        return Some(Patch {
            state: (settled != *state).then_some(settled),
            asked: rings(step),
            ..Patch::default()
        });
    }
    // The Items' `next` before the Yes with the gate (D23): the dispatch writes it from the Yes.
    let mut settled = before_the_gate(state, inbox);
    let step = gate(&mut settled, inbox, &facts, now);
    if let Some(batch) = settled.workspace.live_mut() {
        batch.state = BatchState::Open;
    }
    if settled == *state {
        return None;
    }
    Some(Patch {
        state: Some(settled),
        asked: rings(step),
        ..Patch::default()
    })
}

/// What a start card's rows read in `ctx` beyond `state`: the clones, the dispatch's facts
/// `dispatch`, the whole state and the usage note.
fn card_facts<'a>(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &'a WorkContext<'_>,
    dispatch: &'a DispatchFacts<'a>,
) -> CardFacts<'a> {
    CardFacts {
        clones: ctx.clones,
        dispatch: Some(dispatch),
        workspace: ctx.workspace,
        note: start_card::usage_note(state, inbox),
    }
}

/// What one finished rating of Item `id` commits (see [`apply`]).
fn rated(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    outcome: &RatingOutcome,
    now: &Timestamp,
) -> Patch {
    let mut next = state.clone();
    let mut asked = Vec::new();
    let mut events = Vec::new();
    let HudState {
        workspace: run,
        items,
        questions,
        ..
    } = &mut next;
    match outcome {
        RatingOutcome::Done {
            rating,
            hash,
            decided,
        } => {
            // Parked while this rating ran (a clarify on the first rating's Question, Ruling
            // B-F1b): the call is paid for, but the Item keeps its rating and the clarify, so
            // it stays parked (issue #14: a parked Item gets no rating).
            let parked_now = parked(state, inbox).contains(id);
            if let Some(item) = items.get_mut(id).filter(|_| !parked_now) {
                // Rated again with no board read between (its text changed while its first
                // rating ran, Ruling B-F1): the old rating's unanswered Questions go (D7).
                if item.tier.is_some() {
                    questions.retain(|question_id, question| {
                        !matches!(question, Question::Choice { .. })
                            || question.item() != Some(id)
                            || answered(question_id, question, inbox)
                    });
                }
                // Which flow (spec §6.3, D4, P4 Task 6): a label rule, else the signals; never
                // over the user's pick or once the Item started. Before the entry, which reads a
                // Research Item's flow for its plan.
                super::flow::propose_at_rating(state, inbox, item, rating);
                let bounds = bounds_of(inbox, &item.repo);
                let (mut entry, new) = rating_entry(
                    id,
                    item,
                    rating,
                    hash.clone(),
                    decided,
                    &bounds,
                    now,
                    &mut || next_question_id(id.as_str(), run, &state.questions, inbox),
                );
                if research::is_research(state, inbox, &entry) {
                    super::rating::no_plan_for_research(&mut entry);
                }
                *item = entry;
                events.extend(rated_line(item, id, rating, decided.big_repo, inbox, now));
                let lines = [
                    decided.cherry_pick_not_checked.clone(),
                    decided.resume_branch_not_checked.clone(),
                ];
                for line in lines.into_iter().flatten() {
                    item.add_line(now, line);
                }
                for (question, asking) in new {
                    questions.insert(question.clone(), asking);
                    asked.push(question);
                }
                // 2C-U1: a `design: needed` Item under `design.check` is asked its route with
                // its rating Questions, before the gate; once per Item (one answered before a
                // second rating stands). A route answer taken with a note (NOT_A_URL) routes
                // nothing: its re-ask went with the old rating's Questions, so it is asked again.
                let routed = questions.iter().any(|(question_id, question)| {
                    design::is_route(question)
                        && question.item() == Some(id)
                        && (!answered(question_id, question, inbox)
                            || taken_answer(question_id, question, inbox).is_some())
                });
                if !routed && takes_the_design_route(state, inbox, item) {
                    let route = next_question_id(id.as_str(), run, &state.questions, inbox);
                    questions.insert(route.clone(), design::route_choice(item, id, now));
                    asked.push(route);
                }
            }
        }
        RatingOutcome::Failed { reason } => {
            if let Some(item) = items.get_mut(id) {
                item.class = Class::Blocked;
                item.next = Some(format!("{RATING_FAILED}{reason}"));
            }
        }
    }
    // A Research rating reads the issue's comments before the session (2C-U14); a
    // rating's `dependsOn` is read for what still blocks the Item (2C-U11). Each counts in
    // the Run's settle set, so the gate is asked after its outcome.
    let work = match outcome {
        RatingOutcome::Done { .. } => {
            let mut work: Vec<Work> = depends_read(&mut next, id).into_iter().collect();
            work.extend(research::research_reads(&mut next, inbox, Some(id)));
            work
        }
        RatingOutcome::Failed { .. } => Vec::new(),
    };
    Patch {
        state: Some(next),
        asked,
        work,
        events,
        ..Patch::default()
    }
}

/// The routing log's line of a rating that landed on `item` (spec §8.10): its signals,
/// `bigRepo`, the table's cell ([`derived_tier`]) and that cell clamped by the repository's
/// floor and ceiling, the cell the Item would start on. None for a
/// rating with no signals, which only a store written before them holds.
fn rated_line(
    item: &Item,
    id: &ItemId,
    rating: &Rating,
    big_repo: bool,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> Option<RoutingLine> {
    let signals = rating.signals.clone()?;
    let repo = RepoName::new(&item.repo).ok()?;
    let rated = derived_tier(rating, big_repo);
    let (clamped, clamped_by) = routing::clamp(rated, &settings_of(inbox, &repo).bounds());
    Some(
        RoutingEvent::Rated {
            repo,
            item: id.clone(),
            signals,
            big_repo,
            rated,
            clamped,
            clamped_by,
        }
        .at(now),
    )
}

/// Adds `line` to the history of Item `id`, keyed by `now` in milliseconds, or the next free
/// millisecond when the Item has a line there already (two events in one write take `<ms>`
/// and `<ms>` + 1).
fn write_line(state: &mut HudState, id: &ItemId, now: &Timestamp, line: String) {
    if let Some(item) = state.items.get_mut(id) {
        item.add_line(now, line);
    }
}

/// The doc (id `id`) taken at `now` with `note`, and nothing else.
pub(super) fn noted(id: &InboxId, doc: &InboxDoc, now: &Timestamp, note: Option<&str>) -> Taking {
    Taking::Taken(Patch {
        inbox: taken(id, doc, now, note.map(str::to_owned)),
        ..Patch::default()
    })
}

/// The inbox change of taking the doc `id` at `now`, with `note`.
pub(super) fn taken(
    id: &InboxId,
    doc: &InboxDoc,
    now: &Timestamp,
    note: Option<String>,
) -> BTreeMap<InboxId, InboxDoc> {
    let mut doc = doc.clone();
    doc.take(now, note);
    BTreeMap::from([(id.clone(), doc)])
}

/// The state with its live batch closed at `now` (its start card's No); `None` without a live
/// batch.
///
/// Ruling I-8: the close aborts the batch's task, so a start in flight (a live Worker with no id:
/// a dispatch, an Agent's start, a restart, a start waiting for its host) never lands its
/// `Started`, and nothing would follow nor start that Worker again: a new Run's carry keeps a
/// live Worker, and `orphans` runs only for a resumed Run. The Stop takes each such start back
/// ([`take_back_start`], as a down dev server does), one line naming its Worker: the Item's
/// Class and rating stay, its slot and port are free, and a new Run's board step adopts the
/// row its `--bg` made (I12) or the dispatch starts it past the gate. That `--bg` may have run
/// and its turn ended since, which neither the board step nor a fresh one rule adopts: the
/// Item keeps the Stop's time (`item.startTakenBackAt`), so its next start is an orphan's
/// whose one rule reads the rows since the Stop (`dispatch::start_bound`) and adopts that row
/// whatever its turn (issue #39). A Worker with an id runs on, kept on its Item.
pub(super) fn stopped(state: &HudState, now: &Timestamp) -> Option<HudState> {
    state.workspace.live()?;
    let mut items = state.items.clone();
    for item in items.values_mut() {
        let Some(worker) = item
            .worker
            .as_ref()
            .filter(|worker| worker.state.is_live() && worker.id.is_none())
        else {
            continue;
        };
        let name = WorkerName::of_item_as(item, worker.role)
            .map_or_else(|| "its Worker".to_owned(), |name| name.as_str().to_owned());
        take_back_start(item);
        item.start_taken_back_at = u64::try_from(now.epoch_millis()).ok();
        let line = format!("{STOP_TOOK_BACK}{name}");
        // Issue #128: a kept `failed` Worker is the HUD's BLOCKED: its `next` says why.
        if item.worker.is_some() {
            item.next = Some(line.clone());
        }
        item.add_line(now, line);
    }
    let mut workspace = state.workspace.clone();
    if let Some(batch) = workspace.live_mut() {
        batch.state = BatchState::Closed;
        batch.done_at = Some(now.clone());
        // A closed batch reads no board.
        batch.board_error = None;
        batch.board_awaited = false;
    }
    Some(HudState {
        workspace,
        items,
        ..state.clone()
    })
}

fn only_inbox(inbox: BTreeMap<InboxId, InboxDoc>) -> Patch {
    Patch {
        inbox,
        ..Patch::default()
    }
}

/// Whether Item `item`'s planner works now: live, or with a resume or a start pending. A
/// revision cannot go to it then (Task 8): its next turn writes the plan the reviewer reads.
#[must_use]
pub(crate) fn planner_busy(item: &Item) -> bool {
    item.worker.as_ref().is_some_and(|worker| {
        worker.role == Some(Role::Plan) && (worker.state.is_live() || worker.pending.is_some())
    })
}

/// Sends `text` (a `revise`'s findings, the user's words at the doubt card) to Item `id`'s
/// planner (spec §4), kept as `plan.revising` until the planner writes its next plan. A done or
/// failed planner with a session is resumed in place, as a fix resumes a Worker: its row
/// stopped, then its session resumed with `text`, kept in `worker.pending`, the planner
/// `working` with `delivered` (its ended turn is then acted on even when it repeats the plan,
/// `planner::acts_again`). With no session (a new Run carries the plan, not the session) the
/// planner goes and the line [`plan_review::NEW_PLANNER`] says so: the commit's dispatch starts
/// a fresh planner with the plan and `text` (`planner::step`, `planner::revision_of`), a paid
/// start under the usual caps, gate, guard and window rule. The caller checks
/// [`planner_busy`] first.
pub(crate) fn to_the_planner(
    id: &ItemId,
    item: &mut Item,
    text: String,
    now: &Timestamp,
) -> Vec<Work> {
    let Some(plan) = item.plan.as_mut() else {
        return Vec::new();
    };
    plan.revising = Some(text.clone());
    plan.resume_working = false;
    plan.resume_landed_at = None;
    item.next = None;
    let session = item
        .worker
        .as_ref()
        .filter(|worker| {
            worker.role == Some(Role::Plan) && !worker.state.is_live() && worker.pending.is_none()
        })
        .and_then(|worker| worker.session_id.clone());
    let Some(session_id) = session else {
        item.worker = None;
        item.add_line(now, plan_review::NEW_PLANNER.to_owned());
        return Vec::new();
    };
    let Some(worker) = item.worker.as_mut() else {
        return Vec::new();
    };
    // The resume once again, as on a fresh start (Ruling 2B-U12), as a delivery does.
    worker.resumed &= worker.state != WorkerState::Failed;
    worker.pending = Some(PendingWork::Resume {
        stop: worker.id.clone(),
        session_id,
        text,
        since: u64::try_from(now.epoch_millis()).ok(),
        rule: None,
        docs: Vec::new(),
    });
    worker.state = WorkerState::Working;
    worker.delivered = true;
    pending_work(id, worker, false).into_iter().collect()
}

/// Item `id` and its plan, while a verdict on its plan of `round` whose text hashed `hash`
/// still lands: the plan is under that round's review, not approved, of that text, and the
/// Item is neither done nor skipped.
fn plan_under_review<'a>(
    state: &'a HudState,
    id: &ItemId,
    (round, hash): (u8, &TextHash),
) -> Option<(&'a Item, &'a WorkPlan)> {
    let item = state.items.get(id)?;
    let plan = item.plan.as_ref()?;
    let lands = plan.reviewing == Some(round)
        && !plan.is_approved()
        && TextHash::of_text(&plan.text) == *hash
        && !matches!(item.class, Class::Done | Class::Skipped);
    lands.then_some((item, plan))
}

/// The plan review of Item `id`'s plan of `round` that failed on the usage limit (issue #78):
/// no card with "no review", the line "the plan review hit the usage limit: …" and the same
/// [`Work::ReviewPlan`] again, which the usage hold keeps until the reset.
fn plan_review_again(state: &HudState, id: &ItemId, round: u8, now: &Timestamp) -> Option<Patch> {
    let mut next = state.clone();
    next.items
        .get_mut(id)?
        .add_line(now, usage_hold::hit_the_limit("the plan review"));
    Some(Patch {
        state: Some(next),
        work: vec![Work::ReviewPlan {
            item: id.clone(),
            round,
        }],
        ..Patch::default()
    })
}

/// What the plan reviewer's verdict on Item `id`'s plan of `round`, its text hashed `hash`,
/// commits (spec §4); none when the plan is not that round's nor that text (a later round, a
/// plan a message rewrote under the same round, a plan dropped or approved), so a verdict
/// lands once and never on text it did not read. Each verdict writes its routing line
/// (`RoutingEvent::Plan`).
///
/// - `revise` with rounds left (at most [`plan_review::MAX_ROUNDS`]): the round counted, the
///   line "plan revised: round <k>", the findings to the planner ([`to_the_planner`]); none
///   while the planner works (its next plan is reviewed).
/// - Else the Plan card (user-flow spec §5.5, `plan_card::card_of`) under `<item>-plan-<k>`,
///   its review the verdict ([`plan_review::card_review`]: `approve`, with the line
///   [`plan_review::REVIEWER_APPROVES`]; `doubt` or a third `revise`; `Err(reason)`, a call
///   that failed twice, "no review"), `next` "waits for your answer" (a blocked Item keeps its
///   block's line). On a step 5 set to Ask me the reviewer's `approve` approves nothing: only
///   the user's Approve starts the Worker (Review Focus 5).
/// - On a step 5 set to Automatic (D8, the Item's flow's: `flow::of_item`), the reviewer's
///   `approve` approves the plan with no card (`PlanApprover::Automatic`, each point's
///   default, the lines [`plan_review::REVIEWER_APPROVES`] and
///   [`plan_review::APPROVED_AUTOMATIC`]); its commit's dispatch starts the Worker. A doubt, a
///   failed review or the Item's "Plan first" still asks the card.
/// - The card names the other Items of the batch whose ready plan changes the same files
///   (`plan_files::overlaps`, issue #94); an overlap asks the card on Automatic too.
/// - A failed review while the reading shows the usage limit asks no card
///   ([`plan_review_again`], issue #78).
fn plan_reviewed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    (round, hash): (u8, &TextHash),
    outcome: &Result<plan_review::PlanVerdict, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let (item, plan) = plan_under_review(state, id, (round, hash))?;
    if outcome.is_err() && usage_hold::limit_resets(state, now).is_some() {
        return plan_review_again(state, id, round, now);
    }
    let busy = planner_busy(item);
    let mut next = state.clone();
    let mut patch = Patch::default();
    let line = |outcome| {
        RoutingEvent::Plan {
            item: id.clone(),
            round,
            outcome,
        }
        .at(now)
    };
    match outcome {
        Ok(verdict)
            if verdict.verdict == plan_review::Verdict::Revise
                && plan.rounds < plan_review::MAX_ROUNDS =>
        {
            if busy {
                return None;
            }
            let item = next.items.get_mut(id)?;
            let plan = item.plan.as_mut()?;
            plan.reviewing = None;
            plan.rounds += 1;
            let k = plan.rounds;
            item.add_line(now, plan_review::revised(k));
            patch.work = to_the_planner(
                id,
                item,
                plan_review::revise_text(k, &verdict.findings),
                now,
            );
            patch.events.push(line(routing::PlanOutcome::Revised));
            patch.state = Some(next);
            return Some(patch);
        }
        Ok(verdict) if verdict.verdict == plan_review::Verdict::Approve => {
            patch.events.push(line(routing::PlanOutcome::Approved));
        }
        Ok(_) => patch.events.push(line(routing::PlanOutcome::Doubt)),
        Err(_) => patch.events.push(line(routing::PlanOutcome::Failed)),
    }
    let (review, findings) = plan_review::card_review(outcome);
    let approves = matches!(review, plan_card::PlanReview::Approve { .. });
    let flow = flow::of_item(state, inbox, item);
    let mut card = plan_card::card_of(
        &plan.text,
        &item.title,
        review,
        plan_card::PlanShape::of(&flow),
    );
    card.detail.findings = findings;
    // Issue #94: the other plans of the batch that change the same files.
    card.overlaps = plan_files::overlaps(state, id, &plan.text);
    // D8: step 5's "Who approves" set to Automatic takes the reviewer's `approve` as the plan's
    // approval, with each point's default; the user's "Plan first" on the Item still asks, and
    // so does an overlap with another plan (issue #94).
    if approves
        && !flow.plan_asks()
        && card.overlaps.is_empty()
        && planner::plan_command(inbox, id, item) != Some(true)
    {
        let item = next.items.get_mut(id)?;
        let plan = item.plan.as_mut()?;
        plan.reviewing = None;
        plan.revising = None;
        plan.approved = Some(planner::PlanApprover::Automatic);
        plan.decisions = plan_card::default_decisions(&card);
        if item.next.as_deref() == Some(WAITS_FOR_ANSWER) {
            item.next = None;
        }
        planner::startable_once_approved(id, item, &state.questions, inbox);
        item.add_line(now, plan_review::REVIEWER_APPROVES.to_owned());
        item.add_line(now, plan_review::APPROVED_AUTOMATIC.to_owned());
        patch.state = Some(next);
        return Some(patch);
    }
    let question = plan_card::plan_question(id, card, now);
    let asked_text = asked_line(&question);
    let qid = ask(
        &mut next,
        &state.questions,
        inbox,
        &plan_card::card_prefix(id),
        question,
    )?;
    patch.asked.push(qid);
    let item = next.items.get_mut(id)?;
    if let Some(plan) = item.plan.as_mut() {
        plan.reviewing = None;
        plan.revising = None;
    }
    // A blocked Item keeps its block's line (its planner's, a hold's): the user's Approve
    // frees only an Item its planner alone blocks (`planner::startable_once_approved`), and
    // reads that line.
    if item.class != Class::Blocked {
        item.next = Some(WAITS_FOR_ANSWER.to_owned());
    }
    if approves {
        item.add_line(now, plan_review::REVIEWER_APPROVES.to_owned());
    }
    item.add_line(now, asked_text);
    patch.state = Some(next);
    Some(patch)
}

pub(crate) mod ask_me;
pub(crate) mod disputes;
pub mod file_card;
pub(crate) mod if_fails;
pub(crate) mod lane_approval;
pub(crate) mod own_steps;
pub(crate) mod pause;
pub(crate) mod qa_decision;
mod quick_read;
mod review_card;
mod review_items;
pub(crate) mod splits;
mod take_over;
#[cfg(test)]
mod tests;
pub(crate) mod usage_hold;
mod views;

pub(crate) use pause::{held_out, start_in_flight};
#[cfg(test)]
pub(crate) use views::{apply, take};
pub(crate) use views::{apply_with, resume_all, resuming_all, take_with};
