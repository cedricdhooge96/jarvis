//! The work layer: the tasks that do the workspace's I/O and send what it came to, as
//! [`WorkResult`]s, to the store's actor. They decide nothing: what a result commits is
//! `domain::rules`', applied by the actor against the live store (spec §3, "Ordering").
//!
//! Two kinds of task (Ruling R18):
//!
//! - a **reader** per open batch and one for the loose group (`loose`), each only reading and
//!   polling its source ([`run_loop`]): the start step's board read, then the rating queue
//!   (`queue`), the poll (`poll`: a probe at the budget's interval, the PRs its Items follow,
//!   and the GitHub writes that read its board: a claim, a card's move, the On Hold writes, a
//!   comment, a PR's open with its card's move, a blocker's read), a request's issue read, and
//!   each repository's trust and reviewers ([`WorkOutcome::RepoRead`]); it classifies with the
//!   issues the other groups hold (`BatchStart.elsewhere`, a `watch` the actor tells, I3). It sends
//!   [`WorkOutcome::Settled`] once every result it sent has its answer, nothing is queued or
//!   running, and something happened since its last `Settled`, after a read of the machine's
//!   Worker ports; the start card is asked then. When its batch ends it is told
//!   [`WorkCommand::Close`] (Ruling R21): it reads, probes and rates nothing more, finishes the
//!   GitHub writes its poll holds (queued or in flight), sends their results, and ends.
//! - the workspace's **executor** (`executor`), one for the actor's life: every Item's `Work`
//!   and every `Work` of no Item (a Worker's start, stop, resume, tail and relay; the QA author,
//!   the design check, the plan reviewer, the checks, the Review step, the push and base fetch,
//!   the clean up and purge; a dev server's check, a Setup read, the usage probe and wake, the
//!   trust writes; the issue draft's call and its issue's create (`draft`, D12); a merge and the
//!   other GitHub writes of no board; the agents poll and the QA tunnels; each machine's room
//!   read, `room`, which holds new work while a floor is crossed; a review item's change facts
//!   read, quick read and PR head ref's delete, `quick_read`; its deep review, `deep_review`).
//!
//! Beside the tasks, a [`Runner`] reads what the user waits for in the HUD ([`Lookup`], D13:
//! Pick issues and a source's preview), which the actor answers as a reply, with no commit. An
//! Item's work outlives a close and follows the Item through a claim.
//!
//! [`reads_the_source`] says which task performs a `Work`. What the machine has once is the
//! [`Machine`], which the [`BoardRunner`] hands every task: the ratings' three places (a
//! machine-wide limit of three paid calls, §10 rule 9, Ruling R18; each reader also keeps at most
//! [`RATINGS_AT_ONCE`](crate::domain::RATINGS_AT_ONCE), three, ratings in flight), each host's
//! build places and model places (`places`, bounded resources: its builds at once and model
//! calls at once, which the executor's builds, Worker starts and resumes and one-shot model
//! calls wait for), the newest usage reading, the dev servers, the Worker ports read last, each
//! repository's facts a reader read, and each batch's board project.
//!
//! The actor answers every result of a task with one [`WorkCommand::Applied`] (Ruling B1), with
//! the work its commit asks for that task, so a reader knows when every result it sent is in.
//! The loose group's reader is told each change of its list ([`WorkCommand::Follow`], Ruling
//! R13), which its poll follows.

pub mod checks;
pub mod clone;
pub mod deep_review;
mod design_check;
mod draft;
mod executor;
pub mod flow_file;
mod places;
mod plan_base;
mod plan_review;
mod poll;
pub mod publish;
mod qa;
mod qa_ready;
mod qa_run;
mod queue;
pub mod quick_read;
pub mod rate;
pub mod repos;
pub mod review;
mod room;
pub mod setup;
pub mod shots;
mod start;
pub(crate) mod sweep;
mod tunnel;
mod workers;
mod writes;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::task::{self, JoinSet};

use crate::domain::cli_agent::SessionLock;
use crate::domain::flow::StepSettings;
use crate::domain::flow::{self, FlowId, RaterSettings, ResolvedFlow};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::prompt::{self, PromptStep};
use crate::domain::repo_asks::RepoFacts;
use crate::domain::repo_setup::{DevServerAt, ResolvedSetup};
use crate::domain::routing::{Bounds, UsageReading};
use crate::domain::worker::{FollowedWorker, Role, StartKind, branch_pr};
use crate::domain::{
    BatchId, Begin, CallKind, GithubState, HostName, IssueKey, ItemId, PrKey, RatingOutcome,
    RatingSubject, RepoName, Row, Source, Timestamp, Work, WorkerEvent, probe_resource,
    rating_fields,
};
use crate::github::pick::{PickFilter, PickedList, Previewed};
use crate::github::{GithubClient, ReadError, read_rating_facts};
use crate::host::{HostTokens, RatingHost};

use crate::domain::{BoardRead, WorkOutcome, WorkResult};
pub use crate::stdio::BatchResults;
pub(crate) use design_check::DesignCheckOrder;
pub use executor::{ExecutorStart, MachineFacts};
pub(crate) use plan_review::PlanReviewOrder;
pub(crate) use qa::QaOrder;
pub(crate) use qa_ready::QaReadyOrder;
pub(crate) use qa_run::QaRunOrder;
pub use start::BoardRunner;
pub(crate) use workers::{
    CleanUpOrder, PurgeOrder, QaServeOrder, QueuedDoc, RelayOrder, ResumeOrder, StartOrder,
    Started, StopOrder,
};
pub use writes::submit_review;

use queue::{Next, Rater, RatingQueue, Waiter, Waiting};

/// The shortest wait after a rate limit, so a limit whose end has passed cannot spin.
const LIMIT_WAIT_FLOOR: Duration = Duration::from_secs(1);

/// The I/O of one task (a reader, the executor), which the actor spawns and may abort at any
/// await.
pub type BatchTask = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Each open batch's board project node id, by batch, as its reader read it.
pub(super) type Projects = Arc<Mutex<BTreeMap<BatchId, String>>>;

/// What the machine has once, shared by every reader and the executor (Ruling R18): the
/// ratings' places, the newest usage reading, the dev servers, the Worker ports read last, the
/// repositories' facts the readers read, and each batch's board project.
#[derive(Clone)]
pub struct Machine {
    /// [`RATINGS_AT_ONCE`](crate::domain::RATINGS_AT_ONCE) places: a rating holds one while it
    /// runs, whichever reader asked it (§10 rule 9: one count).
    ratings: Arc<Semaphore>,
    /// Each host's build places and model places (bounded resources, `places`).
    places: places::Places,
    /// The newest usage reading a call's stream carried.
    reading: Reading,
    /// The dev servers the executor checked and started (D19): a close stops none.
    dev_servers: Arc<workers::DevServers>,
    /// The Worker ports each repository read last: a failed read keeps them.
    ports_seen: Arc<tokio::sync::Mutex<workers::WorkerPorts>>,
    /// Each repository's trust and reviewers as a reader last read them.
    repos: Arc<Mutex<BTreeMap<RepoName, RepoFacts>>>,
    /// Each open batch's board project.
    projects: Projects,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            ratings: Arc::new(Semaphore::new(crate::domain::RATINGS_AT_ONCE)),
            places: places::Places::default(),
            reading: Reading::default(),
            dev_servers: Arc::default(),
            ports_seen: Arc::default(),
            repos: Arc::default(),
            projects: Arc::default(),
        }
    }
}

impl Machine {
    /// What a reader read of `repo`, if one did.
    fn repo_facts(&self, repo: &RepoName) -> Option<RepoFacts> {
        self.repos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(repo)
            .cloned()
    }

    /// Notes `project` as `batch`'s board project.
    fn note_project(&self, batch: &BatchId, project: &str) {
        self.projects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(batch.clone(), project.to_owned());
    }
}

/// Whether a batch's reader performs `work` (it reads or writes its source's board, Ruling R18):
/// a rating, a request's read, a PR's facts read, an Item read again, and the GitHub writes that
/// read the reader's board (a claim, a card's move to done or its catch-up, the On Hold writes and their check,
/// a Research report's comment and issues, a PR's open with its card's move, a `dependsOn`'s or a blocker's read).
/// Every other `Work` is the executor's.
#[must_use]
pub fn reads_the_source(work: &Work) -> bool {
    match work {
        Work::Rate { .. }
        | Work::ReadRequest { .. }
        | Work::ReadPr { .. }
        | Work::ReadLogs { .. }
        | Work::ClassifyAgain { .. }
        | Work::Claim { .. }
        | Work::MoveDone { .. }
        | Work::MoveReview { .. }
        | Work::CatchUpCard { .. }
        | Work::Hold(_)
        | Work::CheckHold { .. }
        | Work::Comment { .. }
        | Work::CreateIssues { .. }
        | Work::OpenPr { .. }
        | Work::EditPr { .. }
        | Work::StartCi { .. }
        | Work::SubmitReview { .. }
        | Work::ReadDepends { .. }
        | Work::ReadBlocker { .. }
        | Work::HoldCard { .. }
        // Issue #37: the issue as the reader last read it, and its board.
        | Work::ReadYourPart { .. }
        | Work::Split(_) => true,
        Work::Dispatch { .. }
        | Work::Stop { .. }
        | Work::Resume { .. }
        | Work::Relay { .. }
        | Work::Tail { .. }
        | Work::Qa { .. }
        | Work::ServeQa { .. }
        | Work::StopQa { .. }
        | Work::RunQa { .. }
        | Work::RunDeepQa { .. }
        | Work::CheckQaReady { .. }
        | Work::ReadReport { .. }
        | Work::FindIssues { .. }
        | Work::Resolve { .. }
        | Work::RequestReviews { .. }
        | Work::Reply { .. }
        | Work::DesignCheck { .. }
        | Work::Merge { .. }
        | Work::CloseIssue { .. }
        | Work::ReadUmbrella { .. }
        | Work::CleanUp { .. }
        | Work::PurgeLog { .. }
        | Work::ReviewPlan { .. }
        | Work::RunChecks { .. }
        | Work::RunReview { .. }
        | Work::RunOwnCommand { .. }
        | Work::AskFreshAgent { .. }
        | Work::RunOwnReview { .. }
        | Work::Push { .. }
        | Work::ReadBranch { .. }
        | Work::DeleteBranch { .. }
        | Work::FetchBase { .. }
        | Work::PushShots { .. }
        | Work::Trust { .. }
        | Work::CloneRepo { .. }
        | Work::TrustAtConnect { .. }
        | Work::ReadAccess { .. }
        | Work::Serve { .. }
        | Work::ReadWindows { .. }
        | Work::ReadSetup { .. }
        | Work::ReadFlowFile { .. }
        | Work::DraftIssue { .. }
        | Work::CreateIssue { .. }
        | Work::CreateTakeOverIssue { .. }
        // The Review desk's reads and its ref's delete: the executor's.
        | Work::ReadChanges { .. }
        | Work::QuickRead { .. }
        | Work::DeepReview { .. }
        | Work::DropPrRef { .. }
        | Work::WakeAt { .. } => false,
    }
}

/// What a new reader is handed.
#[derive(Debug, Clone)]
pub struct BatchStart {
    /// What `rules::take` began it with.
    pub begin: Begin,
    /// The Items the user parked (`domain::park::parked`, issue #14), as the actor last
    /// told: no On Hold move and no rating. The start step reads it when it moves cards,
    /// which can be long after the Run began (Ruling B-T8c); the rating queue starts from
    /// it, then follows [`WorkCommand::Parked`].
    pub parked: watch::Receiver<BTreeSet<ItemId>>,
    /// The PRs the poll follows (`domain::followed_prs` of its view), as the actor last told
    /// after a commit: under the write guard too (their reads are reads, Plan 3A).
    pub prs: watch::Receiver<BTreeMap<ItemId, PrKey>>,
    /// `--write-guard`: the board step reads no agents list and adopts no row, and no port is
    /// read (Ruling 3B-P7: no app Worker exists under the guard; I12).
    pub write_guard: bool,
    /// What each repository's ratings read of the store as the Run began; then
    /// [`WorkCommand::Raters`] after each commit that changed it.
    pub raters: RaterBook,
    /// Each repository's Setup as the actor last told after a commit (a confirmed setup card,
    /// a `repoSetup` doc): what the Run's I/O reads of a repository (its dev server, board
    /// words, reviewers, files to copy, …). Told before the commit's work, so a start the
    /// commit releases fills on the Setup that released it.
    pub setups: watch::Receiver<SetupBook>,
    /// The issues of the workspace's other groups (the other batches' Items, the loose
    /// group's), as the actor last told after a commit: an umbrella whose children are there is
    /// an umbrella still when this reader classifies it (Ruling R11, I3).
    pub elsewhere: watch::Receiver<BTreeSet<IssueKey>>,
}

/// Each repository's Setup (`repo_setup::setup_of`), as the
/// actor reads it from the store: the connected repositories and those a taken `repoSetup`
/// doc names. A repository it does not name reads the built-in defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupBook {
    /// Each repository's Setup, by name.
    pub by_repo: BTreeMap<RepoName, ResolvedSetup>,
    /// Each repository's flows (user-flow P4, `flow::flow_of`), by name and flow: what a step's
    /// I/O reads of its flow (the merge, the review, the prompts).
    pub flows: BTreeMap<RepoName, BTreeMap<FlowId, ResolvedFlow>>,
    /// The flows of a repository it does not name: the built-in flows under My defaults.
    pub other_flows: BTreeMap<FlowId, ResolvedFlow>,
    /// Each Item's flow (`flow::item_flows`): its copy once started (D3, P4 Task 4), else the
    /// flow it names (the user's pick or the proposal; final review M4): what a step's I/O and
    /// a rating's fields read for it ([`SetupBook::flow_of_item`]).
    pub item_flows: BTreeMap<ItemId, ResolvedFlow>,
    /// Whether the workspace is paused (P3 Task 5): a reader moves no card On Hold itself, it
    /// reports the move ([`crate::domain::HoldOutcome::Paused`]) for the pause to hold.
    pub paused: bool,
}

impl SetupBook {
    /// Each dev server of each repository (`ResolvedSetup::dev_servers`: the whole
    /// repository's, then each Part's, issue #7), with its repository: the ones whose Worker
    /// ports the machine reads.
    #[must_use]
    pub fn dev_servers(&self) -> Vec<(RepoName, DevServerAt)> {
        self.by_repo
            .iter()
            .flat_map(|(repo, setup)| setup.dev_servers().into_iter().map(|at| (repo.clone(), at)))
            .collect()
    }

    /// `repo`'s Setup, else the built-in defaults.
    #[must_use]
    pub fn setup(&self, repo: &RepoName) -> ResolvedSetup {
        self.by_repo
            .get(repo)
            .cloned()
            .unwrap_or_else(ResolvedSetup::defaults)
    }

    /// `repo`'s flow `id`, else the built-in flow under My defaults, else Feature.
    #[must_use]
    pub fn flow(&self, repo: &RepoName, id: &FlowId) -> ResolvedFlow {
        self.flows
            .get(repo)
            .and_then(|flows| flows.get(id))
            .or_else(|| self.other_flows.get(id))
            .cloned()
            .unwrap_or_else(|| flow::resolve_or_feature(id, &[]))
    }

    /// `repo`'s Feature: the flow every Item takes in P4 Task 1.
    #[must_use]
    pub fn feature(&self, repo: &RepoName) -> ResolvedFlow {
        self.flow(repo, &FlowId::feature())
    }

    /// The flow Item `item` of `repo` reads (`flow::of_item`): its copy once it started (D3),
    /// else the flow it names, else `repo`'s Feature.
    #[must_use]
    pub fn flow_of_item(&self, repo: &RepoName, item: &ItemId) -> ResolvedFlow {
        self.item_flows
            .get(item)
            .cloned()
            .unwrap_or_else(|| self.feature(repo))
    }
}

/// What a Run's ratings read of the store per repository (spec §3, §5): step 2 of the
/// repository's flows (user-flow P4, D2): its full prompt and the rater's class, effort and
/// access. A repository it does not name rates on My defaults' step 2, else the defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RaterBook {
    /// Each repository that sets something, by name.
    pub by_repo: BTreeMap<RepoName, RaterSetup>,
    /// What a repository it does not name reads.
    pub other: RaterSetup,
}

impl RaterBook {
    /// What `repo`'s ratings read: its setup, else the other repositories'.
    #[must_use]
    pub fn setup(&self, repo: &RepoName) -> RaterSetup {
        self.by_repo
            .get(repo)
            .cloned()
            .unwrap_or_else(|| self.other.clone())
    }
}

/// One repository's rating setup: step 2 of its flows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaterSetup {
    /// Step 2's settings: its full prompt and "Your instructions" (D15).
    pub step: StepSettings,
    /// Step 2's rater: the rating call's class, effort and rung.
    pub settings: RaterSettings,
}

impl Default for RaterSetup {
    /// Step 2 as it ships.
    fn default() -> Self {
        Self {
            step: prompt::shipped(PromptStep::Rate),
            settings: RaterSettings::default(),
        }
    }
}

impl RaterSetup {
    /// What `flow`'s step 2 says, its rater within the repository's `bounds` (issue #108).
    #[must_use]
    pub fn of_flow(flow: &ResolvedFlow, bounds: &Bounds) -> Self {
        Self {
            step: flow
                .settings(BuiltInStep::Rate)
                .cloned()
                .unwrap_or_else(|| prompt::shipped(PromptStep::Rate)),
            settings: flow.rater().within(bounds),
        }
    }
}

/// What the actor tells the live Run's task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkCommand {
    /// The answer to one result of the live Run, with the work its commit asks for: sent for
    /// every result, also one that committed nothing or whose commit failed (then with none).
    Applied(Vec<Work>),
    /// Work an inbox doc's commit asks for; sent for every commit that changed the state,
    /// also with none, as the plan may have changed.
    Work(Vec<Work>),
    /// The Items the user parked now, sent when the set changed: none is rated, and the
    /// Run settles again, since the plan marks them.
    Parked(BTreeSet<ItemId>),
    /// A Worker's start ([`Work::Dispatch`], which the actor turns into this with what the
    /// store holds of the Item), sent before the command whose work held it.
    Start(Box<StartOrder>),
    /// A Worker's stop ([`Work::Stop`]), sent as a start is.
    Stop(Box<StopOrder>),
    /// A Worker's resume ([`Work::Resume`]), sent as a start is.
    Resume(Box<ResumeOrder>),
    /// The clean up after a merge ([`Work::CleanUp`]), sent as a start is.
    CleanUp(Box<CleanUpOrder>),
    /// The purge of a Worker's session logs ([`Work::PurgeLog`]): it never holds the Run's
    /// settling, and one that did not land is sent again at the next Board commit.
    PurgeLog(Box<PurgeOrder>),
    /// A Worker's tail read ([`Work::Tail`], a reconcile's), sent as a start is: the Worker
    /// as the store follows it then.
    Tail(FollowedWorker),
    /// The row read of an `approval` ([`Work::Relay`]), sent as a start is.
    Relay(Box<RelayOrder>),
    /// The QA author's call for a Worker's `QA:` line ([`Work::Qa`]), sent as a start is.
    Qa(Box<QaOrder>),
    /// The start of an Item's QA server ([`Work::ServeQa`], bounded resources Task 11), sent as
    /// a start is.
    ServeQa(Box<QaServeOrder>),
    /// The stop of an Item's QA server or its deep review's ([`Work::StopQa`]), sent as a start
    /// is.
    StopQa(workers::QaServerKey),
    /// An automated QA run of a `qa` card ([`Work::RunQa`], issue #67), sent as a start is.
    QaRun(Box<QaRunOrder>),
    /// The automated QA run of a deep review at the head (a full oid) beside it
    /// ([`Work::RunDeepQa`], Task 17d): the card's run with no card, whose outcome the executor
    /// carries back as [`WorkOutcome::DeepQaRan`].
    DeepQaRun(Box<QaRunOrder>, String),
    /// A QA card's readiness check ([`Work::CheckQaReady`], issue #84), sent as a start is.
    QaReady(Box<QaReadyOrder>),
    /// A design check of a followed PR ([`Work::DesignCheck`]), sent as a start is.
    DesignCheck(Box<DesignCheckOrder>),
    /// A run of the checks on a Worker's change ([`Work::RunChecks`]), sent as a start is.
    Checks(Box<checks::ChecksOrder>),
    /// A run of the Review step's reviewers on a Worker's change ([`Work::RunReview`]), sent
    /// as a start is.
    Review(Box<review::ReviewOrder>),
    /// A run of an own command step ([`Work::RunOwnCommand`], P4 Task 5), sent as a start is.
    OwnCommand(Box<checks::OwnCommandOrder>),
    /// A run of a review own step ([`Work::RunOwnReview`], P4 Task 5), sent as a start is.
    OwnReview(Box<review::OwnReviewOrder>),
    /// A fresh agent's call of an own step ([`Work::AskFreshAgent`], P4 Task 5), sent as a
    /// start is.
    FreshAgent(Box<review::FreshOrder>),
    /// The push of a Worker's branch ([`Work::Push`]), sent as a start is.
    Push(Box<publish::PushOrder>),
    /// The fetch of a PR's base before its conflict round ([`Work::FetchBase`]), sent as a
    /// start is.
    FetchBase(Box<publish::FetchOrder>),
    /// The push of a PR's screenshots ([`Work::PushShots`], issue #131), sent as a start is.
    PushShots(Box<shots::ShotsOrder>),
    /// The plan reviewer's call on an Item's work plan ([`Work::ReviewPlan`]), sent as a start
    /// is.
    PlanReview(Box<PlanReviewOrder>),
    /// A review item's quick read ([`Work::QuickRead`]), with what the store holds of it.
    QuickRead(Box<quick_read::QuickReadOrder>),
    /// A review item's change facts read ([`Work::ReadChanges`]), with its repository and PR.
    ReadChanges(Box<quick_read::ChangesOrder>),
    /// A review item's deep review ([`Work::DeepReview`]), with what the store holds of it.
    DeepReview(Box<deep_review::DeepReviewOrder>),
    /// The ratings' setup now, sent after a commit that changed step 2 of a repository's flows or took a
    /// `repoSettings` doc: the next rating of a repository reads it (a rating under way keeps
    /// the one it began with).
    Raters(RaterBook),
    /// The source the task's poll follows from now on: the loose group's list, sent when a
    /// commit grew or shrank it (an Add work link read, a batch closed; Ruling R13), so the
    /// loose work is followed with no restart.
    Follow(Source),
    /// The reader's batch closed (Ruling R21): it reads and polls nothing more, rates nothing
    /// more, finishes the GitHub writes and reads its poll holds already (queued or in flight)
    /// with their results sent, and then ends.
    Close,
}

/// A read the user waits for in the HUD (D13): Pick issues or a New batch source's preview.
/// No state changes: the answer is the reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// A connected repository's open issues (`issues.list`).
    Issues {
        /// The repository.
        repo: RepoName,
        /// The filters.
        filter: PickFilter,
    },
    /// What a source covers (`source.preview`).
    Preview(Source),
    /// The issue a flow's preview walks (`flow.preview`, user-flow P4 Task 3): its title and
    /// labels; the flow is the request's, carried back with the read.
    FlowIssue {
        /// The issue.
        key: IssueKey,
        /// The flow the preview walks.
        flow: FlowId,
    },
    /// Save to the repository (`flows.save`, P4 Task 11, D19).
    SaveFlows(Box<flow_file::SaveOrder>),
    /// Pick from GitHub's list (`github.repos`, user-flow P5, C10), kept by its query.
    Repos(Option<String>),
    /// A connected repository's push right (`Work::ReadAccess`, user-flow P5, D13).
    Access(RepoName),
}

/// What a [`Lookup`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Looked {
    /// The issues, or why not.
    Issues(Result<PickedList, ReadError>),
    /// The preview.
    Preview(Previewed),
    /// The preview's issue (none: GitHub knows no such issue), or why not, with the flow the
    /// preview walks.
    FlowIssue {
        /// The issue.
        key: IssueKey,
        /// The flow the preview walks.
        flow: FlowId,
        /// What the read came to.
        read: Result<Option<Box<crate::domain::Issue>>, ReadError>,
    },
    /// What Save to the repository came to.
    Saved(Result<crate::domain::flow::FlowsSaved, flow_file::SaveError>),
    /// Pick from GitHub's list, or why not (the one-account line, P5-C7, among them).
    Repos(Result<Vec<crate::domain::repo_setup::RepoChoice>, ReadError>),
    /// A repository's push right, or why not.
    Access {
        /// The repository.
        repo: RepoName,
        /// What the read came to.
        read: Result<crate::domain::repo_setup::RepoAccess, ReadError>,
    },
    /// This runner reads no GitHub (a scripted one): why.
    Unread(String),
}

/// A [`Lookup`]'s read, which the actor spawns beside itself.
pub type LookupTask = Pin<Box<dyn Future<Output = Looked> + Send + 'static>>;

/// What does the workspace's I/O. `serve` runs the [`BoardRunner`]; a test serves a scripted
/// one.
pub trait Runner: Send + Sync {
    /// Reads `lookup` (D13). A runner that reads no GitHub answers [`Looked::Unread`].
    fn lookup(&self, lookup: Lookup) -> LookupTask {
        drop(lookup);
        Box::pin(async { Looked::Unread("this engine reads no GitHub".to_owned()) })
    }

    /// The reader of the batch (or the loose group) `start.begin` names; each result it comes
    /// to goes to `results`, and the actor's answers and new work come on `commands`.
    fn start(
        &self,
        start: BatchStart,
        results: BatchResults,
        commands: mpsc::UnboundedReceiver<WorkCommand>,
    ) -> BatchTask;

    /// The workspace's executor (Ruling R18): every Item's work and every work of no Item, its
    /// results to `results` under [`BatchId::workspace`], its work on `commands`.
    fn executor(
        &self,
        start: ExecutorStart,
        results: BatchResults,
        commands: mpsc::UnboundedReceiver<WorkCommand>,
    ) -> BatchTask;
}

/// The Run's way to the actor: its results, each counted, and the hosts it waits for.
struct Link {
    batch: BatchId,
    results: BatchResults,
    sent: AtomicUsize,
    /// The newest usage reading a call's stream carried (`workspace.usage`'s windows), which a
    /// rating's call reads to run on `c3` in place of `c4` (spec §8.7, call 26).
    reading: Reading,
}

/// The Run's newest usage reading, shared by its results' link and its ratings.
pub(super) type Reading = Arc<Mutex<Option<UsageReading>>>;

/// The wall clock's epoch milliseconds.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

impl Link {
    fn new(batch: BatchId, results: BatchResults, reading: Reading) -> Self {
        Self {
            batch,
            results,
            sent: AtomicUsize::new(0),
            reading,
        }
    }

    /// Sends `outcome` as a result of this Run; `false` once the actor is gone. A call's
    /// windows ([`WorkOutcome::Agent`], the probe's too) are the Run's newest reading.
    async fn send(&self, outcome: WorkOutcome) -> bool {
        let seen = match &outcome {
            WorkOutcome::WindowsRead {
                agent: Some(agent), ..
            } => Some(agent.as_ref()),
            agent @ WorkOutcome::Agent { .. } => Some(agent),
            _ => None,
        };
        // A call whose stream named no window (it only carries tokens) is no reading.
        if let Some(WorkOutcome::Agent {
            five_hour,
            seven_day,
            ..
        }) = seen
            && (five_hour.is_some() || seven_day.is_some())
        {
            let now = Timestamp::from_epoch_millis(now_ms());
            let windows = (five_hour.as_ref(), seven_day.as_ref());
            let reading = UsageReading::of_windows(windows, now.clone(), &now);
            *self
                .reading
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reading);
        }
        self.sent.fetch_add(1, Ordering::SeqCst);
        let result = WorkResult {
            batch: self.batch.clone(),
            outcome,
        };
        self.results.send(result).await
    }

    /// How many results this Run sent so far.
    fn sent(&self) -> usize {
        self.sent.load(Ordering::SeqCst)
    }

    /// Tells the actor the hosts the Run waits for now.
    async fn await_hosts(&self, hosts: BTreeSet<HostName>) -> bool {
        self.results.await_hosts(self.batch.clone(), hosts).await
    }

    /// Tells the actor that a model call of no Item waits for a model place on `host`, or
    /// (`None`) no more (bounded resources, fix round 1, I1).
    async fn call_waits(
        &self,
        waiter: crate::protocol::CallWaiter,
        host: Option<HostName>,
    ) -> bool {
        self.results.call_waits(waiter, host).await
    }

    /// Tells the actor the Worker ports that listen and the dev servers that are up.
    async fn ports_read(&self, listening: BTreeSet<u16>, up: Vec<RepoName>) -> bool {
        self.results
            .ports_read(self.batch.clone(), listening, up)
            .await
    }
}

/// One batch's reader (or the loose group's) of `serve`: the start step, then its source's
/// poll and the rating queue until the actor aborts it (Ruling R18: every Item's work and every
/// work of no Item is the executor's, `executor`).
#[expect(
    clippy::too_many_lines,
    reason = "the reader's one select over its I/O, an arm per source; each arm's work is a call"
)]
async fn run_loop(
    github: GithubClient,
    hosts: HostTokens,
    machine: Machine,
    start: BatchStart,
    results: BatchResults,
    mut commands: mpsc::UnboundedReceiver<WorkCommand>,
) {
    let BatchStart {
        begin,
        parked,
        prs,
        write_guard,
        raters,
        setups: setup_book,
        elsewhere,
    } = start;
    // The ratings' setup outlives each `Rater` the board's landing makes: each rating reads it
    // as it begins.
    let (raters_now, raters) = watch::channel(raters);
    let reading = Arc::clone(&machine.reading);
    let link = Arc::new(Link::new(
        begin.batch.clone(),
        results,
        Arc::clone(&reading),
    ));
    // The poll's work queue (`poll::PollWork`): the reader forwards each such `Work` the actor
    // hands it, and counts it in `poll_jobs` until its outcome lands.
    let (poll_work, poll_jobs_in) = mpsc::unbounded_channel::<poll::PollWork>();
    let mut poll_jobs: usize = 0;
    // The facts reads the reader handed the poll (`Work::ReadPr`), by Item and PR: each lands as
    // the `PrRead` of that PR, which a probe's moved line can send too (the poll reads a PR
    // once while it is due), so they are counted apart from `poll_jobs`.
    let mut pr_jobs: BTreeSet<(ItemId, u32)> = BTreeSet::new();
    // The board read runs in a task of its own, beside this loop (3B-U6): a batch that was
    // boarded follows its PRs meanwhile, and reads its commands; any other waits for it. The
    // task ends with this loop, so a close ends the reads.
    let follows_now = begin.resumed;
    let mut landing: JoinSet<Option<(BoardRead, start::Seen)>> = JoinSet::new();
    landing.spawn(read_board(
        github.clone(),
        hosts.clone(),
        begin.clone(),
        setup_book.clone(),
        parked.clone(),
        elsewhere.clone(),
        Arc::clone(&link),
        write_guard,
    ));
    let mut landed = false;
    // Before the board's read the project is unknown (no rating runs before it); the read
    // makes the reader's `Rater`.
    let rater_of = |project: Option<String>| {
        Arc::new(Rater {
            github: github.clone(),
            hosts: hosts.clone(),
            setups: setup_book.clone(),
            elsewhere: elsewhere.clone(),
            project,
            projects: Arc::clone(&machine.projects),
            has_project: begin.scope.is_project(),
            big_repos: queue::BigRepos::default(),
            raters: raters.clone(),
            write_guard,
            dev_servers: Arc::clone(&machine.dev_servers),
            reading: Arc::clone(&reading),
            places: Arc::clone(&machine.ratings),
        })
    };
    let mut rater = rater_of(None);
    let mut me = String::new();
    let mut repos = ReposRead::of(&machine);
    let (poll_out, mut polled) = mpsc::unbounded_channel::<WorkOutcome>();
    // Dropped with the task, so a close ends the polling.
    let mut polling: JoinSet<()> = JoinSet::new();
    let mut poll_jobs_in = Some(poll_jobs_in);
    let mut prs = Some(prs);
    // What the poll that runs before the board read takes from it.
    let mut to_the_poll: Option<oneshot::Sender<poll::Poll>> = None;
    let mut holds_rating: poll::Rated = Arc::new(Mutex::new(begin.rated.keys().cloned().collect()));
    if follows_now {
        if !hosts.scanned(start::SCAN_WAIT).await {
            tracing::warn!(batch = %link.batch, "a host did not scan its clones in time");
        }
        let (land, landing_read) = oneshot::channel();
        to_the_poll = Some(land);
        let mut early = poll::Poll::before_the_board(
            github.clone(),
            hosts.clone(),
            &begin,
            parked.clone(),
            setup_book.clone(),
            landing_read,
        );
        early.elsewhere = elsewhere.clone();
        early.work = poll_jobs_in.take();
        early.prs = prs.take();
        holds_rating = early.rated();
        polling.spawn(early.run(poll_out.clone()));
    }
    let parked_now = parked.borrow().clone();
    let mut queue = RatingQueue::new(parked_now);
    // Dropped with the task, so a close aborts every rating, and each call is cancelled.
    // Each with the `workspace.usage` its last call's stream carried, sent before its outcome.
    let mut ratings: JoinSet<(RatingOutcome, Vec<WorkOutcome>)> = JoinSet::new();
    // Each rating task's Item, for a task that panics.
    let mut tasks: HashMap<task::Id, ItemId> = HashMap::new();
    // The reads of the issues requests name; dropped with the task.
    let mut reads = RequestReads::default();
    let (waits, mut waiting) = mpsc::unbounded_channel::<Waiting>();
    // The batch closed (Ruling R21): the poll's jobs are being finished, nothing else runs.
    let mut closing = false;
    loop {
        // A closed batch's reader ends once its poll finished its jobs, their results sent.
        if closing && polling.is_empty() {
            while let Ok(outcome) = polled.try_recv() {
                if !link.send(outcome).await {
                    return;
                }
            }
            tracing::info!(batch = %link.batch, "the closed batch's reader finished its writes");
            return;
        }
        // At most three ratings of this reader at once; each takes one of the machine's three
        // places only for its paid call, once its host is up and its facts read (`rate_item`).
        while !closing && let Some(Next::Rate { item, subject }) = queue.next(ratings.len()) {
            let rating = queue::rate_item(Arc::clone(&rater), item.clone(), subject, waits.clone());
            tasks.insert(ratings.spawn(rating).id(), item);
        }
        reads.spawn(&rater, &me, queue.take_reads());
        if !closing
            && landed
            && ratings.is_empty()
            && poll_jobs == 0
            && pr_jobs.is_empty()
            && queue.settles(link.sent())
        {
            // The Worker ports the dispatch reads, fresh before each plan (Task 15): the
            // machine's whole, every repository with a dev server, so no reader's report drops
            // another's; none under the write guard, where no app Worker exists (Ruling 3B-P7).
            if !write_guard {
                let dev_servers = setup_book.borrow().dev_servers();
                let (listening, up) = {
                    let mut seen = machine.ports_seen.lock().await;
                    workers::read_ports(&rater.hosts, &dev_servers, &mut seen).await
                };
                if !link.ports_read(listening, up).await {
                    return;
                }
            }
            if !link.send(WorkOutcome::Settled).await {
                return;
            }
        }
        // A rating's word on its host comes before its end: the words first, so a rating
        // that ended is never awaited again by a word read after it. The actor's answers come
        // before a probe's result, so a change's `Settled` goes out before the next probe's.
        tokio::select! {
            biased;
            Some(Waiting { waiter, host, .. }) = waiting.recv() => {
                if let Some(hosts) = queue.awaits(&waiter, host)
                    && !link.await_hosts(hosts).await
                {
                    return;
                }
            },
            Some(joined) = landing.join_next(), if !landing.is_empty() => {
                let read = joined.unwrap_or_else(|error| {
                    tracing::error!(batch = %link.batch, %error, "the board read ended without a result");
                    None
                });
                let Some((board, seen)) = read else { return };
                me.clone_from(&seen.me);
                let mut poll = poll::Poll::new(
                    github.clone(),
                    hosts.clone(),
                    &begin,
                    seen,
                    &board,
                    parked.clone(),
                    setup_book.clone(),
                );
                poll.elsewhere = elsewhere.clone();
                let project = board.board.as_ref().map(|ids| ids.project_id.clone());
                if let Some(project) = &project {
                    machine.note_project(&begin.batch, project);
                }
                rater = rater_of(project);
                let rows = board.rows.clone();
                if !link.send(WorkOutcome::Board(board)).await {
                    return;
                }
                landed = true;
                // Each Todo repository's trust and reviewers, once per reader, right after the
                // Board commit: asked with the rating Questions, before the gate (Rulings
                // 2A-P6, 2A-P18).
                if !repos
                    .read_new((&rater.hosts, &setup_book), &start::todo_repos(&rows), &me, &link)
                    .await
                {
                    return;
                }
                // The probes start after the Board commit was sent: the first is the baseline.
                // A batch that was boarded has its poll running, which takes what this read made.
                if let Some(land) = to_the_poll.take() {
                    let _ = land.send(poll);
                } else {
                    poll.work = poll_jobs_in.take();
                    poll.prs = prs.take();
                    holds_rating = poll.rated();
                    polling.spawn(poll.run(poll_out.clone()));
                }
            },
            Some(_) = polling.join_next(), if closing => {},
            command = commands.recv(), if !closing && (follows_now || landed) => match command {
                // Ruling R21: no new read, probe or rating; the poll finishes the jobs it holds.
                Some(WorkCommand::Close) => {
                    tracing::info!(batch = %link.batch, "the batch closed: its reader finishes its writes");
                    closing = true;
                    landing = JoinSet::new();
                    ratings = JoinSet::new();
                    tasks.clear();
                    if poll_work.send(poll::PollWork::Drain).is_err() || poll_jobs_in.is_some() {
                        // No poll took the channel: nothing to finish.
                        polling = JoinSet::new();
                    }
                }
                Some(WorkCommand::Raters(book)) => {
                    raters_now.send_replace(book);
                }
                Some(WorkCommand::Follow(scope)) => {
                    // Not counted: its probe lands as a probe's (`PollWork::lands_as_a_probe`).
                    let _ = poll_work.send(poll::PollWork::Follow(scope));
                }
                // An Item's work is the executor's (Ruling R18): the actor routes none here.
                Some(
                    command @ (WorkCommand::Start(_)
                    | WorkCommand::Stop(_)
                    | WorkCommand::Resume(_)
                    | WorkCommand::CleanUp(_)
                    | WorkCommand::PurgeLog(_)
                    | WorkCommand::Tail(_)
                    | WorkCommand::Relay(_)
                    | WorkCommand::Qa(_)
                    | WorkCommand::QaRun(_)
                    | WorkCommand::DeepQaRun(..)
                    | WorkCommand::QaReady(_)
                    | WorkCommand::Checks(_)
                    | WorkCommand::Review(_)
                    | WorkCommand::OwnCommand(_)
                    | WorkCommand::OwnReview(_)
                    | WorkCommand::FreshAgent(_)
                    | WorkCommand::FetchBase(_)
                    | WorkCommand::PushShots(_)
                    | WorkCommand::Push(_)
                    | WorkCommand::DesignCheck(_)
                    | WorkCommand::PlanReview(_)),
                ) => {
                    tracing::warn!(batch = %link.batch, ?command, "an Item's work reached a reader: dropped");
                }
                Some(command) => {
                    if let WorkCommand::Applied(work) | WorkCommand::Work(work) = &command {
                        for job in poll::PollWork::of(work) {
                            let pr = job.pr_job();
                            // The poll lives as long as this loop: a send fails only as the
                            // reader ends.
                            let counted = job.counted();
                            if poll_work.send(job).is_ok() {
                                match pr {
                                    Some(pr) => {
                                        pr_jobs.insert(pr);
                                    }
                                    // An Item read again lands as a probe's change, which the
                                    // reader never counts: counted, it would never settle. A
                                    // claim holds no settling (`PollWork::counted`).
                                    None if counted => poll_jobs += 1,
                                    None => {}
                                }
                            }
                        }
                    }
                    // A text request's repository may be new to the reader: its trust and
                    // reviewers are read before its rating lands.
                    let requested = requested_repos(&command);
                    if !repos.read_new((&rater.hosts, &setup_book), &requested, &me, &link).await {
                        return;
                    }
                    queue.take(command);
                }
                // The actor is gone, and the engine with it.
                None => return,
            },
            Some(outcome) = polled.recv() => {
                if poll::PollWork::landed(&outcome) {
                    poll_jobs = poll_jobs.saturating_sub(1);
                }
                if let WorkOutcome::PrRead { item, number, .. } = &outcome {
                    pr_jobs.remove(&(item.clone(), *number));
                }
                // A change may change the plan: the reader settles again once it is in.
                if let WorkOutcome::Changed(change) = &outcome {
                    queue.changed(&change.changed);
                    // A repository the change brings in is read before the change lands, so its
                    // trust `confirm` is asked before any of its Items can start.
                    let new = start::todo_repos(&change.rows);
                    if !repos.read_new((&rater.hosts, &setup_book), &new, &me, &link).await {
                        return;
                    }
                }
                if !link.send(outcome).await {
                    return;
                }
            },
            Some((read, outcome)) = reads.next(), if !reads.is_empty() => {
                queue.read(&read);
                if let Ok(row) = &outcome {
                    let rows = std::slice::from_ref(row);
                    let new = start::todo_repos(rows);
                    if !repos.read_new((&rater.hosts, &setup_book), &new, &me, &link).await {
                        return;
                    }
                }
                let queue::RequestToRead { request, hold, key } = read;
                if !link.send(WorkOutcome::RequestRead { request, outcome, hold, key }).await {
                    return;
                }
            },
            Some(joined) = ratings.join_next_with_id(), if !ratings.is_empty() => {
                let (id, (outcome, agent)) = match joined {
                    Ok(done) => done,
                    // A rating that panicked fails; a cancelled one cannot come, as the set is
                    // only dropped.
                    Err(error) => {
                        tracing::error!(batch = %link.batch, %error, "a rating task ended without a result");
                        let reason = format!("the rating stopped: {error}");
                        (error.id(), (RatingOutcome::Failed { reason }, Vec::new()))
                    }
                };
                let Some(item) = tasks.remove(&id) else { continue };
                for before in agent {
                    if !link.send(before).await {
                        return;
                    }
                }
                queue.finished(&item);
                if matches!(outcome, RatingOutcome::Done { .. }) {
                    poll::holds_rating(&holds_rating, &item);
                }
                if let Some(hosts) = queue.awaits(&Waiter::Rating(item.clone()), None)
                    && !link.await_hosts(hosts).await
                {
                    return;
                }
                if !link.send(WorkOutcome::Rated { item, outcome }).await {
                    return;
                }
            },
        }
    }
}

/// A QA author's call in flight: what its outcome names, so a panicked one still lands.
#[derive(Clone)]
pub(super) struct Authoring {
    item: ItemId,
    url: String,
    sha: String,
    round: u32,
    target: crate::domain::qa_port::QaFor,
}

impl Authoring {
    pub(super) fn of(order: &QaOrder) -> Self {
        Self {
            item: order.item.clone(),
            url: order.url.clone(),
            sha: order.sha.clone(),
            round: order.round,
            target: order.target.clone(),
        }
    }

    /// Whether `other` is the same call: the same Item, commit, round and QA (its own, or its
    /// deep review's).
    pub(super) fn same(&self, other: &Self) -> bool {
        self.item == other.item
            && self.sha == other.sha
            && self.round == other.round
            && self.target.kind() == other.target.kind()
    }
}

/// Writes the trust entry of `repo`'s clone on the machine `host` its card named (P3 Task 7),
/// else on the first that holds it ([`Work::Trust`], the trust `confirm`'s Yes): [`WorkOutcome::Trusted`], with the
/// reason when the entry is not in the file after the write (a host down, a refused call).
async fn write_trust(hosts: HostTokens, repo: RepoName, host: Option<HostName>) -> WorkOutcome {
    let (place, written) = match hosts.rating_host_on(&repo, host.as_ref()) {
        RatingHost::Ready {
            host,
            clone,
            client,
            ..
        } => {
            let written = match client.trust(&clone, true).await {
                Ok(true) => Ok(()),
                Ok(false) => Err("the entry was not in the file after the write".to_owned()),
                Err(error) => Err(error.to_string()),
            };
            (Some((host, clone)), written)
        }
        // Not written: the clone is looked up for the trust `confirm` asked again.
        RatingHost::Down { host } => (hosts.clone_of(&repo), Err(format!("{host} is down"))),
        RatingHost::Unfit { reason, .. } => (hosts.clone_of(&repo), Err(reason)),
        RatingHost::NoClone => (None, Err(crate::host::no_clone_reason(host.as_ref()))),
    };
    if let Err(reason) = &written {
        tracing::warn!(%repo, reason, "the trust entry was not written");
    }
    WorkOutcome::Trusted {
        repo,
        place,
        written,
    }
}

/// How often a start may lose its host before it fails.
const START_LOSSES: u32 = 3;

/// Runs `call` (a stop or a resume) on the Item's machine `host` (P3 Task 7: where its start
/// ran; none, the first that holds `repo`'s clone), the host waited for when it is down and the call run again when the host went (at most [`START_LOSSES`] times):
/// the Item's [`WorkOutcome::Worker`]. A call that cannot reach a host lands as `failed`
/// makes it (a stop's `StopFailed`, a resume's `StartFailed`).
async fn on_worker_host<F, Fut>(
    hosts: HostTokens,
    item: ItemId,
    (repo, host): (RepoName, Option<HostName>),
    call: F,
    failed: impl Fn(String) -> WorkerEvent,
) -> WorkOutcome
where
    F: Fn(crate::host::HostClient, std::path::PathBuf, workers::Retry, SessionLock) -> Fut,
    Fut: Future<Output = workers::Stage>,
{
    let mut losses = 0;
    // What the lost attempts left: the id a resume's `--bg --resume` printed (the 2A carry, as
    // a start's `Started::HostLost.id`) and whether that call ran (Ruling P5-R53).
    let mut retry = workers::Retry::default();
    let event = loop {
        let ready = match workers::ready_item_host(&hosts, &repo, host.as_ref()).await {
            Ok(ready) => ready,
            Err(reason) => break failed(reason),
        };
        match call(ready.client, ready.clone, retry.clone(), ready.lock).await {
            workers::Stage::Done(event) => break *event,
            workers::Stage::Lost(lost) => {
                retry.after(lost);
                losses += 1;
                if losses >= START_LOSSES {
                    break failed(format!("the host of {repo} was lost {losses} times"));
                }
            }
        }
    };
    WorkOutcome::Worker { item, event }
}

/// The stop of `order` on its clone's host ([`workers::stop_worker`]).
async fn stop(hosts: HostTokens, order: StopOrder) -> WorkOutcome {
    let failed = |reason: String| WorkerEvent::StopFailed {
        id: order.id.clone(),
        reason,
        then: order.then.clone(),
    };
    let call = |client: crate::host::HostClient,
                clone: std::path::PathBuf,
                _: workers::Retry,
                _: SessionLock| {
        let order = order.clone();
        async move { workers::stop_worker(&client, &clone, &order).await }
    };
    let outcome = on_worker_host(
        hosts,
        order.item.clone(),
        (order.repo.clone(), order.host.clone()),
        call,
        failed,
    )
    .await;
    if let WorkOutcome::Worker {
        item,
        event: WorkerEvent::StopFailed { reason, .. },
    } = &outcome
    {
        tracing::warn!(%item, reason, "the Worker's stop was not confirmed");
    }
    outcome
}

/// The clean up of `order` on its clone's host ([`workers::clean_up_worktree`]), the host
/// waited for when it is down (as a stop's) and the clean up run again when the host went (at
/// most [`START_LOSSES`] times): [`WorkOutcome::CleanedUp`].
async fn clean_up(hosts: HostTokens, order: CleanUpOrder) -> WorkOutcome {
    let mut losses = 0;
    let (outcome, refused) = loop {
        let ready = workers::ready_item_host(&hosts, &order.repo, order.host.as_ref()).await;
        let (client, clone, hooks) = match ready {
            Ok(ready) => {
                let hooks = crate::domain::path_on(&ready.home, crate::domain::publish::NO_HOOKS);
                (ready.client, ready.clone, hooks)
            }
            Err(reason) => break (Err(reason), Vec::new()),
        };
        match workers::clean_up_worktree(&client, &clone, &hooks, &order).await {
            workers::Cleaned::Done(outcome, refused) => break (outcome, refused),
            workers::Cleaned::Lost => {
                losses += 1;
                if losses >= START_LOSSES {
                    break (
                        Err(format!(
                            "the host of {} was lost {losses} times",
                            order.repo
                        )),
                        Vec::new(),
                    );
                }
            }
        }
    };
    if let Err(reason) = &outcome {
        tracing::warn!(item = %order.item, reason, "the clean up did not run");
    }
    WorkOutcome::CleanedUp {
        item: order.item,
        name: order.name,
        outcome,
        refused,
    }
}

/// The purge of `order`'s session logs on its clone's host ([`workers::purge_logs`]), the host
/// waited for when it is down (as a clean up's): [`WorkOutcome::LogPurged`].
async fn purge_logs(hosts: HostTokens, order: PurgeOrder) -> WorkOutcome {
    let ready = workers::ready_item_host(&hosts, &order.repo, order.host.as_ref()).await;
    let outcome = match ready {
        Ok(ready) => workers::purge_logs(&ready.client, &ready.clone, &order).await,
        Err(reason) => Err(reason),
    };
    match &outcome {
        Ok(deleted) => tracing::info!(
            item = %order.item,
            name = %order.name,
            deleted,
            "the session logs were purged"
        ),
        Err(reason) => {
            tracing::warn!(item = %order.item, name = %order.name, reason, "the session logs were not purged");
        }
    }
    WorkOutcome::LogPurged {
        item: order.item,
        name: order.name,
        outcome,
    }
}

/// The resume of `order` on its clone's host ([`workers::resume_worker`]).
async fn resume(hosts: HostTokens, order: ResumeOrder) -> WorkOutcome {
    let failed = |reason: String| WorkerEvent::StartFailed {
        reason: format!("the resume failed: {reason}"),
    };
    let call = |client: crate::host::HostClient,
                clone: std::path::PathBuf,
                retry: workers::Retry,
                lock: SessionLock| {
        let order = order.clone();
        async move { workers::resume_worker(&client, &clone, &order, &retry, &lock).await }
    };
    on_worker_host(
        hosts,
        order.item.clone(),
        (order.repo.clone(), order.host.clone()),
        call,
        failed,
    )
    .await
}

/// A Worker's start: the fill of `order` ([`fill`]), then `workers::start_worker` on the
/// clone's host, run again whole when the host went (the one rule adopts a row a `--bg` that
/// ran left, which counts as this start's own); its [`WorkOutcome::Worker`].
async fn start_worker(
    rater: Arc<Rater>,
    link: Arc<Link>,
    order: StartOrder,
    repo_facts: Option<RepoFacts>,
    me: String,
) -> WorkOutcome {
    let item = order.facts.id.clone();
    // The repository's dev server before its first Worker of the Run (D19, Ruling 2A-P9):
    // a server that does not come up holds its Items, and this start does not go on. An
    // Agent runs no dev server (2C-U8): its start checks none.
    if order.kind.role().is_none()
        && let Ok(repo) = RepoName::new(order.facts.item.repo.as_str())
    {
        let setup = rater.setup_of(&repo);
        if let Some(Err(reason)) = rater
            .dev_servers
            .before_start(
                &rater.hosts,
                (&repo, order.facts.item.machine()),
                setup.dev_server.value.as_ref(),
            )
            .await
        {
            return WorkOutcome::DevServer {
                repo,
                outcome: Err(reason),
            };
        }
    }
    let event = started(&rater, &link, &order, repo_facts.as_ref(), &me).await;
    if let WorkerEvent::StartFailed { reason } = &event {
        tracing::warn!(%item, reason, "the Worker did not start");
    }
    WorkOutcome::Worker { item, event }
}

/// What the start of `order` came to (see [`start`]).
async fn started(
    rater: &Rater,
    link: &Link,
    order: &StartOrder,
    repo_facts: Option<&RepoFacts>,
    me: &str,
) -> WorkerEvent {
    let failed = |reason: String| WorkerEvent::StartFailed { reason };
    let call = match fill(rater, link, order, repo_facts, me).await {
        Ok(call) => call,
        Err(reason) => return failed(reason),
    };
    let Ok(repo) = RepoName::new(order.facts.item.repo.as_str()) else {
        return failed("the Item names no repository".to_owned());
    };
    let mut bg_ran = false;
    let mut bg_id: Option<String> = None;
    let mut losses = 0;
    loop {
        let ready = workers::ready_item_host(&rater.hosts, &repo, Some(&call.host)).await;
        let client = match ready.map(|ready| (ready.host, ready.clone, ready.client)) {
            Ok((host, clone, client)) if host == call.host && clone == call.clone => client,
            Ok(_) => return failed("the clone moved to another place during the start".to_owned()),
            Err(reason) => return failed(reason),
        };
        // After a `--bg` of this start ran, the Worker's own row is this start's whatever its
        // turn (it may have ended while the host was lost): an orphan's, as an engine that
        // died after its `--bg` leaves.
        let own = order.orphan || bg_ran;
        let started = workers::start_worker(
            &client,
            &call,
            order.stored.as_deref(),
            own,
            order.began_at,
            bg_id.as_deref(),
        );
        match started.await {
            Started::Row {
                id,
                session_id,
                adopted,
            } => {
                // A row a `--bg` of this start (or of the engine that died in it) left
                // is a paid start.
                let adopted = adopted && !bg_ran && !order.orphan;
                return WorkerEvent::Started {
                    id,
                    session_id,
                    host: call.host,
                    port: order.facts.port,
                    name: call.name,
                    adopted,
                    // An adopted row's prompt is not this start's fill.
                    conflict: (!adopted).then_some(order.facts.conflict),
                };
            }
            Started::Untrusted => {
                return WorkerEvent::Untrusted {
                    repo,
                    host: call.host,
                    clone: call.clone,
                };
            }
            Started::Failed(reason) => return failed(reason),
            Started::HostLost { bg_ran: ran, id } => {
                bg_ran |= ran;
                // The id the `--bg` printed: the next try finds that row exactly.
                bg_id = id.or(bg_id);
                losses += 1;
                if losses >= START_LOSSES {
                    return failed(format!("{} was lost {losses} times", call.host));
                }
            }
        }
    }
}

/// Fills the start of `order` (`workers::fill_start`) with the Setup `rater` holds of its
/// repository and the facts a reader read of it (`repo_facts`, the machine's), and logs what
/// came of it.
async fn fill(
    rater: &Rater,
    link: &Link,
    order: &StartOrder,
    repo_facts: Option<&RepoFacts>,
    me: &str,
) -> Result<workers::StartCall, String> {
    let repo = RepoName::new(order.facts.item.repo.as_str()).ok();
    let setup = repo
        .as_ref()
        .map_or_else(ResolvedSetup::defaults, |repo| rater.setup_of(repo));
    let issue = match issue_facts(rater, link, order).await {
        Ok(issue) => issue,
        Err(reason) => {
            let failed = Err(reason);
            workers::log_fill(&order.facts.id, &failed);
            return failed;
        }
    };
    let facts = workers::FillFacts {
        setup: &setup,
        repo: repo_facts,
        me,
        issue: issue.as_ref().map(|read| read.issue.as_str()),
        pr: issue.as_ref().and_then(|read| read.pr.as_deref()),
        github: &rater.github,
    };
    let filled = workers::fill_start(&rater.hosts, order, facts).await;
    workers::log_fill(&order.facts.id, &filled);
    filled
}

/// What a Worker's start read of GitHub for its prompt ([`issue_facts`]): the issue's facts and
/// its branch's PR, each one JSON line.
struct StartRead {
    /// The rater's facts of the issue (title, body, comments, parent and the rest).
    issue: String,
    /// The Item's PR (its number, title, body and changed files) as the same read links it
    /// to the issue: the PR the Item follows when it has one, else the one the rating read;
    /// none when the read links no such PR (the prompt then has no PR block).
    pr: Option<String>,
}

/// The issue's facts a Worker's start puts in its prompt (D3, spec §10 rule 5: the agent has
/// no `gh`): the rater's facts read again at the fill under the GraphQL budget, as the QA
/// author and the plan reviewer read them, bounded with a note per cut
/// (`issue_facts::prompt_facts`, issue #33), and from the same read its branch's PR (no read
/// of its own: the issue's linked PRs carry their number, title, body and files). A read that
/// GitHub holds back tells the Run why it waits (`WorkOutcome::Waiting`, through `link`). The
/// cause, design and Brainstorm Agents' and the planner's starts read it too (their `gh` is
/// signed out; issue #33: the plan and the work read the same facts). None for a start whose
/// prompt takes no issue: a request Item's and the cherry-pick Worker's.
///
/// # Errors
///
/// The read failed for good: the start does not go on (a Worker with no issue and no `gh`
/// would work blind), and `retry` tries again.
async fn issue_facts(
    rater: &Rater,
    link: &Link,
    order: &StartOrder,
) -> Result<Option<StartRead>, String> {
    // The cause, design and Brainstorm Agents take it too (P1 review Minor 1: their `gh` is
    // signed out; a Brainstorm session's subject is the issue's text, Ruling R22), and the
    // planner (issue #33: it plans from the issue whole, not the TLDR alone).
    let takes_issue = matches!(
        order.kind,
        StartKind::First
            | StartKind::Escalation { .. }
            | StartKind::Branch { .. }
            | StartKind::Agent {
                role: Role::Cause | Role::Design | Role::Brainstorm | Role::Plan
            }
    );
    let item = &order.facts.item;
    let Some(key) = item.issue_key().filter(|_| takes_issue) else {
        return Ok(None);
    };
    let project = rater.project_of(order.facts.item.batch.as_ref());
    let fields = rating_fields(&rater.setup_of(&key.repo), &order.flow);
    let facts = patiently(&rater.github, Some(link), || {
        read_rating_facts(
            &rater.github,
            &key,
            &fields,
            project.as_deref(),
            CallKind::UserRead,
        )
    })
    .await
    .map_err(|reason| format!("the issue did not read: {reason}"))?;
    // A struct of strings, numbers and string-keyed maps always serializes.
    Ok(Some(StartRead {
        // Bounded, with a note per cut (issue #33): the planner and the Worker read the same.
        issue: crate::domain::issue_facts::prompt_facts(&facts),
        pr: branch_pr(item, &facts).map(|pr| serde_json::to_string(pr).unwrap_or_default()),
    }))
}

/// Notes in `down` a dev server's check, of the whole repository's server and those of the
/// Parts `parts` (issue #7): an `Err` puts its repository in with those Parts, whose servers
/// the recheck reads; an `Ok` takes it out.
fn note_down(down: &mut BTreeMap<RepoName, Vec<String>>, outcome: &WorkOutcome, parts: &[String]) {
    if let WorkOutcome::DevServer { repo, outcome } = outcome {
        if outcome.is_ok() {
            down.remove(repo);
        } else {
            down.insert(repo.clone(), parts.to_vec());
        }
    }
}

/// One dev server's check a [`Work::Serve`] asks: the repository, its machine and the Parts
/// whose servers it checks too.
type ServeOrder = (RepoName, Option<HostName>, Vec<String>);

/// The dev servers' checks `command`'s work asks for ([`Work::Serve`]): each repository with
/// its machine and its Parts.
fn serve_work(command: &WorkCommand) -> Vec<ServeOrder> {
    let (WorkCommand::Applied(work) | WorkCommand::Work(work)) = command else {
        return Vec::new();
    };
    work.iter()
        .filter_map(|work| match work {
            Work::Serve { repo, host, parts } => Some((repo.clone(), host.clone(), parts.clone())),
            _ => None,
        })
        .collect()
}

/// The repositories whose Setup `command`'s work asks to read ([`Work::ReadSetup`]).
fn setup_work(command: &WorkCommand) -> Vec<RepoName> {
    let (WorkCommand::Applied(work) | WorkCommand::Work(work)) = command else {
        return Vec::new();
    };
    work.iter()
        .filter_map(|work| match work {
            Work::ReadSetup { repo } => Some(repo.clone()),
            _ => None,
        })
        .collect()
}

/// What `command`'s work asks of the usage window (spec §8.7): the repository of the probe a
/// start waits for ([`Work::ReadWindows`]), and the earliest wake a window card's No asked
/// ([`Work::WakeAt`]).
fn window_work(command: &WorkCommand) -> (Option<RepoName>, Option<Timestamp>) {
    let (WorkCommand::Applied(work) | WorkCommand::Work(work)) = command else {
        return (None, None);
    };
    let probe = work.iter().find_map(|work| match work {
        Work::ReadWindows { repo } => Some(repo.clone()),
        _ => None,
    });
    let wake = work
        .iter()
        .filter_map(|work| match work {
            Work::WakeAt { at } => Some(at.clone()),
            _ => None,
        })
        .min_by_key(Timestamp::epoch_millis);
    (probe, wake)
}

/// The farthest a wake is set ahead: a window resets within a week, so a later `resetsAt` is a
/// stream's oddity, and the loop wakes then and reads again (whole-branch review M15).
const MOST_AHEAD: Duration = Duration::from_hours(30 * 24);

/// The instant of the loop's clock at `at` on the wall clock; now for an `at` already past, and
/// at most [`MOST_AHEAD`] on: an absurd reset never overflows the clock (`Instant + Duration`
/// panics past the platform's range, which on macOS is near).
fn instant_of(at: &Timestamp) -> tokio::time::Instant {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        });
    let ahead = u64::try_from(at.epoch_millis().saturating_sub(now_ms)).unwrap_or(0);
    tokio::time::Instant::now() + Duration::from_millis(ahead).min(MOST_AHEAD)
}

#[cfg(test)]
mod wake_tests {
    use super::*;

    /// Whole-branch review M15: a reset at the end of time is a wake [`MOST_AHEAD`] on, never a
    /// panic; one already past is now.
    #[tokio::test]
    async fn an_absurd_reset_wakes_at_most_a_month_on() {
        let before = tokio::time::Instant::now();
        let far = instant_of(&Timestamp::from_epoch_millis(i64::MAX));
        assert!(far <= tokio::time::Instant::now() + MOST_AHEAD);
        assert!(far >= before + MOST_AHEAD);
        let past = instant_of(&Timestamp::from_epoch_millis(0));
        assert!(past <= tokio::time::Instant::now());
    }
}

#[cfg(test)]
mod setup_work_tests {
    use super::*;

    #[test]
    fn a_setup_read_is_picked_from_the_commits_work() {
        let demo = RepoName::new("acme/demo").unwrap();
        let api = RepoName::new("acme/api").unwrap();
        let command = WorkCommand::Applied(vec![
            Work::ReadWindows { repo: api.clone() },
            Work::ReadSetup { repo: demo.clone() },
            Work::ReadSetup { repo: api.clone() },
        ]);
        assert_eq!(setup_work(&command), [demo.clone(), api]);
        assert_eq!(
            setup_work(&WorkCommand::Work(vec![Work::ReadSetup {
                repo: demo.clone()
            }])),
            [demo]
        );
        assert_eq!(
            setup_work(&WorkCommand::Parked(BTreeSet::new())),
            Vec::<RepoName>::new()
        );
    }
}

/// `repo`'s dev servers' check on the machine `host` (`workers::DevServers::ensure_all`; none:
/// the first that holds the clone): the whole repository's server, then those of the Parts
/// `parts` (`ResolvedSetup::qa_servers`, issue #7). Its [`WorkOutcome::DevServer`] with those
/// Parts, none for a Setup with none of these servers.
async fn ensure_dev_server(
    rater: Arc<Rater>,
    (repo, host, parts): ServeOrder,
) -> Option<(WorkOutcome, Vec<String>)> {
    let servers = rater.setup_of(&repo).qa_servers(&parts);
    let outcome = rater
        .dev_servers
        .ensure_all(&rater.hosts, (&repo, host.as_ref()), &servers)
        .await?;
    Some((WorkOutcome::DevServer { repo, outcome }, parts))
}

/// The repositories of the text requests `command`'s work rates.
fn requested_repos(command: &WorkCommand) -> Vec<RepoName> {
    let (WorkCommand::Applied(work) | WorkCommand::Work(work)) = command else {
        return Vec::new();
    };
    work.iter()
        .filter_map(|work| match work {
            Work::Rate {
                subject: RatingSubject::Request { repo, .. },
                ..
            } => Some(repo.clone()),
            _ => None,
        })
        .collect()
}

/// The repositories whose trust and reviewers this reader read ([`WorkOutcome::RepoRead`]):
/// the board step's, then each one a poll's change or a request brings in, read once (Task 6's
/// review; Ruling 2A-P18 named the board step's alone), with what was read kept in the
/// machine's [`Machine::repos`]: the executor's fill of a Worker takes its "me".
struct ReposRead {
    read: BTreeSet<RepoName>,
    facts: Arc<Mutex<BTreeMap<RepoName, RepoFacts>>>,
}

impl ReposRead {
    /// A reader's, with none read yet, keeping what it reads in `machine`'s.
    fn of(machine: &Machine) -> Self {
        Self {
            read: BTreeSet::new(),
            facts: Arc::clone(&machine.repos),
        }
    }

    /// Reads each of `repos` this Run has not read (`start::facts_of`) and sends its
    /// [`WorkOutcome::RepoRead`]; `false` once the actor is gone. A repository no host holds a
    /// clone of is not read, and is tried again when it comes again. The reads run in the
    /// Run's loop: one trust read and one `git show` per new repository, which is rare.
    async fn read_new(
        &mut self,
        (hosts, setups): (&HostTokens, &watch::Receiver<SetupBook>),
        repos: &[RepoName],
        me: &str,
        link: &Link,
    ) -> bool {
        // Each with its Tie (review I3): read on the Tie's machine.
        let new: Vec<(RepoName, crate::domain::repo_setup::MachineTie)> = {
            let book = setups.borrow();
            repos
                .iter()
                .filter(|repo| !self.read.contains(*repo))
                .map(|repo| {
                    let tie = book
                        .by_repo
                        .get(repo)
                        .map(|setup| setup.machines.value.clone())
                        .unwrap_or_default();
                    (repo.clone(), tie)
                })
                .collect()
        };
        if new.is_empty() {
            return true;
        }
        for facts in start::facts_of(hosts, &new, me).await {
            self.read.insert(facts.repo.clone());
            self.facts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(facts.repo.clone(), facts.clone());
            if !link.send(WorkOutcome::RepoRead(facts)).await {
                return false;
            }
        }
        true
    }
}

/// The trust writes ([`Work::Trust`]), each task with its repository, run one at a time
/// (Ruling F5): two writes at once read, merge and rename the same `.claude.json`, and the
/// later rename drops the earlier key. The rest wait in `pending`, in arrival order.
#[derive(Default)]
struct TrustWrites {
    tasks: JoinSet<WorkOutcome>,
    repos: HashMap<task::Id, RepoName>,
    pending: VecDeque<RepoName>,
}

impl TrustWrites {
    /// Queues the trust write of each of `repos`, and starts the next one waiting (`write`:
    /// [`write_trust`] on its clone's host) when none runs. The Run's loop calls it at each
    /// turn, so the write after one that ended starts then.
    fn spawn<F, Fut>(&mut self, repos: Vec<RepoName>, write: F)
    where
        F: Fn(RepoName) -> Fut,
        Fut: Future<Output = WorkOutcome> + Send + 'static,
    {
        self.pending.extend(repos);
        if self.tasks.is_empty()
            && let Some(repo) = self.pending.pop_front()
        {
            self.repos
                .insert(self.tasks.spawn(write(repo.clone())).id(), repo);
        }
    }

    fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// The next write that ended, with its repository; a write that panicked is not written,
    /// with why. `None` once none runs. Cancel-safe: nothing is awaited after a task is joined.
    async fn next(&mut self) -> Option<(RepoName, WorkOutcome)> {
        loop {
            let (id, outcome) = match self.tasks.join_next_with_id().await? {
                Ok((id, outcome)) => (id, Some(outcome)),
                Err(error) => {
                    tracing::error!(%error, "a trust write ended without a result");
                    (error.id(), None)
                }
            };
            let Some(repo) = self.repos.remove(&id) else {
                continue;
            };
            let outcome = outcome.unwrap_or_else(|| WorkOutcome::Trusted {
                repo: repo.clone(),
                place: None,
                written: Err("the write stopped".to_owned()),
            });
            return Some((repo, outcome));
        }
    }
}

/// The reads of the issues requests name ([`Work::ReadRequest`]), each task with its request.
#[derive(Default)]
struct RequestReads {
    tasks: JoinSet<Result<Row, String>>,
    requests: HashMap<task::Id, queue::RequestToRead>,
}

impl RequestReads {
    /// Starts the read of each issue `key` a `request` names.
    fn spawn(&mut self, rater: &Arc<Rater>, me: &str, reads: Vec<queue::RequestToRead>) {
        for read in reads {
            let task = start::read_request(Arc::clone(rater), me.to_owned(), read.key.clone());
            self.requests.insert(self.tasks.spawn(task).id(), read);
        }
    }

    fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// The next read that ended, with its request; a read that panicked fails with why.
    /// `None` once none runs. Cancel-safe: nothing is awaited after a task is joined.
    async fn next(&mut self) -> Option<(queue::RequestToRead, Result<Row, String>)> {
        loop {
            let (id, outcome) = match self.tasks.join_next_with_id().await? {
                Ok(done) => done,
                Err(error) => {
                    tracing::error!(%error, "a request's read ended without a result");
                    (error.id(), Err(format!("the read stopped: {error}")))
                }
            };
            if let Some(request) = self.requests.remove(&id) {
                return Some((request, outcome));
            }
        }
    }
}

/// The start step's board read, each that fails for good one [`WorkOutcome::BoardUnread`] per
/// distinct reason and read again each poll interval (3B-U4): a task of its own beside the
/// Run's loop (3B-U6). None once the actor is gone.
#[expect(
    clippy::too_many_arguments,
    reason = "the board read's clients and each watch the actor tells the reader"
)]
async fn read_board(
    github: GithubClient,
    hosts: HostTokens,
    begin: Begin,
    setups: watch::Receiver<SetupBook>,
    parked: watch::Receiver<BTreeSet<ItemId>>,
    elsewhere: watch::Receiver<BTreeSet<IssueKey>>,
    link: Arc<Link>,
    write_guard: bool,
) -> Option<(BoardRead, start::Seen)> {
    let step = start::StartStep {
        github: &github,
        hosts: &hosts,
        link: &link,
        write_guard,
    };
    let mut shown: Option<String> = None;
    let mut ask_logins = true;
    loop {
        if ask_logins {
            hosts.reread_logins();
        }
        match step.read(&begin, &setups, &parked, &elsewhere).await {
            Ok(read) => return Some(read),
            Err(reason) => {
                ask_logins = start::wants_the_logins(&reason);
                if shown.as_ref() != Some(&reason) {
                    let unread = WorkOutcome::BoardUnread {
                        reason: reason.clone(),
                    };
                    if !link.send(unread).await {
                        return None;
                    }
                    shown = Some(reason);
                }
                tokio::time::sleep(github.poll_interval(probe_resource(&begin.scope))).await;
            }
        }
    }
}

/// Runs `call` until GitHub answers it: a wait sits the wait out and tries again, after
/// telling the actor the Run waits when `link` is given (the start step's reads, whose
/// waits keep the Run booting). `Err` with the reason when it fails for good.
async fn patiently<T, F, Fut>(
    github: &GithubClient,
    link: Option<&Link>,
    call: F,
) -> Result<T, String>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, ReadError>>,
{
    loop {
        match call().await {
            Ok(value) => return Ok(value),
            Err(ReadError::Permanent(reason)) => return Err(reason),
            Err(ReadError::Wait(state)) => {
                if let Some(link) = link {
                    tracing::info!(batch = %link.batch, ?state, "the read waits for GitHub");
                }
                wait_out(github, &state).await;
            }
        }
    }
}

/// Waits before the next try. A limit: until its `until`, or until the client says `ok`
/// again, whichever comes first, and at least [`LIMIT_WAIT_FLOOR`] (below the floor the
/// client refuses without waiting, so the read must). Unreachable: no wait here; the
/// client's lane holds the next call for its back-off, and that call lifts the state.
async fn wait_out(github: &GithubClient, state: &GithubState) {
    let GithubState::Limited { until, .. } = state else {
        return;
    };
    let left = until
        .epoch_millis()
        .saturating_sub(github.now().epoch_millis());
    let wait = Duration::from_millis(u64::try_from(left).unwrap_or(0)).max(LIMIT_WAIT_FLOOR);
    let mut state = github.state();
    let lifted = async {
        tokio::time::sleep(LIMIT_WAIT_FLOOR).await;
        let _ = state.wait_for(|state| *state == GithubState::Ok).await;
    };
    let _ = tokio::time::timeout(wait, lifted).await;
}

#[cfg(test)]
mod trust_write_tests {
    use super::*;

    /// Ruling F5: two trust writes at once read, merge and rename the same `.claude.json`, so
    /// one key can be lost. The writes run one at a time: a second starts only after the first
    /// ended, and each reports its own outcome.
    #[tokio::test]
    async fn trust_writes_run_one_at_a_time() {
        let active = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let write = |repo: RepoName| {
            let active = Arc::clone(&active);
            let most = Arc::clone(&most);
            async move {
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
                active.fetch_sub(1, Ordering::SeqCst);
                WorkOutcome::Trusted {
                    repo,
                    place: None,
                    written: Ok(()),
                }
            }
        };
        let mut trusts = TrustWrites::default();
        let repos = ["acme/demo", "acme/api", "acme/web"].map(|repo| RepoName::new(repo).unwrap());
        trusts.spawn(repos.to_vec(), write);

        let mut ended = Vec::new();
        while let Some((repo, _)) = trusts.next().await {
            ended.push(repo);
            // The Run's loop hands the queue's new writes (none here) at each turn.
            trusts.spawn(Vec::new(), write);
        }

        assert_eq!(ended, repos.to_vec(), "each write ended, in order");
        assert_eq!(most.load(Ordering::SeqCst), 1, "never two writes at once");
    }
}

#[cfg(test)]
mod machine_tests {
    use super::*;
    use crate::domain::repo_setup::{Command, DevServer};

    /// `repo`'s Setup with a dev server whose Worker ports start at `worker_ports`.
    fn serving(worker_ports: u16) -> ResolvedSetup {
        let mut setup = ResolvedSetup::defaults();
        setup.dev_server.value = Some(DevServer {
            command: Command::parse("npm run dev").unwrap(),
            port: worker_ports - 1,
            worker_ports,
            start_timeout_secs: crate::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS,
        });
        setup
    }

    /// Ruling R18: the Worker ports are the machine's fact. Each reader reads the ports of every
    /// repository with a dev server (not only its own batch's), so a report of one batch never
    /// drops what another's held: `PortFacts::learn_read` replaces its set with each report.
    #[test]
    fn a_reader_reports_every_repositorys_worker_ports() {
        let demo = RepoName::new("acme/demo").unwrap();
        let api = RepoName::new("acme/api").unwrap();
        let web = RepoName::new("acme/web").unwrap();
        let book = SetupBook {
            by_repo: [
                (demo.clone(), serving(4101)),
                (api.clone(), serving(5101)),
                (web, ResolvedSetup::defaults()),
            ]
            .into(),
            flows: BTreeMap::new(),
            other_flows: BTreeMap::new(),
            item_flows: BTreeMap::new(),
            paused: false,
        };

        let read: Vec<(RepoName, u16)> = book
            .dev_servers()
            .into_iter()
            .map(|(repo, at)| (repo, at.server.worker_ports))
            .collect();

        assert_eq!(
            read,
            [(api, 5101), (demo, 4101)],
            "every dev server, no other"
        );
    }

    /// Issue #7: a Part's dev server is read too, after the whole repository's.
    #[test]
    fn a_reader_reads_the_worker_ports_of_each_parts_server() {
        let demo = RepoName::new("acme/demo").unwrap();
        let mut setup = serving(4101);
        setup.parts.value = vec![crate::domain::repo_setup::Part {
            path: "packages/ui".to_owned(),
            checks: Vec::new(),
            dev_server: Some(DevServer {
                command: Command::parse("npm run storybook").unwrap(),
                port: 6006,
                worker_ports: 6106,
                start_timeout_secs: crate::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS,
            }),
        }];
        let book = SetupBook {
            by_repo: [(demo.clone(), setup)].into(),
            ..SetupBook::default()
        };

        let read: Vec<(Option<String>, u16)> = book
            .dev_servers()
            .into_iter()
            .map(|(_, at)| (at.part, at.server.worker_ports))
            .collect();

        assert_eq!(read, [(None, 4101), (Some("packages/ui".to_owned()), 6106)]);
    }

    /// Ruling R18: one count of the ratings' places for every reader of the machine.
    #[test]
    fn the_machine_holds_three_rating_places() {
        let machine = Machine::default();
        let other = machine.clone();
        let places: Vec<_> = (0..3)
            .map(|_| Arc::clone(&machine.ratings).try_acquire_owned().unwrap())
            .collect();
        assert!(
            Arc::clone(&other.ratings).try_acquire_owned().is_err(),
            "a fourth waits, whichever reader asks"
        );
        drop(places);
    }
}
