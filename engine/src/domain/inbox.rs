//! The inbox doc: what the user writes to Jarvis.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

use super::cli_agent::AgentHooks;
use super::flow::FlowLayer;
use super::gateway::{DeviceId, DeviceName};
use super::host::HostName;
use super::ids::BatchId;
use super::ids::{AssetId, FlowId, InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::plan_card::PlanVerdictOfUser;
use super::repo_settings::RepoOverrides;
use super::repo_setup::{AllowEntry, PermissionMode, RepoSetup, SetupRefusal};
use super::review_card::{ReviewAnswer, ReviewAnswerWord};
use super::review_write::ReviewThread;
use super::routing::{FloorRefusal, LadderStep, Tier};
use super::workspace::{NewItems, Source};

/// A doc's place in the engine's taking order ([`InboxDoc::taking_order`]); the greater is the
/// newer. The fields compare in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TakingOrder<'a> {
    untaken: bool,
    done_at: Option<&'a Timestamp>,
    at: &'a Timestamp,
    id: &'a InboxId,
}

/// The `doneAt` the engine stamps on `doc` when it takes it at `now`: `now`, unless a doc of
/// `inbox` that sets the same setting (the usage rules' `settings` docs, or the same
/// repository's layer) was taken at or after `now`, then 1 ms after the newest such
/// doc. The engine's clock can stand still within a millisecond or step back; the doc taken
/// last must still be the newest ([`InboxDoc::taking_order`]). So a doc's `doneAt` is no date
/// of a batch: `batch.beganAt` is, the clock's (`answers::asked_before_the_batch`).
#[must_use]
pub(crate) fn take_time(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc: &InboxDoc,
    now: &Timestamp,
) -> Timestamp {
    inbox
        .values()
        .filter(|other| other.sets_the_same_as(doc))
        .filter_map(InboxDoc::done_at)
        .max()
        .filter(|newest| *newest >= now)
        .map_or_else(
            || now.clone(),
            |newest| Timestamp::from_epoch_millis(newest.epoch_millis().saturating_add(1)),
        )
}

/// Why an inbox doc breaks a rule of its kind.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum InboxDocError {
    /// A usage rule's threshold is outside [`USAGE_PERCENT`] (Ruling R43: 0 would ask or hold
    /// every start forever).
    #[error("a usage rule's percent must be 1 to 100, not {0}")]
    UsagePercent(u8),
    /// A `settings` doc's `rateAskAbove` is outside [`RATE_ASK_RANGE`].
    #[error("rateAskAbove must be 1 to 999, not {0}")]
    RateAskAbove(u16),
    /// A `settings` doc's `questionsAtOnce` is outside [`QUESTIONS_AT_ONCE_RANGE`] (issue #13).
    #[error("questionsAtOnce must be 1 to 20, not {0}")]
    QuestionsAtOnce(u16),
    /// A command of a type that names an Item without one, or one with an Item that names none.
    #[error("{0}")]
    CommandItem(&'static str),
    /// A `repoSettings` or `repoSetup` doc's `repo` is no `owner/name`.
    #[error("not a repository: {0}")]
    Repo(String),
    /// A `repoSetup` doc clears a row it may not clear.
    #[error(transparent)]
    Setup(#[from] SetupRefusal),
    /// A `repoSettings` doc's `workerFloor` is `c4/high`.
    #[error(transparent)]
    Floor(#[from] FloorRefusal),
    /// A `plan` command without `on`.
    #[error("a plan command says on: true or false")]
    PlanWithoutOn,
    /// `on` on a command of another type.
    #[error("only a plan command says on")]
    OnWithoutPlan,
    /// A `planAnswer` doc's Change without a text for the planner.
    #[error("a change to a plan says what to change")]
    ChangeWithoutText,
    /// A `planAnswer` doc's Run after (issue #94) on a verdict other than Approve.
    #[error("only an approve runs after another Item")]
    RunAfterWithoutApprove,
    /// A `changeFlow` command without the flow, or another command with one.
    #[error("only a changeFlow command names a flow, and it names one")]
    FlowOfCommand,
}

/// A file the user attached; its bytes live in the asset store under `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Attachment {
    /// The asset's id.
    pub id: AssetId,
    /// The file name the user chose.
    pub name: String,
    /// The media type.
    pub content_type: String,
    /// The file's size in bytes (at most 20 MiB); a `u64` like the store's asset record.
    #[ts(type = "number")]
    pub size_bytes: u64,
}

/// What a `command` doc asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum CommandType {
    /// Pause the workspace: no new step starts until Resume (no Item; Task 5).
    Pause,
    /// Resume the workspace (no Item; Task 5).
    Resume,
    /// Stop an Item's running agent (Task 5).
    StopAgent,
    /// Retry a failed Item.
    Retry,
    /// Skip the Item.
    Skip,
    /// Turn "Plan first" on or off for the Item (spec §2); its `on` says which.
    Plan,
    /// Change the Item's flow before its first start (user-flow P4); its `flow` names it.
    ChangeFlow,
    /// End the first launch (user-flow P5, D1): the Repositories screen's Continue or Skip
    /// (no Item; desktop only).
    SetupPassed,
    /// Run the Item's open QA card's tests in a browser (issue #67, `automated_qa`): its results
    /// come back pre-filled on the card, which still waits for the user's answer.
    RunAutomatedQa,
    /// Check that the QA server of the Item's open QA card is ready (issue #84, `qa_ready`): the
    /// HUD sends it each time the user opens the card.
    CheckQaServer,
    /// Ask the Item's Worker, which waits at its open QA card, to restart its QA server (or
    /// make a new saved session) (issue #84, `qa_ready::take_restart`).
    RestartQaServer,
    /// Read the Item's PR again now (issue #128, `pr_actions::take_read`).
    ReadPr,
    /// Merge the Item's approved PR with its checks passed, at the head Jarvis last read (issue
    /// #128, `pr_actions::take_merge`): the merge rule of the MERGE? card's "Merge now".
    MergePr,
    /// Take a review item out of the fast lane (the Review desk, Task 13,
    /// `fast_lane::take_out`): "Not in the lane", from any device. No undo in version 1.
    OutOfLane,
    /// Run a deep review of a review item (the Review desk, Task 17a, `deep_review::take`):
    /// the Review card's Deep review, from any device. Its draft waits on the card.
    DeepReview,
    /// Run QA on a deep review's worktree (the Review desk, Task 17d, `deep_review::qa::take`):
    /// the QA server, the QA author and the automated QA run at the draft's head, from any
    /// device. The verdicts land in the draft's QA; no QA card is asked.
    DeepReviewQa,
}

/// What a `request` doc carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RequestType {
    /// An issue reference.
    Issue,
    /// Free text.
    Text,
}

/// The user's verdict on a `permission` question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Decision {
    /// Run the call.
    Allow,
    /// Do not.
    Deny,
}

/// A start card row whose chips the user changed (D14): the Item, and the Tier and machine it
/// starts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RowChoice {
    /// The Item of the row.
    pub item: ItemId,
    /// The Tier the user picked; `null` keeps the row's.
    pub tier: Option<Tier>,
    /// The machine the user picked; `null` keeps the row's.
    pub host: Option<HostName>,
    /// The flow the user picked (user-flow P4); absent keeps the row's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub flow: Option<FlowId>,
}

/// The usage rules (D16): from which percent of the usage windows a start asks first, or waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct UsageRules {
    /// Above this percent of the week (1 to 100), every start asks the Usage card; `null`: off.
    pub ask_above: Option<u8>,
    /// Above this percent of either window (1 to 100), starts wait with no card; `null`: off.
    pub hold_above: Option<u8>,
    /// Above this percent of the five hours (1 to 100), an Item that never started waits with no
    /// card, and the work already started goes on (issue #96, `routing::holds_new_work`);
    /// `null`: off. A doc stored before the field reads its default, 80.
    #[serde(default = "default_hold_new_above")]
    pub hold_new_above: Option<u8>,
}

/// [`UsageRules::hold_new_above`]'s default (issue #96): 80 % of the five hours.
#[expect(
    clippy::unnecessary_wraps,
    reason = "serde's default for an Option field whose null means off"
)]
fn default_hold_new_above() -> Option<u8> {
    Some(80)
}

impl Default for UsageRules {
    /// Ask above 80 % of the week, hold above 95 % of either window, hold new Items above 80 %
    /// of the five hours.
    fn default() -> Self {
        Self {
            ask_above: Some(80),
            hold_above: Some(95),
            hold_new_above: default_hold_new_above(),
        }
    }
}

/// A usage rule's threshold, in percent (Ruling R43): the HUD's range too.
pub(crate) const USAGE_PERCENT: RangeInclusive<u8> = 1..=100;

/// Above this many Items to rate, a batch asks "Rate these <n> Items?" first, when no taken
/// `settings` doc names its own (spec §5.4).
pub(crate) const RATE_ASK_ABOVE: u16 = 10;

/// The rate card's threshold a `settings` doc may name (`rateAskAbove`): at least one Item (0
/// would ask before every rating), at most 999 (a source that large is a mistake to rate whole
/// without a question); the HUD's range too.
pub(crate) const RATE_ASK_RANGE: RangeInclusive<u16> = 1..=999;

/// Why a `settings` doc's values are refused: a usage rule's percent outside
/// [`USAGE_PERCENT`], a `rateAskAbove` outside [`RATE_ASK_RANGE`], a `questionsAtOnce`
/// outside [`QUESTIONS_AT_ONCE_RANGE`], in that order.
fn settings_refusal(
    usage_rules: Option<UsageRules>,
    rate_ask_above: Option<u16>,
    questions_at_once: Option<u16>,
) -> Result<(), InboxDocError> {
    if let Some(percent) = usage_rules.and_then(UsageRules::percent_out_of_range) {
        return Err(InboxDocError::UsagePercent(percent));
    }
    if let Some(above) = rate_ask_above.filter(|above| !RATE_ASK_RANGE.contains(above)) {
        return Err(InboxDocError::RateAskAbove(above));
    }
    match questions_at_once.filter(|limit| !QUESTIONS_AT_ONCE_RANGE.contains(limit)) {
        Some(limit) => Err(InboxDocError::QuestionsAtOnce(limit)),
        None => Ok(()),
    }
}

/// The rate card's threshold the user set: the newest taken `settings` doc's `rateAskAbove`
/// ([`InboxDoc::taking_order`], the doc a whole layer as for [`UsageRules::of_inbox`]), else
/// [`RATE_ASK_ABOVE`].
#[must_use]
pub(crate) fn rate_ask_above(inbox: &BTreeMap<InboxId, InboxDoc>) -> u16 {
    inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| match doc {
            InboxDoc::Settings { rate_ask_above, .. } => {
                Some((doc.taking_order(id), *rate_ask_above))
            }
            _ => None,
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .and_then(|(_, above)| above)
        .unwrap_or(RATE_ASK_ABOVE)
}

/// How many open rating Questions a batch holds, its ratings in flight counted with them, before
/// it rates more, when no taken `settings` doc names its own (issue #13, `rating_pace`).
pub(crate) const QUESTIONS_AT_ONCE: u16 = 4;

/// The limit a `settings` doc may name (`questionsAtOnce`): at least one (0 would never rate),
/// at most 20; the HUD's range too.
pub(crate) const QUESTIONS_AT_ONCE_RANGE: RangeInclusive<u16> = 1..=20;

/// The open rating Questions a batch holds before it rates more (issue #13): the newest taken
/// `settings` doc's `questionsAtOnce` (the doc a whole layer, as for [`rate_ask_above`]), else
/// [`QUESTIONS_AT_ONCE`].
#[must_use]
pub(crate) fn questions_at_once(inbox: &BTreeMap<InboxId, InboxDoc>) -> u16 {
    inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| match doc {
            InboxDoc::Settings {
                questions_at_once, ..
            } => Some((doc.taking_order(id), *questions_at_once)),
            _ => None,
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .and_then(|(_, limit)| limit)
        .unwrap_or(QUESTIONS_AT_ONCE)
}

/// Whether a merge keeps the Item's worktrees (issue #114, "Keep worktrees after merge"): the
/// newest taken `settings` doc's `keepWorktrees` (the doc a whole layer, as for
/// [`rate_ask_above`]), else off.
#[must_use]
pub(crate) fn keeps_worktrees(inbox: &BTreeMap<InboxId, InboxDoc>) -> bool {
    inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| match doc {
            InboxDoc::Settings { keep_worktrees, .. } => {
                Some((doc.taking_order(id), *keep_worktrees))
            }
            _ => None,
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .and_then(|(_, keep)| keep)
        .unwrap_or(false)
}

/// Whether the agent tool's own hooks run in the sessions Jarvis starts (issue #107, "Agent
/// tool hooks in Jarvis sessions"): the newest taken `settings` doc's `agentHooks` (the doc a
/// whole layer, as for [`keeps_worktrees`]), else off, so no hook makes a model call Jarvis
/// cannot see or limit unless the user turned them on.
#[must_use]
pub(crate) fn agent_hooks(inbox: &BTreeMap<InboxId, InboxDoc>) -> AgentHooks {
    let on = inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| match doc {
            InboxDoc::Settings { agent_hooks, .. } => Some((doc.taking_order(id), *agent_hooks)),
            _ => None,
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .and_then(|(_, on)| on)
        .unwrap_or(false);
    if on { AgentHooks::On } else { AgentHooks::Off }
}

impl UsageRules {
    /// A threshold outside [`USAGE_PERCENT`], if one is.
    fn percent_out_of_range(self) -> Option<u8> {
        [self.ask_above, self.hold_above, self.hold_new_above]
            .into_iter()
            .flatten()
            .find(|percent| !USAGE_PERCENT.contains(percent))
    }

    /// Whether every rule is off: the usage holds no start, so no probe reads it.
    #[must_use]
    pub fn off(self) -> bool {
        self.ask_above.is_none() && self.hold_above.is_none() && self.hold_new_above.is_none()
    }

    /// The usage rules the user set: the newest taken `settings` doc's
    /// ([`InboxDoc::taking_order`]), else the defaults (D16).
    #[must_use]
    pub(crate) fn of_inbox(inbox: &BTreeMap<InboxId, InboxDoc>) -> Self {
        inbox
            .iter()
            .filter(|(_, doc)| doc.done_at().is_some())
            .filter_map(|(id, doc)| match doc {
                InboxDoc::Settings { usage_rules, .. } => {
                    Some((doc.taking_order(id), *usage_rules))
                }
                _ => None,
            })
            .max_by(|(left, _), (right, _)| left.cmp(right))
            .and_then(|(_, rules)| rules)
            .unwrap_or_default()
    }
}

/// What the user writes to Jarvis. Every kind carries `at`, `doneAt` and `note`;
/// the HUD writes `at`, the engine sets the other two. The doc's id is its key in the inbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum InboxDoc {
    /// The user's answer to a question.
    Answer {
        /// The question answered.
        question: QuestionId,
        /// The question's `askedAt`, so a reused id never inherits an old answer.
        question_asked_at: Timestamp,
        /// The answer text; may be `""` with `clarify`.
        answer: String,
        /// The user needs to clarify
        /// first and picked no option. It parks the Question's Item (issue #14,
        /// `domain::park`) until a later answer or message for it; absent: `false`.
        // Optional in TS from serde's `default` with `skip_serializing_if`: ts-rs's
        // `#[ts(optional)]` takes an `Option` only.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        clarify: bool,
        /// The app's HUD only (Plan 3B, Ruling 3B-P4): on a gate's Yes, the Items of the
        /// gate's `items` the user leaves out, which the Run keeps out; an id the gate does
        /// not list is ignored. Absent: none (`fixtures/samples/inbox-answer-left-out.json`).
        // Optional in TS as `clarify` is: serde's `default` with `skip_serializing_if`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left_out: Vec<ItemId>,
        /// On a start card's Start: the rows whose model or machine chip the user changed
        /// (D14). Absent: none changed.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<RowChoice>,
        /// On a REPORT card's `Make issues` (Ruling R16 of P4): the next steps to make issues
        /// of, indices into the card's `next` from 0. Absent: none (every other answer).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ticked: Vec<usize>,
        /// Attached files.
        attachments: Vec<Attachment>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// The user handled a `permission` question in a terminal.
    Dismiss {
        /// The question dismissed.
        question: QuestionId,
        /// The question's `askedAt`.
        question_asked_at: Timestamp,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// The user's Allow or Deny of a `permission` question.
    Approval {
        /// The question decided.
        question: QuestionId,
        /// The question's `askedAt`.
        question_asked_at: Timestamp,
        /// The verdict.
        decision: Decision,
        /// The paired device that sent it, which the gateway stamps on a remote client's
        /// approval (Remote Part B, Ruling RB-1): the history line and the card name it.
        /// Absent: the desktop's (`fixtures/samples/inbox-approval-remote.json`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        via: Option<DeviceName>,
        /// The allow list entry the user approved with "Always allow in this repository": the
        /// Question's `always` text, or a prefix of it the user cut. Absent: Allow or Deny once.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        always: Option<String>,
        /// Engine-only: the paired device whose `always` the desktop's switch "Paired devices
        /// can change commands and instructions" let through when the doc came (issue #10: the
        /// actor's `remote_edit::judge`, read at that moment). Absent: a remote `always` is
        /// refused when it is taken (`held_call::ALWAYS_AT_THE_DESKTOP`). No source sends it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(skip)]
        always_by: Option<DeviceId>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// The user's answer to a `plan` Question (user-flow spec §5.5): Approve, Change or Stop.
    #[serde(rename = "planAnswer")]
    #[ts(rename = "planAnswer")]
    PlanAnswer {
        /// The question answered.
        question: QuestionId,
        /// The question's `askedAt`, so a reused id never inherits an old answer.
        question_asked_at: Timestamp,
        /// Approve, Change or Stop.
        verdict: PlanVerdictOfUser,
        /// A Change's: what to change, to the planner; a Change needs it. An Approve's: the
        /// user's note (issue #87, at most 4 KiB), kept with the plan for the Worker, the
        /// reviewer and the QA author; it starts no new plan round.
        text: Option<String>,
        /// One pick per "You decide" point of the card, in its order: the index of the answer
        /// picked. Approve applies them.
        picks: Vec<usize>,
        /// Run after (issue #94): an Approve whose Worker waits for the PRs of the Items the
        /// card names as changing the same files (`card.overlaps`). Absent: false, the Worker
        /// starts at once (Run at the same time).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        run_after: bool,
        /// The paired device that sent it, which the gateway stamps on a remote client's
        /// answer. Absent: the desktop's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        via: Option<DeviceName>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// The user's answer to a Review card (the Review desk, Task 11; `domain::review_card`):
    /// approve, request changes or comment with its text and line comments, or take over.
    #[serde(rename = "reviewAnswer")]
    #[ts(rename = "reviewAnswer")]
    ReviewAnswer {
        /// The card answered.
        question: QuestionId,
        /// The card's `askedAt`, so a card asked again never inherits an old answer.
        question_asked_at: Timestamp,
        /// What the user answered.
        #[ts(as = "ReviewAnswerWord")]
        answer: ReviewAnswer,
        /// The review's text: a change request and a comment need one, an approval may have
        /// one.
        body: Option<String>,
        /// The review's line comments.
        threads: Vec<ReviewThread>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// An order for an Item, or to pause or resume the workspace.
    Command {
        /// What to do.
        #[serde(rename = "type")]
        command: CommandType,
        /// The Item; `null` for `pause` and `resume`.
        item: Option<ItemId>,
        /// A `plan` command's: whether the Item is planned first. Absent on every other type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        on: Option<bool>,
        /// A `changeFlow` command's: the Item's new flow. Absent on every other type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        flow: Option<FlowId>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// A piece of work the user adds in words, with attachments: loose work.
    Request {
        /// An issue reference or free text.
        #[serde(rename = "type")]
        request: RequestType,
        /// The repository, only when the text names one.
        repo: Option<String>,
        /// The request text.
        text: String,
        /// Attached files.
        attachments: Vec<Attachment>,
        /// "Hold for my Yes": its Item asks a start card before it starts (D5). Absent: false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hold: bool,
        /// The flow the user picked for it (user-flow P4); absent: the proposal's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        flow: Option<FlowId>,
        /// The Item Jarvis made of it (accepted).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        item: Option<ItemId>,
        /// The question Jarvis asked about it ("which repository?").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        question: Option<QuestionId>,
        /// Engine-only: the repository Jarvis drafts the issue for (user-flow P4 Task 6), set
        /// when the words go to the draft, so a restart drafts them again though the doc names
        /// no repository (Jarvis matched it, or the user answered "Which repository?").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(skip)]
        drafts_for: Option<RepoName>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note; with neither `item` nor `question`, the reason for rejecting.
        note: Option<String>,
    },
    /// The workspace's settings: the usage rules (Task 7 applies them). The newest taken doc
    /// wins.
    Settings {
        /// The usage rules; absent: the defaults (a whole-layer doc with `rateAskAbove`: see
        /// `protocol::gate`'s `sets_usage_rules`, Ruling R30).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        usage_rules: Option<UsageRules>,
        /// Above this many Items to rate, a batch asks its rate card first (spec §5.4: "the
        /// number is a setting"), 1 to 999 ([`RATE_ASK_RANGE`]); absent: [`RATE_ASK_ABOVE`].
        /// Part of the same whole layer as `usageRules`: the HUD sends the value that holds in
        /// every doc, left out at its default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        rate_ask_above: Option<u16>,
        /// How many open rating Questions a batch holds, its ratings in flight counted with
        /// them, before it rates more (issue #13, `rating_pace`), 1 to 20
        /// ([`QUESTIONS_AT_ONCE_RANGE`]); absent: [`QUESTIONS_AT_ONCE`]. Part of the same whole
        /// layer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        questions_at_once: Option<u16>,
        /// Keep worktrees after merge (issue #114): on, a merge stops the Item's Worker and
        /// keeps each of its worktrees (the line `kept the worktree of <name>`), asking no
        /// clean-up card; absent or false: the merge cleans up ([`keeps_worktrees`]). Part of the
        /// same whole layer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        keep_worktrees: Option<bool>,
        /// Agent tool hooks in Jarvis sessions (issue #107): on, the agent tool's hooks (a
        /// plugin's commit review among them) run in every session Jarvis starts or resumes;
        /// absent or false: each session turns them off ([`agent_hooks`]). Part of the same
        /// whole layer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        agent_hooks: Option<bool>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// One repository's settings as the HUD sets them (U14, Ruling 3B-P1): the whole HUD
    /// layer of `repo`, a value left out being the layer below. The newest taken doc of a
    /// repository wins (`repo_settings::settings_of`). Since user-flow P4 it holds the
    /// Workers' floor and ceiling only; its other values moved into the flows' steps.
    #[serde(rename = "repoSettings")]
    #[ts(rename = "repoSettings")]
    RepoSettings {
        /// The repository, `owner/name`.
        repo: String,
        /// The lowest ladder step a Worker starts on, at most `c3/high`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        worker_floor: Option<LadderStep>,
        /// The highest ladder step a Worker or an Agent runs on without the user's word.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        worker_ceiling: Option<LadderStep>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// One repository's Setup as the user sets it (`repo_setup`): the whole layer over the
    /// confirmed proposal, a `null` row being the layer below (Reset). The newest taken doc of
    /// a repository wins (`repo_setup::setup_of`).
    #[serde(rename = "repoSetup")]
    #[ts(rename = "repoSetup")]
    RepoSetup {
        /// The repository, `owner/name`.
        repo: String,
        /// The rows it sets (boxed: the largest kind by far).
        rows: Box<RepoSetup>,
        /// The paired device that sent it, which the gateway stamps on a remote client's doc
        /// (user-flow P5, P5-C13: a remote connect is no trust consent). Absent: the desktop's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        via: Option<DeviceName>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// One repository's flows as the user sets them (user-flow P4, D1): the whole layer of
    /// `repo` over My defaults and the flow file. The newest taken doc of a repository wins
    /// (`flow::flow_of`); each taken doc is a saved version (History).
    Flows {
        /// The repository, `owner/name`.
        repo: String,
        /// The layer (boxed: a large kind).
        layer: Box<FlowLayer>,
        /// The doc whose layer this one restores (History's Restore); absent: none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        restores: Option<InboxId>,
        /// Whether it came from Import. Absent: false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        imported: bool,
        /// The paired device that sent it, which the gateway stamps on a remote client's doc
        /// (History's "by", P4 Task 11). Absent: the desktop's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        via: Option<DeviceName>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// My defaults (user-flow P4, §7): the layer for every repository, its flows, the
    /// permission mode and allow list, and the lowest and highest model. The newest taken doc
    /// wins whole.
    #[serde(rename = "myDefaults")]
    #[ts(rename = "myDefaults")]
    MyDefaults {
        /// The flows layer; absent: none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        flows: Option<Box<FlowLayer>>,
        /// The permission mode; absent: the default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        permission_mode: Option<PermissionMode>,
        /// The allow list, whole; absent: none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        allow_list: Option<Vec<AllowEntry>>,
        /// The lowest model; absent: the default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        worker_floor: Option<LadderStep>,
        /// The highest model; absent: the default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        worker_ceiling: Option<LadderStep>,
        /// The paired device that sent it, which the gateway stamps on a remote client's doc
        /// (issue #10: a change of My defaults from a paired device is named like a
        /// repository's). Absent: the desktop's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        via: Option<DeviceName>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// A new batch: a source, a name and its rule for new Items. An older HUD's `agentsAtOnce`
    /// (a batch's own limit, gone in issue #35: the machine's is the only one) is read and
    /// dropped.
    #[serde(rename = "newBatch")]
    #[ts(rename = "newBatch")]
    NewBatch {
        /// What the batch covers.
        source: Source,
        /// Its name; `null`: the source's label.
        name: Option<String>,
        /// What it does with a new Item after its first start card.
        new_items: NewItems,
        /// The batch Jarvis made of it, set when taken.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        batch: Option<BatchId>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Why no batch was made.
        note: Option<String>,
    },
    /// Loose work from links and picked issues (board 4.1): each ref becomes a loose Item.
    #[serde(rename = "addWork")]
    #[ts(rename = "addWork")]
    AddWork {
        /// Each `owner/repo#n` or issue link.
        refs: Vec<String>,
        /// "Hold for my Yes": each Item asks a start card before it starts (D5).
        hold: bool,
        /// Each ref's picked flow, by the ref as written (user-flow P4); a ref with none takes
        /// the proposal's. Absent: none picked.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        flows: BTreeMap<String, FlowId>,
        /// The Items Jarvis made of it, set when taken.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<ItemId>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// A change to one batch: its rule for new Items, its close, or a closed batch's Remove. An
    /// older HUD's `agentsAtOnce` is read and dropped (issue #35).
    #[serde(rename = "batchSettings")]
    #[ts(rename = "batchSettings")]
    BatchSettings {
        /// The batch.
        batch: BatchId,
        /// Its new rule for new Items; `null` keeps it.
        new_items: Option<NewItems>,
        /// Close the batch.
        close: bool,
        /// Ask the batch's start card again after its Not now (Ruling R31), over its current
        /// rows. Absent: false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        start_again: bool,
        /// With `close` (issue #14): each Item that did not start stays in the closed batch,
        /// so nothing rates, asks or starts it, and its open Questions go. Absent: false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        drop_questions: bool,
        /// Remove the closed batch (issue #14, `batch_remove`): the batch, the Items that stay
        /// in it, their Questions, its cards, its docs and its report leave the store. Never a
        /// GitHub write. Absent: false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remove: bool,
        /// APPROVE n on the Reviews batch (the Review desk, Task 15, `lane_approval`): ask the
        /// confirm card over the fast lane's rows that wait for it; it goes alone. Absent:
        /// false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        approve_lane: bool,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// The user's Create or Continue on an issue draft (board 4.2).
    #[serde(rename = "issueDraft")]
    #[ts(rename = "issueDraft")]
    IssueDraft {
        /// The `request` doc the draft is of.
        request: InboxId,
        /// The title, as the user left it.
        title: String,
        /// The body, as the user left it.
        body: String,
        /// The "Done when" lines, as the user left them.
        done_when: Vec<String>,
        /// Create the issue (true), or continue without one (false).
        create: bool,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Jarvis's note.
        note: Option<String>,
    },
    /// The user's words to an Item's agent.
    Message {
        /// The Item.
        item: ItemId,
        /// The words, relayed unchanged.
        text: String,
        /// Attached files.
        attachments: Vec<Attachment>,
        /// When the HUD wrote it.
        at: Timestamp,
        /// When Jarvis took it.
        done_at: Option<Timestamp>,
        /// Where it went, or why it did not.
        note: Option<String>,
    },
}

/// An inbox doc with its id: the list form, serialized `{id, …doc}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct InboxEntry {
    /// The doc's key in the inbox.
    pub id: InboxId,
    /// The doc.
    #[serde(flatten)]
    #[ts(flatten)]
    pub doc: InboxDoc,
}

impl InboxDoc {
    /// When the HUD wrote it.
    #[must_use]
    pub(crate) fn at(&self) -> &Timestamp {
        match self {
            Self::Answer { at, .. }
            | Self::Dismiss { at, .. }
            | Self::Approval { at, .. }
            | Self::PlanAnswer { at, .. }
            | Self::ReviewAnswer { at, .. }
            | Self::Command { at, .. }
            | Self::Request { at, .. }
            | Self::Settings { at, .. }
            | Self::RepoSettings { at, .. }
            | Self::RepoSetup { at, .. }
            | Self::Flows { at, .. }
            | Self::MyDefaults { at, .. }
            | Self::NewBatch { at, .. }
            | Self::AddWork { at, .. }
            | Self::BatchSettings { at, .. }
            | Self::IssueDraft { at, .. }
            | Self::Message { at, .. } => at,
        }
    }

    /// When Jarvis took it; `None` while it waits.
    #[must_use]
    pub(crate) fn done_at(&self) -> Option<&Timestamp> {
        match self {
            Self::Answer { done_at, .. }
            | Self::Dismiss { done_at, .. }
            | Self::Approval { done_at, .. }
            | Self::PlanAnswer { done_at, .. }
            | Self::ReviewAnswer { done_at, .. }
            | Self::Command { done_at, .. }
            | Self::Request { done_at, .. }
            | Self::Settings { done_at, .. }
            | Self::RepoSettings { done_at, .. }
            | Self::RepoSetup { done_at, .. }
            | Self::Flows { done_at, .. }
            | Self::MyDefaults { done_at, .. }
            | Self::NewBatch { done_at, .. }
            | Self::AddWork { done_at, .. }
            | Self::BatchSettings { done_at, .. }
            | Self::IssueDraft { done_at, .. }
            | Self::Message { done_at, .. } => done_at.as_ref(),
        }
    }

    /// Where the doc (id `id`) stands in the engine's taking order, by which "the newest" doc
    /// of a setting is chosen (a `settings` doc, a repository's `repoSettings` doc): its `doneAt`, the engine's own clock when it took it, then `at`,
    /// then the id. Never by `at` first: two devices write these docs, each stamping `at` with
    /// its own clock, and every live doc reaches the one actor one at a time, so the order the
    /// engine took them in is the order they were meant in (W3). A doc not taken yet is newer
    /// than every taken one: the engine takes it next. The one exception to arrival order: docs
    /// left untaken are taken at startup in id order (the actor's `take_waiting`), which
    /// happens only when the engine stopped between a doc's add commit and its take commit.
    #[must_use]
    pub(crate) fn taking_order<'a>(&'a self, id: &'a InboxId) -> TakingOrder<'a> {
        TakingOrder {
            untaken: self.done_at().is_none(),
            done_at: self.done_at(),
            at: self.at(),
            id,
        }
    }

    /// Whether this doc and `other` set the same setting, so the newer replaces the older: the
    /// workspace's `settings`, or one repository's layer.
    fn sets_the_same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Settings { .. }, Self::Settings { .. })
            | (Self::MyDefaults { .. }, Self::MyDefaults { .. }) => true,
            (Self::RepoSettings { .. }, Self::RepoSettings { .. }) => {
                match (self.repo_overrides(), other.repo_overrides()) {
                    (Some((mine, _)), Some((theirs, _))) => mine == theirs,
                    _ => false,
                }
            }
            (Self::RepoSetup { .. }, Self::RepoSetup { .. }) => {
                match (self.repo_setup(), other.repo_setup()) {
                    (Some((mine, _)), Some((theirs, _))) => mine == theirs,
                    _ => false,
                }
            }
            (Self::Flows { repo: mine, .. }, Self::Flows { repo: theirs, .. }) => mine == theirs,
            _ => false,
        }
    }

    /// The files the doc attaches; none for a kind without attachments.
    #[must_use]
    pub(crate) fn attachments(&self) -> &[Attachment] {
        match self {
            Self::Answer { attachments, .. }
            | Self::Request { attachments, .. }
            | Self::Message { attachments, .. } => attachments,
            _ => &[],
        }
    }

    /// The question the doc answers, dismisses, decides or (for a request) raised.
    #[must_use]
    pub(crate) fn question(&self) -> Option<&QuestionId> {
        match self {
            Self::Answer { question, .. }
            | Self::Dismiss { question, .. }
            | Self::Approval { question, .. }
            | Self::PlanAnswer { question, .. }
            | Self::ReviewAnswer { question, .. } => Some(question),
            Self::Request { question, .. } => question.as_ref(),
            _ => None,
        }
    }

    /// The Item the doc is about (for a request, the Item it became).
    #[must_use]
    pub fn item(&self) -> Option<&ItemId> {
        match self {
            Self::Command { item, .. } | Self::Request { item, .. } => item.as_ref(),
            Self::Message { item, .. } => Some(item),
            _ => None,
        }
    }

    /// Whether the doc waits to be taken once the live Run's Board commit landed or a Run
    /// stopped. An answer, a settings doc, an approval or a message that came while the engine
    /// was down, or during a booting Run, is taken then (Ruling 2B-P14). An Item command waits
    /// only for a booting Run's Board commit: `commands_go` with a Run task or right after a Run
    /// stopped (a `retry` noted "no batch is open"); else one left untaken (an older store's)
    /// stays as it is, never replayed against the next Run's Items (review of Task 13). A request
    /// with no Item yet waits too, but a rejected one (done with neither an Item nor a Question).
    #[must_use]
    pub(crate) fn waits_to_be_taken(&self, commands_go: bool) -> bool {
        match self {
            Self::Answer { done_at, .. }
            | Self::Settings { done_at, .. }
            | Self::RepoSettings { done_at, .. }
            | Self::RepoSetup { done_at, .. }
            | Self::Flows { done_at, .. }
            | Self::MyDefaults { done_at, .. }
            | Self::Approval { done_at, .. }
            | Self::PlanAnswer { done_at, .. }
            | Self::ReviewAnswer { done_at, .. }
            | Self::Message { done_at, .. } => done_at.is_none(),
            Self::Command { done_at, .. } => commands_go && done_at.is_none(),
            Self::Request {
                item: None,
                question,
                done_at,
                ..
            } => done_at.is_none() || question.is_some(),
            _ => false,
        }
    }

    /// A request Jarvis took without making an Item or asking a question: a rejected one.
    #[must_use]
    pub(crate) fn is_rejected_request(&self) -> bool {
        matches!(
            self,
            Self::Request {
                item: None,
                question: None,
                done_at: Some(_),
                ..
            }
        )
    }

    /// Whether `other` is the same submission as `self`: what the HUD wrote is equal.
    ///
    /// Jarvis later sets `doneAt` and `note` on any doc, `item`, `question` and `draftsFor` on a
    /// `request`, `batch` on a `newBatch` and `items` on an `addWork`; those are ignored, so a resend of a doc Jarvis has already taken is
    /// still recognised as the same one.
    #[must_use]
    pub(crate) fn same_submission(&self, other: &Self) -> bool {
        self.as_submitted() == other.as_submitted()
    }

    /// Jarvis takes the doc: `doneAt` is when it first took it (a doc taken again keeps that
    /// instant), and `note` is the one given, `None` clearing it.
    pub(crate) fn take(&mut self, at: &Timestamp, note: Option<String>) {
        let (done_at, noted) = self.jarvis_fields();
        done_at.get_or_insert_with(|| at.clone());
        *noted = note;
    }

    /// Sets what Jarvis made of a `request` doc: the Item it became and the Question asked
    /// about it ("Which repository?"); nothing on another kind.
    pub(crate) fn set_request_outcome(
        &mut self,
        item: Option<ItemId>,
        question: Option<QuestionId>,
    ) {
        if let Self::Request {
            item: became,
            question: asked,
            ..
        } = self
        {
            *became = item;
            *asked = question;
        }
    }

    /// The `doneAt` and `note` that Jarvis writes on every kind.
    fn jarvis_fields(&mut self) -> (&mut Option<Timestamp>, &mut Option<String>) {
        match self {
            Self::Answer { done_at, note, .. }
            | Self::Dismiss { done_at, note, .. }
            | Self::Approval { done_at, note, .. }
            | Self::PlanAnswer { done_at, note, .. }
            | Self::ReviewAnswer { done_at, note, .. }
            | Self::Command { done_at, note, .. }
            | Self::Request { done_at, note, .. }
            | Self::Settings { done_at, note, .. }
            | Self::RepoSettings { done_at, note, .. }
            | Self::RepoSetup { done_at, note, .. }
            | Self::Flows { done_at, note, .. }
            | Self::MyDefaults { done_at, note, .. }
            | Self::NewBatch { done_at, note, .. }
            | Self::AddWork { done_at, note, .. }
            | Self::BatchSettings { done_at, note, .. }
            | Self::IssueDraft { done_at, note, .. }
            | Self::Message { done_at, note, .. } => (done_at, note),
        }
    }

    /// Whether the doc carries a field only Jarvis writes (`doneAt`, `note`, a request's
    /// `item`, `question` or `draftsFor`, an approval's `alwaysBy`): it differs from its
    /// [`as_submitted`](Self::as_submitted) form.
    pub(crate) fn carries_jarvis_fields(&self) -> bool {
        *self != self.as_submitted()
    }

    /// The doc with the fields Jarvis writes cleared.
    fn as_submitted(&self) -> Self {
        let mut doc = self.clone();
        let (done_at, note) = doc.jarvis_fields();
        *done_at = None;
        *note = None;
        match &mut doc {
            Self::Request {
                item,
                question,
                drafts_for,
                ..
            } => {
                *item = None;
                *question = None;
                *drafts_for = None;
            }
            Self::NewBatch { batch, .. } => *batch = None,
            Self::AddWork { items, .. } => items.clear(),
            Self::Approval { always_by, .. } => *always_by = None,
            _ => {}
        }
        doc
    }

    /// Checks the rules the doc's type cannot hold: a usage rule's percent is 1 to 100 ([`USAGE_PERCENT`]); a command names an Item exactly when its type acts on one; a `planAnswer`
    /// doc's Change says what to change.
    ///
    /// # Errors
    /// [`InboxDocError::UsagePercent`] outside 1 to 100, [`InboxDocError::RateAskAbove`] outside 1 to 999,
    /// [`InboxDocError::QuestionsAtOnce`] outside 1 to 20, and the other rules' errors.
    pub(crate) fn validate(&self) -> Result<(), InboxDocError> {
        match self {
            Self::Settings {
                usage_rules,
                rate_ask_above,
                questions_at_once,
                ..
            } => settings_refusal(*usage_rules, *rate_ask_above, *questions_at_once),
            Self::Command {
                command: CommandType::Pause | CommandType::Resume,
                item: Some(_),
                ..
            } => Err(InboxDocError::CommandItem(
                "a pause or resume command names no Item",
            )),
            Self::Command {
                command: CommandType::SetupPassed,
                item: Some(_),
                ..
            } => Err(InboxDocError::CommandItem(
                "a setupPassed command names no Item",
            )),
            Self::Command {
                command:
                    CommandType::StopAgent
                    | CommandType::Retry
                    | CommandType::Skip
                    | CommandType::RunAutomatedQa
                    | CommandType::CheckQaServer
                    | CommandType::RestartQaServer
                    | CommandType::ReadPr
                    | CommandType::MergePr
                    | CommandType::OutOfLane
                    | CommandType::DeepReview
                    | CommandType::DeepReviewQa,
                item: None,
                ..
            } => Err(InboxDocError::CommandItem("this command names an Item")),
            Self::RepoSettings { repo, .. }
            | Self::RepoSetup { repo, .. }
            | Self::Flows { repo, .. }
                if RepoName::new(repo.as_str()).is_err() =>
            {
                Err(InboxDocError::Repo(repo.clone()))
            }
            Self::RepoSettings {
                worker_floor: Some(LadderStep::C4High),
                ..
            }
            | Self::MyDefaults {
                worker_floor: Some(LadderStep::C4High),
                ..
            } => Err(FloorRefusal.into()),
            Self::Command {
                command: CommandType::ChangeFlow,
                item,
                flow,
                ..
            } if item.is_none() || flow.is_none() => Err(InboxDocError::FlowOfCommand),
            // Only `changeFlow` names a flow, and only `plan` says `on`.
            Self::Command {
                command,
                flow: Some(_),
                ..
            } if *command != CommandType::ChangeFlow => Err(InboxDocError::FlowOfCommand),
            Self::RepoSetup { rows, .. } => {
                rows.refusal().map_or(Ok(()), |refusal| Err(refusal.into()))
            }
            Self::Command {
                command: CommandType::Plan,
                on: None,
                ..
            } => Err(InboxDocError::PlanWithoutOn),
            Self::Command {
                command,
                on: Some(_),
                ..
            } if *command != CommandType::Plan => Err(InboxDocError::OnWithoutPlan),
            Self::PlanAnswer {
                verdict: PlanVerdictOfUser::Change,
                text,
                ..
            } if text.as_deref().is_none_or(|text| text.trim().is_empty()) => {
                Err(InboxDocError::ChangeWithoutText)
            }
            Self::PlanAnswer {
                verdict: PlanVerdictOfUser::Change | PlanVerdictOfUser::Stop,
                run_after: true,
                ..
            } => Err(InboxDocError::RunAfterWithoutApprove),
            _ => Ok(()),
        }
    }

    /// A `repoSettings` doc's repository and the values it sets; `None` for another kind or a
    /// `repo` that is no `owner/name` (which `validate` refuses).
    #[must_use]
    pub(crate) fn repo_overrides(&self) -> Option<(RepoName, RepoOverrides)> {
        let Self::RepoSettings {
            repo,
            worker_floor,
            worker_ceiling,
            ..
        } = self
        else {
            return None;
        };
        let repo = RepoName::new(repo.as_str()).ok()?;
        Some((
            repo,
            RepoOverrides {
                worker_floor: *worker_floor,
                worker_ceiling: *worker_ceiling,
            },
        ))
    }

    /// A `repoSetup` doc's repository and the rows it sets; `None` for another kind or a
    /// `repo` that is no `owner/name` (which `validate` refuses).
    #[must_use]
    pub(crate) fn repo_setup(&self) -> Option<(RepoName, &RepoSetup)> {
        let Self::RepoSetup { repo, rows, .. } = self else {
            return None;
        };
        Some((RepoName::new(repo.as_str()).ok()?, &**rows))
    }

    /// The paired device a remote client's `repoSetup` doc came from (the gateway's stamp);
    /// `None` for the desktop's, and for any other kind.
    #[must_use]
    pub(crate) fn via(&self) -> Option<&DeviceName> {
        match self {
            Self::RepoSetup { via, .. } => via.as_ref(),
            _ => None,
        }
    }

    /// The paired device a layer doc came from (issue #10): a `repoSetup`, `flows` or
    /// `myDefaults` doc's `via`, the gateway's stamp; `None` for the desktop's and any other
    /// kind.
    #[must_use]
    pub(crate) fn layer_via(&self) -> Option<&DeviceName> {
        match self {
            Self::RepoSetup { via, .. }
            | Self::Flows { via, .. }
            | Self::MyDefaults { via, .. } => via.as_ref(),
            _ => None,
        }
    }

    /// Whether the user may delete the doc: while Jarvis has not taken it, or when it is a
    /// rejected request the user dismisses. Every other done doc stays, as the contract keeps them.
    #[must_use]
    pub(crate) fn may_withdraw(&self) -> bool {
        self.done_at().is_none() || self.is_rejected_request() || self.is_noted_add_work()
    }

    /// An `addWork` doc Jarvis took with a note: a link it did not add, or a read that failed
    /// ("No access: …", board 4.1). It stays visible until the user dismisses it.
    #[must_use]
    pub(crate) fn is_noted_add_work(&self) -> bool {
        matches!(
            self,
            Self::AddWork {
                done_at: Some(_),
                note: Some(_),
                ..
            }
        )
    }
}

/// The newest doc of each repository among `docs`, by the engine's taking order
/// ([`InboxDoc::taking_order`]): `repo_of` names the repository a doc sets, none for a doc of
/// another kind. The one rule behind "the newest `repoSettings` doc" and "the newest taken
/// `repoSetup` doc" of a repository.
pub(crate) fn newest_of_each_repository<'a>(
    docs: impl Iterator<Item = (&'a InboxId, &'a InboxDoc)>,
    repo_of: impl Fn(&InboxDoc) -> Option<RepoName>,
) -> BTreeMap<RepoName, &'a InboxId> {
    let mut newest: BTreeMap<RepoName, (TakingOrder<'a>, &'a InboxId)> = BTreeMap::new();
    for (id, doc) in docs {
        let Some(repo) = repo_of(doc) else {
            continue;
        };
        let candidate = (doc.taking_order(id), id);
        newest
            .entry(repo)
            .and_modify(|kept| *kept = (*kept).max(candidate))
            .or_insert(candidate);
    }
    newest
        .into_iter()
        .map(|(repo, (_, id))| (repo, id))
        .collect()
}

/// Whether any inbox doc attaches the asset `id`. Such an asset may not be deleted: the doc
/// would point at bytes that are gone.
#[must_use]
pub(crate) fn inbox_names_asset(inbox: &BTreeMap<InboxId, InboxDoc>, id: &AssetId) -> bool {
    inbox
        .values()
        .flat_map(InboxDoc::attachments)
        .any(|attachment| &attachment.id == id)
}

#[cfg(test)]
mod rules {
    use std::collections::BTreeMap;

    use super::{
        CommandType, InboxDoc, InboxDocError, QUESTIONS_AT_ONCE, RATE_ASK_ABOVE, agent_hooks,
        inbox_names_asset, keeps_worktrees, questions_at_once, rate_ask_above,
    };
    use crate::domain::cli_agent::AgentHooks;
    use crate::domain::{AssetId, InboxId, QuestionId, Timestamp};
    use serde_json::{Value, json};

    const AT_STOP: &str = "2026-10-28T09:45:00Z";

    fn doc(extra: &Value) -> InboxDoc {
        let mut value = json!({"at": "2026-10-28T09:45:00Z", "doneAt": null, "note": null});
        for (key, field) in extra.as_object().unwrap() {
            value[key] = field.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn request(extra: &Value) -> InboxDoc {
        let mut base = json!({"kind": "request", "type": "text", "repo": null, "text": "Add a duration column", "attachments": []});
        for (key, field) in extra.as_object().unwrap() {
            base[key] = field.clone();
        }
        doc(&base)
    }

    #[test]
    fn a_doc_taken_again_keeps_when_it_was_first_taken_and_takes_the_new_note() {
        let first = crate::domain::Timestamp::new("2026-10-28T09:50:00Z").unwrap();
        let later = crate::domain::Timestamp::new("2026-10-28T10:00:00Z").unwrap();
        let mut start = doc(
            &json!({"kind": "newBatch", "source": {"type": "epic", "ref": "acme/demo#100"}, "name": null, "agentsAtOnce": 2, "newItems": "ask"}),
        );
        start.take(&first, None);
        start.take(&later, Some("no such view".to_owned()));
        assert_eq!(start.done_at(), Some(&first));
        assert!(
            matches!(&start, InboxDoc::NewBatch { note: Some(note), .. } if note == "no such view")
        );
        assert!(!start.may_withdraw());
    }

    #[test]
    fn what_waits_to_be_taken() {
        const DONE: &str = "2026-10-28T09:46:00Z";
        let settings = doc(&json!({"kind": "settings"}));
        assert!(settings.waits_to_be_taken(false));
        let done = doc(&json!({"kind": "settings", "doneAt": DONE}));
        assert!(!done.waits_to_be_taken(true));
        let command = doc(&json!({"kind": "command", "type": "retry", "item": "acme-demo-101"}));
        assert!(!command.waits_to_be_taken(false), "an older store's stays");
        assert!(command.waits_to_be_taken(true));
        assert!(request(&json!({})).waits_to_be_taken(false));
        let asked = request(&json!({"doneAt": DONE, "question": "run-1"}));
        assert!(asked.waits_to_be_taken(false));
        let rejected = request(&json!({"doneAt": DONE, "note": "no repository"}));
        assert!(!rejected.waits_to_be_taken(true));
        let has_an_item = request(&json!({"item": "acme-demo-req-1"}));
        assert!(!has_an_item.waits_to_be_taken(true));
    }

    #[test]
    fn may_withdraw_an_undone_doc_or_a_rejected_request_only() {
        const DONE: &str = "2026-10-28T09:46:00Z";
        for (case, inbox_doc, may) in [
            ("undone", doc(&json!({"kind": "settings"})), true),
            (
                "rejected request",
                request(&json!({"doneAt": DONE, "note": "no repository"})),
                true,
            ),
            (
                "done settings",
                doc(&json!({"kind": "settings", "doneAt": DONE})),
                false,
            ),
            (
                "request with an Item",
                request(&json!({"doneAt": DONE, "item": "acme-demo-req-1"})),
                false,
            ),
            (
                "request with a Question",
                request(&json!({"doneAt": DONE, "question": "run-1"})),
                false,
            ),
        ] {
            assert_eq!(inbox_doc.may_withdraw(), may, "{case}");
        }
    }

    #[test]
    fn pause_and_resume_commands_have_a_null_item() {
        for kind in ["pause", "resume"] {
            let wire = json!({"kind": "command", "type": kind, "item": null, "at": AT_STOP, "doneAt": null, "note": null});
            let entry: InboxDoc = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(entry.item(), None);
            assert_eq!(entry.validate(), Ok(()));
            assert_eq!(serde_json::to_value(&entry).unwrap(), wire);
        }
        let stop_agent = command(&json!({"type": "stopAgent"}));
        assert_eq!(stop_agent.validate(), Ok(()));
        let paused_item = command(&json!({"type": "pause"}));
        assert!(paused_item.validate().is_err());
    }

    #[test]
    fn kind_outside_the_glossary_is_refused() {
        let wire =
            json!({"kind": "pause", "at": "2026-10-28T09:45:00Z", "doneAt": null, "note": null});
        assert!(serde_json::from_value::<InboxDoc>(wire).is_err());
    }

    #[test]
    fn same_submission_ignores_what_jarvis_wrote() {
        let sent = request(&json!({}));
        let taken = request(&json!({
            "doneAt": "2026-10-28T09:46:00Z",
            "note": "accepted",
            "item": "acme-demo-req-1",
            "question": "run-1",
        }));
        assert!(sent.same_submission(&taken));
    }

    #[test]
    fn same_submission_is_symmetric() {
        let sent = request(&json!({}));
        let taken = request(&json!({"doneAt": "2026-10-28T09:46:00Z"}));
        assert!(taken.same_submission(&sent));
    }

    #[test]
    fn same_submission_sees_each_difference() {
        let settings = |ask: u8| {
            doc(&json!({"kind": "settings", "usageRules": {"askAbove": ask, "holdAbove": 95}}))
        };
        for (case, one, other) in [
            (
                "other text",
                request(&json!({})),
                request(&json!({"text": "Something else"})),
            ),
            (
                "another instant",
                request(&json!({})),
                request(&json!({"at": "2026-10-28T09:50:00Z"})),
            ),
            (
                "another kind",
                settings(80),
                doc(&json!({"kind": "command", "type": "pause", "item": null})),
            ),
            ("another field of the kind", settings(80), settings(70)),
        ] {
            assert!(!one.same_submission(&other), "{case}");
        }
    }

    #[test]
    fn same_submission_keeps_the_question_an_answer_is_for() {
        let answer = |question: &str| {
            doc(&json!({
                "kind": "answer", "question": question,
                "questionAskedAt": "2026-10-28T09:00:00Z",
                "answer": "yes", "attachments": [],
            }))
        };
        assert!(!answer("run-1").same_submission(&answer("run-2")));
    }

    fn new_batch() -> InboxDoc {
        doc(
            &json!({"kind": "newBatch", "source": {"type": "epic", "ref": "acme/demo#100"}, "name": null, "newItems": "ask"}),
        )
    }

    /// A `newBatch` doc taken keeps what the HUD wrote: the batch Jarvis made is not part of it.
    #[test]
    fn a_taken_new_batch_doc_is_the_same_submission() {
        let sent = new_batch();
        let mut taken = sent.clone();
        if let InboxDoc::NewBatch { batch, .. } = &mut taken {
            *batch = Some(crate::domain::BatchId::new("b1").unwrap());
        }
        assert!(sent.same_submission(&taken));
    }

    /// Issue #35: a batch has no agents at once of its own. A `newBatch` or `batchSettings` doc
    /// an older HUD wrote with one (any value, in range or not) reads, is valid, and drops it,
    /// as an older HUD's `toggles` is read and dropped.
    #[test]
    fn an_old_docs_batch_agents_at_once_reads_and_is_dropped() {
        let old_new = doc(&json!({"kind": "newBatch",
            "source": {"type": "epic", "ref": "acme/demo#100"}, "name": null,
            "agentsAtOnce": 9, "newItems": "ask"}));
        let old_change = doc(&json!({"kind": "batchSettings", "batch": "b1",
            "agentsAtOnce": 0, "newItems": null, "close": false}));
        for old in [old_new, old_change] {
            assert_eq!(old.validate(), Ok(()), "{old:?}");
            let wire = serde_json::to_value(&old).unwrap();
            assert_eq!(wire.get("agentsAtOnce"), None, "{wire}");
        }
        let new = doc(&json!({"kind": "newBatch",
            "source": {"type": "epic", "ref": "acme/demo#100"}, "name": null, "newItems": "ask"}));
        assert_eq!(new.validate(), Ok(()));
    }

    #[test]
    fn a_usage_rule_outside_1_to_100_is_invalid() {
        let settings = |rules: Value| doc(&json!({"kind": "settings", "usageRules": rules}));
        assert_eq!(
            settings(json!({"askAbove": 80, "holdAbove": null})).validate(),
            Ok(())
        );
        assert_eq!(
            settings(json!({"askAbove": 101, "holdAbove": 95})).validate(),
            Err(InboxDocError::UsagePercent(101))
        );
        // Ruling R43: 0 would ask or hold every start forever.
        assert_eq!(
            settings(json!({"askAbove": 0, "holdAbove": 95})).validate(),
            Err(InboxDocError::UsagePercent(0))
        );
        assert_eq!(
            settings(json!({"askAbove": 1, "holdAbove": 100})).validate(),
            Ok(())
        );
        assert_eq!(
            settings(json!({"askAbove": 80, "holdAbove": 95, "holdNewAbove": 0})).validate(),
            Err(InboxDocError::UsagePercent(0))
        );
    }

    /// Issue #96: a doc stored before the new-work rule reads its default, 80; a null turns it
    /// off, and alone it keeps the rules on.
    #[test]
    fn the_new_work_rule_reads_80_when_a_doc_has_none() {
        let rules = |value: Value| serde_json::from_value::<super::UsageRules>(value).unwrap();
        assert_eq!(
            rules(json!({"askAbove": null, "holdAbove": null})).hold_new_above,
            Some(80)
        );
        let off = rules(json!({"askAbove": null, "holdAbove": null, "holdNewAbove": null}));
        assert_eq!(off.hold_new_above, None);
        assert!(off.off());
        assert!(!rules(json!({"askAbove": null, "holdAbove": null, "holdNewAbove": 70})).off());
    }

    /// The rate card's threshold (final review I2): 1 to 999 Items, and the newest taken
    /// `settings` doc's value holds (absent: 10).
    #[test]
    fn rate_ask_above_is_1_to_999_and_the_newest_doc_holds() {
        let settings = |above: u16| doc(&json!({"kind": "settings", "rateAskAbove": above}));
        assert_eq!(settings(1).validate(), Ok(()));
        assert_eq!(settings(999).validate(), Ok(()));
        assert_eq!(settings(0).validate(), Err(InboxDocError::RateAskAbove(0)));
        assert_eq!(
            settings(1000).validate(),
            Err(InboxDocError::RateAskAbove(1000))
        );
        let taken = |above: Value, at: &str| {
            let mut entry = json!({"kind": "settings", "at": at, "doneAt": at, "note": null});
            if !above.is_null() {
                entry["rateAskAbove"] = above;
            }
            serde_json::from_value::<InboxDoc>(entry).unwrap()
        };
        let mut inbox = BTreeMap::new();
        assert_eq!(rate_ask_above(&inbox), RATE_ASK_ABOVE);
        inbox.insert(
            InboxId::new("1793353500000-settings-a").unwrap(),
            taken(json!(25), "2026-11-20T10:00:00.000Z"),
        );
        assert_eq!(rate_ask_above(&inbox), 25);
        // A newer doc that names none is the default again: the doc is a whole layer.
        inbox.insert(
            InboxId::new("1793353600000-settings-b").unwrap(),
            taken(Value::Null, "2026-11-20T11:00:00.000Z"),
        );
        assert_eq!(rate_ask_above(&inbox), RATE_ASK_ABOVE);
    }

    /// Issue #13: the open rating Questions a batch holds before it rates more, 1 to 20, and
    /// the newest taken `settings` doc's value holds (absent: 4).
    #[test]
    fn questions_at_once_is_1_to_20_and_the_newest_doc_holds() {
        let settings = |limit: u16| doc(&json!({"kind": "settings", "questionsAtOnce": limit}));
        assert_eq!(settings(1).validate(), Ok(()));
        assert_eq!(settings(20).validate(), Ok(()));
        assert_eq!(
            settings(0).validate(),
            Err(InboxDocError::QuestionsAtOnce(0))
        );
        assert_eq!(
            settings(21).validate(),
            Err(InboxDocError::QuestionsAtOnce(21))
        );
        let taken = |limit: Value, at: &str| {
            let mut entry = json!({"kind": "settings", "at": at, "doneAt": at, "note": null});
            if !limit.is_null() {
                entry["questionsAtOnce"] = limit;
            }
            serde_json::from_value::<InboxDoc>(entry).unwrap()
        };
        let mut inbox = BTreeMap::new();
        assert_eq!(questions_at_once(&inbox), QUESTIONS_AT_ONCE);
        inbox.insert(
            InboxId::new("1793353500000-settings-a").unwrap(),
            taken(json!(2), "2026-11-20T10:00:00.000Z"),
        );
        assert_eq!(questions_at_once(&inbox), 2);
        // A newer doc that names none is the default again: the doc is a whole layer.
        inbox.insert(
            InboxId::new("1793353600000-settings-b").unwrap(),
            taken(Value::Null, "2026-11-20T11:00:00.000Z"),
        );
        assert_eq!(questions_at_once(&inbox), QUESTIONS_AT_ONCE);
    }

    /// Issue #107: "Agent tool hooks in Jarvis sessions" is off until the newest taken
    /// `settings` doc turns it on; a newer doc that names none turns it off again (the doc is
    /// a whole layer), and a doc not taken yet changes nothing.
    #[test]
    fn agent_hooks_are_off_until_the_newest_doc_turns_them_on() {
        let doc = |on: Value, at: &str, taken: bool| {
            let done = if taken { json!(at) } else { Value::Null };
            let mut entry = json!({"kind": "settings", "at": at, "doneAt": done, "note": null});
            if !on.is_null() {
                entry["agentHooks"] = on;
            }
            serde_json::from_value::<InboxDoc>(entry).unwrap()
        };
        let mut inbox = BTreeMap::new();
        assert_eq!(agent_hooks(&inbox), AgentHooks::Off);
        inbox.insert(
            InboxId::new("1793353500000-settings-a").unwrap(),
            doc(json!(true), "2026-11-20T10:00:00.000Z", true),
        );
        assert_eq!(agent_hooks(&inbox), AgentHooks::On);
        inbox.insert(
            InboxId::new("1793353550000-settings-c").unwrap(),
            doc(json!(false), "2026-11-20T10:30:00.000Z", false),
        );
        assert_eq!(agent_hooks(&inbox), AgentHooks::On);
        inbox.insert(
            InboxId::new("1793353600000-settings-b").unwrap(),
            doc(Value::Null, "2026-11-20T11:00:00.000Z", true),
        );
        assert_eq!(agent_hooks(&inbox), AgentHooks::Off);
    }

    /// Issue #114: "Keep worktrees after merge" is off until the newest taken `settings` doc
    /// turns it on; a newer doc that names none turns it off again (the doc is a whole layer).
    #[test]
    fn keep_worktrees_is_off_until_the_newest_doc_turns_it_on() {
        let taken = |keep: Value, at: &str| {
            let mut entry = json!({"kind": "settings", "at": at, "doneAt": at, "note": null});
            if !keep.is_null() {
                entry["keepWorktrees"] = keep;
            }
            serde_json::from_value::<InboxDoc>(entry).unwrap()
        };
        let mut inbox = BTreeMap::new();
        assert!(!keeps_worktrees(&inbox));
        inbox.insert(
            InboxId::new("1793353500000-settings-a").unwrap(),
            taken(json!(true), "2026-11-20T10:00:00.000Z"),
        );
        assert!(keeps_worktrees(&inbox));
        inbox.insert(
            InboxId::new("1793353600000-settings-b").unwrap(),
            taken(Value::Null, "2026-11-20T11:00:00.000Z"),
        );
        assert!(!keeps_worktrees(&inbox));
    }

    fn command(extra: &Value) -> InboxDoc {
        let mut base = json!({"kind": "command", "item": "acme-demo-101"});
        for (key, field) in extra.as_object().unwrap() {
            base[key] = field.clone();
        }
        doc(&base)
    }

    /// Spec §2: the Item command `plan` sets "Plan first" on or off, so it names which.
    #[test]
    fn a_plan_command_needs_on() {
        let refused = command(&json!({"type": "plan"})).validate();
        assert_eq!(refused, Err(InboxDocError::PlanWithoutOn));
        assert_eq!(
            InboxDocError::PlanWithoutOn.to_string(),
            "a plan command says on: true or false"
        );
        for on in [true, false] {
            let plan = command(&json!({"type": "plan", "on": on}));
            assert_eq!(plan.validate(), Ok(()), "{on}");
            let InboxDoc::Command {
                command, on: kept, ..
            } = plan
            else {
                panic!("not a command");
            };
            assert_eq!((command, kept), (CommandType::Plan, Some(on)));
        }
    }

    #[test]
    fn on_is_refused_on_a_retry() {
        for kind in ["retry", "skip"] {
            let refused = command(&json!({"type": kind, "on": true})).validate();
            assert_eq!(refused, Err(InboxDocError::OnWithoutPlan), "{kind}");
        }
        assert_eq!(
            InboxDocError::OnWithoutPlan.to_string(),
            "only a plan command says on"
        );
        let retry = command(&json!({"type": "retry"}));
        assert_eq!(retry.validate(), Ok(()));
        assert!(
            serde_json::to_value(&retry).unwrap().get("on").is_none(),
            "a command without on writes none"
        );
    }

    #[test]
    fn a_doc_naming_no_repository_is_invalid() {
        for repo in ["demo", "acme/", "acme/../x", ""] {
            let doc = doc(&json!({"kind": "repoSettings", "repo": repo}));
            assert_eq!(
                doc.validate(),
                Err(InboxDocError::Repo(repo.to_owned())),
                "{repo:?}"
            );
            assert_eq!(doc.repo_overrides(), None);
        }
        assert_eq!(
            InboxDocError::Repo("demo".to_owned()).to_string(),
            "not a repository: demo"
        );
        let valid = doc(&json!({"kind": "repoSettings", "repo": "acme/demo"}));
        assert_eq!(valid.validate(), Ok(()));
    }

    #[test]
    fn a_repo_settings_doc_names_its_repository_and_values() {
        use crate::domain::ids::RepoName;
        use crate::domain::repo_settings::RepoOverrides;
        use crate::domain::routing::LadderStep;
        let doc = doc(&json!({"kind": "repoSettings", "repo": "acme/demo",
            "workerCeiling": "c2/high", "newItems": "gate"}));
        // R32: an old doc's `newItems` is read and dropped.
        assert_eq!(
            doc.repo_overrides(),
            Some((
                RepoName::new("acme/demo").unwrap(),
                RepoOverrides {
                    worker_ceiling: Some(LadderStep::C2High),
                    ..RepoOverrides::default()
                }
            ))
        );
        // The wire keeps a value left out out, and the spec's names.
        let wire = serde_json::to_value(&doc).unwrap();
        assert_eq!(wire["kind"], "repoSettings");
        assert_eq!(wire["workerCeiling"], "c2/high");
        assert!(wire.get("prGate").is_none());
        assert!(wire.get("newItems").is_none());
        assert_eq!(new_batch().repo_overrides(), None);
    }

    #[test]
    fn a_doc_without_a_worker_cap_is_valid() {
        assert_eq!(request(&json!({})).validate(), Ok(()));
    }

    fn attachment(id: &str) -> Value {
        json!({"id": id, "name": "x.pdf", "contentType": "application/pdf", "sizeBytes": 4})
    }

    fn inbox_of(docs: &[InboxDoc]) -> BTreeMap<InboxId, InboxDoc> {
        docs.iter()
            .enumerate()
            .map(|(k, doc)| (InboxId::new(format!("{k}-doc")).unwrap(), doc.clone()))
            .collect()
    }

    #[test]
    fn an_asset_attached_to_a_request_is_named() {
        let inbox = inbox_of(&[request(&json!({"attachments": [attachment("a-1")]}))]);
        assert!(inbox_names_asset(&inbox, &AssetId::new("a-1").unwrap()));
    }

    #[test]
    fn an_asset_attached_to_an_answer_or_a_message_is_named() {
        let answer = doc(&json!({"kind": "answer", "question": "run-1",
            "questionAskedAt": "2026-10-28T09:00:00Z", "answer": "yes",
            "attachments": [attachment("a-2")]}));
        let message = doc(
            &json!({"kind": "message", "item": "acme-demo-101", "text": "see",
            "attachments": [attachment("a-3")]}),
        );
        let inbox = inbox_of(&[answer, message]);
        assert!(inbox_names_asset(&inbox, &AssetId::new("a-2").unwrap()));
        assert!(inbox_names_asset(&inbox, &AssetId::new("a-3").unwrap()));
    }

    #[test]
    fn an_asset_no_doc_attaches_is_not_named() {
        let inbox = inbox_of(&[
            request(&json!({"attachments": [attachment("a-1")]})),
            doc(&json!({"kind": "settings"})),
        ]);
        assert!(!inbox_names_asset(&inbox, &AssetId::new("a-9").unwrap()));
    }

    fn repo_setup_sample() -> Value {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-repo-setup.json"
        ))
        .unwrap()
    }

    #[test]
    fn a_repo_setup_doc_may_be_withdrawn_until_taken() {
        let mut setup: InboxDoc = serde_json::from_value(repo_setup_sample()).unwrap();
        assert!(setup.may_withdraw());
        assert!(setup.waits_to_be_taken(false));
        setup.take(
            &crate::domain::Timestamp::new("2026-11-18T09:51:00Z").unwrap(),
            None,
        );
        assert!(!setup.may_withdraw());
        assert!(!setup.waits_to_be_taken(true));
    }

    /// The port case of the inbox sample: the doc reads, writes back the same JSON, and names
    /// its repository and its rows.
    #[test]
    fn the_sample_reads_and_writes_back() {
        let sample = repo_setup_sample();
        let setup: InboxDoc = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(serde_json::to_value(&setup).unwrap(), sample);
        assert_eq!(setup.validate(), Ok(()));
        let (repo, rows) = setup.repo_setup().unwrap();
        assert_eq!(repo.as_str(), "acme/demo");
        assert_eq!(rows.dev_server, None, "a null row sets nothing");
        assert_eq!(
            rows.checks.as_ref().map(Vec::len),
            Some(2),
            "{:?}",
            rows.checks
        );
    }

    #[test]
    fn a_repo_setup_doc_naming_no_repository_clearing_a_set_row_or_a_shell_sign_is_refused() {
        let mut sample = repo_setup_sample();
        sample["repo"] = json!("demo");
        let doc: InboxDoc = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(doc.validate(), Err(InboxDocError::Repo("demo".to_owned())));
        sample["repo"] = json!("acme/demo");
        sample["rows"]["cleared"] = json!(["install"]);
        let both: InboxDoc = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(
            both.validate(),
            Err(InboxDocError::Setup(
                crate::domain::repo_setup::SetupRefusal::SetAndCleared(
                    crate::domain::repo_setup::SetupRow::Install
                )
            ))
        );
        sample["rows"]["install"] = json!("npm ci && npm test");
        let refused = serde_json::from_value::<InboxDoc>(sample).unwrap_err();
        assert!(refused.to_string().contains("shell sign"), "{refused}");
    }

    /// Task 1's deferred minor: the cherry-pick rule's pattern must compile where the row is
    /// applied, so a doc whose pattern does not is refused with the dialect's reason.
    #[test]
    fn an_attachment_size_is_a_u64_like_the_asset_record() {
        let parsed: super::Attachment = serde_json::from_value(json!({"id": "a-1",
            "name": "x", "contentType": "text/plain", "sizeBytes": 4_294_967_296_u64}))
        .unwrap();
        assert_eq!(parsed.size_bytes, 4_294_967_296);
    }

    fn plan_answer(extra: &Value) -> InboxDoc {
        let mut doc: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-plan-answer.json"
        ))
        .unwrap();
        for (key, value) in extra.as_object().unwrap() {
            doc[key] = value.clone();
        }
        serde_json::from_value(doc).unwrap()
    }

    /// User-flow P2 Task 1: the sample reads and writes back, an Approve with one pick.
    #[test]
    fn the_plan_answer_sample_reads_and_writes_back() {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-plan-answer.json"
        ))
        .unwrap();
        let doc: InboxDoc = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(
            doc.question().map(QuestionId::as_str),
            Some("acme-demo-101-plan-1")
        );
        assert_eq!(doc.validate(), Ok(()));
        assert_eq!(serde_json::to_value(&doc).unwrap(), sample);
    }

    #[test]
    fn a_plan_answer_change_needs_text() {
        for text in [Value::Null, json!(""), json!("  ")] {
            assert_eq!(
                plan_answer(&json!({"verdict": "change", "text": text})).validate(),
                Err(InboxDocError::ChangeWithoutText),
                "{text}"
            );
        }
        assert_eq!(
            plan_answer(&json!({"verdict": "change", "text": "Put the button in the toolbar."}))
                .validate(),
            Ok(())
        );
        assert_eq!(
            plan_answer(&json!({"verdict": "stop", "text": null})).validate(),
            Ok(())
        );
    }

    /// Issue #94: only an Approve runs after another Item.
    #[test]
    fn a_plan_answer_runs_after_only_on_approve() {
        assert_eq!(
            plan_answer(&json!({"verdict": "approve", "runAfter": true})).validate(),
            Ok(())
        );
        assert_eq!(
            plan_answer(&json!({"verdict": "stop", "text": null, "runAfter": true})).validate(),
            Err(InboxDocError::RunAfterWithoutApprove)
        );
        assert_eq!(
            plan_answer(&json!({"verdict": "change", "text": "Wait.", "runAfter": true}))
                .validate(),
            Err(InboxDocError::RunAfterWithoutApprove)
        );
    }

    #[test]
    fn a_plan_answer_may_be_withdrawn_until_taken() {
        let mut doc = plan_answer(&json!({}));
        assert!(doc.may_withdraw());
        assert!(doc.waits_to_be_taken(false));
        doc.take(&Timestamp::new("2026-10-28T09:40:00Z").unwrap(), None);
        assert!(!doc.may_withdraw());
        assert!(!doc.waits_to_be_taken(false));
    }

    /// User-flow P2 Task 1: an approval's Always names the entry; an approval without it (an
    /// older one, or Allow once) reads and writes no key.
    #[test]
    fn an_approval_carries_the_entry_always_allowed() {
        let mut approval: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-approval.json"
        ))
        .unwrap();
        let once: InboxDoc = serde_json::from_value(approval.clone()).unwrap();
        assert_eq!(serde_json::to_value(&once).unwrap(), approval);
        approval["always"] = json!("npm run e2e:smoke");
        let always: InboxDoc = serde_json::from_value(approval.clone()).unwrap();
        assert!(
            matches!(&always, InboxDoc::Approval { always: Some(entry), .. } if entry == "npm run e2e:smoke")
        );
        assert_eq!(serde_json::to_value(&always).unwrap(), approval);
    }
}
