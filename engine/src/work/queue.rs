//! A batch's rating queue (spec §3, Start step 10, and Rating): what to rate next, when the
//! ratings settle, which hosts they wait for, and one rating's I/O.
//!
//! [`RatingQueue`] is the bookkeeping: [`Work::Rate`] in arrival order (an Item queued or
//! running once), at most [`RATINGS_AT_ONCE`] in flight in this reader (each then waits for one
//! of the machine's three places, `super::Machine`, before its paid call). User-flow P3 deleted
//! the rating cap. A retry is part of its rating. An Item whose probe line changed while its
//! own rating ran (its text may have moved under the call, which hashes the text it read) is
//! rated again once that rating ends, when the change's work asks for it (Ruling B-F1).
//!
//! [`rate_item`] is one rating: the issue's facts (no `gh` for the rater), the clone's host,
//! the engine's branch checks, then `rate` with the prompt the repository's Setup fills. While the
//! host is down the rating waits on the hosts' changes, and says so, so the host shows as
//! awaited; it is handed only a live client (Ruling B-T3f: three losses fail a try). A
//! repository's Setup read says so too ([`Waiter::Setup`]): the host it waits for is awaited.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OnceCell, mpsc, watch};

use super::rate::{NO_CLONE, RateCall, big_repo, branch_on_origin, fence_id, rate};
use super::{RaterBook, SetupBook, WorkCommand};
use crate::domain::flow::ResolvedFlow;
use crate::domain::flow::StepSettings;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::repo_setup::ResolvedSetup;
use crate::domain::routing;
use crate::domain::{
    AgentCall, BranchCheck, CallKind, Decided, HostName, HostTools, InboxId, IssueKey, IssueState,
    ItemId, ItemNumber, RATER_TIMEOUT, RATINGS_AT_ONCE, RaterInput, RatingFacts, RatingOutcome,
    RatingRules, RatingSubject, RepoName, Work, WorkOutcome, cherry_pick_branch, rater_call,
    rater_prompt, rating_fields, rating_schema, resume_branch_of, resume_not_used, text_hash,
    with_override_note,
};
use crate::domain::{LinkedPrFacts, linked_pr_of};
use crate::github::{GithubClient, read_rating_facts};
use crate::host::{HostClient, HostTokens, RatingHost};

/// Why a rating fails when the hosts stopped while it waited for one.
const HOSTS_GONE: &str = "the hosts stopped";

/// What the queue starts next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Next {
    /// A rating, now.
    Rate {
        /// The Item.
        item: ItemId,
        /// What it is rated on.
        subject: RatingSubject,
    },
}

/// What waits for a host: a rating of an Item, or the Setup read of a repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Waiter {
    /// The rating of this Item.
    Rating(ItemId),
    /// The Setup read of this repository (`setup::read_setup`).
    Setup(RepoName),
    /// The issue draft's call of this request (`draft::draft`, P4 Task 6): it says so on the
    /// request too.
    Draft(InboxId),
}

/// A rating's or a Setup read's word on the host it waits for: `Some` while it waits, `None`
/// once it does not.
#[derive(Debug)]
pub(super) struct Waiting {
    /// What waits.
    pub(super) waiter: Waiter,
    /// The host it waits for.
    pub(super) host: Option<HostName>,
    /// Bounded resources: it waits for a model place on `host`, which is up, not for the host
    /// itself (a setup read, an issue draft: the HUD's MODEL PLACE).
    pub(super) place: bool,
}

/// The Run's rating bookkeeping (see the module's doc).
#[derive(Debug)]
pub(super) struct RatingQueue {
    pending: VecDeque<(ItemId, RatingSubject)>,
    running: BTreeSet<ItemId>,
    /// The running Items whose probe line a poll's change named since their rating started.
    touched: BTreeSet<ItemId>,
    /// The ratings asked for while their Item ran and was touched: queued once it ends.
    requeue: BTreeMap<ItemId, RatingSubject>,
    parked: BTreeSet<ItemId>,
    /// The actor's answers so far: one per result sent.
    applied: usize,
    /// Whether something happened since the last `Settled`: true at the start, so a board
    /// with nothing to rate still settles once and is asked the gate.
    dirty: bool,
    /// The host each waiting rating or Setup read waits for.
    waits: BTreeMap<Waiter, HostName>,
    /// The requests whose issue waits to be read, in arrival order.
    reads: VecDeque<RequestToRead>,
    /// The issues queued or being read, each with its doc: each is read once at a time (an Add
    /// work doc's links each).
    reading: BTreeSet<(InboxId, IssueKey)>,
}

/// One issue read a doc asked ([`Work::ReadRequest`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RequestToRead {
    /// The request or `addWork` doc.
    pub(super) request: InboxId,
    /// The issue.
    pub(super) key: IssueKey,
    /// An Add work link's hold; `None` for a request's issue.
    pub(super) hold: Option<bool>,
}

impl RatingQueue {
    /// The queue of a batch's task, with the Items the user `parked`.
    pub(super) fn new(parked: BTreeSet<ItemId>) -> Self {
        Self {
            pending: VecDeque::new(),
            running: BTreeSet::new(),
            touched: BTreeSet::new(),
            requeue: BTreeMap::new(),
            parked,
            applied: 0,
            dirty: true,
            waits: BTreeMap::new(),
            reads: VecDeque::new(),
            reading: BTreeSet::new(),
        }
    }

    /// Takes one command of the actor's.
    pub(super) fn take(&mut self, command: WorkCommand) {
        match command {
            WorkCommand::Applied(work) => {
                self.applied += 1;
                self.add(work);
            }
            // An inbox doc's commit (an answer): its work, and even with none it may change
            // the plan, so the Run settles again and the gate re-plans (Ruling B-T7a).
            WorkCommand::Work(work) => {
                self.dirty = true;
                self.add(work);
            }
            // The plan marks a parked Item: a new set settles the Run again (issue #14).
            WorkCommand::Parked(parked) => {
                if parked != self.parked {
                    self.parked = parked;
                    self.dirty = true;
                }
            }
            // The Run's loop runs a Worker's start, stop, resume and tail read; none is a
            // rating. The ratings' setup is the Run loop's, which hands each rating its own.
            WorkCommand::Start(_)
            | WorkCommand::Raters(_)
            | WorkCommand::Stop(_)
            | WorkCommand::CleanUp(_)
            | WorkCommand::PurgeLog(_)
            | WorkCommand::Resume(_)
            | WorkCommand::Tail(_)
            | WorkCommand::Relay(_)
            | WorkCommand::Qa(_)
            | WorkCommand::ServeQa(_)
            | WorkCommand::StopQa(_)
            | WorkCommand::QaRun(_)
            | WorkCommand::DeepQaRun(..)
            | WorkCommand::QaReady(_)
            | WorkCommand::Checks(_)
            | WorkCommand::Review(_)
            | WorkCommand::OwnCommand(_)
            | WorkCommand::OwnReview(_)
            | WorkCommand::FreshAgent(_)
            | WorkCommand::Push(_)
            | WorkCommand::FetchBase(_)
            | WorkCommand::PushShots(_)
            | WorkCommand::QuickRead(_)
            | WorkCommand::ReadChanges(_)
            | WorkCommand::DeepReview(_)
            | WorkCommand::DesignCheck(_)
            | WorkCommand::PlanReview(_)
            | WorkCommand::Follow(_)
            | WorkCommand::Close => {}
        }
    }

    /// Queues each rating of `work` whose Item is neither queued nor running, and each
    /// request's read whose request is neither queued nor being read (a resent doc). A
    /// rating of a running Item a change touched waits for that rating's end.
    fn add(&mut self, work: Vec<Work>) {
        for work in work {
            match work {
                Work::Rate { item, subject } => {
                    if self.running.contains(&item) {
                        if self.touched.contains(&item) {
                            self.requeue.insert(item, subject);
                        }
                        continue;
                    }
                    if !self.pending.iter().any(|(queued, _)| *queued == item) {
                        self.pending.push_back((item, subject));
                        self.dirty = true;
                    }
                }
                Work::ReadRequest { request, key, hold } => {
                    if self.reading.insert((request.clone(), key.clone())) {
                        self.reads.push_back(RequestToRead { request, key, hold });
                        self.dirty = true;
                    }
                }
                // The actor keeps a Worker's work from the queue: it runs on the Worker side
                // (Task 11), never as a rating.
                // The Run's loop runs a dev server's check (`workers::DevServers::ensure`), and
                // hands the poll's task its work (`poll::PollWork`).
                // The executor's (Ruling R18): a trust write is one of no Item.
                Work::Trust { .. }
                | Work::CloneRepo { .. }
                | Work::TrustAtConnect { .. }
                | Work::ReadAccess { .. }
                | Work::Dispatch { .. }
                | Work::Stop { .. }
                | Work::CleanUp { .. }
                | Work::PurgeLog { .. }
                | Work::Resume { .. }
                | Work::Tail { .. }
                | Work::Relay { .. }
                | Work::Qa { .. }
                | Work::ServeQa { .. }
                | Work::StopQa { .. }
                | Work::RunQa { .. }
                | Work::RunDeepQa { .. }
                | Work::CheckQaReady { .. }
                | Work::Serve { .. }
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
                | Work::ReadChanges { .. }
                | Work::QuickRead { .. }
                | Work::DeepReview { .. }
                | Work::DropPrRef { .. }
                | Work::ReadFlowFile { .. }
                | Work::DraftIssue { .. }
                | Work::CreateIssue { .. }
                | Work::CreateTakeOverIssue { .. } => {}
            }
        }
    }

    /// The requests whose issue to read now, in arrival order: reads are not capped or
    /// limited (each is one `ReadIssues` call, a read the user started).
    pub(super) fn take_reads(&mut self) -> Vec<RequestToRead> {
        self.reads.drain(..).collect()
    }

    /// The read of `read`'s issue ended; its result goes out next.
    pub(super) fn read(&mut self, read: &RequestToRead) {
        self.reading
            .remove(&(read.request.clone(), read.key.clone()));
        self.dirty = true;
    }

    /// What starts next, with `running` ratings of this reader in flight: the first queued Item
    /// that is not parked, while fewer than [`RATINGS_AT_ONCE`] are (the per-reader limit of
    /// three in-flight ratings; the machine-wide limit of three paid calls is the `Machine`'s
    /// places, which each rating takes later); `None` when nothing is queued or the reader has
    /// three in flight.
    pub(super) fn next(&mut self, running: usize) -> Option<Next> {
        loop {
            let (item, subject) = self.pending.pop_front()?;
            if self.parked.contains(&item) {
                continue;
            }
            if running >= RATINGS_AT_ONCE {
                self.pending.push_front((item, subject));
                return None;
            }
            self.running.insert(item.clone());
            return Some(Next::Rate { item, subject });
        }
    }

    /// A poll's change goes out, naming the Items whose probe line changed: the plan may
    /// change with it, so the Run settles again once its answer is in, even with nothing to
    /// rate (a Status change); and a running Item it names is touched.
    pub(super) fn changed(&mut self, items: &BTreeSet<ItemId>) {
        self.dirty = true;
        self.touched
            .extend(items.intersection(&self.running).cloned());
    }

    /// The rating of `item` ended; its result goes out next. A rating asked for while it ran
    /// and was touched is queued now, behind that result.
    pub(super) fn finished(&mut self, item: &ItemId) {
        self.running.remove(item);
        self.touched.remove(item);
        if let Some(subject) = self.requeue.remove(item) {
            self.pending.push_back((item.clone(), subject));
        }
        self.dirty = true;
    }

    /// Whether the ratings settled now, with `sent` results sent so far: every result has
    /// its answer, nothing is queued, and something happened since the last `Settled`. Says
    /// `true` once; the caller sends `Settled` (no rating may be running, which the caller
    /// knows).
    pub(super) fn settles(&mut self, sent: usize) -> bool {
        // A request's issue still read adds an Item to the plan: the reader settles after it.
        let settles = self.dirty
            && self.applied == sent
            && self.pending.is_empty()
            && self.reading.is_empty();
        if settles {
            self.dirty = false;
        }
        settles
    }

    /// Notes that `waiter` (a rating, a Setup read) waits for `host` (or no longer waits); the
    /// hosts the Run waits for when that changed the set.
    pub(super) fn awaits(
        &mut self,
        waiter: &Waiter,
        host: Option<HostName>,
    ) -> Option<BTreeSet<HostName>> {
        let before = self.awaited();
        match host {
            Some(host) => self.waits.insert(waiter.clone(), host),
            None => self.waits.remove(waiter),
        };
        let after = self.awaited();
        (after != before).then_some(after)
    }

    fn awaited(&self) -> BTreeSet<HostName> {
        self.waits.values().cloned().collect()
    }
}

/// What every rating of a Run shares.
pub(super) struct Rater {
    pub(super) github: GithubClient,
    pub(super) hosts: HostTokens,
    /// Each repository's Setup, as the actor last told: read as each rating, fill and dev
    /// server check begins.
    pub(super) setups: watch::Receiver<SetupBook>,
    /// The issues of the workspace's other groups (`super::BatchStart::elsewhere`): a
    /// request's read classifies an umbrella with children there as an umbrella.
    pub(super) elsewhere: watch::Receiver<BTreeSet<IssueKey>>,
    /// The board's project node id, whose item fields a rating reads: the reader's own; none
    /// in the executor, which reads each Item's batch's in `projects`.
    pub(super) project: Option<String>,
    /// Each open batch's board project node id, as its reader read it (the machine's,
    /// [`super::Machine`]): what the executor's reads of an Item's issue take.
    pub(super) projects: super::Projects,
    /// Whether the scope is a project: the prompt names the board's fields then.
    pub(super) has_project: bool,
    /// Whether each repository's clone is big (spec §8.3, A17), read on the rating's host at
    /// the repository's first rating: a second rating waits for that read.
    pub(super) big_repos: BigRepos,
    /// What each repository's ratings read of the store (step 2's full prompt and its
    /// settings), as the actor last told: a rating reads it as it begins.
    pub(super) raters: watch::Receiver<RaterBook>,
    /// `--write-guard`: every rating runs at the `facts` rung (A5).
    pub(super) write_guard: bool,
    /// The dev servers this Run checked and started (D19): dropped with the Run, which
    /// stops the servers it started.
    pub(super) dev_servers: Arc<super::workers::DevServers>,
    /// The Run's newest usage reading (spec §8.7): a rating asked on `c4` runs on `c3` from
    /// 60 percent of the week.
    pub(super) reading: super::Reading,
    /// The machine's [`RATINGS_AT_ONCE`] places (`super::Machine`): a rating holds one for
    /// its paid call alone.
    pub(super) places: Arc<tokio::sync::Semaphore>,
}

impl Rater {
    /// The Setup of `repo` as the actor last told it (the defaults for one it named none of).
    pub(super) fn setup_of(&self, repo: &RepoName) -> ResolvedSetup {
        self.setups.borrow().setup(repo)
    }

    /// The flow Item `item` of `repo` reads as the actor last told it: its copy once it started
    /// (D3, P4 Task 4), else `repo`'s Feature.
    pub(super) fn flow(&self, repo: &RepoName, item: &ItemId) -> ResolvedFlow {
        self.setups.borrow().flow_of_item(repo, item)
    }

    /// The board project an issue read of an Item of `batch` takes: this reader's own, else the
    /// one `batch`'s reader read; none for loose work.
    pub(super) fn project_of(&self, batch: Option<&crate::domain::BatchId>) -> Option<String> {
        self.project.clone().or_else(|| {
            let batch = batch?;
            self.projects
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(batch)
                .cloned()
        })
    }
}

/// Whether each repository's clone is big, as this Run read it (spec §8.3, A17).
#[derive(Debug, Default)]
pub(super) struct BigRepos(Mutex<BTreeMap<RepoName, Arc<OnceCell<bool>>>>);

impl BigRepos {
    /// Whether `repo`'s clone is big: `read`'s answer, read the first time this Run asks and
    /// kept for the Run (a read that failed answered not big, and logged it once). A read lost
    /// with its host keeps nothing: this rating counts the clone as not big, and the next one
    /// reads again.
    pub(super) async fn of<E, F, Fut>(&self, repo: &RepoName, read: F) -> bool
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<bool, E>>,
    {
        let cell = Arc::clone(
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(repo.clone())
                .or_default(),
        );
        cell.get_or_try_init(read).await.is_ok_and(|big| *big)
    }
}

/// The host a rating runs on, once it is up.
struct Ready {
    clone: PathBuf,
    client: HostClient,
    tools: HostTools,
}

/// One rating of `item` (see the module's doc); what it came to, and the `workspace.usage` its last
/// call's stream carried ([`WorkOutcome::Agent`], none when no call's did). `waits` hears each
/// change of the host it waits for.
pub(super) async fn rate_item(
    rater: Arc<Rater>,
    item: ItemId,
    subject: RatingSubject,
    waits: mpsc::UnboundedSender<Waiting>,
) -> (RatingOutcome, Vec<WorkOutcome>) {
    let (repo, n, facts, request) = match subject {
        RatingSubject::Issue(key) => {
            let fields = rating_fields(&rater.setup_of(&key.repo), &rater.flow(&key.repo, &item));
            let read = super::patiently(&rater.github, None, || {
                read_rating_facts(
                    &rater.github,
                    &key,
                    &fields,
                    rater.project.as_deref(),
                    CallKind::UserRead,
                )
            })
            .await;
            let facts = match read {
                Ok(facts) => facts,
                Err(reason) => return (RatingOutcome::Failed { reason }, Vec::new()),
            };
            (key.repo, ItemNumber::Int(key.number), facts, None)
        }
        RatingSubject::Request { repo, number, text } => {
            (repo, number.into(), request_facts(&text), Some(text))
        }
    };
    let repo_setup = rater.setup_of(&repo);
    let hash = text_hash(&facts);
    let wait = HostWait::of(&rater, (&repo, &item), waits, &repo_setup);
    let ready = match wait.clone().ready().await {
        Ok(ready) => ready,
        Err(reason) => return (RatingOutcome::Failed { reason }, Vec::new()),
    };
    let big_repo = rater
        .big_repos
        .of(&repo, || big_repo(&ready.client, &ready.clone))
        .await;
    let decided = decide(&rater.flow(&repo, &item), &facts, &ready, big_repo).await;
    let super::RaterSetup { step, settings } = rater.raters.borrow().setup(&repo);
    let rated_repo = repo.clone();
    let pr = linked_pr_of(&facts).map(|pr| pr.facts.clone());
    // The closures own what they read: a borrow held across `rate`'s awaits would keep the
    // rating's future from being `Send` for every lifetime (the spawn needs it).
    let (rating_call, lowered) = rating_call(&rater, &item, settings);
    let call = CallParts {
        cwd: ready.clone.clone(),
        call: rating_call,
        tools: ready.tools.clone(),
        n,
        repo,
        setup: repo_setup,
        project: rater.has_project,
        facts: request.is_none().then_some(facts),
        request,
        pr,
        step: step.clone(),
        item: item.clone(),
    };
    let make = move |retry: Option<&str>| call.call(retry);
    // Why the host went for good, when it did while the rating waited for it again.
    let lost: Arc<Mutex<Option<String>>> = Arc::default();
    let host = {
        let lost = Arc::clone(&lost);
        move || {
            let (wait, lost) = (wait.clone(), Arc::clone(&lost));
            async move {
                match wait.ready().await {
                    Ok(ready) => Some(ready.client),
                    Err(reason) => {
                        *lost.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
                        None
                    }
                }
            }
        }
    };
    // One of the machine's three places (§10 rule 9, Ruling R18), taken only now: a rating
    // that waits for its host or its facts holds none, so a down host stops no other
    // batch's ratings. The semaphore is fair: each waits its turn.
    let Ok(_place) = rater.places.acquire().await else {
        return (
            RatingOutcome::Failed {
                reason: "the ratings' places are gone".to_owned(),
            },
            Vec::new(),
        );
    };
    let (outcome, agent) = rate(host, make).await;
    let lost = lost.lock().unwrap_or_else(PoisonError::into_inner).take();
    let outcome = match outcome {
        Ok(rating) => RatingOutcome::Done {
            rating,
            hash,
            decided,
        },
        // A call's own reason names a repository's full prompt of step 2 (Review Focus 2); a
        // host that went says only that.
        Err(reason) => RatingOutcome::Failed {
            reason: lost
                .unwrap_or_else(|| with_override_note(reason, &rated_repo, step.prompt.is_some())),
        },
    };
    (outcome, lowered.into_iter().chain(agent).collect())
}

/// The rating call of `item` under `settings` and the Run's newest reading: from 60 percent of
/// the week a call asked on `c4` runs on `c3` (spec §8.7, call 26), and the line that says so
/// goes before the rating ([`WorkOutcome::WindowLowered`]).
fn rating_call(
    rater: &Rater,
    item: &ItemId,
    settings: crate::domain::flow::RaterSettings,
) -> (AgentCall, Option<WorkOutcome>) {
    let reading = rater
        .reading
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let (call, lowered) = routing::call_for_window(
        rater_call(&settings, rater.write_guard, rating_schema()),
        reading.as_ref(),
    );
    let lowered = lowered.map(|(from, to)| WorkOutcome::WindowLowered {
        item: item.clone(),
        from,
        to,
    });
    (call, lowered)
}

/// What each try's call is built from.
struct CallParts {
    cwd: PathBuf,
    call: AgentCall,
    tools: HostTools,
    n: ItemNumber,
    repo: RepoName,
    /// The repository's Setup as the rating began.
    setup: ResolvedSetup,
    project: bool,
    facts: Option<RatingFacts>,
    request: Option<String>,
    pr: Option<LinkedPrFacts>,
    /// Step 2's settings: its full prompt and "Your instructions" (D15).
    step: StepSettings,
    /// The Item rated: its rating calls' tokens count on step 2 (issue #96).
    item: ItemId,
}

impl CallParts {
    /// The call of one try, with the last try's refusal for the retry, fenced by a new id.
    ///
    /// # Errors
    /// The system's random source failed: no fence id, so no try.
    fn call(&self, retry: Option<&str>) -> Result<RateCall, String> {
        let clone = self.cwd.to_string_lossy();
        let fence = fence_id()?;
        Ok(RateCall {
            cwd: self.cwd.clone(),
            call: self.call.clone(),
            tools: self.tools.clone(),
            prompt: rater_prompt(&RaterInput {
                n: &self.n,
                repo: &self.repo,
                clone: &clone,
                setup: &self.setup,
                project: self.project,
                facts: self.facts.as_ref(),
                request: self.request.as_deref(),
                pr: self.pr.as_ref(),
                retry,
                fence: &fence,
                step: &self.step,
            }),
            rules: RatingRules::of_item(self.n.clone()),
            timeout: RATER_TIMEOUT,
            spent_on: Some((self.item.clone(), BuiltInStep::Rate)),
        })
    }
}

/// The wait for the host of a rating's clone: each wait owns what it reads, so the rating's
/// future stays `Send` across the hosts' waits.
#[derive(Clone)]
struct HostWait {
    hosts: HostTokens,
    repo: RepoName,
    item: ItemId,
    waits: mpsc::UnboundedSender<Waiting>,
    /// The repository's Tie (P5-C14): the rating runs on its machines, as a start does.
    tie: crate::domain::repo_setup::MachineTie,
}

impl HostWait {
    /// The wait of a rating of `item` of `repo` by `rater`, on the repository's Tie (P5-C14).
    fn of(
        rater: &Rater,
        (repo, item): (&RepoName, &ItemId),
        waits: mpsc::UnboundedSender<Waiting>,
        setup: &ResolvedSetup,
    ) -> Self {
        Self {
            hosts: rater.hosts.clone(),
            repo: repo.clone(),
            item: item.clone(),
            waits,
            tie: setup.machines.value.clone(),
        }
    }

    /// The host once it is up with a live client, waiting while it is down (and saying so);
    /// `Err` with the reason when no host holds the clone, the host cannot rate, or the hosts
    /// stopped.
    async fn ready(mut self) -> Result<Ready, String> {
        let mut waiting = false;
        let ready = loop {
            match self.hosts.rating_host_tied(&self.repo, &self.tie) {
                RatingHost::Ready {
                    clone,
                    client,
                    tools,
                    ..
                } => {
                    break Ok(Ready {
                        clone,
                        client,
                        tools: *tools,
                    });
                }
                RatingHost::Down { host } => {
                    if !waiting {
                        waiting = true;
                        self.say(Some(host));
                    }
                    if !self.hosts.changed().await {
                        break Err(HOSTS_GONE.to_owned());
                    }
                }
                RatingHost::Unfit { reason, .. } => break Err(reason),
                RatingHost::NoClone => break Err(NO_CLONE.to_owned()),
            }
        };
        if waiting {
            self.say(None);
        }
        ready
    }

    fn say(&self, host: Option<HostName>) {
        // The queue is gone only with the Run's task, which takes this rating with it.
        let _ = self.waits.send(Waiting {
            waiter: Waiter::Rating(self.item.clone()),
            host,
            place: false,
        });
    }
}

/// What the engine decides beside the rater (Rulings B-T2d to B-T2f): the copilot rule, the
/// cherry-pick and resume branches, each checked on `origin` in the clone, and `big_repo`, the
/// clone's size as the Run read it. The resume branch is a linked PR's only when that PR's head
/// is in this repository and is not the default branch (`resume_branch_of`, Ruling R44): else
/// the Item has none, works on its own `worktree-<name>`, and its line says why.
async fn decide(
    flow: &ResolvedFlow,
    facts: &RatingFacts,
    ready: &Ready,
    big_repo: bool,
) -> Decided {
    let cherry = flow.cherry_pick().and_then(|rule| {
        let value = facts.fields.get(&rule.field).map(String::as_str);
        cherry_pick_branch(rule, value)
    });
    let resume = resume_branch_of(facts);
    let cherry = checked(ready, cherry).await;
    let resume = checked(ready, resume).await;
    let kept = |checked: &Option<(String, BranchCheck)>| {
        checked
            .as_ref()
            .and_then(|(branch, check)| check.kept(branch))
    };
    Decided {
        copilot: flow.copilot_rule(),
        cherry_pick: kept(&cherry),
        resume_branch: kept(&resume),
        cherry_pick_not_checked: cherry
            .as_ref()
            .and_then(|(_, check)| check.cherry_pick_line()),
        // Ruling R44: a fork's branch, or the default branch, is not resumed, and its line says
        // so; else the line of a check that could not ask `origin`.
        resume_branch_not_checked: resume_not_used(facts)
            .or_else(|| resume.as_ref().and_then(|(_, check)| check.resume_line())),
        big_repo,
    }
}

/// `branch` and whether `origin` has it, in the clone; none without a branch.
async fn checked(ready: &Ready, branch: Option<String>) -> Option<(String, BranchCheck)> {
    let branch = branch?;
    let check = branch_on_origin(&ready.client, &ready.clone, &branch).await;
    Some((branch, check))
}

/// A request's text as the facts its hash is taken of: the title.
fn request_facts(text: &str) -> RatingFacts {
    RatingFacts {
        title: text.to_owned(),
        body: String::new(),
        issue_type: None,
        state: IssueState::Open,
        comments: Vec::new(),
        parent: None,
        blocked_by: Vec::new(),
        linked_prs: Vec::new(),
        fields: BTreeMap::new(),
        default_branch: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Next, RatingQueue, Waiter};
    use crate::domain::{HostName, IssueKey, ItemId, RatingSubject, RepoName, Work};
    use crate::work::WorkCommand;

    /// P5-C14: a rating runs on its repository's Tie, as a start does: tied to Laptop, with a
    /// clone on Desktop too (the first in host order), the rating reads Laptop's clone; under
    /// `All` it reads Desktop's, as before. Two machines behind one fake helper that answers
    /// each scan with a clone of acme/demo under the scan's first root.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_rating_runs_on_the_ties_machine() {
        use std::path::PathBuf;
        use std::time::Duration;

        use crate::domain::repo_setup::MachineTie;
        use crate::domain::{HostConfig, HostKind, HostSettings};
        use crate::host::protocol::HELPER_PROTOCOL;
        use crate::host::{Hosts, HostsOptions};

        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("helper");
        testkit::proc::script(
            &fake,
            &format!(
                r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')
  case "$line" in
    *'"type":"hello"'*) printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id" ;;
    *'"type":"probe"'*) printf '{{"type":"probe","id":"%s","claude":{{"path":"/bin/true","version":null}},"gh":null,"git":null,"home":"/home/dev"}}\n' "$id" ;;
    *'"type":"auth"'*) printf '{{"type":"auth","id":"%s","claude":{{"loggedIn":true}},"gh":{{"loggedIn":true,"login":"reviewer-a"}}}}\n' "$id" ;;
    *'"type":"clones"'*) root=$(printf '%s' "$line" | sed 's/.*"roots":\["\([^"]*\)".*/\1/'); printf '{{"type":"clones","id":"%s","clones":[{{"repo":"acme/demo","path":"%s/demo"}}],"roots":[]}}\n' "$id" "$root" ;;
  esac
done
"#,
                version = env!("CARGO_PKG_VERSION"),
            ),
        );
        let machine = |name: &str, root: &str| HostConfig {
            name: HostName::new(name).unwrap(),
            kind: HostKind::Local,
            settings: HostSettings {
                clone_roots: vec![PathBuf::from(root)],
                ..HostSettings::default()
            },
        };
        let (tx, mut events) = tokio::sync::mpsc::channel(64);
        tokio::spawn(async move { while events.recv().await.is_some() {} });
        let hosts = Hosts::with_options(
            vec![machine("Desktop", "/desk"), machine("Laptop", "/lap")],
            tx,
            HostsOptions {
                local_helper: Some(fake),
                retry: |_| Duration::from_secs(60),
                ..HostsOptions::default()
            },
        );
        let tokens = hosts.tokens();
        let repo = RepoName::new("acme/demo").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while tokens
            .clones_on(&HostName::new("Laptop").unwrap())
            .is_empty()
            || tokens
                .clones_on(&HostName::new("Desktop").unwrap())
                .is_empty()
        {
            assert!(
                std::time::Instant::now() < deadline,
                "both machines scanned"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let clone_under = |tie: MachineTie| {
            let (waits, _) = tokio::sync::mpsc::unbounded_channel();
            super::HostWait {
                hosts: tokens.clone(),
                repo: repo.clone(),
                item: item(1),
                waits,
                tie,
            }
        };
        let laptop = MachineTie::Order(vec![HostName::new("Laptop").unwrap()]);
        let ready = clone_under(laptop).ready().await.unwrap();
        assert_eq!(ready.clone, PathBuf::from("/lap/demo"));
        let ready = clone_under(MachineTie::All).ready().await.unwrap();
        assert_eq!(ready.clone, PathBuf::from("/desk/demo"));
    }

    fn rate(n: u32) -> Work {
        let repo = RepoName::new("acme/demo").unwrap();
        Work::Rate {
            item: ItemId::of_issue(&repo, n),
            subject: RatingSubject::Issue(IssueKey { repo, number: n }),
        }
    }

    fn item(n: u32) -> ItemId {
        ItemId::of_issue(&RepoName::new("acme/demo").unwrap(), n)
    }

    /// Everything the queue starts now, with `running` ratings under way and each started
    /// one counted as running.
    fn drain(queue: &mut RatingQueue, mut running: usize) -> Vec<Next> {
        let mut started = Vec::new();
        while let Some(next) = queue.next(running) {
            if matches!(next, Next::Rate { .. }) {
                running += 1;
            }
            started.push(next);
        }
        started
    }

    fn rated(next: &[Next]) -> Vec<ItemId> {
        next.iter()
            .map(|next| match next {
                Next::Rate { item, .. } => item.clone(),
            })
            .collect()
    }

    #[test]
    fn at_most_three_ratings_run_at_once_in_arrival_order() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied((1..=5).map(rate).collect()));

        let first = drain(&mut queue, 0);
        assert_eq!(rated(&first), [item(1), item(2), item(3)]);
        queue.finished(&item(2));
        let then = drain(&mut queue, 2);
        assert_eq!(rated(&then), [item(4)]);
    }

    #[test]
    fn an_item_queued_or_running_is_queued_once_and_a_parked_one_never_starts() {
        let mut queue = RatingQueue::new(BTreeSet::from([item(3)]));
        queue.take(WorkCommand::Applied(vec![rate(1), rate(1), rate(3)]));
        assert_eq!(rated(&drain(&mut queue, 0)), [item(1)]);
        queue.take(WorkCommand::Work(vec![rate(1)]));
        assert_eq!(drain(&mut queue, 1), [], "item 1 runs already");
    }

    /// Ruling B-F1: an Item whose probe line changed while its own rating ran is rated again
    /// once that rating ends (the old one carries the text from before the call). (Both
    /// ratings counted toward Max ratings before user-flow P3; the cap is gone, R3.)
    #[test]
    fn an_item_changed_while_its_rating_runs_is_rated_again_once_it_ends() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        assert_eq!(rated(&drain(&mut queue, 0)), [item(1)]);

        queue.changed(&BTreeSet::from([item(1)]));
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        assert_eq!(drain(&mut queue, 1), [], "item 1 runs still");
        queue.finished(&item(1));
        assert_eq!(rated(&drain(&mut queue, 0)), [item(1)], "rated again");
    }

    /// A change elsewhere on the board, or an answer's work, while an Item rates asks for no
    /// second rating of it: its own text did not move.
    #[test]
    fn a_running_item_whose_own_line_did_not_change_is_not_rated_again() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        drain(&mut queue, 0);

        queue.changed(&BTreeSet::from([item(2)]));
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        queue.take(WorkCommand::Work(vec![rate(1)]));
        queue.finished(&item(1));
        assert_eq!(drain(&mut queue, 0), []);
    }

    /// A change noted while an Item rated does not outlive that rating: the next rating of
    /// it starts clean.
    #[test]
    fn a_change_seen_during_one_rating_does_not_requeue_the_next() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        drain(&mut queue, 0);
        queue.changed(&BTreeSet::from([item(1)]));
        queue.finished(&item(1));
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        assert_eq!(rated(&drain(&mut queue, 0)), [item(1)]);

        queue.take(WorkCommand::Work(vec![rate(1)]));
        queue.finished(&item(1));
        assert_eq!(drain(&mut queue, 0), [], "no change during this rating");
    }

    #[test]
    fn the_ratings_settle_once_every_result_has_its_answer_and_nothing_is_queued() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        // The board is sent; its answer asks for one rating.
        assert!(!queue.settles(1), "the board has no answer yet");
        queue.take(WorkCommand::Applied(vec![rate(1)]));
        drain(&mut queue, 0);
        queue.finished(&item(1));
        assert!(!queue.settles(2), "the rating's result has no answer yet");
        queue.take(WorkCommand::Applied(Vec::new()));
        assert!(queue.settles(2));
        // `Settled` is sent; its own answer changes nothing.
        queue.take(WorkCommand::Applied(Vec::new()));
        assert!(!queue.settles(3), "nothing happened since");
    }

    /// Ruling B-T7a: the actor's work after an answer's commit (a continued Item that carries
    /// its rating: no rating to queue) still settles the Run again, so the gate re-plans.
    #[test]
    fn an_answers_work_settles_the_run_again_even_with_nothing_to_rate() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied(Vec::new()));
        assert!(queue.settles(1));
        queue.take(WorkCommand::Applied(Vec::new()));
        assert!(!queue.settles(2), "nothing happened since");
        queue.take(WorkCommand::Work(Vec::new()));
        assert!(queue.settles(2), "the answer's commit changed the plan");
    }

    /// Issue #14: the plan marks a parked Item, so a change of the parked set settles the Run
    /// again and the gate re-plans; the same set again changes nothing.
    #[test]
    fn a_new_parked_set_settles_the_run_again() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied(Vec::new()));
        assert!(queue.settles(1));
        queue.take(WorkCommand::Parked(BTreeSet::from([item(1)])));
        assert!(queue.settles(1), "an Item was parked");
        queue.take(WorkCommand::Parked(BTreeSet::from([item(1)])));
        assert!(!queue.settles(1), "the same set");
        queue.take(WorkCommand::Parked(BTreeSet::new()));
        assert!(queue.settles(1), "the Item was unparked");
    }

    /// Plan 3B Task 6 (U10): a raised Max ratings lets the queue rate again; a capped Item
    /// left the queue, so the rule's `Work::Rate` for it brings it back.
    /// Review Focus 4: two raises before the queue answers rate each capped Item once: the
    /// second raise's `Work::Rate` of an Item already queued or running is queued no second
    /// time.
    #[test]
    fn a_board_with_nothing_to_rate_settles() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        queue.take(WorkCommand::Applied(Vec::new()));
        assert!(queue.settles(1));
    }

    #[test]
    fn the_awaited_hosts_change_only_when_the_set_does() {
        let mut queue = RatingQueue::new(BTreeSet::new());
        let host = HostName::new("acme-build").unwrap();
        assert_eq!(
            queue.awaits(&Waiter::Rating(item(1)), Some(host.clone())),
            Some(BTreeSet::from([host.clone()]))
        );
        assert_eq!(
            queue.awaits(&Waiter::Rating(item(2)), Some(host.clone())),
            None
        );
        let setup = Waiter::Setup(RepoName::new("acme/demo").unwrap());
        assert_eq!(queue.awaits(&setup, Some(host.clone())), None);
        assert_eq!(
            queue.awaits(&Waiter::Rating(item(1)), None),
            None,
            "item 2 still waits"
        );
        assert_eq!(
            queue.awaits(&Waiter::Rating(item(2)), None),
            None,
            "the read still waits"
        );
        assert_eq!(queue.awaits(&setup, None), Some(BTreeSet::new()));
    }

    /// A17 and the fix round's ruling: a size read lost with its host is read again at the
    /// repository's next rating (it counts as not big for this one); a read that answered,
    /// failed or not, is the Run's, read once.
    #[tokio::test]
    async fn a_size_read_lost_with_its_host_is_read_again_and_any_other_is_kept() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use super::super::rate::HostLostRead;
        use super::BigRepos;

        let repos = BigRepos::default();
        let (demo, api) = (
            RepoName::new("acme/demo").unwrap(),
            RepoName::new("acme/api").unwrap(),
        );
        let reads = AtomicUsize::new(0);
        let read = |answer: Result<bool, HostLostRead>| {
            reads.fetch_add(1, Ordering::SeqCst);
            async move { answer }
        };

        assert!(!repos.of(&demo, || read(Err(HostLostRead))).await);
        assert!(repos.of(&demo, || read(Ok(true))).await, "read again");
        assert!(repos.of(&demo, || read(Ok(false))).await, "kept");
        assert_eq!(reads.load(Ordering::SeqCst), 2);

        // A read that failed counts as not big, and is the Run's.
        assert!(!repos.of(&api, || read(Ok(false))).await);
        assert!(!repos.of(&api, || read(Ok(true))).await, "kept");
        assert_eq!(reads.load(Ordering::SeqCst), 3);
    }

    /// The parts of a rating of acme/demo#7 with step 2's full `prompt`.
    fn parts(prompt: Option<String>) -> super::CallParts {
        use std::path::PathBuf;
        super::CallParts {
            cwd: PathBuf::from("/clones/demo"),
            call: crate::domain::rater_call(
                &crate::domain::flow::RaterSettings::default(),
                false,
                crate::domain::rating_schema(),
            ),
            tools: crate::domain::HostTools {
                claude: PathBuf::from("/bin/claude"),
                git: Some(PathBuf::from("/bin/git")),
                gh: Some(PathBuf::from("/bin/gh")),
                path: vec![PathBuf::from("/bin")],
                home: PathBuf::from("/home/me"),
            },
            n: crate::domain::ItemNumber::Int(7),
            repo: RepoName::new("acme/demo").unwrap(),
            setup: crate::domain::repo_setup::ResolvedSetup::defaults(),
            project: false,
            facts: None,
            request: Some("Fix the date.".to_owned()),
            pr: None,
            step: crate::domain::flow::StepSettings {
                prompt,
                ..crate::domain::prompt::shipped(crate::domain::prompt::PromptStep::Rate)
            },
            item: crate::domain::ItemId::new("acme-demo-7").unwrap(),
        }
    }

    /// Each try's call is fenced by a new id: two calls of the same parts differ only there.
    #[test]
    fn each_call_draws_its_own_fence_id() {
        let parts = parts(None);
        let (first, second) = (parts.call(None).unwrap(), parts.call(None).unwrap());
        assert_ne!(first.prompt, second.prompt);
        let fence = |prompt: &str| {
            prompt
                .lines()
                .find(|line| line.starts_with("<data id=\""))
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            first.prompt.replace(&fence(&first.prompt)[10..26], "x"),
            second.prompt.replace(&fence(&second.prompt)[10..26], "x")
        );
    }
}
