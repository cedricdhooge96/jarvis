//! Polling while the Run waits (spec §3, Polling; D6, D7), through the GitHub client. It
//! decides nothing: what a probe and a
//! change commit is `rules`'.
//!
//! The first probe after the Board commit is the baseline, so the start step's On Hold moves
//! never diff against themselves; then one probe per `poll_interval` of the scope's budget.
//! A probe that sees no change is one [`WorkOutcome::Probed`]. One that sees a change reads
//! only what changed: the issues of the changed, gone and added keys, the scope once when
//! keys were added (for their board fields; an Item that read finds with no issue read yet,
//! one that came after the probe, has its issue read too, issue #71), and the rating facts of
//! each changed Item the Run holds a rating for or whose row is of a rated Class (its rating
//! may be running; not a parked one), whose hash decides whether its text changed;
//! then it classifies every entry again, runs the On Hold step for the Items it now holds
//! (not a parked one), and sends one [`WorkOutcome::Changed`]. Its baseline is that probe,
//! with the moves the Run made and the blockers of each Item it now holds, so its own writes
//! never wake it; so is the `updatedAt` move of an issue it commented on (a Research
//! report, [`PollWork::Comment`]).
//!
//! A Reviews batch's probe is its search (the Review desk): its reaction takes the probe's hits
//! as the scope, reads no issue, and keeps the row of a PR one read missed. A review line one
//! complete read does not list stays in the baseline for one more (`keep_missed_reviews`), and
//! a read of the PR lines alone keeps the last search's lines. A review item is read as a PR,
//! never as an issue: no issue read and no rating facts read reach it (its `key_of` is none), and
//! a review line gone from the search is the change's `unlisted`, never a `gone_as`, which reads
//! issues. A resumed batch's first baseline holds each stored review item its read did not list
//! as missed once (`Begin::reviews`), so a request taken back while the engine was down goes at
//! one more complete read.
//!
//! Between probes it does the work the Run hands it on its channel ([`PollWork`]: the read
//! of a Research Item's issue comments, its report comment and its issues, the claim before a first start
//! (spec §9.1: the assign, its viewer read once per Run, and the card's move to in progress),
//! the PR writes, the open of a pushed branch's PR with its reviewers and card move, P1 Task 10,
//! a card's catch-up of the move its claim or its PR missed, issue #44, a blocked Item's part
//! of the user read and its split card's Yes written, issue #37, [`split`]),
//! each outcome sent as a probe's is. An Item read again ([`PollWork::ClassifyAgain`], a clone found for an Item
//! blocked for none) ends the wait: the next probe runs at once with the Item in its diff, as
//! read, not named changed ([`read_again`]). So does a new source ([`PollWork::Follow`]: the
//! loose group's list grew or shrank, Ruling R13): the next probe runs at once on it. The batch's
//! close ([`PollWork::Drain`], Ruling R21) ends the poll once each job before it is done: no
//! probe or read starts after it. A card move for an issue it holds no card of (a closed
//! batch's running Item, now loose) reads the issue's own cards first (`IssueCards`, Ruling
//! R25), so it never refuses "no card for #N" while the issue has one; an issue on two or more
//! boards with the word, none its own, it moves on none (Ruling R25-b). The issues of the
//! workspace's other groups (`BatchStart.elsewhere`, I3) count for the umbrella check; when
//! they change, each own issue with a child among them is read again at the next probe.
//!
//! Plan 3A: each probe also reads the line of each PR the Run follows (`BatchStart.prs`), one
//! `ProbePulls` per repository, its cost folded into the probe's. A PR line new to the
//! baseline or changed (a push, the state, the draft, the check rollup, `updatedAt`), a PR
//! newly followed, and each [`PollWork::ReadPr`] queue a facts read. The Run's reads
//! ([`PollWork::ReadPr`]: the user's actions) go out at once as user reads, down to the
//! floor; the probe's of one poll are bounded by `pr_reads_now` (the budget above the
//! reserve), the rest kept in arrival order for the next (turns). Each read is one
//! [`WorkOutcome::PrRead`]; one at `UNKNOWN` is due again ([`PrRead::awaits_mergeability`]),
//! and a head read with zero checks once more at the next probe's tick, never sooner
//! ([`PrRead::no_checks_head`]: "No checks ran." is asked on that later read), a probe's
//! read, bounded the same way. A `ProbePulls` that
//! fails is logged, its PR lines kept from the last probe, and never fails the probe.
//!
//! A probe GitHub holds back is sat out (the HUD's notice is the client's state), and no probe
//! before the limit's reset. A probe that
//! fails for good sends [`WorkOutcome::BoardUnread`] once per distinct reason (3B-U4), and the
//! next comes at the interval; the next that reads clears the error.
//!
//! User-flow P1 Task 11: a fix round's reply on its thread ([`PollWork::Reply`]), and a PR read
//! with its failing GitHub Actions checks' log tails ([`Work::ReadLogs`], one try per job).
//!
//! Issue #152: CI that did not start on a followed PR's head started by a close and reopen of the
//! PR ([`PollWork::StartCi`], `writes::start_ci`), one [`WorkOutcome::CiStarted`].
//!
//! The Review desk, Task 10: a review item's review sent once ([`PollWork::SubmitReview`],
//! `writes::submit_review`), one [`WorkOutcome::ReviewSent`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch};

use super::start::{Seen, entries_of, hold_step, key_of, move_card};
use crate::domain::split::SplitOrder;

mod split;
use super::{LIMIT_WAIT_FLOOR, SetupBook, WorkOutcome, patiently, publish, writes};
use crate::domain::ai_reviewer::AiReviewer;
use crate::domain::card_catch_up::Missed;
use crate::domain::claim::{AssignStep, Assigned, BesideOthers, assign_step};
use crate::domain::follow::AskAgain;
use crate::domain::follow::LOG_LINES;
use crate::domain::hold::{
    self, BlockedLine, BlockerSource, HoldFound, HoldOrder, HoldWrites, IssueRef, NewIssue,
    open_blockers,
};
use crate::domain::pr_facts::{PrFacts, PrRead, facts_of, fetched_at};
use crate::domain::pr_merge::{self, MergeOrder, MergeOutcome, Recheck};
use crate::domain::repo_setup::ResolvedSetup;
use crate::domain::research;
use crate::domain::review_items::ReviewHit;
use crate::domain::review_write::{ReviewEvent, ReviewThread};
use crate::domain::{
    Begin, BoardChange, BoardContext, BoardEntry, BoardIds, BoardProbe, BoardRead, CallKind,
    GithubState, GoneAs, HoldMove, HoldOutcome, Issue, IssueKey, IssueState, ItemId, NoCardToMove,
    Opened, PrKey, PrNodeId, ProbeDiff, ProbeKey, RepoName, Resource, ReviewerId, Row, Source,
    StatusWords, TextHash, ThreadId, Timestamp, Work, WriteOutcome, card_to_move, gone_as,
    on_many_boards_line, pr_reads_now, probe_diff, probe_resource, rating_fields, rows_of,
    text_hash,
};
use crate::github::pr::job_log_tail;
use crate::github::pr::{PR_FACTS_OPERATION, RepositoryIds, read_pr, umbrella_children};
use crate::github::{
    GithubClient, ReadError, ScopeItem, Viewer, issue_cards, issue_comments, issue_ids,
    issues_made_since, probe_pulls_only, probe_with_pulls, read_issues_of, read_rating_facts,
    read_scope_as, repo_check, viewer_id,
};
use crate::host::HostTokens;

/// The Items the Run holds a rating for, as the loop learns of them: the carried ones at the
/// start, then each rating that came back done.
pub(super) type Rated = Arc<Mutex<BTreeSet<ItemId>>>;

/// The PRs the Run follows (`domain::followed_prs`), as the actor last told after a commit.
pub(super) type Followed = watch::Receiver<BTreeMap<ItemId, PrKey>>;

/// What a facts read costs before one was measured (claim D: 2 points on a PR with a thread).
const FIRST_PR_COST: u32 = 2;

/// One Run's poll: what it last saw of the scope.
pub(super) struct Poll {
    pub(super) github: GithubClient,
    pub(super) hosts: HostTokens,
    pub(super) scope: Source,
    /// The GitHub host's login, as the start step read it.
    pub(super) me: String,
    /// The token's user as the claim read it (`ViewerId`), once per Run.
    viewer: Option<Viewer>,
    /// Each repository's Setup as the actor last told (its board words, whether it moves
    /// cards, its cherry-pick field).
    pub(super) setups: watch::Receiver<SetupBook>,
    /// The issues of the workspace's other groups as the actor last told
    /// (`super::BatchStart::elsewhere`, I3): the umbrella check reads them beside the scope's.
    /// A change of them reads again each own umbrella candidate whose child it names
    /// ([`Self::umbrellas_to_read`]).
    pub(super) elsewhere: watch::Receiver<BTreeSet<IssueKey>>,
    pub(super) board: Option<BoardIds>,
    /// The scope's Items and their issues, as last read.
    pub(super) items: Vec<ScopeItem>,
    pub(super) issues: BTreeMap<IssueKey, Option<Issue>>,
    /// The Items On Hold, whose blockers the probe reads.
    pub(super) held: BTreeSet<IssueKey>,
    pub(super) parked: watch::Receiver<BTreeSet<ItemId>>,
    pub(super) rated: Rated,
    /// The last probe; none before the baseline.
    pub(super) baseline: Option<BoardProbe>,
    /// The stored review items the resumed read did not list: the baseline holds each as missed
    /// once (`BoardProbe::missed_review`), so a request taken back while the engine was down
    /// is gone at one more complete read.
    missed_at_start: Vec<(ItemId, u32)>,
    /// The cards reported "would move" under the write guard, each with the Status the board
    /// showed then: while it shows that Status still, the card is neither moved nor reported
    /// again; once it shows another, the card is forgotten and its Status counts (Ruling
    /// B-T10f).
    pub(super) guarded: Guarded,
    /// The work the Run hands it ([`PollWork`]), on the channel the Run made at its start;
    /// none in a poll that takes no work.
    pub(super) work: Option<mpsc::UnboundedReceiver<PollWork>>,
    /// The issues it commented on since its last probe: the `updatedAt` move the comment
    /// made is its own, so the next probe, when it sees only that move, takes it into the
    /// baseline and does not wake (as its On Hold moves never do). That probe forgets them.
    pub(super) commented: BTreeSet<IssueKey>,
    /// The PRs the Run follows; none in a poll that follows none.
    pub(super) prs: Option<Followed>,
    /// The followed PRs whose first read was queued: a PR followed anew is read once.
    pub(super) prs_seen: BTreeSet<(ItemId, u32)>,
    /// The facts reads due, in arrival order, each PR once.
    pub(super) prs_due: VecDeque<DueRead>,
    /// A poll that follows the PRs of a resumed Run before its board read (3B-U6): what that
    /// read makes of it ([`Self::land`]) comes here, and until then it probes no scope.
    pub(super) landing: Option<oneshot::Receiver<Poll>>,
    /// Whether [`Self::land`] has yet to come.
    landing_awaited: bool,
    /// The review writes it made, which the rules learn of only once each landed.
    reviews: ReviewWrites,
    /// The Items the Run asked to read again ([`PollWork::ClassifyAgain`]): part of the next
    /// probe's change, which they make at once, until a reaction went through.
    again: BTreeSet<IssueKey>,
    /// The PR heads read with zero checks and queued once more ([`PrRead::no_checks_head`]):
    /// each head is read again once, so a repository with no CI still gets its MERGE? card
    /// and none is read for ever. Memory only: a relaunch reads each such head once more.
    no_checks_read: BTreeSet<(ItemId, String)>,
    /// The PRs of [`Self::no_checks_read`] still to read once more: queued at the next probe's
    /// tick ([`Self::probe_reads`]), never by a job's read, so CI has a probe interval to
    /// register.
    no_checks_next: Vec<(ItemId, PrKey)>,
    /// Each repository's node id and default branch, read once per Run by a PR's open
    /// ([`PollWork::OpenPr`]).
    repo_ids: BTreeMap<RepoName, RepositoryIds>,
}

/// The review writes this poll made (`ResolveReviewThread`, `RequestReviews`). A second read of a
/// PR before the first `Resolved` commit lands sees no line yet, and the rule hands the same
/// write again: its job takes out what went, so a thread is resolved and an AI reviewer asked
/// once. Memory only: a relaunch reads the lines, which the writes that landed left. Rejected: an
/// in-flight field on the rule's state, a second record a restart must clear. A refused write
/// is not here, so a `retry` sends it.
#[derive(Debug, Default)]
struct ReviewWrites {
    threads: BTreeSet<String>,
    reviewers: BTreeSet<(String, String)>,
    /// The AI reviewers asked again, each with the head: another thread of that head's own
    /// resolve asks none a second time.
    asked: BTreeSet<(String, AiReviewer)>,
}

impl ReviewWrites {
    /// The threads of `threads` that did not go yet.
    fn threads_left(&self, threads: &[ThreadId]) -> Vec<ThreadId> {
        threads
            .iter()
            .filter(|thread| !self.threads.contains(thread.as_str()))
            .cloned()
            .collect()
    }

    /// Notes each thread that went (under the guard, each it held).
    fn resolved(&mut self, outcomes: &[(ThreadId, Result<WriteOutcome, String>)]) {
        for (thread, outcome) in outcomes {
            if outcome.is_ok() {
                self.threads.insert(thread.as_str().to_owned());
            }
        }
    }

    /// The reviewers of `reviewers` not asked again on `head` yet.
    fn reviewers_left(
        &self,
        head: &str,
        reviewers: Vec<(String, ReviewerId)>,
    ) -> Vec<(String, ReviewerId)> {
        reviewers
            .into_iter()
            .filter(|(login, _)| !self.reviewers.contains(&(head.to_owned(), login.clone())))
            .collect()
    }

    /// The ask of a resolve job, unless that reviewer was asked on its head.
    fn ask_left(&self, ask: Option<AskAgain>) -> Option<AskAgain> {
        ask.filter(|ask| !self.asked.contains(&(ask.head.clone(), ask.reviewer)))
    }

    /// Notes that `ask` went (under the guard, that it was held).
    fn asked_on(&mut self, ask: &AskAgain) {
        self.asked.insert((ask.head.clone(), ask.reviewer));
    }

    /// Notes the `logins` asked again on `head`.
    fn asked_again(&mut self, head: &str, logins: &[String]) {
        for login in logins {
            self.reviewers.insert((head.to_owned(), login.clone()));
        }
    }
}

/// One facts read due, with the kind of call it goes out as: the Run's
/// ([`PollWork::ReadPr`], born of the gate's Yes, a resumed Board commit, a `PR:` line or a
/// `retry`) a [`CallKind::UserRead`], read at once down to the floor as any user read; a
/// probe's (a moved or newly followed line) a [`CallKind::Probe`], bounded by `pr_reads_now`
/// and never into the reserve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DueRead {
    item: ItemId,
    key: PrKey,
    kind: CallKind,
    /// The read also takes the failing GitHub Actions checks' log tails ([`Work::ReadLogs`]).
    logs: bool,
}

/// The work the Run hands its poll's task (the poll owns the board's ids, the cards and the
/// rows): each one's [`WorkOutcome`] is sent as a probe's is, and the Run settles only once it
/// landed. Tasks 9 and 10 add the On Hold proposal's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PollWork {
    /// The comments of a Research Item's issue ([`Work::ReadReport`]): whether the engine's
    /// report comment is there.
    ReadReport {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// A Research Item's report comment ([`Work::Comment`]).
    Comment {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The comment.
        body: String,
    },
    /// A Research Item's issues ([`Work::CreateIssues`]).
    CreateIssues {
        /// The Item.
        item: ItemId,
        /// Each issue with the index of its next step.
        issues: Vec<(usize, NewIssue)>,
    },
    /// The issues the engine's login made since a Make issues answer ([`Work::FindIssues`]).
    FindIssues {
        /// The Item.
        item: ItemId,
        /// The repository.
        repo: RepoName,
        /// When the user answered.
        since: Timestamp,
    },
    /// What of a rating's `dependsOn` still blocks its Item ([`Work::ReadDepends`]).
    ReadDepends {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The numbers, in its repository.
        numbers: Vec<u32>,
    },
    /// What a Worker's `BLOCKED:` line names ([`Work::ReadBlocker`]).
    ReadBlocker {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The line.
        line: BlockedLine,
    },
    /// The On Hold proposal's writes ([`Work::Hold`]).
    Hold(HoldOrder),
    /// What landed of On Hold writes the engine died in ([`Work::CheckHold`]).
    CheckHold {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// A followed PR's facts ([`Work::ReadPr`]): read at once as a user read
    /// ([`DueRead`]), not bounded by the probe's read budget; with `logs` ([`Work::ReadLogs`])
    /// each failing GitHub Actions check's log tail too.
    ReadPr {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The log tails too.
        logs: bool,
    },
    /// A fix round's reply posted on its review thread ([`Work::Reply`]).
    Reply {
        /// The Item.
        item: ItemId,
        /// The thread.
        thread: ThreadId,
        /// The reply.
        body: String,
    },
    /// A followed PR's agreed threads resolved, and its AI reviewer asked again
    /// ([`Work::Resolve`]).
    Resolve {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id.
        pr: PrNodeId,
        /// The threads.
        threads: Vec<ThreadId>,
        /// The AI reviewer to ask again.
        ask_again: Option<AskAgain>,
    },
    /// The stale approvals of a followed PR asked again ([`Work::RequestReviews`]).
    RequestReviews {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id.
        pr: PrNodeId,
        /// The head they are asked on.
        head: String,
        /// Each login and its node id.
        reviewers: Vec<(String, ReviewerId)>,
    },
    /// A followed PR merged at its head ([`Work::Merge`]): read again first.
    Merge {
        /// The Item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// What to merge, and how.
        order: MergeOrder,
    },
    /// An Item's issue claimed before its first start ([`Work::Claim`]).
    Claim {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// Whether the user may be added beside other people who have it (issue #12).
        beside: BesideOthers,
    },
    /// The card of an Item moved On Hold after Resume ([`Work::HoldCard`], P3 Task 5).
    HoldCard {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// Why it waits.
        why: String,
    },
    /// The card of an Item whose PR merged moved to its done Status ([`Work::MoveDone`]).
    MoveDone {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// The card of an umbrella whose open sub-issues are all in review moved to its review
    /// Status ([`Work::MoveReview`], issue #42).
    MoveReview {
        /// The umbrella Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// The card of an Item moved where its missed move would have put it
    /// ([`Work::CatchUpCard`], issue #44).
    CatchUpCard {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The move it missed.
        missed: Missed,
    },
    /// An Item's issue closed ([`Work::CloseIssue`]), a comment first when one is given.
    CloseIssue {
        /// The Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
        /// The comment.
        comment: Option<String>,
    },
    /// The user's part of a blocked Item read ([`Work::ReadYourPart`], issue #37).
    ReadYourPart {
        /// The blocked Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// A split card's Yes written ([`Work::Split`], issue #37).
    Split(SplitOrder),
    /// An umbrella's children read ([`Work::ReadUmbrella`]).
    ReadUmbrella {
        /// The umbrella Item.
        item: ItemId,
        /// Its issue.
        key: IssueKey,
    },
    /// The PR of an Item's pushed branch opened ([`Work::OpenPr`]), its reviewers asked and its
    /// card moved to the review word.
    OpenPr(Box<OpenPrJob>),
    /// An Item's open PR's title and body edited ([`Work::EditPr`], issue #32).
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
    /// CI that did not start on an Item's PR started by a close and reopen ([`Work::StartCi`],
    /// issue #152).
    StartCi {
        /// The Item.
        item: ItemId,
        /// Its PR's number.
        number: u32,
        /// The PR's node id.
        pr: PrNodeId,
        /// The head CI did not start on (12 characters).
        head: String,
    },
    /// A review item's review sent at the commit the rules read ([`Work::SubmitReview`]).
    SubmitReview {
        /// The review item.
        item: ItemId,
        /// Its PR.
        key: PrKey,
        /// The PR's node id.
        pr: PrNodeId,
        /// The full oid the review is for.
        commit: String,
        /// What the review says.
        event: ReviewEvent,
        /// Its text.
        body: String,
        /// Its line comments.
        threads: Vec<ReviewThread>,
        /// A deep review's draft ([`Work::SubmitReview`]).
        draft: bool,
    },
    /// The branch of an Item's first push git refused read ([`Work::ReadBranch`], P2 Task 9).
    ReadBranch {
        /// The Item.
        item: ItemId,
        /// Its repository.
        repo: RepoName,
        /// The branch.
        branch: String,
    },
    /// A merged PR's head branch deleted ([`Work::DeleteBranch`], P2 Task 9).
    DeleteBranch {
        /// The Item.
        item: ItemId,
        /// Its repository.
        repo: RepoName,
        /// The branch.
        branch: String,
        /// The merged PR's head the branch must still be at.
        head: String,
    },
    /// An Item read again ([`Work::ClassifyAgain`]): its issue is part of a probe's change at
    /// once, whose [`WorkOutcome::Changed`] (or `Probed`) is the probe's, so the Run does not
    /// count it as a job ([`PollWork::lands_as_a_probe`]).
    ClassifyAgain {
        /// Its issue.
        key: IssueKey,
    },
    /// The scope the poll follows from now on ([`WorkCommand::Follow`]: the loose group's
    /// list grew or shrank, Ruling R13): the next probe runs at once on it, and an issue new to
    /// it is read as an added key.
    Follow(Source),
    /// The batch closed (Ruling R21): the poll ends once every job queued before this one is
    /// done and its outcome sent; it starts no probe and no read after it.
    Drain,
}

impl PollWork {
    /// The poll's work among `work`, in order.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per kind of the poll's work, each a copy of its fields"
    )]
    pub(super) fn of(work: &[Work]) -> Vec<Self> {
        work.iter()
            .filter_map(|work| match work {
                Work::ReadReport { item, key } => Some(Self::ReadReport {
                    item: item.clone(),
                    key: key.clone(),
                }),
                Work::Comment { item, key, body } => Some(Self::Comment {
                    item: item.clone(),
                    key: key.clone(),
                    body: body.clone(),
                }),
                Work::CreateIssues { item, issues } => Some(Self::CreateIssues {
                    item: item.clone(),
                    issues: issues.clone(),
                }),
                Work::FindIssues { item, repo, since } => Some(Self::FindIssues {
                    item: item.clone(),
                    repo: repo.clone(),
                    since: since.clone(),
                }),
                Work::ReadDepends { item, key, numbers } => Some(Self::ReadDepends {
                    item: item.clone(),
                    key: key.clone(),
                    numbers: numbers.clone(),
                }),
                Work::ReadBlocker { item, key, line } => Some(Self::ReadBlocker {
                    item: item.clone(),
                    key: key.clone(),
                    line: line.clone(),
                }),
                Work::Hold(order) => Some(Self::Hold(order.clone())),
                Work::CheckHold { item, key } => Some(Self::CheckHold {
                    item: item.clone(),
                    key: key.clone(),
                }),
                Work::ReadPr { item, key } => Some(Self::ReadPr {
                    item: item.clone(),
                    key: key.clone(),
                    logs: false,
                }),
                Work::ReadLogs { item, key } => Some(Self::ReadPr {
                    item: item.clone(),
                    key: key.clone(),
                    logs: true,
                }),
                Work::Reply { item, thread, body } => Some(Self::Reply {
                    item: item.clone(),
                    thread: thread.clone(),
                    body: body.clone(),
                }),
                Work::Resolve {
                    item,
                    key,
                    pr,
                    threads,
                    ask_again,
                } => Some(Self::Resolve {
                    item: item.clone(),
                    key: key.clone(),
                    pr: pr.clone(),
                    threads: threads.clone(),
                    ask_again: ask_again.clone(),
                }),
                Work::RequestReviews {
                    item,
                    key,
                    pr,
                    head,
                    reviewers,
                } => Some(Self::RequestReviews {
                    item: item.clone(),
                    key: key.clone(),
                    pr: pr.clone(),
                    head: head.clone(),
                    reviewers: reviewers.clone(),
                }),
                Work::Merge { item, key, order } => Some(Self::Merge {
                    item: item.clone(),
                    key: key.clone(),
                    order: order.clone(),
                }),
                Work::Claim { item, key, beside } => Some(Self::Claim {
                    item: item.clone(),
                    key: key.clone(),
                    beside: *beside,
                }),
                Work::MoveDone { item, key } => Some(Self::MoveDone {
                    item: item.clone(),
                    key: key.clone(),
                }),
                Work::MoveReview { item, key } => Some(Self::MoveReview {
                    item: item.clone(),
                    key: key.clone(),
                }),
                Work::CatchUpCard { item, key, missed } => Some(Self::CatchUpCard {
                    item: item.clone(),
                    key: key.clone(),
                    missed: *missed,
                }),
                Work::HoldCard { item, key, why } => Some(Self::HoldCard {
                    item: item.clone(),
                    key: key.clone(),
                    why: why.clone(),
                }),
                Work::CloseIssue { item, key, comment } => Some(Self::CloseIssue {
                    item: item.clone(),
                    key: key.clone(),
                    comment: comment.clone(),
                }),
                Work::ReadYourPart { item, key } => Some(Self::ReadYourPart {
                    item: item.clone(),
                    key: key.clone(),
                }),
                Work::Split(order) => Some(Self::Split(order.clone())),
                Work::ReadUmbrella { item, key } => Some(Self::ReadUmbrella {
                    item: item.clone(),
                    key: key.clone(),
                }),
                Work::ClassifyAgain { key, .. } => Some(Self::ClassifyAgain { key: key.clone() }),
                open @ Work::OpenPr { .. } => {
                    OpenPrJob::of(open).map(|job| Self::OpenPr(Box::new(job)))
                }
                Work::EditPr {
                    item,
                    key,
                    head,
                    title,
                    body,
                } => Some(Self::EditPr {
                    item: item.clone(),
                    key: key.clone(),
                    head: head.clone(),
                    title: title.clone(),
                    body: body.clone(),
                }),
                Work::StartCi {
                    item,
                    key,
                    pr,
                    head,
                } => Some(Self::StartCi {
                    item: item.clone(),
                    number: key.number,
                    pr: pr.clone(),
                    head: head.clone(),
                }),
                Work::SubmitReview {
                    item,
                    key,
                    pr,
                    commit,
                    event,
                    body,
                    threads,
                    draft,
                } => Some(Self::SubmitReview {
                    item: item.clone(),
                    key: key.clone(),
                    pr: pr.clone(),
                    commit: commit.clone(),
                    event: *event,
                    body: body.clone(),
                    threads: threads.clone(),
                    draft: *draft,
                }),
                branch @ (Work::ReadBranch { .. } | Work::DeleteBranch { .. }) => {
                    Self::branch_job(branch)
                }
                _ => None,
            })
            .collect()
    }

    /// The job of a [`Work::ReadBranch`] or a [`Work::DeleteBranch`] (P2 Task 9); none for any
    /// other work.
    fn branch_job(work: &Work) -> Option<Self> {
        match work {
            Work::ReadBranch { item, repo, branch } => Some(Self::ReadBranch {
                item: item.clone(),
                repo: repo.clone(),
                branch: branch.clone(),
            }),
            Work::DeleteBranch {
                item,
                repo,
                branch,
                head,
            } => Some(Self::DeleteBranch {
                item: item.clone(),
                repo: repo.clone(),
                branch: branch.clone(),
                head: head.clone(),
            }),
            _ => None,
        }
    }

    /// Whether `outcome` is the result of a [`PollWork`] (not a probe's). A
    /// [`WorkOutcome::PrRead`] is not counted here: a probe's moved line reads a PR too, so the
    /// Run counts its [`PollWork::ReadPr`]s by PR ([`PollWork::pr_job`]).
    pub(super) fn landed(outcome: &WorkOutcome) -> bool {
        matches!(
            outcome,
            WorkOutcome::ReportRead { .. }
                | WorkOutcome::Commented { .. }
                | WorkOutcome::IssueMade { last: true, .. }
                | WorkOutcome::IssuesFound { .. }
                | WorkOutcome::Blockers { .. }
                | WorkOutcome::Held { .. }
                | WorkOutcome::HoldChecked { .. }
                | WorkOutcome::Resolved { .. }
                | WorkOutcome::Replied { .. }
                | WorkOutcome::ReviewsRequested { .. }
                | WorkOutcome::MergeTried { .. }
                | WorkOutcome::Moved { .. }
                | WorkOutcome::CardCaughtUp { .. }
                | WorkOutcome::IssueClosed { .. }
                | WorkOutcome::UmbrellaRead { .. }
                | WorkOutcome::YourPartRead { .. }
                | WorkOutcome::Split { .. }
                | WorkOutcome::PrOpened { .. }
                | WorkOutcome::PrEdited { .. }
                | WorkOutcome::CiStarted { .. }
                | WorkOutcome::ReviewSent { .. }
                | WorkOutcome::BranchRead { .. }
                | WorkOutcome::BranchDeleted { .. }
        )
    }

    /// Whether its outcome is a probe's ([`PollWork::ClassifyAgain`]): no [`Self::landed`]
    /// outcome counts it down, so the Run must not count it up.
    pub(super) fn lands_as_a_probe(&self) -> bool {
        matches!(
            self,
            Self::ClassifyAgain { .. } | Self::Follow(_) | Self::Drain
        )
    }

    /// Whether the Run counts it as a job its settling waits for: not an Item read again
    /// ([`Self::lands_as_a_probe`]), and not a claim ([`PollWork::Claim`]), whose outcome writes
    /// history lines only and must not hold the Run (spec §9.1: no outcome of the claim blocks
    /// or delays the start), however long GitHub holds its writes back. So [`Self::landed`]
    /// does not count a [`WorkOutcome::Claimed`] down.
    pub(super) fn counted(&self) -> bool {
        !matches!(
            self,
            Self::ClassifyAgain { .. } | Self::Claim { .. } | Self::Follow(_) | Self::Drain
        )
    }

    /// The Item and PR number of a [`PollWork::ReadPr`].
    pub(super) fn pr_job(&self) -> Option<(ItemId, u32)> {
        match self {
            Self::ReadPr { item, key, .. } => Some((item.clone(), key.number)),
            _ => None,
        }
    }
}

/// What a [`PollWork::OpenPr`] opens: [`Work::OpenPr`]'s fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenPrJob {
    item: ItemId,
    repo: RepoName,
    key: Option<IssueKey>,
    branch: String,
    base: Option<String>,
    title: String,
    body: String,
    ai: Option<AiReviewer>,
}

impl OpenPrJob {
    /// The job of a [`Work::OpenPr`]; none for any other work.
    fn of(work: &Work) -> Option<Self> {
        let Work::OpenPr {
            item,
            repo,
            key,
            branch,
            base,
            title,
            body,
            ai,
        } = work
        else {
            return None;
        };
        Some(Self {
            item: item.clone(),
            repo: repo.clone(),
            key: key.clone(),
            branch: branch.clone(),
            base: base.clone(),
            title: title.clone(),
            body: body.clone(),
            ai: *ai,
        })
    }
}

/// The cards the write guard kept from moving, by key, with the Status each had then.
pub(super) type Guarded = BTreeMap<IssueKey, Option<String>>;

impl Poll {
    /// `repo`'s Setup as the actor last told it.
    fn setup(&self, repo: &RepoName) -> ResolvedSetup {
        self.setups.borrow().setup(repo)
    }

    /// The poll of the Run `begin` began, whose start step saw `seen` and read `read`: the
    /// Items it holds a rating for are the carried ones (`begin.rated`), and the cards its
    /// On Hold step moved are On Hold.
    pub(super) fn new(
        github: GithubClient,
        hosts: HostTokens,
        begin: &Begin,
        seen: Seen,
        read: &BoardRead,
        parked: watch::Receiver<BTreeSet<ItemId>>,
        setups: watch::Receiver<SetupBook>,
    ) -> Self {
        let missed_at_start = unlisted_at_start(begin, &seen.items);
        let mut poll = Self {
            github,
            hosts,
            scope: begin.scope.clone(),
            me: seen.me,
            viewer: None,
            setups,
            elsewhere: watch::channel(BTreeSet::new()).1,
            board: read.board.clone(),
            items: seen.items,
            issues: seen.issues,
            held: BTreeSet::new(),
            parked,
            rated: Arc::new(Mutex::new(begin.rated.keys().cloned().collect())),
            baseline: None,
            missed_at_start,
            guarded: guarded_by(&read.holds, &read.rows),
            work: None,
            commented: BTreeSet::new(),
            prs: None,
            prs_seen: BTreeSet::new(),
            prs_due: VecDeque::new(),
            landing: None,
            landing_awaited: false,
            reviews: ReviewWrites::default(),
            again: BTreeSet::new(),
            no_checks_read: BTreeSet::new(),
            no_checks_next: Vec::new(),
            repo_ids: BTreeMap::new(),
        };
        let moved = moved_by(&read.holds);
        let book = poll.setups.borrow().clone();
        remember_moves(&mut poll.items, &moved, &book);
        poll.held = poll.held_of(&read.rows, &moved);
        poll
    }

    /// The poll of a resumed Run that was boarded, before its board read (3B-U6): it knows no
    /// scope's Items, and reads only the followed PRs' lines and facts, and the work the Run hands
    /// it, until `landing` brings the poll that read made.
    pub(super) fn before_the_board(
        github: GithubClient,
        hosts: HostTokens,
        begin: &Begin,
        parked: watch::Receiver<BTreeSet<ItemId>>,
        setups: watch::Receiver<SetupBook>,
        landing: oneshot::Receiver<Poll>,
    ) -> Self {
        Self {
            github,
            hosts,
            scope: begin.scope.clone(),
            me: String::new(),
            viewer: None,
            setups,
            elsewhere: watch::channel(BTreeSet::new()).1,
            board: None,
            items: Vec::new(),
            issues: BTreeMap::new(),
            held: BTreeSet::new(),
            parked,
            rated: Arc::new(Mutex::new(begin.rated.keys().cloned().collect())),
            baseline: None,
            missed_at_start: Vec::new(),
            guarded: BTreeMap::new(),
            work: None,
            commented: BTreeSet::new(),
            prs: None,
            prs_seen: BTreeSet::new(),
            prs_due: VecDeque::new(),
            landing: Some(landing),
            landing_awaited: true,
            reviews: ReviewWrites::default(),
            again: BTreeSet::new(),
            no_checks_read: BTreeSet::new(),
            no_checks_next: Vec::new(),
            repo_ids: BTreeMap::new(),
        }
    }

    /// The executor's poll (Ruling R18, `super::executor`): it probes nothing and follows no PR;
    /// it does the GitHub writes of no source's board the executor hands it on `work` (a merge,
    /// a review write, a reply, an issue's close, a branch's read and delete, an umbrella's
    /// children, a Research Item's issue comments), whichever batch the Item is in, so a close never drops
    /// one in flight. "Me" is the hosts' GitHub login.
    pub(super) fn writes_only(
        github: GithubClient,
        hosts: HostTokens,
        setups: watch::Receiver<SetupBook>,
        work: mpsc::UnboundedReceiver<PollWork>,
    ) -> Self {
        let (_, parked) = watch::channel(BTreeSet::new());
        Self {
            github,
            me: hosts.github_login().unwrap_or_default(),
            hosts,
            scope: Source::List { refs: Vec::new() },
            viewer: None,
            setups,
            elsewhere: watch::channel(BTreeSet::new()).1,
            board: None,
            items: Vec::new(),
            issues: BTreeMap::new(),
            held: BTreeSet::new(),
            parked,
            rated: Arc::default(),
            baseline: None,
            missed_at_start: Vec::new(),
            guarded: BTreeMap::new(),
            work: Some(work),
            commented: BTreeSet::new(),
            prs: None,
            prs_seen: BTreeSet::new(),
            prs_due: VecDeque::new(),
            landing: None,
            landing_awaited: false,
            reviews: ReviewWrites::default(),
            again: BTreeSet::new(),
            no_checks_read: BTreeSet::new(),
            no_checks_next: Vec::new(),
            repo_ids: BTreeMap::new(),
        }
    }

    /// Does each job the executor hands it ([`Self::writes_only`]), in order, each outcome sent
    /// on `out`, until the channel or `out` closes.
    pub(super) async fn serve_jobs(mut self, out: mpsc::UnboundedSender<WorkOutcome>) {
        let mut work = self.work.take();
        while let Some(job) = next_job(&mut work).await {
            if self.me.is_empty() {
                self.me = self.hosts.github_login().unwrap_or_default();
            }
            if !self.job(job, &out).await {
                return;
            }
        }
    }

    /// Takes what the board read made (`read`, [`Self::new`]'s), keeping what the Run gave it
    /// and the reads due. The next probe is the baseline, as for any Board commit.
    fn land(&mut self, read: Poll) {
        self.me = read.me;
        self.board = read.board;
        self.items = read.items;
        self.issues = read.issues;
        self.held = read.held;
        self.guarded = read.guarded;
        self.baseline = None;
        self.missed_at_start = read.missed_at_start;
        self.landing_awaited = false;
    }

    /// The followed PRs' lines alone, while the board has not read (3B-U6): each new or moved one
    /// is due. Nothing is asked of GitHub before a login names the token's host (a call before it
    /// backs off as `unreachable`), and a line that does not read is logged and read again.
    async fn pulls_tick(&mut self) {
        if !self.knows_its_login() {
            return;
        }
        let followed = self.followed();
        let pulls: Vec<PrKey> = followed.values().cloned().collect();
        let probed = probe_pulls_only(&self.github, &pulls).await;
        let mut probe = probed.probe;
        for (repo, error) in &probed.unread {
            tracing::warn!(%repo, ?error, "the PR lines did not read: the last probe's are kept");
        }
        let failed: BTreeSet<(ItemId, u32)> = followed
            .values()
            .filter(|key| probed.unread.contains_key(&key.repo))
            .map(|key| (key.item.clone(), key.number))
            .collect();
        let before = self.baseline.take().unwrap_or_default();
        probe.keep_pulls(&before, |item, number| {
            failed.contains(&(item.clone(), number))
        });
        // No search ran: the review lines are the last search's, so none reads as gone.
        probe.keep_reviews(&before);
        let moved = probe_diff(&before, &probe).pulls;
        self.queue_pulls(&followed, &moved);
        self.baseline = Some(probe);
    }

    /// Whether the GitHub host's login is known, which before the board read this poll asks of
    /// the hosts itself: a facts read judges its PR by it.
    fn knows_its_login(&mut self) -> bool {
        if self.me.is_empty() {
            self.me = self.hosts.github_login().unwrap_or_default();
        }
        !self.me.is_empty()
    }

    /// The Items it holds a rating for, which the loop adds to ([`holds_rating`]).
    pub(super) fn rated(&self) -> Rated {
        Arc::clone(&self.rated)
    }

    /// Probes until the task is aborted, each result sent on `out`; between probes, does the
    /// work the Run hands it ([`PollWork`]) as it comes, each outcome sent on `out` too.
    pub(super) async fn run(mut self, out: mpsc::UnboundedSender<WorkOutcome>) {
        // The reason of the last `BoardUnread`, sent once per distinct reason; the next probe
        // that reads forgets it, and its commit clears the error (3B-U4, Ruling 3B-P13).
        let mut unread: Option<String> = None;
        let mut work = self.work.take();
        let mut landing = self.landing.take();
        loop {
            // Before the board read only the PRs are followed (3B-U6): the start step's read says
            // why the board does not read.
            if landing.is_some() {
                self.pulls_tick().await;
                if !self.probe_reads(&out).await {
                    return;
                }
                let until = tokio::time::Instant::now() + self.interval();
                loop {
                    match next_before_the_board(until, &mut work, &mut landing).await {
                        BeforeTheBoard::Slept => break,
                        // A closed batch (Ruling R21): every job before it is done.
                        BeforeTheBoard::Job(job) if matches!(*job, PollWork::Drain) => return,
                        BeforeTheBoard::Job(job) => {
                            if !self.job(*job, &out).await {
                                return;
                            }
                        }
                        BeforeTheBoard::Landed(read) => {
                            landing = None;
                            if let Ok(read) = read {
                                self.land(read);
                            }
                            break;
                        }
                    }
                }
                continue;
            }
            let wait = match self.tick().await {
                Ok(outcome) => {
                    unread = None;
                    if out.send(outcome).is_err() || !self.probe_reads(&out).await {
                        return;
                    }
                    self.interval()
                }
                Err(ReadError::Wait(state)) => {
                    let reset = match &state {
                        GithubState::Limited { until, .. } => Some(until.clone()),
                        GithubState::Ok | GithubState::Unreachable { .. } => None,
                    };
                    tracing::info!(?state, "the probe waits for GitHub");
                    reset
                        .as_ref()
                        .map_or_else(|| self.interval(), |until| self.until(until))
                }
                Err(ReadError::Permanent(reason)) => {
                    tracing::warn!(reason, "a probe failed; the next comes at the interval");
                    if unread.as_ref() != Some(&reason) {
                        let outcome = WorkOutcome::BoardUnread {
                            reason: reason.clone(),
                        };
                        if out.send(outcome).is_err() {
                            return;
                        }
                        unread = Some(reason);
                    }
                    if !self.probe_reads(&out).await {
                        return;
                    }
                    self.interval()
                }
            };
            let until = tokio::time::Instant::now() + wait;
            loop {
                tokio::select! {
                    () = tokio::time::sleep_until(until) => break,
                    Some(job) = next_job(&mut work) => {
                        // A closed batch (Ruling R21): the jobs before it are done, and no
                        // probe starts again.
                        if matches!(job, PollWork::Drain) {
                            return;
                        }
                        let now = job.lands_as_a_probe();
                        if !self.job(job, &out).await {
                            return;
                        }
                        // An Item read again: the probe that reads it runs now.
                        if now {
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Does `job` and sends what came of it on `out`; a facts read is queued and read at once
    /// as a user read. `false` once `out` is gone.
    async fn job(&mut self, job: PollWork, out: &mpsc::UnboundedSender<WorkOutcome>) -> bool {
        // A Research Item's issues: each result is sent as it lands (Ruling R24), so a crash in
        // the middle keeps the numbers made; the last one counts the job as landed.
        if let PollWork::CreateIssues { item, issues } = job {
            let count = issues.len();
            for (k, (index, issue)) in issues.into_iter().enumerate() {
                let outcome = writes::open_issue(&self.github, &issue).await;
                if let Err(reason) = &outcome {
                    tracing::warn!(%item, reason, "an issue of the research was refused");
                }
                let made = WorkOutcome::IssueMade {
                    item: item.clone(),
                    index,
                    outcome,
                    last: k + 1 == count,
                };
                if out.send(made).is_err() {
                    return false;
                }
            }
            return true;
        }
        match self.work_on(job).await {
            Some(outcome) => out.send(outcome).is_ok(),
            None => self.read_due(out).await,
        }
    }

    /// Does `job` and says what came of it; a facts read ([`PollWork::ReadPr`]) is only
    /// queued (none), and [`Self::read_due`] reads it.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per kind of the poll's work, each a call"
    )]
    async fn work_on(&mut self, job: PollWork) -> Option<WorkOutcome> {
        let outcome = match job {
            PollWork::ReadReport { item, key } => {
                let posted = patiently(&self.github, None, || {
                    issue_comments(&self.github, &key.repo, key.number, CallKind::UserRead)
                })
                .await
                .map(|comments| research::posted(&comments, &self.me));
                if let Err(reason) = &posted {
                    tracing::warn!(%item, reason, "the issue's comments did not read");
                }
                WorkOutcome::ReportRead { item, posted }
            }
            PollWork::Comment { item, key, body } => {
                let outcome = writes::comment(&self.github, &key, &body).await;
                match &outcome {
                    // The comment moved the issue's `updatedAt`: that move is the poll's own.
                    Ok(WriteOutcome::Sent) if self.baseline.is_some() => {
                        self.commented.insert(key.clone());
                    }
                    Ok(_) => {}
                    Err(reason) => {
                        tracing::warn!(%item, reason, "the report comment was refused");
                    }
                }
                WorkOutcome::Commented {
                    item,
                    number: key.number,
                    outcome,
                }
            }
            PollWork::FindIssues { item, repo, since } => {
                let found = issues_made_since(&self.github, &repo, &self.me, &since)
                    .await
                    .map_err(|error| error.to_string());
                if let Err(reason) = &found {
                    tracing::warn!(%item, reason, "the issues made did not read");
                }
                WorkOutcome::IssuesFound { item, found }
            }
            PollWork::ReadDepends { item, key, numbers } => {
                let open = self.read_depends(&key, &numbers).await;
                if let Err(reason) = &open {
                    tracing::warn!(%item, reason, "the dependsOn did not read");
                }
                WorkOutcome::Blockers {
                    item,
                    source: BlockerSource::DependsOn,
                    open,
                    open_in: None,
                    unreadable: None,
                }
            }
            PollWork::ReadBlocker { item, key, line } => {
                let (open, open_in, unreadable) = self.read_blocker(&key, &line).await;
                if let Err(reason) = &open {
                    tracing::warn!(%item, reason, "the blocker did not read");
                }
                WorkOutcome::Blockers {
                    item,
                    source: BlockerSource::Worker(line.reason),
                    open,
                    open_in,
                    unreadable,
                }
            }
            PollWork::Hold(order) => {
                let writes = self.hold(&order).await;
                WorkOutcome::Held {
                    item: order.item,
                    writes,
                }
            }
            PollWork::CheckHold { item, key } => {
                let found = self.check_hold(&key).await;
                if let Err(reason) = &found {
                    tracing::warn!(%item, reason, "the On Hold writes could not be checked");
                }
                WorkOutcome::HoldChecked { item, found }
            }
            PollWork::ReadPr { item, key, logs } => {
                self.queue_read(item, key, CallKind::UserRead, logs);
                return None;
            }
            // Read by the next probe, which the loop runs at once.
            PollWork::ClassifyAgain { key } => {
                self.again.insert(key);
                return None;
            }
            PollWork::Follow(scope) => {
                self.scope = scope;
                return None;
            }
            // `run` ends at it, before any job; a Research Item's issues are sent one by one as
            // they land ([`Self::job`], Ruling R24).
            PollWork::Drain | PollWork::CreateIssues { .. } => return None,
            job @ (PollWork::Resolve { .. }
            | PollWork::RequestReviews { .. }
            | PollWork::Reply { .. }) => self.review_write(job).await?,
            PollWork::Merge { item, key, order } => self.merge(item, &key, order).await,
            PollWork::Claim { item, key, beside } => self.claim(item, &key, beside).await,
            PollWork::MoveDone { item, key } => self.move_to_done(item, &key).await,
            PollWork::MoveReview { item, key } => self.move_to_review(item, &key).await,
            PollWork::CatchUpCard { item, key, missed } => self.catch_up(item, &key, missed).await,
            PollWork::HoldCard { item, key, why } => {
                let hold = self.move_to_hold(&item, &key, &why).await;
                // Its own move never wakes the poll, as the On Hold step's does not.
                self.own_hold(
                    &key,
                    &HoldWrites {
                        moved: Some(hold.clone()),
                        ..HoldWrites::default()
                    },
                );
                WorkOutcome::HoldMoved { item, hold }
            }
            PollWork::ReadUmbrella { item, key } => self.read_umbrella(item, &key).await,
            PollWork::ReadYourPart { item, key } => self.read_your_part(item, &key).await,
            PollWork::Split(order) => self.split(order).await,
            PollWork::OpenPr(job) => self.open_pr(*job).await,
            PollWork::EditPr {
                item,
                key,
                head,
                title,
                body,
            } => {
                let outcome =
                    publish::edit(&self.github, &key.repo, (&head, key.number), &title, &body)
                        .await;
                if let Err(reason) = &outcome {
                    tracing::warn!(%item, reason, "the PR was not edited");
                }
                WorkOutcome::PrEdited {
                    item,
                    key,
                    title,
                    outcome,
                }
            }
            PollWork::StartCi {
                item,
                number,
                pr,
                head,
            } => {
                let outcome = writes::start_ci(&self.github, &pr).await;
                if let Err(reason) = &outcome {
                    tracing::warn!(%item, number, reason, "CI was not started");
                }
                WorkOutcome::CiStarted {
                    item,
                    number,
                    head,
                    outcome,
                }
            }
            PollWork::SubmitReview {
                item,
                key,
                pr,
                commit,
                event,
                body,
                threads,
                draft,
            } => {
                let result = writes::submit_review(
                    &self.github,
                    &key,
                    &pr,
                    (&commit, event, draft),
                    (&body, &threads),
                )
                .await;
                if let Err(error) = &result {
                    tracing::warn!(%item, number = key.number, ?error, "the review was not sent");
                }
                WorkOutcome::ReviewSent {
                    item,
                    commit,
                    event,
                    result,
                }
            }
            job @ (PollWork::ReadBranch { .. } | PollWork::DeleteBranch { .. }) => {
                self.branch_work(job).await?
            }
            PollWork::CloseIssue { item, key, comment } => {
                self.close_issue(item, &key, comment.as_deref()).await
            }
        };
        Some(outcome)
    }

    /// Closes the issue `key` of Item `item`, `comment` first when one is given
    /// ([`PollWork::CloseIssue`]).
    async fn close_issue(
        &self,
        item: ItemId,
        key: &IssueKey,
        comment: Option<&str>,
    ) -> WorkOutcome {
        let outcome = writes::close(&self.github, key, comment).await;
        if let Err(reason) = &outcome {
            tracing::warn!(%item, number = key.number, reason, "the issue was not closed");
        }
        WorkOutcome::IssueClosed {
            item,
            number: key.number,
            outcome,
        }
    }

    /// Does a remote branch's job (P2 Task 9): the branch of a refused first push read
    /// ([`PollWork::ReadBranch`]), or a merged PR's head branch deleted
    /// ([`PollWork::DeleteBranch`]); none for any other job.
    async fn branch_work(&self, job: PollWork) -> Option<WorkOutcome> {
        match job {
            PollWork::ReadBranch { item, repo, branch } => {
                let read = publish::read_branch(&self.github, &repo, &branch).await;
                if let Err(reason) = &read {
                    tracing::warn!(%item, branch, reason, "the branch did not read");
                }
                Some(WorkOutcome::BranchRead { item, branch, read })
            }
            PollWork::DeleteBranch {
                item,
                repo,
                branch,
                head,
            } => {
                let outcome = publish::delete_head(&self.github, &repo, &branch, &head).await;
                if let Err(reason) = &outcome {
                    tracing::warn!(%item, branch, reason, "the branch was not deleted");
                }
                Some(WorkOutcome::BranchDeleted {
                    item,
                    branch,
                    outcome,
                })
            }
            _ => None,
        }
    }

    /// Reads the children of the umbrella Item `item` (`key`; Task 14), sat out while GitHub
    /// holds it back.
    async fn read_umbrella(&self, item: ItemId, key: &IssueKey) -> WorkOutcome {
        let children = patiently(&self.github, None, || {
            umbrella_children(&self.github, &key.repo, key.number, CallKind::UserRead)
        })
        .await;
        if let Err(reason) = &children {
            tracing::warn!(%item, reason, "the umbrella's children did not read");
        }
        WorkOutcome::UmbrellaRead { item, children }
    }

    /// Does a followed PR's review write (Task 10): the agreed threads resolved and the AI
    /// reviewer asked again ([`PollWork::Resolve`]), or the stale approvals asked again
    /// ([`PollWork::RequestReviews`]); none for any other job.
    async fn review_write(&mut self, job: PollWork) -> Option<WorkOutcome> {
        match job {
            PollWork::Resolve {
                item,
                key,
                pr,
                threads,
                ask_again,
            } => {
                let left = self.reviews.threads_left(&threads);
                let ask = self.reviews.ask_left(ask_again);
                let (threads, ask_again) =
                    writes::resolve(&self.github, &pr, &left, ask.as_ref()).await;
                self.reviews.resolved(&threads);
                if let (Some(ask), Some((_, Ok(_)))) = (&ask, &ask_again) {
                    self.reviews.asked_on(ask);
                }
                for (thread, outcome) in &threads {
                    if let Err(reason) = outcome {
                        tracing::warn!(%item, %thread, reason, "a thread was not resolved");
                    }
                }
                Some(WorkOutcome::Resolved {
                    item,
                    number: key.number,
                    threads,
                    ask_again,
                })
            }
            PollWork::RequestReviews {
                item,
                key,
                pr,
                head,
                reviewers,
            } => {
                let reviewers = self.reviews.reviewers_left(&head, reviewers);
                let ids: Vec<ReviewerId> = reviewers.iter().map(|(_, id)| id.clone()).collect();
                let logins: Vec<String> = reviewers.into_iter().map(|(login, _)| login).collect();
                let outcome = if ids.is_empty() {
                    Ok(WriteOutcome::Sent)
                } else {
                    writes::re_request(&self.github, &pr, &ids).await
                };
                match &outcome {
                    Ok(_) => self.reviews.asked_again(&head, &logins),
                    Err(reason) => {
                        tracing::warn!(%item, reason, "the reviewers were not asked again");
                    }
                }
                Some(WorkOutcome::ReviewsRequested {
                    item,
                    number: key.number,
                    logins,
                    head,
                    outcome,
                })
            }
            PollWork::Reply { item, thread, body } => {
                let outcome = writes::reply(&self.github, &thread, &body).await;
                if let Err(reason) = &outcome {
                    tracing::warn!(%item, %thread, reason, "a reply was not posted");
                }
                Some(WorkOutcome::Replied {
                    item,
                    thread,
                    outcome,
                })
            }
            _ => None,
        }
    }

    /// The merge of `item`'s PR `key` (Task 12): its facts read again as a user read, then
    /// `pr_merge::recheck` on that read: another head is refused without a call
    /// (`HEAD_MOVED`), a head no longer ready (or a PR no longer open) is not tried, and only
    /// the same ready head is merged, with `expectedHeadOid` ([`writes::merge`]). A read
    /// that failed is not tried ([`MergeOutcome::Unread`], with its reason): it holds no head.
    async fn merge(&self, item: ItemId, key: &PrKey, order: MergeOrder) -> WorkOutcome {
        let me = Some(self.me.as_str()).filter(|me| !me.is_empty());
        let read = patiently(&self.github, None, || {
            read_pr(&self.github, &key.repo, key.number, CallKind::UserRead)
        })
        .await
        .map(|node| facts_of(&node, me));
        let outcome = match read {
            Ok(PrRead::Open(facts)) => match pr_merge::recheck(&facts, &order) {
                Recheck::Merge => Some(writes::merge(&self.github, &order).await),
                Recheck::Moved => Some(MergeOutcome::Refused(pr_merge::HEAD_MOVED.to_owned())),
                Recheck::NotReady => None,
            },
            Ok(PrRead::Merged { .. } | PrRead::Closed) => None,
            // Not tried, and no head held: the next read tries again (final review I5).
            Err(reason) => Some(MergeOutcome::Unread(reason)),
        };
        match &outcome {
            Some(MergeOutcome::Refused(reason)) => {
                tracing::warn!(%item, number = key.number, reason, "the merge was refused");
            }
            Some(MergeOutcome::Unread(reason)) => {
                tracing::warn!(%item, number = key.number, reason, "the merge's read failed: not tried");
            }
            Some(MergeOutcome::Merged | MergeOutcome::Guarded) | None => {}
        }
        WorkOutcome::MergeTried {
            item,
            number: key.number,
            head: order.head,
            outcome,
        }
    }

    /// Reads the log tail of each failing GitHub Actions check of `facts` (P1 Task 11, fact F11),
    /// the last `follow::LOG_LINES` lines, or why it did not read: one try each, so a checks
    /// round is never held by a log.
    async fn read_logs(&self, repo: &RepoName, facts: &mut PrFacts) {
        for check in &mut facts.failing_checks {
            let Some(job) = check.job.filter(|_| check.log.is_none()) else {
                continue;
            };
            let tail = job_log_tail(&self.github, repo, job, LOG_LINES)
                .await
                .map_err(|error| error.to_string());
            if let Err(reason) = &tail {
                tracing::warn!(%repo, job, reason, "a job's log did not read");
            }
            check.log = Some(tail);
        }
    }

    /// Queues the facts read of the PR `key` of `item` as a call of `kind`, once while it is
    /// due; the Run's read of a PR a probe already queued makes that read the Run's.
    fn queue_read(&mut self, item: ItemId, key: PrKey, kind: CallKind, logs: bool) {
        let queued = self
            .prs_due
            .iter_mut()
            .find(|due| due.item == item && due.key.number == key.number);
        match queued {
            Some(due) => {
                if kind == CallKind::UserRead {
                    due.kind = kind;
                }
                due.logs |= logs;
            }
            None => self.prs_due.push_back(DueRead {
                item,
                key,
                kind,
                logs,
            }),
        }
    }

    /// The PRs the Run follows now.
    fn followed(&self) -> BTreeMap<ItemId, PrKey> {
        self.prs
            .as_ref()
            .map(|prs| prs.borrow().clone())
            .unwrap_or_default()
    }

    /// Queues a facts read of each followed PR whose line is new to the baseline or changed
    /// (`pulls`), and of each PR followed anew since the last probe.
    fn queue_pulls(&mut self, followed: &BTreeMap<ItemId, PrKey>, pulls: &[(ItemId, u32)]) {
        for (item, key) in followed {
            let moved = pulls
                .iter()
                .any(|(moved, number)| *moved == key.item && *number == key.number);
            let new = !self.prs_seen.contains(&(item.clone(), key.number));
            if moved || new {
                self.queue_read(item.clone(), key.clone(), CallKind::Probe, false);
            }
        }
        self.prs_seen = followed
            .iter()
            .map(|(item, key)| (item.clone(), key.number))
            .collect();
    }

    /// Reads the facts of the PRs due, each sent on `out` as one [`WorkOutcome::PrRead`]: the
    /// Run's ([`CallKind::UserRead`]) all at once, patiently, as any user read (the Run
    /// settles only once they landed); then the probe's, as many as the budget above the
    /// reserve holds now (`pr_reads_now`), the rest staying for the next poll, and one GitHub
    /// holds back staying due. A followed PR read at `UNKNOWN`
    /// ([`PrRead::awaits_mergeability`]) is due again, as a probe's read, so its settling, which
    /// moves no probe line, is read at the next poll. `false` once `out` is closed.
    async fn read_due(&mut self, out: &mpsc::UnboundedSender<WorkOutcome>) -> bool {
        // Before the board read no login may be known yet (3B-U6): they stay due.
        if !self.knows_its_login() && self.landing_awaited {
            return true;
        }
        let mut again: Vec<(ItemId, PrKey)> = Vec::new();
        let (users, probes) = std::mem::take(&mut self.prs_due)
            .into_iter()
            .partition::<Vec<_>, _>(|due| due.kind == CallKind::UserRead);
        self.prs_due = probes.into();
        for DueRead {
            item, key, logs, ..
        } in users
        {
            let me = Some(self.me.as_str()).filter(|me| !me.is_empty());
            let asked = self.github.now();
            let mut read = patiently(&self.github, None, || {
                read_pr(&self.github, &key.repo, key.number, CallKind::UserRead)
            })
            .await
            .map(|node| fetched_at(facts_of(&node, me), asked));
            if logs && let Ok(PrRead::Open(facts)) = &mut read {
                self.read_logs(&key.repo, facts).await;
            }
            if let Err(reason) = &read {
                tracing::warn!(%item, number = key.number, reason, "a PR's facts did not read");
            }
            if read.as_ref().is_ok_and(PrRead::awaits_mergeability) {
                again.push((item.clone(), key.clone()));
            } else if self.first_with_no_checks(&item, &read) {
                self.no_checks_next.push((item.clone(), key.clone()));
            }
            let outcome = WorkOutcome::PrRead {
                item,
                number: key.number,
                read,
            };
            if out.send(outcome).is_err() {
                return false;
            }
        }
        let now = self.github.now();
        let budget = self
            .github
            .budget(Resource::Graphql)
            .filter(|budget| !budget.expired(&now));
        let cost = self
            .github
            .last_cost(PR_FACTS_OPERATION)
            .unwrap_or(FIRST_PR_COST);
        let reads = pr_reads_now(budget, cost, self.prs_due.len());
        for _ in 0..reads {
            let Some(due) = self.prs_due.pop_front() else {
                break;
            };
            let (item, key) = (&due.item, &due.key);
            let me = Some(self.me.as_str()).filter(|me| !me.is_empty());
            let asked = self.github.now();
            let read = match read_pr(&self.github, &key.repo, key.number, CallKind::Probe).await {
                Ok(node) => Ok(fetched_at(facts_of(&node, me), asked)),
                Err(ReadError::Permanent(reason)) => {
                    tracing::warn!(%item, number = key.number, reason, "a PR's facts did not read");
                    Err(reason)
                }
                Err(ReadError::Wait(state)) => {
                    tracing::info!(?state, "the PR reads wait for GitHub");
                    self.prs_due.push_front(due);
                    break;
                }
            };
            if read.as_ref().is_ok_and(PrRead::awaits_mergeability) {
                again.push((due.item.clone(), due.key.clone()));
            } else if self.first_with_no_checks(&due.item, &read) {
                self.no_checks_next
                    .push((due.item.clone(), due.key.clone()));
            }
            let outcome = WorkOutcome::PrRead {
                item: due.item,
                number: due.key.number,
                read,
            };
            if out.send(outcome).is_err() {
                return false;
            }
        }
        // After the reads, so this call reads none of them twice; a PR the Run stopped following
        // is not read for ever.
        let followed = self.followed();
        for (item, key) in again {
            if followed
                .get(&item)
                .is_some_and(|now| now.number == key.number)
            {
                self.queue_read(item, key, CallKind::Probe, false);
            }
        }
        true
    }

    /// The reads at a probe's tick: the zero-checks heads read before it queued again first
    /// ([`Self::no_checks_next`]), then [`Self::read_due`]. A job's read (a user's action) does
    /// not release them, so the second read of such a head is a probe interval after the first.
    async fn probe_reads(&mut self, out: &mpsc::UnboundedSender<WorkOutcome>) -> bool {
        let followed = self.followed();
        for (item, key) in std::mem::take(&mut self.no_checks_next) {
            if followed
                .get(&item)
                .is_some_and(|now| now.number == key.number)
            {
                self.queue_read(item, key, CallKind::Probe, false);
            }
        }
        self.read_due(out).await
    }

    /// Whether `read` of `item`'s PR is the first with zero checks on its head
    /// ([`PrRead::no_checks_head`]): then it is read once more at the next probe (final
    /// review 2).
    fn first_with_no_checks(&mut self, item: &ItemId, read: &Result<PrRead, String>) -> bool {
        read.as_ref()
            .ok()
            .and_then(PrRead::no_checks_head)
            .is_some_and(|head| self.no_checks_read.insert((item.clone(), head.to_owned())))
    }

    /// What landed of the On Hold writes on the issue `key` (`hold::HoldFound`): its
    /// comments read for the marked On Hold comment, its `blockedBy` read again, and whether
    /// its card shows the hold word (the board as the poll last read it: after a restart,
    /// the resumed Run's own read).
    async fn check_hold(&self, key: &IssueKey) -> Result<HoldFound, String> {
        let comments = patiently(&self.github, None, || {
            issue_comments(&self.github, &key.repo, key.number, CallKind::UserRead)
        })
        .await?;
        let issues = patiently(&self.github, None, || {
            read_issues_of(&self.github, std::slice::from_ref(key), CallKind::UserRead)
        })
        .await?;
        let issue = issues.get(key).and_then(Option::as_ref).ok_or_else(|| {
            format!(
                "{}#{} is not an issue this token can read",
                key.repo, key.number
            )
        })?;
        let hold = self.setup(&key.repo).status_words().hold;
        let at_hold = self
            .items
            .iter()
            .find(|item| key_of(item).as_ref() == Some(key))
            .is_some_and(|item| item.fields.status.as_deref() == Some(hold.as_str()));
        Ok(HoldFound {
            commented: hold::commented_before(&comments, &self.me),
            blocked_by: blockers_of(issue)
                .into_iter()
                .map(|(blocker, state)| (blocker, state == IssueState::Open))
                .collect(),
            at_hold,
        })
    }

    /// The open blockers among `numbers` of the Item `key` ([`open_blockers`]: its own
    /// repository's, not itself, not one its `blockedBy` holds already, readable). An Item
    /// whose card shows the hold word already asks nothing (§7).
    async fn read_depends(&self, key: &IssueKey, numbers: &[u32]) -> Result<Vec<IssueRef>, String> {
        let hold = self.setup(&key.repo).status_words().hold;
        let at_hold = self
            .items
            .iter()
            .find(|item| key_of(item).as_ref() == Some(key))
            .is_some_and(|item| item.fields.status.as_deref() == Some(hold.as_str()));
        let wanted: Vec<u32> = numbers
            .iter()
            .copied()
            .filter(|number| *number != key.number)
            .collect();
        if at_hold || wanted.is_empty() {
            return Ok(Vec::new());
        }
        let nodes = patiently(&self.github, None, || {
            issue_ids(&self.github, &key.repo, &wanted, CallKind::UserRead)
        })
        .await?
        .into_iter()
        .map(|(number, node)| (number, (node.id, node.open)))
        .collect();
        Ok(open_blockers(key, numbers, &nodes, &self.linked_of(key)))
    }

    /// What a Worker's `BLOCKED:` `line` on the issue `key` names (Task 10): the open issues
    /// it names that the token can read, not the issue itself nor one its `blockedBy` holds
    /// already; with none, the repository a new blocking issue opens in: the one the line
    /// names when it reads with issues on and a permission (`RepoCheck`), else the issue's
    /// own, with the one named (Ruling 2C-P10). A ref in another repository whose read
    /// failed is left out, that repository returned as the unreadable one; only a failed
    /// read of the issue's own repository fails the whole read. A line that names nothing
    /// reads nothing.
    async fn read_blocker(
        &self,
        key: &IssueKey,
        line: &BlockedLine,
    ) -> (
        Result<Vec<IssueRef>, String>,
        Option<RepoName>,
        Option<RepoName>,
    ) {
        let linked = self.linked_of(key);
        let wanted: Vec<IssueKey> = line
            .issues
            .iter()
            .filter(|blocker| *blocker != key && !linked.contains(blocker))
            .cloned()
            .collect();
        let mut open = Vec::new();
        let mut dropped = None;
        if !wanted.is_empty() {
            let nodes = writes::nodes_of(&self.github, &wanted).await;
            for (blocker, node) in &nodes {
                let Err(reason) = node else { continue };
                // The Item's own repository must read; another one's refs are left out,
                // and the evidence names it.
                if blocker.repo == key.repo {
                    return (Err(reason.clone()), None, None);
                }
                tracing::warn!(repo = %blocker.repo, reason, "a blocker's repository did not read");
                dropped.get_or_insert_with(|| blocker.repo.clone());
            }
            for blocker in &wanted {
                if let Some(Ok(node)) = nodes.get(blocker)
                    && node.open
                {
                    open.push(IssueRef {
                        repo: blocker.repo.clone(),
                        number: blocker.number,
                        id: node.id.clone(),
                    });
                }
            }
        }
        if !open.is_empty() {
            return (Ok(open), None, dropped);
        }
        let Some(named) = line.repo.as_ref().filter(|named| **named != key.repo) else {
            return (Ok(open), Some(key.repo.clone()), dropped);
        };
        let readable = patiently(&self.github, None, || {
            repo_check(&self.github, named, CallKind::UserRead)
        })
        .await
        .ok()
        .flatten()
        .is_some_and(|repo| repo.readable && repo.issues);
        if readable {
            (Ok(open), Some(named.clone()), None)
        } else {
            (Ok(open), Some(key.repo.clone()), Some(named.clone()))
        }
    }

    /// The blockers the issue `key`'s `blockedBy` held at its last read.
    fn linked_of(&self, key: &IssueKey) -> Vec<IssueKey> {
        self.issues
            .get(key)
            .and_then(Option::as_ref)
            .map(|issue| blockers_of(issue).into_iter().map(|(key, _)| key).collect())
            .unwrap_or_default()
    }

    /// The On Hold writes of `order`, in order: the node ids read (a blocker closed since
    /// the proposal is not linked, `HoldOrder::after_reads`; every one closed: nothing is
    /// written), the new issue opened (then linked), each link, the move, the comment. Its
    /// own writes never wake it ([`Self::own_hold`]).
    async fn hold(&mut self, order: &HoldOrder) -> HoldWrites {
        let mut keys = vec![order.key.clone()];
        keys.extend(order.blockers.iter().cloned());
        let nodes = writes::nodes_of(&self.github, &keys).await;
        let mut writes = HoldWrites {
            closed: order
                .blockers
                .iter()
                .filter(|key| matches!(nodes.get(*key), Some(Ok(node)) if !node.open))
                .cloned()
                .collect(),
            ..HoldWrites::default()
        };
        let Some(order) = order.after_reads(&writes.closed) else {
            return writes;
        };
        let order = &order;
        let subject = writes::node_of(&nodes, &order.key).map(|node| node.id.clone());
        if let Some(new) = &order.new_issue {
            let opened = writes::open_issue(&self.github, new).await;
            match &opened {
                Ok(Opened::Sent { id, number }) => {
                    let linked = match &subject {
                        Ok(subject) => writes::link(&self.github, subject, id).await,
                        Err(reason) => Err(reason.clone()),
                    };
                    let key = IssueKey {
                        repo: new.repo.clone(),
                        number: *number,
                    };
                    writes.linked.push((key, linked));
                }
                Ok(Opened::Guarded) => {
                    let key = IssueKey {
                        repo: new.repo.clone(),
                        number: 0,
                    };
                    writes.linked.push((key, Ok(WriteOutcome::Guarded)));
                }
                Err(reason) => {
                    tracing::warn!(item = %order.item, reason, "the blocking issue was not opened");
                }
            }
            writes.opened = Some((new.repo.clone(), opened));
        }
        for blocker in &order.blockers {
            let linked = match (&subject, writes::node_of(&nodes, blocker)) {
                (Ok(subject), Ok(node)) => writes::link(&self.github, subject, &node.id).await,
                (Err(reason), _) => Err(reason.clone()),
                (_, Err(reason)) => Err(reason),
            };
            writes.linked.push((blocker.clone(), linked));
        }
        if order.moves_the_card(&writes.linked) {
            writes.moved = Some(self.move_to_hold(&order.item, &order.key, &order.why).await);
        } else if order.card {
            writes.moved = Some(HoldMove {
                item: order.item.clone(),
                hold: self.setup(&order.key.repo).status_words().hold,
                why: order.why.clone(),
                outcome: HoldOutcome::NotLinked,
            });
        }
        if let Some(draft) = order
            .draft
            .as_ref()
            .filter(|_| order.comments(&writes.linked))
        {
            writes.commented = Some(match &subject {
                Ok(subject) => writes::comment_on(&self.github, subject, draft).await,
                Err(reason) => Err(reason.clone()),
            });
        } else if order.draft.is_some() {
            // Not sent: the half stays to send, which a `retry` does once a link landed.
            writes.commented = Some(Err(hold::COMMENT_NOT_LINKED.to_owned()));
        }
        self.own_hold(&order.key, &writes);
        writes
    }

    /// The move of `item`'s card (its issue `key`) to its Setup's hold word, as the On Hold
    /// step moves one: a Setup that names no board, no move ([`HoldOutcome::NoSuchStatus`]).
    async fn move_to_hold(&self, item: &ItemId, key: &IssueKey, why: &str) -> HoldMove {
        let setup = self.setup(&key.repo);
        let hold = setup.status_words().hold;
        // No card found is no such Status here, as it always was for the On Hold move.
        let outcome = match self.card_for(key, &hold, setup.moves_cards()).await {
            Ok((card, board)) => {
                move_card(&self.github, None, board.as_ref(), &card, &hold, || false)
                    .await
                    .unwrap_or(HoldOutcome::NoSuchStatus)
            }
            Err(_) => HoldOutcome::NoSuchStatus,
        };
        HoldMove {
            item: item.clone(),
            hold,
            why: why.to_owned(),
            outcome,
        }
    }

    /// The card of the issue `key` to move to `status`, and the board it is on (Ruling R25):
    /// the reader's own card on its own board; else, when the reader holds no card of it (a
    /// closed batch's running Item, now loose, on the loose reader), the issue's own card, read
    /// through its project items ([`issue_cards`], [`card_to_move`]). A Setup with no board
    /// (`moves_cards` false), or cards on no board with the word, have no such Status
    /// ([`HoldOutcome::NoSuchStatus`]); an issue on no board refuses with "no card for #N", one
    /// on two or more boards with the word, none the reader's, with [`on_many_boards_line`]
    /// (Ruling R25-b), a failed read with its reason.
    async fn card_for(
        &self,
        key: &IssueKey,
        status: &str,
        moves_cards: bool,
    ) -> Result<(String, Option<BoardIds>), HoldOutcome> {
        let no_card = match card_of(&self.items, key, moves_cards) {
            Ok(card) => return Ok((card, self.board.clone())),
            Err(HoldOutcome::Refused(no_card)) => no_card,
            Err(outcome) => return Err(outcome),
        };
        let cards = patiently(&self.github, None, || {
            issue_cards(&self.github, key, CallKind::UserRead)
        })
        .await
        .map_err(HoldOutcome::Refused)?;
        let own = self.board.as_ref().map(|board| board.project_id.as_str());
        card_to_move(cards, own, status)
            .map(|found| (found.card, Some(found.board)))
            .map_err(|why| match why {
                NoCardToMove::NoCard => HoldOutcome::Refused(no_card),
                NoCardToMove::NoSuchStatus => HoldOutcome::NoSuchStatus,
                NoCardToMove::OnManyBoards { boards } => {
                    HoldOutcome::Refused(on_many_boards_line(key.number, boards))
                }
            })
    }

    /// The move of the issue `key`'s card to `status` ([`Self::card_for`]): what came of it.
    async fn move_to(&self, key: &IssueKey, status: &str, moves_cards: bool) -> HoldOutcome {
        match self.card_for(key, status, moves_cards).await {
            Ok((card, board)) => {
                move_card(&self.github, None, board.as_ref(), &card, status, || false)
                    .await
                    .unwrap_or(HoldOutcome::NoSuchStatus)
            }
            Err(outcome) => outcome,
        }
    }

    /// The move of `item`'s card (its issue `key`) to its Setup's done Status after its PR
    /// merged (Task 13), as [`Self::move_to_hold`] moves one: no board or no card, no move
    /// ([`HoldOutcome::NoSuchStatus`]). A card it moved is at that Status in its memory and
    /// its baseline, so its own move never wakes it.
    async fn move_to_done(&mut self, item: ItemId, key: &IssueKey) -> WorkOutcome {
        let setup = self.setup(&key.repo);
        let done = setup.status_words().done;
        let outcome = self.move_to(key, &done, setup.moves_cards()).await;
        if outcome == HoldOutcome::Moved {
            self.own_status(key, &done);
        }
        if let HoldOutcome::Refused(reason) = &outcome {
            tracing::warn!(%item, number = key.number, reason, "the card did not move to done");
        }
        WorkOutcome::Moved {
            item,
            status: done,
            outcome,
        }
    }

    /// The move of the umbrella `item`'s card (its issue `key`) to its Setup's review Status once
    /// every open sub-issue of it is in review (issue #42), as [`Self::move_to_done`] moves one.
    async fn move_to_review(&mut self, item: ItemId, key: &IssueKey) -> WorkOutcome {
        let setup = self.setup(&key.repo);
        let review = setup.status_words().in_review;
        let outcome = self.move_to(key, &review, setup.moves_cards()).await;
        if outcome == HoldOutcome::Moved {
            self.own_status(key, &review);
        }
        if let HoldOutcome::Refused(reason) = &outcome {
            tracing::warn!(%item, number = key.number, reason, "the card did not move to review");
        }
        WorkOutcome::Moved {
            item,
            status: review,
            outcome,
        }
    }

    /// The move of `item`'s card (its issue `key`) that its claim or its PR missed (issue #44,
    /// `card_catch_up`), to the Status `missed` names under its Setup's words, as
    /// [`Self::move_to_done`] moves one.
    async fn catch_up(&mut self, item: ItemId, key: &IssueKey, missed: Missed) -> WorkOutcome {
        let setup = self.setup(&key.repo);
        let status = missed.status(&setup.status_words()).to_owned();
        let outcome = self.move_to(key, &status, setup.moves_cards()).await;
        if outcome == HoldOutcome::Moved {
            self.own_status(key, &status);
        }
        if let HoldOutcome::Refused(reason) = &outcome {
            tracing::warn!(%item, number = key.number, reason, "the card did not catch up");
        }
        WorkOutcome::CardCaughtUp {
            item,
            status,
            missed,
            outcome,
        }
    }

    /// The open of `job`'s PR (P1 Task 10, `work::publish`): the PR opened or found, then, when
    /// there is one (or the guard held it), the Setup's reviewers minus the user and the AI
    /// reviewer asked by login (`publish::request`)
    /// (`publish::reviewers`; none for the default CODEOWNERS row: GitHub requests the code
    /// owners of the changed files itself when the ready PR opens, issue #8) and,
    /// with a board, the issue's card moved to the review word, as the claim moves one.
    async fn open_pr(&mut self, job: OpenPrJob) -> WorkOutcome {
        let order = publish::OpenOrder {
            repo: &job.repo,
            branch: &job.branch,
            base: job.base.as_deref(),
            title: &job.title,
            body: &job.body,
        };
        let opened = publish::open_pr(&self.github, &mut self.repo_ids, &order).await;
        let (opened, pr) = match opened {
            Ok((opening, pr)) => (Ok(opening), pr),
            Err(reason) => {
                tracing::warn!(item = %job.item, reason, "the PR was not opened");
                return WorkOutcome::PrOpened {
                    item: job.item,
                    branch: job.branch,
                    opened: Err(reason),
                    reviewers: None,
                    ai: None,
                    moved: None,
                    assigned: None,
                    project: None,
                };
            }
        };
        let setup = self.setup(&job.repo);
        let me = self.login().await;
        let logins = crate::domain::publish::reviewers(&setup.reviewers.value, &me);
        let (users, bot) = match &pr {
            Some(pr) => publish::request(&self.github, pr, &logins, job.ai).await,
            // Held by the guard: no PR to ask on.
            None => (
                (!logins.is_empty()).then_some(Ok(WriteOutcome::Guarded)),
                job.ai.map(|_| Ok(WriteOutcome::Guarded)),
            ),
        };
        if let Some(Err(reason)) = &users {
            tracing::warn!(item = %job.item, reason, "the reviewers were not asked");
        }
        let reviewers = users.map(|outcome| (logins, outcome));
        let ai = job.ai.zip(bot);
        let (assigned, project) = self.place(&job, &setup, pr.as_ref()).await;
        let moved = match &job.key {
            Some(key) if setup.moves_cards() => {
                let review = setup.status_words().in_review;
                let outcome = self.move_to(key, &review, true).await;
                if outcome == HoldOutcome::Moved {
                    self.own_status(key, &review);
                }
                Some((review, outcome))
            }
            _ => None,
        };
        WorkOutcome::PrOpened {
            item: job.item,
            branch: job.branch,
            opened,
            reviewers,
            ai,
            moved,
            assigned,
            project,
        }
    }

    /// The PR `pr` of `job` (none under the guard) placed (issue #32): the user added to its
    /// assignees (when the token's user read), and, with Board words, the PR added to the
    /// project of its issue's card (when the issue has one). What came of each; under the guard
    /// each is held.
    async fn place(
        &mut self,
        job: &OpenPrJob,
        setup: &ResolvedSetup,
        pr: Option<&PrNodeId>,
    ) -> (
        Option<Result<WriteOutcome, String>>,
        Option<Result<WriteOutcome, String>>,
    ) {
        let user = self.viewer.as_ref().map(|viewer| viewer.id.clone());
        let project = match &job.key {
            Some(key) if setup.moves_cards() => {
                let review = setup.status_words().in_review;
                match self.card_for(key, &review, true).await {
                    Ok((_, board)) => board.map(|board| board.project_id),
                    Err(_) => None,
                }
            }
            _ => None,
        };
        match pr {
            Some(pr) => publish::place(&self.github, pr, user.as_deref(), project.as_deref()).await,
            None => (
                user.map(|_| Ok(WriteOutcome::Guarded)),
                project.map(|_| Ok(WriteOutcome::Guarded)),
            ),
        }
    }

    /// The user's GitHub login: the token's user as read once per Run, else the start step's.
    async fn login(&mut self) -> String {
        if let Some(viewer) = &self.viewer {
            return viewer.login.clone();
        }
        let read = patiently(&self.github, None, || {
            viewer_id(&self.github, CallKind::UserRead)
        })
        .await;
        match read {
            Ok(viewer) => {
                let login = viewer.login.clone();
                self.viewer = Some(viewer);
                login
            }
            Err(reason) => {
                tracing::warn!(reason, "the token's user did not read");
                self.me.clone()
            }
        }
    }

    /// The claim of `item` (its issue `key`) before its first start (spec §9.1): the user
    /// added to the issue's assignees when the issue as last read does not hold the user
    /// ([`Self::assign`]), then, when its Setup names a board, its card moved to the
    /// in-progress Status, as [`Self::move_to_done`] moves one (no card: a "no card" refusal).
    /// Its own writes never wake it: the assign's `updatedAt` move is its own, as a comment's,
    /// and a card it moved is at that Status in its memory and its baseline. Another person's
    /// issue (issue #12) is neither assigned nor moved unless the user said Yes on the claim
    /// card (`beside`): the claim asks first.
    async fn claim(&mut self, item: ItemId, key: &IssueKey, beside: BesideOthers) -> WorkOutcome {
        let (login, assigned) = self.assign(key, beside).await;
        let setup = self.setup(&key.repo);
        let asks_first = matches!(assigned, Assigned::AsksFirst(_));
        let moved = if setup.moves_cards() && !asks_first {
            let progress = setup.status_words().in_progress;
            let outcome = self.move_to(key, &progress, true).await;
            if outcome == HoldOutcome::Moved {
                self.own_status(key, &progress);
            }
            if let HoldOutcome::Refused(reason) = &outcome {
                tracing::warn!(%item, number = key.number, reason, "the card did not move to in progress");
            }
            Some((progress, outcome))
        } else {
            None
        };
        WorkOutcome::Claimed {
            item,
            login,
            assigned,
            moved,
        }
    }

    /// The assign half of a claim: the token's user (`ViewerId`, read once per Run) added to
    /// the issue `key`'s assignees as [`assign_step`] says of the issue as last read: not when it
    /// holds the user, nor, before the user's Yes (`beside`), when other people hold it. The
    /// login, and what came of it.
    async fn assign(&mut self, key: &IssueKey, beside: BesideOthers) -> (String, Assigned) {
        let viewer = match self.viewer().await {
            Ok(viewer) => viewer,
            Err(reason) => {
                tracing::warn!(reason, "the token's user did not read");
                return (self.me.clone(), Assigned::Failed(reason));
            }
        };
        let assignees: Vec<String> = self
            .issues
            .get(key)
            .and_then(Option::as_ref)
            .map(|issue| {
                issue
                    .assignees
                    .nodes
                    .iter()
                    .map(|assignee| assignee.login.clone())
                    .collect()
            })
            .unwrap_or_default();
        match assign_step(&assignees, &viewer.login, beside) {
            AssignStep::Already => return (viewer.login, Assigned::Already),
            AssignStep::AskFirst(others) => return (viewer.login, Assigned::AsksFirst(others)),
            AssignStep::Add => {}
        }
        let assigned = match writes::assign(&self.github, key, &viewer.id).await {
            Ok(WriteOutcome::Sent) => {
                // The assign moved the issue's `updatedAt`: that move is the poll's own.
                if self.baseline.is_some() {
                    self.commented.insert(key.clone());
                }
                Assigned::Done
            }
            Ok(WriteOutcome::Guarded) => Assigned::Guarded,
            Err(reason) => {
                tracing::warn!(number = key.number, reason, "the issue was not assigned");
                Assigned::Failed(reason)
            }
        };
        (viewer.login, assigned)
    }

    /// A card this poll moved to `status`: at that Status in its memory and its baseline, so
    /// its own move never wakes it.
    fn own_status(&mut self, key: &IssueKey, status: &str) {
        if let Some(baseline) = self.baseline.as_mut() {
            baseline.set_status(key, status);
        }
        for scope_item in &mut self.items {
            if key_of(scope_item).as_ref() == Some(key) {
                scope_item.fields.status = Some(status.to_owned());
            }
        }
    }

    /// Its own On Hold writes never wake it, as its On Hold moves and its comments do not:
    /// a link or a comment sent moves the issue's `updatedAt` ([`own_comments`]); a card it
    /// moved is On Hold in its memory and its baseline, with the blockers the probe reads of
    /// it; a card the write guard kept from moving is recorded as the On Hold step records
    /// one (Ruling B-T10f).
    fn own_hold(&mut self, key: &IssueKey, writes: &HoldWrites) {
        let sent = writes
            .linked
            .iter()
            .any(|(_, linked)| *linked == Ok(WriteOutcome::Sent))
            || writes.commented == Some(Ok(WriteOutcome::Sent));
        if sent && self.baseline.is_some() {
            self.commented.insert(key.clone());
        }
        let Some(moved) = &writes.moved else { return };
        match moved.outcome {
            HoldOutcome::Moved => {
                let mut blockers: Vec<(IssueKey, IssueState)> = self
                    .issues
                    .get(key)
                    .and_then(Option::as_ref)
                    .map(blockers_of)
                    .unwrap_or_default();
                for (linked, outcome) in &writes.linked {
                    if *outcome == Ok(WriteOutcome::Sent)
                        && !blockers.iter().any(|(known, _)| known == linked)
                    {
                        blockers.push((linked.clone(), IssueState::Open));
                    }
                }
                if let Some(baseline) = self.baseline.as_mut() {
                    baseline.set_status(key, &moved.hold);
                    baseline.hold(key, blockers);
                }
                let book = self.setups.borrow().clone();
                remember_moves(&mut self.items, std::slice::from_ref(&moved.item), &book);
                self.held.insert(key.clone());
            }
            HoldOutcome::Guarded => {
                let status = self
                    .items
                    .iter()
                    .find(|scope_item| key_of(scope_item).as_ref() == Some(key))
                    .and_then(|scope_item| scope_item.fields.status.clone());
                self.guarded.insert(key.clone(), status);
            }
            HoldOutcome::NoSuchStatus
            | HoldOutcome::Refused(_)
            | HoldOutcome::NotLinked
            | HoldOutcome::Paused => {}
        }
    }

    fn interval(&self) -> Duration {
        self.github.poll_interval(probe_resource(&self.scope))
    }

    /// How long until `until`, a limit's reset, and at least [`LIMIT_WAIT_FLOOR`].
    fn until(&self, until: &Timestamp) -> Duration {
        let left = until
            .epoch_millis()
            .saturating_sub(self.github.now().epoch_millis());
        Duration::from_millis(u64::try_from(left).unwrap_or(0)).max(LIMIT_WAIT_FLOOR)
    }

    /// One probe, and the reaction to what it changed.
    async fn tick(&mut self) -> Result<WorkOutcome, ReadError> {
        let held: Vec<IssueKey> = self.held.iter().cloned().collect();
        let followed = self.followed();
        let pulls: Vec<PrKey> = followed.values().cloned().collect();
        let probed = probe_with_pulls(&self.github, &self.scope, &held, &pulls).await?;
        let mut probe = probed.probe;
        let hits = probed.reviews;
        if self.baseline.is_none() {
            for (item, number) in std::mem::take(&mut self.missed_at_start) {
                probe.missed_review(item, number);
            }
        }
        // Every baseline this tick makes holds a once-missed review line: only a second
        // complete read in a row that does not list a PR puts it in the gone lines.
        if let Some(baseline) = &self.baseline {
            probe.keep_missed_reviews(baseline);
        }
        if !probed.unread.is_empty() {
            for (repo, error) in &probed.unread {
                tracing::warn!(
                    %repo,
                    ?error,
                    "the PR lines did not read: the last probe's are kept"
                );
            }
            // Only the failed repositories' lines are the last probe's (final review I6).
            let failed: BTreeSet<(ItemId, u32)> = followed
                .values()
                .filter(|key| probed.unread.contains_key(&key.repo))
                .map(|key| (key.item.clone(), key.number))
                .collect();
            probe.keep_pulls(
                self.baseline.as_ref().unwrap_or(&BoardProbe::default()),
                |item, number| failed.contains(&(item.clone(), number)),
            );
        }
        let moved = probe_diff(
            self.baseline.as_ref().unwrap_or(&BoardProbe::default()),
            &probe,
        )
        .pulls;
        self.queue_pulls(&followed, &moved);
        // Read once the answer is in, not when the tick woke: the client sends a probe only
        // once its clock is past a limit's reset (and after the lane's back-off), while the
        // wake is a monotonic sleep that can end a moment before that wall-clock instant.
        // Read before, the time would claim a probe ran before the client let it out.
        let at = self.github.now();
        self.own_comments(&probe);
        let mut diff = match &self.baseline {
            Some(before) => probe_diff(before, &probe),
            None => ProbeDiff::default(),
        };
        self.umbrellas_to_read();
        let unnamed = read_again(&mut self.again, &self.items, &mut diff);
        if diff.is_empty() {
            self.baseline = Some(probe);
            return Ok(WorkOutcome::Probed { at });
        }
        let reaction = self.react(at.clone(), &diff, &probe, hits).await;
        // A reaction that went through, or that would fail again, read them: a wait keeps them.
        if !matches!(reaction, Err(ReadError::Wait(_))) {
            self.again.clear();
        }
        match reaction {
            Ok(mut change) => {
                change.changed.retain(|item| !unnamed.contains(item));
                Ok(WorkOutcome::Changed(change))
            }
            Err(ReadError::Permanent(reason)) => {
                // The same reads would fail again: this probe is the baseline, so the change
                // is not paid for at every interval; the next change reads afresh. The probe
                // read, so this is no board error.
                tracing::warn!(
                    reason,
                    "a change's reads failed; the next change reads afresh"
                );
                self.baseline = Some(probe);
                Ok(WorkOutcome::Probed { at })
            }
            Err(wait) => Err(wait),
        }
    }

    /// I3, the other order: the other groups' issues changed since it last looked (a batch
    /// that holds the children began after this one read its umbrella), so each own issue with
    /// a child among them is read again ([`Self::again`]): its row is classified afresh.
    fn umbrellas_to_read(&mut self) {
        if !self.elsewhere.has_changed().unwrap_or(false) {
            return;
        }
        let elsewhere = self.elsewhere.borrow_and_update().clone();
        for (key, issue) in &self.issues {
            let Some(issue) = issue else { continue };
            let child_elsewhere = issue.sub_issues.nodes.iter().any(|child| {
                elsewhere.contains(&IssueKey {
                    repo: child.repository.name_with_owner.clone(),
                    number: child.number,
                })
            });
            if child_elsewhere {
                self.again.insert(key.clone());
            }
        }
    }

    /// Its own comments never wake it (as its On Hold moves do not): [`own_comments`].
    fn own_comments(&mut self, probe: &BoardProbe) {
        own_comments(&mut self.commented, self.baseline.as_mut(), probe);
    }

    /// What a probe's `diff` changed (see the module's doc). Nothing is kept until every read
    /// went through: a read that must wait leaves the last baseline, so the next probe sees
    /// the change again.
    async fn react(
        &mut self,
        at: Timestamp,
        diff: &ProbeDiff,
        probe: &BoardProbe,
        hits: Vec<ReviewHit>,
    ) -> Result<BoardChange, ReadError> {
        let (mut items, board) = if matches!(self.scope, Source::Reviews {}) {
            (review_scope(hits, &self.items, probe), None)
        } else {
            self.scope_items(diff, probe).await?
        };
        let (issues, gone) = self.issues_after(diff, &items).await?;
        let rows = self.rows(&entries_of(&items, &issues));
        let hashes = self.hashes(&diff.changed, &rows, board.as_ref()).await?;
        // A guarded card the board shows with another Status now is forgotten.
        let mut guarded = self.guarded.clone();
        guarded.retain(|key, status| {
            items
                .iter()
                .find(|item| key_of(item).as_ref() == Some(key))
                .is_some_and(|item| item.fields.status == *status)
        });
        let book = self.setups.borrow().clone();
        let holds = if self.scope.is_project() {
            hold_step(
                &self.github,
                None,
                &items,
                board.as_ref(),
                &rows,
                &book,
                &self.parked,
                &guarded,
            )
            .await
        } else {
            Vec::new()
        };
        let moved = moved_by(&holds);
        remember_moves(&mut items, &moved, &book);
        guarded.extend(guarded_by(&holds, &rows));
        let mut next = probe.clone();
        for hold in holds
            .iter()
            .filter(|hold| hold.outcome == HoldOutcome::Moved)
        {
            if let Some(key) = rows
                .iter()
                .find(|row| row.id == hold.item)
                .and_then(|row| row.key.as_ref())
            {
                next.set_status(key, &hold.hold);
            }
        }
        let held = self.held_of(&rows, &moved);
        next.keep_held(&held);
        for key in held.difference(&self.held) {
            let issue = issues.get(key).and_then(Option::as_ref);
            next.hold(key, issue.map(blockers_of).unwrap_or_default());
        }
        self.items = items;
        self.issues = issues;
        self.board = board;
        self.held = held;
        self.guarded = guarded;
        self.baseline = Some(next);
        Ok(BoardChange {
            at,
            rows,
            hashes,
            gone,
            holds,
            changed: diff
                .changed
                .iter()
                .map(|key| ItemId::of_issue(&key.repo, key.number))
                .collect(),
            unlisted: diff.reviews.gone.iter().cloned().collect(),
        })
    }

    /// The scope's Items after `diff`, and the board's ids: read again when an Item came (for
    /// its board fields); else the last read's, less the gone ones, each changed card with
    /// the Status `probe` saw.
    async fn scope_items(
        &self,
        diff: &ProbeDiff,
        probe: &BoardProbe,
    ) -> Result<(Vec<ScopeItem>, Option<BoardIds>), ReadError> {
        if !diff.added.is_empty() {
            let read = read_scope_as(&self.github, &self.scope, CallKind::Probe).await?;
            return Ok((read.items, read.board.or_else(|| self.board.clone())));
        }
        let mut items = self.items.clone();
        items.retain(|item| key_of(item).is_none_or(|key| !diff.gone.contains(&key)));
        if self.scope.is_project() {
            for item in &mut items {
                let Some(key) = key_of(item).filter(|key| diff.changed.contains(key)) else {
                    continue;
                };
                let status = probe
                    .0
                    .get(&ProbeKey::Item(key))
                    .and_then(|line| line.status.clone());
                // An item without a Status is probed by its issue's state: no Status still.
                let state_only = item.fields.status.is_none()
                    && matches!(status.as_deref(), Some("OPEN" | "CLOSED"));
                if !state_only {
                    item.fields.status = status;
                }
            }
        }
        Ok((items, self.board.clone()))
    }

    /// The issues after `diff`: the added and changed ones read again (and each of `items`,
    /// the scope as this change read it, that no earlier read holds:
    /// [`ProbeDiff::issues_to_read`]), the gone ones dropped, and how each gone Item ends,
    /// from its issue read again.
    async fn issues_after(
        &self,
        diff: &ProbeDiff,
        items: &[ScopeItem],
    ) -> Result<(BTreeMap<IssueKey, Option<Issue>>, BTreeMap<ItemId, GoneAs>), ReadError> {
        let scope: Vec<IssueKey> = items.iter().filter_map(key_of).collect();
        let keys = diff.issues_to_read(&scope, |key| self.issues.contains_key(key));
        let mut read = read_issues_of(&self.github, &keys, CallKind::Probe).await?;
        let gone = gone_as(&diff.gone, &read);
        let mut issues = self.issues.clone();
        for key in &diff.gone {
            read.remove(key);
            issues.remove(key);
        }
        issues.extend(read);
        Ok((issues, gone))
    }

    /// The text hash of each `changed` Item the user did not park and that the Run holds a
    /// rating for, or whose row (of `rows`) is of a Class that is rated: its rating may be
    /// running, and end while this probe still reads, so the rating of the old text lands
    /// before this change and only the hash un-carries it (Ruling B-F1; the copy of `rated`
    /// is taken before the reads, CI speed Task 6 review). A read that fails for good leaves
    /// the Item out, which keeps its rating (as the start step does, Ruling B-T4d).
    async fn hashes(
        &self,
        changed: &[IssueKey],
        rows: &[Row],
        board: Option<&BoardIds>,
    ) -> Result<BTreeMap<ItemId, TextHash>, ReadError> {
        let rated = self
            .rated
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let parked = self.parked.borrow().clone();
        let project = board.map(|board| board.project_id.as_str());
        let mut hashes = BTreeMap::new();
        for key in changed {
            let id = ItemId::of_issue(&key.repo, key.number);
            let may_rate = || {
                rows.iter()
                    .any(|row| row.id == id && row.class.takes_a_rating())
            };
            if parked.contains(&id) || !(rated.contains(&id) || may_rate()) {
                continue;
            }
            let fields = rating_fields(
                &self.setup(&key.repo),
                &self.setups.borrow().flow_of_item(&key.repo, &id),
            );
            match read_rating_facts(&self.github, key, &fields, project, CallKind::Probe).await {
                Ok(facts) => {
                    hashes.insert(id, text_hash(&facts));
                }
                Err(ReadError::Permanent(reason)) => {
                    tracing::warn!(item = %id, reason, "a changed Item's text was not read: its rating is kept");
                }
                Err(wait) => return Err(wait),
            }
        }
        Ok(hashes)
    }

    /// The rows of `entries`, classified as the start step classifies them.
    fn rows(&self, entries: &[BoardEntry]) -> Vec<Row> {
        let clones = self.hosts.clone_candidates();
        let book = self.setups.borrow().clone();
        let status = |repo: &RepoName| -> StatusWords { book.setup(repo).status_words() };
        let elsewhere = self.elsewhere.borrow().clone();
        rows_of(
            entries,
            &BoardContext {
                me: &self.me,
                clones: &clones,
                elsewhere: &elsewhere,
                status: &status,
            },
        )
    }

    /// The Items whose blockers the probe reads among `rows`: On Hold (their card's Status is
    /// their Setup's hold word), the ones in `moved`, which the Run just moved there, and
    /// every `blocked` or `chained` one with an open blocker, On Hold or not, cards moved or
    /// not (issue #30, `hold::watches_its_blockers`).
    fn held_of(&self, rows: &[Row], moved: &[ItemId]) -> BTreeSet<IssueKey> {
        rows.iter()
            .filter(|row| {
                let hold = row
                    .key
                    .as_ref()
                    .map(|key| self.setup(&key.repo).status_words().hold);
                moved.contains(&row.id)
                    || (row.fields.status.is_some() && row.fields.status == hold)
                    || hold::watches_its_blockers(row)
            })
            .filter_map(|row| row.key.clone())
            .collect()
    }
}

/// The review items of the resumed `begin` that its read (`listed`, the scope as read) does not
/// list. A draft PR is listed, so it is not among them.
fn unlisted_at_start(begin: &Begin, listed: &[ScopeItem]) -> Vec<(ItemId, u32)> {
    let listed: BTreeSet<ItemId> = listed
        .iter()
        .filter_map(|item| item.review.as_ref())
        .map(|hit| ItemId::of_issue(&hit.repo, hit.n))
        .collect();
    begin
        .reviews
        .iter()
        .filter(|(item, _)| !listed.contains(item))
        .cloned()
        .collect()
}

/// The Reviews batch's scope after a probe: its search's `hits`, and each PR of the last scope
/// (`last`) whose line the probe kept though this search did not list it (missed once): its
/// review item keeps its row until a second read in a row misses it.
fn review_scope(hits: Vec<ReviewHit>, last: &[ScopeItem], probe: &BoardProbe) -> Vec<ScopeItem> {
    let mut items: Vec<ScopeItem> = hits.into_iter().map(ScopeItem::review).collect();
    let listed: BTreeSet<(RepoName, u32)> = items
        .iter()
        .filter_map(|item| item.review.as_ref())
        .map(|hit| (hit.repo.clone(), hit.n))
        .collect();
    let missed = last.iter().filter(|item| {
        item.review.as_ref().is_some_and(|hit| {
            !listed.contains(&(hit.repo.clone(), hit.n))
                && probe.0.contains_key(&ProbeKey::Review {
                    item: ItemId::of_issue(&hit.repo, hit.n),
                    number: hit.n,
                })
        })
    });
    items.extend(missed.cloned());
    items
}

/// What a poll before the board read comes to next.
enum BeforeTheBoard<T> {
    /// Its interval passed.
    Slept,
    /// The Run handed it this work.
    Job(Box<PollWork>),
    /// The board read landed, with what it made of the poll.
    Landed(Result<T, oneshot::error::RecvError>),
}

/// The landing first (3B-U6): the Run sends it before the Board commit's work, so while the poll
/// was busy both can be ready, and that work (a card's move, a hold's check) needs what the
/// landing brings: with no Setup it would write a false "no such Status".
async fn next_before_the_board<T>(
    until: tokio::time::Instant,
    work: &mut Option<mpsc::UnboundedReceiver<PollWork>>,
    landing: &mut Option<oneshot::Receiver<T>>,
) -> BeforeTheBoard<T> {
    tokio::select! {
        biased;
        read = next_landing(landing) => BeforeTheBoard::Landed(read),
        Some(job) = next_job(work) => BeforeTheBoard::Job(Box::new(job)),
        () = tokio::time::sleep_until(until) => BeforeTheBoard::Slept,
    }
}

/// What the board read made of the poll, once it landed ([`Poll::before_the_board`]).
async fn next_landing<T>(
    landing: &mut Option<oneshot::Receiver<T>>,
) -> Result<T, oneshot::error::RecvError> {
    match landing {
        Some(landing) => landing.await,
        None => std::future::pending().await,
    }
}

/// The next job on `work`; never, with no channel.
async fn next_job(work: &mut Option<mpsc::UnboundedReceiver<PollWork>>) -> Option<PollWork> {
    match work {
        Some(work) => work.recv().await,
        None => std::future::pending().await,
    }
}

/// Notes that the Run holds a rating for `item` now: one came back done.
pub(super) fn holds_rating(rated: &Rated, item: &ItemId) {
    rated
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(item.clone());
}

/// The Items the Run asked to read again (`again`, [`PollWork::ClassifyAgain`]) added to `diff`
/// as changed: each the scope (`items`) still holds and the probe did not name already; one it no
/// longer holds is dropped (a probe reads its leaving). The ones only the read again names: the
/// change does not name them changed, since their text did not move, so a read again while
/// an Item's own rating runs never rates it twice (Ruling B-F1 is a change's).
fn read_again(
    again: &mut BTreeSet<IssueKey>,
    items: &[ScopeItem],
    diff: &mut ProbeDiff,
) -> BTreeSet<ItemId> {
    again.retain(|key| items.iter().any(|item| key_of(item).as_ref() == Some(key)));
    let mut unnamed = BTreeSet::new();
    for key in again.iter() {
        let named =
            diff.added.contains(key) || diff.changed.contains(key) || diff.gone.contains(key);
        if !named {
            diff.changed.push(key.clone());
            unnamed.insert(ItemId::of_issue(&key.repo, key.number));
        }
    }
    unnamed
}

/// The Items whose card an On Hold step moved.
fn moved_by(holds: &[HoldMove]) -> Vec<ItemId> {
    holds
        .iter()
        .filter(|hold| hold.outcome == HoldOutcome::Moved)
        .map(|hold| hold.item.clone())
        .collect()
}

/// The cards whose move the write guard logged and did not send, each with the Status its
/// row had then.
fn guarded_by(holds: &[HoldMove], rows: &[Row]) -> Guarded {
    holds
        .iter()
        .filter(|hold| hold.outcome == HoldOutcome::Guarded)
        .filter_map(|hold| rows.iter().find(|row| row.id == hold.item))
        .filter_map(|row| Some((row.key.clone()?, row.fields.status.clone())))
        .collect()
}

/// The Run's memory of the board after its own moves: each `moved` card is On Hold (as the
/// next read will show it), so a later change neither moves it again nor writes its line
/// again.
fn remember_moves(items: &mut [ScopeItem], moved: &[ItemId], setups: &SetupBook) {
    for item in items {
        let Some(key) = key_of(item) else { continue };
        if moved.contains(&ItemId::of_issue(&key.repo, key.number)) {
            item.fields.status = Some(setups.setup(&key.repo).status_words().hold);
        }
    }
}

/// The issues the poll `commented` on, against the first `probe` after the comments: one
/// whose line differs from the `baseline`'s by its `updatedAt` alone takes that `updatedAt`
/// into the baseline, so its own comment never wakes the poll. A line that moved otherwise
/// too (its Status) is a change. Every issue is forgotten at that probe, whatever it shows: a
/// line it shows as before (a board whose `updatedAt` the comment did not move) must not hold
/// the key, which would else take a real change much later into the baseline unseen.
fn own_comments(
    commented: &mut BTreeSet<IssueKey>,
    baseline: Option<&mut BoardProbe>,
    probe: &BoardProbe,
) {
    let Some(baseline) = baseline else {
        commented.clear();
        return;
    };
    for key in std::mem::take(commented) {
        let line = ProbeKey::Item(key);
        if let (Some(was), Some(now)) = (baseline.0.get_mut(&line), probe.0.get(&line))
            && was.status == now.status
        {
            was.updated_at.clone_from(&now.updated_at);
        }
    }
}

/// The blockers of `issue`, each with its state, as the probe's blocker lines hold them.
fn blockers_of(issue: &Issue) -> Vec<(IssueKey, IssueState)> {
    issue
        .blocked_by
        .nodes
        .iter()
        .map(|blocker| {
            let key = IssueKey {
                repo: blocker.repository.name_with_owner.clone(),
                number: blocker.number,
            };
            (key, blocker.state)
        })
        .collect()
}

/// The card to move for `key` (to done, or to in progress for a claim): its project item's
/// node id. A Setup with no board has no such Status ([`HoldOutcome::NoSuchStatus`]);
/// one that does, with no card for the key, refuses with the reason ("the board has no such
/// Status" would mislead).
fn card_of(items: &[ScopeItem], key: &IssueKey, moves_cards: bool) -> Result<String, HoldOutcome> {
    if !moves_cards {
        return Err(HoldOutcome::NoSuchStatus);
    }
    items
        .iter()
        .find(|scope_item| key_of(scope_item).as_ref() == Some(key))
        .and_then(|scope_item| scope_item.item_id.clone())
        .ok_or_else(|| HoldOutcome::Refused(format!("no card for #{}", key.number)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        AiReviewer, AskAgain, BeforeTheBoard, PollWork, ReviewWrites, WriteOutcome, card_of,
        next_before_the_board, own_comments, read_again, review_scope,
    };
    use crate::domain::hold::HoldOutcome;
    use crate::domain::probe::ProbeDiff;
    use crate::domain::probe_diff;
    use crate::domain::{BoardFields, ItemId};
    use crate::domain::{BoardProbe, IssueKey, RepoName, ReviewerId, ThreadId, Timestamp};
    use crate::github::ScopeItem;

    fn key() -> IssueKey {
        IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: 15,
        }
    }

    /// A second job of a write that went sends nothing; a refused one goes again, and a new
    /// head asks a reviewer again.
    #[test]
    fn a_review_write_goes_once_and_a_refused_one_again() {
        let mut writes = ReviewWrites::default();
        let (sent, refused) = (ThreadId::new("PRRT_a"), ThreadId::new("PRRT_b"));
        let both = [sent.clone(), refused.clone()];
        assert_eq!(writes.threads_left(&both), both);
        writes.resolved(&[
            (sent, Ok(WriteOutcome::Sent)),
            (refused.clone(), Err("no".to_owned())),
        ]);
        assert_eq!(writes.threads_left(&both), [refused]);

        // An AI reviewer is asked once per head, whatever thread of it comes next.
        let ask = |head: &str| AskAgain {
            reviewer: AiReviewer::of_login("copilot-pull-request-reviewer").unwrap(),
            id: None,
            head: head.to_owned(),
        };
        assert!(writes.ask_left(Some(ask("a1b2c3d4e5f6"))).is_some());
        writes.asked_on(&ask("a1b2c3d4e5f6"));
        assert!(writes.ask_left(Some(ask("a1b2c3d4e5f6"))).is_none());
        assert!(writes.ask_left(Some(ask("0123456789ab"))).is_some());

        let reviewer = || vec![("reviewer-a".to_owned(), ReviewerId::new("U_a"))];
        writes.asked_again("a1b2c3d4e5f6", &["reviewer-a".to_owned()]);
        assert_eq!(writes.reviewers_left("a1b2c3d4e5f6", reviewer()), []);
        assert_eq!(
            writes.reviewers_left("0123456789ab", reviewer()),
            reviewer()
        );
    }

    /// 3B-U6: the poll was busy (its pulls tick, a read) across the landing, so the landing and
    /// the Board commit's job are both ready when it looks: the landing is taken first, always.
    #[tokio::test]
    async fn a_landing_goes_before_a_job_that_came_while_the_poll_was_busy() {
        for _ in 0..64 {
            let (land, landing) = tokio::sync::oneshot::channel();
            let (jobs, work) = tokio::sync::mpsc::unbounded_channel();
            land.send(7_u32).unwrap();
            let item = crate::domain::ItemId::new("acme-demo-21").unwrap();
            let key = crate::domain::IssueKey {
                repo: crate::domain::RepoName::new("acme/demo").unwrap(),
                number: 21,
            };
            jobs.send(PollWork::MoveDone { item, key }).unwrap();
            let until = tokio::time::Instant::now();

            let next = next_before_the_board(until, &mut Some(work), &mut Some(landing)).await;

            assert!(matches!(next, BeforeTheBoard::Landed(Ok(7))));
        }
    }

    #[test]
    fn a_done_move_with_no_card_for_the_key_is_refused_with_why() {
        let other = ScopeItem {
            item_id: Some("PVTI_1".to_owned()),
            repo: Some(RepoName::new("acme/demo").unwrap()),
            n: Some(16),
            title: String::new(),
            fields: crate::domain::BoardFields::default(),
            review: None,
        };

        assert_eq!(
            card_of(std::slice::from_ref(&other), &key(), true),
            Err(HoldOutcome::Refused("no card for #15".to_owned()))
        );
        assert_eq!(
            card_of(std::slice::from_ref(&other), &key(), false),
            Err(HoldOutcome::NoSuchStatus),
            "a Setup that names no board moves no card"
        );
    }

    fn review_hit(n: u32) -> crate::domain::review_items::ReviewHit {
        crate::domain::review_items::ReviewHit {
            repo: RepoName::new("acme/api").unwrap(),
            n,
            title: format!("PR {n}"),
            created_at: Timestamp::new("2026-12-07T08:00:00Z").unwrap(),
            head: "4".repeat(40),
            base: "main".to_owned(),
            draft: false,
            head_in_fork: Some(false),
            author: "teammate-a".to_owned(),
            author_is_bot: false,
        }
    }

    /// A PR one search missed keeps its row while another PR comes on the same tick: only a
    /// second miss in a row takes it out, as its line in the baseline says.
    #[test]
    fn a_missed_review_keeps_its_row_when_another_pr_comes() {
        let last = vec![ScopeItem::review(review_hit(482))];
        let mut listed = BoardProbe::default();
        listed.review(&review_hit(482));
        let mut probe = BoardProbe::default();
        probe.review(&review_hit(490));
        probe.keep_missed_reviews(&listed);
        let diff = probe_diff(&listed, &probe);
        assert_eq!(diff.reviews.added.len(), 1, "{diff:?}");

        let items = review_scope(vec![review_hit(490)], &last, &probe);
        let numbers: Vec<u32> = items.iter().filter_map(|item| item.n).collect();
        assert_eq!(numbers, [490, 482]);

        let mut second = BoardProbe::default();
        second.review(&review_hit(490));
        second.keep_missed_reviews(&probe);
        let items = review_scope(vec![review_hit(490)], &items, &second);
        let numbers: Vec<u32> = items.iter().filter_map(|item| item.n).collect();
        assert_eq!(numbers, [490]);
    }

    fn scope_item(number: u32) -> ScopeItem {
        ScopeItem {
            item_id: None,
            repo: Some(RepoName::new("acme/demo").unwrap()),
            n: Some(number),
            title: format!("Issue {number}"),
            fields: BoardFields::default(),
            review: None,
        }
    }

    fn demo(number: u32) -> IssueKey {
        IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number,
        }
    }

    /// An Item the Run asked to read again joins the probe's diff as changed, but is named
    /// changed only when the probe saw it move: a read again is no change of its text, so a
    /// second one while its rating runs does not rate it twice (Ruling B-F1 is a change's).
    /// One the scope no longer holds is dropped.
    #[test]
    fn an_item_read_again_joins_the_diff_but_only_the_probe_names_it_changed() {
        let mut again = BTreeSet::from([demo(15), demo(16), demo(99)]);
        let mut diff = ProbeDiff {
            changed: vec![demo(16)],
            ..ProbeDiff::default()
        };

        let unnamed = read_again(&mut again, &[scope_item(15), scope_item(16)], &mut diff);

        assert_eq!(diff.changed, vec![demo(16), demo(15)]);
        assert_eq!(
            unnamed,
            BTreeSet::from([ItemId::of_issue(&demo(15).repo, 15)])
        );
        assert_eq!(again, BTreeSet::from([demo(15), demo(16)]));
    }

    fn probe_at(updated_at: &str) -> BoardProbe {
        let mut probe = BoardProbe::default();
        probe.item(
            key(),
            Some("Todo".to_owned()),
            Some(Timestamp::new(updated_at).unwrap()),
        );
        probe
    }

    /// The Task 7 review: a comment whose next probe shows the issue as before (a board
    /// whose `updatedAt` it did not move) is forgotten at that probe, so a real change much
    /// later is a change: it is not taken into the baseline as the comment's own.
    #[test]
    fn a_comment_the_next_probe_shows_no_move_of_is_forgotten() {
        let mut commented = BTreeSet::from([key()]);
        let mut baseline = probe_at("2026-11-06T12:00:00.000Z");

        own_comments(
            &mut commented,
            Some(&mut baseline),
            &probe_at("2026-11-06T12:00:00.000Z"),
        );

        assert_eq!(commented, BTreeSet::new());
        let later = probe_at("2026-11-06T14:00:00.000Z");
        own_comments(&mut commented, Some(&mut baseline), &later);
        assert_ne!(baseline, later, "the later edit is a change");
    }

    /// The comment's own `updatedAt` move goes into the baseline, once.
    #[test]
    fn a_comments_own_move_goes_into_the_baseline_once() {
        let mut commented = BTreeSet::from([key()]);
        let mut baseline = probe_at("2026-11-06T12:00:00.000Z");
        let moved = probe_at("2026-11-06T12:01:00.000Z");

        own_comments(&mut commented, Some(&mut baseline), &moved);

        assert_eq!(baseline, moved);
        assert_eq!(commented, BTreeSet::new());
    }
}
