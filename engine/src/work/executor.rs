//! The workspace's executor (Ruling R18): one task, beside the batches' readers, that performs
//! every Item's [`Work`](crate::domain::Work) and every `Work` of no Item, whichever batch or
//! the loose group the Item is in. So an Item's work outlives a close and follows the Item
//! through a claim, and no check run, push or review runs twice in one worktree: its dedupe
//! maps are the machine's one.
//!
//! It performs a Worker's start, stop and resume, its tail and relay reads, the QA author, each
//! Item's QA server (bounded resources Task 11: started in its worktree, stopped at its QA
//! card's answer, when it leaves its QA, `ExecutorStart::qa_servers`, and before its clean up),
//! a QA card's automated QA run (issue #67), the
//! design check, the plan reviewer, the checks, the Review step, the push and the base fetch,
//! the clean up and the purge, each dev server's check (the machine's [`super::Machine`]
//! `DevServers`: a close never stops a server another batch's Worker uses), each repository's
//! Setup read, the usage window's probe and wake, the trust writes (one at a time, Ruling F5),
//! the GitHub writes of no source's board (`poll::PollWork::is_the_executors`: a merge, a review
//! write, a reply, an issue's close, a branch's read and delete, an umbrella's children, a
//! Research Item's issue comments) on a poll that probes nothing, the agents poll of every followed Worker
//! (one list per host, its first a [`WorkOutcome::Reconciled`] every view decides), the QA
//! tunnels, and the Review desk's reads (`work::quick_read`: a review item's change facts read and
//! its quick read, one per item and head at a time, and the delete of its PR head ref at its end).
//!
//! New work waits for room first (bounded resources, [`room::RoomGate`]): a Worker's or an
//! Agent's start, the checks, an own command, an automated QA run, a dev server's start and an
//! Item's QA server's start wait while their machine's free disk or memory is under a floor, and their Items' waits go to the
//! actor as live facts (`EngineMessage::Waits`). [`room::follow`] reads each machine's room
//! beside them. Then a build waits for a build place of its machine, and a one-shot model call
//! for a model place ([`places::PlaceGate`]): a Worker's start or resume (its place kept until
//! the agents poll reads the session idle or gone), the checks, an own command and an automated
//! QA run take a build place (a QA server takes none: it is no build); the review, an own review, a fresh agent, the QA author, the plan
//! reviewer, the design check, a setup read, an issue draft and a quick read a model place. Their waits go to
//! the actor the same way (BUILD PLACE, MODEL PLACE), in order through one channel. Running work
//! is never stopped. A Worker's start runs only while the state still wants it
//! (`ExecutorStart::starts`, `dispatch::starts_wanted`, final review I8): one a Skip, a Stop, a
//! close or an end took back while it waited ends at once as `WorkerEvent::TakenBack`, nothing
//! run, and its waits are cleared. A quick read runs the same way only while the state still
//! wants a read of its item at its head (`ExecutorStart::quick_reads`), and a change facts read
//! only when it is wanted as it arrives (`ExecutorStart::change_reads`); one taken back sends
//! nothing.
//!
//! A review item's deep review (`work::deep_review`, Task 17b) runs one per item at a time
//! (`deep_runs`; a second order for one that runs is dropped, as the rules never send one). Its
//! machine is the rules' own pick over the machines and clones the actor tells at each snapshot
//! (`ExecutorStart::machines`, `Places::tied_clone`), picked again while the pick's helper is
//! down, all within [`MACHINE_WAIT`]: past it the deep review fails, so it is never left running.
//! It runs only while the state still wants it (`ExecutorStart::deep_reviews`), checked after
//! the pick and after each place, and every end, a panic too, sends its outcome. A PR ref's
//! delete waits for a deep review of its item as for a quick read: both fetch the ref.
//!
//! Its results go to the actor under [`BatchId::workspace`]: `rules::views` decides an Item's
//! on the view that holds the Item now, and a workspace's on the first open view. It sends no
//! `Settled`: each reader settles its own source. The actor starts it with the first task and
//! aborts it only as the engine stops; a watcher of its end stops the engine with an error when
//! it panics or its loop ends (final review M3), so the shell starts a new one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::task::{self, JoinSet};

use super::queue::{BigRepos, Rater, Waiter, Waiting};
use super::{
    Authoring, BatchResults, Link, Machine, RaterBook, SetupBook, TrustWrites, WorkCommand, checks,
    clean_up, deep_review, design_check, draft, ensure_dev_server, flow_file, instant_of,
    note_down, places, plan_review, poll, publish, purge_logs, qa, qa_ready, qa_run, quick_read,
    resume, review, room, serve_work, setup, setup_work, shots, start, start_worker, stop, tunnel,
    window_work, workers, write_trust,
};
use crate::domain::dispatch::Places;
use crate::domain::hold::NewIssue;
use crate::domain::qa::TunnelKey;
use crate::domain::qa_port::QaFor;
use crate::domain::repo_setup::MachineTie;
use crate::domain::review::ReviewerSpec;
use crate::domain::worker::{FollowedWorker, WorkerName};
use crate::domain::{
    BatchId, CallOf, HostName, InboxId, ItemId, QuestionId, RepoName, Timestamp, Work, WorkOutcome,
    WorkerEvent,
};
use crate::github::GithubClient;
use crate::host::HostTokens;
use crate::protocol::CallWaiter;

/// What the executor is handed as it starts, each a `watch` the actor tells after a commit.
#[derive(Debug, Clone)]
pub struct ExecutorStart {
    /// The Workers the agents poll follows: every Item's of the state
    /// (`worker::followed_workers`), none under the write guard (Ruling 3B-P7).
    pub workers: watch::Receiver<Vec<FollowedWorker>>,
    /// The QA tunnels the state wants (`qa::tunnels_wanted`): none under the write guard.
    pub tunnels: watch::Receiver<BTreeSet<TunnelKey>>,
    /// Each repository's Setup, as the actor last told.
    pub setups: watch::Receiver<SetupBook>,
    /// What each repository's calls read of the store as it began; then
    /// [`WorkCommand::Raters`].
    pub raters: RaterBook,
    /// `--write-guard`: no Worker's work reaches it (the actor keeps it back).
    pub write_guard: bool,
    /// The repositories an open batch or the loose group holds an unended Item of: a dev
    /// server of none of them stops (Ruling R24).
    pub repos: watch::Receiver<BTreeSet<RepoName>>,
    /// The machines whose room holds an Item's start (`dispatch::room_holds`): their room is
    /// read every 15 s (bounded resources, `room::follow`).
    pub room_holds: watch::Receiver<BTreeSet<HostName>>,
    /// The QA servers the state wants, each Item's own and each deep review's
    /// (`qa_port::qa_servers_wanted`): any other stops (bounded resources, Task 11); none
    /// under the write guard.
    pub qa_servers: watch::Receiver<BTreeSet<workers::QaServerKey>>,
    /// The Items whose Worker's start the state still wants (`dispatch::starts_wanted`), told
    /// before each start is sent: a start that waited for room or a build place runs only while
    /// its Item is here (final review I8).
    pub starts: watch::Receiver<BTreeSet<ItemId>>,
    /// The review items whose quick read the state still wants, with their heads
    /// (`quick_read::reads_wanted`), told before each read is sent: a read that waited for its
    /// model place runs only while its pair is here.
    pub quick_reads: watch::Receiver<BTreeSet<(ItemId, String)>>,
    /// The review items whose change facts the state still wants read, with their heads
    /// (`quick_read::changes_wanted`), told before each read is sent.
    pub change_reads: watch::Receiver<BTreeSet<(ItemId, String)>>,
    /// The machines and clones the rules last read, as the actor last told: a deep review's
    /// machine is picked over them.
    pub machines: watch::Receiver<MachineFacts>,
    /// The review items and heads whose deep review the state still wants
    /// (`deep_review::wanted`), told as the quick reads are: a run checks it before each paid
    /// call.
    pub deep_reviews: watch::Receiver<BTreeSet<(ItemId, String)>>,
}

/// The machines in the user's order with their live facts, and each machine's clones, as the
/// rules read them (`WorkContext`): the executor picks a deep review's machine with the rules'
/// own rule over them (`Places::tied_clone`), as the dispatch picks a quick read's, so the two
/// never disagree on which machine of the Tie holds the clone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineFacts {
    machines: Vec<crate::domain::Machine>,
    clones: Vec<crate::domain::CloneCandidate>,
}

impl MachineFacts {
    /// The facts of `machines` and their `clones`.
    #[must_use]
    pub(crate) fn new(
        machines: Vec<crate::domain::Machine>,
        clones: Vec<crate::domain::CloneCandidate>,
    ) -> Self {
        Self { machines, clones }
    }

    /// The first machine of `tie` that holds `repo`'s clone and is ticked and up.
    fn tied_clone(&self, repo: &RepoName, tie: &MachineTie) -> Option<HostName> {
        Places {
            machines: &self.machines,
            clones: &self.clones,
            whole: None,
            failed: &[],
            idle: &[],
        }
        .tied_clone(repo.as_str(), tie)
    }
}

/// How long a deep review waits for a machine of its Tie that is up and holds the clone, as
/// the checks wait for their host (`checks::HOST_WAIT`): the rules send a deep review once, so a
/// wait with no end would leave it running, and its row out of the fast lane, for as long as the
/// engine lives.
const MACHINE_WAIT: Duration = checks::HOST_WAIT;

/// What the wait for a deep review's machine came to.
#[derive(Debug, PartialEq, Eq)]
enum Picked {
    /// The machine it runs on.
    Host(HostName),
    /// None came up before the deadline: why, the deep review's failure.
    Late(String),
    /// The actor that tells the machines is gone: the engine is ending.
    Gone,
}

/// The reason of a deep review no machine of whose Tie came up in time.
fn no_machine_line() -> String {
    format!(
        "no machine of the Tie came up in {} min",
        MACHINE_WAIT.as_secs() / 60
    )
}

/// The machine of `tie` that holds `repo`'s clone, once one is up: the quick read's rule, which
/// waits while none is, here until `until`.
async fn tied_machine(
    facts: &mut watch::Receiver<MachineFacts>,
    repo: &RepoName,
    tie: &MachineTie,
    until: tokio::time::Instant,
) -> Picked {
    loop {
        if let Some(host) = facts.borrow_and_update().tied_clone(repo, tie) {
            return Picked::Host(host);
        }
        tracing::info!(%repo, "the deep review waits for a machine of the Tie that holds the clone");
        match tokio::time::timeout_at(until, facts.changed()).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return Picked::Gone,
            Err(_) => return Picked::Late(no_machine_line()),
        }
    }
}

/// [`tied_machine`], again while its pick's helper is down (the actor's facts can lag the
/// helper's), until another machine of the Tie is up or the pick's helper is back, by `until`.
async fn pick_machine(
    mut facts: watch::Receiver<MachineFacts>,
    mut hosts: HostTokens,
    (repo, tie): (&RepoName, &MachineTie),
    until: tokio::time::Instant,
) -> Picked {
    loop {
        let host = match tied_machine(&mut facts, repo, tie, until).await {
            Picked::Host(host) => host,
            other => return other,
        };
        if !matches!(
            hosts.rating_host_on(repo, Some(&host)),
            crate::host::RatingHost::Down { .. }
        ) {
            return Picked::Host(host);
        }
        tracing::info!(%repo, %host, "the deep review's machine is down: it picks again");
        tokio::select! {
            told = facts.changed() => if told.is_err() { return Picked::Gone },
            up = hosts.changed() => if !up { return Picked::Gone },
            () = tokio::time::sleep_until(until) => return Picked::Late(no_machine_line()),
        }
    }
}

/// The machine of `picked`, or the outcome of review item `item`'s deep review of `head` that
/// had none: failed when none came up in time, stopped when the engine is ending.
fn picked_or_outcome(
    picked: Picked,
    item: &ItemId,
    head: &str,
) -> Result<HostName, Box<WorkOutcome>> {
    match picked {
        Picked::Host(host) => Ok(host),
        Picked::Late(reason) => Err(Box::new(WorkOutcome::DeepReviewed {
            item: item.clone(),
            head: head.to_owned(),
            outcome: Err(reason),
        })),
        Picked::Gone => Err(Box::new(deep_review::stopped(
            item.clone(),
            head.to_owned(),
        ))),
    }
}

/// What a deep run that ended (`joined`) answers, its item taken out of `running`: its outcome
/// and the lines before it, or the run stopped when it panicked or was cut. None for a task
/// `running` does not hold.
fn deep_ended(
    joined: Result<(task::Id, (WorkOutcome, Vec<WorkOutcome>)), task::JoinError>,
    running: &mut Fetching,
) -> Option<(ItemId, WorkOutcome, Vec<WorkOutcome>)> {
    let (id, ran) = match joined {
        Ok((id, ran)) => (id, Some(ran)),
        Err(error) => {
            tracing::error!(%error, "a deep review ended without a result");
            (error.id(), None)
        }
    };
    let (item, head) = running.remove(&id)?;
    let (outcome, before) =
        ran.unwrap_or_else(|| (deep_review::stopped(item.clone(), head), Vec::new()));
    Some((item, outcome, before))
}

/// A deep review's places: the executor's room and place gates, held for its review item.
struct DeepGates {
    room: room::RoomGate,
    gate: places::PlaceGate,
    item: ItemId,
}

impl deep_review::DeepPlaces for DeepGates {
    // Boxed: the gates' own place is the work layer's, not the trait's public face.
    type Place = Box<dyn std::any::Any + Send>;

    async fn model(&self, host: &HostName) -> Self::Place {
        Box::new(self.gate.call(Some(host), vec![self.item.clone()]).await)
    }

    async fn build(&self, host: &HostName) -> Self::Place {
        self.room
            .wait(Some(host), std::slice::from_ref(&self.item))
            .await;
        let lease = places::Lease::Run(format!("deep review of {}", self.item));
        Box::new(
            self.gate
                .build(Some(host), lease, vec![self.item.clone()])
                .await,
        )
    }
}

/// The model call of no Item `waiter` names (a setup read, an issue draft, whose repository
/// `drafting` holds): none for a rating, which takes no model place.
fn call_waiter(
    waiter: &Waiter,
    drafting: &HashMap<task::Id, (InboxId, RepoName)>,
) -> Option<CallWaiter> {
    match waiter {
        Waiter::Setup(repo) => Some(CallWaiter {
            what: CallOf::Setup,
            repo: repo.clone(),
            request: None,
        }),
        Waiter::Draft(request) => drafting
            .values()
            .find(|(running, _)| running == request)
            .map(|(_, repo)| CallWaiter {
                what: CallOf::Draft,
                repo: repo.clone(),
                request: Some(request.clone()),
            }),
        Waiter::Rating(_) => None,
    }
}

/// The hosts the executor's Setup reads wait for, each read's word kept apart.
#[derive(Default)]
struct Awaited(std::collections::BTreeMap<Waiter, HostName>);

impl Awaited {
    /// Notes that `waiter` waits for `host` (or no longer waits); the set when it changed.
    fn note(&mut self, waiter: Waiter, host: Option<HostName>) -> Option<BTreeSet<HostName>> {
        let before: BTreeSet<HostName> = self.0.values().cloned().collect();
        match host {
            Some(host) => self.0.insert(waiter, host),
            None => self.0.remove(&waiter),
        };
        let after: BTreeSet<HostName> = self.0.values().cloned().collect();
        (after != before).then_some(after)
    }
}

/// The calls whose result went out and the actor has not answered yet, each with the count of
/// results sent with it: a second call for one of them is the same call. The rules ask a call
/// again at each commit while its Item waits for it, and a commit an earlier result made can
/// come before the result's own; once the actor answered it, the state holds what it came to.
struct Unanswered<K>(Vec<(K, usize)>);

impl<K> Default for Unanswered<K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K> Unanswered<K> {
    /// Notes that `key`'s result went out as the `at`th result sent.
    fn sent(&mut self, key: K, at: usize) {
        self.0.push((key, at));
    }

    /// Whether a result `same` names is not answered yet, with `applied` answers in.
    fn holds(&self, applied: usize, same: impl Fn(&K) -> bool) -> bool {
        self.0.iter().any(|(key, at)| applied < *at && same(key))
    }

    /// Forgets each result answered, with `applied` answers in.
    fn answered(&mut self, applied: usize) {
        self.0.retain(|(_, at)| applied < *at);
    }
}

/// The executor's loop, until the actor aborts it or is gone.
#[expect(
    clippy::too_many_lines,
    reason = "the executor's one select over its I/O, an arm per kind of work; each arm's work is a call"
)]
pub(super) async fn run(
    github: GithubClient,
    hosts: HostTokens,
    machine: Machine,
    start: ExecutorStart,
    results: BatchResults,
    mut commands: mpsc::UnboundedReceiver<WorkCommand>,
) {
    let ExecutorStart {
        workers: followed,
        tunnels,
        setups: setup_book,
        raters,
        write_guard,
        repos: mut in_use,
        room_holds,
        qa_servers: mut qa_wanted,
        starts: starts_wanted,
        quick_reads: quick_wanted,
        change_reads: changes_wanted,
        machines: machine_facts,
        deep_reviews: deep_wanted,
    } = start;
    let (raters_now, raters) = watch::channel(raters);
    let sessions = results.clone();
    // Bounded resources: new work waits while its machine's room is under a floor, then for a
    // build or model place; the places' waits reach the actor in order through `told`.
    let room = room::RoomGate::new(hosts.clone(), results.clone());
    let (told, mut telling) = mpsc::unbounded_channel::<places::Told>();
    let gate = places::PlaceGate::new(machine.places.clone(), hosts.clone(), room.clone(), told);
    let tell = results.clone();
    let link = Arc::new(Link::new(
        BatchId::workspace(),
        results,
        Arc::clone(&machine.reading),
    ));
    let rater = Arc::new(Rater {
        github: github.clone(),
        hosts: hosts.clone(),
        setups: setup_book.clone(),
        elsewhere: watch::channel(BTreeSet::new()).1,
        project: None,
        projects: Arc::clone(&machine.projects),
        has_project: false,
        big_repos: BigRepos::default(),
        raters: raters.clone(),
        write_guard,
        dev_servers: Arc::clone(&machine.dev_servers),
        reading: Arc::clone(&machine.reading),
        places: Arc::clone(&machine.ratings),
    });
    // A Worker's work finds its clone on a host: with no scan yet it would fail with "no host
    // holds a clone", as a resumed batch's handed work would.
    if !hosts.scanned(start::SCAN_WAIT).await {
        tracing::warn!("a host did not scan its clones in time");
    }
    let (poll_out, mut polled) = mpsc::unbounded_channel::<WorkOutcome>();
    // Dropped with the task: the agents poll, the tunnels and the GitHub writes end with it.
    let mut polling: JoinSet<()> = JoinSet::new();
    polling.spawn(tunnel::follow(
        hosts.ssh_program().to_owned(),
        tunnels,
        poll_out.clone(),
    ));
    polling.spawn(room::follow(room.clone(), followed.clone(), room_holds));
    polling.spawn(places::follow(gate.clone()));
    polling.spawn(async move {
        while let Some(places::Told { items, wait, done }) = telling.recv().await {
            for item in items {
                if !tell.waits(item, wait).await {
                    return;
                }
            }
            // The sender reads the room next: its own words reach the actor after these.
            if let Some(done) = done {
                let _ = done.send(());
            }
        }
    });
    // Review Focus 5: after a restart the followed Workers count as busy until the first agents
    // poll reads which are.
    for (host, items) in followed_by_host(&followed.borrow()) {
        machine
            .places
            .busy_workers(Some(&host), &items, items.clone());
    }
    // A dev server's start names the Items whose QA it serves: the followed Workers there.
    let serving = followed.clone();
    polling.spawn(workers::poll(
        hosts.clone(),
        followed,
        poll_out.clone(),
        (sessions, machine.places.clone()),
    ));
    let (poll_work, jobs) = mpsc::unbounded_channel::<poll::PollWork>();
    let writes = poll::Poll::writes_only(github.clone(), hosts.clone(), setup_book.clone(), jobs);
    polling.spawn(writes.serve_jobs(poll_out.clone()));
    let (waits, mut waiting) = mpsc::unbounded_channel::<Waiting>();
    let mut awaited = Awaited::default();
    let mut trusts = TrustWrites::default();
    let mut trusting: BTreeSet<RepoName> = BTreeSet::new();
    // The machine each queued trust write goes to, when its card named one (P3 Task 7).
    let mut trust_hosts: HashMap<RepoName, HostName> = HashMap::new();
    let mut starts: JoinSet<WorkOutcome> = JoinSet::new();
    let mut starting: HashMap<task::Id, Starting> = HashMap::new();
    let mut tails: JoinSet<Option<WorkOutcome>> = JoinSet::new();
    let mut qas: JoinSet<(WorkOutcome, Option<WorkOutcome>)> = JoinSet::new();
    let mut authoring: HashMap<task::Id, Authoring> = HashMap::new();
    // The automated QA runs (issue #67), one per card and press at a time: a reconcile's second
    // for one in flight is the same run.
    let mut qa_runs: JoinSet<(WorkOutcome, Option<WorkOutcome>)> = JoinSet::new();
    // Task 17d: a deep review's run carries its head, so its outcome goes to the deep review.
    let mut running_qa: HashMap<task::Id, (ItemId, QuestionId, Timestamp, Option<String>)> =
        HashMap::new();
    let mut qa_run_sent: Unanswered<(QuestionId, Timestamp)> = Unanswered::default();
    let mut designs: JoinSet<(WorkOutcome, Option<WorkOutcome>)> = JoinSet::new();
    let mut checking: HashMap<task::Id, design_check::Checking> = HashMap::new();
    let mut reviews: JoinSet<(WorkOutcome, Vec<WorkOutcome>)> = JoinSet::new();
    let mut reviewing: HashMap<task::Id, plan_review::Reviewing> = HashMap::new();
    let mut cleans: JoinSet<WorkOutcome> = JoinSet::new();
    // The QA readiness checks (issue #84): a read each, one per card and ask.
    let mut ready_checks: JoinSet<WorkOutcome> = JoinSet::new();
    let mut checking_ready: HashMap<task::Id, (ItemId, QuestionId, Timestamp)> = HashMap::new();
    let mut cleaning: HashMap<task::Id, (ItemId, WorkerName)> = HashMap::new();
    // A purge that did not land is sent again at the next Board commit: its record stays.
    let mut purges: JoinSet<WorkOutcome> = JoinSet::new();
    // Each check's outcome with the Parts whose servers it checked (issue #7).
    let mut serves: JoinSet<Option<(WorkOutcome, Vec<String>)>> = JoinSet::new();
    // The repositories whose dev server did not start, with the Parts their failed check named,
    // their servers' ports read again at each tick: once each listens (started by hand) it is
    // sent as up, and its Items go (Task 15 review).
    let mut down: BTreeMap<RepoName, Vec<String>> = BTreeMap::new();
    // The stops of servers no open work uses any more (Ruling R24), and of QA servers; the
    // deletes of the PR head refs of review items that ended.
    let mut releases: JoinSet<()> = JoinSet::new();
    // The Review desk's reads: one per review item and head at a time. A quick read that waited
    // for its model place and is no longer wanted ends with nothing (`None`).
    let mut quick_reads: JoinSet<Option<(Option<WorkOutcome>, Vec<WorkOutcome>)>> = JoinSet::new();
    let mut reading_quick: HashMap<task::Id, (ItemId, String)> = HashMap::new();
    // One fetch at a time in each clone; a PR ref's delete takes the same lock.
    let fetch_locks = quick_read::FetchLocks::default();
    // The PR refs' deletes of items whose read still runs: each goes once that read ended, or
    // its fetch would write the ref again.
    let mut drops_after_read: Vec<(ItemId, RepoName, u32)> = Vec::new();
    let mut quick_sent: Unanswered<(ItemId, String)> = Unanswered::default();
    let mut change_reads: JoinSet<WorkOutcome> = JoinSet::new();
    let mut reading_changes: HashMap<task::Id, (ItemId, String)> = HashMap::new();
    let mut changes_sent: Unanswered<(ItemId, String)> = Unanswered::default();
    // The deep reviews, one per review item at a time: two would share its worktree.
    let mut deep_runs: JoinSet<(WorkOutcome, Vec<WorkOutcome>)> = JoinSet::new();
    let mut running_deep: HashMap<task::Id, (ItemId, String)> = HashMap::new();
    // The Items' QA servers' starts (bounded resources, Task 11), one per Item and commit at a
    // time: a second for one in flight is the same start.
    let mut qa_serves: JoinSet<WorkOutcome> = JoinSet::new();
    let mut serving_qa: HashMap<task::Id, (ItemId, QaFor, String)> = HashMap::new();
    let mut qa_serve_sent: Unanswered<(ItemId, QaFor, String)> = Unanswered::default();
    let mut recheck = tokio::time::interval_at(
        tokio::time::Instant::now() + workers::DEV_SERVER_RECHECK,
        workers::DEV_SERVER_RECHECK,
    );
    recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The usage window's probe: one at a time, a second asked while one runs, or before the
    // actor answered its reading, being the same (the actor holds the probe's time once it
    // answered, and asks no other until it is stale).
    let mut probes: JoinSet<WorkOutcome> = JoinSet::new();
    let mut applied: usize = 0;
    let mut probe_sent: Unanswered<()> = Unanswered::default();
    let mut qa_sent: Unanswered<Authoring> = Unanswered::default();
    let mut design_sent: Unanswered<design_check::Checking> = Unanswered::default();
    let mut plan_sent: Unanswered<plan_review::Reviewing> = Unanswered::default();
    let mut checks_sent: Unanswered<(ItemId, String)> = Unanswered::default();
    let mut review_sent: Unanswered<(ItemId, String)> = Unanswered::default();
    let mut push_sent: Unanswered<ItemId> = Unanswered::default();
    let mut wake: Option<tokio::time::Instant> = None;
    // The Setup reads, one per repository at a time, each with its `workspace.usage`.
    let mut setups: JoinSet<(WorkOutcome, Option<WorkOutcome>)> = JoinSet::new();
    // The flow file reads (P4 Task 11), one per repository at a time.
    let mut file_reads: JoinSet<WorkOutcome> = JoinSet::new();
    let mut reading_file: HashMap<task::Id, RepoName> = HashMap::new();
    let mut reading_setup: HashMap<task::Id, RepoName> = HashMap::new();
    // The issue drafts' calls and creates (D12), one per request at a time.
    let mut drafts: JoinSet<(WorkOutcome, Option<WorkOutcome>)> = JoinSet::new();
    let mut drafting: HashMap<task::Id, (InboxId, RepoName)> = HashMap::new();
    let mut creates: JoinSet<WorkOutcome> = JoinSet::new();
    let mut creating: HashMap<task::Id, draft::CreateOrder> = HashMap::new();
    // The runs of the checks, one per Item and commit at a time, the machine's one dedupe: a
    // check run never runs twice in one worktree, whichever batch the Item is in now.
    let mut checks_runs: JoinSet<WorkOutcome> = JoinSet::new();
    let mut running_checks: HashMap<task::Id, (ItemId, String)> = HashMap::new();
    let mut review_runs: JoinSet<(WorkOutcome, Vec<WorkOutcome>)> = JoinSet::new();
    let mut running_reviews: HashMap<task::Id, (ItemId, String, Vec<ReviewerSpec>)> =
        HashMap::new();
    // The own steps' runs (P4 Task 5): a command, a review, a fresh agent; one per Item, step
    // and commit at a time.
    let mut own_runs: JoinSet<(WorkOutcome, Vec<WorkOutcome>)> = JoinSet::new();
    let mut running_own: HashMap<task::Id, OwnKey> = HashMap::new();
    let mut own_sent: Unanswered<OwnKey> = Unanswered::default();
    // The pushes, one per Item at a time; the base fetches on the same set.
    let mut pushes: JoinSet<WorkOutcome> = JoinSet::new();
    let mut pushing: HashMap<task::Id, ItemId> = HashMap::new();
    let mut fetching: HashMap<task::Id, ItemId> = HashMap::new();
    let mut shooting: HashMap<task::Id, shots::ShotsOrder> = HashMap::new();
    loop {
        let on = trust_hosts.clone();
        trusts.spawn(Vec::new(), |repo| {
            let host = on.get(&repo).cloned();
            write_trust(rater.hosts.clone(), repo, host)
        });
        tokio::select! {
            biased;
            Some(Waiting { waiter, host, place }) = waiting.recv() => {
                // A draft's wait is said on its request too (P4 Task 6).
                let draft = match &waiter {
                    Waiter::Draft(request) => Some(WorkOutcome::DraftWaits {
                        request: request.clone(),
                        host: host.clone(),
                        place,
                    }),
                    _ => None,
                };
                if place {
                    // Bounded resources (fix round 1, I1): a model place on a machine that is up,
                    // no host the HUD awaits; the snapshot's `callHolds` and the setup's Items say it.
                    let call = call_waiter(&waiter, &drafting);
                    if let Some(call) = call
                        && !link.call_waits(call, host).await
                    {
                        return;
                    }
                } else if let Some(hosts) = awaited.note(waiter, host)
                    && !link.await_hosts(hosts).await
                {
                    return;
                }
                if let Some(outcome) = draft
                    && !link.send(outcome).await
                {
                    return;
                }
            },
            command = commands.recv() => match command {
                Some(WorkCommand::Start(order)) => {
                    let item = order.facts.id.clone();
                    let repo = RepoName::new(order.facts.item.repo.as_str()).ok();
                    let facts = repo.and_then(|repo| machine.repo_facts(&repo));
                    let me = rater.hosts.github_login().unwrap_or_default();
                    // Bounded resources: a start waits on its machine's room, read fresh first, then
                    // for a build place, which it keeps once it landed.
                    let host = order.facts.item.machine().cloned().or_else(|| {
                        RepoName::new(order.facts.item.repo.as_str())
                            .ok()
                            .and_then(|repo| gate.machine_of(&repo, None))
                    });
                    // Final review I8: a Skip, a Stop or an end while it waits takes it back, and
                    // nothing runs.
                    let (room, places) = (room.clone(), gate.clone());
                    // Boxed: a start's fill (its fetches, Task 18a's head pin) is too large a
                    // future to move into the wait below.
                    let start =
                        Box::pin(start_worker(Arc::clone(&rater), Arc::clone(&link), *order, facts, me));
                    let (waiting, wanted) = (item.clone(), starts_wanted.clone());
                    let start = async move {
                        let waits = async {
                            room.wait(host.as_ref(), std::slice::from_ref(&waiting)).await;
                            let lease = places::Lease::Worker(waiting.clone());
                            places.build(host.as_ref(), lease, vec![waiting.clone()]).await
                        };
                        let Some(place) = when_wanted(&waiting, wanted, waits).await else {
                            tracing::info!(item = %waiting, "a start was taken back while it waited: nothing runs");
                            places.clear(vec![waiting.clone()]);
                            return WorkOutcome::Worker { item: waiting, event: WorkerEvent::TakenBack };
                        };
                        let outcome = start.await;
                        if landed(&outcome) {
                            place.landed();
                        }
                        outcome
                    };
                    starting.insert(starts.spawn(start).id(), Starting::Start(item));
                }
                Some(WorkCommand::Stop(order)) => {
                    let stopping = Starting::Stop {
                        item: order.item.clone(),
                        id: order.id.clone(),
                        then: order.then.clone(),
                    };
                    starting.insert(starts.spawn(stop(rater.hosts.clone(), *order)).id(), stopping);
                }
                // Bounded resources: a resume takes a build place, kept once it landed.
                Some(WorkCommand::Resume(order)) => {
                    let item = order.item.clone();
                    let host = gate.machine_of(&order.repo, order.host.as_ref());
                    let places = gate.clone();
                    let resume = resume(rater.hosts.clone(), *order);
                    let waiting = item.clone();
                    let resume = async move {
                        let lease = places::Lease::Worker(waiting.clone());
                        let place = places.build(host.as_ref(), lease, vec![waiting]).await;
                        let outcome = resume.await;
                        if landed(&outcome) {
                            place.landed();
                        }
                        outcome
                    };
                    starting.insert(starts.spawn(resume).id(), Starting::Start(item));
                }
                Some(WorkCommand::QaReady(order)) => {
                    let key = (order.item.clone(), order.question.clone(), order.at.clone());
                    if !checking_ready.values().any(|running| *running == key) {
                        let task = ready_checks.spawn(qa_ready::check(rater.hosts.clone(), *order));
                        checking_ready.insert(task.id(), key);
                    }
                }
                // The Item's QA server runs in the worktree: it stops first.
                Some(WorkCommand::CleanUp(order)) => {
                    let names = (order.item.clone(), order.name.clone());
                    let dev_servers = Arc::clone(&machine.dev_servers);
                    let clean = clean_up(rater.hosts.clone(), *order);
                    let item = names.0.clone();
                    let clean = async move { dev_servers.after_the_qa_server(&item, clean).await };
                    cleaning.insert(cleans.spawn(clean).id(), names);
                }
                // Bounded resources, Task 11: a QA server's start waits on its machine's room, and
                // takes no build place (a long-lived server, no build). An Item that left its QA
                // while it started has it stopped at once.
                Some(WorkCommand::ServeQa(order)) => {
                    let key = (order.item.clone(), order.target.clone(), order.sha.clone());
                    if !serving_qa.values().any(|running| *running == key)
                        && !qa_serve_sent.holds(applied, |sent| *sent == key)
                    {
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let room = room.clone();
                        let (hosts, dev_servers) = (rater.hosts.clone(), Arc::clone(&machine.dev_servers));
                        let wanted = qa_wanted.clone();
                        let task = qa_serves.spawn(async move {
                            room.wait(host.as_ref(), std::slice::from_ref(&order.item)).await;
                            let outcome = dev_servers.serve_qa(&hosts, &order).await;
                            let slot = (order.item.clone(), order.target.kind());
                            let left = !wanted.borrow().contains(&slot);
                            if outcome.is_ok() && left {
                                dev_servers.stop_qa(&slot).await;
                            }
                            WorkOutcome::QaServed { item: order.item, sha: order.sha, target: order.target, outcome }
                        });
                        serving_qa.insert(task.id(), key);
                    }
                }
                Some(WorkCommand::StopQa(stopped_key)) => {
                    let dev_servers = Arc::clone(&machine.dev_servers);
                    releases.spawn(async move { dev_servers.stop_qa(&stopped_key).await });
                }
                Some(WorkCommand::PurgeLog(order)) => {
                    tracing::info!(
                        item = %order.item,
                        name = %order.name,
                        sessions = order.session_ids.len(),
                        "the session logs' purge is sent"
                    );
                    purges.spawn(purge_logs(rater.hosts.clone(), *order));
                }
                Some(WorkCommand::Tail(worker)) => {
                    tails.spawn(workers::read_tail(rater.hosts.clone(), worker));
                }
                Some(WorkCommand::Relay(order)) => {
                    let read = workers::read_relay(rater.hosts.clone(), *order);
                    tails.spawn(async move { Some(read.await) });
                }
                // One author per Item, commit and round: a second `Work::Qa` for one in flight
                // (a dev server's `Ok` again, a reconcile) is the same call.
                Some(WorkCommand::Qa(order)) => {
                    let call = Authoring::of(&order);
                    if !authoring.values().any(|running| running.same(&call))
                        && !qa_sent.holds(applied, |sent| sent.same(&call))
                    {
                        let (places, host) = (gate.clone(), gate.machine_of(&order.repo, order.host.as_ref()));
                        let items = vec![order.item.clone()];
                        let author = qa::author(Arc::clone(&rater), *order);
                        let task = qas.spawn(async move {
                            let _place = places.call(host.as_ref(), items).await;
                            author.await
                        });
                        authoring.insert(task.id(), call);
                    }
                }
                Some(WorkCommand::QaRun(order)) => {
                    let key = (order.question.clone(), order.at.clone());
                    if !running_qa.values().any(|(_, question, at, _)| (question, at) == (&key.0, &key.1))
                        && !qa_run_sent.holds(applied, |sent| *sent == key)
                    {
                        let item = order.item.clone();
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let (room, places) = (room.clone(), gate.clone());
                        let run = qa_run::run(Arc::clone(&rater), *order);
                        let waiting = item.clone();
                        let task = qa_runs.spawn(async move {
                            room.wait(host.as_ref(), std::slice::from_ref(&waiting)).await;
                            let lease = places::Lease::Run(format!("automated QA of {waiting}"));
                            let _place = places.build(host.as_ref(), lease, vec![waiting]).await;
                            run.await
                        });
                        running_qa.insert(task.id(), (item, key.0, key.1, None));
                    }
                }
                // Task 17d: the card's run, unchanged, in the deep review's worktree; its
                // outcome is the deep review's.
                Some(WorkCommand::DeepQaRun(order, head)) => {
                    let key = (order.question.clone(), order.at.clone());
                    if !running_qa.values().any(|(_, question, at, _)| (question, at) == (&key.0, &key.1))
                        && !qa_run_sent.holds(applied, |sent| *sent == key)
                    {
                        let item = order.item.clone();
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let (room, places) = (room.clone(), gate.clone());
                        let run = qa_run::run(Arc::clone(&rater), *order);
                        let (waiting, deep) = (item.clone(), head.clone());
                        let task = qa_runs.spawn(async move {
                            room.wait(host.as_ref(), std::slice::from_ref(&waiting)).await;
                            let lease = places::Lease::Run(format!("automated QA of {waiting}"));
                            let _place = places.build(host.as_ref(), lease, vec![waiting]).await;
                            let (outcome, agent) = run.await;
                            (deep_ran(outcome, deep), agent)
                        });
                        running_qa.insert(task.id(), (item, key.0, key.1, Some(head)));
                    }
                }
                // One run per Item and commit: a second for one in flight (a reconcile, an Item
                // that joined another batch) is the same run.
                Some(WorkCommand::Checks(order)) => {
                    let key = (order.item.clone(), order.sha.clone());
                    if !running_checks.values().any(|running| *running == key)
                        && !checks_sent.holds(applied, |sent| *sent == key)
                    {
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let (room, places) = (room.clone(), gate.clone());
                        let run = checks::run_checks(rater.hosts.clone(), *order);
                        let waiting = key.0.clone();
                        let task = checks_runs.spawn(async move {
                            room.wait(host.as_ref(), std::slice::from_ref(&waiting)).await;
                            let lease = places::Lease::Run(format!("checks of {waiting}"));
                            let _place = places.build(host.as_ref(), lease, vec![waiting]).await;
                            run.await
                        });
                        running_checks.insert(task.id(), key);
                    }
                }
                Some(WorkCommand::Review(order)) => {
                    let key = (order.item.clone(), order.sha.clone());
                    if !running_reviews
                        .values()
                        .any(|(item, sha, _)| (item, sha) == (&key.0, &key.1))
                        && !review_sent.holds(applied, |sent| *sent == key)
                    {
                        let reading = rater
                            .reading
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .clone();
                        let reviewers = order.reviewers.clone();
                        // One model place for the order: its reviewers run one after another.
                        let (places, host) = (gate.clone(), gate.machine_of(&order.repo, order.host.as_ref()));
                        let items = vec![order.item.clone()];
                        let run = review::run_review(rater.hosts.clone(), reading, *order);
                        let task = review_runs.spawn(async move {
                            let _place = places.call(host.as_ref(), items).await;
                            run.await
                        });
                        running_reviews.insert(task.id(), (key.0, key.1, reviewers));
                    }
                }
                Some(WorkCommand::OwnCommand(order)) => {
                    let key = OwnKey::command(&order);
                    if !running_own.values().any(|running| *running == key)
                        && !own_sent.holds(applied, |sent| *sent == key)
                    {
                        let hosts = rater.hosts.clone();
                        let host = gate.machine_of(&order.checks.repo, order.checks.host.as_ref());
                        let (room, places) = (room.clone(), gate.clone());
                        let task = own_runs.spawn(async move {
                            let waiting = order.checks.item.clone();
                            room.wait(host.as_ref(), std::slice::from_ref(&waiting)).await;
                            let lease = places::Lease::Run(format!("own command of {waiting}"));
                            let _place = places.build(host.as_ref(), lease, vec![waiting]).await;
                            (checks::run_own_command(hosts, *order).await, Vec::new())
                        });
                        running_own.insert(task.id(), key);
                    }
                }
                Some(WorkCommand::OwnReview(order)) => {
                    let key = OwnKey::review(&order);
                    if !running_own.values().any(|running| *running == key)
                        && !own_sent.holds(applied, |sent| *sent == key)
                    {
                        let reading = rater
                            .reading
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .clone();
                        let host = gate.machine_of(&order.review.repo, order.review.host.as_ref());
                        let (places, items) = (gate.clone(), vec![order.review.item.clone()]);
                        let run = review::run_own_review(rater.hosts.clone(), reading, *order);
                        let task = own_runs.spawn(async move {
                            let _place = places.call(host.as_ref(), items).await;
                            run.await
                        });
                        running_own.insert(task.id(), key);
                    }
                }
                Some(WorkCommand::FreshAgent(order)) => {
                    let key = OwnKey::fresh(&order);
                    if !running_own.values().any(|running| *running == key)
                        && !own_sent.holds(applied, |sent| *sent == key)
                    {
                        let reading = rater
                            .reading
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .clone();
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let (places, items) = (gate.clone(), vec![order.item.clone()]);
                        let ask = review::ask_fresh_agent(rater.hosts.clone(), reading, *order);
                        let task = own_runs.spawn(async move {
                            let _place = places.call(host.as_ref(), items).await;
                            ask.await
                        });
                        running_own.insert(task.id(), key);
                    }
                }
                // Issue #131: one push of a PR's screenshots per order in flight.
                Some(WorkCommand::PushShots(order)) => {
                    if !shooting.values().any(|running| *running == *order) {
                        let task = pushes.spawn(shots::push_shots(rater.hosts.clone(), (*order).clone()));
                        shooting.insert(task.id(), *order);
                    }
                }
                Some(WorkCommand::FetchBase(order)) => {
                    let item = order.item.clone();
                    let task = pushes.spawn(publish::fetch_base(rater.hosts.clone(), *order));
                    fetching.insert(task.id(), item);
                }
                // One push per Item: a second for one in flight (a reconcile, an Item that joined
                // another batch) is the same push.
                Some(WorkCommand::Push(order)) => {
                    if !pushing.values().any(|item| *item == order.item)
                        && !push_sent.holds(applied, |item| *item == order.item)
                    {
                        let item = order.item.clone();
                        let task = pushes.spawn(publish::push(rater.hosts.clone(), rater.github.clone(), *order));
                        pushing.insert(task.id(), item);
                    }
                }
                Some(WorkCommand::DesignCheck(order)) => {
                    let call = design_check::Checking::of(&order);
                    if !checking.values().any(|running| *running == call)
                        && !design_sent.holds(applied, |sent| *sent == call)
                    {
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let (places, items) = (gate.clone(), vec![order.item.clone()]);
                        let check = design_check::check(Arc::clone(&rater), *order);
                        let task = designs.spawn(async move {
                            let _place = places.call(host.as_ref(), items).await;
                            check.await
                        });
                        checking.insert(task.id(), call);
                    }
                }
                Some(WorkCommand::PlanReview(order)) => {
                    let call = plan_review::Reviewing::of(&order);
                    if !reviewing.values().any(|running| *running == call)
                        && !plan_sent.holds(applied, |sent| *sent == call)
                    {
                        let host = gate.machine_of(&order.repo, order.host.as_ref());
                        let (places, items) = (gate.clone(), vec![order.item.clone()]);
                        let review = plan_review::review(Arc::clone(&rater), *order);
                        let task = reviews.spawn(async move {
                            let _place = places.call(host.as_ref(), items).await;
                            review.await
                        });
                        reviewing.insert(task.id(), call);
                    }
                }
                Some(WorkCommand::QuickRead(order)) => {
                    let key = (order.item.clone(), order.head.clone());
                    if fresh(&key, &reading_quick, &quick_sent, applied) {
                        let reading = rater
                            .reading
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .clone();
                        let (places, host, items) = (gate.clone(), order.host.clone(), vec![order.item.clone()]);
                        let wanted = quick_wanted.clone();
                        let waiting = key.clone();
                        let still = quick_read::StillWanted::new(key.0.clone(), key.1.clone(), quick_wanted.clone());
                        let read = quick_read::quick_read(
                            rater.hosts.clone(),
                            rater.github.clone(),
                            reading,
                            (fetch_locks.clone(), still),
                            *order,
                        );
                        let task = quick_reads.spawn(async move {
                            let place = places.call(Some(&host), items.clone());
                            let read = in_its_place(&waiting, wanted, place, read).await;
                            if read.is_none() {
                                tracing::info!(item = %waiting.0, "a quick read is no longer wanted: no call");
                                places.clear(items);
                            }
                            read
                        });
                        reading_quick.insert(task.id(), key);
                    }
                }
                Some(WorkCommand::DeepReview(order)) => {
                    if running_deep.values().any(|(item, _)| *item == order.item) {
                        // The rules refuse a press while one runs, so this never comes; an
                        // answer to it would fail the run that goes on.
                        tracing::warn!(item = %order.item, "a deep review of this item runs already: the order is dropped");
                        continue;
                    }
                    let reading = rater
                        .reading
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone();
                    let gates = DeepGates { room: room.clone(), gate: gate.clone(), item: order.item.clone() };
                    let (hosts, fetches, facts) = (rater.hosts.clone(), fetch_locks.clone(), machine_facts.clone());
                    let key = (order.item.clone(), order.head.clone());
                    let still = quick_read::StillWanted::new(key.0.clone(), key.1.clone(), deep_wanted.clone());
                    let task = deep_runs.spawn(async move {
                        let until = tokio::time::Instant::now() + MACHINE_WAIT;
                        let picked = pick_machine(facts, hosts.clone(), (&order.repo, &order.tie), until).await;
                        let host = match picked_or_outcome(picked, &order.item, &order.head) {
                            Ok(host) => host,
                            Err(outcome) => return (*outcome, Vec::new()),
                        };
                        if !still.now() {
                            return (deep_review::stopped(order.item, order.head), Vec::new());
                        }
                        deep_review::run_deep_review(hosts, reading, (fetches, gates, still), (host, until), *order).await
                    });
                    running_deep.insert(task.id(), key);
                }
                Some(WorkCommand::ReadChanges(order)) => {
                    let key = (order.item.clone(), order.head.clone());
                    if fresh(&key, &reading_changes, &changes_sent, applied)
                        && changes_wanted.borrow().contains(&key)
                    {
                        let task = change_reads.spawn(quick_read::read_changes(rater.github.clone(), *order));
                        reading_changes.insert(task.id(), key);
                    }
                }
                Some(WorkCommand::Raters(book)) => {
                    raters_now.send_replace(book);
                }
                // A source's: no reader's command reaches the executor.
                Some(WorkCommand::Parked(_) | WorkCommand::Follow(_) | WorkCommand::Close) => {}
                Some(command @ (WorkCommand::Applied(_) | WorkCommand::Work(_))) => {
                    if matches!(command, WorkCommand::Applied(_)) {
                        applied += 1;
                        probe_sent.answered(applied);
                        qa_sent.answered(applied);
                        qa_run_sent.answered(applied);
                        design_sent.answered(applied);
                        plan_sent.answered(applied);
                        checks_sent.answered(applied);
                        review_sent.answered(applied);
                        own_sent.answered(applied);
                        push_sent.answered(applied);
                        qa_serve_sent.answered(applied);
                        quick_sent.answered(applied);
                        changes_sent.answered(applied);
                    }
                    let (WorkCommand::Applied(work) | WorkCommand::Work(work)) = &command else {
                        continue;
                    };
                    for piece in work {
                        if let Work::DropPrRef { item, repo, n } = piece {
                            let fetching = |running: &HashMap<task::Id, (ItemId, String)>| running.values().any(|(of, _)| of == item);
                            if fetching(&reading_quick) || fetching(&running_deep) {
                                drops_after_read.push((item.clone(), repo.clone(), *n));
                            } else {
                                releases.spawn(quick_read::drop_pr_ref(rater.hosts.clone(), fetch_locks.clone(), repo.clone(), *n));
                            }
                        }
                    }
                    for job in poll::PollWork::of(work) {
                        // The writes' poll lives as long as this loop.
                        let _ = poll_work.send(job);
                    }
                    for piece in work {
                        if let Work::Trust { repo, host } = piece
                            && trusting.insert(repo.clone())
                        {
                            // The machine its card named (P3 Task 7); none: the first with the clone.
                            match host {
                                Some(host) => trust_hosts.insert(repo.clone(), host.clone()),
                                None => trust_hosts.remove(repo),
                            };
                            let on = trust_hosts.clone();
                            trusts.spawn(vec![repo.clone()], |repo| {
                                let host = on.get(&repo).cloned();
                                write_trust(rater.hosts.clone(), repo, host)
                            });
                        }
                    }
                    for serve in serve_work(&command) {
                        let (gate, host) = (room.clone(), serve.1.clone());
                        let items: Vec<ItemId> = serving
                            .borrow()
                            .iter()
                            .filter(|worker| worker.repo == serve.0 && Some(&worker.host) == host.as_ref())
                            .map(|worker| worker.item.clone())
                            .collect();
                        let ensure = ensure_dev_server(Arc::clone(&rater), serve);
                        serves.spawn(async move {
                            gate.wait(host.as_ref(), &items).await;
                            ensure.await
                        });
                    }
                    for repo in setup_work(&command) {
                        // A second read of a repository in flight is the same read.
                        if !reading_setup.values().any(|reading| *reading == repo) {
                            let order = setup::SetupOrder {
                                settings: raters.borrow().setup(&repo).settings,
                                reading: rater.reading.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone(),
                                // Review I3: read on the Tie's machine.
                                tie: rater.setups.borrow().by_repo.get(&repo).map(|setup| setup.machines.value.clone()).unwrap_or_default(),
                                repo: repo.clone(),
                            };
                            let says = {
                                let waits = waits.clone();
                                let repo = repo.clone();
                                move |host| {
                                    // The channel is gone only with this task, which takes the read with it.
                                    let _ = waits.send(Waiting { waiter: Waiter::Setup(repo.clone()), host, place: false });
                                }
                            };
                            // A model place on the machine the read picks, its wait said as the read's own.
                            let place_says = {
                                let (waits, repo) = (waits.clone(), repo.clone());
                                move |host| {
                                    let _ = waits.send(Waiting { waiter: Waiter::Setup(repo.clone()), host, place: true });
                                }
                            };
                            let (places, host) = (gate.clone(), gate.tied_machine(&repo, &order.tie));
                            let read = setup::read_setup(rater.hosts.clone(), order, says);
                            let task = setups.spawn(async move {
                                let _place = places.call_for(host.as_ref(), place_says).await;
                                read.await
                            });
                            reading_setup.insert(task.id(), repo);
                        }
                    }
                    for piece in work {
                        if let Work::ReadFlowFile { repo, known, after } = piece
                            && !reading_file.values().any(|reading| reading == repo)
                        {
                            let order = flow_file::ReadOrder {
                                repo: repo.clone(),
                                known: known.clone(),
                                after: after.clone(),
                            };
                            let task = file_reads.spawn(flow_file::read(rater.hosts.clone(), rater.github.clone(), order));
                            reading_file.insert(task.id(), repo.clone());
                        }
                    }
                    for piece in work {
                        match piece {
                            Work::DraftIssue { request, repo, text }
                                if !drafting.values().any(|(running, _)| running == request) =>
                            {
                                let order = draft::DraftOrder {
                                    request: request.clone(),
                                    repo: repo.clone(),
                                    text: text.clone(),
                                    settings: raters.borrow().setup(repo).settings,
                                    reading: rater.reading.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone(),
                                    tie: rater.setups.borrow().setup(repo).machines.value,
                                };
                                let says = {
                                    let waits = waits.clone();
                                    let request = request.clone();
                                    move |host| {
                                        // The channel is gone only with this task, which takes the call with it.
                                        let _ = waits.send(Waiting { waiter: Waiter::Draft(request.clone()), host, place: false });
                                    }
                                };
                                // A model place on the machine the call picks, its wait said as the call's own.
                                let place_says = {
                                    let (waits, request) = (waits.clone(), request.clone());
                                    move |host| {
                                        let _ = waits.send(Waiting { waiter: Waiter::Draft(request.clone()), host, place: true });
                                    }
                                };
                                let (places, host) = (gate.clone(), gate.tied_machine(repo, &order.tie));
                                let call = draft::draft(rater.hosts.clone(), order, says);
                                let task = drafts.spawn(async move {
                                    let _place = places.call_for(host.as_ref(), place_says).await;
                                    call.await
                                });
                                drafting.insert(task.id(), (request.clone(), repo.clone()));
                            }
                            Work::CreateIssue { repo, title, body, .. } | Work::CreateTakeOverIssue { repo, title, body, .. } => {
                                let target = match piece {
                                    Work::CreateTakeOverIssue { item, .. } => draft::CreateFor::TakeOver(item.clone()),
                                    Work::CreateIssue { request, draft: doc, .. } => draft::CreateFor::Request { request: request.clone(), draft: doc.clone() },
                                    _ => continue,
                                };
                                // A second create of the same issue in flight is the same create.
                                if creating.values().any(|running| running.target == target) {
                                    continue;
                                }
                                let order = draft::CreateOrder {
                                    target,
                                    issue: NewIssue { repo: repo.clone(), title: title.clone(), body: body.clone() },
                                };
                                let task = creates.spawn(draft::create(rater.github.clone(), order.clone()));
                                creating.insert(task.id(), order);
                            }
                            _ => {}
                        }
                    }
                    let (probe, woken) = window_work(&command);
                    let unanswered = probe_sent.holds(applied, |()| true);
                    if let Some(repo) = probe.filter(|_| probes.is_empty() && !unanswered) {
                        let tie = rater.setups.borrow().setup(&repo).machines.value;
                        probes.spawn(super::rate::read_windows(rater.hosts.clone(), repo, tie));
                    }
                    if let Some(at) = woken.as_ref().map(instant_of) {
                        wake = Some(wake.map_or(at, |was| was.min(at)));
                    }
                }
                // The actor is gone, and the engine with it.
                None => return,
            },
            Ok(()) = in_use.changed() => {
                let repos = in_use.borrow_and_update().clone();
                let dev_servers = Arc::clone(&machine.dev_servers);
                releases.spawn(async move { dev_servers.release(&repos).await });
            },
            Ok(()) = qa_wanted.changed() => {
                let wanted = qa_wanted.borrow_and_update().clone();
                let dev_servers = Arc::clone(&machine.dev_servers);
                releases.spawn(async move { dev_servers.release_qa(&wanted).await });
            },
            Some(_) = releases.join_next(), if !releases.is_empty() => {},
            Some(joined) = qa_serves.join_next_with_id(), if !qa_serves.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a QA server's start ended without a result");
                        (error.id(), None)
                    }
                };
                let Some((item, target, sha)) = serving_qa.remove(&id) else { continue };
                let key = (item.clone(), target.clone(), sha.clone());
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::QaServed {
                    item,
                    sha,
                    target,
                    outcome: Err("the QA server's start stopped".to_owned()),
                });
                if !link.send(outcome).await {
                    return;
                }
                qa_serve_sent.sent(key, link.sent());
            },
            Some(outcome) = polled.recv() => {
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = starts.join_next_with_id(), if !starts.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a Worker's start ended without a result");
                        (error.id(), None)
                    }
                };
                let Some(started) = starting.remove(&id) else { continue };
                let outcome = outcome.unwrap_or_else(|| started.lost());
                // A start checks the whole repository's server alone.
                note_down(&mut down, &outcome, &[]);
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = serves.join_next(), if !serves.is_empty() => {
                let outcome = joined.unwrap_or_else(|error| {
                    tracing::error!(%error, "a dev server's check ended without a result");
                    None
                });
                if let Some((outcome, parts)) = outcome {
                    note_down(&mut down, &outcome, &parts);
                    if !link.send(outcome).await {
                        return;
                    }
                }
            },
            _ = recheck.tick(), if !down.is_empty() => {
                for (repo, parts) in down.clone() {
                    let rater = Arc::clone(&rater);
                    serves.spawn(async move {
                        let to_read = rater.setup_of(&repo).qa_servers(&parts);
                        let port = workers::dev_servers_listen(&rater.hosts, &repo, &to_read).await?;
                        Some((WorkOutcome::DevServer { repo, outcome: Ok(port) }, parts))
                    });
                }
            },
            Some(joined) = qas.join_next_with_id(), if !qas.is_empty() => {
                let (id, outcome, agent) = match joined {
                    Ok((id, (outcome, agent))) => (id, Some(outcome), agent),
                    Err(error) => {
                        tracing::error!(%error, "a QA author's call ended without a result");
                        (error.id(), None, None)
                    }
                };
                let Some(call) = authoring.remove(&id) else { continue };
                let Authoring { item, url, sha, round, target } = call.clone();
                if let Some(agent) = agent
                    && !link.send(agent).await
                {
                    return;
                }
                // A call that panicked failed: `retry` runs it again.
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::Qa {
                    item,
                    url,
                    sha,
                    round,
                    target,
                    outcome: crate::domain::qa::QaOutcome::Failed("the QA author stopped".to_owned()),
                });
                if !link.send(outcome).await {
                    return;
                }
                qa_sent.sent(call, link.sent());
            },
            Some(joined) = qa_runs.join_next_with_id(), if !qa_runs.is_empty() => {
                let (id, outcome, agent) = match joined {
                    Ok((id, (outcome, agent))) => (id, Some(outcome), agent),
                    Err(error) => {
                        tracing::error!(%error, "an automated QA run ended without a result");
                        (error.id(), None, None)
                    }
                };
                let Some((item, question, at, deep)) = running_qa.remove(&id) else { continue };
                if let Some(agent) = agent
                    && !link.send(agent).await
                {
                    return;
                }
                // A run that panicked failed: the card says so, and the hand path stays.
                let outcome = outcome.unwrap_or_else(|| {
                    let stopped = WorkOutcome::QaRan {
                        item,
                        question: question.clone(),
                        at: at.clone(),
                        outcome: Err("the run stopped".to_owned()),
                    };
                    match deep {
                        Some(head) => deep_ran(stopped, head),
                        None => stopped,
                    }
                });
                if !link.send(outcome).await {
                    return;
                }
                qa_run_sent.sent((question, at), link.sent());
            },
            Some(joined) = designs.join_next_with_id(), if !designs.is_empty() => {
                let (id, outcome, agent) = match joined {
                    Ok((id, (outcome, agent))) => (id, Some(outcome), agent),
                    Err(error) => {
                        tracing::error!(%error, "a design check ended without a result");
                        (error.id(), None, None)
                    }
                };
                let Some(call) = checking.remove(&id) else { continue };
                if let Some(agent) = agent
                    && !link.send(agent).await
                {
                    return;
                }
                let outcome = outcome.unwrap_or_else(|| call.clone().stopped());
                if !link.send(outcome).await {
                    return;
                }
                design_sent.sent(call, link.sent());
            },
            Some(joined) = reviews.join_next_with_id(), if !reviews.is_empty() => {
                let (id, outcome, before) = match joined {
                    Ok((id, (outcome, before))) => (id, Some(outcome), before),
                    Err(error) => {
                        tracing::error!(%error, "a plan reviewer's call ended without a result");
                        (error.id(), None, Vec::new())
                    }
                };
                let Some(call) = reviewing.remove(&id) else { continue };
                for line in before {
                    if !link.send(line).await {
                        return;
                    }
                }
                let outcome = outcome.unwrap_or_else(|| call.clone().stopped());
                if !link.send(outcome).await {
                    return;
                }
                plan_sent.sent(call, link.sent());
            },
            Some(joined) = probes.join_next(), if !probes.is_empty() => {
                let outcome = joined.unwrap_or_else(|error| {
                    tracing::error!(%error, "the usage window's probe ended without a result");
                    WorkOutcome::WindowsRead { agent: None, failed: Some("the probe stopped".to_owned()) }
                });
                if !link.send(outcome).await {
                    return;
                }
                probe_sent.sent((), link.sent());
            },
            Some(joined) = drafts.join_next_with_id(), if !drafts.is_empty() => {
                let (id, outcome, agent) = match joined {
                    Ok((id, (outcome, agent))) => (id, Some(outcome), agent),
                    Err(error) => {
                        tracing::error!(%error, "an issue draft's call ended without a result");
                        (error.id(), None, None)
                    }
                };
                let Some((request, repo)) = drafting.remove(&id) else { continue };
                // A call that ended, or panicked, waits for no host any more, nor for a place.
                if let Some(hosts) = awaited.note(Waiter::Draft(request.clone()), None)
                    && !link.await_hosts(hosts).await
                {
                    return;
                }
                let call = CallWaiter { what: CallOf::Draft, repo: repo.clone(), request: Some(request.clone()) };
                if !link.call_waits(call, None).await {
                    return;
                }
                if let Some(agent) = agent
                    && !link.send(agent).await
                {
                    return;
                }
                // A call that panicked failed: the words become the request Item.
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::Drafted {
                    request,
                    repo,
                    outcome: Err("the draft call stopped".to_owned()),
                });
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = creates.join_next_with_id(), if !creates.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "an issue's create ended without a result");
                        (error.id(), None)
                    }
                };
                let Some(order) = creating.remove(&id) else { continue };
                // A create that panicked may have reached GitHub: the draft is asked again with
                // the words of a lost create (fix round 1, M2).
                let outcome = outcome.unwrap_or_else(|| draft::lost_create(order));
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = file_reads.join_next_with_id(), if !file_reads.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a flow file read ended without a result");
                        (error.id(), None)
                    }
                };
                let Some(repo) = reading_file.remove(&id) else { continue };
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::FlowFileRead {
                    repo,
                    read: crate::domain::file_card::FileRead::Failed("the read stopped".to_owned()),
                });
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = setups.join_next_with_id(), if !setups.is_empty() => {
                let (id, outcome, agent) = match joined {
                    Ok((id, (outcome, agent))) => (id, Some(outcome), agent),
                    Err(error) => {
                        tracing::error!(%error, "a setup read ended without a result");
                        (error.id(), None, None)
                    }
                };
                let Some(repo) = reading_setup.remove(&id) else { continue };
                // A read that ended, or panicked, waits for no host any more, nor for a place.
                if let Some(hosts) = awaited.note(Waiter::Setup(repo.clone()), None)
                    && !link.await_hosts(hosts).await
                {
                    return;
                }
                let call = CallWaiter { what: CallOf::Setup, repo: repo.clone(), request: None };
                if !link.call_waits(call, None).await {
                    return;
                }
                if let Some(agent) = agent
                    && !link.send(agent).await
                {
                    return;
                }
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::SetupRead {
                    repo,
                    outcome: Err("the setup read stopped".to_owned()),
                });
                if !link.send(outcome).await {
                    return;
                }
            },
            () = tokio::time::sleep_until(wake.unwrap_or_else(tokio::time::Instant::now)), if wake.is_some() => {
                wake = None;
                if !link.send(WorkOutcome::WindowWake).await {
                    return;
                }
            },
            Some(joined) = checks_runs.join_next_with_id(), if !checks_runs.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a run of the checks ended without a result");
                        (error.id(), None)
                    }
                };
                let Some((item, sha)) = running_checks.remove(&id) else { continue };
                let key = (item.clone(), sha.clone());
                // A run that panicked did not run: the Item blocks, and `retry` runs it again.
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::ChecksRan {
                    item,
                    sha,
                    result: crate::domain::checks::ChecksResult::NotRun("the run of the checks stopped".to_owned()),
                    ignored: None,
                    changed: None,
                });
                if !link.send(outcome).await {
                    return;
                }
                checks_sent.sent(key, link.sent());
            },
            Some(joined) = own_runs.join_next_with_id(), if !own_runs.is_empty() => {
                let (id, outcome, before) = match joined {
                    Ok((id, (outcome, before))) => (id, Some(outcome), before),
                    Err(error) => {
                        tracing::error!(%error, "an own step's run ended without a result");
                        (error.id(), None, Vec::new())
                    }
                };
                let Some(key) = running_own.remove(&id) else { continue };
                for line in before {
                    if !link.send(line).await {
                        return;
                    }
                }
                let outcome = outcome.unwrap_or_else(|| key.clone().stopped());
                if !link.send(outcome).await {
                    return;
                }
                own_sent.sent(key, link.sent());
            },
            Some(joined) = quick_reads.join_next_with_id(), if !quick_reads.is_empty() => {
                let (id, ran) = match joined {
                    Ok((id, ran)) => (id, Some(ran)),
                    Err(error) => {
                        tracing::error!(%error, "a quick read ended without a result");
                        (error.id(), None)
                    }
                };
                let Some((item, head)) = reading_quick.remove(&id) else { continue };
                for (repo, n) in drops_now(&mut drops_after_read, &item, (&reading_quick, &running_deep)) {
                    releases.spawn(quick_read::drop_pr_ref(rater.hosts.clone(), fetch_locks.clone(), repo, n));
                }
                let (outcome, before) = match ran {
                    Some(Some(ran)) => ran,
                    // Taken back while it waited: the state holds what came instead.
                    Some(None) => continue,
                    None => {
                        let stopped = Err("the quick read stopped".to_owned());
                        (Some(WorkOutcome::QuickRead { item: item.clone(), head: head.clone(), outcome: stopped }), Vec::new())
                    }
                };
                for line in before {
                    if !link.send(line).await {
                        return;
                    }
                }
                // No longer wanted after its place: nothing to answer.
                let Some(outcome) = outcome else { continue };
                if !link.send(outcome).await {
                    return;
                }
                quick_sent.sent((item, head), link.sent());
            },
            Some(joined) = deep_runs.join_next_with_id(), if !deep_runs.is_empty() => {
                let Some((item, outcome, before)) = deep_ended(joined, &mut running_deep) else { continue };
                for (repo, n) in drops_now(&mut drops_after_read, &item, (&reading_quick, &running_deep)) {
                    releases.spawn(quick_read::drop_pr_ref(rater.hosts.clone(), fetch_locks.clone(), repo, n));
                }
                for line in before {
                    if !link.send(line).await {
                        return;
                    }
                }
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = change_reads.join_next_with_id(), if !change_reads.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a change facts read ended without a result");
                        (error.id(), None)
                    }
                };
                let Some((item, head)) = reading_changes.remove(&id) else { continue };
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::ChangesRead {
                    item: item.clone(),
                    outcome: Err("the change facts read stopped".to_owned()),
                });
                if !link.send(outcome).await {
                    return;
                }
                changes_sent.sent((item, head), link.sent());
            },
            Some(joined) = review_runs.join_next_with_id(), if !review_runs.is_empty() => {
                let (id, outcome, before) = match joined {
                    Ok((id, (outcome, before))) => (id, Some(outcome), before),
                    Err(error) => {
                        tracing::error!(%error, "a run of the review ended without a result");
                        (error.id(), None, Vec::new())
                    }
                };
                let Some((item, sha, reviewers)) = running_reviews.remove(&id) else { continue };
                for line in before {
                    if !link.send(line).await {
                        return;
                    }
                }
                let key = (item.clone(), sha.clone());
                let outcome = outcome.unwrap_or_else(|| review::stopped(item, sha, &reviewers));
                if !link.send(outcome).await {
                    return;
                }
                review_sent.sent(key, link.sent());
            },
            Some(joined) = pushes.join_next_with_id(), if !pushes.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a push ended without a result");
                        (error.id(), None)
                    }
                };
                let pushed_item = pushing.remove(&id);
                let outcome = if let Some(item) = pushed_item.clone() {
                    outcome.unwrap_or_else(|| WorkOutcome::Pushed {
                        item,
                        outcome: crate::domain::publish::PushOutcome::NotRun("the push stopped".to_owned()),
                    })
                } else if fetching.remove(&id).is_some() {
                    let Some(outcome) = outcome else { continue };
                    outcome
                } else if let Some(order) = shooting.remove(&id) {
                    outcome.unwrap_or_else(|| WorkOutcome::ShotsPushed {
                        item: order.item,
                        key: order.key,
                        head: order.head,
                        title: order.title,
                        body: order.body,
                        outcome: crate::domain::shots::ShotsOutcome::NotRun("the push stopped".to_owned()),
                    })
                } else {
                    continue;
                };
                if !link.send(outcome).await {
                    return;
                }
                if let Some(item) = pushed_item {
                    push_sent.sent(item, link.sent());
                }
            },
            Some(joined) = ready_checks.join_next_with_id(), if !ready_checks.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a QA readiness check ended without a result");
                        (error.id(), None)
                    }
                };
                let Some((item, question, at)) = checking_ready.remove(&id) else { continue };
                // A check that panicked read nothing: the card says so, never "checking" for ever.
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::QaReadyChecked {
                    item,
                    question,
                    at,
                    read: crate::domain::qa_ready::QaReadyRead::NoAnswer(
                        "the check stopped".to_owned(),
                    ),
                });
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = cleans.join_next_with_id(), if !cleans.is_empty() => {
                let (id, outcome) = match joined {
                    Ok((id, outcome)) => (id, Some(outcome)),
                    Err(error) => {
                        tracing::error!(%error, "a clean up ended without a result");
                        (error.id(), None)
                    }
                };
                let Some((item, name)) = cleaning.remove(&id) else { continue };
                let outcome = outcome.unwrap_or_else(|| WorkOutcome::CleanedUp {
                    item,
                    name,
                    outcome: Err("the clean up stopped".to_owned()),
                    refused: Vec::new(),
                });
                if !link.send(outcome).await {
                    return;
                }
            },
            Some(joined) = purges.join_next(), if !purges.is_empty() => {
                match joined {
                    Ok(outcome) => {
                        if !link.send(outcome).await {
                            return;
                        }
                    }
                    Err(error) => {
                        tracing::error!(%error, "a purge ended without a result");
                    }
                }
            },
            Some(joined) = tails.join_next(), if !tails.is_empty() => {
                let outcome = joined.unwrap_or_else(|error| {
                    tracing::error!(%error, "a Worker's tail read ended without a result");
                    None
                });
                if let Some(outcome) = outcome
                    && !link.send(outcome).await
                {
                    return;
                }
            },
            Some((repo, outcome)) = trusts.next(), if !trusts.is_empty() => {
                trusting.remove(&repo);
                if !link.send(outcome).await {
                    return;
                }
            },
        }
    }
}

/// An own step's run in flight (P4 Task 5): one per Item, step and commit at a time, and its
/// kind, whose outcome a run that ended without one (it panicked) sends.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OwnKey {
    item: ItemId,
    step: crate::domain::OwnStepId,
    sha: Option<String>,
    kind: OwnKind,
}

/// What an own step's run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OwnKind {
    Command,
    Review,
    Fresh,
}

impl OwnKey {
    fn command(order: &checks::OwnCommandOrder) -> Self {
        Self {
            item: order.checks.item.clone(),
            step: order.step.clone(),
            sha: Some(order.checks.sha.clone()),
            kind: OwnKind::Command,
        }
    }

    fn review(order: &review::OwnReviewOrder) -> Self {
        Self {
            item: order.review.item.clone(),
            step: order.step.clone(),
            sha: Some(order.review.sha.clone()),
            kind: OwnKind::Review,
        }
    }

    fn fresh(order: &review::FreshOrder) -> Self {
        Self {
            item: order.item.clone(),
            step: order.step.clone(),
            sha: order.sha.clone(),
            kind: OwnKind::Fresh,
        }
    }

    /// The outcome of a run that ended without one: it did not run, which blocks (no pass).
    fn stopped(self) -> WorkOutcome {
        const STOPPED: &str = "the run stopped";
        match self.kind {
            OwnKind::Command => WorkOutcome::OwnCommandRan {
                item: self.item,
                step: self.step,
                sha: self.sha.unwrap_or_default(),
                result: crate::domain::checks::ChecksResult::NotRun(STOPPED.to_owned()),
                ignored: None,
            },
            OwnKind::Review => WorkOutcome::OwnReviewed {
                item: self.item,
                step: self.step,
                sha: self.sha.unwrap_or_default(),
                result: crate::domain::review::ReviewResult {
                    reviewers: vec![crate::domain::review::ReviewerRun::NotRun(
                        crate::domain::review::NotRun {
                            name: "the review".to_owned(),
                            reason: STOPPED.to_owned(),
                        },
                    )],
                },
            },
            OwnKind::Fresh => WorkOutcome::FreshAgentAnswered {
                item: self.item,
                step: self.step,
                sha: self.sha,
                outcome: Err(STOPPED.to_owned()),
            },
        }
    }
}

/// What a task of the starts is, so one that ends with no result (a panic) lands as the right
/// failure (final review I5): a start's or a resume's as `StartFailed`, a stop's as
/// `StopFailed`, which keeps a healthy Worker as it is.
#[derive(Debug)]
enum Starting {
    /// Item's Worker's start or resume.
    Start(ItemId),
    /// Item's Worker's stop of job `id`, and the work that waited on it.
    Stop {
        item: ItemId,
        id: String,
        then: Option<Box<Work>>,
    },
}

impl Starting {
    /// The outcome of this task when it ended with no result.
    fn lost(self) -> WorkOutcome {
        match self {
            Self::Start(item) => WorkOutcome::Worker {
                item,
                event: WorkerEvent::StartFailed {
                    reason: "the start stopped".to_owned(),
                },
            },
            Self::Stop { item, id, then } => WorkOutcome::Worker {
                item,
                event: WorkerEvent::StopFailed {
                    id,
                    reason: "the stop ended with no result".to_owned(),
                    then,
                },
            },
        }
    }
}

/// The quick reads or the deep reviews that run, each with its review item and head: each
/// fetches its PR's head into the ref an ended item's delete would remove.
type Fetching = HashMap<task::Id, (ItemId, String)>;

/// The PR refs' deletes of `drops` that waited for a fetch of `item`, taken out, once no quick
/// read and no deep review of `item` runs any more (`running`): a read of another head may have
/// begun meanwhile, and each fetch would write the ref again.
fn drops_now(
    drops: &mut Vec<(ItemId, RepoName, u32)>,
    item: &ItemId,
    running: (&Fetching, &Fetching),
) -> Vec<(RepoName, u32)> {
    let (reading, deep) = running;
    if reading
        .values()
        .chain(deep.values())
        .any(|(running, _)| running == item)
    {
        return Vec::new();
    }
    let (now, later): (Vec<_>, Vec<_>) = std::mem::take(drops)
        .into_iter()
        .partition(|(of, _, _)| of == item);
    *drops = later;
    now.into_iter().map(|(_, repo, n)| (repo, n)).collect()
}

/// Whether a run of `key` is new: none runs (`running`) and no result of one waits for the
/// actor's answer (`sent`, with `applied` answers in). The rules send a read again at each commit
/// while its item waits for it.
fn fresh<K: PartialEq>(
    key: &K,
    running: &HashMap<task::Id, K>,
    sent: &Unanswered<K>,
    applied: usize,
) -> bool {
    !running.values().any(|run| run == key) && !sent.holds(applied, |done| done == key)
}

/// `run` in the place `place` gives, while the state still wants `key` (`wanted`,
/// `quick_read::reads_wanted`): none, and nothing run, once it no longer does. The place is held
/// to `run`'s end.
async fn in_its_place<K: Ord, P, T>(
    key: &K,
    wanted: watch::Receiver<BTreeSet<K>>,
    place: impl std::future::Future<Output = P>,
    run: impl std::future::Future<Output = T>,
) -> Option<T> {
    let _place = when_wanted(key, wanted, place).await?;
    Some(run.await)
}

/// What a start of Item `item` waits on (`waits`: its machine's room, then a build place) gives,
/// while the state still wants the start (`wanted`, `dispatch::starts_wanted`); none once it no
/// longer does, at once (the waits dropped) or when they end (final review I8). An actor gone
/// takes nothing back: the engine is ending.
async fn when_wanted<K: Ord, P>(
    item: &K,
    mut wanted: watch::Receiver<BTreeSet<K>>,
    waits: impl std::future::Future<Output = P>,
) -> Option<P> {
    let taken_back = async {
        if wanted
            .wait_for(|items| !items.contains(item))
            .await
            .is_err()
        {
            std::future::pending::<()>().await;
        }
    };
    let place = tokio::select! {
        biased;
        () = taken_back => None,
        place = waits => Some(place),
    };
    place.filter(|_| wanted.borrow().contains(item))
}

/// Whether a Worker's start or resume `outcome` landed: its session runs, and its build place
/// stays until the agents poll reads it idle or gone (`places::Place::landed`).
fn landed(outcome: &WorkOutcome) -> bool {
    matches!(
        outcome,
        WorkOutcome::Worker {
            event: WorkerEvent::Started { .. } | WorkerEvent::Resumed { .. },
            ..
        }
    )
}

/// The followed Workers `workers` by machine.
fn followed_by_host(workers: &[FollowedWorker]) -> BTreeMap<HostName, BTreeSet<ItemId>> {
    let mut by_host: BTreeMap<HostName, BTreeSet<ItemId>> = BTreeMap::new();
    for worker in workers {
        by_host
            .entry(worker.host.clone())
            .or_default()
            .insert(worker.item.clone());
    }
    by_host
}

/// The automated QA run's `outcome` of a deep review at `head` (Task 17d): the runner answers as
/// for a card; the deep review takes it as [`WorkOutcome::DeepQaRan`].
fn deep_ran(outcome: WorkOutcome, head: String) -> WorkOutcome {
    match outcome {
        WorkOutcome::QaRan {
            item, at, outcome, ..
        } => WorkOutcome::DeepQaRan {
            item,
            head,
            at,
            outcome,
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn item(id: &str) -> ItemId {
        ItemId::new(id).unwrap()
    }

    /// Final review I8: a start whose Item leaves the wanted set while it waits ends at once,
    /// its waits dropped; one still wanted gets what it waited for.
    #[tokio::test]
    async fn a_start_taken_back_while_it_waits_gets_no_place() {
        let one = item("acme-demo-1");
        let (tell, wanted) = watch::channel(BTreeSet::from([one.clone()]));
        let still = when_wanted(&one, wanted.clone(), async { "place" }).await;
        assert_eq!(still, Some("place"));

        let waiting = tokio::spawn({
            let (one, wanted) = (one.clone(), wanted.clone());
            async move { when_wanted(&one, wanted, std::future::pending::<&str>()).await }
        });
        tokio::task::yield_now().await;
        tell.send_replace(BTreeSet::new());
        let taken = tokio::time::timeout(std::time::Duration::from_secs(5), waiting)
            .await
            .expect("the wait ends at the take-back")
            .unwrap();
        assert_eq!(taken, None);

        // Taken back at the very end of its wait: the place goes back, nothing runs.
        let (tell, wanted) = watch::channel(BTreeSet::from([one.clone()]));
        let late = when_wanted(&one, wanted, async {
            tell.send_replace(BTreeSet::new());
            "place"
        })
        .await;
        assert_eq!(late, None);
    }

    fn read_of(head: &str) -> (ItemId, String) {
        (item("acme-api-482"), head.to_owned())
    }

    /// Review desk Task 9: the quick read holds one model place to its end. On a machine of one
    /// model place a second read waits until the first ends, and a read whose pair the state no
    /// longer wants gets none and runs nothing.
    #[tokio::test(start_paused = true)]
    async fn a_quick_read_holds_a_model_place() {
        let host = HostName::new("box").unwrap();
        let places = places::Places::default();
        places.limits(Some(&host), 1, 1);
        let key = read_of(&"a".repeat(40));
        let (tell, wanted) = watch::channel(BTreeSet::from([key.clone()]));
        let (end_first, first_ends) = tokio::sync::oneshot::channel::<()>();
        let first = tokio::spawn({
            let (places, host, key, wanted) =
                (places.clone(), host.clone(), key.clone(), wanted.clone());
            async move {
                let place = places.call(Some(&host), |_| {});
                in_its_place(&key, wanted, place, async { first_ends.await.ok() }).await
            }
        });
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let second = tokio::spawn({
            let (places, host, key, wanted, ran) = (
                places.clone(),
                host.clone(),
                key.clone(),
                wanted.clone(),
                Arc::clone(&ran),
            );
            async move {
                tokio::task::yield_now().await;
                let place = places.call(Some(&host), |_| {});
                in_its_place(&key, wanted, place, async move {
                    ran.store(true, std::sync::atomic::Ordering::SeqCst);
                })
                .await
            }
        });
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(!second.is_finished(), "the second read waits for the place");
        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
        end_first.send(()).unwrap();
        assert_eq!(first.await.unwrap(), Some(Some(())));
        assert_eq!(second.await.unwrap(), Some(()));
        assert!(ran.load(std::sync::atomic::Ordering::SeqCst));

        tell.send_replace(BTreeSet::new());
        let place = places.call(Some(&host), |_| {});
        let dropped = in_its_place(&key, wanted, place, async { panic!("no call") }).await;
        assert_eq!(dropped, None::<()>);
    }

    /// Review desk Task 9: a repeat read of the same item and head is dropped while one runs,
    /// and while its result waits for the actor's answer; another head is a new read.
    #[test]
    fn a_repeat_read_of_one_head_is_dropped() {
        let key = read_of(&"a".repeat(40));
        let other = read_of(&"b".repeat(40));
        let mut tasks: JoinSet<()> = JoinSet::new();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let id = runtime.block_on(async { tasks.spawn(async {}).id() });
        let running = HashMap::from([(id, key.clone())]);
        let mut sent = Unanswered::default();
        assert!(!fresh(&key, &running, &sent, 0));
        assert!(fresh(&other, &running, &sent, 0));

        let none = HashMap::new();
        sent.sent(key.clone(), 1);
        assert!(
            !fresh(&key, &none, &sent, 0),
            "its result is not answered yet"
        );
        sent.answered(1);
        assert!(fresh(&key, &none, &sent, 1));
    }

    /// Task 9 fix round 1: through the executor's loop, on a machine of one model place, two
    /// quick reads of different items run one after the other, and a repeat of one (the rules
    /// send a read again at each commit while it waits) spawns nothing. No machine holds the
    /// clone here, so each read ends at its machine with a failed read once GitHub answered; the
    /// first read's GitHub answer is slowed, so it holds the place meanwhile.
    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one scenario through the executor's loop: its setup, the sends and the checks"
    )]
    async fn two_quick_reads_share_one_model_place_and_a_repeat_runs_nothing() {
        use crate::domain::prompt::{PromptStep, shipped};
        use crate::domain::routing::{Bounds, LadderStep};
        use crate::github::{GithubOptions, Token, TokenFuture, TokenSource, Url};

        struct Fixed;
        impl TokenSource for Fixed {
            fn token(&self) -> TokenFuture<'_> {
                Box::pin(async { Ok(Token::new("gho_fake")) })
            }
        }

        let fake = testkit::github::FakeGithub::start().unwrap();
        let skipped = fake
            .serve_dir(&testkit::github::reviews_fixtures_dir())
            .unwrap();
        assert!(skipped.is_empty(), "{skipped:?}");
        fake.delay_next_on("ReviewPrInput", 482, std::time::Duration::from_millis(800));
        let github = GithubClient::new(
            Url::parse(fake.url()).unwrap(),
            Arc::new(Fixed),
            Arc::new(crate::store::SystemClock),
            GithubOptions::default(),
        );
        let (events, _events) = mpsc::channel(8);
        let hosts = crate::host::Hosts::with_options(
            Vec::new(),
            events,
            crate::host::HostsOptions::default(),
        );
        let host = HostName::new("box").unwrap();
        let machine = Machine::default();
        machine.places.limits(Some(&host), 1, 1);
        let head_of = |n: u32| {
            format!("{n}")
                .repeat(40)
                .chars()
                .take(40)
                .collect::<String>()
        };
        let order = |n: u32| {
            let item = ItemId::new(format!("acme-api-{n}")).unwrap();
            quick_read::QuickReadOrder::new(
                item,
                RepoName::new("acme/api").unwrap(),
                n,
                head_of(n),
                "main".to_owned(),
                host.clone(),
                shipped(PromptStep::QuickRead),
                &Bounds::capped(LadderStep::C1Medium, LadderStep::C4High),
            )
        };
        let wanted: BTreeSet<(ItemId, String)> = [482, 483]
            .into_iter()
            .map(|n| (ItemId::new(format!("acme-api-{n}")).unwrap(), head_of(n)))
            .collect();
        let start = ExecutorStart {
            workers: watch::channel(Vec::new()).1,
            tunnels: watch::channel(BTreeSet::new()).1,
            setups: watch::channel(SetupBook::default()).1,
            raters: RaterBook::default(),
            write_guard: false,
            repos: watch::channel(BTreeSet::new()).1,
            room_holds: watch::channel(BTreeSet::new()).1,
            qa_servers: watch::channel(BTreeSet::new()).1,
            starts: watch::channel(BTreeSet::new()).1,
            quick_reads: watch::channel(wanted).1,
            change_reads: watch::channel(BTreeSet::new()).1,
            machines: watch::channel(MachineFacts::default()).1,
            deep_reviews: watch::channel(BTreeSet::new()).1,
        };
        let (results, mut heard) = crate::stdio::HeardWaits::new();
        let (commands, received) = mpsc::unbounded_channel();
        let executor = tokio::spawn(run(
            github,
            hosts.tokens(),
            machine,
            start,
            results,
            received,
        ));
        for n in [482, 482, 483, 482] {
            commands
                .send(WorkCommand::QuickRead(Box::new(order(n))))
                .unwrap();
        }

        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        let asked = |fake: &testkit::github::FakeGithub| -> Vec<u64> {
            fake.requests()
                .iter()
                .filter_map(|request| request.body.as_ref())
                .filter(|body| body["operationName"] == "ReviewPrInput")
                .filter_map(|body| body["variables"]["number"].as_u64())
                .collect()
        };
        // The fake records a delayed request as it answers it.
        assert!(!asked(&fake).contains(&483), "483 waits for the place");
        let (waits, _) = heard.heard();
        assert!(
            waits.contains(&(
                ItemId::new("acme-api-483").unwrap(),
                Some(crate::domain::StartWait::CallPlace)
            )),
            "{waits:?}"
        );

        let mut outcomes = Vec::new();
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while outcomes.len() < 2 {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                outcomes.extend(heard.heard().1);
            }
        })
        .await
        .expect("both reads end");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        outcomes.extend(heard.heard().1);
        let read: Vec<&ItemId> = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                WorkOutcome::QuickRead { item, .. } => Some(item),
                _ => None,
            })
            .collect();
        assert_eq!(read.len(), 2, "one outcome each: {outcomes:?}");
        assert_eq!(asked(&fake), [482, 483], "the repeats ran nothing");
        executor.abort();
    }

    /// Task 9 fix round 1: a PR ref's delete that came while a read of its item ran goes once
    /// no read of that item runs, and only then: the read's fetch would write the ref again.
    #[test]
    fn a_ref_delete_waits_for_the_items_read() {
        let repo = RepoName::new("acme/api").unwrap();
        let mut drops = vec![
            (item("acme-api-482"), repo.clone(), 482),
            (item("acme-api-483"), repo.clone(), 483),
        ];
        let mut tasks: JoinSet<()> = JoinSet::new();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let id = runtime.block_on(async { tasks.spawn(async {}).id() });
        let reading = HashMap::from([(id, read_of(&"b".repeat(40)))]);

        let none = HashMap::new();
        assert_eq!(
            drops_now(&mut drops, &item("acme-api-482"), (&reading, &none)),
            []
        );
        assert_eq!(drops.len(), 2);
        // Task 17b: a deep review's fetch writes the same ref, so it holds the delete too.
        assert_eq!(
            drops_now(&mut drops, &item("acme-api-482"), (&none, &reading)),
            []
        );
        assert_eq!(drops.len(), 2);
        assert_eq!(
            drops_now(&mut drops, &item("acme-api-482"), (&none, &none)),
            [(repo.clone(), 482)]
        );
        assert_eq!(drops, [(item("acme-api-483"), repo, 483)]);
    }

    /// Final review I5: a stop that ends with no result lands as a stop that failed, never as a
    /// start that failed (which would keep a healthy Worker `failed`).
    #[test]
    fn a_lost_stop_is_a_stop_failed() {
        let lost = Starting::Stop {
            item: item("acme-demo-1"),
            id: "j1".to_owned(),
            then: None,
        }
        .lost();
        assert!(
            matches!(
                &lost,
                WorkOutcome::Worker {
                    event: WorkerEvent::StopFailed { id, then: None, .. },
                    ..
                } if id == "j1"
            ),
            "{lost:?}"
        );
        assert!(matches!(
            Starting::Start(item("acme-demo-1")).lost(),
            WorkOutcome::Worker {
                event: WorkerEvent::StartFailed { .. },
                ..
            }
        ));
    }

    fn machine(name: &str, up: bool) -> crate::domain::Machine {
        crate::domain::Machine {
            name: HostName::new(name).unwrap(),
            agents_at_once: 1,
            up,
            ticked: true,
            account: crate::domain::AccountFit::Same,
            low: None,
        }
    }

    fn clone_on(host: &str) -> crate::domain::CloneCandidate {
        crate::domain::CloneCandidate {
            repo: RepoName::new("acme/api").unwrap(),
            folder: "api".to_owned(),
            host: HostName::new(host).unwrap(),
        }
    }

    fn api() -> RepoName {
        RepoName::new("acme/api").unwrap()
    }

    /// Task 17b: a deep review's machine is the rules' own pick, the first machine of the Tie
    /// that is up and holds the clone: a first machine that is down is passed over.
    #[test]
    fn a_deep_review_picks_the_tied_machine_that_is_up() {
        let facts = MachineFacts::new(
            vec![machine("desk", false), machine("box", true)],
            vec![clone_on("desk"), clone_on("box")],
        );

        assert_eq!(
            facts.tied_clone(&api(), &MachineTie::All),
            Some(HostName::new("box").unwrap())
        );
    }

    /// Task 17b: with no machine of the Tie up, the deep review waits for one and takes it once
    /// the actor tells it.
    #[tokio::test(start_paused = true)]
    async fn a_deep_review_waits_for_a_machine_the_actor_tells_later() {
        let (tell, mut facts) = watch::channel(MachineFacts::default());
        let until = tokio::time::Instant::now() + MACHINE_WAIT;
        let told = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            tell.send_replace(MachineFacts::new(
                vec![machine("box", true)],
                vec![clone_on("box")],
            ));
            tell
        });

        let picked = tied_machine(&mut facts, &api(), &MachineTie::All, until).await;

        assert_eq!(picked, Picked::Host(HostName::new("box").unwrap()));
        drop(told.await.unwrap());
    }

    /// Task 17b fix round 1: a wait for a machine ends at its deadline with a reason, so the deep
    /// review fails and is never left running.
    #[tokio::test(start_paused = true)]
    async fn a_deep_review_stops_waiting_for_a_machine_at_its_deadline() {
        let (_tell, mut facts) = watch::channel(MachineFacts::default());
        let until = tokio::time::Instant::now() + MACHINE_WAIT;

        let picked = tied_machine(&mut facts, &api(), &MachineTie::All, until).await;

        let Picked::Late(reason) = picked else {
            panic!("{picked:?}");
        };
        assert!(
            reason.starts_with("no machine of the Tie came up in"),
            "{reason}"
        );
        let outcome = picked_or_outcome(Picked::Late(reason.clone()), &item("acme-api-482"), "h");
        assert_eq!(
            outcome,
            Err(Box::new(WorkOutcome::DeepReviewed {
                item: item("acme-api-482"),
                head: "h".to_owned(),
                outcome: Err(reason),
            }))
        );
    }

    /// Task 17b fix round 1: the actor gone (its machines' sender dropped) ends the wait with
    /// the run stopped.
    #[tokio::test]
    async fn a_dropped_machines_sender_stops_the_deep_review() {
        let (tell, mut facts) = watch::channel(MachineFacts::default());
        drop(tell);
        let until = tokio::time::Instant::now() + MACHINE_WAIT;

        let picked = tied_machine(&mut facts, &api(), &MachineTie::All, until).await;

        assert_eq!(picked, Picked::Gone);
        assert_eq!(
            picked_or_outcome(picked, &item("acme-api-482"), "h"),
            Err(Box::new(deep_review::stopped(
                item("acme-api-482"),
                "h".to_owned()
            )))
        );
    }

    /// Task 17b fix round 1: a deep run that panics still answers, with the run stopped, so the
    /// deep review is never left running.
    #[tokio::test]
    async fn a_deep_run_that_panics_is_stopped() {
        let mut runs: JoinSet<(WorkOutcome, Vec<WorkOutcome>)> = JoinSet::new();
        let id = runs.spawn(async { panic!("a deep run broke") }).id();
        let mut running: Fetching = HashMap::from([(id, (item("acme-api-482"), "h".to_owned()))]);

        let joined = runs.join_next_with_id().await.unwrap();

        assert_eq!(
            deep_ended(joined, &mut running),
            Some((
                item("acme-api-482"),
                deep_review::stopped(item("acme-api-482"), "h".to_owned()),
                Vec::new()
            ))
        );
        assert!(running.is_empty());
    }
}
