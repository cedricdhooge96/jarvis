//! The review item (the Review desk): an Item made from a PR that requests the user's review.
//! It is keyed as every Item (`<owner>-<repo>-<n>`, the PR's number) and holds its review in
//! [`RequestedReview`]. Its `n` is a PR's number, never an issue's: [`is_review_item`] is the
//! one test every rule asks, and `Item::issue_key` answers none for it, so no issue read or
//! write reaches a PR.
//!
//! Every head this module stores is the full oid: `Pr.head` keeps 12 characters, and an
//! approval must name the exact commit it approves.
//!
//! A review item lives by its PR, not by the search (Task 4). The search's rows lacking it end
//! nothing: the poller's second complete miss in a row marks it `unlisted` ([`unlist`]) and the
//! rules read its PR once. Each read of its PR is the one source of its ends ([`review_end`]:
//! merged, closed, or the request withdrawn with no review of the user) and of what the user
//! sent on GitHub ([`take_my_review`]). Two writers set `approved_head`: each PR read sets it
//! again from GitHub ([`take_my_review`]), and the answer of Jarvis's own send sets it before any
//! read (`review_write::sent`: the head for an Approve GitHub put on it, none for an approval of
//! another commit or a change request). A PR read is never an issue read: the work layer reads
//! no issue and no rating facts of a review item.
//!
//! Task 5: Jarvis never pushes to a teammate's PR. [`other_prs`] is the one seam every path that
//! starts a Worker or a merge on a PR reads; [`approved_at_head`] is the one rule of the user's
//! approval at a head, which the follow, `mergePr` and the flow's Run when all read; and
//! [`is_trusted_bot`] is the only way a PR may merge by itself. An Item on a PR a review item
//! holds ([`on_a_pr_you_review`]) is capped as the review item is.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::change_facts::ChangeFacts;
use super::fast_lane::HeadChecks;
use super::flow::ResolvedFlow;
use super::lane_approval::LaneOutcome;
use super::pr_facts::{MyReview, PrFacts, PrRead, ReviewState};
use super::question::{QaTest, QaVerdict};
use super::quick_read::QuickRead;
use super::repo_settings::OtherPrs;
use super::review_connect::ConnectWait;
use super::review_write::{PendingSend, ReviewEvent, ReviewThread, event_of};
use super::{Class, HudState, Item, QuestionId, RepoName, Timestamp};

/// The bots whose PRs may merge by themselves once the user approved the head. A login is
/// matched with or without GitHub's `[bot]` suffix.
pub(crate) const TRUSTED_BOTS: &[&str] = &["dependabot"];

/// The `next` and history line of a review item whose request went with no review of the user.
pub(crate) const WITHDRAWN: &str = "review request withdrawn";

/// The history line of a review the user sent on GitHub itself, taken as the item's verdict.
pub(crate) const REVIEWED_ON_GITHUB: &str = "reviewed on GitHub";

/// One PR of the review search, as read: what makes or refreshes a review item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewHit {
    /// The PR's repository.
    pub repo: RepoName,
    /// The PR's number.
    pub n: u32,
    /// The PR's title.
    pub title: String,
    /// When the PR was opened.
    pub created_at: Timestamp,
    /// The full oid of the PR's head.
    pub head: String,
    /// The branch the PR merges into.
    pub base: String,
    /// The PR is a draft.
    pub draft: bool,
    /// The head is in a fork; none when the read did not say. A head whose fork state is not
    /// read runs no code.
    pub head_in_fork: Option<bool>,
    /// The author's login; a bot's ends in `[bot]`.
    pub author: String,
    /// GitHub says the author is a bot.
    pub author_is_bot: bool,
}

/// The review of a review item: what the request is, what Jarvis read of it, and what the user
/// sent. `Item.requestedReview`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent facts the plan fixes as fields of the wire and the store, not states of one machine"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RequestedReview {
    /// The PR's author's login; a bot's ends in `[bot]`.
    pub author: String,
    /// GitHub says the author is a bot.
    pub author_is_bot: bool,
    /// When the PR was opened.
    pub created_at: Timestamp,
    /// The full oid of the PR's head as last read.
    pub head: String,
    /// The branch the PR merges into.
    pub base: String,
    /// The PR is a draft.
    pub draft: bool,
    /// The head is in a fork; none when not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub head_in_fork: Option<bool>,
    /// Engine-only: the request's round, raised each time the PR comes back to the search after
    /// a verdict of the user, so a new request is not taken for the old one.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[ts(skip)]
    pub request: u32,
    /// Engine-only: the Start that listed the item; none before any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub started: Option<ReviewStart>,
    /// Engine-only: the head and request round the newest answered Reviews start card listed
    /// the item at (its Start or its Not now); none before any. A row it does not name is a new
    /// row, and only a new row asks a card again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub listed_at: Option<ReviewListing>,
    /// Engine-only: the step an opened item waits on before its repository can be read (a
    /// machine to clone on, the clone, the Setup read, the setup card); none only before Start
    /// (or once ended) and once the Setup is confirmed with a clone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub connect: Option<ConnectWait>,
    /// What GitHub says the PR changes, at a head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub changes: Option<ChangeFacts>,
    /// The quick read, at a head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub read: Option<QuickRead>,
    /// Engine-only: the checks of the newest open read of the PR, at the head it found: the
    /// fast lane's check fact (`fast_lane::lane`), so the card and the view read no PR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub checks: Option<HeadChecks>,
    /// Engine-only: how the newest lane approval of the item ended, and at which head
    /// (`lane_approval`): the confirm card's result counts a refused send apart from a row that
    /// never went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub lane_outcome: Option<LaneOutcome>,
    /// The user took the row out of the fast lane.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub lane_out_by_you: bool,
    /// The user's newest review that GitHub holds; none before any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verdict: Option<SentVerdict>,
    /// The full oid the user's approval holds at, while the newest read shows it: a merge
    /// needs it to be the PR's head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub approved_head: Option<String>,
    /// Engine-only: the review the user confirmed and the engine has not sent yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub pending_send: Option<PendingSend>,
    /// Engine-only: a confirmed send that was not sent (refused, a moved head, another write
    /// guard, held by the write guard, or lost with no review GitHub took). It holds the user's
    /// text; nothing sends it by itself: the Review card asked again starts from it, and its
    /// answer or the item's end clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub unsent: Option<PendingSend>,
    /// The deep review, when the user asked for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub deep: Option<DeepReview>,
    /// The user took the PR over; only a trusted bot's PR may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub taken_over: Option<TakeOver>,
    /// Engine-only: the search no longer lists the PR (the poller put it in its gone lines).
    /// The item stays: a review of the user drops the request, and the PR leaves the search.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub unlisted: bool,
    /// Engine-only: Jarvis's own Merge step merged the PR. The round's report counts the bot
    /// PRs it merged, and the later read says only "merged", which a person's merge says too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub merged_by_merge_step: bool,
    /// Engine-only: a read found the PR merged or closed, or the request withdrawn. A skip or
    /// "Leave it blocked" also ends the item while its PR still asks for the review: only this
    /// end may archive it, or the next search would make the PR a new item and ask again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub pr_ended: bool,
}

impl RequestedReview {
    /// The request as the search found it: nothing read, nothing sent, the first round.
    #[must_use]
    pub(crate) fn of_hit(hit: &ReviewHit) -> Self {
        Self {
            author: hit.author.clone(),
            author_is_bot: hit.author_is_bot,
            created_at: hit.created_at.clone(),
            head: hit.head.clone(),
            base: hit.base.clone(),
            draft: hit.draft,
            head_in_fork: hit.head_in_fork,
            request: 0,
            started: None,
            listed_at: None,
            connect: None,
            changes: None,
            read: None,
            checks: None,
            lane_outcome: None,
            lane_out_by_you: false,
            verdict: None,
            approved_head: None,
            pending_send: None,
            unsent: None,
            deep: None,
            taken_over: None,
            unlisted: false,
            merged_by_merge_step: false,
            pr_ended: false,
        }
    }

    /// What a newer read (`newer`) says the PR is now: its head, base, draft and fork state.
    /// Everything Jarvis read or the user sent stays, so a read of an older head stays one.
    pub(crate) fn refresh(&mut self, newer: &Self) {
        self.head.clone_from(&newer.head);
        self.base.clone_from(&newer.base);
        self.draft = newer.draft;
        self.head_in_fork = newer.head_in_fork;
    }
}

/// The Start that listed a review item: it ties the item to its review round.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of one press, read on their own paths, not states of one machine"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStart {
    /// The full oid of the head the Start listed: a later head is not started.
    pub head: String,
    /// The request's round it listed.
    pub request: u32,
    /// The start card that listed it.
    pub card: QuestionId,
    /// When it was started.
    pub at: Timestamp,
    /// The answered card said its repository's fast lane approves by itself: a later switch to
    /// Automatic approves no row of an earlier Start.
    pub automatic: bool,
    /// The user answered this Start's round: its Review card, or a review on GitHub. No card
    /// is asked again in the round unless a send of it was not sent
    /// (`RequestedReview.unsent`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answered: bool,
    /// The quick read the start card counted as kept at the press. Stored, not derived again:
    /// the round's report must show the counts the user saw before Start (design §5.13), and a
    /// later head would change what a fresh derivation says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// The read the start card counted as by rule at the press (see `kept`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_rule: bool,
}

/// Where an answered Reviews start card listed a review item: its head and request round then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewListing {
    /// The full oid of the head the card listed.
    pub head: String,
    /// The request's round the card listed.
    pub request: u32,
}

/// A review of the user that GitHub holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SentVerdict {
    /// What the review says.
    pub event: ReviewEvent,
    /// The full oid of the commit it is on.
    pub commit: String,
    /// GitHub's `submittedAt`; none when GitHub did not say. Never the engine's own clock: a
    /// later read's review is ordered against this one, which only GitHub's times can do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub at: Option<Timestamp>,
    /// The user sent it on GitHub itself, not through Jarvis.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub on_github: bool,
}

/// Where a deep review stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeepState {
    /// Its reviewers run.
    Running,
    /// Its draft is ready.
    Ready,
    /// It failed.
    Failed,
}

/// A deep review of a review item: the flow's reviewers on the PR's head in a worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeepReview {
    /// The full oid of the head it reviews: a later head makes its draft stale.
    pub head: String,
    /// Where it stands.
    pub state: DeepState,
    /// The review it drafted; none before it is ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub draft: Option<ReviewDraft>,
    /// Its QA run; none when the user ran none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub qa: Option<DeepQa>,
    /// The worktree it reviews in.
    pub worktree: String,
    /// Engine-only: the lines of the PR's diff at `head` a thread of its draft may name, read
    /// by the run. None in a store of before Task 17c and when the read failed: then no thread
    /// is sent (`deep_review::fit_threads`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub diff_lines: Option<super::deep_review::DiffLines>,
    /// Engine-only: the machine the deep review ran on, where its worktree is. Its QA runs
    /// there and nowhere else (Task 17d); none before its run came back, and in a store of
    /// before it: then no QA runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub machine: Option<super::HostName>,
}

/// The review a deep review drafted, which waits for the user's press.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewDraft {
    /// What it found, in a few sentences.
    pub summary: String,
    /// Its line comments.
    pub threads: Vec<DraftThread>,
    /// The answer it proposes from its findings: the card shows it while the draft is not
    /// stale, as the quick read's proposal was made before the deep review.
    pub proposed: ReviewEvent,
    /// How many findings it has, the ones with no line (in the summary) too: the threads
    /// alone undercount. None in a draft of before Task 19b, which the HUD then counts not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub findings: Option<u32>,
    /// How many reviewers ran. None in a draft of before Task 19b.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reviewers: Option<u32>,
    /// How the install and the checks came out. None in a draft of before Task 19b.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<DraftChecks>,
}

/// One line comment of a deep review's draft, with the engine's judgment of it. Flattened, so a
/// draft stored before Task 19b, whose threads are plain [`ReviewThread`]s, still reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DraftThread {
    /// The comment as it would be sent.
    #[serde(flatten)]
    #[ts(flatten)]
    pub thread: ReviewThread,
    /// Its finding's severity is one the Feature flow's step 9 blocks on, judged when the draft
    /// was made: the user's edit of the words keeps it, as the words are not the judgment.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub blocks: bool,
}

/// How a deep review's install and checks came out, as its draft tells the HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DraftChecks {
    /// The install and every check passed.
    Passed,
    /// The install or a check failed (the summary says why).
    Failed,
    /// None ran: the head may run no code (a fork, or a fork state not read).
    NotRun,
}

/// A deep review's QA run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeepQa {
    /// Each test's title and verdict: a test the run could not do has none.
    pub verdicts: Vec<(String, QaVerdict)>,
    /// Why the run failed; none when it ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// Where it stands (Task 17d). A stored QA of before it reads as done.
    #[serde(default)]
    pub state: DeepQaState,
    /// The QA server's address once it listens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    /// The QA author's tests, each with what the automated run found (`QaTest.automated`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<QaTest>>")]
    pub tests: Vec<QaTest>,
    /// Engine-only: the role and account the author's tests sign in with, which the automated
    /// run reads; none for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub login: Option<String>,
    /// The Worker port it serves on when its Setup has no fixed QA port (Task 17e): it holds
    /// that port itself, so it waits in no line and no Worker starts on it while it is in
    /// flight. None: it serves on the fixed QA port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub port: Option<u16>,
}

/// Where a deep review's QA stands (Task 17d, `deep_review::qa::take`): it waits for the QA
/// port, its server starts, its author writes the tests, its automated run drives them, then it
/// is done or failed. From Serving to Running it holds the QA port.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeepQaState {
    /// It waits for the QA port.
    Waiting,
    /// Its QA server starts.
    Serving,
    /// The QA author writes its tests.
    Authoring,
    /// The automated QA run drives them.
    Running,
    /// The run came back: the verdicts are in.
    #[default]
    Done,
    /// It failed: `error` says why.
    Failed,
}

impl DeepQaState {
    /// Whether this QA still waits for an outcome: from its serve to its run's end.
    #[must_use]
    pub fn holds_the_port(self) -> bool {
        matches!(self, Self::Serving | Self::Authoring | Self::Running)
    }
}

/// The user took a trusted bot's PR over: a Worker may push to its branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TakeOver {
    /// When the user took it over.
    pub at: Timestamp,
    /// The full oid of the head it was taken over at.
    pub head: String,
    /// The issue made for it; none when its flow makes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub issue: Option<u32>,
    /// Engine-only: the Worker waits for the read of the PR the take over asked, whose
    /// failing checks and description its text carries (`take_over::at_read`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub worker_waits: bool,
    /// Engine-only: `head` is Jarvis's own push (Task 18b). Such a head is no trusted bot's,
    /// yet the take over goes on from it: the bot's commits below it were trusted at the press.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub pushed: bool,
    /// Engine-only: the head Jarvis's own push replaced, until a read shows the pushed head. A
    /// read in between that still shows it left before the push landed; once a read showed the
    /// push, that head on the branch again is someone else's force-push.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub before_push: Option<String>,
    /// Engine-only: where the take over's Issue step stands (Task 18c). It runs once per take
    /// over: a retry or an escalation reads the PR again, and must not create a second issue or
    /// ask the draft card again.
    #[serde(default, skip_serializing_if = "IssueStep::not_run")]
    #[ts(skip)]
    pub issue_step: IssueStep,
}

/// Where a take over's Issue step stands (Task 18c, `issue_draft::take_over_step`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueStep {
    /// Not run yet: the first read that starts the Worker runs it.
    #[default]
    NotRun,
    /// The draft card is open, and the Worker waits for its answer.
    Asked,
    /// The create went out with no outcome yet: a restart never sends it again.
    Creating,
    /// It ran: an issue, none, or a line that says why none.
    Ran,
}

impl IssueStep {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes the field by reference"
    )]
    fn not_run(step: &Self) -> bool {
        *step == Self::NotRun
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Whether `item` is a review item: its `n` is a PR's number, and no issue path may read it.
#[must_use]
pub(crate) fn is_review_item(item: &Item) -> bool {
    item.requested_review.is_some()
}

/// Whether the user's own approval of review item `item` holds at `head_oid` (a full oid): the
/// one rule a merge of a review item needs. False for any other Item.
#[must_use]
pub(crate) fn approved_at_head(item: &Item, head_oid: &str) -> bool {
    item.requested_review
        .as_ref()
        .and_then(|review| review.approved_head.as_deref())
        .is_some_and(|approved| approved == head_oid)
}

/// Whether `review`'s PR is a trusted bot's at `head_oid` (a full oid): its author is a bot in
/// [`TRUSTED_BOTS`], and the change facts, read at that very head, say GitHub signed every
/// commit for the bot. An author field alone is not enough: any person with push access can add
/// a commit under any name, and facts of an older head prove nothing of this one.
#[must_use]
pub(crate) fn is_trusted_bot(review: &RequestedReview, head_oid: &str) -> bool {
    trusted_bot_login(review).is_some()
        && review.head == head_oid
        && review
            .changes
            .as_ref()
            .is_some_and(|changes| changes.head == head_oid && changes.bot_commits_only)
}

/// The trusted bot `review`'s PR is by, its login without `[bot]` (GitHub's GraphQL names the
/// bot without it, REST with it): a bot of [`TRUSTED_BOTS`] that GitHub says is a bot. None for
/// any other author. The one test of the author; the commits are the change facts'.
#[must_use]
pub(crate) fn trusted_bot_login(review: &RequestedReview) -> Option<&str> {
    let login = review
        .author
        .strip_suffix("[bot]")
        .unwrap_or(&review.author);
    (review.author_is_bot && TRUSTED_BOTS.contains(&login)).then_some(login)
}

/// The live review items of `state` on PR #`number` of `repo`. `state` is the whole workspace,
/// not one batch's view: the review item is in the Reviews batch, another Item on the same PR
/// most likely elsewhere.
fn holders<'a>(
    state: &'a HudState,
    repo: &'a RepoName,
    number: u32,
) -> impl Iterator<Item = &'a Item> + 'a {
    state.items.values().filter(move |item| {
        is_review_item(item)
            && !matches!(item.class, Class::Done | Class::Skipped)
            && item.repo_name().as_ref() == Some(repo)
            && item.pr.as_ref().is_some_and(|pr| pr.number == number)
    })
}

/// Whether a live review item of `state` holds PR #`number` of `repo`: while one does, no other
/// Item that follows that PR may push to it or write on it.
#[must_use]
pub(crate) fn held_pr(state: &HudState, repo: &RepoName, number: u32) -> bool {
    holders(state, repo, number).next().is_some()
}

/// What the follow may do with `item`'s PR: the one seam every path that starts a Worker or a
/// merge on a PR reads. A review item that is not taken over is `MergeOnly`, whatever `flow`
/// says, as its follow is an allow list. An Item on a teammate's PR a review item holds
/// ([`on_a_pr_you_review`]) is capped at `MergeOnly` too (a `ShowOnly` stays: a cap never
/// loosens), so `state` is the whole workspace. Else `flow`'s value.
#[must_use]
pub(crate) fn other_prs(state: &HudState, item: &Item, flow: &ResolvedFlow) -> OtherPrs {
    let own = flow.other_prs();
    if let Some(review) = &item.requested_review {
        return if review.taken_over.is_some() {
            own
        } else {
            OtherPrs::MergeOnly
        };
    }
    match own {
        OtherPrs::Follow if on_a_pr_you_review(state, item) => OtherPrs::MergeOnly,
        other => other,
    }
}

/// Whether `item`, no review item, follows a teammate's PR that a live review item of `state`
/// (the whole workspace) holds: the user was asked to review it, so it is no PR of the Item's
/// own (an own PR never is: GitHub asks no author to review their PR, and a team request that
/// lists it is dropped by the search). Such an Item sends no fix, CI start, thread resolve or
/// reviewer request, and asks no MERGE? of its own: the review item's is the PR's one.
#[must_use]
pub(crate) fn on_a_pr_you_review(state: &HudState, item: &Item) -> bool {
    !is_review_item(item)
        && !super::follow::is_own(item, state.workspace.began_at())
        && item
            .repo_name()
            .zip(item.pr.as_ref())
            .is_some_and(|(repo, pr)| held_pr(state, &repo, pr.number))
}

/// Whether a merge of `item` at `head_oid` lacks the user's own approval of that head: a review
/// item not approved there, or an Item [`on_a_pr_you_review`] whose holders none approved it.
/// Another reviewer's approval makes GitHub read the PR APPROVED, so it never counts here.
#[must_use]
pub(crate) fn merge_lacks_your_approval(state: &HudState, item: &Item, head_oid: &str) -> bool {
    if is_review_item(item) {
        return !approved_at_head(item, head_oid);
    }
    let Some((repo, number)) = item
        .repo_name()
        .zip(item.pr.as_ref().map(|pr| pr.number))
        .filter(|_| on_a_pr_you_review(state, item))
    else {
        return false;
    };
    !holders(state, &repo, number).any(|holder| approved_at_head(holder, head_oid))
}

/// The line of an Item whose live Worker on PR #`number` stopped because the user was asked to
/// review that PR.
#[must_use]
pub(crate) fn stopped_for_review(number: u32) -> String {
    format!("stopped: PR #{number} requests your review")
}

/// How a review item ends, as one read of its PR says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewEnd {
    /// The PR merged.
    Merged,
    /// The PR closed without a merge.
    Closed,
    /// The search no longer lists the PR, and the user never reviewed it: the request was
    /// taken back.
    Withdrawn,
}

/// How review item `item` ends at this `read` of its PR; none while it stays (also for an
/// Item that is no review item). Read after [`take_my_review`], so a review the user sent on
/// GitHub is a verdict by then and keeps the item.
#[must_use]
pub(crate) fn review_end(item: &Item, read: &PrRead) -> Option<ReviewEnd> {
    let review = item.requested_review.as_ref()?;
    match read {
        PrRead::Merged { .. } => Some(ReviewEnd::Merged),
        PrRead::Closed => Some(ReviewEnd::Closed),
        // With no login the read cannot tell the user's review: it withdraws nothing.
        PrRead::Open(facts) => (review.unlisted
            && facts.me.is_some()
            && facts.my_review.is_none()
            && review.verdict.is_none())
        .then_some(ReviewEnd::Withdrawn),
    }
}

/// Whether ended review item `item` is read for a reopen: its PR was closed (not merged, not a
/// withdrawn request) and the search still lists it. A reopened PR usually stays in the
/// search, so a listing alone never brings the item back (`carry`): the read of its PR does,
/// paced as every followed PR's read is (`probe::followed_prs`).
#[must_use]
pub(crate) fn may_reopen(item: &Item) -> bool {
    item.class == Class::Skipped
        && item.next.as_deref() != Some(WITHDRAWN)
        && item
            .requested_review
            .as_ref()
            .is_some_and(|review| review.pr_ended && !review.unlisted)
}

/// Marks review item `item` as no longer listed by the search; true when that is new, so its
/// PR is read once. An ended item's PR is read no more, except a closed one the search still
/// lists, whose read can find a reopen ([`may_reopen`]). One that ended on GitHub keeps the
/// mark, so a listing after the search dropped it brings it back (`carry`), never a search that
/// has not yet seen the end.
pub(crate) fn unlist(item: &mut Item) -> bool {
    let ended = matches!(item.class, Class::Done | Class::Skipped);
    let Some(review) = item.requested_review.as_mut() else {
        return false;
    };
    if ended {
        review.unlisted |= review.pr_ended;
        return false;
    }
    !std::mem::replace(&mut review.unlisted, true)
}

/// Takes the user's own latest review in `facts` into review item `item`: a submitted review
/// with no verdict yet, or one that says another thing than the verdict and is newer
/// ([`replaces`]), becomes the verdict (sent on GitHub at its submit time, its line written); a
/// pending one is none. `approved_head` holds only an approval of
/// the head this read saw: a dismissed approval, or one of an older commit, clears it. It runs
/// at every read, so a merge never stands on an approval GitHub no longer shows.
pub(crate) fn take_my_review(item: &mut Item, facts: &PrFacts, now: &Timestamp) {
    let Some(review) = item.requested_review.as_mut() else {
        return;
    };
    let mine = facts.my_review.as_ref();
    let sent = mine.and_then(|mine| Some((event_of(mine.state)?, mine)));
    let took = match sent {
        Some((event, mine))
            if review
                .verdict
                .as_ref()
                .is_none_or(|verdict| replaces(verdict, event, mine)) =>
        {
            review.verdict = Some(SentVerdict {
                event,
                commit: mine.commit.clone(),
                at: mine.submitted_at.clone(),
                on_github: true,
            });
            true
        }
        _ => false,
    };
    review.approved_head = mine
        .filter(|mine| mine.state == ReviewState::Approved && mine.commit == facts.head_oid)
        .map(|mine| mine.commit.clone());
    if took {
        item.add_line(now, REVIEWED_ON_GITHUB.to_owned());
    }
}

/// Whether the user's review `mine` (saying `event`) replaces `verdict`: it says another event or
/// is on another commit, and GitHub's times say it was submitted after the verdict. A lagging
/// read that still shows an older review never undoes a newer verdict, nor writes a false
/// "reviewed on GitHub" line; when either time is missing the order cannot be told, and the
/// verdict stays (the local clock is no stand-in for GitHub's).
fn replaces(verdict: &SentVerdict, event: ReviewEvent, mine: &MyReview) -> bool {
    let other = verdict.event != event || verdict.commit != mine.commit;
    other
        && mine
            .submitted_at
            .as_ref()
            .zip(verdict.at.as_ref())
            .is_some_and(|(submitted, at)| submitted > at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../fixtures/samples/item-review-request.json");

    fn review_item() -> Item {
        serde_json::from_str(SAMPLE).unwrap()
    }

    #[test]
    fn a_review_item_has_no_issue_key() {
        let item = review_item();
        assert!(is_review_item(&item));
        assert_eq!(item.issue_key(), None);
    }

    /// The same Item without its review is an issue's: the review alone takes the key away.
    #[test]
    fn the_same_item_without_its_review_has_its_issue_key() {
        let mut item = review_item();
        item.requested_review = None;
        assert!(!is_review_item(&item));
        assert_eq!(item.issue_key().map(|key| key.number), Some(482));
    }

    /// A review item's PR is still reachable, by its own key.
    #[test]
    fn a_review_item_keeps_its_pr_key() {
        let item = review_item();
        let id = super::super::ItemId::new("acme-api-482").unwrap();
        assert_eq!(item.pr_key(&id).map(|key| key.number), Some(482));
    }
}
