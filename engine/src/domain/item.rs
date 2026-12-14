//! The Item: one unit of work in a Run.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::board::IssueKey;
use super::clean_up::IgnoredAtChecks;
use super::epic::Unfinished;
use super::fix_round::OpenRound;
use super::flow_step::FlowStep;
use super::host::HostName;
use super::ids::{BatchId, InboxId, ItemId, RepoName, Timestamp};
use super::planner::WorkPlan;
use super::probe::PrKey;
use super::rating::{Rating, TextHash};
use super::repo_settings::ConflictWay;
use super::routing::{Route, Signals, Tier};
use super::worker::{Role, StartKind};

/// A link beyond the Item's own issue and PR: a parent, a design spec, a linked PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct Link {
    /// The text the HUD shows.
    #[schemars(
        description = "What the link is, as the HUD shows it beside the Item: Issue, Parent, \
                       Figma, PR, each with its number where it has one."
    )]
    pub label: String,
    /// Where it goes.
    #[schemars(description = "Its full URL.")]
    pub url: String,
}

/// The classification the start step gives an Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Class {
    /// Waits for a free worker.
    Todo,
    /// Has an open PR under review.
    InReview,
    /// Cannot go on without the user.
    Blocked,
    /// Waits for the Item it is chained to.
    Chained,
    /// Tracks its sub-issues.
    Umbrella,
    /// Resumes the work a linked PR or branch holds.
    Resume,
    /// Finished.
    Done,
    /// Left out of the Run.
    Skipped,
    /// Its PR merged, and its cherry-pick PR onto the Setup's cherry-pick branch is being
    /// made or is open (3A-U1): `done` once that PR merges, or is left to the user.
    CherryPick,
}

impl Class {
    /// Whether an Item of this Class follows its PR (Plan 3A): `in-review`, and
    /// `cherry-pick` (its cherry-pick PR, 3A-U1).
    #[must_use]
    pub(crate) fn follows_a_pr(self) -> bool {
        matches!(self, Self::InReview | Self::CherryPick)
    }

    /// Whether an Item of this Class is rated (`carry::to_rate`): `todo`, `resume` or
    /// `in-review`. One may be rating now, so a probe reads its text hash (Ruling B-F1).
    #[must_use]
    pub(crate) fn takes_a_rating(self) -> bool {
        matches!(self, Self::Todo | Self::Resume | Self::InReview)
    }
}

/// How an Item is numbered: an issue number, or `req-<k>` for a request-born Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum ItemNumber {
    /// An issue number such as `101`.
    Int(u32),
    /// A request number such as `"req-1"`.
    Text(String),
}

impl ItemNumber {
    /// The issue number; none for a request's `req-<k>`.
    #[must_use]
    pub(crate) fn int(&self) -> Option<u32> {
        match self {
            Self::Int(number) => Some(*number),
            Self::Text(_) => None,
        }
    }
}

impl fmt::Display for ItemNumber {
    /// The number as JS's `String(n)` writes it: `101`, or `req-1`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(number) => write!(f, "{number}"),
            Self::Text(text) => f.write_str(text),
        }
    }
}

/// What a Worker is doing for an Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum WorkerState {
    /// On it.
    Working,
    /// Waits for the user or an answer.
    Blocked,
    /// No longer live, its work not done: it ended with no result line twice, with a
    /// `BLOCKED:` line on Opus, with no transcript after its resume once, or it was stopped
    /// (a skip, an Item that ended, a start the Run took back), whatever its last line said
    /// (a skipped Worker that ended with `QA:` too). It holds no slot and is not followed.
    Failed,
    /// Opened its PR.
    Done,
}

/// Whether an Item's agent session runs a turn now (issue #102), as the agents poll last read
/// its row (`agents::session_activity`): a live fact, never stored. Only a busy session runs
/// an agent; one whose turn ended, was cut by the usage limit or waits on the user is idle,
/// whatever the Worker's stored state says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum SessionActivity {
    /// Mid-turn, or right after its start: an agent runs.
    Busy,
    /// Alive or gone, but no turn runs.
    Idle,
}

/// The `claude --bg` agent doing an Item. The HUD reads `state`, `port` and `host`; the rest is
/// the engine's, by which it follows the Worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is an independent engine-only mark the store keeps, skipped while false"
)]
pub struct Worker {
    /// What it is doing.
    pub state: WorkerState,
    /// The dev-server port, when it runs one.
    pub port: Option<u16>,
    /// Engine-only: the HUD never reads it. The
    /// `claude` job id `--bg` printed (`claude stop <id>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub id: Option<String>,
    /// Engine-only: the HUD never reads it. The
    /// session's id: its transcript, and `--resume`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub session_id: Option<String>,
    /// The machine the Worker runs on: written when its start is sent (user-flow P3 Task 7, the
    /// dispatch's choice, [`Item::machine`]), and by the row its start made or adopted. Every
    /// later step of the Item runs there. The HUD reads it for the host's QA address (spec §4.8)
    /// and for MACHINE DOWN (D7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host: Option<HostName>,
    /// Engine-only: the HUD never reads it. The hash of
    /// the last result text the engine acted on, so the same tail is never acted on twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub last_result: Option<TextHash>,
    /// Engine-only: the HUD never reads it. Whether the
    /// engine resumed this Worker once after a turn that ended with no result line (the
    /// resume-once mark, Ruling 2A-P8); cleared when a result line lands. Not written while
    /// false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub resumed: bool,
    /// Engine-only: the HUD never reads it. The Worker's
    /// work the engine committed and has not seen land yet (a restart's stop and start, the
    /// resume once): a resumed Run hands it out again (Task 14), so an engine that died
    /// between the commit and the work neither loses it nor acts on the old session again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub pending: Option<PendingWork>,
    /// Engine-only: the HUD never reads it. Whether the
    /// user's words reached this Worker (a relay's Allow or Deny, a delivery) since its last
    /// ended turn: that turn's last line is written as the history line "<name>: <line>"
    /// (Ruling 2B-P15), and a `BLOCKED:` right after a Deny blocks the Item (Ruling 2B-U7).
    /// Cleared by that turn; not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub delivered: bool,
    /// What makes this Worker an Agent: the one step it does for the Item before its own
    /// Worker (the hand-off cause, the design proposals, the work plan); none for the Item's
    /// own Worker. Its name, Tier and result rule follow it, and the HUD tells an Agent from
    /// the Item's own Worker by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role: Option<Role>,
    /// Engine-only: the HUD never reads it. Whether this
    /// Worker reported `BLOCKED:` and its Item went On Hold by the proposal's Yes (2C-U13):
    /// kept `done` with its session, it is resumed on 1b's continue Yes, never replaced by a
    /// new Worker, and the docs queued for it wait for that resume. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub held: bool,
    /// Engine-only: the HUD never reads it. Whether its
    /// last `BLOCKED:` came right after the user's Deny (Ruling 2B-U7), read at that turn
    /// (before `delivered` is cleared): a No to its On Hold proposal then blocks the Item
    /// with no escalation. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub blocked_after_deny: bool,
    /// Engine-only: the HUD never reads it. The conflict
    /// way this Worker's prompt was filled with (Ruling 3B-P2): a conflict fix sent to it
    /// keeps that way whatever the repository's setting is now. None for an adopted row and
    /// for a store from before the field (the setting then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub conflict: Option<ConflictWay>,
    /// Engine-only: the HUD never reads it. The last message of the turn that ended on
    /// `BLOCKED:` (its last 16 KiB, spec §8.6; the hand-over note carries its last 4 KiB), kept
    /// for the FAIL its On Hold proposal's No or its blocker read decides later, and for the
    /// issue the Worker drafted in it (issue #151). None for any other end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub last_message: Option<String>,
    /// Engine-only: the HUD never reads it. Whether this Agent runs on its one escalation step,
    /// which only a `retry` takes (spec §8.6, `routing::agent_escalation`; its `BLOCKED:` blocks
    /// at once, the user's ruling of 2026-11-15): the flag of its own Worker, never the Item's
    /// count. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub escalated: bool,
    /// Engine-only: the HUD never reads it. Whether this session runs on the ceiling card's
    /// grant (spec §8.6, a "try once" past the ceiling), written when its start lands: a fix for
    /// it starts a new session on the fix round's cell, never resumes it, in this Run or a
    /// later one (the Worker is carried; the route's grant is not). Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub granted: bool,
    /// Engine-only (spec §8.7): its start was taken back by the usage window rule, and waits on
    /// it (`rules::window_pass` starts it again); cleared when it starts again or goes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub window_held: bool,
    /// Engine-only (spec §8.10): when an Agent's session landed, its try's start for the routing
    /// log's `try` line (the Item's own Worker's is on its route); cleared when that try ends.
    /// Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub try_began: Option<super::ids::Timestamp>,
    /// Engine-only (P1 Task 10): the last message above the Worker's newest `READY:` or `QA:`
    /// line, its PR text (`Title: <title>`, then the body), which the publish opens the PR with.
    /// Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub pr_text: Option<String>,
    /// Engine-only: the HUD never reads it. Set when a fix round resumed the Item's own Worker
    /// (a check's or a reviewer's, `rules::resume_for_checks`), until its next ended turn is
    /// acted on: whether that resume's new turn is known to have run, so an end whose text
    /// repeats the last one acted on (a `FIXED:` at the same commit) is acted on once, and the
    /// old tail read before the new turn booted never is ([`FixTurn::is_new`], the P1 minor
    /// that left such an Item waiting). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub fix_turn: Option<FixTurn>,
    /// Engine-only: the HUD never reads it. Set when any resume of this Worker landed (a
    /// relay's copy, a delivery, a fix round, the resume once, a planner's revise), until its
    /// next ended turn is acted on: when it landed, whether its row was read busy since, and
    /// the resume as it was sent, so a resume that never runs a turn ends in a block within
    /// [`ResumeTurn::NO_TURN_MS`] and a `retry` sends it again (the P2 try 2). Not written
    /// while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub resume_turn: Option<ResumeTurn>,
    /// Engine-only: the HUD never reads it. Whether a message reached this Worker while it
    /// waited at its open QA card (issue #86): its next ended turn, with no result line or its
    /// same `QA:` line, is its reply, and it waits at that card again. Cleared by that turn;
    /// not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub answers_at_qa: bool,
    /// Engine-only: the HUD never reads it. Whether this Worker's last start or resume failed
    /// or was taken back, so its `--bg` (or `--bg --resume`) may have run a session Jarvis never
    /// saw (bounded resources, Rulings R7 and R9): set by `rules::start_failed` when the Worker
    /// is kept `failed` and by `rules::take_back_start`; cleared when a session of it lands (its
    /// start, an adoption, a resume) and when an end sends its clean up. While it holds, no end
    /// cleans up its worktree: the sweep, which reads the real rows, does. Not written while
    /// false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub start_unconfirmed: bool,
}

/// What the engine knows of the turn the last resume of a Worker started ([`Worker::resume_turn`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeTurn {
    /// When the resume's `Resumed` landed.
    pub landed_at: Timestamp,
    /// The Worker's row was read busy (`working` with a status) since: a turn runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub working: bool,
    /// The resume as it was sent ([`PendingWork::Resume`]): a `retry` after
    /// [`NO_NEW_TURN`] sends its text, grant and docs again to the Worker's session.
    pub sent: PendingWork,
}

impl ResumeTurn {
    /// How long a resumed Worker's row may stay `working`/`idle` over the text acted on, never
    /// read busy, before the resume is taken for one that never ran a turn: two minutes, eight
    /// polls (a copy shows `busy` within seconds). The P2 try 2 waited 61 minutes on such a row.
    pub const NO_TURN_MS: i64 = 120_000;

    /// Whether the resume never ran a turn at `now`: never read busy, and landed
    /// [`ResumeTurn::NO_TURN_MS`] or more ago.
    #[must_use]
    pub fn never_ran(&self, now: &Timestamp) -> bool {
        !self.working && now.epoch_millis() >= self.landed_at.epoch_millis() + Self::NO_TURN_MS
    }
}

/// The `next` of an Item whose Worker's resume ran no turn ([`ResumeTurn::never_ran`]): its
/// `retry` sends the same resume again. A planner's revise has its own words
/// (`planner::NO_NEW_TURN`).
pub(crate) const NO_NEW_TURN: &str = "no new turn after its resume";

/// What the engine knows of the turn a fix round's resume started ([`Worker::fix_turn`]), as a
/// planner's plan knows its revise's (`planner::acts_again`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixTurn {
    /// The Worker's row was read `working` since the resume was delivered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub working: bool,
    /// When the resume's `Resumed` landed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed_at: Option<Timestamp>,
}

impl FixTurn {
    /// Whether an ended turn read at `now` is the resume's new turn: its row was read `working`
    /// since, or `now` is `planner::RESUME_GRACE_MS` or more past the `Resumed` (a turn shorter
    /// than one poll).
    #[must_use]
    pub fn is_new(&self, now: &Timestamp) -> bool {
        self.working
            || self.landed_at.as_ref().is_some_and(|landed| {
                now.epoch_millis() >= landed.epoch_millis() + super::planner::RESUME_GRACE_MS
            })
    }
}

/// A Worker's work in flight ([`Worker::pending`]), as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PendingWork {
    /// A restart (an escalation, a generic-prompt Yes, a `retry`): the stop of the Worker that ran,
    /// by its job id, then a start of `start`'s kind. Cleared by the start's row.
    #[serde(rename_all = "camelCase")]
    Restart {
        /// The job id of the Worker the start replaces; none when none ran.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop: Option<String>,
        /// Which start.
        start: StartKind,
    },
    /// The resume once: the stop of the live row, when it lived, then the resume of
    /// `session_id` with `text`. Cleared by the resume's row.
    #[serde(rename_all = "camelCase")]
    Resume {
        /// The job id stopped first; none when the row no longer lived.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop: Option<String>,
        /// The session to resume.
        session_id: String,
        /// What goes on stdin.
        text: String,
        /// When the resume was committed (epoch ms): its one rule adopts no row that started
        /// before it (`agents::started_since`), so the Worker's own earlier ended row is never
        /// taken for the resume's. None on a store from before the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
        /// An Allow's grant (a named copy in the worktree): its rules, `--allowedTools <r1>
        /// <r2> --`, or Safe auto until the next step (D12); none for every other resume
        /// (Ruling 2B-P2). A store before user-flow P2 Task 6 holds one rule as a string.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "super::held_call::stored_grant"
        )]
        rule: Option<super::held_call::Grant>,
        /// The queued inbox docs the resume delivers (Plan 2B Task 6); empty until then.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        docs: Vec<InboxId>,
    },
}

impl Worker {
    /// A Worker in `state` on `port`, the engine knowing nothing else of it yet: no id,
    /// sessionId, host or last result, no mark and no work in flight.
    #[must_use]
    pub fn new(state: WorkerState, port: Option<u16>) -> Self {
        Worker {
            state,
            port,
            id: None,
            session_id: None,
            host: None,
            last_result: None,
            resumed: false,
            delivered: false,
            pending: None,
            role: None,
            held: false,
            blocked_after_deny: false,
            conflict: None,
            last_message: None,
            escalated: false,
            granted: false,
            window_held: false,
            try_began: None,
            pr_text: None,
            fix_turn: None,
            resume_turn: None,
            answers_at_qa: false,
            start_unconfirmed: false,
        }
    }

    /// Whether its start is sent and its row has not shown (D7, Ruling R14): `working` with no
    /// job id yet. The snapshot's `startInFlight` reads it (`rules::start_in_flight`, which leaves
    /// out a start the pause holds).
    #[must_use]
    pub(crate) fn start_in_flight(&self) -> bool {
        self.state == WorkerState::Working && self.id.is_none()
    }

    /// An Agent of `role`, its start in flight: `working`, no port (an Agent runs no dev
    /// server, 2C-U8), the engine knowing nothing else of it yet.
    #[must_use]
    pub(crate) fn agent(role: Role) -> Self {
        Worker {
            role: Some(role),
            ..Worker::new(WorkerState::Working, None)
        }
    }
}

impl WorkerState {
    /// Whether a Worker in this state lives: on it (`working`) or waiting (`blocked`).
    #[must_use]
    pub(crate) fn is_live(self) -> bool {
        matches!(self, Self::Working | Self::Blocked)
    }
}

/// Whether `item` has a live Worker (`working` or `blocked`): a board read leaves such an
/// Item as the Run has it, and it is neither rated nor dispatched again.
#[must_use]
pub(crate) fn has_live_worker(item: &Item) -> bool {
    item.worker
        .as_ref()
        .is_some_and(|worker| worker.state.is_live())
}

/// One word of a Gate (G1 to G4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum GateWord {
    /// Passes.
    Ok,
    /// G1: the PR conflicts.
    Conflict,
    /// G2 or G4: a check is running.
    Run,
    /// G2: CI is red.
    Red,
    /// Not applicable.
    Na,
    /// G3: waits for a review.
    Wait,
    /// G3: the approval is of an older head.
    Stale,
    /// G3: changes were requested.
    Changes,
    /// G4: the design differs.
    Differs,
}

/// The four PR checks `[G1, G2, G3, G4]`.
///
/// Items written before the words carry booleans (`true` ok, `false` the gate's failing
/// word, `null` not applicable); both forms are accepted and written back as read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum Gates {
    /// The gate words.
    Words([GateWord; 4]),
    /// The legacy booleans.
    Legacy([Option<bool>; 4]),
}

/// Whose move a PR waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum WaitOwner {
    /// Jarvis.
    Jarvis,
    /// A reviewer.
    Reviewer,
    /// CI.
    Ci,
    /// The user.
    You,
}

/// Whose move a PR waits on, and the sentence the HUD shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PrWait {
    /// Who must move.
    pub owner: WaitOwner,
    /// The reviewer's login, when the owner is a reviewer.
    pub who: Option<String>,
    /// The sentence the HUD shows.
    pub text: String,
}

/// An Item's pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pr {
    /// The PR number.
    pub number: u32,
    /// GitHub's review decision, such as `REVIEW_REQUIRED`; `null` before one.
    pub review: Option<String>,
    /// The four gates.
    pub gates: Gates,
    /// Whose move it waits on. Items written before `pr.wait` omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wait: Option<PrWait>,
    /// `true` when the PR's head is in another repository (a fork, 3A-U4); absent otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub fork: bool,
    /// engine-only: the head commit's full oid the last facts read found (Ruling 3A-P4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub head: Option<String>,
    /// engine-only: the head branch's name the last facts read found, which an escalation in a
    /// fix round starts on (3B-U3).
    #[serde(rename = "headRef", default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub head_ref: Option<String>,
    /// engine-only: the fork holding that branch, when the PR is a fork's (3A-U4, 3B-U3).
    #[serde(rename = "headRepo", default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub head_repo: Option<RepoName>,
    /// engine-only: the head the design check last checked (Task 11).
    #[serde(
        rename = "designHead",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(skip)]
    pub design_head: Option<String>,
    /// engine-only: the design check's table of differences at `designHead` (G4
    /// `differs`), which the next read sends as the design fix (Task 11).
    #[serde(
        rename = "designRows",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(skip)]
    pub design_rows: Option<String>,
    /// engine-only: which local copy the check behind `designRows` read, in the words the
    /// design fix ends with (issue #138): the Worker learns the table may be against an old
    /// copy.
    #[serde(
        rename = "designAgainst",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(skip)]
    pub design_against: Option<String>,
    /// engine-only: the file name of the design's local copy a design check fetched by URL
    /// into the Item's copies folder on its clone's host (3A-U6), so it is fetched once.
    #[serde(
        rename = "designCopy",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(skip)]
    pub design_copy: Option<String>,
    /// The PR's fix rounds, oldest first (step 12); absent while it has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<FixRound>>", optional)]
    pub rounds: Vec<FixRound>,
    /// engine-only: the fix round between its send and its end: its key map, lease and the
    /// Worker's replies to post (P1 Task 11).
    #[serde(rename = "openRound", default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub open_round: Option<OpenRound>,
    /// engine-only: since when (ms) the reads found this head approved and waiting on CI (issue
    /// #152, `ci_start::track_wait`): past `ci_start::APPROVED_WAIT` the CI card asks the user.
    #[serde(
        rename = "ciWaitSince",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(skip)]
    pub ci_wait_since: Option<u64>,
    /// engine-only: each head (12 characters) the reads found, oldest first, at most
    /// [`Pr::SEEN_HEADS`] (issue #154, `by_hand`): the report's "Done by hand" names a head
    /// Jarvis did not push as a commit of someone else.
    #[serde(rename = "headsSeen", default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub heads_seen: Vec<SeenHead>,
    /// engine-only: Jarvis sent a merge of this PR (issue #154): a merge read after it is
    /// Jarvis's own, one with no send is someone else's.
    #[serde(
        rename = "mergeSent",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    #[ts(skip)]
    pub merge_sent: bool,
    /// engine-only: when a read first found this PR merged though Jarvis sent no merge of it
    /// (issue #154, `by_hand::note_merge`).
    #[serde(
        rename = "mergedByHandAt",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(skip)]
    pub merged_by_hand_at: Option<Timestamp>,
}

/// A head of a PR a read found, and when (issue #154, `Pr.headsSeen`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenHead {
    /// The head's first 12 characters.
    pub head: String,
    /// When the read found it.
    pub at: Timestamp,
}

/// What sent a PR back to its Worker for a fix round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RoundCause {
    /// A review asked for changes.
    Review,
    /// A Check failed.
    Checks,
    /// The branch conflicts with the default branch.
    Conflict,
    /// The design check found differences.
    Design,
    /// A reviewer of the Review step (step 9) found a blocking finding in a fix round's commit
    /// (`by` the reviewers' names); a GitHub review is [`RoundCause::Review`].
    Reviewer,
}

/// One fix round of a PR (step 12): its number, what caused it, who asked, the head it fixed,
/// and when it began.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FixRound {
    /// The round's number, from 1.
    pub n: u32,
    /// What caused it.
    pub cause: RoundCause,
    /// Who the round answers: a review round's reviewer (their login), a checks round's failing
    /// check (a Check's command name such as `e2e`, or a CI check's name: the HUD reads "check
    /// <by> failed", Ruling R37); none for a conflict or the design check.
    pub by: Option<String>,
    /// The head commit (its full oid) the round's push made; none before it pushed.
    pub head: Option<String>,
    /// When the round began.
    pub at: Timestamp,
}

impl Pr {
    /// How many heads [`Pr::heads_seen`] keeps.
    pub(crate) const SEEN_HEADS: usize = 32;

    /// PR `number` as a Worker's `PR:` line opens it: no review yet, every gate `na`, no
    /// facts read.
    #[must_use]
    pub(crate) fn opened(number: u32) -> Self {
        Pr {
            number,
            review: None,
            gates: Gates::Words([GateWord::Na; 4]),
            wait: None,
            fork: false,
            head: None,
            head_ref: None,
            head_repo: None,
            design_head: None,
            design_rows: None,
            design_against: None,
            design_copy: None,
            rounds: Vec::new(),
            open_round: None,
            ci_wait_since: None,
            heads_seen: Vec::new(),
            merge_sent: false,
            merged_by_hand_at: None,
        }
    }
}

/// What a start card's row set for an Item (D14): the Tier and the machine it starts on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StartChoice {
    /// The Tier; `null`: the rating's.
    pub tier: Option<Tier>,
    /// The machine; `null`: the dispatch's first free one.
    pub host: Option<HostName>,
}

/// The paths a Worker's change touches, as the Checks' diff read them at the commit `sha` (its
/// 12-character form; user-flow P4 Task 3). Engine-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedPaths {
    /// The commit the diff was read at.
    pub sha: String,
    /// The paths.
    pub paths: Vec<String>,
}

impl ChangedPaths {
    /// Whether these paths are the change at the commit `sha` (either spelling); paths of no
    /// known commit (a store of 87e1a067's shape) are no commit's.
    #[must_use]
    pub fn at(&self, sha: &str) -> bool {
        !sha.is_empty()
            && !self.sha.is_empty()
            && (self.sha.starts_with(sha) || sha.starts_with(&self.sha))
    }

    /// Reads the stored value: `{sha, paths}`, or the bare list a store saved at 87e1a067
    /// (P4 Task 3's first shape), whose commit is not known.
    fn read<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Self>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Now(ChangedPaths),
            List(Vec<String>),
        }
        Ok(
            Option::<Stored>::deserialize(deserializer)?.map(|stored| match stored {
                Stored::Now(changed) => changed,
                Stored::List(paths) => Self {
                    sha: String::new(),
                    paths,
                },
            }),
        )
    }
}

/// The Ask me card of one step of an Item (P4 Task 4, D10; engine-only, stored, so a restart
/// keeps it): the step, its card, whether the card still waits for its answer, the work it holds
/// until the answer, the `next` the Item had before the card, and what its Stop blocked (the
/// Class and the Worker's state; its RETRY puts them back). Step 12's card holds no work: it
/// asks before the round at `round` (the PR's head); step 14's keeps the merge it follows up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepAsk {
    /// The step that asks.
    pub step: super::flow_step::BuiltInStep,
    /// Its card, `<item>-ask-<step>-<k>`; none for a step 12 round If it fails skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<super::ids::QuestionId>,
    /// Whether the card waits for its answer.
    #[serde(default)]
    pub waits: bool,
    /// The work that waits for the answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<super::rules::Work>,
    /// The Item's `next` before the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// The Class the card's Stop blocked the Item from; none until Stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Class>,
    /// The Worker's state before the card's Stop (none: no Worker, or a held start the Stop
    /// took back).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<WorkerState>,
    /// Step 12: the PR's head (12 characters) the round is asked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<String>,
    /// Step 12: the user skipped the round at `round` (the PR waits on the user there).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// Step 14: the merged PR's number and the issues it closes, which Run it follows up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<(u32, Vec<IssueKey>)>,
}

/// Where an own step in flight stands (P4 Task 5, D13; engine-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OwnPhase {
    /// Its Ask me card asks before it runs (D10).
    Asks,
    /// A gate: its question asks the user.
    Gate,
    /// Its work is out: a command, a fresh agent's call, a review.
    Runs,
    /// Its `step:` message is out to the Item's session; the session's `READY:` ends it.
    Sent,
    /// Its fix round is out to the session; the session's end runs it again.
    Fixing,
    /// It passed (or was skipped): the point goes on to its next own step.
    Passed,
    /// The session's fix ended: it runs again when the Item reaches its point.
    Again,
    /// It failed after its fix rounds: the Item is blocked on it (If it fails Stop or Ask me),
    /// with this reason.
    Failed {
        /// Why it failed.
        reason: String,
        /// Whether its failure card asks (If it fails: Ask me).
        asks: bool,
    },
}

/// An own step in flight on an Item (P4 Task 5; engine-only): one per point at most, kept until
/// the step passes, is skipped or the Item's run is read again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnRun {
    /// The own step.
    pub step: super::ids::OwnStepId,
    /// Its point.
    pub point: super::flow::OwnPoint,
    /// The commit it runs at (12 characters); none before a commit (after the plan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    /// The fix rounds it sent to the session.
    #[serde(default)]
    pub rounds: u8,
    /// Whether If it fails' Retry ran it once more already (its next fail stops).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retried: bool,
    /// Whether the user said Run it on its Ask me card, or RETRY.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub granted: bool,
    /// Whether its fail took the Item's one escalation already (Ruling R13 of P4): its next
    /// spent rounds take If it fails.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub escalated: bool,
    /// The reason of an escalation its fail asks for in this commit (transient: the result's
    /// rule takes it at once).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalates: Option<String>,
    /// Where it stands.
    pub phase: OwnPhase,
    /// Its open card (Ask me, the gate's, the failure card); none while none is asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<super::ids::QuestionId>,
    /// The work it holds until the point's own steps are done (after the plan: the first start).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<super::rules::Work>,
}

/// An own step an Item passed (P4 Task 5; engine-only): a command, a fresh agent and a review
/// pass at one commit (`sha`: a new commit runs them again); a gate and an agent step to the
/// session once (`sha` none).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnDone {
    /// The own step.
    pub step: super::ids::OwnStepId,
    /// The commit it passed at; none: once for the Item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    /// The write guard held it (its "would …" line): a pass only while the guard is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

/// One unit of work: an issue or a request-born one, in a batch or loose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Its number.
    pub n: ItemNumber,
    /// The batch it is in; absent: loose work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub batch: Option<BatchId>,
    /// What its start card's row set (D14); absent: the rating's Tier and the first free
    /// machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start_on: Option<StartChoice>,
    /// `owner/repo`.
    pub repo: String,
    /// Its title.
    pub title: String,
    /// What the rater called it, such as `Feature`; none before the rating.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub item_type: Option<String>,
    /// Where it came from, such as `board` or `hud`.
    pub source: String,
    /// Its Class.
    pub class: Class,
    /// Its Tier, such as `c2/high`: the cell its Worker runs on, or before a start the one it
    /// would start on; none before the rating.
    // Precisely (`worker::shown_tier`, whole-branch review): the cell the Item's kept session ran
    // on, else the next start's. A plain comment: the doc line above is in protocol 5's pinned
    // bindings, and a protocol bump for its wording alone was rejected.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "stored_tier"
    )]
    #[ts(optional)]
    pub tier: Option<Tier>,
    /// Its flow (user-flow P4, Task 6): the user's pick, else the proposal at its rating
    /// ([`super::flow::propose`]); none before either (it reads as Feature).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub flow: Option<super::ids::FlowId>,
    /// Why the engine proposed `flow` (user-flow P4 Task 6, D4): a label rule, or the rating's
    /// signals; the HUD shows the flow "(proposed)". Absent once the user picked the flow (Add
    /// work, Describe, the start card's chip, Change flow), and before any proposal. A new
    /// rating proposes again only a proposed flow, and never once the Item started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub flow_proposed: Option<String>,
    /// Engine-only: the flow as it was resolved at the Item's first start (D3), so a change of
    /// the flow does not change a run in flight; the user's RETRY reads it again. Shared, not
    /// copied, by each clone of the state (P6 Task 2, finding P10): it holds the flow's prompt
    /// texts, and every snapshot clones the state only to drop it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub flow_run: Option<std::sync::Arc<super::flow::ResolvedFlow>>,
    /// Engine-only (issue #89, `branch_name`): the name of the Item's own branch, which the
    /// Setup's branch name pattern gave it at its first start; none without a pattern (its own
    /// branch is then `worktree-<Worker name>`, `publish::own_branch`). Kept by the carry with
    /// the step. Not written while absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub branch: Option<String>,
    /// Engine-only (P4 Task 4, D10): the step whose Ask me card holds its work, with the work it
    /// holds and the work its Run it let through; none while no card asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub step_ask: Option<StepAsk>,
    /// Engine-only (P4 Task 4, D10): the steps the user said Run it to (or RETRY), which the Ask
    /// me card lets through until the Item moves to a later step or skips it; step 12's grant
    /// covers one round.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub granted_steps: Vec<super::flow_step::BuiltInStep>,
    /// Engine-only (P4 Task 4, D11): the steps whose If it fails Retry ran once by itself, so
    /// their next fail stops; the step's pass and the user's RETRY clear it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub retried_steps: Vec<super::flow_step::BuiltInStep>,
    /// Engine-only: the own steps this Item passed, by their stable ids (D14), each with the
    /// commit it passed at (P4 Task 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub own_done: Vec<OwnDone>,
    /// Engine-only (P4 Task 5): the own steps in flight, one per point at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub own_runs: Vec<OwnRun>,
    /// Engine-only (P4 Task 7, `domain::research`): a Research Item's report, the issues made
    /// from its next steps, whether it is posted, and the write in flight (Ruling R23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub research: Option<super::research::Research>,
    /// Engine-only (P4 Task 8, `domain::brainstorm`): a Brainstorm Item's design, the issues
    /// made from its parts, and the Make issues write in flight (Ruling R25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub brainstorm: Option<super::brainstorm::Brainstorm>,
    /// Engine-only (issue #90): the Worker's report of a result that is not code, kept when
    /// its branch had no commit and the Item ended done without a PR. Its batch's report lists
    /// its writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub no_code: Option<super::worker::NoCodeReport>,
    /// Engine-only (issue #96, `domain::token_use`): the tokens its agent sessions used, per
    /// step, read from their transcripts. Its batch's report shows them.
    #[serde(default, skip_serializing_if = "super::token_use::TokenUse::is_empty")]
    #[ts(skip)]
    pub tokens: super::token_use::TokenUse,
    /// When the rating was made; a later run reuses it while the issue is older.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rated_at: Option<Timestamp>,
    /// Engine-only: the hash of the issue's text when it was rated, so a later Run keeps the
    /// rating while the text is unchanged. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rated_hash: Option<TextHash>,
    /// Engine-only: the rater's whole object (`design`, `copilot`, `cherryPick`,
    /// `dependsOn`, `resumeBranch`, …), which the plan and the dispatch read. The HUD never
    /// reads it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "stored_rating"
    )]
    #[ts(optional)]
    pub rating: Option<Rating>,
    /// Engine-only: the HUD never reads it. The Class the
    /// Item had when its On Hold proposal was answered Yes (which blocks it,
    /// `hold::PUTTING_ON_HOLD`): a hold whose blockers all closed before its writes gives it
    /// back, so a `resume` Item goes on as `resume`. None for one that was `blocked` already,
    /// and once given back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub class_before_hold: Option<Class>,
    /// engine-only: the number of the PR whose merge started the Item's cherry-pick (3A-U1,
    /// Ruling 3A-P8): while set, the Item's Worker is `gh-<n>-cherry-pick` and the PR it
    /// follows is the cherry-pick PR. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub cherry_pick_of: Option<u32>,
    /// Engine-only (P1 Task 16): the last pushed head of the PR whose merge started the Item's
    /// cherry-pick (`cherryPickOf`), kept when the Item takes the cherry-pick PR: the clean up
    /// after the cherry-pick PR's merge judges the first Worker's and the Agents' worktrees
    /// against it (`clean_up::head_of`). None before a cherry-pick, or when that head was not
    /// read. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub merged_head: Option<String>,
    /// Engine-only (Ruling R46, review I2): the ignored files of the Worker's worktree as the
    /// engine's last checks run found them, the agent's and the engine's own, so the clean up
    /// after the merge counts only the agent's (`clean_up::judge`). Written by each checks run
    /// that read them, none when the last one did not read; none before any. The HUD never
    /// reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub checked_ignored: Option<IgnoredAtChecks>,
    /// Engine-only (user-flow P2 Task 7): the Review step's record of the Worker's newest
    /// reviewed commit (`review::ReviewRecord`: its findings, the reviewers that ran, where the
    /// step stands), so a card's answer after a restart still has the other reviewers'
    /// findings, an end at the same commit gets the same findings back, and the publish lists
    /// the notes. None before any review. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub review: Option<super::review::ReviewRecord>,
    /// Engine-only (issue #31): the Worker's review disputes (`dispute::Disputes`): the open
    /// end's disputes while their cards wait, the findings the user dropped (which do not block
    /// while the code at their place stays), and the user's own answers the next review run
    /// reads. The HUD reads the cards, never this.
    #[serde(default, skip_serializing_if = "super::dispute::Disputes::is_empty")]
    #[ts(skip)]
    pub disputes: super::dispute::Disputes,
    /// Engine-only (issue #88): the Item's one round on its review notes
    /// (`review::NotesRound`: the notes sent back before the PR, and the ones the Worker kept
    /// with its reason), which the PR body's notes read. The HUD never reads it.
    #[serde(default, skip_serializing_if = "super::review::NotesRound::is_empty")]
    #[ts(skip)]
    pub notes_round: super::review::NotesRound,
    /// Engine-only (issue #88): the outline of the repository's PR template
    /// (`pr_template::Outline`) as the Item's last publish read it from its pushed commit; none
    /// with no template or a file that did not read. The PR's open and a later edit of its
    /// text fit the body to it. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub pr_template: Option<super::pr_template::Outline>,
    /// Engine-only (Ruling I-8): when (epoch ms) a Stop took back the Item's start in flight
    /// (`rules::stopped`), whose `--bg` may have run. The Item's next start is an orphan's
    /// whose one rule sees the rows that started since then (less `agents::CLOCK_SKEW`), so
    /// the row that start made is adopted whatever its turn, never started twice. Cleared by
    /// a landed start (`Started`), a board step's adoption, a skip and an Item that ends.
    /// The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub start_taken_back_at: Option<u64>,
    /// Engine-only (D5, Rulings R12, R33): the loose Item waits for the user's Yes before it
    /// starts. Set by "Hold for my Yes" (an `addWork` or a `request` doc's `hold`) and by a
    /// close that leaves the Item loose before it was started; its loose start card
    /// (`<item>-start-<k>`, `start_card::loose_cards`) asks it. Cleared by that card's Start, by a
    /// batch that the Item joins, and when the Item ends. The HUD reads its `next` line
    /// ("waits for your Yes"), never this mark. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub held_for_yes: bool,
    /// Engine-only (Ruling R36): a close freed the Item (`rules::views::leave`), and it keeps
    /// the Class its batch read (`class`, `next`, `classBeforeHold`) over the loose group's reads
    /// (a list reads no board Status: an On Hold or In Review card would read `todo` and be
    /// rated and asked again). Kept by the carry; cleared when the Item ends, is skipped, joins
    /// a batch, or by its own `retry`. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub kept_from_batch: bool,
    /// Engine-only (user-flow P3 Task 8 fix round 1, I6): the rest of a request Item's text
    /// when it came from its issue draft's Continue, the draft's What and `## Done when` lines;
    /// its `title` is the draft's title. The rater, the planner and the Worker read the two
    /// together ([`Item::request_words`]), fenced as data. Not written while absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub request_text: Option<String>,
    /// Engine-only (user-flow P4 Task 3): the issue's labels as the newest read of it gave them,
    /// which a step's Run when "a label" reads (`flow::verdicts`). Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub labels: Vec<String>,
    /// Engine-only (issue #12): the issue's assignees as the newest read of it gave them, when
    /// the user is not among them (none when the user has it, or nobody does): other people's
    /// issue. The rate card counts these Items and the start card names them before any paid
    /// call (`start_card`). Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub assigned_to_others: Vec<String>,
    /// Engine-only (issue #42): what the issue's sub-issues and task list leave open, as the
    /// newest read of it gave them; none when nothing is (or the Item has no issue). Its PR
    /// says `Part of #<n>` and its card stays at the review's open while it is some, and an
    /// umbrella waits for its tasks before its close (`epic`). Not written while none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub unfinished: Option<Unfinished>,
    /// Engine-only (user-flow P4 Task 3): the paths the Worker's change touches against the
    /// default branch, as the newest run of the Checks read them, with the commit they were read
    /// at (a rule reads them for that commit only); none while not read (the Checks not run, or
    /// the diff did not read). A Run when "paths" or "a part" reads it
    /// (`flow::verdicts`); kept by the carry with the Worker.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "ChangedPaths::read"
    )]
    #[ts(skip)]
    pub changed_paths: Option<ChangedPaths>,
    /// Engine-only (issue #77, `domain::qa_need`): whether the change at a commit needs manual
    /// QA, why, its decision card and the user's answer to it; none while the rule left it to
    /// the QA author. Kept by the carry with the Worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub qa_decision: Option<super::qa_need::QaDecision>,
    /// Engine-only (user-flow P3 Task 6, spec §5.6 "A batch is done"): the user answered
    /// "Leave it blocked" on the Item's end card (`batch_report::end_card`), so its batch
    /// counts it as ended, left blocked. Read only while the Item is `blocked` or `chained`
    /// with no live Worker; the end pass clears it at any other time, and its `retry` clears
    /// it. Kept by the carry. Not written while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub left_blocked: bool,
    /// Engine-only (spec §8.6): the Item's route, written when its Worker's first start
    /// commits from the rated cell ([`Route::new`]), or a cherry-pick's own
    /// ([`Route::cherry_pick`]); a new rating drops it, and a new Run keeps only what
    /// [`Route::new_run`] keeps. None before a start, and for an adopted Worker with no
    /// rating. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub route: Option<Route>,
    /// Engine-only (spec §4, Task 7): the Item's work plan, written by its planner Agent's
    /// `PLAN: done`, checked by the plan reviewer (Task 8); kept by the carry with the rating
    /// and with a live Worker. None for an Item not planned first. The HUD never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub plan: Option<WorkPlan>,
    /// The step of the flow the Item's work is on (user-flow spec §9.1; published since
    /// protocol 7). Set only by `step_strip::enter_step` (each rule enters the step its work
    /// begins), kept by the carry with the rating and with a live Worker. None before the flow
    /// starts the Item and once its clean up ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub step: Option<FlowStep>,
    /// When the Item entered `step` (user-flow P2, the step strip's time on the step); set
    /// with the step by `step_strip::enter_step` (entering the same step again keeps it), kept
    /// by the carry with it. None while `step` is, and on an Item stored before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub step_at: Option<Timestamp>,
    /// The issue's URL, for a tracker other than GitHub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    /// What the issue asks, in a few sentences: the rating's, or before it the brief of the
    /// issue body; none when the body says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tldr: Option<String>,
    /// Links beyond the Item's own issue and PR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub links: Option<Vec<Link>>,
    /// Its issue's parent issue, as the newest read of the issue gave it (issue #45): the HUD
    /// draws an umbrella's children on the umbrella's ground. None for an issue with no parent,
    /// a draft and a request-born Item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent: Option<ItemId>,
    /// Its Worker, when one is on it.
    pub worker: Option<Worker>,
    /// Its pull request, once it has one.
    pub pr: Option<Pr>,
    /// A review item's review (the Review desk): its `n` is then the PR's number, never an
    /// issue's (`review_items::is_review_item`). None for every other Item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub requested_review: Option<super::review_items::RequestedReview>,
    /// What the HUD shows as next, written only when it says more than the HUD's default
    /// for the Item's state; `""` clears an override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next: Option<String>,
    /// Event time in milliseconds to its line.
    #[ts(type = "Record<string, string>")]
    pub history: History,
}

/// An Item's history: event time in milliseconds to its line, as a map, and how many keys
/// that are not milliseconds its read skipped (Ruling 48): one bad line must not make the
/// whole store unreadable. The count is the store's to log (Ruling B-T11a), as the domain
/// does not log; it is not written, and no part of the history's equality.
#[derive(Debug, Clone, Default)]
pub struct History {
    lines: BTreeMap<u64, String>,
    skipped: usize,
}

/// How many lines an ended Item's history keeps ([`History::trim_ended`]).
pub(crate) const ENDED_HISTORY_LINES: usize = 500;

impl History {
    /// How many keys that are not milliseconds the read of this history skipped.
    #[must_use]
    pub(crate) fn skipped(&self) -> usize {
        self.skipped
    }

    /// Drops the oldest lines of an ended Item's history, keeping the newest
    /// [`ENDED_HISTORY_LINES`] and each older line `keep` names (bounded resources, Task 4). The
    /// caller decides that the Item ended
    /// ([`clean_up::trim_ended_histories`](crate::domain::clean_up::trim_ended_histories)): a
    /// live Item still reads its old lines.
    pub(crate) fn trim_ended(&mut self, keep: impl Fn(&str) -> bool) {
        let Some(&oldest_kept) = self.lines.keys().rev().nth(ENDED_HISTORY_LINES - 1) else {
            return;
        };
        let newest = self.lines.split_off(&oldest_kept);
        self.lines.retain(|_, line| keep(line));
        self.lines.extend(newest);
    }
}

impl PartialEq for History {
    fn eq(&self, other: &Self) -> bool {
        self.lines == other.lines
    }
}

impl Eq for History {}

impl std::ops::Deref for History {
    type Target = BTreeMap<u64, String>;

    fn deref(&self) -> &Self::Target {
        &self.lines
    }
}

impl std::ops::DerefMut for History {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.lines
    }
}

impl From<BTreeMap<u64, String>> for History {
    fn from(lines: BTreeMap<u64, String>) -> Self {
        Self { lines, skipped: 0 }
    }
}

impl IntoIterator for History {
    type Item = (u64, String);
    type IntoIter = std::collections::btree_map::IntoIter<u64, String>;

    fn into_iter(self) -> Self::IntoIter {
        self.lines.into_iter()
    }
}

impl Serialize for History {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.lines.serialize(serializer)
    }
}

/// Reads the keys as milliseconds from text. A buffered doc (one inside an internally
/// tagged frame) hands every key over as text, which `BTreeMap<u64, _>` refuses. A key that
/// is not milliseconds is skipped and counted.
impl<'de> Deserialize<'de> for History {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut history = Self::default();
        for (key, line) in BTreeMap::<String, String>::deserialize(deserializer)? {
            match history_millis(&key) {
                Some(millis) => {
                    history.lines.insert(millis, line);
                }
                None => history.skipped += 1,
            }
        }
        Ok(history)
    }
}

/// A stored Tier ([`Item::tier`]): a cell, or one of the three words stored before the routing,
/// read as its cell. Any other word reads as none, so the Item is rated again: one Item's word
/// never makes the store unreadable (Task 4a). The store counts and logs them, as the domain
/// does not log.
fn stored_tier<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Tier>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.and_then(|word| word.parse().ok()))
}

/// A stored rating ([`Item::rating`]): one whose Tier word [`stored_tier`] reads as none, or
/// whose signals hold a word no signal takes ([`unread_rating`]), reads as none too, so the
/// Item is rated again; any other refusal stays the read's.
fn stored_rating<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Rating>, D::Error> {
    let Some(value) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    if unread_rating(&value) {
        return Ok(None);
    }
    Rating::deserialize(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

/// Whether a stored rating `value` holds what this build no longer reads, so the Item is rated
/// again rather than the store refused: a Tier word that is neither a cell nor one of the words
/// stored before the routing, or `signals` (when present) with a word no signal takes. The
/// store asks it too, to drop the Item's own Tier with the rating.
#[must_use]
pub(crate) fn unread_rating(value: &Value) -> bool {
    let tier = value
        .get("tier")
        .and_then(Value::as_str)
        .is_some_and(|word| word.parse::<Tier>().is_err());
    let signals = value
        .get("signals")
        .filter(|signals| !signals.is_null())
        .is_some_and(|signals| Signals::deserialize(signals).is_err());
    tier || signals
}

impl Item {
    /// The machine the Item's work runs on (user-flow P3 Task 7): its Worker's host, which the
    /// start writes when it is sent, else the machine its start card's row chose. None before
    /// either: the dispatch picks one. Every later step of the Item (a resume, a relay, the
    /// checks, the review, the publish, the QA, the dev server, the clean up) runs there, never
    /// on "the first machine with the clone".
    #[must_use]
    pub(crate) fn machine(&self) -> Option<&HostName> {
        self.worker
            .as_ref()
            .and_then(|worker| worker.host.as_ref())
            .or_else(|| self.start_on.as_ref()?.host.as_ref())
    }

    /// The paths its change touches, as the Checks' diff read them at the commit `at` (none:
    /// the newest read, whatever its commit); none when no diff of that commit was read, as
    /// another commit's paths are not this one's (P4 Task 3, fix round 1 I2).
    #[must_use]
    pub(crate) fn changed_paths_at(&self, at: Option<&str>) -> Option<&[String]> {
        self.changed_paths
            .as_ref()
            .filter(|changed| at.is_none_or(|sha| changed.at(sha)))
            .map(|changed| changed.paths.as_slice())
    }

    /// Drops the Item's Tier and its rating together, so the Item is rated again: the store's
    /// read when one of its stored Tier words is no Tier (Task 4a). A Tier never stays without
    /// its rating, as a start needs the rating.
    pub(crate) fn forget_rating(&mut self) {
        self.tier = None;
        self.rating = None;
        self.route = None;
        self.plan = None;
    }

    /// A request Item's words (its `n` a `req-<k>`): its title, then its `request_text` after a
    /// blank line; none for an issue's Item.
    #[must_use]
    pub(crate) fn request_words(&self) -> Option<String> {
        let ItemNumber::Text(_) = self.n else {
            return None;
        };
        Some(match self.request_text.as_deref().map(str::trim) {
            Some(rest) if !rest.is_empty() => format!("{}\n\n{rest}", self.title),
            _ => self.title.clone(),
        })
    }

    /// The Item's repository, typed; none when `repo` is no `owner/name`.
    #[must_use]
    pub(crate) fn repo_name(&self) -> Option<RepoName> {
        RepoName::new(self.repo.as_str()).ok()
    }

    /// The Item's issue; none for a request-born Item, a review item (its `n` is a PR's, and
    /// an issue read of it answers `NOT_FOUND`), or a `repo` that is no `owner/name`.
    #[must_use]
    pub(crate) fn issue_key(&self) -> Option<IssueKey> {
        if super::review_items::is_review_item(self) {
            return None;
        }
        Some(IssueKey {
            repo: self.repo_name()?,
            number: self.n.int()?,
        })
    }

    /// The Item's PR, for an Item keyed `id`; none with no PR, or a `repo` that is no
    /// `owner/name`.
    #[must_use]
    pub(crate) fn pr_key(&self, id: &ItemId) -> Option<PrKey> {
        Some(PrKey {
            repo: self.repo_name()?,
            number: self.pr.as_ref()?.number,
            item: id.clone(),
        })
    }

    /// Adds `line` to the history at `now` in milliseconds, or at the next free millisecond
    /// after it, so it never overwrites a line (two events in one write take `<ms>` and
    /// `<ms>` + 1).
    pub(crate) fn add_line(&mut self, now: &Timestamp, line: String) {
        let mut key = u64::try_from(now.epoch_millis()).unwrap_or_default();
        while self.history.contains_key(&key) {
            key += 1;
        }
        self.history.insert(key, line);
    }

    /// The history lines written at or after `since` (the Run's `beganAt`; none reads every
    /// line), oldest first.
    pub(crate) fn lines_since(&self, since: Option<u64>) -> impl DoubleEndedIterator<Item = &str> {
        self.history
            .range(since.unwrap_or_default()..)
            .map(|(_, line)| line.as_str())
    }

    /// Whether the history holds a line `line` written at or after `since` ([`Self::lines_since`]).
    #[must_use]
    pub(crate) fn has_line_since(&self, line: &str, since: Option<u64>) -> bool {
        self.lines_since(since).any(|written| written == line)
    }

    /// Adds `line` unless [`Self::has_line_since`] holds it.
    pub(crate) fn add_once(&mut self, now: &Timestamp, line: String, since: Option<u64>) {
        if !self.has_line_since(&line, since) {
            self.add_line(now, line);
        }
    }

    /// Whether the newest history line is `line`.
    #[must_use]
    pub(crate) fn newest_line_is(&self, line: &str) -> bool {
        self.lines_since(None).next_back() == Some(line)
    }
}

/// A `history` key as milliseconds; `None` when it is not one.
#[must_use]
pub(crate) fn history_millis(key: &str) -> Option<u64> {
    key.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        ENDED_HISTORY_LINES, GateWord, Gates, History, Item, ItemNumber, Role, Worker,
        has_live_worker,
    };
    use crate::domain::examples::cell;
    use serde_json::json;

    /// P4 Task 3, fix round 2: a store saved at 87e1a067 kept the changed paths as a bare
    /// list; it still loads, with no commit, so no commit's rule reads it.
    #[test]
    fn changed_paths_of_the_old_list_shape_still_load() {
        let mut wire: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        wire["changedPaths"] = json!(["src/a.rs"]);
        let old: Item = serde_json::from_value(wire.clone()).unwrap();
        wire["changedPaths"] = json!({"sha": "3f9a2c1d0e5f", "paths": ["src/a.rs"]});
        let now: Item = serde_json::from_value(wire).unwrap();

        let old = old.changed_paths.unwrap();
        assert_eq!(old.paths, ["src/a.rs"]);
        assert!(!old.at("3f9a2c1d0e5f"));
        assert!(now.changed_paths.unwrap().at("3f9a2c1"));
    }

    /// An Item of the sample with `worker`.
    fn with_worker(worker: &serde_json::Value) -> Item {
        let mut wire: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        wire["worker"] = worker.clone();
        serde_json::from_value(wire).unwrap()
    }

    /// The sample Item with `tier` and, when given, the rater's object holding `rating_tier`.
    fn with_tier(tier: &str, rating_tier: Option<&str>) -> Item {
        let mut wire: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        wire["tier"] = json!(tier);
        if let Some(word) = rating_tier {
            wire["rating"] = json!({
                "n": 101, "issueType": "Feature", "tier": word, "tierReason": "two files",
                "track": "standard", "trackReason": "the usual way", "copilot": false,
                "design": "none", "designRef": "", "tldr": "Done when it ships.",
                "links": [], "questions": [], "cherryPick": "", "dependsOn": [],
                "resumeBranch": ""
            });
        }
        serde_json::from_value(wire).unwrap()
    }

    /// Task 4b: the HUD tells an Agent from the Item's own Worker by `worker.role` ("Plan
    /// first" is off once the Item's own Worker, no role, is live): the wire and the binding
    /// carry it for an Agent, the planner's word `plan` too, and none for a plain Worker.
    #[test]
    fn the_wire_holds_role_for_an_agent_and_none_for_a_plain_worker() {
        use ts_rs::TS as _;
        for (role, word) in [
            (Role::Cause, "cause"),
            (Role::Design, "design"),
            (Role::Plan, "plan"),
        ] {
            let agent = with_worker(&serde_json::to_value(Worker::agent(role)).unwrap());
            let wire = serde_json::to_value(&agent).unwrap();
            assert_eq!(wire["worker"]["role"], json!(word));
        }
        let plain = with_worker(&json!({"state": "working", "port": 5173}));
        let wire = serde_json::to_value(&plain).unwrap();
        assert!(wire["worker"].get("role").is_none(), "{wire}");
        let binding = Worker::decl(&ts_rs::Config::default());
        assert!(binding.contains("role?: Role"), "{binding}");
    }

    /// The flow step is published since protocol 7: the TS binding names it, optional; a
    /// stored Item without the key reads as none and writes none, and a step the store keeps
    /// reads back as it was.
    #[test]
    fn a_step_is_published() {
        use crate::domain::flow_step::FlowStep;
        use ts_rs::TS as _;
        let binding = Item::decl(&ts_rs::Config::default());
        assert!(binding.contains("step?: FlowStep"), "{binding}");

        let mut wire: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        assert!(wire.get("step").is_none(), "the sample has no step");
        let stored: Item = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(stored.step, None);
        assert!(serde_json::to_value(&stored).unwrap().get("step").is_none());

        wire["step"] = json!("fixRound");
        let kept: Item = serde_json::from_value(wire).unwrap();
        assert_eq!(kept.step, Some(FlowStep::FixRound));
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written["step"], json!("fixRound"));
        assert_eq!(serde_json::from_value::<Item>(written).unwrap(), kept);
    }

    /// A PR's fix rounds are published, and a PR with none leaves the key out (every stored
    /// PR before protocol 7 reads as one with none).
    #[test]
    fn a_prs_rounds_are_published_and_absent_while_empty() {
        use super::{FixRound, Pr, RoundCause};
        use crate::domain::Timestamp;
        let mut pr = Pr::opened(7);
        let wire = serde_json::to_value(&pr).unwrap();
        assert!(wire.get("rounds").is_none(), "{wire}");
        assert_eq!(serde_json::from_value::<Pr>(wire).unwrap(), pr);

        pr.rounds.push(FixRound {
            n: 1,
            cause: RoundCause::Review,
            by: Some("reviewer-a".to_owned()),
            head: None,
            at: Timestamp::new("2026-11-18T10:00:00.000Z").unwrap(),
        });
        let wire = serde_json::to_value(&pr).unwrap();
        assert_eq!(
            wire["rounds"],
            json!([{"n": 1, "cause": "review", "by": "reviewer-a", "head": null,
                "at": "2026-11-18T10:00:00.000Z"}])
        );
        assert_eq!(serde_json::from_value::<Pr>(wire).unwrap(), pr);
    }

    /// Task 4a: a Tier is one string on the wire, its cell, on the Item and on its rating.
    #[test]
    fn tier_is_one_string_on_the_wire() {
        let item = with_tier("c2/high", Some("c2/high"));
        let wire = serde_json::to_value(&item).unwrap();
        assert_eq!(wire["tier"], json!("c2/high"));
        assert_eq!(wire["rating"]["tier"], json!("c2/high"));
        assert_eq!(serde_json::from_value::<Item>(wire).unwrap(), item);
    }

    /// Task 4a: the three Tier words a store held before the routing read as their cells, and
    /// are written as the cells.
    #[test]
    fn an_old_item_tier_string_reads_as_its_cell() {
        for (word, cell_word) in [
            ("sonnet/medium", "c2/medium"),
            ("sonnet/high", "c2/high"),
            ("opus/medium", "c3/medium"),
        ] {
            let item = with_tier(word, None);
            assert_eq!(item.tier, Some(cell(cell_word)), "{word}");
            assert_eq!(
                serde_json::to_value(&item).unwrap()["tier"],
                json!(cell_word),
                "{word}"
            );
        }
    }

    /// Task 4a: a stored rating with an old Tier word keeps its Tier, as its cell.
    #[test]
    fn a_stored_rating_with_an_old_tier_word_keeps_its_tier() {
        let item = with_tier("opus/medium", Some("opus/medium"));
        let rating = item.rating.unwrap();
        assert_eq!(rating.tier, cell("c3/medium"));
    }

    /// Task 4a: a stored word that is neither a cell nor one of the three old words reads as
    /// none, on the Item and on its rating, so the Item is rated again; the read never fails.
    #[test]
    fn an_unknown_stored_tier_word_reads_as_none() {
        for word in ["fable/max", "opus/high", "Sonnet/High", "c5/high", ""] {
            let item = with_tier(word, Some(word));
            assert_eq!(item.tier, None, "{word}");
            assert_eq!(item.rating, None, "{word}");
        }
        let kept = with_tier("c2/high", Some("c2/high"));
        assert!(kept.rating.is_some());
    }

    /// A rating that fails to read for another reason than its Tier word is still refused.
    #[test]
    fn a_stored_rating_missing_a_field_is_still_refused() {
        let mut wire: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        wire["rating"] = json!({"n": 101, "tier": "c2/high"});
        assert!(serde_json::from_value::<Item>(wire).is_err());
    }

    /// An issue's number reads as a `u32`, a request's `req-<k>` as none.
    #[test]
    fn an_item_number_is_an_int_only_for_an_issue() {
        assert_eq!(ItemNumber::Int(8).int(), Some(8));
        assert_eq!(ItemNumber::Text("req-1".to_owned()).int(), None);
    }

    #[test]
    fn worker_fields_land_in_camel_case() {
        let worker = json!({
            "state": "working", "port": 5174, "id": "a1b2c3", "sessionId": "5f0e-41aa",
            "host": "local", "lastResult": "ab12"
        });
        let item = with_worker(&worker);
        let wire = serde_json::to_value(&item).unwrap();
        assert_eq!(wire["worker"], worker);
        let read = item.worker.unwrap();
        assert_eq!(read.session_id.as_deref(), Some("5f0e-41aa"));
        assert_eq!(
            read.last_result
                .map(|hash| hash.as_str().to_owned())
                .as_deref(),
            Some("ab12")
        );
    }

    #[test]
    fn a_worker_without_the_engine_fields_writes_only_state_and_port() {
        let worker = json!({"state": "blocked", "port": null});
        let wire = serde_json::to_value(with_worker(&worker)).unwrap();
        assert_eq!(wire["worker"], worker);
    }

    #[test]
    fn only_a_working_or_blocked_worker_is_live() {
        for (state, live) in [
            ("working", true),
            ("blocked", true),
            ("failed", false),
            ("done", false),
        ] {
            let item = with_worker(&json!({"state": state, "port": null}));
            assert_eq!(has_live_worker(&item), live, "{state}");
        }
        assert!(!has_live_worker(&with_worker(&json!(null))), "no Worker");
    }

    #[test]
    fn gates_accept_words_and_legacy_booleans() {
        let words: Gates = serde_json::from_value(json!(["ok", "run", "wait", "differs"])).unwrap();
        let legacy: Gates = serde_json::from_value(json!([true, false, null, true])).unwrap();
        assert_eq!(
            words,
            Gates::Words([
                GateWord::Ok,
                GateWord::Run,
                GateWord::Wait,
                GateWord::Differs
            ])
        );
        assert_eq!(
            legacy,
            Gates::Legacy([Some(true), Some(false), None, Some(true)])
        );
    }

    #[test]
    fn gates_refuse_a_word_the_glossary_does_not_know() {
        assert!(serde_json::from_value::<Gates>(json!(["ok", "ok", "ok", "maybe"])).is_err());
    }

    #[test]
    fn gates_refuse_a_wrong_count() {
        assert!(serde_json::from_value::<Gates>(json!(["ok", "ok"])).is_err());
    }

    #[test]
    fn rated_at_url_links_round_trip() {
        let mut wire: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        wire["ratedAt"] = json!("2026-10-28T09:30:00Z");
        wire["url"] = json!("https://tracker.example/T-101");
        wire["links"] = json!([{"label": "Design spec", "url": "https://figma.example/f/1"}]);
        let item: Item = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(item.links.as_ref().map(Vec::len), Some(1));
        assert_eq!(serde_json::to_value(&item).unwrap(), wire);
    }

    #[test]
    fn item_without_the_optional_fields_writes_none_of_them() {
        let mut sample: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        sample.as_object_mut().unwrap().remove("next");
        let item: Item = serde_json::from_value(sample).unwrap();
        let wire = serde_json::to_value(&item).unwrap();
        for key in ["ratedAt", "url", "links", "next"] {
            assert!(wire.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn a_line_added_at_a_taken_millisecond_goes_to_the_next_free_one() {
        let mut item: Item =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        let at = 1_793_175_120_000;
        let now = crate::domain::Timestamp::from_epoch_millis(i64::try_from(at).unwrap());
        item.add_line(&now, "second".to_owned());
        item.add_line(&now, "third".to_owned());
        assert_eq!(item.history[&at], "rated sonnet/high");
        assert_eq!(item.history[&(at + 1)], "second");
        assert_eq!(item.history[&(at + 2)], "third");
    }

    #[test]
    fn an_ended_items_history_keeps_its_newest_500_lines() {
        let mut history = History::from(
            (1..=620_u64)
                .map(|at| (at, format!("line {at}")))
                .collect::<BTreeMap<_, _>>(),
        );
        history.trim_ended(|_| false);
        assert_eq!(history.len(), ENDED_HISTORY_LINES);
        assert_eq!(history.keys().next(), Some(&121));
        assert_eq!(history.keys().next_back(), Some(&620));
        assert_eq!(history[&121], "line 121");

        // Exactly 500 lines, and fewer, stay whole.
        let before = history.clone();
        history.trim_ended(|_| false);
        assert_eq!(history, before);
        let mut short = History::from(BTreeMap::from([(7, "only".to_owned())]));
        short.trim_ended(|_| false);
        assert_eq!(short.len(), 1);
        History::default().trim_ended(|_| false);
    }

    /// An older line the caller names stays (a claim line, final review I1), beside the newest.
    #[test]
    fn a_trim_keeps_the_older_lines_it_is_told_to_keep() {
        let mut history = History::from(
            (1..=620_u64)
                .map(|at| (at, format!("line {at}")))
                .collect::<BTreeMap<_, _>>(),
        );
        history.trim_ended(|line| line == "line 3");
        assert_eq!(history.len(), ENDED_HISTORY_LINES + 1);
        assert_eq!(history.keys().take(2).collect::<Vec<_>>(), [&3, &121]);
    }

    /// A frame is internally tagged, so serde buffers the doc and every map key becomes text
    /// before the key type sees it.
    #[test]
    fn history_survives_an_internally_tagged_frame() {
        #[derive(Debug, serde::Deserialize)]
        #[serde(tag = "frame")]
        enum Frame {
            Item(Box<Item>),
        }
        let sample = include_str!("../../../fixtures/samples/item.json");
        let mut doc: serde_json::Value = serde_json::from_str(sample).unwrap();
        doc["frame"] = json!("Item");
        let Frame::Item(item) = serde_json::from_value(doc).unwrap();
        assert_eq!(item.history.keys().next(), Some(&1_793_175_120_000));
    }

    #[test]
    fn history_key_that_is_not_milliseconds_is_skipped_and_the_good_keys_kept() {
        let sample = include_str!("../../../fixtures/samples/item.json");
        let mut doc: serde_json::Value = serde_json::from_str(sample).unwrap();
        doc["history"] = json!({"yesterday": "x", "1793175120000": "started", "-5": "y"});
        let item: Item = serde_json::from_value(doc).unwrap();
        assert_eq!(
            item.history.into_iter().collect::<Vec<_>>(),
            vec![(1_793_175_120_000, "started".to_owned())]
        );
    }

    /// Ruling B-T11a: the one typed read counts the keys it skips, for the store to log; the
    /// count is no part of the Item, which equals one read without them.
    #[test]
    fn a_read_counts_the_history_keys_it_skips_and_the_count_is_no_part_of_the_item() {
        let sample = include_str!("../../../fixtures/samples/item.json");
        let mut doc: serde_json::Value = serde_json::from_str(sample).unwrap();
        doc["history"] = json!({"1793175120000": "started"});
        let clean: Item = serde_json::from_value(doc.clone()).unwrap();
        doc["history"] = json!({"yesterday": "x", "1793175120000": "started", "-5": "y"});
        let skipping: Item = serde_json::from_value(doc).unwrap();

        assert_eq!(skipping.history.skipped(), 2);
        assert_eq!(clean.history.skipped(), 0);
        assert_eq!(skipping, clean);
    }
}
