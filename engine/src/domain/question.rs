//! The Question: something Jarvis asks the user.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::flow::FlowChange;
use super::host::HostName;
use super::ids::{AssetId, BatchId, FlowId, InboxId, ItemId, QuestionId, RepoName, Timestamp};
use super::inbox::Attachment;
use super::lane_approval::LaneFacts;
use super::plan_card::PlanCard;
use super::pr_facts::CheckCounts;
use super::pr_facts::MergeMethod;
use super::quick_read::QuickRead;
use super::review::Severity;
use super::review_card::{PrSize, ReviewAnswer, ReviewAnswerWord, UnsentReview};
use super::routing::{Risk, Size, Tier};
use super::setup_card::SetupCard;

/// The environment a manual-QA plan runs against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QaEnv {
    /// Where the change runs.
    pub url: String,
    /// The commit under test.
    pub sha: String,
    /// The account to sign in with.
    pub login: String,
}

/// A QA test's verdict kept from an earlier round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum QaVerdict {
    /// The test passed.
    Pass,
    /// The test failed.
    Fail,
}

/// Where a kept PASS was given (issue #95): the QA round and the commit its tester passed it
/// on. A later round keeps it with its first round and commit while no fix since can change it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QaKept {
    /// The round the test passed in, from 1.
    pub round: u32,
    /// The commit it passed on.
    pub sha: String,
}

/// One hand test of a `qa` question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QaTest {
    /// `QA<k>`.
    pub id: String,
    /// The issue criterion it covers, such as `A1` or `Edge`.
    pub criterion: String,
    /// The role that runs it.
    pub role: String,
    /// What it checks.
    pub title: String,
    /// What to do.
    pub steps: Vec<String>,
    /// What should happen.
    pub expected: String,
    /// The verdict kept from an earlier round; `null` while untested.
    pub result: Option<QaVerdict>,
    /// A kept PASS's round and commit (issue #95): the engine sets it on a test whose `result`
    /// is the PASS an earlier round gave. Absent on a test to run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kept: Option<QaKept>,
    /// Why a later round asks this test (again) (issue #95): the QA author's one sentence, what
    /// in the change since the earlier round it checks. Absent in round 1 and on a kept PASS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub why: Option<String>,
    /// What the automated QA run found for this test (issue #67): the card pre-fills it, and the
    /// user confirms or changes it. Absent until a run came back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub automated: Option<QaRunResult>,
    /// Who runs it (issue #139): [`QaBy::Person`] for a test the automated QA run cannot do (a
    /// command other than `npx` or `node`, a file of the worktree), which the run skips and the
    /// card shows as one a person runs from the start. Absent: the run may drive it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<QaBy>,
}

/// Who runs a QA test when not the automated QA run (issue #139): the QA author's `"by"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum QaBy {
    /// A person runs it by hand: the automated run cannot.
    Person,
}

/// Where the automated QA run of a `qa` Question stands (issue #67): pressed and running (or held
/// by the pause or the usage hold), back with each test's result on its test, or failed. The
/// run never answers the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum QaRun {
    /// The run was asked at `at` and has not come back.
    Running {
        /// When the user pressed Run automated QA: the run's key, so a late result of an
        /// earlier run changes nothing.
        at: Timestamp,
    },
    /// The run asked at `at` came back; each test holds its result.
    Done {
        /// When the run was asked.
        at: Timestamp,
    },
    /// The run asked at `at` could not start or failed: why, in a few words. The hand path stays.
    Failed {
        /// When the run was asked.
        at: Timestamp,
        /// Why.
        reason: String,
    },
}

impl QaRun {
    /// When the run was asked.
    #[must_use]
    pub fn at(&self) -> &Timestamp {
        match self {
            Self::Running { at } | Self::Done { at } | Self::Failed { at, .. } => at,
        }
    }
}

/// What the automated QA run found for one test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QaRunResult {
    /// Passed, failed, or could not run.
    pub verdict: QaRunVerdict,
    /// One line of what the browser showed.
    pub evidence: String,
    /// The test's screenshot in the asset store; absent when the run saved none Jarvis could read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub screenshot: Option<Attachment>,
}

/// An automated QA run's verdict on one test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum QaRunVerdict {
    /// What the test expects happened.
    Passed,
    /// It did not.
    Failed,
    /// The test could not run (no browser, the address not reachable, a step it could not do).
    Blocked,
}

/// Which usage window a Usage card asks about, in the words the HUD's bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum WindowSpan {
    /// The seven-day window: the week.
    #[serde(rename = "7 days")]
    #[ts(rename = "7 days")]
    Week,
    /// The five-hour window.
    #[serde(rename = "5 hours")]
    #[ts(rename = "5 hours")]
    FiveHours,
}

/// What a Usage card shows of the window it asks about (board 5.13): its span and the whole
/// percent used, so the HUD draws the bar without reading the card's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WindowFacts {
    /// The window.
    pub span: WindowSpan,
    /// The percent of it used, whole.
    pub percent: u8,
}

/// What the MERGE? card shows of the PR it asks to merge (user-flow spec §5.6, board 6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeFacts {
    /// The PR number.
    pub pr: u32,
    /// The PR's web URL.
    pub url: String,
    /// The head's first 12 characters: the head the card asks on.
    pub head: String,
    /// The merge method: `squash`, `merge` or `rebase`.
    pub method: MergeMethod,
    /// The files the PR changes.
    pub files: u32,
    /// The lines it adds.
    pub additions: u32,
    /// The lines it deletes.
    pub deletions: u32,
    /// The head's passed checks; 0 when none ran.
    pub checks: u32,
    /// The people (not the user) who approved the head.
    pub approved_by: Vec<String>,
    /// No review decision, no approval on the head, nobody awaited: the user is the only check.
    pub only_check: bool,
    /// Where the Item's manual QA stands (Ruling 2-R22); absent when the Item has no QA plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub qa: Option<QaFacts>,
}

/// Where an Item's manual QA stands, as the MERGE? card shows it (Ruling 2-R22): the merge does
/// not wait for QA, so the card may be asked while it is open or after it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QaFacts {
    /// What came of the newest plan.
    pub state: QaState,
    /// The newest plan's round: the count of the Item's `qa` Questions.
    pub round: u32,
}

/// What came of an Item's newest manual-QA plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum QaState {
    /// No answer was relayed to it yet.
    Open,
    /// Its relayed answer has a `QA<k> FAIL` line.
    Failed,
    /// Its relayed answer has no `FAIL` line.
    Passed,
}

/// What the clean-up card shows of a worktree that holds work that is not pushed (user-flow
/// spec §5.6, board 6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CleanUpFacts {
    /// The Worker, `gh-<n>`.
    pub worker: String,
    /// The worktree folder, as its host names it. When the folder is already gone, it names
    /// the folder that was: the work then lives on the branch `worktree-<worker>` only.
    pub worktree: String,
    /// The changed and untracked files, at most 50.
    pub files: Vec<CleanUpFile>,
    /// The files beyond the 50.
    pub more: u32,
    /// The commits past the PR's pushed head.
    pub commits: u32,
}

/// What a dispute card shows (issue #31, `dispute-<item id>-<k>`): the review finding the Worker
/// disputes, as the review found it, and the Worker's reason with its evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DisputeFacts {
    /// The finding's severity.
    pub severity: Severity,
    /// Its place: `<path>:<line>`, or the path alone.
    pub place: String,
    /// What the reviewer says is wrong.
    pub finding: String,
    /// The reviewers that found it.
    pub reviewers: Vec<String>,
    /// The Worker's reason, with its evidence.
    pub reason: String,
    /// The reviewed commit (12 characters).
    pub sha: String,
}

/// One file of a worktree that is not pushed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CleanUpFile {
    /// The path in the worktree; a renamed file's new path.
    pub path: String,
    /// What happened to it.
    pub change: FileChange,
    /// The lines added and deleted; `null` for a binary file or a count that did not read.
    pub lines: Option<u32>,
}

/// What happened to one file of a worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum FileChange {
    /// A file git does not track.
    New,
    /// A changed file.
    Changed,
    /// A deleted file.
    Deleted,
    /// A renamed file.
    Renamed,
}

/// One row of a start card (board 4.4): an Item, how it would start, and where.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of one row on the wire, each its own optional field, not states of one machine"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StartRow {
    /// The Item.
    pub item: ItemId,
    /// Its title.
    pub title: String,
    /// Its flow: the user's pick, else the proposal (`flow::propose`; none yet: `feature`).
    pub flow: FlowId,
    /// The flows its chip offers, each id with its name: the repository's flows.
    pub flows: Vec<(FlowId, String)>,
    /// The Tier it starts on; `null` while it is not rated.
    pub tier: Option<Tier>,
    /// The machine it starts on; `null` when none holds its clone yet.
    pub host: Option<HostName>,
    /// Its rating's size; `null` while it is not rated.
    pub size: Option<Size>,
    /// Its rating's risk; `null` while it is not rated.
    pub risk: Option<Risk>,
    /// Its rating asks a Question first.
    pub question_first: bool,
    /// The name of the other open batch the Item is in (§10 rule 8): listed, not counted.
    pub in_batch: Option<String>,
    /// The PR the batch follows for the Item (an in-review PR Jarvis did not start): Start
    /// lets the app act on it, and nothing starts; `null` for an Item Jarvis starts.
    pub follows: Option<u32>,
    /// Start lets the Item go on, and starts no Worker (Ruling R37): a `resume` Item (a
    /// hand-moved In Progress card), whose Worker starts on the user's message to it, and a
    /// `cherry-pick` Item with no PR, whose Worker starts on its `retry`. Its `startsNow` is
    /// always `false`.
    #[serde(default)]
    pub resumes: bool,
    /// The dispatch's answer for the row if the user pressed Start now (Ruling R22): a free
    /// place in its batch and on its machine (counted on the whole workspace, P3 Task 7), its
    /// machine up, the workspace not paused, no Question first, no usage-window hold, its start
    /// not already in flight. It counts every row of the card as kept (a row left out would
    /// free a place). Always `false` for a followed PR and a row in another batch.
    pub starts_now: bool,
    /// Why the row waits when it does not start now (Ruling R34), as the dispatch holds it:
    /// absent when it starts now, and for a row that waits on something else (a Question first,
    /// a port, a followed PR).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub waits: Option<StartWait>,
    /// For a `usage` wait, the threshold of the usage rule that holds the row (Task 7b M1): the
    /// hold rule's `holdAbove`, or the ask rule's `askAbove` for its Usage card; absent while the
    /// probe reads the usage, and for any other wait. The HUD's footer says it, never guesses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub usage_above: Option<u8>,
    /// Who has the Item's issue when the user is not among them (issue #12): another person's
    /// issue, whose claim asks before it adds the user. Absent when the user has it, or nobody
    /// does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub assigned_to: Vec<String>,
    /// A review item's row on the Reviews start card (Review desk Task 6a): Start reads its PR,
    /// it starts no Worker, so the HUD counts it as a read. Absent on every other row.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub review: bool,
    /// How Start reads a review row's PR (board R.2's Read column), counted by the same rule as
    /// the card's note (`review_start::read_of`), so the column and the counts never disagree.
    /// Absent on every other row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub read: Option<StartRead>,
    /// A review row no answered card listed in its request round (`review_start::is_new`): a new
    /// PR or the author's new request, which board R.2's head counts. Absent on every other row.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub new_row: bool,
}

/// How Start reads a review row's PR: a new quick read, a read by rule from the change facts
/// with no model call, or the read already stored at its head, kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum StartRead {
    /// A quick read runs after Start.
    New,
    /// Read by rule at Start (`quick_read::by_rule`).
    ByRule,
    /// The read of its head is kept (`quick_read::kept`).
    Kept,
}

/// The repositories of a Reviews start card's rows whose Send review step or Merge step is
/// Automatic now (board R.2's banner): Start approves the fast lane by itself only in
/// `approves_in`, and the bot PRs the user approves merge by their Merge step in `merges_in`,
/// whatever Send review says there. A field, not words in the note, so Start reads it back for
/// each row's `automatic` and the HUD draws it as its own line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct StartAutomatic {
    /// The repositories whose fast lane Start approves by itself.
    pub approves_in: Vec<RepoName>,
    /// The repositories whose Merge step is Automatic: the bot PRs approved there merge by it.
    pub merges_in: Vec<RepoName>,
}

/// Why a start waits (Ruling R34, R43): a start card's row that does not start now
/// (`StartRow.waits`), an Item's hold (`ItemView.waits`) and a line of "What holds work now"
/// (`HoldLine.wait`). The HUD says each in its own words: board 0.1's HELD reason (NO FREE
/// MACHINE for `agent` and `machineDown`, USAGE, PAUSED, SETUP, AGENTS OFF, TWO ACCOUNTS,
/// CLONING, CLONE FAILED, OTHER PERSON, DISK FULL for `disk`, LOW MEMORY for `memory`, BUILD
/// PLACE for `buildPlace`, MODEL PLACE for `callPlace`) and the start card's footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum StartWait {
    /// No free agent place on its machine (`HostSettings.agentsAtOnce`, the one limit). A row
    /// an older engine stored with `batch` (a batch's own limit, gone in issue #35) reads as it.
    #[serde(alias = "batch")]
    Agent,
    /// A usage rule holds it (D16): the Usage card asks, or starts wait above `holdAbove`.
    Usage,
    /// The workspace is paused.
    Paused,
    /// Its machine is down.
    MachineDown,
    /// Its repository's Setup is not confirmed (user-flow spec §10 rule 2).
    Setup,
    /// Its machine is not ticked: agents may not run there (user-flow P5, D4).
    Unticked,
    /// Two ticked machines are signed in to GitHub as different accounts (P5-C7).
    OtherAccount,
    /// Its repository's clone is being made on the machine its Tie starts it on (D10, D11;
    /// final review I2).
    Cloning,
    /// Its repository's clone failed on that machine and waits for Try again (P5-R39).
    CloneFailed,
    /// Its open work is other people's (issue #30): an In Review Item with no open PR that
    /// closes it, assigned to others only, waits on them.
    Person,
    /// Its machine's free disk is under the floor (bounded resources): the HUD's DISK FULL.
    /// New work waits; running work goes on.
    Disk,
    /// Its machine's free memory is under the floor, or its memory pressure is high: the HUD's
    /// LOW MEMORY. New work waits; running work goes on.
    Memory,
    /// Every build place of its machine is in use (bounded resources,
    /// `HostSettings.buildsAtOnce`: checks, own commands, automated QA runs and busy Workers):
    /// the HUD's BUILD PLACE. The build waits; running work goes on.
    BuildPlace,
    /// Every model place of its machine is in use (bounded resources,
    /// `HostSettings.callsAtOnce`: one-shot model calls): the HUD's MODEL PLACE. The call waits.
    CallPlace,
}

/// Something Jarvis asks the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Question {
    /// Pick one of the options.
    Choice {
        /// The Item it is about; `null` for a repository or Run question.
        item: Option<ItemId>,
        /// The repository, only on a question without an Item (`""` for a Run question).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        repo: Option<String>,
        /// The question text.
        question: String,
        /// The option Jarvis recommends: one of `options`, word for word (a card asked
        /// before issue #25 may hold a text that only starts with one).
        recommended: Option<String>,
        /// What shows it: a file and line, a comment, a parent decision, a fact read.
        evidence: String,
        /// Why Jarvis recommends that option, in one sentence (issue #25); absent with no
        /// recommendation and on a card asked before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        why: Option<String>,
        /// The options.
        options: Vec<String>,
        /// A Brainstorm approaches card's notes (Ruling R19 of P4): `notes[i]` is the note of
        /// `options[i]` (an empty string: no note), `notes.len() == options.len()`; absent on
        /// every other `choice`. `options`, `recommended` and the answer hold the names only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        notes: Option<Vec<String>>,
        /// A draft text, when the answer posts one.
        draft: Option<String>,
        /// The MERGE? card's facts (`merge-<item id>-<head12>`, user-flow spec §5.6), so the
        /// HUD draws its four lines; absent on any other `choice` and on a card an older
        /// engine asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        merge: Option<MergeFacts>,
        /// The clean-up card's facts (`clean-up-<item id>`, user-flow spec §5.6): the
        /// worktree and the files that are not pushed; absent on any other `choice` and on a
        /// card an older engine asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        clean_up: Option<CleanUpFacts>,
        /// The setup card's rows (`setup-<owner>--<name>`, user-flow spec §5.3, board 3.5):
        /// the repository, each row's value and where it comes from; absent on any other
        /// `choice` and on a card an older engine asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        setup: Option<SetupCard>,
        /// The design pick's round, from 1 (`design::pick_choice`, issue #3): each `Revise:`
        /// answer starts the design Agent again, whose proposals ask the pick of the next
        /// round; absent on any other `choice` and on a pick an older engine asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        round: Option<u32>,
        /// A dispute card's facts (`dispute-<item id>-<k>`, issue #31): the review finding the
        /// Worker disputes and its reason; absent on any other `choice`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        dispute: Option<DisputeFacts>,
        /// The one link its options share (issue #26): the design pick's Design artifact,
        /// whose artboards the options name (`design::pick_choice`); the HUD shows it once,
        /// above the options. Absent on any other `choice` and on a pick an older engine asked
        /// (one `<title> <url>` option per proposal).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        link: Option<String>,
        /// The confirm card of APPROVE n's facts (`<batch>-approve-<k>`, the Review desk's
        /// design §5.5, `lane_approval`): the PRs it approves and what a Confirm sends; absent
        /// on any other `choice`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        lane: Option<LaneFacts>,
        /// When it was asked; an answer quotes it.
        asked_at: Timestamp,
    },
    /// Yes or no, often with a draft comment.
    Confirm {
        /// The Item it is about; `null` for a repository or Run question.
        item: Option<ItemId>,
        /// The repository, only on a question without an Item (`""` for a Run question).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        repo: Option<String>,
        /// The question text.
        question: String,
        /// The option Jarvis recommends: one of `options`, word for word.
        recommended: Option<String>,
        /// What shows it, or what the question is about.
        evidence: String,
        /// Why Jarvis recommends that option, in one sentence (issue #25); absent with no
        /// recommendation and on a card asked before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        why: Option<String>,
        /// The options.
        options: Vec<String>,
        /// The comment the answer would post.
        draft: Option<String>,
        /// The app's engine only (Plan 3B, Ruling 3B-P4): the Items a gate (`run-<k>`) lists,
        /// the `todo` Items and the followed PRs' Items its Yes admits; an answer's `leftOut`
        /// names the ones to keep out. Absent on any other `confirm`, and on a gate an older
        /// engine asked, whose Yes admits every Item.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        items: Option<Vec<ItemId>>,
        /// The window a Usage card (`usage-<item id>-<k>`, board 5.13) asks about, for the
        /// HUD's bar. Absent on any other `confirm`, and on a card an older engine asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        window: Option<WindowFacts>,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// A free-text answer.
    Text {
        /// The Item it is about; `null` for a repository or Run question.
        item: Option<ItemId>,
        /// The repository, only on a question without an Item (`""` for a Run question).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        repo: Option<String>,
        /// The question text.
        question: String,
        /// A suggested answer.
        recommended: Option<String>,
        /// Why it is asked.
        evidence: String,
        /// Always empty.
        options: Vec<String>,
        /// Always `null`.
        draft: Option<String>,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// A worker's tool call waits for the user's Allow or Deny.
    Permission {
        /// The Item it is about; `null` for a repository or Run question.
        item: Option<ItemId>,
        /// The repository, only on a question without an Item (`""` for a Run question).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        repo: Option<String>,
        /// The worker, `gh-<n>`.
        agent: String,
        /// The Worker's current job id, which names one session (Ruling 2B-U8: an Allow's
        /// copy and its stopped original share the name). The engine writes it; without it (a
        /// Question from before the field) the HUD uses the name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        agent_id: Option<String>,
        /// The kind of call, such as `Bash`, `Edit`, `Read`, `WebFetch` (Ruling R11).
        tool: String,
        /// The exact command; for another kind its bare target: the absolute path, the URL,
        /// empty for a web search (Ruling R11).
        command: String,
        /// The worker's working directory.
        cwd: String,
        /// The call's own description.
        reason: Option<String>,
        /// A directory outside the worktree the call needs.
        add_dir: Option<String>,
        /// The allow rules Allow passes to the resumed session, such as `Bash(npm test)`,
        /// joined for display; `null` for a call no rule clears (fact F1: a write command with
        /// a glob; the same call held again after an Allow), whose Allow resumes the agent in
        /// safe auto until its next step (D12).
        rule: Option<String>,
        /// The text the "Always allow in this repository" field starts with, the whole
        /// command; `null` when this kind of call has no Always.
        always: Option<String>,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// The Plan card (user-flow spec §5.5, board 5.2): the Item's Work plan waits for the
    /// user's Approve, Change or Stop (a `planAnswer` doc) before any edit.
    Plan {
        /// The Item it is about; `null` for a repository or Run question.
        item: Option<ItemId>,
        /// The repository, only on a question without an Item (`""` for a Run question).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        repo: Option<String>,
        /// What the card shows.
        card: PlanCard,
        /// When it was asked; an answer quotes it.
        asked_at: Timestamp,
    },
    /// A manual-QA plan for a person to run before the PR opens.
    Qa {
        /// The Item it is about; `null` for a repository or Run question.
        item: Option<ItemId>,
        /// The repository, only on a question without an Item (`""` for a Run question).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        repo: Option<String>,
        /// The plan's title, such as `Test the Export button: 5 tests`.
        question: String,
        /// Always `null`.
        recommended: Option<String>,
        /// What the plan covers.
        evidence: String,
        /// Always empty.
        options: Vec<String>,
        /// Always `null`.
        draft: Option<String>,
        /// Where the change runs.
        env: QaEnv,
        /// The round of testing, from 1.
        round: u32,
        /// The tests.
        tests: Vec<QaTest>,
        /// The automated QA run, once the user pressed Run automated QA (issue #67).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        automated: Option<QaRun>,
        /// Whether the QA server is ready (issue #84, `qa_ready`): its readiness check, while
        /// the repository's Setup names one and the card has an address.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        ready: Option<super::qa_ready::QaReady>,
        /// How the plan is served (issue #85, `qa_preview`): the QA author's mode (dev or
        /// production preview), its instances and why, and the serve's state; absent when the
        /// author named none (the dev server, as before).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        serve: Option<super::qa_preview::QaServe>,
        /// The decision on the change's QA and its reason (issue #77, `qa_need`), such as
        /// `Full QA: a UI file changed: <path>`; absent when the QA author's plan decided. The
        /// card offers Skip QA beside it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        qa_decision: Option<String>,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// A start card (board 4.4): Start or Not now for a batch's rows, or one loose Item's
    /// (`<item>-start-<k>`); the answer's `leftOut` and `rows` say which rows start, and how.
    Start {
        /// The batch it is of; `null` for a loose Item's.
        batch: Option<BatchId>,
        /// The loose Item it is of; `null` for a batch's.
        item: Option<ItemId>,
        /// One row per Item it would start.
        rows: Vec<StartRow>,
        /// A line under the rows, such as how near a usage rule the week is.
        note: Option<String>,
        /// On the Reviews start card, the repositories whose Send review or Merge step is
        /// Automatic now; absent on any other card and when neither is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        automatic: Option<StartAutomatic>,
        /// On the Reviews start card, when the batch's newest Start was pressed: board R.2's
        /// "since HH:MM". Absent before the first Start and on any other card.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        since: Option<Timestamp>,
        /// When it was asked; an answer quotes it.
        asked_at: Timestamp,
    },
    /// The issue Jarvis drafted from a request's words (board 4.2), or for a taken-over PR
    /// (the Review desk, Task 18c): Create and continue, or Continue without an issue (an
    /// `issueDraft` doc, which names its `request`).
    Draft {
        /// The taken-over review item it is of; `null` for a request's draft, which has no
        /// Item yet.
        item: Option<ItemId>,
        /// The `request` doc it drafts from; for a taken-over review item `take-over-<item>`,
        /// which no doc has, named so the `issueDraft` doc that answers it finds it.
        request: InboxId,
        /// The repository the issue would be in.
        repo: String,
        /// The drafted title.
        title: String,
        /// The drafted body.
        body: String,
        /// The drafted "Done when" lines.
        done_when: Vec<String>,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// A Research Item's REPORT card (user-flow P4, board 5.6, `domain::research`): Make issues
    /// (the answer's `ticked` next steps), Post as a comment (only with an issue), or Done (the
    /// Item ends). Make issues and Post as a comment ask it again, same id, once their write
    /// has a result (Ruling R23 of P4). No free answer and no clarify (R17).
    Report {
        /// The Item it is about.
        item: Option<ItemId>,
        /// The question the research answers.
        question: String,
        /// What it found.
        findings: Vec<String>,
        /// The evidence: files, commands, links.
        evidence: Vec<String>,
        /// The next steps it proposes.
        next: Vec<String>,
        /// The report as the engine posts it (the Markdown body with the engine's marker line):
        /// what the card shows before the Yes and what Copy copies (R18).
        text: String,
        /// Parallel to `next`: the number of the issue made from that step, else `null`.
        #[ts(type = "Array<number | null>")]
        made: Vec<Option<u64>>,
        /// Whether the report is on the Item's issue.
        posted: bool,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// A Brainstorm Item's DESIGN card (user-flow P4, board 5.7, `domain::brainstorm`): an
    /// answer equal to one string of `next` approves the design and starts that step; any other
    /// text that is not empty is a change, sent back to the session (Ruling R15 of P4).
    /// `Approve`, an empty answer and a clarify are refused (R15, R17).
    Design {
        /// The Item it is about.
        item: Option<ItemId>,
        /// The design's fields, each a name and its text (Goal, Approach, Parts, Not doing,
        /// Open points); Parts holds one entry per line.
        fields: Vec<(String, String)>,
        /// About how many words it holds.
        words: u16,
        /// The next steps an approval starts, the engine's: `Make issues` (one issue per entry
        /// of Parts) and `Start a Feature flow` (a new loose Item on Feature).
        next: Vec<String>,
        /// Parallel to the Parts entries: the number of the issue made from that part, else
        /// `null` (Ruling R27). Once one is set, only `Make issues` (the rest) is taken.
        #[ts(type = "Array<number | null>")]
        made: Vec<Option<u64>>,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// The repository's flow file card (user-flow P4, board 3.8): a found or changed
    /// `.jarvis/flows.json`, never applied by itself; `Use it`, `Not now`, `Show all` the first
    /// time, `Accept`, `Keep my version` after a change.
    #[serde(rename = "flowFile")]
    #[ts(rename = "flowFile")]
    FlowFile {
        /// Always `null`: the card is a repository's.
        item: Option<ItemId>,
        /// The repository.
        repo: String,
        /// The file's git blob.
        blob: String,
        /// What it changes.
        changes: Vec<FlowChange>,
        /// Each command and text it brings that runs (named before the Yes).
        new_commands: Vec<String>,
        /// Each flow of the file left out, with why: its id is a local flow's of another kind
        /// (Ruling R32), "<name> in the file has the id of your flow <name>, with another kind".
        left_out: Vec<String>,
        /// Whether it is the first file the repository offers.
        first: bool,
        /// When it was asked.
        asked_at: Timestamp,
    },
    /// A review item's Review card (the Review desk, design §5.6; `domain::review_card`): one
    /// card per PR at one head (`review-<item>-<head12>`), answered by a `reviewAnswer` doc.
    /// Built once at its ask: a newer fact asks a new card, never an edit of this one.
    Review {
        /// The review item.
        item: ItemId,
        /// The PR's repository.
        repo: RepoName,
        /// The full oid of the head the card is of: a send goes at it.
        head: String,
        /// The PR's author's login; a bot's ends in `[bot]`.
        author: String,
        /// How big the PR is.
        size: PrSize,
        /// The head's checks.
        checks: CheckCounts,
        /// The quick read of the head; a failed one says why.
        read: Option<QuickRead>,
        /// What the user may answer: approve, request changes, comment, and take over on a
        /// trusted bot's PR only.
        #[ts(as = "Vec<ReviewAnswerWord>")]
        answers: Vec<ReviewAnswer>,
        /// The answer the quick read proposes; none for a failed read or no proposal.
        #[ts(as = "Option<ReviewAnswerWord>")]
        proposed: Option<ReviewAnswer>,
        /// The text of a send of the user's that was not sent: the card starts from it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        unsent: Option<UnsentReview>,
        /// When it was asked.
        asked_at: Timestamp,
    },
}

/// A `confirm`'s Yes.
pub(crate) const YES: &str = "Yes";

/// A `confirm`'s No.
const NO: &str = "No";

/// What an answer to a `confirm` reads as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum YesNo {
    /// [`YES`].
    Yes,
    /// [`NO`].
    No,
}

impl YesNo {
    /// What `answer` reads as: trimmed, in any case (Ruling B-F5); none for any other text.
    #[must_use]
    pub(crate) fn read(answer: &str) -> Option<Self> {
        let answer = answer.trim();
        if answer.eq_ignore_ascii_case(YES) {
            Some(Self::Yes)
        } else if answer.eq_ignore_ascii_case(NO) {
            Some(Self::No)
        } else {
            None
        }
    }

    /// What a `confirm` offers.
    #[must_use]
    pub(crate) fn options() -> Vec<String> {
        vec![YES.to_owned(), NO.to_owned()]
    }

    /// This answer recommended, for the reason `why` (one sentence, issue #25).
    #[must_use]
    pub(crate) fn because(self, why: &str) -> Recommendation {
        Recommendation {
            answer: self,
            why: why.to_owned(),
        }
    }

    /// The option's word: [`YES`] or [`NO`].
    fn word(self) -> &'static str {
        match self {
            Self::Yes => YES,
            Self::No => NO,
        }
    }
}

/// The answer a yes/no `confirm` recommends, and why (issue #25): every [`Question::yes_no`]
/// names one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recommendation {
    /// The recommended answer.
    answer: YesNo,
    /// Why, in one sentence.
    why: String,
}

impl Question {
    /// The `confirm` of Item `item`, Yes or No, recommending `recommendation`'s answer for its
    /// reason, asked at `now`.
    #[must_use]
    pub(crate) fn yes_no(
        item: &ItemId,
        question: String,
        evidence: String,
        draft: Option<String>,
        recommendation: Recommendation,
        now: &Timestamp,
    ) -> Self {
        Self::Confirm {
            item: Some(item.clone()),
            repo: None,
            question,
            recommended: Some(recommendation.answer.word().to_owned()),
            evidence,
            why: Some(recommendation.why),
            options: YesNo::options(),
            draft,
            items: None,
            window: None,
            asked_at: now.clone(),
        }
    }

    /// The Item the question is about; `None` for a repository or Run question.
    #[must_use]
    pub fn item(&self) -> Option<&ItemId> {
        match self {
            Self::Choice { item, .. }
            | Self::Confirm { item, .. }
            | Self::Text { item, .. }
            | Self::Permission { item, .. }
            | Self::Plan { item, .. }
            | Self::Qa { item, .. }
            | Self::Start { item, .. }
            | Self::Draft { item, .. }
            | Self::Report { item, .. }
            | Self::Design { item, .. }
            | Self::FlowFile { item, .. } => item.as_ref(),
            Self::Review { item, .. } => Some(item),
        }
    }

    /// Whether the question names the asset `id`: an automated QA run's screenshot of one of a
    /// `qa` card's tests. The store keeps such an asset ([`crate::store::Store::collect_assets`]).
    #[must_use]
    pub(crate) fn names_asset(&self, id: &AssetId) -> bool {
        let Self::Qa { tests, .. } = self else {
            return false;
        };
        tests.iter().any(|test| {
            test.automated
                .as_ref()
                .and_then(|run| run.screenshot.as_ref())
                .is_some_and(|shot| &shot.id == id)
        })
    }

    /// The repository, only on a question without an Item (`""` for a Run question).
    #[must_use]
    pub(crate) fn repo(&self) -> Option<&str> {
        match self {
            Self::Choice { repo, .. }
            | Self::Confirm { repo, .. }
            | Self::Text { repo, .. }
            | Self::Permission { repo, .. }
            | Self::Plan { repo, .. }
            | Self::Qa { repo, .. } => repo.as_deref(),
            Self::Draft { repo, .. } | Self::FlowFile { repo, .. } => Some(repo),
            Self::Start { .. }
            | Self::Report { .. }
            | Self::Design { .. }
            | Self::Review { .. } => None,
        }
    }

    /// When the question was asked; an answer quotes it as `questionAskedAt`.
    #[must_use]
    pub(crate) fn asked_at(&self) -> &Timestamp {
        match self {
            Self::Choice { asked_at, .. }
            | Self::Confirm { asked_at, .. }
            | Self::Text { asked_at, .. }
            | Self::Permission { asked_at, .. }
            | Self::Plan { asked_at, .. }
            | Self::Qa { asked_at, .. }
            | Self::Start { asked_at, .. }
            | Self::Draft { asked_at, .. }
            | Self::Report { asked_at, .. }
            | Self::Design { asked_at, .. }
            | Self::FlowFile { asked_at, .. }
            | Self::Review { asked_at, .. } => asked_at,
        }
    }

    /// What the question says: its text, for a `permission` its reason (else the tool and
    /// command), for a `plan` its card's title.
    #[must_use]
    pub(crate) fn text(&self) -> String {
        match self {
            Self::Choice { question, .. }
            | Self::Confirm { question, .. }
            | Self::Text { question, .. }
            | Self::Qa { question, .. }
            | Self::Report { question, .. } => question.clone(),
            Self::Plan { card, .. } => card.title.clone(),
            // §10 rule 8: a row in another batch is listed, not counted.
            Self::Start { rows, .. } => {
                match rows.iter().filter(|row| row.in_batch.is_none()).count() {
                    1 => "Start this Item?".to_owned(),
                    counted => format!("Start these {counted} Items?"),
                }
            }
            Self::Draft { title, .. } => format!("Create the issue \"{title}\"?"),
            Self::Design { .. } => "Approve this design?".to_owned(),
            Self::FlowFile { repo, .. } => format!("Use the flow file of {repo}?"),
            Self::Review { .. } => "Review this PR?".to_owned(),
            Self::Permission {
                reason: Some(reason),
                ..
            } => reason.clone(),
            Self::Permission { tool, command, .. } => format!("{tool}: {command}"),
        }
    }

    /// The same Question asked again at `now`: its `askedAt` is `now`, so an answer to the
    /// one before never answers it.
    pub(crate) fn ask_again(&mut self, now: &Timestamp) {
        match self {
            Self::Choice { asked_at, .. }
            | Self::Confirm { asked_at, .. }
            | Self::Text { asked_at, .. }
            | Self::Permission { asked_at, .. }
            | Self::Plan { asked_at, .. }
            | Self::Qa { asked_at, .. }
            | Self::Start { asked_at, .. }
            | Self::Draft { asked_at, .. }
            | Self::Report { asked_at, .. }
            | Self::Design { asked_at, .. }
            | Self::FlowFile { asked_at, .. }
            | Self::Review { asked_at, .. } => *asked_at = now.clone(),
        }
    }

    /// The options it offers; none for a `permission` or a `plan`.
    #[must_use]
    pub(crate) fn options(&self) -> &[String] {
        match self {
            Self::Choice { options, .. }
            | Self::Confirm { options, .. }
            | Self::Text { options, .. }
            | Self::Qa { options, .. } => options,
            Self::Permission { .. }
            | Self::Plan { .. }
            | Self::Start { .. }
            | Self::Draft { .. }
            | Self::Report { .. }
            | Self::Design { .. }
            | Self::FlowFile { .. }
            | Self::Review { .. } => &[],
        }
    }
}

/// The title of a question's notification:
/// - a `qa` question has no `title` field, so its `question` text is the title, without an Item prefix;
/// - any other question is `"<item title>: <question text>"`;
/// - a question without an Item (a repository or Run question), or whose Item is not in the
///   state, is its question text alone;
/// - the question text of a `permission` is its `reason`, else `"<tool>: <command>"`;
/// - an id the state does not hold is named as it is.
#[must_use]
pub(crate) fn question_title(state: &HudState, id: &QuestionId) -> String {
    let Some(question) = state.questions.get(id) else {
        return id.to_string();
    };
    if matches!(question, Question::Qa { .. }) {
        return question.text();
    }
    match question.item().and_then(|item| state.items.get(item)) {
        Some(item) => format!("{}: {}", item.title, question.text()),
        None => question.text(),
    }
}

#[cfg(test)]
mod yes_no {
    use super::YesNo;

    #[test]
    fn an_answer_reads_trimmed_in_any_case() {
        for (answer, read) in [
            ("Yes", Some(YesNo::Yes)),
            ("  YES \n", Some(YesNo::Yes)),
            ("no", Some(YesNo::No)),
            (" nO", Some(YesNo::No)),
            ("yes please", None),
            ("", None),
        ] {
            assert_eq!(YesNo::read(answer), read, "{answer:?}");
        }
    }
}

#[cfg(test)]
mod title {
    use super::question_title;
    use crate::domain::HudState;
    use crate::domain::ids::QuestionId;
    use serde_json::json;

    fn state(question: &serde_json::Value) -> HudState {
        serde_json::from_value(json!({
            "run": null,
            "items": {"acme-demo-101": item("Add the export button")},
            "questions": {"acme-demo-101-1": question}
        }))
        .unwrap()
    }

    fn item(title: &str) -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(include_str!(
            "../../../fixtures/samples/item.json"
        ))
        .map(|mut item| {
            item["title"] = json!(title);
            item
        })
        .unwrap()
    }

    /// A sample question, moved onto the state's one item.
    fn sample(file: &str) -> serde_json::Value {
        let text = match file {
            "qa" => include_str!("../../../fixtures/samples/question-qa.json"),
            "choice" => include_str!("../../../fixtures/samples/question-choice.json"),
            _ => include_str!("../../../fixtures/samples/question-permission.json"),
        };
        let mut question: serde_json::Value = serde_json::from_str(text).unwrap();
        question["item"] = json!("acme-demo-101");
        question
    }

    fn id() -> QuestionId {
        QuestionId::new("acme-demo-101-1").unwrap()
    }

    #[test]
    fn qa_uses_title() {
        let state = state(&sample("qa"));
        assert_eq!(
            question_title(&state, &id()),
            "Test the Export button: 5 tests"
        );
    }

    #[test]
    fn choice_uses_item_title_and_text() {
        let state = state(&sample("choice"));
        assert_eq!(
            question_title(&state, &id()),
            "Add the export button: Where does the Export button go?"
        );
    }

    #[test]
    fn question_of_a_missing_item_uses_the_text_alone() {
        let mut state = state(&sample("choice"));
        state.items.clear();
        assert_eq!(
            question_title(&state, &id()),
            "Where does the Export button go?"
        );
    }

    #[test]
    fn permission_names_its_reason() {
        let state = state(&sample("permission"));
        let title = question_title(&state, &id());
        assert_eq!(
            title,
            "Add the export button: Install the Playwright browsers and run the new e2e test"
        );
    }

    #[test]
    fn unknown_question_is_named_by_its_id() {
        let state = state(&sample("choice"));
        let other = QuestionId::new("run-1").unwrap();
        assert_eq!(question_title(&state, &other), "run-1");
    }

    #[test]
    fn question_without_an_item_uses_the_text_alone() {
        let mut question = sample("choice");
        question["item"] = serde_json::Value::Null;
        let state = state(&question);
        assert_eq!(
            question_title(&state, &id()),
            "Where does the Export button go?"
        );
    }
}

#[cfg(test)]
mod shapes {
    use super::{CleanUpFile, FileChange, QaFacts, QaState, Question, YesNo};
    use crate::domain::ItemId;
    use serde_json::{Value, json};

    fn round_trip(wire: &Value) -> Value {
        let question: Question = serde_json::from_value(wire.clone()).unwrap();
        serde_json::to_value(&question).unwrap()
    }

    #[test]
    fn run_question_has_null_item_and_empty_repo() {
        let wire = json!({"kind": "choice", "item": null, "repo": "", "question": "Which scope should the next run take?",
            "recommended": "Project acme/6", "evidence": "The run stopped with the board empty.",
            "options": ["Project acme/6", "Epic acme/demo#100"], "draft": null, "askedAt": "2026-10-28T09:30:00Z"});
        let question: Question = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(question.item(), None);
        assert_eq!(question.repo(), Some(""));
        assert_eq!(round_trip(&wire), wire);
    }

    #[test]
    fn repo_question_round_trips() {
        let wire = json!({"kind": "choice", "item": null, "repo": "acme/demo", "question": "Which reviewer for acme/demo?",
            "recommended": "reviewer-a", "evidence": "No CODEOWNERS file names one.",
            "options": ["reviewer-a", "me"], "draft": null, "askedAt": "2026-10-28T09:30:00Z"});
        let question: Question = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(question.item(), None);
        assert_eq!(question.repo(), Some("acme/demo"));
        assert_eq!(round_trip(&wire), wire);
    }

    /// Plan 3B (Ruling 3B-P4): a gate lists the Items its Yes admits; any other `confirm`
    /// writes no `items`.
    #[test]
    fn the_gate_sample_lists_its_items_and_another_confirm_writes_none() {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-confirm-gate.json"
        ))
        .unwrap();
        let gate: Question = serde_json::from_value(sample.clone()).unwrap();
        let Question::Confirm { items, .. } = &gate else {
            panic!("{gate:?}");
        };
        assert_eq!(
            items
                .as_ref()
                .map(|items| items.iter().map(ItemId::as_str).collect::<Vec<_>>()),
            Some(vec!["acme-demo-102", "acme-demo-104"])
        );
        assert_eq!(round_trip(&sample), sample);

        let other: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-confirm.json"
        ))
        .unwrap();
        let confirm: Question = serde_json::from_value(other).unwrap();
        assert!(matches!(&confirm, Question::Confirm { items: None, .. }));
        assert!(
            serde_json::to_value(&confirm)
                .unwrap()
                .get("items")
                .is_none()
        );
    }

    /// Task 12: a `choice` stored before the MERGE? and clean-up facts reads, with neither block.
    #[test]
    fn a_stored_choice_without_the_blocks_reads() {
        let stored: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice.json"
        ))
        .unwrap();
        let question: Question = serde_json::from_value(stored).unwrap();
        assert!(
            matches!(
                &question,
                Question::Choice {
                    merge: None,
                    clean_up: None,
                    ..
                }
            ),
            "{question:?}"
        );
    }

    /// Issue #25: a `choice` and a `confirm` say why Jarvis recommends its option; a card asked
    /// before the `why` reads with none and writes no key.
    #[test]
    fn a_choice_and_a_confirm_carry_why_and_an_older_card_reads_without_it() {
        for text in [
            include_str!("../../../fixtures/samples/question-choice.json"),
            include_str!("../../../fixtures/samples/question-confirm.json"),
        ] {
            let sample: Value = serde_json::from_str(text).unwrap();
            assert!(sample["why"].as_str().is_some_and(|why| !why.is_empty()));
            assert_eq!(round_trip(&sample), sample);
            let mut older = sample.clone();
            older.as_object_mut().unwrap().remove("why");
            let question: Question = serde_json::from_value(older.clone()).unwrap();
            assert!(
                matches!(
                    &question,
                    Question::Choice { why: None, .. } | Question::Confirm { why: None, .. }
                ),
                "{question:?}"
            );
            assert_eq!(round_trip(&older), older);
        }
    }

    /// Issue #25: a `confirm` made by [`Question::yes_no`] names its recommended option and
    /// why.
    #[test]
    fn a_yes_no_confirm_names_its_recommended_option_and_why() {
        let item = ItemId::new("acme-demo-101").unwrap();
        let confirm = Question::yes_no(
            &item,
            "Close umbrella #7?".to_owned(),
            "every child is closed".to_owned(),
            None,
            YesNo::Yes.because("Its work is done."),
            &crate::domain::examples::at("2026-11-19T10:00:00.000Z"),
        );
        let Question::Confirm {
            recommended,
            why,
            options,
            ..
        } = &confirm
        else {
            panic!("{confirm:?}");
        };
        assert_eq!(
            (recommended.as_deref(), why.as_deref(), options.clone()),
            (Some("Yes"), Some("Its work is done."), YesNo::options())
        );
    }

    /// Task 12: a `choice` with no facts writes neither key, so its wire form is today's.
    #[test]
    fn a_choice_without_the_blocks_writes_no_key() {
        let stored: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice.json"
        ))
        .unwrap();
        let written = round_trip(&stored);
        assert_eq!(written, stored);
        assert!(written.get("merge").is_none());
        assert!(written.get("cleanUp").is_none());
    }

    /// Task 12: the samples of the two cards carry their facts and round-trip as written.
    #[test]
    fn the_merge_and_clean_up_samples_carry_their_facts() {
        let merge: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice-merge.json"
        ))
        .unwrap();
        let question: Question = serde_json::from_value(merge.clone()).unwrap();
        let Question::Choice {
            merge: Some(facts), ..
        } = &question
        else {
            panic!("{question:?}");
        };
        assert_eq!(
            (facts.files, facts.additions, facts.deletions, facts.qa),
            (
                5,
                182,
                12,
                Some(QaFacts {
                    state: QaState::Passed,
                    round: 2
                })
            )
        );
        // Final review 6: the method is the enum, its lowercase word on the wire.
        assert_eq!(facts.method, crate::domain::pr_facts::MergeMethod::Squash);
        assert_eq!(round_trip(&merge), merge);

        let clean_up: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice-clean-up.json"
        ))
        .unwrap();
        let question: Question = serde_json::from_value(clean_up.clone()).unwrap();
        let Question::Choice {
            clean_up: Some(facts),
            ..
        } = &question
        else {
            panic!("{question:?}");
        };
        assert_eq!(
            facts.files,
            [
                CleanUpFile {
                    path: "orders/List.tsx".to_owned(),
                    change: FileChange::Changed,
                    lines: Some(14),
                },
                CleanUpFile {
                    path: "scratch/notes.md".to_owned(),
                    change: FileChange::New,
                    lines: None,
                },
            ]
        );
        assert_eq!(round_trip(&clean_up), clean_up);
    }

    /// Issue #35: a batch has no agents at once of its own, so no start waits on one. A start
    /// card row an older engine stored with the `batch` wait reads as a wait for an agent place
    /// (the machine's), and writes back as one.
    #[test]
    fn an_old_rows_batch_wait_reads_as_an_agent_place() {
        let old: super::StartWait = serde_json::from_value(json!("batch")).unwrap();
        assert_eq!(old, super::StartWait::Agent);
        assert_eq!(serde_json::to_value(old).unwrap(), json!("agent"));
    }

    /// User-flow P2 Task 1: the Plan card's sample reads and writes back as it is.
    #[test]
    fn a_plan_question_reads_and_writes_back() {
        let sample: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/question-plan.json"))
                .unwrap();
        let question: Question = serde_json::from_value(sample.clone()).unwrap();
        let Question::Plan { card, .. } = &question else {
            panic!("{question:?}");
        };
        assert_eq!(card.decide.len(), 1);
        assert_eq!(card.decide[0].default, 0);
        assert!(matches!(
            &card.review,
            crate::domain::plan_card::PlanReview::Doubt { points } if points.len() == 1
        ));
        assert_eq!(question.text(), card.title);
        assert_eq!(question.options(), &[] as &[String]);
        assert_eq!(round_trip(&sample), sample);
    }

    /// User-flow P2 Task 1: a `permission` Question carries the rule Allow passes and the text
    /// Always starts with; a fallback kind (fact F1) carries neither.
    #[test]
    fn a_permission_question_carries_its_rule_and_always() {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-permission-always.json"
        ))
        .unwrap();
        let question: Question = serde_json::from_value(sample.clone()).unwrap();
        let Question::Permission { rule, always, .. } = &question else {
            panic!("{question:?}");
        };
        assert_eq!(
            (rule.as_deref(), always.as_deref()),
            (Some("Bash(npm run e2e:smoke)"), Some("npm run e2e:smoke"))
        );
        assert_eq!(round_trip(&sample), sample);

        let mut fallback = sample;
        fallback["rule"] = Value::Null;
        fallback["always"] = Value::Null;
        let question: Question = serde_json::from_value(fallback.clone()).unwrap();
        assert!(matches!(
            question,
            Question::Permission {
                rule: None,
                always: None,
                ..
            }
        ));
        assert_eq!(round_trip(&fallback), fallback);
    }

    /// User-flow P2 Task 1: the `attach` kind is gone.
    #[test]
    fn an_attach_question_no_longer_reads() {
        let attach = json!({"kind": "attach", "item": "acme-demo-101", "question": "q",
            "recommended": null, "evidence": "", "options": [], "draft": null,
            "askedAt": "2026-10-28T09:30:00Z"});
        assert!(serde_json::from_value::<Question>(attach).is_err());
    }
}
