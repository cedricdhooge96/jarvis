//! The actor: the one owner of the [`Store`] and the [`Hosts`]. It turns each request into
//! store calls, publishes the snapshot of each commit, and queues the reply and any
//! `notify`. It folds the engine's own facts (a host's, GitHub's) into the [`Live`] state:
//! each raises `rev` and publishes a snapshot without a write.
//!
//! As it starts, before the first request, it resumes every open batch and the loose group the
//! store holds (D13). It takes the docs as they arrive and runs a reader per open batch and one
//! for the loose group, and the workspace's executor beside them (`Batches`, Ruling R18): what
//! a doc or a task's result commits is `rules`', decided against the store as it is then (an
//! Item's result on the Item's group now, whichever task sent it); the actor commits it,
//! starts a new batch's reader (and the executor with the first), closes the reader of each
//! batch that ended (it finishes the GitHub writes it holds, then ends, Ruling R21; never the
//! executor: an Item's work in flight goes on), starts the loose group's
//! when loose work comes, and hands each piece of a commit's work to the task that performs it
//! (`work::reads_the_source`: a source's work to its Item's reader, `batch_view`, a request's
//! read to the loose group's; every other piece, an Item's or of no Item, to the executor; a
//! source's piece of a batch whose reader ended to the loose group's, final review I1). A panic
//! or end of the executor stops the engine with an error (`watch_the_executor`, M3). It
//! tells the readers the Items the user parked (`domain::park`) when that set changes, the loose
//! group's reader its list when that grows or shrinks (`WorkCommand::Follow`, Ruling R13), each
//! reader the issues the other groups hold (`BatchStart.elsewhere`, a `watch`, I3: an umbrella
//! whose children are there is an umbrella), and
//! the executor every followed Worker and the QA tunnels; an Add work link whose read a restart
//! lost is read again on resume. The hosts each task waits for are kept apart and shown as one
//! set. A commit's routing events go to the routing log as the store commits it
//! (`store::routing_log`), never to a snapshot or a frame. At its start, and at the first message
//! after each day, it deletes the store's unused assets ([`Store::collect_assets`]).
//! It runs the sweep (bounded resources, Task 13): at each helper connect and every
//! `domain::sweep::SWEEP_EVERY`, one at a time, `work::sweep::read` on a task of its own,
//! whose reads come back as [`EngineMessage::Swept`] and are compared with the record into
//! the live fact `Live::sweep` (the snapshot's `resources`); none under the write guard.
//!
//! It runs the installs and sign-ins from Jarvis (user-flow P5, D6, D7): `tool.install` and
//! `tool.signIn` start one on a task of its own when `tools::may_act` lets it (a ticked
//! machine, no action on the tool running), its progress comes back as
//! [`EngineMessage::ToolActed`] facts (the machine's `actions`, its tail cut and redacted by
//! `tools::ActionTail`, a sign-in's address and one-time code), `tool.code` hands a sign-in
//! that waits for one the user's code, `tool.cancel` and an untick stop its run (which ends
//! once the helper's call ended, `tool_runs`), a machine taken off the list drops it, and a run
//! that ends `done` probes the machine again (its tools and logins).
//!
//! It runs the clones and the trust writes at a connect (user-flow P5 Task 5, D11, D12): a
//! commit's `Work::CloneRepo` and `Work::TrustAtConnect` are taken out of its work and run here
//! on tasks of their own (`work::clone`; no batch needs to run), a clone's state is the live
//! fact `clone_states` (`cloning`, then gone once it landed and the machine scanned again, or
//! `failed` with git's reason, [`EngineMessage::Cloned`]); `repo.clone` is Try again. A
//! `hosts.set` that removes a machine drops it from every Tie in its commit
//! (`repo_setup::ties_without`).
//!
//! Pick from GitHub and the push right (user-flow P5 Task 6, C10, D13): `github.repos` is read
//! beside the actor (`Lookup::Repos`, `work::repos::list`: the one-account line while the
//! logins disagree, P5-C7; a limit's line as `issues.list`'s); a connect's `Work::ReadAccess`
//! is taken out of its commit's work as the clones are, read (`Lookup::Access`), and its answer
//! ([`EngineMessage::AccessRead`]) is one commit of the entry's `access`. A right still unknown
//! is read again, once, at the start and at each turn of GitHub's state back to `ok`
//! (P5-C15); one read of a repository at a time.
//!
//! It answers the gateway too (Remote Part B, Task 3): `gateway.set`, `gateway.pair` and
//! `gateway.revoke`, a device's pairing code, its sightings and the listener's reports. It
//! holds the one pending pairing in memory, draws every code, token and device id from the OS's
//! random source (the domain stays pure), and republishes the gateway's settings and devices on
//! their `watch`es after each commit that changes them. User-flow P6 (Task 6, the wire):
//! `gateway.set` also sets "pair by itself", which is no new start, and keeps each field it
//! leaves out. Task 10: a code a device sends makes a pairing ask (at most 4, named from the
//! browser by `domain::device_name_of`, memory only, ended by PAIR or DENY on
//! `gateway.answer`, its socket, its 10 minutes, a new start or `remote.off`); a join is judged
//! by `domain::tailnet` on one fresh `tailscale status` read the waiting joins share, and a
//! device that pairs by itself is a desktop `notify`. Task 9: `remote.on`, `remote.off` and `remote.check` hand their
//! Tailscale work to the [`remote`](super::remote) task and answer when its outcome comes
//! back; a turn-on commits the gateway on only once `serve` ran or Jarvis's handler was there
//! (a refusal changes nothing), a turn-off commits it off. Tailscale's facts and Jarvis's
//! serve handler are live facts (D9), read at the start while the Remote HUD is on, at each
//! request and on the 60 s tick while on. The gateway's start carries the Tailscale-only
//! channel's socket (`<data>/remote/gateway.sock`) while on with the `socket` channel; a path
//! over the system's limit gives the loopback channel and says why (D1). On that channel the
//! actor binds the socket before `serve` names it (`gateway::prepare_socket`, review I2) and
//! hands it to the gateway (`SocketHandoff`); one that cannot be made refuses the turn-on.
//!
//! The machines (user-flow P5 Task 2): `hosts.set` refuses a list that ticks a machine signed
//! in to GitHub as another account (`domain::tick_refusals`, D5), and the actor reads the
//! desktop's ssh config aliases into the live facts at its start and at each `hosts.set`
//! (`host::ssh::config_aliases`, D15); the dispatch's machines carry each one's tick and account
//! (`protocol::machines`).
//!
//! It runs on a blocking thread: a commit writes and flushes files synchronously.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use indexmap::IndexMap;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use super::remote::{Done, Judge, RemoteCommand, RemoteOutcome};
use super::tool_runs::{self, ToolRuns};
use super::{
    AskAnswer, BatchResults, Config, EngineMessage, GatewayMessage, GatewayStart, Inbound,
    JoinAnswer, JoinTicket, Paired, Published, Verdict,
};
use crate::domain::CloneCandidate;
use crate::domain::HudState;
use crate::domain::Machine;
use crate::domain::agent_hooks;
use crate::domain::allow_list::SessionPermissions;
use crate::domain::batch_view::{Focus, foci, focus_of, issues_elsewhere, loose_refs, view};
use crate::domain::clean_up::IgnoredAtChecks;
use crate::domain::design_check::{CopyFile, CopyOrigin};
use crate::domain::dispatch::{PortFacts, WindowFacts, start_bound};
use crate::domain::flow::{FlowId, OwnStep, OwnStepKind, PromptWhich, StepKey, plan_rule_for};
use crate::domain::flow_step::BuiltInStep;
use crate::domain::held_call::Grant;
use crate::domain::issue_draft;
use crate::domain::own_step;
use crate::domain::park::parked;
use crate::domain::planner::{self, StartPlan, WorkPlan};
use crate::domain::probe::{PrKey, followed_prs};
use crate::domain::prompt::{self, PromptStep};
use crate::domain::qa::{self, TunnelKey, tunnels_wanted};
use crate::domain::qa_port;
use crate::domain::relay::words_of;
use crate::domain::remote_edit::{self, RemoteChange, WhatRuns};
use crate::domain::repo_settings::{bounds_of, raises_a_bound, with_desktop_values};
use crate::domain::repo_setup::{newest_setup_docs, setup_of, ties_without};
use crate::domain::request::lost_add_work_reads;
use crate::domain::review::{self, ReviewResult, ReviewSubject};
use crate::domain::review_decisions;
use crate::domain::rules::{
    self, Begin, BoardCommit, NotResumed, Patch, Taking, Wake, Work, WorkContext, WorkOutcome,
    WorkResult,
};
use crate::domain::start_card;
use crate::domain::tailnet::{
    Channel, JoinRefusal, ServeTarget, TailnetFacts, may_pair_by_itself, may_read_for_a_join,
    parse_status,
};
use crate::domain::tools::{SignInCode, Tool, ToolAction, ToolActionKind, ToolActionState};
use crate::domain::worker::{
    FollowedWorker, Role, StartKind, WorkerName, followed_workers, resumed_tier_of, start_facts,
    tail_of, tier_of,
};
use crate::domain::{
    AskId, AssetId, Attachment, BatchId, Device, DeviceAuth, DeviceId, DeviceName, GatewaySettings,
    GithubState, HostConfig, HostKind, HostList, HostName, HostSettings, HostState, InboxDoc,
    InboxId, IssueKey, ItemId, ItemNumber, OwnStepId, PairRefusal, PairedBy, Pairing, PairingAsk,
    PairingCode, Question, QuestionId, RepoName, Source, Timestamp, Token, device_name_of, may_ask,
    pair_url, question_title, tick_refusals,
};
use crate::domain::{design, design_check, flow, flow_file, flow_history};
use crate::github::ReadError;
use crate::github::pick::{PickFilter, Previewed};
use crate::host::{HostEvent, Hosts};
use crate::protocol::{
    CloneState, ErrorCode, Event, GatewayPairResult, HostTestResult, IssueList, IssueRow, Live,
    ProtocolError, Reply, Request, ReviewRequestRow, ServeView, SnapshotFrame, SourcePreview,
    to_wire,
};
use crate::serve::ServeError;
use crate::store::{AssetMeta, Store, StoreError};
use crate::tailnet::Tailnet;
use crate::work::{
    BatchStart, CleanUpOrder, DesignCheckOrder, ExecutorStart, Looked, Lookup, MachineFacts,
    PlanReviewOrder, PurgeOrder, QaOrder, QaReadyOrder, QaRunOrder, QaServeOrder, QueuedDoc,
    RaterBook, RaterSetup, RelayOrder, ResumeOrder, Runner, SetupBook, StartOrder, StopOrder,
    WorkCommand,
    checks::{ChecksOrder, OwnCommandOrder, own_command_setup},
    deep_review::DeepReviewOrder,
    publish::{FetchOrder, PushOrder},
    quick_read::{ChangesOrder, QuickReadOrder},
    reads_the_source,
    review::ReviewOrder,
    review::{FreshOrder, OwnReviewOrder},
    shots::ShotsOrder,
};

/// Why the actor stopped without an error of its own.
#[derive(Debug)]
pub(super) enum Ended {
    /// Stdin ended or failed, and the reader says which.
    InputClosed,
    /// The engine must stop: a protocol mismatch, or the writer is gone.
    Stopped(ServeError),
}

/// What a request returns when it succeeds: its `result`, if any.
type Outcome = Result<Option<Value>, ProtocolError>;

/// The readers of the open batches and of the loose group, by their id (`b<k>`, `run`,
/// `loose`), the workspace's executor, and what starts each (Ruling R18: a reader per batch and
/// one for the loose group, each reading only its source; one executor for every Item's work
/// and every work of no Item).
pub(super) struct Batches {
    runner: Arc<dyn Runner>,
    /// The actor's own queue, held weakly: the actor must not keep its queue open, or it
    /// would wait for ever once every source (the reader, the forwarders) is gone.
    queue: mpsc::WeakSender<Inbound>,
    tasks: IndexMap<BatchId, LiveTask>,
    /// The readers of batches that closed, each finishing the GitHub writes its poll holds
    /// (Ruling R21): no work reaches them, and their source's results are stale.
    closing: Vec<LiveTask>,
    /// The executor, from the first reader's start on, for the actor's life.
    executor: Option<LiveExecutor>,
    /// `--write-guard`: no Worker's work reaches the executor ([`worker_side`]).
    write_guard: bool,
}

/// One reader: its batch (or the loose group), the task, where the actor's answers go, whether
/// its Board commit landed, and what it follows, each a `watch` the actor tells after a commit.
struct LiveTask {
    task: JoinHandle<()>,
    commands: mpsc::UnboundedSender<WorkCommand>,
    boarded: bool,
    /// Whether it resumed a boarded batch: its poll follows the PRs before its board reads.
    resumed: bool,
    parked: watch::Sender<BTreeSet<ItemId>>,
    /// The PRs the poll follows (`BatchStart.prs`): its own Items'.
    prs: watch::Sender<BTreeMap<ItemId, PrKey>>,
    /// Each repository's Setup (`BatchStart.setups`).
    setups: watch::Sender<SetupBook>,
    /// The issues of the workspace's other groups (`BatchStart.elsewhere`, I3).
    elsewhere: watch::Sender<BTreeSet<IssueKey>>,
    /// The loose group's list as the task was last told (`batch_view::loose_refs`, Ruling
    /// R13): its source when it began, then each [`WorkCommand::Follow`]. Empty for a batch.
    refs: watch::Sender<Vec<String>>,
}

/// The executor: the task, where its work goes, and what it follows (`ExecutorStart`).
struct LiveExecutor {
    /// Aborts the executor's own task (the watcher owns its `JoinHandle`).
    task: tokio::task::AbortHandle,
    /// The task that watches it end ([`watch_the_executor`]).
    watcher: JoinHandle<()>,
    commands: mpsc::UnboundedSender<WorkCommand>,
    /// The Workers the agents poll follows: every Item's of the state.
    workers: watch::Sender<Vec<FollowedWorker>>,
    /// The QA tunnels the state wants.
    tunnels: watch::Sender<BTreeSet<TunnelKey>>,
    /// Each repository's Setup.
    setups: watch::Sender<SetupBook>,
    /// The repositories open work holds (Ruling R24).
    repos: watch::Sender<BTreeSet<RepoName>>,
    /// The machines whose room holds an Item's start (bounded resources,
    /// `dispatch::room_holds`).
    room_holds: watch::Sender<BTreeSet<HostName>>,
    /// The Items whose QA server the state wants (bounded resources Task 11,
    /// `qa_port::qa_servers_wanted`).
    qa_servers: watch::Sender<BTreeSet<(ItemId, qa_port::QaKind)>>,
    /// The Items whose Worker's start the state still wants (`dispatch::starts_wanted`, final
    /// review I8): told before each start is sent, and after each commit.
    starts: watch::Sender<BTreeSet<ItemId>>,
    /// The review items and heads whose quick read the state still wants
    /// (`quick_read::reads_wanted`): told as the starts are.
    quick_reads: watch::Sender<BTreeSet<(ItemId, String)>>,
    /// The review items and heads whose change facts the state still wants read
    /// (`quick_read::changes_wanted`): told as the starts are.
    change_reads: watch::Sender<BTreeSet<(ItemId, String)>>,
    /// The machines and clones the rules read (`Actor::machines`, `Actor::clones`): told at
    /// each snapshot, so a deep review waits for a machine of its Tie as the rules see it.
    machines: watch::Sender<MachineFacts>,
    /// The review items and heads whose deep review the state still wants
    /// (`deep_review::wanted`): told as the quick reads are.
    deep_reviews: watch::Sender<BTreeSet<(ItemId, String)>>,
}

/// What a new reader follows from the start, each the `watch` the actor tells.
struct Following {
    parked: watch::Sender<BTreeSet<ItemId>>,
    prs: watch::Sender<BTreeMap<ItemId, PrKey>>,
    setups: watch::Sender<SetupBook>,
    elsewhere: watch::Sender<BTreeSet<IssueKey>>,
}

/// The kind of a tool action's state, for the log: never a failure's reason (a line of the
/// program's output, which may hold a sign-in address or a one-time code).
fn ended_kind(state: &ToolActionState) -> &'static str {
    match state {
        ToolActionState::Running => "running",
        ToolActionState::WaitsForCode => "waits_for_code",
        ToolActionState::Done => "done",
        ToolActionState::Failed { .. } => "failed",
    }
}

/// What the HUD shows of `facts`' room ([`crate::protocol::room_view`]): a read that changes
/// none of it publishes nothing.
fn shown_room(facts: &crate::host::HostFacts) -> Option<crate::protocol::RoomView> {
    facts.room.as_ref().map(crate::protocol::room_view)
}

/// Which floor holds new work on the machine of `facts` (`room::low`'s kind), if one does.
fn room_hold(facts: &crate::host::HostFacts) -> Option<crate::domain::StartWait> {
    crate::domain::room::low(facts.room.as_ref()?).map(|low| low.wait())
}

/// `value` into `sender` when it differs from what it holds.
fn tell_if_changed<T: PartialEq>(sender: &watch::Sender<T>, value: T) {
    sender.send_if_modified(|was| {
        let changed = *was != value;
        if changed {
            *was = value;
        }
        changed
    });
}

impl Batches {
    pub(super) fn new(
        runner: Arc<dyn Runner>,
        queue: mpsc::WeakSender<Inbound>,
        write_guard: bool,
    ) -> Self {
        Self {
            runner,
            queue,
            tasks: IndexMap::new(),
            closing: Vec::new(),
            executor: None,
            write_guard,
        }
    }

    /// Starts the reader `start` begins, ending one of the same id before it, and the executor
    /// first when none runs yet (with what `store` holds). The actor's blocking thread runs
    /// inside the runtime, so each task is spawned on it. With every source gone the actor is
    /// ending, and no task starts.
    fn begin(&mut self, start: BatchStart, following: Following, store: &Store) {
        let batch = start.begin.batch.clone();
        self.end(&batch);
        let Some(queue) = self.queue.upgrade() else {
            tracing::warn!(%batch, "the actor is ending: the batch's task does not start");
            return;
        };
        if self.executor.is_none() {
            self.begin_executor(store, BatchResults(queue.clone()));
        }
        let (commands, received) = mpsc::unbounded_channel();
        let resumed = start.begin.resumed;
        let refs = match (&start.begin.scope, batch.is_loose()) {
            (Source::List { refs }, true) => refs.clone(),
            _ => Vec::new(),
        };
        let task = self.runner.start(start, BatchResults(queue), received);
        self.tasks.insert(
            batch,
            LiveTask {
                task: tokio::spawn(task),
                commands,
                boarded: false,
                resumed,
                parked: following.parked,
                prs: following.prs,
                setups: following.setups,
                elsewhere: following.elsewhere,
                refs: watch::Sender::new(refs),
            },
        );
    }

    /// Starts the executor, handed what `store` holds now.
    fn begin_executor(&mut self, store: &Store, results: BatchResults) {
        let (workers, following) = watch::channel(self.followed(store.state()));
        let (tunnelling, tunnels) = watch::channel(self.tunnels(store));
        let (setting_up, setups) = watch::channel(setup_book(store));
        let (holding, repos) = watch::channel(repos_in_use(store.state()));
        let (holding_room, room_holds) =
            watch::channel(crate::domain::dispatch::room_holds(store.state()));
        let (serving_qa, qa_servers) = watch::channel(self.qa_servers(store.state()));
        let (wanting, starts) =
            watch::channel(crate::domain::dispatch::starts_wanted(store.state()));
        let (wanting_reads, quick_reads) = watch::channel(crate::domain::quick_read::reads_wanted(
            store.state(),
            store.inbox(),
            &store.now(),
        ));
        let (wanting_changes, change_reads) =
            watch::channel(crate::domain::quick_read::changes_wanted(store.state()));
        // The actor tells the machines at its next snapshot: a deep review waits for them.
        let (telling_machines, machines) = watch::channel(MachineFacts::default());
        let (wanting_deep, deep_reviews) =
            watch::channel(crate::domain::deep_review::wanted(store.state()));
        let (commands, received) = mpsc::unbounded_channel();
        let task = self.runner.executor(
            ExecutorStart {
                workers: following,
                tunnels,
                setups,
                raters: rater_book(store),
                write_guard: self.write_guard,
                repos,
                room_holds,
                qa_servers,
                starts,
                quick_reads,
                change_reads,
                machines,
                deep_reviews,
            },
            results.clone(),
            received,
        );
        tracing::info!("the workspace's executor starts");
        let task = tokio::spawn(task);
        let abort = task.abort_handle();
        let watcher = tokio::spawn(watch_the_executor(task, results));
        self.executor = Some(LiveExecutor {
            task: abort,
            watcher,
            commands,
            workers,
            tunnels: tunnelling,
            setups: setting_up,
            repos: holding,
            room_holds: holding_room,
            qa_servers: serving_qa,
            starts: wanting,
            quick_reads: wanting_reads,
            change_reads: wanting_changes,
            machines: telling_machines,
            deep_reviews: wanting_deep,
        });
    }

    /// The QA servers of `state` the engine keeps, each Item's and each deep review's
    /// (`qa_port::qa_servers_wanted`);
    /// none under the write guard, where none starts.
    fn qa_servers(&self, state: &HudState) -> BTreeSet<(ItemId, qa_port::QaKind)> {
        if self.write_guard {
            BTreeSet::new()
        } else {
            crate::domain::qa_port::qa_servers_wanted(state)
        }
    }

    /// The Workers of `state` the executor's agents poll follows: every Item's; none under the
    /// write guard (Ruling 3B-P7: no app Worker exists under it, none starts and none is
    /// adopted, so no `agents` call reaches a host).
    fn followed(&self, state: &HudState) -> Vec<FollowedWorker> {
        if self.write_guard {
            Vec::new()
        } else {
            followed_workers(state)
        }
    }

    /// The PRs of `state` the reader `batch` follows: its own Items'.
    fn prs(state: &HudState, batch: &BatchId) -> BTreeMap<ItemId, PrKey> {
        followed_prs(&view(state, &Focus::of_task(batch)))
    }

    /// The QA tunnels `store` wants (a tunnel is a host's and a port's, of no one batch: the
    /// executor holds them all); none under the write guard, where no Worker runs.
    fn tunnels(&self, store: &Store) -> BTreeSet<TunnelKey> {
        if self.write_guard {
            BTreeSet::new()
        } else {
            tunnels_wanted(store.state(), store.inbox(), store.hosts())
        }
    }

    /// Tells each reader the PRs and the Setups `store` has for it, when that changed a set,
    /// and the loose group's reader its list when that changed (an Add work link read, a batch
    /// closed: Ruling R13, it follows them with no restart); and the executor every Worker, the
    /// QA tunnels and the Setups.
    fn follow(&self, store: &Store) {
        let state = store.state();
        let setups = setup_book(store);
        for (batch, live) in &self.tasks {
            if batch.is_loose() {
                let refs = loose_refs(state);
                if *live.refs.borrow() != refs {
                    live.refs.send_replace(refs.clone());
                    let _ = live
                        .commands
                        .send(WorkCommand::Follow(Source::List { refs }));
                }
            }
            // The PRs under the write guard as well: their reads are reads (Plan 3A).
            tell_if_changed(&live.prs, Self::prs(state, batch));
            // Each repository's Setup too: a confirmed card or a `repoSetup` doc changes what
            // the next rating reads.
            tell_if_changed(&live.setups, setups.clone());
            // The other groups' issues: an umbrella whose children are there (I3).
            tell_if_changed(
                &live.elsewhere,
                issues_elsewhere(state, &Focus::of_task(batch)),
            );
        }
        if let Some(executor) = &self.executor {
            tell_if_changed(&executor.workers, self.followed(state));
            tell_if_changed(&executor.setups, setups);
            tell_if_changed(&executor.tunnels, self.tunnels(store));
            tell_if_changed(&executor.repos, repos_in_use(state));
            tell_if_changed(
                &executor.room_holds,
                crate::domain::dispatch::room_holds(state),
            );
            tell_if_changed(&executor.qa_servers, self.qa_servers(state));
            tell_if_changed(
                &executor.starts,
                crate::domain::dispatch::starts_wanted(state),
            );
            tell_wanted_reads(executor, store);
        }
    }

    /// Tells each reader the Items the user parked now, when that changed the set it was last
    /// told of (issue #14): the start step reads `BatchStart.parked`, and the rating queue gets
    /// [`WorkCommand::Parked`].
    fn park(&self, parked: &BTreeSet<ItemId>) {
        for live in self.tasks.values() {
            if *live.parked.borrow() == *parked {
                continue;
            }
            live.parked.send_replace(parked.clone());
            let _ = live.commands.send(WorkCommand::Parked(parked.clone()));
        }
    }

    /// Whether `batch` has a reader.
    fn is_live(&self, batch: &BatchId) -> bool {
        self.tasks.contains_key(batch)
    }

    /// Whether the task that sends as `batch` runs: a reader, or the executor.
    fn runs(&self, batch: &BatchId) -> bool {
        self.is_live(batch) || (batch.is_workspace() && self.executor.is_some())
    }

    /// Whether the reader `batch`'s Board commit landed; [`BoardCommit::Awaited`] with none.
    fn board_commit(&self, batch: &BatchId) -> BoardCommit {
        if self.tasks.get(batch).is_some_and(|live| live.boarded) {
            BoardCommit::Landed
        } else {
            BoardCommit::Awaited
        }
    }

    /// Notes that the Board commit of the reader `batch` landed.
    fn boarded(&mut self, batch: &BatchId) {
        if let Some(live) = self.tasks.get_mut(batch) {
            live.boarded = true;
        }
    }

    /// The task each piece of `work` goes to (Ruling R18, `work::reads_the_source`): a
    /// source's work to its Item's reader (`batch_view`: its batch's, or the loose group's for a
    /// loose Item and an Item of a batch that ended), a request's read to the loose group's;
    /// every other piece, an Item's or of no Item, to the executor ([`BatchId::workspace`]). A
    /// source's piece whose batch has no reader any more (an Item a done batch keeps: the card
    /// move of the merge that ended the batch, a later `retry` of it) goes to the loose group's
    /// reader, which finds the card through the issue's own project items (Ruling R25; final
    /// review I1): no commit's work is dropped for a reader the same commit ended. A piece no
    /// task takes is dropped.
    fn route(&self, state: &HudState, work: Vec<Work>) -> IndexMap<BatchId, Vec<Work>> {
        let mut routed: IndexMap<BatchId, Vec<Work>> = IndexMap::new();
        // User-flow P5: a clone and a trust write at connect are the actor's own work, whatever
        // commit handed them out (a resume, a scan, a landed clone): it is told them on its
        // queue, so no task drops them.
        let (connect, work): (Vec<Work>, Vec<Work>) = work.into_iter().partition(|piece| {
            matches!(
                piece,
                Work::CloneRepo { .. } | Work::TrustAtConnect { .. } | Work::ReadAccess { .. }
            )
        });
        if !connect.is_empty()
            && let Some(queue) = self.queue.upgrade()
        {
            tokio::spawn(async move {
                // An error means the actor is gone: no one is left to run them.
                let _ = queue
                    .send(Inbound::Engine(EngineMessage::ConnectWork(connect)))
                    .await;
            });
        }
        for piece in work {
            let task = if self.falls_to_loose(state, &piece) {
                Some(BatchId::loose())
            } else {
                Self::reader_of(state, &piece)
            };
            if let Some(task) = task.filter(|task| self.runs(task)) {
                routed.entry(task).or_default().push(piece);
            }
        }
        routed
    }

    /// The task `piece` belongs to (see [`Self::route`]), whether it runs or not: the
    /// executor, the loose group's reader for a request's read, else its Item's reader.
    fn reader_of(state: &HudState, piece: &Work) -> Option<BatchId> {
        if !reads_the_source(piece) {
            Some(BatchId::workspace())
        } else if matches!(piece, Work::ReadRequest { .. }) {
            Some(BatchId::loose())
        } else {
            piece
                .item()
                .and_then(|item| focus_of(state, item))
                .map(|focus| focus.task())
        }
    }

    /// Whether `piece` is a source's piece of a batch that ended (done, closed or gone) and
    /// whose reader no longer runs (see [`Self::route`]): the loose group's reader takes it. An
    /// open batch's piece never does, a batch not resumed (`NotResumed`) included.
    fn falls_to_loose(&self, state: &HudState, piece: &Work) -> bool {
        Self::reader_of(state, piece).is_some_and(|task| {
            let ended = !state
                .workspace
                .batches
                .get(&task)
                .is_some_and(crate::domain::Batch::is_live);
            !task.is_workspace() && !task.is_loose() && ended && !self.runs(&task)
        })
    }

    /// Sends `command` to the task `batch` (a reader, or the executor), if it runs, without the
    /// Worker's work [`worker_side`] keeps back: each piece it lets through goes first, with
    /// what `store` holds of its Item ([`worker_order`]): a start as a [`WorkCommand::Start`], a
    /// stop as a [`WorkCommand::Stop`], a resume as a [`WorkCommand::Resume`]. A task that
    /// ended by itself has no one to read it, which changes nothing.
    fn tell_one(&self, batch: &BatchId, command: WorkCommand, store: &Store) {
        let (command, worker_work) = match command {
            WorkCommand::Applied(work) => {
                let (work, worker_work) = worker_side(work, self.write_guard);
                (WorkCommand::Applied(work), worker_work)
            }
            WorkCommand::Work(work) => {
                let (work, worker_work) = worker_side(work, self.write_guard);
                (WorkCommand::Work(work), worker_work)
            }
            other => (other, Vec::new()),
        };
        let commands = if batch.is_workspace() {
            // The starts the state wants, before any start it sends (final review I8): a commit
            // that handed one out may not have told them yet.
            if let Some(executor) = &self.executor {
                tell_if_changed(
                    &executor.starts,
                    crate::domain::dispatch::starts_wanted(store.state()),
                );
                tell_wanted_reads(executor, store);
            }
            self.executor.as_ref().map(|executor| &executor.commands)
        } else {
            self.tasks.get(batch).map(|live| &live.commands)
        };
        if let Some(commands) = commands {
            for work in worker_work {
                if let Some(order) = worker_order(store, work, self.write_guard) {
                    let _ = commands.send(order);
                }
            }
            let _ = commands.send(command);
        }
    }

    /// Starts the executor when `work` holds a Setup read and none runs yet: a connect with no
    /// batch (the first launch, P5-C10) reads its Setup at once, and only the executor reads it.
    fn executor_for(&mut self, work: &[Work], store: &Store) {
        if self.executor.is_some()
            || !work
                .iter()
                .any(|piece| matches!(piece, Work::ReadSetup { .. }))
        {
            return;
        }
        if let Some(queue) = self.queue.upgrade() {
            self.begin_executor(store, BatchResults(queue));
        }
    }

    /// Hands `work`, a commit's, to the tasks it belongs to ([`Self::route`]) as
    /// [`WorkCommand::Work`].
    fn tell_work(&mut self, work: Vec<Work>, store: &Store) {
        self.executor_for(&work, store);
        for (batch, work) in self.route(store.state(), work) {
            self.tell_one(&batch, WorkCommand::Work(work), store);
        }
    }

    /// [`Self::tell_work`], every reader told, with none too: a taken doc settles each reader
    /// again, as its plan may have changed (`settled` commits nothing when nothing did).
    fn tell_each(&mut self, work: Vec<Work>, store: &Store) {
        self.executor_for(&work, store);
        let mut routed = self.route(store.state(), work);
        for batch in self.tasks.keys() {
            let work = routed.shift_remove(batch).unwrap_or_default();
            self.tell_one(batch, WorkCommand::Work(work), store);
        }
        for (batch, work) in routed {
            self.tell_one(&batch, WorkCommand::Work(work), store);
        }
    }

    /// Sends `command` (not work) to every reader and the executor.
    fn tell_all(&self, command: &WorkCommand, store: &Store) {
        for batch in self.tasks.keys() {
            self.tell_one(batch, command.clone(), store);
        }
        if self.executor.is_some() {
            self.tell_one(&BatchId::workspace(), command.clone(), store);
        }
    }

    /// Aborts the reader `batch`, if any; its source's results, if any still come, are stale.
    fn end(&mut self, batch: &BatchId) {
        if let Some(live) = self.tasks.shift_remove(batch) {
            live.task.abort();
        }
    }

    /// Ends the reader of each batch `state` holds as ended (done, closed or gone): its
    /// source's results are stale. A reader whose poll runs (its Board commit landed, or it
    /// resumed a boarded batch) is told [`WorkCommand::Close`] and finishes the GitHub writes
    /// its poll holds before it ends (Ruling R21); any other is aborted, as it holds none. The
    /// loose group's reader stays, and the executor goes on with every Item's work in flight
    /// (Ruling R18).
    fn reap(&mut self, state: &HudState) -> bool {
        self.closing.retain(|live| !live.task.is_finished());
        let ended: Vec<BatchId> = self
            .tasks
            .keys()
            .filter(|batch| !batch.is_loose())
            .filter(|batch| {
                !state
                    .workspace
                    .batches
                    .get(*batch)
                    .is_some_and(crate::domain::Batch::is_live)
            })
            .cloned()
            .collect();
        for batch in &ended {
            let Some(live) = self.tasks.shift_remove(batch) else {
                continue;
            };
            if live.boarded || live.resumed {
                tracing::info!(%batch, "the batch ended: its reader finishes its writes");
                let _ = live.commands.send(WorkCommand::Close);
                self.closing.push(live);
            } else {
                tracing::info!(%batch, "the batch ended: its reader stops");
                live.task.abort();
            }
        }
        !ended.is_empty()
    }
}

impl Drop for Batches {
    /// A served engine that stops takes its tasks' I/O with it.
    fn drop(&mut self) {
        for live in self.tasks.values().chain(&self.closing) {
            live.task.abort();
        }
        if let Some(executor) = &self.executor {
            executor.watcher.abort();
            executor.task.abort();
        }
    }
}

/// Watches the executor `task` until it ends (final review M3): an abort is the engine's own
/// stop and says nothing; a panic, or its loop's end while the engine serves, is logged and told
/// the actor ([`BatchResults::executor_ended`]), which stops the engine with an error.
async fn watch_the_executor(task: JoinHandle<()>, results: BatchResults) {
    let why = match task.await {
        Ok(()) => "its loop ended".to_owned(),
        Err(error) if error.is_cancelled() => return,
        Err(error) => {
            let panic = error.into_panic();
            panic
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .map_or_else(
                    || "it panicked".to_owned(),
                    |text| format!("it panicked: {text}"),
                )
        }
    };
    tracing::error!(why, "the workspace's executor ended");
    let _ = results.executor_ended(why).await;
}

/// The repositories an open batch or the loose group holds an Item of that has not ended
/// (Ruling R24): a dev server of none of them stops.
fn repos_in_use(state: &HudState) -> BTreeSet<RepoName> {
    state
        .items
        .values()
        .filter(|item| {
            !matches!(
                item.class,
                crate::domain::Class::Done | crate::domain::Class::Skipped
            )
        })
        .filter(|item| crate::domain::batch_view::focus_of_item(state, item).is_some())
        .filter_map(crate::domain::Item::repo_name)
        .collect()
}

/// What each repository's ratings read of `store` (`work::RaterBook`): step 2 of each
/// repository's flows (user-flow P4, D2), its rater within the repository's floor and ceiling
/// (issue #108), for the repositories with a taken `flows` doc or a connected one, and My
/// defaults' step 2 within My defaults' bounds for the others.
fn rater_book(store: &Store) -> RaterBook {
    let (state, inbox) = (store.state(), store.inbox());
    let other = RaterSetup::of_flow(
        &flow::flow_of(state, inbox, "", &FlowId::feature()),
        &bounds_of(inbox, ""),
    );
    let mut repos = flow_repos(store);
    repos.extend(state.repos.keys().cloned());
    let by_repo = repos
        .into_iter()
        .map(|repo| {
            let feature = flow::flow_of(state, inbox, repo.as_str(), &FlowId::feature());
            let setup = RaterSetup::of_flow(&feature, &bounds_of(inbox, repo.as_str()));
            (repo, setup)
        })
        .collect();
    RaterBook { by_repo, other }
}

/// The repositories a taken `flows` doc names.
fn flow_repos(store: &Store) -> BTreeSet<RepoName> {
    store
        .inbox()
        .values()
        .filter(|doc| doc.done_at().is_some())
        .filter_map(|doc| match doc {
            InboxDoc::Flows { repo, .. } => RepoName::new(repo.as_str()).ok(),
            _ => None,
        })
        .collect()
}

/// The repositories whose flows the work side reads apart: every one the Setup book names and
/// every one a taken `flows` doc names.
fn repos_with_flows(
    store: &Store,
    setups: &BTreeMap<RepoName, crate::domain::repo_setup::ResolvedSetup>,
) -> BTreeSet<RepoName> {
    setups.keys().cloned().chain(flow_repos(store)).collect()
}

/// Each repository's Setup in `store` (`work::SetupBook`): every
/// connected repository and every one a taken `repoSetup` doc names.
/// What the sweep reads besides the machines (bounded resources, Task 13): each repository
/// with a setup, with the ports its setup names (each dev server's port and Worker ports, the
/// fixed QA port, which `qa_ports` names again, so a port's kind shows), and each repository
/// a record of `state` names whose clean up has not landed (its worktrees are listed too, fix
/// round 1, I2).
fn sweep_targets(book: &SetupBook, state: &HudState) -> crate::work::sweep::SweepTargets {
    let ports = book
        .by_repo
        .iter()
        .map(|(repo, setup)| {
            let mut ports: BTreeSet<u16> = setup
                .dev_servers()
                .iter()
                .flat_map(|at| std::iter::once(at.server.port).chain(at.server.worker_range()))
                .collect();
            ports.extend(setup.qa_port.value);
            (repo.clone(), ports)
        })
        .collect();
    let recorded = state
        .session_logs
        .iter()
        .filter(|record| record.cleaned_at.is_none())
        .map(|record| record.repo.clone())
        .collect();
    let qa_ports = book
        .by_repo
        .values()
        .filter_map(|setup| setup.qa_port.value)
        .collect();
    crate::work::sweep::SweepTargets {
        ports,
        recorded,
        qa_ports,
    }
}

fn setup_book(store: &Store) -> SetupBook {
    let (state, inbox) = (store.state(), store.inbox());
    let repos: BTreeSet<RepoName> = state
        .repos
        .keys()
        .cloned()
        .chain(newest_setup_docs(inbox).into_keys())
        .collect();
    let by_repo = repos
        .into_iter()
        .map(|repo| {
            let setup = setup_of(state, inbox, repo.as_str());
            (repo, setup)
        })
        .collect();
    let flows = repos_with_flows(store, &by_repo)
        .into_iter()
        .map(|repo| {
            let every = flow::every_flow(state, inbox, Some(&repo));
            (repo, every)
        })
        .collect();
    SetupBook {
        by_repo,
        flows,
        other_flows: flow::every_flow(state, inbox, None),
        item_flows: flow::item_flows(state, inbox),
        paused: state.workspace.paused.is_some(),
    }
}

/// `work` without the Worker's work ([`Work::runs_a_worker`]), and that work (a start, a
/// stop, a resume, the design check) to hand the Run apart. Under the write guard the work
/// it holds ([`Work::held_by_the_guard`]: all of the Worker's but the design check, a read-only
/// `-p` call, 3B-U2; and the trust write) is refused, each piece logged at `warn!` (Ruling
/// 3B-P7: no rule hands it there, so a refusal is a rule bug; no `--bg`, `stop` or `--resume`
/// call and no `.claude.json` write reaches a host), and none is handed.
fn worker_side(work: Vec<Work>, write_guard: bool) -> (Vec<Work>, Vec<Work>) {
    let mut kept = Vec::new();
    let mut handed = Vec::new();
    for work in work {
        if write_guard && work.held_by_the_guard() {
            tracing::warn!(?work, "a rule handed a Worker's work under the write guard");
        } else if !work.runs_a_worker() {
            kept.push(work);
        } else {
            handed.push(work);
        }
    }
    (kept, handed)
}

/// The fetch of a PR's base before its conflict round ([`Work::FetchBase`], P1 Task 11): its
/// repository names the clone's host; none for any other work.
fn fetch_command(store: &Store, work: Work) -> Option<WorkCommand> {
    let Work::FetchBase {
        item,
        repo,
        base,
        head,
    } = work
    else {
        return None;
    };
    let host = machine_of(store, &item);
    Some(WorkCommand::FetchBase(Box::new(FetchOrder {
        item,
        repo,
        base,
        head,
        host,
    })))
}

/// The push of a PR's screenshots ([`Work::PushShots`], issue #131): from the worktree of the
/// Item's Worker, on its machine; none for any other work or an Item with no Worker.
fn shots_command(store: &Store, work: Work, write_guard: bool) -> Option<WorkCommand> {
    let Work::PushShots {
        item,
        key,
        head,
        title,
        body,
        qa,
    } = work
    else {
        return None;
    };
    let it = store.state().items.get(&item)?;
    // Issue #131: the QA run's screenshots are in the asset store; a missing one is left out
    // (its marker stays a plain line).
    let qa = qa
        .into_iter()
        .filter_map(|shot| match store.get_asset(&shot.asset) {
            Ok((_, bytes)) => Some((shot.file, bytes)),
            Err(error) => {
                tracing::warn!(asset = %shot.asset, %error, "a QA screenshot was not read");
                None
            }
        })
        .collect();
    Some(WorkCommand::PushShots(Box::new(ShotsOrder {
        repo: key.repo.clone(),
        name: WorkerName::of_item(it)?,
        host: it.machine().cloned(),
        item,
        key,
        head,
        title,
        body,
        qa,
        write_guard,
    })))
}

/// The machine Item `item`'s work runs on (`Item::machine`, P3 Task 7): every order of a later
/// step of the Item names it, so the step runs where its start ran. None: the first machine
/// that holds the clone.
fn machine_of(store: &Store, item: &ItemId) -> Option<HostName> {
    store.state().items.get(item)?.machine().cloned()
}

/// The push of Item `item`'s Worker's branch at `sha` (P1 Tasks 10 and 11): its repository and
/// Worker's name from the store; none for an Item gone or with no Worker name.
fn push_order(
    store: &Store,
    item: ItemId,
    sha: String,
    (expect, onto): (Option<String>, String),
    write_guard: bool,
) -> Option<PushOrder> {
    let it = store.state().items.get(&item)?;
    // Issue #88: the PR body follows the Setup's template, read at the pushed commit.
    let template = setup_of(store.state(), store.inbox(), it.repo.as_str())
        .pr_template
        .value
        .filter(|path| !path.trim().is_empty());
    Some(PushOrder {
        template,
        repo: it.repo_name()?,
        host: it.machine().cloned(),
        name: WorkerName::of_item(it)?,
        item,
        sha,
        expect,
        onto,
        write_guard,
    })
}

/// The order of a [`Work::CleanUp`]: the Item's repository, every session row of the worktree
/// (the record's ids and the live Worker's, `clean_up::session_ids`), the record's stage folders
/// it removes (`clean_up::stages_of`, bounded resources Ruling R1), the Setup's files to copy
/// and the agent's ignored files at the last checks run, of this worktree only (R46); none
/// for other work or an Item with no repository.
fn clean_up_order(store: &Store, work: Work) -> Option<WorkCommand> {
    let Work::CleanUp {
        item,
        name,
        id,
        base,
        force,
    } = work
    else {
        return None;
    };
    let ids = crate::domain::clean_up::session_ids(store.state(), &item, &name, id.as_deref());
    let it = store.state().items.get(&item);
    let repo = it.and_then(crate::domain::Item::repo_name)?;
    let ignored = it.and_then(|it| {
        IgnoredAtChecks::agents_of(it.checked_ignored.as_ref(), &name).map(<[_]>::to_vec)
    });
    let setup = setup_of(store.state(), store.inbox(), repo.as_str());
    let host = it.and_then(|it| it.machine().cloned());
    let ask = crate::domain::clean_up::asks_every_time(store.state(), store.inbox(), &item);
    let branch = crate::domain::clean_up::branch_of(it, &name);
    let stages = crate::domain::clean_up::stages_of(store.state(), &item, &name);
    Some(WorkCommand::CleanUp(Box::new(CleanUpOrder {
        host,
        item,
        repo,
        name,
        branch,
        ids,
        stages,
        base,
        force,
        ask,
        files_to_copy: setup.files_to_copy.value,
        ignored,
    })))
}

/// The command that hands the Worker's `work` to the Run, with what `store` holds of its
/// Item; none (logged) when the state holds no such Item, or no Worker to resume.
fn worker_order(store: &Store, work: Work, write_guard: bool) -> Option<WorkCommand> {
    let order = match work {
        Work::Dispatch {
            item,
            port,
            stored,
            orphan,
            kind,
        } => start_order(store, &item, port, stored, orphan, kind)
            .map(|order| WorkCommand::Start(Box::new(order))),
        Work::Stop { item, id, then } => {
            stop_order(store, &item, id, then).map(|order| WorkCommand::Stop(Box::new(order)))
        }
        clean @ Work::CleanUp { .. } => clean_up_order(store, clean),
        // The record names the repository: the Item may be gone 14 days on.
        purge @ Work::PurgeLog { .. } => PurgeOrder::of(purge)
            .map(Box::new)
            .map(WorkCommand::PurgeLog),
        Work::Resume {
            item,
            session_id,
            text,
            since,
            rule,
            docs,
            orphan,
        } => resume_order(store, &item, session_id, text, since, rule, &docs, orphan)
            .map(|order| WorkCommand::Resume(Box::new(order))),
        Work::Relay {
            item,
            question,
            inbox,
            decision,
        } => store.state().items.contains_key(&item).then(|| {
            WorkCommand::Relay(Box::new(RelayOrder {
                worker: followed_workers(store.state())
                    .into_iter()
                    .find(|worker| worker.item == item),
                item,
                inbox,
                question,
                decision,
            }))
        }),
        qa @ (Work::Qa { .. }
        | Work::ServeQa { .. }
        | Work::StopQa { .. }
        | Work::RunQa { .. }
        | Work::RunDeepQa { .. }
        | Work::CheckQaReady { .. }) => qa_command(store, qa),
        Work::RunChecks { item, sha, .. } => {
            checks_order(store, &item, sha).map(|order| WorkCommand::Checks(Box::new(order)))
        }
        Work::RunReview {
            item, sha, known, ..
        } => {
            review_order(store, &item, sha, known).map(|order| WorkCommand::Review(Box::new(order)))
        }
        Work::RunOwnCommand { item, step, sha } => own_command_order(store, &item, step, sha)
            .map(|order| WorkCommand::OwnCommand(Box::new(order))),
        Work::RunOwnReview { item, step, sha } => own_review_order(store, &item, step, sha)
            .map(|order| WorkCommand::OwnReview(Box::new(order))),
        Work::AskFreshAgent { item, step, sha } => fresh_order(store, &item, step, sha)
            .map(|order| WorkCommand::FreshAgent(Box::new(order))),
        Work::Push {
            item,
            sha,
            expect,
            onto,
        } => push_order(store, item, sha, (expect, onto), write_guard)
            .map(|order| WorkCommand::Push(Box::new(order))),
        fetch @ Work::FetchBase { .. } => fetch_command(store, fetch),
        shots @ Work::PushShots { .. } => shots_command(store, shots, write_guard),
        Work::DesignCheck { item, key, head } => design_check_order(store, &item, key.number, head)
            .map(|order| WorkCommand::DesignCheck(Box::new(order))),
        // Whatever the Worker's state: a `done` or `failed` Worker's delivery read runs too.
        Work::Tail { item } => tail_of(store.state(), &item).map(WorkCommand::Tail),
        Work::ReviewPlan { item, round } => {
            let order = plan_review_order(store, &item, round);
            if order.is_none() {
                // A plan gone, approved, or past that round since the rule handed the review.
                tracing::warn!(%item, round, "a plan review names no plan waiting for that round");
            }
            order.map(|order| WorkCommand::PlanReview(Box::new(order)))
        }
        desk @ (Work::QuickRead { .. } | Work::ReadChanges { .. } | Work::DeepReview { .. }) => {
            review_desk_order(store, desk)
        }
        other => {
            tracing::warn!(?other, "no Worker's work: not handed to the Worker side");
            None
        }
    };
    if order.is_none() {
        tracing::warn!("a Worker's work names no Item or Worker the store holds: dropped");
    }
    order
}

/// The command of the Review desk's work `work` (a quick read, a change facts read, a deep
/// review) with what `store` holds of its review item; none for other work or an item gone.
fn review_desk_order(store: &Store, work: Work) -> Option<WorkCommand> {
    match work {
        Work::QuickRead { item, head, host } => quick_read_order(store, &item, head, host)
            .map(|order| WorkCommand::QuickRead(Box::new(order))),
        Work::ReadChanges { item, head } => {
            changes_order(store, &item, head).map(|order| WorkCommand::ReadChanges(Box::new(order)))
        }
        deep @ Work::DeepReview { .. } => {
            deep_review_order(store, deep).map(|order| WorkCommand::DeepReview(Box::new(order)))
        }
        _ => None,
    }
}

/// Tells `executor` the Review desk's reads and deep reviews `store` still wants: one sent
/// before its commit told them would be dropped as unwanted.
fn tell_wanted_reads(executor: &LiveExecutor, store: &Store) {
    tell_if_changed(
        &executor.quick_reads,
        crate::domain::quick_read::reads_wanted(store.state(), store.inbox(), &store.now()),
    );
    tell_if_changed(
        &executor.change_reads,
        crate::domain::quick_read::changes_wanted(store.state()),
    );
    tell_if_changed(
        &executor.deep_reviews,
        crate::domain::deep_review::wanted(store.state()),
    );
}

/// The [`QuickReadOrder`] of review item `item`'s quick read of `head` on `host`: its PR, its
/// base, step V1's settings (its flow's, else the shipped prompt) and its call within the
/// repository's bounds.
fn quick_read_order(
    store: &Store,
    item: &ItemId,
    head: String,
    host: HostName,
) -> Option<QuickReadOrder> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    let review = it.requested_review.as_ref()?;
    let step = flow::of_item(state, inbox, it)
        .settings(BuiltInStep::QuickRead)
        .cloned()
        .unwrap_or_else(|| prompt::shipped(PromptStep::QuickRead));
    Some(QuickReadOrder::new(
        item.clone(),
        it.repo_name()?,
        it.n.int()?,
        head,
        review.base.clone(),
        host,
        step,
        &bounds_of(inbox, &it.repo),
    ))
}

/// The [`DeepReviewOrder`] of a [`Work::DeepReview`]: its PR, base and title, the repository's
/// Tie (the executor picks the machine of it that holds the clone), the Feature flow's step 9
/// (the Review request flow has none), the repository's bounds and Setup; the reviewers and
/// `runs_code` as the domain decided them. None for other work or an item gone.
fn deep_review_order(store: &Store, work: Work) -> Option<DeepReviewOrder> {
    let Work::DeepReview {
        item,
        head,
        worker,
        reviewers,
        runs_code,
    } = work
    else {
        return None;
    };
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(&item)?;
    let review = it.requested_review.as_ref()?;
    let repo = it.repo_name()?;
    let setup = setup_of(state, inbox, repo.as_str());
    let step = flow::flow_of(state, inbox, &it.repo, &FlowId::feature())
        .settings(BuiltInStep::Review)
        .cloned()
        .unwrap_or_else(|| prompt::shipped(PromptStep::Review));
    Some(DeepReviewOrder {
        n: it.n.int()?,
        base: review.base.clone(),
        title: it.title.clone(),
        tie: setup.machines.value.clone(),
        bounds: bounds_of(inbox, &it.repo),
        setup,
        step,
        item,
        repo,
        head,
        worker,
        reviewers,
        runs_code,
    })
}

/// The [`ChangesOrder`] of review item `item`'s change facts read at `head`.
fn changes_order(store: &Store, item: &ItemId, head: String) -> Option<ChangesOrder> {
    let it = store.state().items.get(item)?;
    it.requested_review.as_ref()?;
    Some(ChangesOrder {
        item: item.clone(),
        repo: it.repo_name()?,
        n: it.n.int()?,
        head,
    })
}

/// The [`WorkCommand`] of a QA `work` (an Item's or a deep review's): its author, its server's
/// start or stop, its automated run, its readiness check; none for any other work, or when the
/// store no longer holds what it needs.
fn qa_command(store: &Store, work: Work) -> Option<WorkCommand> {
    match work {
        Work::Qa {
            item,
            url,
            sha,
            target,
        } => {
            qa_order(store, &item, (url, sha), target).map(|order| WorkCommand::Qa(Box::new(order)))
        }
        serve @ Work::ServeQa { .. } => {
            qa_serve_order(store, serve).map(|order| WorkCommand::ServeQa(Box::new(order)))
        }
        Work::StopQa { item, target } => Some(WorkCommand::StopQa((item, target.kind()))),
        Work::RunQa { item, question, at } => qa_run_order(store, &item, question, at)
            .map(|order| WorkCommand::QaRun(Box::new(order))),
        Work::RunDeepQa { item, head, at } => deep_qa_run_order(store, &item, &head, at)
            .map(|order| WorkCommand::DeepQaRun(Box::new(order), head)),
        Work::CheckQaReady { item, question, at } => qa_ready_order(store, &item, question, at)
            .map(|order| WorkCommand::QaReady(Box::new(order))),
        _ => None,
    }
}

/// The [`QaServeOrder`] of a [`Work::ServeQa`] (bounded resources, Task 11): the dev server
/// the change's QA runs (`qa_port::qa_server_of`, a touched Part's, else the whole
/// repository's), its command and environment on the QA port; none without a dev server.
fn qa_serve_order(store: &Store, work: Work) -> Option<QaServeOrder> {
    let Work::ServeQa {
        item,
        host,
        worktree,
        port,
        sha,
        env,
        target,
    } = work
    else {
        return None;
    };
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(&item)?;
    let repo = it.repo_name()?;
    let setup = setup_of(state, inbox, repo.as_str());
    // A deep review serves the whole repository's server: its Parts come from no Checks' diff.
    let parts = match target {
        qa_port::QaFor::Item => crate::domain::dispatch::qa_parts(state, inbox, it, &sha),
        qa_port::QaFor::Deep { .. } => Vec::new(),
    };
    // A Setup that no longer runs a dev server for the change: an empty command, which the
    // executor answers with `QaServed` `Err` (no Item waits for an order that never goes).
    let at = crate::domain::qa_port::qa_server_of(&setup, &parts);
    Some(QaServeOrder {
        argv: at.as_ref().map_or_else(Vec::new, |at| {
            crate::domain::qa_port::qa_server_argv(&at.server, port)
        }),
        env: crate::domain::qa_port::qa_server_env(&env, port),
        start_timeout: at
            .as_ref()
            .map_or(std::time::Duration::ZERO, |at| at.server.start_timeout()),
        part: at.and_then(|at| at.part),
        item,
        repo,
        host,
        worktree,
        port,
        sha,
        target,
    })
}

/// The [`ChecksOrder`] of Item `item`'s change at `sha` (P1 Task 9): its repository, its
/// Worker's name (the worktree) and its repository's Setup.
fn checks_order(store: &Store, item: &ItemId, sha: String) -> Option<ChecksOrder> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    let repo = it.repo_name()?;
    Some(ChecksOrder {
        item: item.clone(),
        host: it.machine().cloned(),
        name: WorkerName::of_item(it)?,
        setup: setup_of(state, inbox, repo.as_str()),
        repo,
        sha,
        base: None,
        until: None,
    })
}

/// The own step `step` of Item `item`'s copy of its flow (P4 Task 5).
fn own_step_of(store: &Store, item: &ItemId, step: &OwnStepId) -> Option<OwnStep> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    own_step::step_of(&flow::of_item(state, inbox, it), step).cloned()
}

/// The [`OwnCommandOrder`] of Item `item`'s own command step `step` at `sha` (P4 Task 5): the
/// Checks' order with the one command as the Setup's only Check (`own_command_setup`).
fn own_command_order(
    store: &Store,
    item: &ItemId,
    step: OwnStepId,
    sha: String,
) -> Option<OwnCommandOrder> {
    let OwnStepKind::Command { command } = own_step_of(store, item, &step)?.kind else {
        return None;
    };
    let mut checks = checks_order(store, item, sha)?;
    checks.setup = own_command_setup(checks.setup, command);
    // The install ran at this commit already (the Checks, another own command): not again.
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    if own_step::install_ran_at(it, &flow::of_item(state, inbox, it), &checks.sha) {
        checks.setup.install.value = None;
    }
    Some(OwnCommandOrder { step, checks })
}

/// The [`OwnReviewOrder`] of Item `item`'s review own step `step` at `sha` (P4 Task 5): the
/// Review step's order with the step's own reviewers.
fn own_review_order(
    store: &Store,
    item: &ItemId,
    step: OwnStepId,
    sha: String,
) -> Option<OwnReviewOrder> {
    let OwnStepKind::Review { review } = own_step_of(store, item, &step)?.kind else {
        return None;
    };
    let mut order = review_order(store, item, sha, None)?;
    order.reviewers = review.runs();
    // A review own step has its own findings: no dispute of the Review step's reaches it, and
    // its rules judge no decision key (issue #80), so it reads none.
    order.waivers = Vec::new();
    order.decisions = Vec::new();
    Some(OwnReviewOrder {
        step,
        review: order,
    })
}

/// The [`FreshOrder`] of Item `item`'s fresh agent step `step` (P4 Task 5): in its Worker's
/// worktree (the clone after the plan, and for an Item with no Worker of its own), on the
/// step's cell (else the Item's Tier), with the approved plan.
fn fresh_order(
    store: &Store,
    item: &ItemId,
    step: OwnStepId,
    sha: Option<String>,
) -> Option<FreshOrder> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    let own = own_step_of(store, item, &step)?;
    let OwnStepKind::FreshAgent { text } = &own.kind else {
        return None;
    };
    let worktree = own_step::has_a_session(own.point)
        && it
            .worker
            .as_ref()
            .is_some_and(|worker| worker.role.is_none());
    Some(FreshOrder {
        item: item.clone(),
        repo: it.repo_name()?,
        name: worktree.then(|| WorkerName::of_item(it)).flatten(),
        sha,
        n: it.n.to_string(),
        step_name: own.name.clone(),
        text: text.clone(),
        instructions: own.settings.instructions.clone(),
        plan: it
            .plan
            .as_ref()
            .filter(|plan| plan.is_approved())
            .map(WorkPlan::with_note),
        tier: own_step::fresh_tier(
            &own,
            tier_of(it, &bounds_of(inbox, &it.repo)),
            &bounds_of(inbox, &it.repo),
        ),
        host: it.machine().cloned(),
        step,
    })
}

/// The [`ReviewOrder`] of Item `item`'s change at `sha` (P2 Task 7): its repository, its
/// Worker's name (the worktree), the reviewers its Setup's `review` row runs (the PR bots
/// aside), the repository's bounds (the Claude reviewer runs within them, issue #107), the issue's title and
/// "Done when" (`review::done_when_of` of the rating's summary), the approved Work plan, the
/// repository's instructions, the `known` result of an end at the same commit, and the user's
/// decisions and dropped findings (issues #31 and #80).
fn review_order(
    store: &Store,
    item: &ItemId,
    sha: String,
    known: Option<ReviewResult>,
) -> Option<ReviewOrder> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    let repo = it.repo_name()?;
    let flow = flow::of_item(state, inbox, it);
    Some(ReviewOrder {
        item: item.clone(),
        host: it.machine().cloned(),
        name: WorkerName::of_item(it)?,
        sha,
        reviewers: flow.review().runs(),
        bounds: bounds_of(inbox, &it.repo),
        n: it.n.to_string(),
        title: it.title.clone(),
        done_when: it.tldr.as_deref().and_then(review::done_when_of),
        plan: it
            .plan
            .as_ref()
            .filter(|plan| plan.is_approved())
            .map(WorkPlan::with_note),
        step: flow
            .settings(BuiltInStep::Review)
            .cloned()
            .unwrap_or_else(|| prompt::shipped(PromptStep::Review)),
        known,
        waivers: it.disputes.waivers.clone(),
        decisions: review_decisions::of_item(state, inbox, item),
        repo,
        base: None,
        subject: ReviewSubject::Issue,
        until: None,
    })
}

/// The [`QaOrder`] of Item `item`'s `QA: <url> @ <sha>` line: its repository, its Worker's
/// name, the issue to read again (a request-born Item's text instead), and the round and
/// earlier round as the store holds them (`qa::round_of`, `qa::earlier_of`). For a deep
/// review's QA (`target`, Task 17d) see [`deep_qa_order`].
fn qa_order(
    store: &Store,
    item: &ItemId,
    (url, sha): (String, String),
    target: qa_port::QaFor,
) -> Option<QaOrder> {
    if let qa_port::QaFor::Deep { .. } = target {
        return deep_qa_order(store, item, (url, sha), target);
    }
    let state = store.state();
    let it = state.items.get(item)?;
    let repo = it.repo_name()?;
    // A request Item's words, its draft's What and Done when too (Task 8 fix round 2, I6b).
    let (issue, request) = match &it.n {
        ItemNumber::Int(_) => (it.issue_key(), None),
        ItemNumber::Text(_) => (None, it.request_words()),
    };
    // Issue #83: the Setup's server environment values, filled with the QA server's port.
    let setup = crate::domain::repo_setup::setup_of(state, store.inbox(), it.repo.as_str());
    let worker_port = it.worker.as_ref().and_then(|worker| worker.port);
    let server_env = qa_port::port_of_qa(&setup, &url, worker_port)
        .map(|port| qa_port::filled(&setup.server_env.value, port))
        .unwrap_or_default();
    // Issue #85: whether the Setup has a production preview, which the author may choose.
    let preview = crate::domain::qa_preview::author_sentence(setup.preview_server.value.as_ref());
    Some(QaOrder {
        server_env,
        preview,
        item: item.clone(),
        host: it.machine().cloned(),
        batch: it.batch.clone(),
        name: WorkerName::of_item(it)?,
        n: it.n.to_string(),
        repo,
        issue,
        request,
        url,
        sha,
        round: qa::round_of(state, item),
        earlier: qa::earlier_of(state, store.inbox(), item),
        note: it
            .plan
            .as_ref()
            .filter(|plan| plan.is_approved())
            .and_then(|plan| plan.note.clone()),
        report: it.worker.as_ref().and_then(|worker| worker.pr_text.clone()),
        step: flow::of_item(state, store.inbox(), it)
            .settings(BuiltInStep::Qa)
            .cloned()
            .unwrap_or_else(|| prompt::shipped(PromptStep::Qa)),
        bounds: bounds_of(store.inbox(), &it.repo),
        target,
    })
}

/// The [`QaOrder`] of review item `item`'s deep review's QA (Task 17d): the author in
/// `gh-<n>-deep` on the machine the deep review ran on, a first round with no earlier one, the PR's number and
/// title as its facts (a PR has no issue to read), and the Feature flow's step 10, as the deep
/// review reads its step 9 (the Review request flow has no QA step).
fn deep_qa_order(
    store: &Store,
    item: &ItemId,
    (url, sha): (String, String),
    target: qa_port::QaFor,
) -> Option<QaOrder> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    let machine = deep_machine(it)?;
    let setup = crate::domain::repo_setup::setup_of(state, inbox, it.repo.as_str());
    let server_env = qa_port::port_of_qa(&setup, &url, None)
        .map(|port| qa_port::filled(&setup.server_env.value, port))
        .unwrap_or_default();
    Some(QaOrder {
        server_env,
        // The engine's QA server is the dev server: no production preview is served.
        preview: crate::domain::qa_preview::author_sentence(None),
        item: item.clone(),
        host: Some(machine),
        batch: it.batch.clone(),
        name: crate::domain::deep_review::worktree(it)?,
        n: it.n.to_string(),
        repo: it.repo_name()?,
        issue: None,
        request: Some(format!("Pull request #{}: {}", it.n, it.title)),
        url,
        sha,
        round: 1,
        earlier: None,
        note: None,
        report: None,
        step: flow::flow_of(state, inbox, &it.repo, &crate::domain::FlowId::feature())
            .settings(BuiltInStep::Qa)
            .cloned()
            .unwrap_or_else(|| prompt::shipped(PromptStep::Qa)),
        bounds: bounds_of(inbox, &it.repo),
        target,
    })
}

/// The [`QaReadyOrder`] of the readiness check of Item `item`'s `qa` Question `question` asked
/// at `at` (issue #84): the address it asks (the card's, with the QA address of the machine the
/// Item's Worker runs on in place of `localhost`, as the HUD's Open link), the Setup's check, the
/// Item's repository, Worker and machine. None when the Question is no `qa` card of the Item or
/// the Setup names no check.
fn qa_ready_order(
    store: &Store,
    item: &ItemId,
    question: QuestionId,
    at: Timestamp,
) -> Option<QaReadyOrder> {
    let (state, inbox) = (store.state(), store.inbox());
    let it = state.items.get(item)?;
    let Some(Question::Qa {
        item: Some(of),
        env,
        ..
    }) = state.questions.get(&question)
    else {
        return None;
    };
    (of == item).then_some(())?;
    let check = crate::domain::repo_setup::setup_of(state, inbox, it.repo.as_str())
        .qa_ready
        .value?;
    let address = it
        .worker
        .as_ref()
        .and_then(|worker| worker.host.as_ref())
        .and_then(|host| store.hosts().get(host))
        .and_then(|host| host.settings.qa_address.as_deref());
    Some(QaReadyOrder {
        item: item.clone(),
        question,
        at,
        url: crate::domain::qa_ready::check_url(&env.url, &check.path, address),
        check,
        repo: it.repo_name()?,
        name: WorkerName::of_item(it)?,
        host: it.machine().cloned(),
    })
}

/// The [`QaRunOrder`] of the automated QA run of Item `item`'s `qa` Question `question` asked at
/// `at` (issue #67): the card's address, commit, login and tests, the Item's repository, Worker
/// and machine. None when the Question is no `qa` card of the Item.
fn qa_run_order(
    store: &Store,
    item: &ItemId,
    question: QuestionId,
    at: Timestamp,
) -> Option<QaRunOrder> {
    let state = store.state();
    let it = state.items.get(item)?;
    let Some(Question::Qa {
        item: Some(of),
        env,
        tests,
        ..
    }) = state.questions.get(&question)
    else {
        return None;
    };
    (of == item).then_some(())?;
    Some(QaRunOrder {
        item: item.clone(),
        question,
        at,
        repo: it.repo_name()?,
        name: WorkerName::of_item(it)?,
        n: it.n.to_string(),
        url: env.url.clone(),
        sha: env.sha.clone(),
        login: env.login.clone(),
        tests: crate::domain::qa_run::tests_to_run(tests),
        bounds: bounds_of(store.inbox(), &it.repo),
        host: it.machine().cloned(),
    })
}

/// The [`QaRunOrder`] of the automated QA run of review item `item`'s deep review at `head`,
/// asked at `at` (Task 17d): the QA's address, the author's tests that a run may drive and its
/// login, in `gh-<n>-deep` on the machine the deep review ran on. Its Question is the run's key only
/// (`QuestionId::of_deep_qa`): no card is asked. None when the deep review's QA no longer runs
/// at `head`, or when its machine is not recorded: no other machine holds its worktree.
fn deep_qa_run_order(
    store: &Store,
    item: &ItemId,
    head: &str,
    at: Timestamp,
) -> Option<QaRunOrder> {
    let it = store.state().items.get(item)?;
    let deep = it
        .requested_review
        .as_ref()?
        .deep
        .as_ref()
        .filter(|deep| deep.head == head)?;
    let qa = deep.qa.as_ref()?;
    let machine = deep_machine(it)?;
    Some(QaRunOrder {
        item: item.clone(),
        question: QuestionId::of_deep_qa(item),
        at,
        repo: it.repo_name()?,
        name: crate::domain::deep_review::worktree(it)?,
        n: it.n.to_string(),
        url: qa.url.clone()?,
        sha: head.to_owned(),
        login: qa.login.clone().unwrap_or_default(),
        tests: crate::domain::qa_run::tests_to_run(&qa.tests),
        bounds: bounds_of(store.inbox(), &it.repo),
        host: Some(machine),
    })
}

/// The machine review item `it`'s deep review ran on, where its worktree is: its QA's author
/// and run go there, never to the item's first machine with a clone, which may hold no
/// `gh-<n>-deep`. None when not recorded; `deep_review::qa::take` then started no QA.
fn deep_machine(it: &crate::domain::Item) -> Option<HostName> {
    it.requested_review.as_ref()?.deep.as_ref()?.machine.clone()
}

/// The [`PlanReviewOrder`] of Item `item`'s work plan of round `round` (spec §4, Task 8): its
/// repository, the issue to read again (a request-born Item's text instead), the taken answers
/// (`worker::start_facts`'), the plan as the store holds it and its hash (the verdict is for
/// that text alone), the planner's name and the Item's machine (issue #91: the reviewer runs in
/// the planner's worktree there), the cell its planner ran on (`WorkPlan::planner_ran_on`, else
/// `worker::tier_of` of the planner; none with neither) and the repository's review-plan overrides. None (the caller warns)
/// when the plan is gone, approved, or no longer waits for that round.
fn plan_review_order(store: &Store, item: &ItemId, round: u8) -> Option<PlanReviewOrder> {
    let state = store.state();
    let it = state.items.get(item)?;
    let plan = it
        .plan
        .as_ref()
        .filter(|plan| !plan.is_approved() && plan.reviewing == Some(round))?;
    let repo = it.repo_name()?;
    // A request Item's words, its draft's What and Done when too (Task 8 fix round 2, I6b).
    let (issue, request) = match &it.n {
        ItemNumber::Int(_) => (it.issue_key(), None),
        ItemNumber::Text(_) => (None, it.request_words()),
    };
    let answers = start_facts(state, store.inbox(), item, None, &StartKind::First)?.answers;
    // The cell the plan's planner ran on (T8), else the planner Worker's (a plan stored
    // before it).
    let planner = plan.planner_ran_on.or_else(|| {
        it.worker
            .as_ref()
            .filter(|worker| worker.role == Some(Role::Plan))
            .and_then(|_| tier_of(it, &bounds_of(store.inbox(), &it.repo)))
    });
    Some(PlanReviewOrder {
        item: item.clone(),
        batch: it.batch.clone(),
        n: it.n.clone(),
        issue,
        request,
        answers,
        plan: plan.text.clone(),
        round,
        hash: crate::domain::TextHash::of_text(&plan.text),
        planner,
        step: flow::of_item(state, store.inbox(), it)
            .settings(BuiltInStep::Plan)
            .cloned()
            .unwrap_or_else(|| prompt::shipped(PromptStep::Plan)),
        planner_name: WorkerName::of_item_as(it, Some(Role::Plan))?,
        host: it.machine().cloned(),
        bounds: bounds_of(store.inbox(), &it.repo),
        repo,
    })
}

/// The design check's `{issue}` of a request Item: its words go in the prompt's data fence
/// (`work::design_check`), never in its first line (Task 8 fix round 2, I6b).
const REQUEST_ISSUE: &str = "none (a HUD request: its text is in the data below)";

/// How long a join's fresh `tailscale status` read may take (D3): past it the waiting joins
/// pair nothing. Shorter than the seam's 10 s, as a browser waits on it.
const JOIN_READ_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// A Unix socket's path must be shorter than this, in bytes (D1): `sun_path` is 104 bytes on
/// macOS and 108 on Linux, its last one the ending zero.
const SOCKET_PATH_LIMIT: usize = if cfg!(target_os = "macos") { 104 } else { 108 };

/// The [`DesignCheckOrder`] of Item `item`'s PR #`number` at `head`: the PR's, the issue's
/// and the parent's URLs, the design (`design_check::design_of` of `design::design_value`)
/// and the file name of its local copy the store knows (the copy a check fetched before,
/// else the picked proposal's, 3A-U6). None for an Item with no design to check.
fn design_check_order(
    store: &Store,
    item: &ItemId,
    number: u32,
    head: String,
) -> Option<DesignCheckOrder> {
    let state = store.state();
    let inbox = store.inbox();
    let it = state.items.get(item)?;
    let repo = it.repo_name()?;
    let design = design_check::design_of(it, design::design_value(state, inbox, item))?;
    let copy = it
        .pr
        .as_ref()
        .and_then(|pr| pr.design_copy.clone())
        .map(|name| CopyFile {
            name,
            origin: CopyOrigin::Fetched,
        })
        .or_else(|| {
            design::picked_proposal(state, inbox, item).map(|k| CopyFile {
                name: design_check::proposal_file(k),
                origin: CopyOrigin::Saved,
            })
        });
    let issue = match &it.n {
        ItemNumber::Int(n) => it
            .url
            .clone()
            .unwrap_or_else(|| format!("https://github.com/{repo}/issues/{n}")),
        ItemNumber::Text(_) => REQUEST_ISSUE.to_owned(),
    };
    Some(DesignCheckOrder {
        request: it.request_words(),
        item: item.clone(),
        host: it.machine().cloned(),
        pr: format!("https://github.com/{repo}/pull/{number}"),
        issue,
        epic: design_check::epic_of(it).map(str::to_owned),
        repo,
        number,
        design,
        copy,
        head,
        bounds: bounds_of(inbox, &it.repo),
    })
}

/// The [`StopOrder`] of Item `item`'s Worker `id`: its repository, where the stop runs.
fn stop_order(
    store: &Store,
    item: &ItemId,
    id: String,
    then: Option<Box<Work>>,
) -> Option<StopOrder> {
    let it = store.state().items.get(item)?;
    Some(StopOrder {
        item: item.clone(),
        host: it.machine().cloned(),
        repo: it.repo_name()?,
        id,
        then,
    })
}

/// The [`ResumeOrder`] of Item `item`'s Worker: its repository, name, Tier and stored id,
/// the resume's `since`, whether it is handed out `again` (`Work::Resume.orphan`), and each
/// of `docs` with its words and its attachments' bytes from the store (a doc the store no
/// longer holds, or whose Question is gone, is left out, logged; an asset the store cannot
/// read is left out, and the fill says so).
#[expect(
    clippy::too_many_arguments,
    reason = "the fields of `Work::Resume`, unpacked once by `worker_order`"
)]
fn resume_order(
    store: &Store,
    item: &ItemId,
    session_id: String,
    text: String,
    since: Option<u64>,
    rule: Option<Grant>,
    docs: &[InboxId],
    again: bool,
) -> Option<ResumeOrder> {
    let it = store.state().items.get(item)?;
    let worker = it.worker.as_ref()?;
    let docs = docs
        .iter()
        .filter_map(|id| {
            let doc = store.inbox().get(id);
            let words = doc.and_then(|doc| words_of(doc, store.state()));
            let (Some(doc), Some(words)) = (doc, words) else {
                tracing::warn!(%item, doc = %id, "a queued doc has no words to deliver: left out");
                return None;
            };
            let files = asset_bytes(store, item, doc.attachments());
            Some(QueuedDoc {
                inbox: id.clone(),
                words,
                attachments: doc.attachments().to_vec(),
                files,
            })
        })
        .collect();
    Some(ResumeOrder {
        item: item.clone(),
        host: it.machine().cloned(),
        repo: it.repo_name()?,
        name: WorkerName::of_item(it)?,
        // An Agent resumes on its role's cell, a Worker on the cell its session ran on (spec
        // §8.4, §8.6).
        tier: resumed_tier_of(it, &bounds_of(store.inbox(), &it.repo)),
        id: worker.id.clone(),
        session_id,
        text,
        since,
        rule,
        docs,
        again,
        // Every resume passes the repository's mode and allow rules (P2 Task 5, F10), and its
        // role's deny rules (a Brainstorm session's, D7: a resume keeps them).
        // Issue #107: the machine's "Agent tool hooks in Jarvis sessions" at this resume.
        permissions: SessionPermissions::of_session(
            &setup_of(store.state(), store.inbox(), it.repo.as_str()),
            worker.role,
        )
        .with_hooks(agent_hooks(store.inbox())),
    })
}

/// The bytes of each of `attachments` of Item `item` from the store: an asset it cannot read is
/// left out, logged.
fn asset_bytes<'a>(
    store: &Store,
    item: &ItemId,
    attachments: impl IntoIterator<Item = &'a Attachment>,
) -> BTreeMap<AssetId, Vec<u8>> {
    let mut files = BTreeMap::new();
    for attachment in attachments {
        match store.get_asset(&attachment.id) {
            Ok((_, bytes)) => {
                files.insert(attachment.id.clone(), bytes);
            }
            Err(error) => {
                tracing::warn!(%item, asset = %attachment.id, %error, "an attachment did not read");
            }
        }
    }
    files
}

/// The [`StartOrder`] of Item `item` with `port`, `stored` (its earlier `worker.id`) and
/// `kind`: its `worker::start_facts` and the bytes of
/// each attachment its answers carry (an asset the store cannot read is left out, and the
/// fill says so). None when the state holds no such Item.
fn start_order(
    store: &Store,
    item: &ItemId,
    port: Option<u16>,
    stored: Option<String>,
    orphan: bool,
    kind: StartKind,
) -> Option<StartOrder> {
    let facts = start_facts(store.state(), store.inbox(), item, port, &kind)?;
    // The cell the commit that made this start wrote (an Agent's role cell, the route's).
    let tier = tier_of(&facts.item, &bounds_of(store.inbox(), &facts.item.repo));
    let attachments = facts
        .answers
        .iter()
        .chain(&facts.message)
        .flat_map(|answer| &answer.attachments);
    let files = asset_bytes(store, item, attachments);
    // The Run's `beganAt`, or the Stop that took back the Item's start (Ruling I-8).
    let began_at = start_bound(store.state(), item);
    // The flow the Item reads: its plan prompt, its instructions, its hand-off text.
    let flow = Box::new(flow::of_item(store.state(), store.inbox(), &facts.item));
    // The plan's one rule (Task 9) names the approved plan this start carries. A start it
    // holds made no `Work::Dispatch`, and one handed out again (an orphan, a pending restart)
    // was committed under it: one that comes here all the same is a rule bug, and fails.
    let when = plan_rule_for(store.state(), store.inbox(), item);
    let plan = match planner::start_plan(when, store.inbox(), item, &facts.item, &kind) {
        StartPlan::With(plan) => Ok(Some(plan.staged_text())),
        StartPlan::None => Ok(None),
        StartPlan::Held => {
            tracing::warn!(%item, ?kind, "a rule bug: a start the plan's rule holds was handed out");
            Err(planner::WAITS_FOR_ITS_PLAN.to_owned())
        }
    };
    Some(StartOrder {
        facts,
        files,
        stored,
        orphan,
        began_at,
        kind,
        tier,
        flow,
        plan,
        hooks: agent_hooks(store.inbox()),
    })
}

/// Where the actor's output goes: the snapshot `watch` and the event queue the writer reads,
/// and the gateway's two `watch`es.
pub(super) struct Outputs {
    pub snapshots: watch::Sender<Published>,
    pub events: mpsc::Sender<Event>,
    /// The gateway's settings, each change a new start.
    pub settings: watch::Sender<GatewayStart>,
    /// The paired devices the gateway lets in.
    pub devices: watch::Sender<Arc<[DeviceAuth]>>,
    /// The Remote HUD's Tailscale task's commands (`super::remote`).
    pub remote: mpsc::UnboundedSender<RemoteCommand>,
    /// The desktop's Tailscale, for the channel its program gives (a look on disk, no call).
    pub tailnet: Arc<dyn Tailnet>,
    /// Where a socket bound before `serve` waits for the gateway (review I2).
    pub socket_handoff: crate::gateway::SocketHandoff,
}

/// `N` bytes of the OS's random source.
fn random<const N: usize>() -> Result<[u8; N], getrandom::Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

pub(super) struct Actor {
    store: Store,
    hosts: Hosts,
    batches: Batches,
    live: Live,
    /// Whether a snapshot went out yet (`hello`'s, as a rule). A live fact before the first
    /// one is folded in and waits for it.
    greeted: bool,
    config: Config,
    snapshots: watch::Sender<Published>,
    events: mpsc::Sender<Event>,
    /// What the live Run last read of the dev servers, which the dispatch reads (Task 15).
    ports: PortFacts,
    /// The usage window's last probe, which the window rule reads (spec §8.7).
    windows: WindowFacts,
    /// The hosts each task (a reader, the executor) waits for, by its id: `live.awaited` is
    /// their union.
    awaited_by: BTreeMap<BatchId, BTreeSet<HostName>>,
    /// The Items whose session the agents poll read idle at two polls in a row (issue #132): the
    /// dispatch counts no agent place for them. One read of idle is not enough: an ended turn is
    /// acted on (resumed) at that same poll, and a session may still be booting.
    stalled: BTreeSet<ItemId>,
    /// The gateway's settings, as the gateway reads them, each change a new start.
    gateway_settings: watch::Sender<GatewayStart>,
    /// The paired devices, as the gateway reads them.
    devices: watch::Sender<Arc<[DeviceAuth]>>,
    /// The one pending pairing (`gateway.pair`'s), in memory only: a new one replaces it, and a
    /// restart forgets it.
    pairing: Option<Pairing>,
    /// The way to each pairing ask's socket, for PAIR or DENY (D15), by ask; the open asks
    /// themselves are the live `gateway.asks`. A way the socket ended stays until its socket
    /// says so (`AskEnded`).
    verdicts: BTreeMap<AskId, oneshot::Sender<Verdict>>,
    /// The joins that wait for the fresh `tailscale status` read (D3): one read runs while any
    /// waits, and all of them are judged on it.
    joins: Vec<(JoinTicket, oneshot::Sender<JoinAnswer>)>,
    /// The installs that run (user-flow P5, D6), by machine and tool (`tool_runs`).
    tool_runs: ToolRuns,
    /// The clones Jarvis made that landed and that the machine's scan has not found yet (D11):
    /// each stays `cloning` until it does.
    clones_landed: BTreeSet<(RepoName, HostName)>,
    /// The repositories whose push right is being read now (D13, P5-C15): a second read of
    /// one waits for the first's answer, so a start and a connect never read it twice.
    access_reads: BTreeSet<RepoName>,
    /// The Remote HUD's Tailscale task (Task 9).
    remote: mpsc::UnboundedSender<RemoteCommand>,
    /// The desktop's Tailscale, for its channel.
    tailnet: Arc<dyn Tailnet>,
    /// Where a socket bound before `serve` waits for the gateway (review I2).
    socket_handoff: crate::gateway::SocketHandoff,
    /// When the store's unused assets were last collected ([`Actor::collect_assets`]).
    assets_collected: std::time::Instant,
    /// A sweep's reads run now (bounded resources, Task 13): one at a time.
    sweeping: bool,
    /// A sweep was asked while one ran: it runs again once that one's report landed.
    sweep_again: bool,
}

/// How often the actor collects the store's unused assets: at its start, then once a day.
const COLLECT_ASSETS_EVERY: std::time::Duration = std::time::Duration::from_hours(24);

impl Actor {
    pub(super) fn new(
        store: Store,
        hosts: Hosts,
        batches: Batches,
        config: Config,
        outputs: Outputs,
    ) -> Self {
        let mut actor = Self {
            store,
            hosts,
            batches,
            live: Live::default(),
            greeted: false,
            config,
            snapshots: outputs.snapshots,
            events: outputs.events,
            ports: PortFacts::default(),
            windows: WindowFacts::default(),
            awaited_by: BTreeMap::new(),
            stalled: BTreeSet::new(),
            gateway_settings: outputs.settings,
            devices: outputs.devices,
            pairing: None,
            verdicts: BTreeMap::new(),
            joins: Vec::new(),
            tool_runs: ToolRuns::default(),
            clones_landed: BTreeSet::new(),
            access_reads: BTreeSet::new(),
            remote: outputs.remote,
            tailnet: outputs.tailnet,
            socket_handoff: outputs.socket_handoff,
            assets_collected: std::time::Instant::now(),
            sweeping: false,
            sweep_again: false,
        };
        actor.read_ssh_aliases();
        actor
    }

    /// Reads the desktop's ssh config aliases into the live facts (D15): at the start, before
    /// the first snapshot, and at each `hosts.set`, minus the listed machines' names and ssh
    /// aliases. A read, no ssh run.
    fn read_ssh_aliases(&mut self) {
        let listed: Vec<String> = self
            .store
            .hosts()
            .as_slice()
            .iter()
            .flat_map(|host| {
                let alias = match &host.kind {
                    HostKind::Ssh { alias } => Some(alias.clone()),
                    HostKind::Local | HostKind::Wsl { .. } => None,
                };
                std::iter::once(host.name.as_str().to_owned()).chain(alias)
            })
            .collect();
        self.live.ssh_aliases = std::env::home_dir()
            .map(|home| crate::host::ssh::config_aliases(&home, &listed))
            .unwrap_or_default();
    }

    /// Resumes the live Run, then answers requests and folds in facts until stdin ends or
    /// the engine must stop.
    pub(super) fn run(mut self, mut requests: mpsc::Receiver<Inbound>) -> Ended {
        self.collect_assets();
        self.resume();
        self.begin_sweeps();
        // D9: Tailscale is read at the start while the Remote HUD is on. With it off, a
        // handler of Jarvis's own that a cut-off engine left there goes (Task 15), only when
        // the store shows it was ever on: in a store that never served, a handler at the
        // gateway's port is the user's own (final review, Task 15 M1).
        if self.store.gateway().settings.enabled {
            self.read_tailscale(None);
        } else if self.store.gateway().was_ever_on() {
            self.remove_our_old_handler();
        } else {
            self.update_channel(self.tailnet.channel());
        }
        while let Some(inbound) = requests.blocking_recv() {
            // The queue is never quiet for a day while the app is open (every poll lands here),
            // so a check at each message is the timer.
            if self.assets_collected.elapsed() >= COLLECT_ASSETS_EVERY {
                self.collect_assets();
            }
            let handled = match inbound {
                Inbound::Request(request) => self.handle(*request),
                Inbound::Remote { device, request } => self.remote(&device, *request),
                Inbound::Unreadable { req, error } => self.reply(req, Err(error)),
                Inbound::Engine(message) => self.learn(message),
                Inbound::Gateway(message) => {
                    self.gateway(message);
                    Ok(())
                }
                Inbound::InputEnded => return Ended::InputClosed,
            };
            if let Err(error) = handled {
                return Ended::Stopped(error);
            }
        }
        Ended::InputClosed
    }

    /// No sweep runs here: no helper has connected yet, so it could read no machine, and each
    /// machine's first connect asks the sweep that reads it. A sweep here only published a
    /// second report that raced the connect's. None under the write guard: the sweep calls
    /// `claude` on each machine, which the guard keeps from every host.
    fn begin_sweeps(&mut self) {
        if self.batches.write_guard {
            return;
        }
        self.live.sweep = Some(crate::protocol::Swept::default());
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            let every = crate::domain::sweep::SWEEP_EVERY;
            let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let Some(queue) = queue.upgrade() else {
                    return;
                };
                if queue
                    .send(Inbound::Engine(EngineMessage::SweepDue))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });
    }

    /// Reads every machine that is up on a task of its own (`work::sweep::read`); its report
    /// comes back as [`EngineMessage::Swept`]. One at a time: a sweep asked while one runs
    /// runs once that one landed. Reads only: nothing is removed.
    fn sweep(&mut self) {
        if self.batches.write_guard {
            return;
        }
        if self.sweeping {
            self.sweep_again = true;
            return;
        }
        self.sweeping = true;
        let targets = sweep_targets(&setup_book(&self.store), self.store.state());
        let hosts = self.hosts.tokens();
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            let seen = crate::work::sweep::read(&hosts, &targets).await;
            if let Some(queue) = queue.upgrade() {
                // An error means the actor is gone: no one is left to tell.
                let _ = queue
                    .send(Inbound::Engine(EngineMessage::Swept(seen)))
                    .await;
            }
        });
    }

    /// What a sweep read (`seen`), compared with the record as the store holds it now
    /// (`domain::sweep::compare`): the live fact `Live::sweep`, never stored, no history line.
    fn swept(&mut self, seen: &BTreeMap<Option<HostName>, crate::domain::sweep::Seen>) {
        self.sweeping = false;
        let now = self.store.now();
        let report =
            crate::domain::sweep::compare(self.store.state(), self.store.hosts(), seen, &now);
        let leftovers: usize = report
            .machines
            .values()
            .map(|machine| match machine {
                crate::domain::sweep::MachineReport::Known { leftovers, .. } => leftovers.len(),
                crate::domain::sweep::MachineReport::Unknown => 0,
            })
            .sum();
        tracing::info!(machines = report.machines.len(), leftovers, "swept");
        self.live
            .sweep
            .get_or_insert_with(crate::protocol::Swept::default)
            .took(report, now);
        if std::mem::take(&mut self.sweep_again) {
            self.sweep();
        }
    }

    /// Deletes the assets no inbox doc and no Question names and that are over an hour old
    /// (bounded resources, Task 4; [`Store::collect_assets`]). A failure is logged and the next
    /// collection tries again: the store stays as it was.
    fn collect_assets(&mut self) {
        self.assets_collected = std::time::Instant::now();
        let now = self.store.now();
        match self.store.collect_assets(&now) {
            Ok((0, _)) => {}
            Ok((count, _)) => tracing::info!(count, "unused assets were deleted"),
            Err(error) => tracing::warn!(%error, "the unused assets were not collected"),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per request kind, each a call into its own handler"
    )]
    fn handle(&mut self, request: Request) -> Result<(), ServeError> {
        let before = self.store.rev();
        match request {
            Request::Hello { req, protocol } => return self.hello(req, protocol),
            Request::DevApply { req, patch } => return self.dev_apply(req, &patch),
            Request::InboxAdd { req, id, doc } => {
                // P4 Task 11 (Ruling R9): a Restore takes the version's whole layer, which the
                // engine builds from the stored doc (prompts included).
                let doc = match flow_file::restored(self.store.inbox(), doc) {
                    Ok(doc) => doc,
                    Err(reason) => {
                        return self.reply(Some(req), Err(error_of(ErrorCode::NotFound, &reason)));
                    }
                };
                // D14: a start card's row on a Tier outside its repository's bounds, or on a
                // machine with no clone of it, is refused before it is stored, any device's.
                // P4 Task 6: a `changeFlow` of an Item that started, or to a flow its repository
                // does not have, is refused too; so is a REPORT card's answer it cannot take.
                if let Some(reason) = start_card::rows_refusal(
                    self.store.state(),
                    self.store.inbox(),
                    &self.clones(),
                    &doc,
                )
                .or_else(|| {
                    crate::domain::flow::change_flow_refusal(
                        self.store.state(),
                        self.store.inbox(),
                        &doc,
                    )
                })
                // P4 Task 7 (R16, R17, R23): a REPORT card's answer it cannot take.
                .or_else(|| {
                    crate::domain::research::answer_refusal(
                        self.store.state(),
                        self.store.inbox(),
                        &id,
                        &doc,
                    )
                })
                // P4 Task 8 (R15, R17): a DESIGN card's `Approve`, empty answer or clarify, a
                // clarify on a Brainstorm question.
                .or_else(|| {
                    crate::domain::brainstorm::answer_refusal(
                        self.store.state(),
                        self.store.inbox(),
                        &id,
                        &doc,
                    )
                })
                // P5-C12, review M5: a new empty Tie `Order` (one a removed machine left may be
                // kept by a save of the other rows).
                .or_else(|| {
                    crate::domain::repo_setup::new_empty_tie(&doc, self.store.inbox())
                        .map(|refusal| refusal.to_string())
                })
                // Review desk Task 3b: one Reviews batch at a time, fixed at `newItems: ask`.
                .or_else(|| {
                    crate::domain::reviews_batch_refusal(
                        self.store.state(),
                        self.store.inbox(),
                        &id,
                        &doc,
                    )
                })
                // Review desk Task 11: a Review card's answer the engine cannot take.
                .or_else(|| {
                    crate::domain::review_card::answer_refusal(
                        self.store.state(),
                        self.store.inbox(),
                        &id,
                        &doc,
                    )
                })
                // Review desk Task 18c: a request may not take a taken-over PR's draft card's name.
                .or_else(|| crate::domain::issue_draft::request_refusal(&id, &doc))
                // Review desk Task 17d: no QA runs on a head that may run no code.
                .or_else(|| {
                    crate::domain::deep_review::qa_refusal(
                        self.store.state(),
                        self.store.inbox(),
                        &id,
                        &doc,
                    )
                }) {
                    return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &reason)));
                }
                let outcome = self
                    .store
                    .add_inbox(id.clone(), doc)
                    .map(|_| None)
                    .map_err(|error| wire(&error));
                let asked = if outcome.is_ok() {
                    let asked = self.take(&id);
                    // A clarify parks, and an answer or a message unparks, untaken too.
                    self.tell_parked();
                    asked
                } else {
                    Vec::new()
                };
                if let Some(frame) = self.answer(req, before, outcome)? {
                    self.notify(&frame, asked)?;
                }
            }
            Request::InboxWithdraw { req, id } => {
                let outcome = self
                    .store
                    .withdraw(&id)
                    .map(|_| None)
                    .map_err(|error| wire(&error));
                if outcome.is_ok() {
                    self.tell_parked();
                }
                self.answer(req, before, outcome)?;
            }
            Request::AssetPut { req, asset, base64 } => {
                let outcome = self.put_asset(asset, &base64);
                self.answer(req, before, outcome)?;
            }
            Request::AssetGet { req, id } => {
                let outcome = self.get_asset(&id);
                self.answer(req, before, outcome)?;
            }
            Request::FlowPreview {
                req,
                repo,
                flow,
                reference,
            } => return self.preview_flow(req, &repo, flow, &reference),
            Request::PromptGet {
                req,
                repo,
                flow,
                step,
                which,
                below,
            } => {
                let outcome = self.read_prompt(&repo, &flow, &step, which, below == Some(true));
                self.answer(req, before, outcome)?;
            }
            Request::FlowsExport { req, repo, flow } => {
                let outcome = self.export_flows(&repo, flow.as_ref());
                self.answer(req, before, outcome)?;
            }
            Request::FlowsHistory { req, repo } => {
                let outcome = repo_named(&repo).and_then(|repo| {
                    json_result(&flow_history::versions(
                        self.store.inbox(),
                        &repo,
                        &self.store.gateway().changes,
                    ))
                });
                self.answer(req, before, outcome)?;
            }
            Request::FlowsCompare { req, repo, flow } => {
                let outcome = self.compare_flow(&repo, &flow);
                self.answer(req, before, outcome)?;
            }
            Request::FlowsImport { req, repo, text } => {
                let outcome = repo_named(&repo).and_then(|repo| {
                    let read = match flow_file::import(
                        self.store.state(),
                        self.store.inbox(),
                        &repo,
                        &text,
                    ) {
                        Ok(change) => flow::FlowsImport::Read(Box::new(change)),
                        Err(error) => flow::FlowsImport::Invalid {
                            line: error.line,
                            why: error.why,
                        },
                    };
                    json_result(&read)
                });
                self.answer(req, before, outcome)?;
            }
            Request::FlowsRestore { req, repo, version } => {
                let outcome = self.restore_change(&repo, &version);
                self.answer(req, before, outcome)?;
            }
            Request::FlowsSave { req, repo } => return self.save_flows(req, &repo),
            Request::HostsSet { req, hosts } => {
                let outcome = self.set_hosts(hosts);
                self.answer(req, before, outcome)?;
            }
            Request::HostRescan { req, name } => {
                let outcome = self.rescan(&name);
                self.answer(req, before, outcome)?;
            }
            Request::HostTest {
                req,
                kind,
                settings,
            } => return self.test_host(req, kind, settings),
            // Pick issues and the source preview (D13): reads beside the actor, nothing changes.
            Request::IssuesList {
                req,
                repo,
                search,
                assigned_to_me,
                label,
                milestone,
            } => {
                let filter = PickFilter {
                    search,
                    assigned_to_me,
                    label,
                    milestone,
                };
                return self.list_issues(req, &repo, filter);
            }
            Request::SourcePreview { req, source } => {
                self.look_up(req, Lookup::Preview(source));
            }
            Request::ToolInstall { req, host, tool } => {
                return self.act_on_tool(req, &host, tool, ToolActionKind::Install);
            }
            Request::ToolSignIn { req, host, tool } => {
                return self.act_on_tool(req, &host, tool, ToolActionKind::SignIn);
            }
            Request::ToolCode {
                req,
                host,
                tool,
                code,
            } => return self.paste_code(req, &host, tool, &code),
            Request::ToolCancel { req, host, tool } => {
                return self.cancel_tool(req, &host, tool);
            }
            Request::RepoClone { req, repo, host } => return self.clone_again(req, &repo, &host),
            Request::GithubRepos { req, query } => self.look_up(req, Lookup::Repos(query)),
            Request::GatewaySet {
                req,
                enabled,
                port,
                pair_by_itself,
                devices_change_what_runs,
            } => {
                let outcome =
                    self.set_gateway(enabled, port, pair_by_itself, devices_change_what_runs);
                self.answer(req, before, outcome)?;
            }
            Request::GatewayKeep { req, change } => {
                let outcome = match self
                    .store
                    .change_gateway(|gateway| gateway.keep_change(&change))
                {
                    Ok(Some(_)) => Ok(None),
                    Ok(None) => Err(wire(&StoreError::NotFound)),
                    Err(error) => Err(wire(&error)),
                };
                self.answer(req, before, outcome)?;
            }
            Request::GatewayPair { req } => {
                let outcome = self.ask_pairing();
                self.answer(req, before, outcome)?;
            }
            Request::GatewayAnswer { req, ask, pair } => return self.answer_ask(req, &ask, pair),
            Request::RemoteOn { req } => {
                self.update_channel(self.tailnet.channel());
                if let Err(refusal) = self.prepare_socket() {
                    return self.reply(Some(req), Err(refusal));
                }
                let judge = self.judge();
                let _ = self.remote.send(RemoteCommand::On { req, judge });
                // The section shows the turn-on under way until its outcome lands.
                if !matches!(self.live.gateway.serve, ServeView::On { .. }) {
                    self.live.gateway.serve = ServeView::Starting;
                    self.publish_live();
                }
            }
            Request::RemoteOff { req } => {
                let judge = self.judge();
                let _ = self.remote.send(RemoteCommand::Off { req, judge });
            }
            Request::RemoteCheck { req } => self.read_tailscale(Some(req)),
            Request::GatewayRevoke { req, device } => return self.revoke_device(req, &device),
            Request::AssetDelete { req, id } => {
                let outcome = self
                    .store
                    .delete_asset(&id)
                    .map(|(deleted, _)| Some(json!({ "deleted": deleted })))
                    .map_err(|error| wire(&error));
                self.answer(req, before, outcome)?;
            }
        }
        Ok(())
    }

    /// A remote client's request, when its device is still paired: a revoke committed while
    /// the request waited on the queue refuses it, so nothing is written in a revoked
    /// device's name.
    fn remote(&mut self, device: &DeviceId, request: Request) -> Result<(), ServeError> {
        let paired = self
            .store
            .gateway()
            .devices
            .iter()
            .any(|stored| stored.id == *device);
        if paired {
            // P4 Task 11 (Ruling R9): a Restore is judged on the layer the engine takes (the
            // version's whole), so a remote mark brings back no command unseen (D17).
            let request = match request {
                Request::InboxAdd { req, id, doc } => {
                    match flow_file::restored(self.store.inbox(), doc) {
                        Ok(doc) => Request::InboxAdd { req, id, doc },
                        Err(reason) => {
                            let refusal = error_of(ErrorCode::NotFound, &reason);
                            return self.reply(Some(req), Err(refusal));
                        }
                    }
                }
                other => other,
            };
            // A remote tab lowers the floor, the ceiling and the rater's class and raises none
            // (call 30), judged on the doc as sent, against the settings now.
            if let Request::InboxAdd { req, doc, .. } = &request
                && let Some(reason) = raises_a_bound(doc, self.store.inbox())
            {
                tracing::info!(%device, "a remote repoSettings doc that raises a bound is refused");
                let refusal = error_of(ErrorCode::Invalid, &reason);
                return self.reply(Some(req.clone()), Err(refusal));
            }
            // Ruling R16, D17, issue #10: what runs (the Setup's commands, permissions and Tie,
            // a flow's texts, own steps and step 9) is the desktop's unless its switch "Paired
            // devices can change commands and instructions" is on, read now, at this doc, so a
            // switch turned off refuses the next doc; judged against the newest taken docs
            // now, and a refused doc is never stored, so never the newest.
            let mut what_runs = WhatRuns::default();
            if let Request::InboxAdd { req, doc, .. } = &request {
                match remote_edit::judge(
                    self.store.gateway().devices_change_what_runs,
                    self.store.state(),
                    doc,
                    self.store.inbox(),
                ) {
                    Ok(changed) => what_runs = changed,
                    Err(reason) => {
                        tracing::info!(%device, "a remote doc that changes what runs is refused");
                        let refusal = error_of(ErrorCode::Invalid, &reason);
                        return self.reply(Some(req.clone()), Err(refusal));
                    }
                }
            }
            // Issue #10 follow-up: an Always the switch let through says so on the doc, so its
            // take adds the entry (`answers::take_approval`) and names the device.
            let mut request = request;
            if let Request::InboxAdd {
                doc:
                    InboxDoc::Approval {
                        always: Some(_),
                        always_by,
                        ..
                    },
                ..
            } = &mut request
            {
                *always_by = Some(device.clone());
            }
            // The gate refused a doc naming the rater's access (Review Focus 6); one that
            // names neither keeps the desktop's, and every other key it leaves out, as a doc is
            // a whole layer over the defaults (A4, U2).
            let request = match request {
                Request::InboxAdd { req, id, doc } => Request::InboxAdd {
                    req,
                    id,
                    doc: with_desktop_values(doc, self.store.inbox()),
                },
                other => other,
            };
            let taking = match &request {
                Request::InboxAdd { id, doc, .. } if !what_runs.is_empty() => {
                    Some((id.clone(), remote_edit::repo_of(doc)))
                }
                _ => None,
            };
            self.handle(request)?;
            if let Some((doc, repo)) = taking {
                self.note_remote_change(device, doc, repo, what_runs)?;
            }
            return Ok(());
        }
        tracing::info!(%device, "a request of a device no longer paired is refused");
        let refusal = error_of(ErrorCode::Invalid, &"this device is no longer paired");
        self.reply(Some(request.req().to_owned()), Err(refusal))
    }

    /// Issue #10: a paired device's doc `doc` of `repo` (none: My defaults) that changed what
    /// runs, once taken, is kept in the gateway with the device and an open notice, and the
    /// desktop is told at once ("Checks changed from Pixel"). A doc the inbox did not take
    /// (refused, or not yet) and one kept already (the same doc sent again) are not.
    fn note_remote_change(
        &mut self,
        device: &DeviceId,
        doc: InboxId,
        repo: Option<String>,
        what_runs: WhatRuns,
    ) -> Result<(), ServeError> {
        let Some(at) = self.store.inbox().get(&doc).and_then(InboxDoc::done_at) else {
            return Ok(());
        };
        let Some(name) = self.device_name(device) else {
            return Ok(());
        };
        let change = what_runs.change(doc, device.clone(), name, repo, at.clone());
        self.keep_remote_change(change)
    }

    /// Issue #10 follow-up: the Always of `approval`, which the desktop's switch let through
    /// from `device`, once its take added the entry (its `repoSetup` doc
    /// `<ms>-repoSetup-always-<approval>`), is kept as a remote change of the allow list.
    fn note_remote_always(
        &mut self,
        device: &DeviceId,
        approval: &InboxId,
    ) -> Result<(), ServeError> {
        let tag = format!("-repoSetup-always-{approval}");
        let Some(name) = self.device_name(device) else {
            return Ok(());
        };
        let change = self
            .store
            .inbox()
            .iter()
            .find(|(id, _)| id.as_str().ends_with(&tag))
            .and_then(|(id, doc)| {
                let at = doc.done_at()?.clone();
                remote_edit::always_change((id, doc), device.clone(), name, at)
            });
        match change {
            Some(change) => self.keep_remote_change(change),
            None => Ok(()),
        }
    }

    /// The name of paired device `device`; none when it is no longer paired.
    fn device_name(&self, device: &DeviceId) -> Option<DeviceName> {
        self.store
            .gateway()
            .devices
            .iter()
            .find(|stored| stored.id == *device)
            .map(|stored| stored.name.clone())
    }

    /// Keeps `change` in the gateway, its notice open, and tells the desktop at once; nothing
    /// when it is kept already.
    fn keep_remote_change(&mut self, change: RemoteChange) -> Result<(), ServeError> {
        let device = change.device.clone();
        let title = change.title();
        let question = QuestionId::new(format!("remote-change-{}", change.doc));
        match self
            .store
            .change_gateway(|gateway| gateway.note_change(change))
        {
            Ok(None) => return Ok(()),
            Ok(Some(_)) => {}
            Err(error) => {
                tracing::warn!(%device, %error, "a remote change could not be kept");
                return Ok(());
            }
        }
        tracing::info!(%device, %title, "a paired device changed what runs");
        self.publish();
        if let Ok(question) = question {
            self.send(Event::Notify { question, title })?;
        }
        Ok(())
    }

    /// `gateway.revoke` of `device` (issue #10 follow-up): its access ends and its notices
    /// close, then every change of a setting it made since it paired is undone
    /// (`remote_edit::revocation`): one desktop doc per setting it changed last, taken as the
    /// desktop's, a change the setting moved past since left as it stands; each kept change
    /// says what the Revoke did to it, and the desktop is told ("Pixel revoked: 2 changes
    /// undone"). An unknown device is `not_found`, and nothing is undone.
    fn revoke_device(&mut self, req: String, device: &DeviceId) -> Result<(), ServeError> {
        let before = self.store.rev();
        let Some(stored) = self
            .store
            .gateway()
            .devices
            .iter()
            .find(|stored| stored.id == *device)
            .cloned()
        else {
            return self
                .answer(req, before, Err(wire(&StoreError::NotFound)))
                .map(|_| ());
        };
        let now = self.store.now();
        let revocation = remote_edit::revocation(
            self.store.inbox(),
            &self.store.gateway().changes,
            &stored,
            &now,
        );
        let outcome = self
            .store
            .revoke_device(device)
            .map(|_| None)
            .map_err(|error| wire(&error));
        self.republish_gateway();
        if outcome.is_err() {
            return self.answer(req, before, outcome).map(|_| ());
        }
        let mut asked = Vec::new();
        for (id, doc) in revocation.restores.iter().cloned() {
            match self.store.add_inbox(id.clone(), doc) {
                Ok(_) => asked.extend(self.take(&id)),
                Err(error) => {
                    tracing::warn!(%device, %error, "a revoked change could not be undone");
                }
            }
        }
        if let Err(error) = self
            .store
            .change_gateway(|gateway| gateway.note_undone(&revocation.undone))
        {
            tracing::warn!(%device, %error, "what a revoke undid could not be kept");
        }
        let title = revocation.title(&stored.name);
        tracing::info!(%device, %title, "a paired device was revoked");
        if let Some(frame) = self.answer(req, before, outcome)? {
            self.notify(&frame, asked)?;
        }
        if let Ok(question) = QuestionId::new(format!("revoked-{device}")) {
            self.send(Event::Notify { question, title })?;
        }
        Ok(())
    }

    /// The handshake: the current snapshot, then the reply. Another protocol gets a
    /// `protocol` error and stops the engine.
    fn hello(&mut self, req: String, protocol: u32) -> Result<(), ServeError> {
        if protocol != self.config.protocol {
            let error = ServeError::ProtocolMismatch {
                engine: self.config.protocol,
                shell: protocol,
            };
            self.reply(Some(req), Err(error_of(ErrorCode::Protocol, &error)))?;
            return Err(error);
        }
        self.publish();
        self.reply(Some(req), Ok(None))
    }

    /// Folds in a fact of the engine's own; a change raises `rev` and publishes. A Run's
    /// result commits instead.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per live fact, each a few lines; the longer ones are methods"
    )]
    fn learn(&mut self, message: EngineMessage) -> Result<(), ServeError> {
        match message {
            EngineMessage::WorkResult(result) => return self.apply(&result),
            EngineMessage::ExecutorEnded(why) => {
                return Err(ServeError::Io(io::Error::other(format!(
                    "the workspace's executor ended: {why}"
                ))));
            }
            EngineMessage::Looked { req, looked } => {
                let outcome = match looked {
                    Looked::FlowIssue { key, flow, read } => self.previewed(&key, &flow, read),
                    looked => looked_outcome(looked),
                };
                return self.reply(Some(req), outcome);
            }
            EngineMessage::ConnectWork(work) => {
                let rest = self.run_connect_work(work);
                debug_assert!(rest.is_empty(), "only connect work comes this way");
            }
            EngineMessage::AccessRead { repo, read } => self.access_was_read(&repo, read),
            EngineMessage::Cloned {
                repo,
                host,
                outcome,
            } => {
                if !self.cloned(repo, &host, outcome) {
                    return Ok(());
                }
            }
            EngineMessage::HostTested { req, steps } => {
                let outcome = serde_json::to_value(HostTestResult::of(steps))
                    .map(Some)
                    .map_err(|error| wire(&StoreError::Io(error.into())));
                return self.reply(Some(req), outcome);
            }
            EngineMessage::PortsRead {
                batch,
                listening,
                up,
            } => {
                // Read by the dispatch at the next commit; nothing is shown of it.
                if self.batches.runs(&batch) {
                    self.ports.learn_read(listening, &up);
                }
                return Ok(());
            }
            EngineMessage::SessionsRead(sessions, stalled) => {
                // Issue #102: shown, never stored; a set the HUD already has is no new snapshot.
                // Issue #132: the stalled ones are the dispatch's, never shown.
                let moved = self.stalled != stalled;
                if self.live.sessions == sessions && !moved {
                    return Ok(());
                }
                self.live.sessions = sessions;
                self.stalled = stalled;
                // A session that stalled or woke changes which starts have a free place: each
                // task settles again and dispatches.
                if moved {
                    self.batches.tell_each(Vec::new(), &self.store);
                }
            }
            EngineMessage::Waits { item, wait } => {
                // Bounded resources: shown, never stored; the same wait again is no snapshot.
                let before = match wait {
                    Some(wait) => self.live.waits.insert(item, wait),
                    None => self.live.waits.remove(&item),
                };
                if before == wait {
                    return Ok(());
                }
            }
            EngineMessage::SweepDue => {
                self.sweep();
                return Ok(());
            }
            EngineMessage::Swept(seen) => self.swept(&seen),
            EngineMessage::CallWaits { waiter, host } => {
                // Bounded resources: shown, never stored; the same wait again is no snapshot.
                let before = match &host {
                    Some(host) => self.live.call_waits.insert(waiter, host.clone()),
                    None => self.live.call_waits.remove(&waiter),
                };
                if before == host {
                    return Ok(());
                }
            }
            EngineMessage::HostsAwaited { batch, hosts } => {
                // A stale batch's set, sent before its task was aborted, is not the live one's.
                if !self.batches.runs(&batch) {
                    return Ok(());
                }
                // Each task's own set, the live fact their union: no task's word drops another's.
                if hosts.is_empty() {
                    self.awaited_by.remove(&batch);
                } else {
                    self.awaited_by.insert(batch, hosts);
                }
                let awaited: BTreeSet<HostName> =
                    self.awaited_by.values().flatten().cloned().collect();
                if self.live.awaited == awaited {
                    return Ok(());
                }
                self.live.awaited = awaited;
            }
            EngineMessage::HostChanged(event) => {
                // A host removed since the event was sent is not shown any more.
                if self.store.hosts().get(event.host()).is_none() {
                    return Ok(());
                }
                let scanned = matches!(*event, HostEvent::Scanned(..));
                let roomed = matches!(*event, HostEvent::Roomed(..));
                // A helper connect: its client is set and its clones scanned before its state
                // turns `ok`, so the sweep reads it now (bounded resources, Task 13).
                if matches!(*event, HostEvent::StateChanged(_, HostState::Ok))
                    && self
                        .live
                        .hosts
                        .get(event.host())
                        .is_none_or(|facts| facts.state != HostState::Ok)
                {
                    self.sweep();
                }
                let host = event.host().clone();
                let facts = self.live.hosts.entry(event.host().clone()).or_default();
                let before = facts.clone();
                facts.apply(*event);
                // Bounded resources: a room read changes the snapshot only when what the HUD
                // shows of it moved (`RoomView`, rounded); the raw read is kept for the dispatch.
                let changed = if roomed {
                    shown_room(&before) != shown_room(facts)
                } else {
                    *facts != before
                };
                // A floor that holds or frees the machine changes where a start may go, as a
                // machine that came up or went down does.
                let moved = before.state.takes_starts() != facts.state.takes_starts()
                    || room_hold(&before) != room_hold(facts);
                if scanned && changed {
                    self.read_found_clones();
                }
                // Any scan, not only one that changed: git writes a clone's folder long before
                // it ends, so a scan while it ran may list it already (issue #74), and the scan
                // after it landed then changes nothing. That scan still lands it.
                let landed = scanned && self.clones_scanned(&host);
                if !changed && !landed {
                    return Ok(());
                }
                // A machine that came up or went down changes where a start may go (P3 Task 7):
                // each task settles again, and its dispatch reads the machines anew.
                if moved {
                    self.batches.tell_each(Vec::new(), &self.store);
                }
            }
            EngineMessage::GithubChanged(github) => {
                if self.live.github == github {
                    return Ok(());
                }
                // P5-C15: back to `ok` (a limit lifted, GitHub answers again): a push right
                // that a limit or an outage held back is read again.
                let back = github == GithubState::Ok;
                self.live.github = github;
                if back {
                    self.read_unknown_access();
                }
            }
            EngineMessage::Remote(outcome) => return self.remote_done(*outcome),
            EngineMessage::RemoteTick => {
                if self.store.gateway().settings.enabled {
                    self.read_tailscale(None);
                }
                return Ok(());
            }
            EngineMessage::JoinRead(read) => return self.joins_read(&read),
            EngineMessage::CandidatesFound(candidates) => {
                if self.live.host_candidates == candidates {
                    return Ok(());
                }
                self.live.host_candidates = candidates;
            }
            EngineMessage::ToolActed { host, no, action } => {
                if !self.tool_runs.takes(&host, action.tool, no) {
                    // An ended or dropped run's late word, or a machine gone since.
                    return Ok(());
                }
                if !action.state.runs() {
                    // Only the kind of the end: a failure's reason is a line of the program's
                    // output (it may hold a sign-in address or a one-time code), so neither it
                    // nor the tail is logged. The HUD shows the reason.
                    tracing::info!(%host, tool = ?action.tool, state = ended_kind(&action.state), "tool action ended");
                    self.tool_runs.ended(&host, action.tool);
                    if action.state == ToolActionState::Done {
                        // D6: what the install or the sign-in changed shows at once.
                        let _ = self.hosts.rescan(&host);
                    }
                }
                self.set_tool_action(&host, action);
            }
        }
        // Before the first snapshot a fact only waits for it: the shell reads none yet.
        if self.greeted {
            self.store.advance();
            self.publish();
        }
        Ok(())
    }

    /// A host's scan that changed its facts: the live Run reads again each Item `blocked` for
    /// no local clone whose repository a host now holds a clone of (`rules::clones_found`;
    /// nothing while it awaits its Board commit, which asks it itself). The hosts' slots hold
    /// the scan already: a slot is written before its event is sent.
    fn read_found_clones(&mut self) {
        let clones = self.clones();
        let state = self.store.state();
        let work: Vec<Work> = self
            .batches
            .tasks
            .keys()
            .flat_map(|batch| {
                let seen = view(state, &Focus::of_task(batch));
                rules::clones_found(&seen, self.batches.board_commit(batch), &clones)
            })
            .collect();
        if work.is_empty() {
            return;
        }
        tracing::info!(
            items = work.len(),
            "a scan found the clone of a blocked Item: read again"
        );
        // A read again is a step change the pause holds (P3 Task 5): it waits in the store.
        let mut patch = rules::held_out(
            state,
            self.store.inbox(),
            &self.store.now(),
            Patch {
                work,
                ..Patch::default()
            },
        );
        let work = std::mem::take(&mut patch.work);
        // The scan's own publish (the caller's) shows it.
        if patch.state.is_some() {
            self.commit(patch);
        }
        if !work.is_empty() {
            self.batches.tell_work(work, &self.store);
        }
    }

    /// `flow.preview` (user-flow P4 Task 3, board 3.7, D22): the flow `flow` of the connected
    /// repository `repo` on the issue `reference` (`#n`, `owner/repo#n` or its link, in that
    /// repository). The issue is read beside the actor ([`Lookup::FlowIssue`]); its answer
    /// builds the reply (`flow::preview_issue`): nothing runs, nothing is rated, nothing
    /// commits. `invalid` for a repository not connected or a reference that is no issue of
    /// it; `not_found` for a flow the repository does not have.
    fn preview_flow(
        &mut self,
        req: String,
        repo: &str,
        flow: FlowId,
        reference: &str,
    ) -> Result<(), ServeError> {
        let connected = RepoName::new(repo).ok().and_then(|name| {
            self.store
                .state()
                .repos
                .keys()
                .find(|known| known.as_str().eq_ignore_ascii_case(name.as_str()))
                .cloned()
        });
        let Some(repo) = connected else {
            let refusal = error_of(
                ErrorCode::Invalid,
                &format!("not a connected repository: {repo}"),
            );
            return self.reply(Some(req), Err(refusal));
        };
        let key = crate::domain::request::issue_ref(reference)
            .filter(|named| {
                named
                    .repo
                    .as_ref()
                    .is_none_or(|named| named.as_str().eq_ignore_ascii_case(repo.as_str()))
            })
            .map(|named| IssueKey {
                repo: repo.clone(),
                number: named.n,
            });
        let Some(key) = key else {
            let refusal = error_of(
                ErrorCode::Invalid,
                &format!("not an issue of {repo}: {reference}"),
            );
            return self.reply(Some(req), Err(refusal));
        };
        let known = flow::every_flow(self.store.state(), self.store.inbox(), Some(&repo));
        if !known.contains_key(&flow) {
            let refusal = error_of(ErrorCode::NotFound, &format!("{repo} has no flow {flow}"));
            return self.reply(Some(req), Err(refusal));
        }
        self.look_up(req, Lookup::FlowIssue { key, flow });
        Ok(())
    }

    /// The reply to a `flow.preview` whose issue read came to `read` (see
    /// [`Self::preview_flow`]): no state changes.
    fn previewed(
        &self,
        key: &IssueKey,
        flow: &FlowId,
        read: Result<Option<Box<crate::domain::Issue>>, ReadError>,
    ) -> Outcome {
        let issue = match read {
            Ok(Some(issue)) => issue,
            Ok(None) => {
                return Err(error_of(ErrorCode::NotFound, &format!("no issue {key}")));
            }
            Err(ReadError::Wait(state)) => return Err(error_of(ErrorCode::Io, &held_back(&state))),
            Err(ReadError::Permanent(reason)) => {
                return Err(error_of(ErrorCode::Invalid, &reason));
            }
        };
        let labels: Vec<String> = issue
            .labels
            .nodes
            .into_iter()
            .map(|label| label.name)
            .collect();
        let preview = flow::preview_issue(
            self.store.state(),
            self.store.inbox(),
            (&key.repo, flow),
            key,
            (&issue.title, &labels),
        );
        serde_json::to_value(preview)
            .map(Some)
            .map_err(|error| wire(&StoreError::Io(error.into())))
    }

    /// `prompt.get` (P4 Task 10, D15): one step's prompt at a repository or My defaults
    /// (`domain::prompt::view`); a reply only, no commit. `not_found` with the reason when there
    /// is no such prompt.
    fn read_prompt(
        &self,
        repo: &str,
        flow: &FlowId,
        step: &StepKey,
        which: PromptWhich,
        below: bool,
    ) -> Outcome {
        let scope = prompt::PromptScope::of_word(repo).ok_or_else(|| {
            error_of(
                ErrorCode::NotFound,
                &format!(
                    "{repo} is not a repository or {}",
                    prompt::MY_DEFAULTS_SCOPE
                ),
            )
        })?;
        let view = prompt::view(
            self.store.state(),
            self.store.inbox(),
            &scope,
            flow,
            step,
            which,
            below,
        )
        .map_err(|why| error_of(ErrorCode::NotFound, &why))?;
        serde_json::to_value(view)
            .map(Some)
            .map_err(|error| wire(&StoreError::Io(error.into())))
    }

    /// `flows.export` (P4 Task 11): the repository's own flows (`flow::own_layer`: the accepted
    /// flow file's and its own layer's, every flow and label rule, never step 2) in the flow
    /// file's format; with `flow`, that flow alone. A reply only, no commit.
    fn export_flows(&self, repo: &str, flow: Option<&FlowId>) -> Outcome {
        let repo = repo_named(repo)?;
        json_result(&flow::FlowsExport {
            text: self.export_text(&repo, flow)?,
        })
    }

    /// The flow file text of `repo`'s own flows (or of its flow `flow` alone).
    fn export_text(&self, repo: &RepoName, flow: Option<&FlowId>) -> Result<String, ProtocolError> {
        let (state, inbox) = (self.store.state(), self.store.inbox());
        let mut content = flow_file::FileContent::from_layer(&flow::own_layer(state, inbox, repo));
        if let Some(flow) = flow {
            if !flow::has_flow(state, inbox, repo.as_str(), flow) {
                return Err(error_of(
                    ErrorCode::NotFound,
                    &format!("{repo} has no flow {flow}"),
                ));
            }
            content.flows.retain(|id, _| id == flow);
            content.label_rules = None;
        }
        Ok(flow_file::write(&content))
    }

    /// `flows.compare` (P4 Task 11): each value of `repo`'s flow `flow` that differs from the
    /// built-in flow of its kind (a built-in flow: itself). A reply only, no commit.
    fn compare_flow(&self, repo: &str, flow: &FlowId) -> Outcome {
        let repo = repo_named(repo)?;
        let (state, inbox) = (self.store.state(), self.store.inbox());
        if !flow::has_flow(state, inbox, repo.as_str(), flow) {
            return Err(error_of(
                ErrorCode::NotFound,
                &format!("{repo} has no flow {flow}"),
            ));
        }
        let resolved = flow::flow_of(state, inbox, repo.as_str(), flow);
        let built_in = flow::built_in_flows()
            .iter()
            .find(|built| built.id == *flow)
            .or_else(|| {
                flow::built_in_flows()
                    .iter()
                    .find(|built| built.kind == resolved.kind)
            })
            .ok_or_else(|| {
                error_of(ErrorCode::NotFound, &format!("no built-in flow for {flow}"))
            })?;
        json_result(&flow_history::compare(&resolved, built_in))
    }

    /// `flows.restore` (P4 Task 11, Ruling R9): what restoring `repo`'s saved version `version`
    /// would change from now, every flow it would drop named; no layer (no prompt text).
    fn restore_change(&self, repo: &str, version: &InboxId) -> Outcome {
        let repo = repo_named(repo)?;
        let (state, inbox) = (self.store.state(), self.store.inbox());
        let layer = flow_file::version_layer(inbox, &repo, version)
            .ok_or_else(|| error_of(ErrorCode::NotFound, &flow_file::no_version(&repo, version)))?;
        let (changes, new_commands) = flow_file::change_from_now(state, inbox, &repo, layer);
        json_result(&flow::FlowsChange {
            changes,
            new_commands,
            left_out: Vec::new(),
            layer: None,
        })
    }

    /// `flows.save` (P4 Task 11, D19): a connected repository's own flows saved to it as a PR,
    /// by a task of its own (`work::flow_file::save`), whose answer comes on the actor's queue.
    fn save_flows(&mut self, req: String, repo: &str) -> Result<(), ServeError> {
        let connected = RepoName::new(repo)
            .ok()
            .filter(|repo| self.store.state().repos.contains_key(repo));
        let Some(repo) = connected else {
            let refusal = error_of(
                ErrorCode::Invalid,
                &format!("not a connected repository: {repo}"),
            );
            return self.reply(Some(req), Err(refusal));
        };
        let text = match self.export_text(&repo, None) {
            Ok(text) => text,
            Err(refusal) => return self.reply(Some(req), Err(refusal)),
        };
        let order = crate::work::flow_file::SaveOrder {
            repo,
            text,
            write_guard: self.config.write_guard,
        };
        self.look_up(req, Lookup::SaveFlows(Box::new(order)));
        Ok(())
    }

    /// Commits the gateway's new settings and, when given, "pair by itself" and "Paired devices
    /// can change commands and instructions" (issue #10); a field left out stays as stored, so
    /// the section's Apply (the switches alone) never undoes a `remote.on` in flight. A change
    /// of the settings ends what the old ones' listener showed, and the gateway reads the new
    /// ones. A change of a switch alone is no new start (D7).
    fn set_gateway(
        &mut self,
        enabled: Option<bool>,
        port: Option<u16>,
        pair_by_itself: Option<bool>,
        devices_change_what_runs: Option<bool>,
    ) -> Outcome {
        let stored = self.store.gateway().settings;
        let settings = GatewaySettings::new(
            enabled.unwrap_or(stored.enabled),
            port.unwrap_or(stored.port()),
        )
        .map_err(|refusal| wire(&StoreError::Invalid(refusal.to_string())))?;
        self.store
            .change_gateway(|gateway| {
                gateway.settings = settings;
                if let Some(on) = pair_by_itself {
                    gateway.pair_by_itself = on;
                }
                if let Some(on) = devices_change_what_runs {
                    gateway.devices_change_what_runs = on;
                }
                // The same settings again commit too.
                true
            })
            .map_err(|error| wire(&error))?;
        self.republish_gateway();
        Ok(None)
    }

    /// Makes the pending pairing, replacing any before it, and answers with its code, good for
    /// 10 minutes, and the pair address the QR code shows (D5): none while Tailscale gives no
    /// DNS name. Nothing is stored.
    fn ask_pairing(&mut self) -> Outcome {
        let bits = random::<5>().map_err(|error| {
            error_of(
                ErrorCode::Io,
                &format!("the system's random source failed: {error}"),
            )
        })?;
        let pairing = Pairing::new(&self.store.now(), PairingCode::from_bits(bits));
        let result = GatewayPairResult {
            code: pairing.code().as_str().to_owned(),
            expires_at: pairing.expires_at().clone(),
            url: self
                .live
                .gateway
                .tailnet
                .dns_name
                .as_deref()
                .map(|dns_name| pair_url(dns_name, pairing.code())),
        };
        self.pairing = Some(pairing);
        serde_json::to_value(result)
            .map(Some)
            .map_err(|error| wire(&StoreError::Io(error.into())))
    }

    /// Takes what the gateway asks or tells besides its clients' requests.
    fn gateway(&mut self, message: GatewayMessage) {
        match message {
            GatewayMessage::Join { ticket, answer } => self.take_join(ticket, answer),
            GatewayMessage::Ask {
                code,
                user_agent,
                asked,
                verdict,
            } => self.open_ask(code.expose(), user_agent.as_deref(), asked, verdict),
            GatewayMessage::AskEnded(id) => {
                self.verdicts.remove(&id);
                if self.end_ask(&id).is_some() {
                    self.publish_live();
                }
            }
            GatewayMessage::Seen(id) => match self.store.device_seen(&id, &self.store.now()) {
                Ok(Some(_)) if self.greeted => {
                    self.publish();
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(device = %id, %error, "a device's sight did not commit");
                }
            },
            GatewayMessage::Revoke(id) => {
                if self.forget_device(&id) && self.greeted {
                    self.publish();
                }
            }
            GatewayMessage::Changed { start_no, status } => {
                // A report queued behind turning the gateway off is of a listener that is going:
                // an off gateway makes no further try that would correct it.
                if !self.store.gateway().settings.enabled {
                    return;
                }
                if self.live.gateway.changed(start_no, status) && self.greeted {
                    self.store.advance();
                    self.publish();
                }
            }
            GatewayMessage::Connected { start_no, devices } => {
                // As a listener's report: an off gateway's sockets are closing, and its new start
                // cleared what they showed.
                if !self.store.gateway().settings.enabled {
                    return;
                }
                if self.live.gateway.connected(start_no, devices) && self.greeted {
                    self.store.advance();
                    self.publish();
                }
            }
        }
    }

    /// Takes a join (D3). One that the channel, its peer, its login header or the switch
    /// refuses is answered at once and reads nothing. The others wait for one fresh `tailscale
    /// status` read, started here when none runs: joins that come while it runs share it.
    fn take_join(&mut self, ticket: JoinTicket, answer: oneshot::Sender<JoinAnswer>) {
        let logins: Vec<&str> = ticket.logins.iter().map(String::as_str).collect();
        let switch_on = self.store.gateway().pair_by_itself;
        if let Err(refusal) =
            may_read_for_a_join(ticket.channel, ticket.peer_is_tailscale, &logins, switch_on)
        {
            tracing::info!(?refusal, "a join pairs nothing by itself");
            let _ = answer.send(Err(refusal));
            return;
        }
        let reading = !self.joins.is_empty();
        self.joins.push((ticket, answer));
        if reading {
            return;
        }
        let tailnet = Arc::clone(&self.tailnet);
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            // Dropped at the wait's end, the call's child is killed (`kill_on_drop`).
            let read = match tokio::time::timeout(JOIN_READ_WAIT, tailnet.status()).await {
                Ok(Ok(text)) => parse_status(&text),
                Ok(Err(error)) => Err(error.failure().reason),
                Err(_) => Err(format!(
                    "tailscale status did not answer in {} s",
                    JOIN_READ_WAIT.as_secs()
                )),
            };
            if let Some(queue) = queue.upgrade() {
                let message = EngineMessage::JoinRead(read);
                let _ = queue.send(Inbound::Engine(message)).await;
            }
        });
    }

    /// Judges every waiting join on the fresh read (D3): one that passes `may_pair_by_itself`
    /// pairs by itself; a failed read pairs none of them (no fall back on an older read). The
    /// read is a fresh fact for the section too (D9). Each device that paired by itself is
    /// announced on the desktop: one notification "<name> paired by itself" (D15; its click
    /// shows the window, as no Question is open for it).
    fn joins_read(&mut self, read: &Result<TailnetFacts, String>) -> Result<(), ServeError> {
        let before = self.store.rev();
        let live_before = self.live.gateway.clone();
        let joins = std::mem::take(&mut self.joins);
        match read {
            Ok(facts) => self.live.gateway.tailnet = facts.clone(),
            Err(reason) => tracing::warn!(%reason, "a join's tailscale status read failed"),
        }
        let mut announced = Vec::new();
        for (ticket, answer) in joins {
            let logins: Vec<&str> = ticket.logins.iter().map(String::as_str).collect();
            let judged = read
                .as_ref()
                .map_err(|_| JoinRefusal::StatusUnread)
                .and_then(|facts| {
                    may_pair_by_itself(
                        facts,
                        ticket.channel,
                        ticket.peer_is_tailscale,
                        &logins,
                        ticket.source,
                        self.store.gateway().pair_by_itself,
                    )
                });
            if let Err(refusal) = judged {
                tracing::info!(?refusal, "a join pairs nothing by itself");
                let _ = answer.send(Err(refusal));
                continue;
            }
            // No answer when the device could not be committed: the socket closes `failed`.
            let Some((token, id, name)) = self.pair_by_itself(ticket.user_agent.as_deref()) else {
                continue;
            };
            // Announced only when its socket still waits for the answer; one that closed since
            // is forgotten here, unnamed. A socket that then fails to send the token revokes
            // its device itself (`GatewayPort::revoke`), after this announcement.
            let announce = (id.clone(), name.clone());
            match answer.send(Ok((token, id, name))) {
                Ok(()) => announced.push(announce),
                Err(Ok((_, id, _))) => {
                    self.forget_device(&id);
                }
                Err(Err(_)) => {}
            }
        }
        if self.store.rev() != before {
            self.publish();
        } else if self.live.gateway != live_before {
            self.publish_live();
        }
        for (id, name) in announced {
            let Ok(question) = QuestionId::new(format!("paired-{id}")) else {
                continue;
            };
            self.send(Event::Notify {
                question,
                title: format!("{name} paired by itself"),
            })?;
        }
        Ok(())
    }

    /// Pairs a device by itself (D3, D18): named from its browser by the fixed lists (D6); the
    /// oldest device paired by itself under the same name goes once 8 of them are paired. The
    /// new device commits first and the oldest goes after, so a commit that fails replaces
    /// nobody (its name is read as if the oldest were gone already). None when the device
    /// could not be committed.
    fn pair_by_itself(&mut self, user_agent: Option<&str>) -> Option<Paired> {
        let base = device_name_of(user_agent, &[]);
        let replaced = self.store.gateway().replaced_by_a_join(&base);
        let name = device_name_of(user_agent, &self.taken_names_but(replaced.as_ref()));
        let paired = self.commit_device(name, PairedBy::Itself)?;
        if let Some(oldest) = replaced {
            match self.store.revoke_device(&oldest) {
                Ok(_) => {
                    tracing::info!(device = %oldest, "a device paired by itself is replaced");
                    self.republish_gateway();
                }
                Err(error) => {
                    tracing::warn!(device = %oldest, %error, "a device paired by itself stays");
                }
            }
        }
        Some(paired)
    }

    /// The names a new device may not take (D6): every paired device's and every open ask's.
    fn taken_names(&self) -> Vec<DeviceName> {
        self.taken_names_but(None)
    }

    /// [`Self::taken_names`], but the name of device `left_out` (one that is about to go) is
    /// free.
    fn taken_names_but(&self, left_out: Option<&DeviceId>) -> Vec<DeviceName> {
        let paired = self
            .store
            .gateway()
            .devices
            .iter()
            .filter(|device| Some(&device.id) != left_out)
            .map(|device| &device.name);
        let asked = self.live.gateway.asks.iter().map(|ask| &ask.name);
        paired.chain(asked).cloned().collect()
    }

    /// Takes a code a device sent (D5, D15): with [`MAX_ASKS`] asks open it is `busy` and the
    /// code is not read; else a right code for the pending pairing makes a pairing ask, named
    /// from the browser (D6), which waits for PAIR. A wrong code makes nothing.
    fn open_ask(
        &mut self,
        code: &str,
        user_agent: Option<&str>,
        asked: oneshot::Sender<AskAnswer>,
        verdict: oneshot::Sender<Verdict>,
    ) {
        let now = self.store.now();
        let expired = self.drop_expired_asks(&now);
        let made = may_ask(&self.live.gateway.asks).and_then(|()| {
            self.pairing
                .as_mut()
                .ok_or(PairRefusal::Wrong)?
                .try_code(code, &now)
        });
        if let Err(refusal) = made {
            let _ = asked.send(Err(refusal));
            if expired {
                self.publish_live();
            }
            return;
        }
        let Ok(bits) = random::<8>() else {
            tracing::warn!("the system's random source failed: no ask made");
            return;
        };
        let id = AskId::from_bytes(bits);
        let name = device_name_of(user_agent, &self.taken_names());
        if asked.send(Ok((id.clone(), name.clone()))).is_ok() {
            self.live
                .gateway
                .asks
                .push(PairingAsk::new(id.clone(), name, &now));
            self.verdicts.insert(id, verdict);
        }
        self.publish_live();
    }

    /// `gateway.answer` (D4, D15): PAIR pairs the asking device "with a code" and hands its
    /// socket the token; DENY closes it `4403 denied`. Either ends the ask. An ask that ended,
    /// or is past its 10 minutes, is `not_found`.
    fn answer_ask(&mut self, req: String, ask: &AskId, pair: bool) -> Result<(), ServeError> {
        let before = self.store.rev();
        let expired = self.drop_expired_asks(&self.store.now());
        // An ask past its 10 minutes keeps its way to the socket: the socket's own timer ends it
        // `expired` and says so.
        let open = self
            .end_ask(ask)
            .and_then(|ended| Some((ended, self.verdicts.remove(ask)?)));
        let Some((ended, verdict)) = open else {
            if expired {
                self.publish_live();
            }
            let refusal = error_of(ErrorCode::NotFound, &format!("no open pairing ask {ask}"));
            return self.reply(Some(req), Err(refusal));
        };
        let outcome = if pair {
            match self.commit_device(ended.name, PairedBy::Code) {
                Some(paired) => {
                    // The socket closed meanwhile: nobody holds the token (RB-26).
                    if let Err(Verdict::Paired((_, id, _))) = verdict.send(Verdict::Paired(paired))
                    {
                        self.forget_device(&id);
                    }
                    Ok(None)
                }
                None => Err(error_of(ErrorCode::Io, &"the device could not be paired")),
            }
        } else {
            let _ = verdict.send(Verdict::Denied);
            Ok(None)
        };
        if self.store.rev() == before {
            self.publish_live();
        }
        self.answer(req, before, outcome).map(drop)
    }

    /// Removes ask `id` from the open ones; the ask, when it was open.
    fn end_ask(&mut self, id: &AskId) -> Option<PairingAsk> {
        let asks = &mut self.live.gateway.asks;
        let at = asks.iter().position(|ask| ask.id == *id)?;
        Some(asks.remove(at))
    }

    /// Removes the asks past their 10 minutes from the open ones (their sockets end them at the
    /// same time, and say so); whether any went.
    fn drop_expired_asks(&mut self, now: &Timestamp) -> bool {
        let asks = &mut self.live.gateway.asks;
        let before = asks.len();
        asks.retain(|ask| ask.waits_at(now));
        asks.len() != before
    }

    /// Ends every ask (D15): a new start of the gateway, `remote.off`. Each socket sees its
    /// verdict's way go and closes.
    fn end_every_ask(&mut self) {
        self.live.gateway.asks.clear();
        self.verdicts.clear();
    }

    /// Forgets device `id`, which paired but whose token never reached its socket (RB-26), and
    /// hands the gateway the devices left; whether that committed (`false` when the device is
    /// gone already).
    fn forget_device(&mut self, id: &DeviceId) -> bool {
        match self.store.revoke_device(id) {
            Ok(_) => {
                tracing::info!(device = %id, "a device whose token never reached it is forgotten");
                self.republish_gateway();
                true
            }
            Err(StoreError::NotFound) => false,
            Err(error) => {
                tracing::warn!(device = %id, %error, "a device whose token never reached it stays");
                false
            }
        }
    }

    /// Commits a new device called `name`, with a new token and id, and hands the gateway the
    /// devices; none when the token could not be drawn or the device not committed, so no
    /// token goes out whose hash the store does not hold.
    fn commit_device(&mut self, name: DeviceName, paired_by: PairedBy) -> Option<Paired> {
        let now = self.store.now();
        let (token, id) = match (random::<32>(), random::<8>()) {
            (Ok(token), Ok(id)) => (Token::from_bytes(token), DeviceId::from_bytes(id)),
            (Err(error), _) | (_, Err(error)) => {
                tracing::warn!(%error, "the system's random source failed: no device paired");
                return None;
            }
        };
        let device = Device {
            id: id.clone(),
            name: name.clone(),
            paired_by,
            token_hash: token.hash(),
            paired_at: now.clone(),
            last_seen_at: now,
        };
        if let Err(error) = self.store.pair_device(device) {
            tracing::warn!(%error, "a paired device did not commit");
            return None;
        }
        self.republish_gateway();
        tracing::info!(device = %id, ?paired_by, "a device paired");
        Some((token, id, name))
    }

    /// The Tailscale-only channel's socket: `<data>/remote/gateway.sock` (D1).
    fn socket_path(&self) -> PathBuf {
        crate::gateway::socket_path(self.store.dir())
    }

    /// The socket the gateway listens on beside its port: while it is on and the channel is
    /// `socket`.
    fn socket(&self) -> Option<PathBuf> {
        (self.store.gateway().settings.enabled && self.live.gateway.channel == Channel::Socket)
            .then(|| self.socket_path())
    }

    /// The channel of the program found now (D17), the socket's when its path fits the
    /// system's limit (D1); else `loopback`, with the line that says why.
    fn update_channel(&mut self, found: Option<Channel>) {
        let (channel, note) = match found {
            Some(Channel::Socket) => {
                let path = self.socket_path();
                if path.as_os_str().len() < SOCKET_PATH_LIMIT {
                    (Channel::Socket, None)
                } else {
                    (
                        Channel::Loopback,
                        Some(format!(
                            "The socket path {} is longer than {} bytes. Jarvis serves on the loopback port: a new device waits for PAIR.",
                            path.display(),
                            SOCKET_PATH_LIMIT - 1
                        )),
                    )
                }
            }
            Some(Channel::Loopback) | None => (Channel::Loopback, None),
        };
        self.live.gateway.channel = channel;
        self.live.gateway.channel_note = note;
    }

    /// Binds the Tailscale-only channel's socket before `serve` names it (review I2), when the
    /// channel is `socket` and the gateway does not serve that socket already; the gateway
    /// takes it once the turn-on commits. A socket that cannot be made stops the turn-on before
    /// Tailscale is touched.
    fn prepare_socket(&mut self) -> Result<(), ProtocolError> {
        if self.live.gateway.channel != Channel::Socket {
            return Ok(());
        }
        let path = self.socket_path();
        if self.gateway_settings.borrow().socket.as_ref() == Some(&path) {
            return Ok(());
        }
        let mut handoff = self
            .socket_handoff
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A turn-on still in flight bound it already: a second one serves the same socket
        // (re-review 1, issue 1).
        if handoff
            .as_ref()
            .is_some_and(|prepared| prepared.path() == path)
        {
            return Ok(());
        }
        let prepared = crate::gateway::prepare_socket(&path).map_err(|reason| {
            error_of(
                ErrorCode::Invalid,
                &format!(
                    "Jarvis cannot make its socket for Tailscale: {reason}. Nothing changed in Tailscale."
                ),
            )
        })?;
        *handoff = Some(prepared);
        Ok(())
    }

    /// Jarvis's serve target and what tells its handler, as the actor knows them now.
    fn judge(&self) -> Judge {
        let port = self.store.gateway().settings.port();
        Judge {
            target: match self.live.gateway.channel {
                Channel::Socket => ServeTarget::Socket(self.socket_path()),
                Channel::Loopback => ServeTarget::Loopback(port),
            },
            gateway_port: port,
            served: matches!(self.live.gateway.serve, ServeView::On { .. }),
        }
    }

    /// Asks the Tailscale task to remove Jarvis's own serve handler, when Tailscale holds one
    /// while the Remote HUD is off. It judges the handler by the rule of `remote.off`.
    fn remove_our_old_handler(&mut self) {
        self.update_channel(self.tailnet.channel());
        let judge = self.judge();
        let _ = self.remote.send(RemoteCommand::RemoveOurs { judge });
    }

    /// Reads Tailscale (D9): its status, and Jarvis's serve handler while the Remote HUD is
    /// on; `req` (a `remote.check`) is answered once the read is in.
    fn read_tailscale(&mut self, req: Option<String>) {
        self.update_channel(self.tailnet.channel());
        let judge = self.store.gateway().settings.enabled.then(|| self.judge());
        let _ = self.remote.send(RemoteCommand::Read { req, judge });
    }

    /// Folds in what a Tailscale command came to, and answers its request: a turn-on that
    /// served commits the gateway on, a turn-off commits it off; a refusal changes nothing
    /// stored.
    fn remote_done(&mut self, outcome: RemoteOutcome) -> Result<(), ServeError> {
        let before = self.store.rev();
        let live_before = self.live.gateway.clone();
        self.update_channel(outcome.channel);
        if let Some(facts) = outcome.facts {
            self.live.gateway.tailnet = facts;
        }
        if let Some(serve) = outcome.serve {
            self.live.gateway.serve = serve;
        }
        let commit = match (outcome.done, &outcome.result) {
            (Done::On, Ok(())) => Some(true),
            (Done::Off, _) => Some(false),
            (Done::Read, _) if outcome.funnel_off => Some(false),
            _ => None,
        };
        let mut stored = Ok(());
        if let Some(enabled) = commit {
            let settings = self.store.gateway().settings;
            if settings.enabled != enabled {
                stored = GatewaySettings::new(enabled, settings.port())
                    .map_err(|refusal| wire(&StoreError::Invalid(refusal.to_string())))
                    .and_then(|settings| {
                        self.store
                            .set_gateway(settings, None)
                            .map(drop)
                            .map_err(|error| wire(&error))
                    });
            }
        }
        // `remote.off` ends every pairing ask (D15), whatever the gateway was.
        if outcome.done == Done::Off {
            self.end_every_ask();
        }
        // A turn-on that did not commit leaves no socket bound for it (its file goes).
        if outcome.done == Done::On && commit.is_none() {
            self.socket_handoff
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
        }
        // A channel the read changed is a new start too (the socket comes or goes).
        self.republish_gateway();
        if self.store.rev() == before && self.live.gateway != live_before {
            self.publish_live();
        }
        let Some(req) = outcome.req else {
            return Ok(());
        };
        let answer = stored.and(
            outcome
                .result
                .map(|()| None)
                .map_err(|failure| error_of(ErrorCode::Invalid, &failure.reason)),
        );
        self.answer(req, before, answer).map(drop)
    }

    /// Hands the gateway the settings and devices the store holds now, each only when it
    /// changed. New settings are a new start: what the old ones' listener showed ends, and a
    /// report of an older start is dropped from now on, and every pairing ask ends (its
    /// listener closes, or its socket may no longer be the one Tailscale serves).
    fn republish_gateway(&mut self) {
        let socket = self.socket();
        let settings = self.store.gateway().settings;
        let mut started = None;
        self.gateway_settings.send_if_modified(|was| {
            if was.settings == settings && was.socket == socket {
                return false;
            }
            *was = GatewayStart {
                start_no: was.start_no + 1,
                settings,
                socket,
            };
            started = Some(was.start_no);
            true
        });
        if let Some(start_no) = started {
            self.live.gateway.reset(start_no);
            self.end_every_ask();
        }
        let auths = self.store.gateway().auths();
        self.devices.send_if_modified(|was| {
            let changed = **was != *auths;
            if changed {
                *was = Arc::from(auths);
            }
            changed
        });
    }

    /// Takes the inbox doc `id` (`rules::take_with`, on the view of its batch or of the loose
    /// group), then starts the task of a new batch, ends the task of each batch the commit ended,
    /// starts the loose group's task when it is needed, and hands each task the commit's work
    /// for it. The doc is in the store already, so a commit that fails leaves it untaken and the
    /// request still succeeds. A take that writes nothing (a request whose issue is read first)
    /// only hands its work on. A `request` waits for the loose group's Board commit, so its task
    /// starts first. The Questions the commit asked, for `notify`.
    fn take(&mut self, id: &InboxId) -> Vec<QuestionId> {
        if !self.store.inbox().contains_key(id) {
            return Vec::new();
        }
        self.ensure_loose(&[]);
        let Some(doc) = self.store.inbox().get(id) else {
            return Vec::new();
        };
        // Step 2 of the flows holds the rater's model and prompt (user-flow P4, D2).
        // A `repoSettings` doc moves the floor or the ceiling the rater is held within (#108);
        // a `repoSetup` doc may connect a repository.
        let sets_a_repository = matches!(
            doc,
            InboxDoc::Flows { .. }
                | InboxDoc::MyDefaults { .. }
                | InboxDoc::RepoSettings { .. }
                | InboxDoc::RepoSetup { .. }
        );
        // Issue #10 follow-up: an Always the desktop's switch let through from a paired device.
        let always_by = match doc {
            InboxDoc::Approval {
                always_by: Some(device),
                ..
            } => Some(device.clone()),
            _ => None,
        };
        // Issue #67: under the write guard Run automated QA runs nothing; the rules write its
        // "would run automated QA" line, and this is the guard's log line beside it.
        if self.batches.write_guard
            && let InboxDoc::Command {
                command: crate::domain::CommandType::RunAutomatedQa,
                item: Some(item),
                ..
            } = doc
        {
            tracing::info!(%item, "would run automated QA (write guard)");
        }
        let batches = &self.batches;
        let taking = self.in_context(|ctx| {
            rules::take_with(
                self.store.state(),
                self.store.inbox(),
                id,
                doc,
                ctx,
                &|batch| batches.board_commit(batch),
            )
        });
        let Some(taking) = taking else {
            return Vec::new();
        };
        let mut asked = Vec::new();
        match taking {
            Taking::Taken(mut patch) if patch.state.is_none() && patch.inbox.is_empty() => {
                let work = self.run_connect_work(std::mem::take(&mut patch.work));
                // Nothing to store: the store only appends its routing lines, with no rev.
                self.commit(patch);
                if !work.is_empty() {
                    self.ensure_loose(&work);
                    self.batches.tell_work(work, &self.store);
                }
            }
            Taking::Taken(patch) => {
                let work = patch.work.clone();
                let asking = patch.asked.clone();
                if self.commit(patch) {
                    let work = self.run_connect_work(work);
                    asked = asking;
                    let ended = self.batches.reap(self.store.state());
                    self.forget_ended_awaits();
                    self.ensure_loose(&work);
                    // The parked set first: the queue drops work for an Item it holds parked,
                    // and an answer can unpark the very Item its work rates.
                    self.tell_parked();
                    // A repository's step 2 next (spec §3): the next rating of it runs on its
                    // new class, effort, rung and prompt.
                    if sets_a_repository {
                        self.batches
                            .tell_all(&WorkCommand::Raters(rater_book(&self.store)), &self.store);
                    }
                    // Every taken doc settles each task again, a doc that changed no state too
                    // (Plan 3B Task 5): a `repoSettings` doc from `gate` to `auto` starts the
                    // Item that waited, a gate's No deletes a later gate's rows. `settled`
                    // commits nothing when nothing changed.
                    self.batches.tell_each(work, &self.store);
                    if ended {
                        asked.extend(self.take_waiting(true));
                    }
                    if let Some(device) = &always_by
                        && let Err(error) = self.note_remote_always(device, id)
                    {
                        tracing::warn!(%device, %error, "a remote Always could not be noted");
                    }
                }
            }
            Taking::Begins { patch, begin } => {
                if self.commit(patch) {
                    self.begin_run(begin);
                }
            }
            Taking::Stops(patch) => {
                let work = patch.work.clone();
                if self.commit(patch) {
                    self.batches.reap(self.store.state());
                    self.forget_ended_awaits();
                    self.ensure_loose(&work);
                    if self.batches.tasks.is_empty() {
                        self.awaited_by.retain(|batch, _| batch.is_workspace());
                        self.live.awaited = self.awaited_by.values().flatten().cloned().collect();
                    }
                    // The closed batch's Items left it as a close's do (Ruling R16, m4): each
                    // that joined another batch is read again by it, and every task settles.
                    self.batches.tell_each(work, &self.store);
                    // An answer that waited for the Board commit is taken: the batch is closed.
                    asked.extend(self.take_waiting(true));
                }
            }
        }
        asked
    }

    /// Runs `rules` with the context of a commit now: the hosts' clones and the facts the
    /// actor holds.
    fn in_context<R>(&self, rules: impl FnOnce(&WorkContext<'_>) -> R) -> R {
        let now = self.store.now();
        let clones = self.clones();
        let machines = self.machines();
        let failed = self.failed_clones();
        let idle = self.idle_sessions();
        rules(&WorkContext {
            wake: Wake { now: &now },
            clones: &clones,
            write_guard: self.batches.write_guard,
            ports: &self.ports,
            windows: Some(&self.windows),
            workspace: None,
            machines: &machines,
            failed_clones: &failed,
            idle_sessions: &idle,
        })
    }

    /// The Items whose agent session stands idle (issue #132, [`Actor::stalled`]): the dispatch
    /// counts no agent place for them.
    fn idle_sessions(&self) -> Vec<ItemId> {
        self.stalled.iter().cloned().collect()
    }

    /// The clones that failed and wait for Try again (P5-R39): what the dispatch holds their
    /// Items for, with git's reason.
    fn failed_clones(&self) -> Vec<crate::domain::dispatch::FailedClone> {
        self.live
            .clone_states
            .iter()
            .filter_map(|((repo, host), state)| match state {
                CloneState::Failed { reason } => Some(crate::domain::dispatch::FailedClone {
                    repo: repo.clone(),
                    host: host.clone(),
                    reason: reason.clone(),
                }),
                CloneState::Found { .. } | CloneState::Cloning | CloneState::Missing => None,
            })
            .collect()
    }

    /// The machines the dispatch reads ([`crate::protocol::machines`]): the stored hosts in the
    /// user's order with their live facts, tick and account.
    fn machines(&self) -> Vec<Machine> {
        crate::protocol::machines(self.store.hosts(), &self.live)
    }

    /// Each host's clones, the hosts in the user's order and each host's in scan order, as
    /// its last scan found them (a request's repository, `domain::request`): the hosts' own
    /// slots, which the start step waits on, not the `Live` facts, whose scan event can come
    /// after the Board result that takes a waiting request.
    fn clones(&self) -> Vec<CloneCandidate> {
        self.hosts.clone_candidates()
    }

    /// Resumes each open batch and the loose group the store holds after a restart (D13,
    /// `rules::resume_all`), once, before the first request: each task begins again with the
    /// start step, and the answers left untaken wait for its Board commit, as a booting batch's
    /// do. A boarded batch (3B-U6) commits the wait first (`rules::resuming_all`), hands out each
    /// resume the engine did not see land, and takes the docs that follow its Workers and PRs
    /// now: only new starts wait for its board. With nothing to resume, the docs are taken now,
    /// so none is lost; an open batch that cannot resume says why.
    fn resume(&mut self) {
        // P5-C15: a push right a restart lost, or no read of it ever landed (a P4 store's
        // repositories), is read again once at the start.
        self.read_unknown_access();
        let begins = rules::resume_all(self.store.state());
        let resuming = rules::resuming_all(
            self.store.state(),
            self.store.inbox(),
            &self.store.now(),
            self.batches.write_guard,
        );
        let work = resuming.as_ref().map(|patch| patch.work.clone());
        if let Some(patch) = resuming {
            self.commit(patch);
        }
        let mut any_begun = false;
        for resumed in begins {
            match resumed {
                Ok(begin) => {
                    tracing::info!(batch = %begin.batch, as_the_same_batch = begin.resumed, "an open batch resumes");
                    self.begin_run(begin);
                    any_begun = true;
                }
                Err(NotResumed::NotLive) => {}
                Err(why) => tracing::warn!(%why, "an open batch is not resumed"),
            }
        }
        // An Add work link whose read the restart lost is read again (Ruling R13).
        let lost = lost_add_work_reads(self.store.state(), self.store.inbox());
        if !self.batches.is_live(&BatchId::loose()) {
            self.ensure_loose(&lost);
            any_begun |= self.batches.is_live(&BatchId::loose());
        }
        if !lost.is_empty() {
            tracing::info!(reads = lost.len(), "Add work links are read again");
            self.batches.tell_work(lost, &self.store);
        }
        // A hand-off Item whose cause Agent ran at the upgrade to schema 9 (D5): its Agent is
        // stopped now, and the Item stays blocked until its RETRY starts it as Research.
        if let Some(stops) = crate::domain::research::migrated_stops(self.store.state()) {
            let work = stops.work.clone();
            tracing::info!(
                stops = work.len(),
                "hand-off Agents stop: hand-off is now Research"
            );
            if self.commit(stops) && !work.is_empty() {
                self.batches.tell_work(work, &self.store);
            }
        }
        // A Research Item's write the restart lost (Rulings R23 and R24 of P4): its comment is
        // checked on the issue first, its issues are looked for before any is made again. Reads
        // only: nothing to commit.
        if let Some(lost) = crate::domain::research::lost(self.store.state()) {
            tracing::info!(reads = lost.work.len(), "Research writes the restart lost");
            self.batches.tell_work(lost.work, &self.store);
        }
        // A Brainstorm Item's Make issues the restart lost (R24, R25): the issues made since
        // the answer are looked for before any part is made again. Reads only.
        if let Some(lost) = crate::domain::brainstorm::lost(self.store.state()) {
            tracing::info!(
                reads = lost.work.len(),
                "Brainstorm writes the restart lost"
            );
            self.batches.tell_work(lost.work, &self.store);
        }
        // A deep review the restart cut off fails, in every batch, closed ones too, which no
        // Board commit resumes; an ended item's worktree is cleaned up.
        let deep = self.in_context(|ctx| {
            crate::domain::deep_review::lost(self.store.state(), self.store.inbox(), ctx)
        });
        if deep != Patch::default() {
            let work = deep.work.clone();
            tracing::info!(
                clean_ups = work.len(),
                "deep reviews the restart cut off fail"
            );
            if self.commit(deep) && !work.is_empty() {
                self.batches.tell_work(work, &self.store);
            }
        }
        // An issue draft whose call or create the restart lost (D12): its call is sent again,
        // its create never (the draft is asked again).
        let drafts =
            self.in_context(|ctx| issue_draft::lost(self.store.state(), self.store.inbox(), ctx));
        if drafts != Patch::default() {
            let work = drafts.work.clone();
            tracing::info!(calls = work.len(), "issue drafts the restart lost carry on");
            if self.commit(drafts) && !work.is_empty() {
                self.batches.tell_work(work, &self.store);
            }
        }
        if let Some(work) = work {
            if !work.is_empty() {
                self.batches.tell_work(work, &self.store);
            }
            self.take_waiting(false);
        } else if !any_begun {
            // A batch that ended may have left a command that waited for it untaken: the
            // engine died between the close's commit and its `take_waiting(true)`. It is taken
            // now, as then, never replayed against the next batch's Items (Task 14 review).
            let ended = self.store.state().workspace.last().is_some();
            self.take_waiting(ended);
        }
    }

    /// Starts the task `begin` names beside the others, handed a `watch` of what it follows
    /// as the store has it now. The first task of an engine with none checks each dev server
    /// again and probes the usage window afresh.
    fn begin_run(&mut self, begin: Begin) {
        // The loose group's reader that a close starts is no new batch: the facts stand.
        if self.batches.tasks.is_empty() && !begin.batch.is_loose() {
            // A new batch starts on fresh port facts (its readers read them before they
            // settle) and probes the usage window afresh: an earlier batch's failed probe lets
            // none of its starts go unread. Its first Worker checks a dev server again when no
            // open work held its repository meanwhile (Ruling R24 stopped it and forgot the
            // check, `work::executor`).
            self.ports = PortFacts::default();
            self.windows = WindowFacts::default();
        }
        let batch = begin.batch.clone();
        let state = self.store.state();
        let (told, parked) = watch::channel(parked(state, self.store.inbox()));
        let (reading, prs) = watch::channel(Batches::prs(state, &batch));
        let (setting_up, setups) = watch::channel(setup_book(&self.store));
        let (telling, elsewhere) = watch::channel(issues_elsewhere(state, &Focus::of_task(&batch)));
        self.batches.begin(
            BatchStart {
                begin,
                parked,
                prs,
                write_guard: self.batches.write_guard,
                raters: rater_book(&self.store),
                setups,
                elsewhere,
            },
            Following {
                parked: told,
                prs: reading,
                setups: setting_up,
                elsewhere: telling,
            },
            &self.store,
        );
        self.forget_ended_awaits();
    }

    /// Forgets the hosts each task that no longer runs waited for (a closed reader, one a new
    /// begin replaced), and shows the union of the others' again.
    fn forget_ended_awaits(&mut self) {
        let batches = &self.batches;
        self.awaited_by.retain(|batch, _| batches.runs(batch));
        let awaited: BTreeSet<HostName> = self.awaited_by.values().flatten().cloned().collect();
        if self.live.awaited != awaited {
            self.live.awaited = awaited;
            if self.greeted {
                self.store.advance();
                self.publish();
            }
        }
    }

    /// Starts the loose group's task when it has none (`rules::resume` on the loose group's
    /// view: a list of its issues, followed at once).
    fn begin_loose(&mut self) {
        if self.batches.is_live(&BatchId::loose()) {
            return;
        }
        let seen = view(self.store.state(), &Focus::Loose);
        match rules::resume(&seen) {
            Ok(begin) => {
                tracing::info!("the loose group's task starts");
                self.begin_run(begin);
            }
            Err(why) => tracing::warn!(%why, "the loose group's task does not start"),
        }
    }

    /// Starts the loose group's task when it has none and is wanted: the state holds loose
    /// work or a Question the loose group asked (`loose-<k>`), a `request` doc waits for it
    /// (untaken, or asked and not yet an Item), or `work` reads a request's issue or holds a
    /// source's piece whose batch's reader ended (final review I1).
    fn ensure_loose(&mut self, work: &[Work]) {
        let state = self.store.state();
        let asked = state
            .questions
            .keys()
            .any(|id| id.as_str().starts_with(&format!("{}-", BatchId::LOOSE)));
        let waiting = self.store.inbox().values().any(|doc| {
            matches!(doc, InboxDoc::Request { item: None, done_at, question, .. }
                if done_at.is_none() || question.is_some())
        });
        let wanted = asked
            || waiting
            || work.iter().any(|piece| {
                matches!(piece, Work::ReadRequest { .. })
                    || self.batches.falls_to_loose(state, piece)
            })
            || foci(state).contains(&Focus::Loose);
        if wanted {
            self.begin_loose();
        }
    }

    /// Takes each doc that waited for the live Run's Board commit, which is in the state now,
    /// or for a live Run: an answer still untaken (`answers::take_answer`, Ruling B-T7c), and
    /// a request with no Item yet that is not rejected (`request::take_request`: one untaken,
    /// one asked whose Question a new Run dropped, or one asked and answered whose issue read
    /// a restart lost), a `settings` doc that came while the engine was down, and,
    /// with a Run task, or right after the Run `stopped`, an Item command that waited for
    /// its Board commit (`commands::take_command`). The Questions asked, for `notify`.
    fn take_waiting(&mut self, stopped: bool) -> Vec<QuestionId> {
        let commands_go = !self.batches.tasks.is_empty() || stopped;
        let waiting: Vec<InboxId> = self
            .store
            .inbox()
            .iter()
            .filter(|(_, doc)| doc.waits_to_be_taken(commands_go))
            .map(|(id, _)| id.clone())
            .collect();
        let mut asked = Vec::new();
        for id in &waiting {
            if self.drops_a_late_raise(id) {
                continue;
            }
            asked.extend(self.take(id));
        }
        asked
    }

    /// Whether the untaken `repoSettings` doc `id`, taken late (its take at `inbox.add` did not
    /// commit), raises a bound against the settings now ([`raises_a_bound`]), or the untaken
    /// `flows` doc `id` raises step 2's rater ([`flow::raises_the_rater`]), or a `flows` or
    /// `myDefaults` doc breaks a rule of the flows now ([`flow::refusal`], a kind change
    /// included, Ruling R36), and so is dropped
    /// from the inbox rather than taken (the final wave's T3). A remote tab's doc was checked
    /// when it came, but the stored doc does not say who sent it, and the desktop may have
    /// lowered a bound since: so every late doc is checked again, the desktop's too (its user
    /// applies it again). A drop that does not commit leaves the doc untaken: it is not taken.
    fn drops_a_late_raise(&mut self, id: &InboxId) -> bool {
        let Some(doc) = self.store.inbox().get(id) else {
            return false;
        };
        let (state, inbox) = (self.store.state(), self.store.inbox());
        // Ruling R36 on every path: the flows' rules (a kind change among them) are judged
        // again against the flows now.
        if raises_a_bound(doc, inbox)
            .or_else(|| flow::raises_the_rater(state, doc, inbox))
            .is_none()
            && flow::refusal(state, doc, inbox).is_none()
        {
            return false;
        }
        match self.store.withdraw(id) {
            Ok(_) => {
                tracing::warn!(doc = %id, "a doc taken late raises a bound or breaks a flow rule: dropped");
            }
            Err(error) => {
                tracing::warn!(doc = %id, %error, "a doc taken late raises a bound or breaks a flow rule: left untaken");
            }
        }
        true
    }

    /// Tells the live Run's task the Items the user parked (`park::parked`) when the set
    /// changed: an inbox doc or a commit can park or unpark one.
    fn tell_parked(&self) {
        self.batches
            .park(&parked(self.store.state(), self.store.inbox()));
        // And the Workers to follow: every commit that can change the one set can change the
        // other.
        self.batches.follow(&self.store);
    }

    /// Applies a task's result against the live store (`rules::apply_with`), publishes its
    /// commit and raises a `notify` for each Question it asked; a stale result is dropped. A
    /// result of a live task is answered with [`WorkCommand::Applied`] whatever came of it
    /// (Ruling B1), with the work of its commit for that task, none when it committed nothing or
    /// its commit failed; the commit's work for another task goes to it as
    /// [`WorkCommand::Work`]. No result closes a batch (3B-U4): only a doc does.
    fn apply(&mut self, result: &WorkResult) -> Result<(), ServeError> {
        let live = self.batches.runs(&result.batch);
        // A dev server's check is a fact the dispatch of this very commit reads (Task 15):
        // a server that did not start holds its repository's Items until one listens.
        if let WorkOutcome::DevServer { repo, outcome } = &result.outcome
            && live
        {
            self.ports.learn_check(repo, outcome);
        }
        // The probe's time and reason are what the window rule of this very commit reads: its
        // held starts go unread when it read no week (spec §8.7).
        if let WorkOutcome::WindowsRead { failed, .. } = &result.outcome
            && live
        {
            self.windows.learn(self.store.now(), failed.clone());
        }
        // Issue #128: the newest read of an Item's PR, its time and error, is shown and never
        // stored; each read is a new snapshot, as the HUD shows its time.
        let pr_read = live && self.learn_pr_read(&result.outcome);
        let batches = &self.batches;
        let patch = self.in_context(|ctx| {
            rules::apply_with(
                self.store.state(),
                self.store.inbox(),
                result,
                ctx,
                &|batch| batches.board_commit(batch),
            )
        });
        let answer = |batches: &Batches, work: Vec<Work>, store: &Store| {
            if live {
                batches.tell_one(&result.batch, WorkCommand::Applied(work), store);
            }
        };
        let Some(patch) = patch else {
            tracing::debug!(batch = %result.batch, "a batch's result committed nothing");
            answer(&self.batches, Vec::new(), &self.store);
            if pr_read {
                self.publish_live();
            }
            return Ok(());
        };
        let mut asked: Vec<QuestionId> = patch.asked.clone();
        // An automated QA run's screenshots go into the asset store before the commit that names
        // them (issue #67), so the HUD never reads an id with no bytes.
        self.store_shots(&result.outcome, &patch);
        let rev = self.store.rev();
        let work = patch.work.clone();
        // Work or routing lines alone store nothing (`Store::commit_patch`): no rev.
        let stores = patch.state.is_some() || !patch.inbox.is_empty();
        if !self.commit(patch) {
            answer(&self.batches, Vec::new(), &self.store);
            return Ok(());
        }
        self.batches.reap(self.store.state());
        self.forget_ended_awaits();
        self.ensure_loose(&work);
        // The parked set before the commit's work, as `take` does: the queue drops work for
        // an Item it holds parked, and a commit can unpark one.
        self.tell_parked();
        // The dispatch's clones (review I2) are the actor's to run.
        let work = self.run_connect_work(work);
        let mut routed = self.batches.route(self.store.state(), work);
        answer(
            &self.batches,
            routed.shift_remove(&result.batch).unwrap_or_default(),
            &self.store,
        );
        for (batch, work) in routed {
            self.batches
                .tell_one(&batch, WorkCommand::Work(work), &self.store);
        }
        if live && matches!(result.outcome, WorkOutcome::Board(_)) {
            self.batches.boarded(&result.batch);
            asked.extend(self.take_waiting(false));
        }
        // Before the first snapshot the shell reads nothing: `hello`'s snapshot shows the
        // commit, and its Questions are there to see.
        if !self.greeted {
            return Ok(());
        }
        // Nothing stored, nothing taken and no Question to raise: no snapshot to publish.
        if !stores && asked.is_empty() && self.store.rev() == rev {
            if pr_read {
                self.publish_live();
            }
            return Ok(());
        }
        let frame = self.publish();
        self.notify(&frame, asked)
    }

    /// Issue #128: `outcome`'s read of an Item's PR into the live facts (`ItemView.prRead`): its
    /// time, and why it failed. Whether it is one.
    fn learn_pr_read(&mut self, outcome: &WorkOutcome) -> bool {
        let WorkOutcome::PrRead { item, read, .. } = outcome else {
            return false;
        };
        let view = crate::protocol::PrReadView {
            at: self.store.now(),
            error: read.as_ref().err().cloned(),
        };
        self.live.pr_reads.insert(item.clone(), view);
        true
    }

    /// Stores each screenshot of an automated QA run's `outcome` that `patch`'s state names on its
    /// card (issue #67): a result the rules dropped (a hand answer came first) stores none. A
    /// failed write is logged; the card then shows the screenshot as unavailable.
    fn store_shots(&mut self, outcome: &WorkOutcome, patch: &Patch) {
        let Some(state) = patch.state.as_ref() else {
            return;
        };
        // Task 17d: a deep review's run names its screenshots on the draft's QA, not on a card.
        let (ran, tests) = match outcome {
            WorkOutcome::QaRan {
                question,
                outcome: Ok(ran),
                ..
            } => match state.questions.get(question) {
                Some(Question::Qa { tests, .. }) => (ran, tests),
                _ => return,
            },
            WorkOutcome::DeepQaRan {
                item,
                outcome: Ok(ran),
                ..
            } => match state
                .items
                .get(item)
                .and_then(|it| it.requested_review.as_ref())
                .and_then(|review| review.deep.as_ref())
                .and_then(|deep| deep.qa.as_ref())
            {
                Some(qa) => (ran, &qa.tests),
                None => return,
            },
            _ => return,
        };
        for (asset, bytes) in ran.iter().filter_map(|test| test.shot.as_ref()) {
            let named = tests.iter().any(|test| {
                test.automated
                    .as_ref()
                    .and_then(|result| result.screenshot.as_ref())
                    .is_some_and(|shot| shot.id == asset.id)
            });
            if !named {
                continue;
            }
            let meta = AssetMeta {
                id: asset.id.clone(),
                name: asset.name.clone(),
                content_type: asset.content_type.clone(),
            };
            if let Err(error) = self.store.put_asset(meta, &bytes.0) {
                tracing::warn!(asset = %asset.id, %error, "an automated QA screenshot was not stored");
            }
        }
    }

    /// Raises a `notify` for each Question `asked` that `frame` shows.
    fn notify(&self, frame: &SnapshotFrame, asked: Vec<QuestionId>) -> Result<(), ServeError> {
        for question in asked {
            let title = question_title(&frame.state, &question);
            self.send(Event::Notify { question, title })?;
        }
        Ok(())
    }

    /// Commits a patch of the rules; `false`, logged, when the write failed.
    fn commit(&mut self, patch: Patch) -> bool {
        match self.store.commit_patch(patch) {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(%error, "a commit of the rules failed");
                false
            }
        }
    }

    /// Commits the new host list, then restarts what changed: a host that keeps its helper
    /// keeps its facts, any other starts again from `connecting`.
    fn set_hosts(&mut self, hosts: Vec<HostConfig>) -> Outcome {
        let list = HostList::new(hosts)
            .map_err(|refusal| wire(&StoreError::Invalid(refusal.to_string())))?;
        let before = self.store.hosts().clone();
        // D5: a machine this list ticks that is signed in as another GitHub account.
        let refusals = tick_refusals(
            before.as_slice(),
            &crate::protocol::github_sign_ins(&list, &self.live),
        );
        if !refusals.is_empty() {
            return Err(wire(&StoreError::Invalid(refusals.join("\n"))));
        }
        // D10: a machine the list removes leaves every Tie in the same commit.
        let gone: Vec<HostName> = before
            .as_slice()
            .iter()
            .filter(|host| list.get(&host.name).is_none())
            .map(|host| host.name.clone())
            .collect();
        let untied = ties_without(self.store.inbox(), &gone, &self.store.now());
        self.store
            .set_hosts_with(list.clone(), untied)
            .map_err(|error| wire(&error))?;
        self.live
            .clone_states
            .retain(|(_, host), _| list.get(host).is_some());
        self.clones_landed
            .retain(|(_, host)| list.get(host).is_some());
        self.live.hosts.retain(|name, _| {
            before
                .get(name)
                .zip(list.get(name))
                .is_some_and(|(was, now)| was.keeps_helper(now))
        });
        self.hosts.set(list.as_slice().to_vec());
        self.stop_tool_runs_off(&list);
        self.read_ssh_aliases();
        // A QA address, or a host gone, changes which tunnels the state wants.
        self.batches.follow(&self.store);
        // A machine's agents at once, or a machine added or gone, changes which starts have a
        // free place (P3 Task 7): each task settles again and dispatches.
        self.batches.tell_each(Vec::new(), &self.store);
        Ok(None)
    }

    /// Asks a host to probe and scan again; the reply does not wait for it.
    fn rescan(&self, name: &HostName) -> Outcome {
        if self.hosts.rescan(name) {
            Ok(None)
        } else {
            Err(error_of(
                ErrorCode::NotFound,
                &format!("no host is named {name}"),
            ))
        }
    }

    /// Pick issues of `repo` with `filter` (D13): refused for a name that is no repository or a
    /// repository that is not connected, else read beside the actor ([`Self::look_up`]).
    fn list_issues(&self, req: String, repo: &str, filter: PickFilter) -> Result<(), ServeError> {
        let connected = RepoName::new(repo).ok().and_then(|name| {
            self.store
                .state()
                .repos
                .keys()
                .find(|known| known.as_str().eq_ignore_ascii_case(name.as_str()))
                .cloned()
        });
        match connected {
            Some(repo) => {
                self.look_up(req, Lookup::Issues { repo, filter });
                Ok(())
            }
            None => self.reply(
                Some(req),
                Err(error_of(
                    ErrorCode::Invalid,
                    &format!("not a connected repository: {repo}"),
                )),
            ),
        }
    }

    /// Reads `lookup` beside the actor, as [`Self::test_host`] does, whose answer comes on its
    /// queue ([`EngineMessage::Looked`]): it changes no state.
    fn look_up(&self, req: String, lookup: Lookup) {
        let read = self.batches.runner.lookup(lookup);
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            let looked = read.await;
            if let Some(queue) = queue.upgrade() {
                let message = EngineMessage::Looked { req, looked };
                // An error means the actor is gone: no one is left to answer.
                let _ = queue.send(Inbound::Engine(message)).await;
            }
        });
    }

    /// `tool.install` and `tool.signIn` (user-flow P5, D6, D7): refused on a machine not
    /// listed (`not_found`), not ticked or with an action on the tool running
    /// (`tools::may_act`), or not connected (`invalid`); else the install or sign-in starts on
    /// a task of its own (`tool_runs`), its `running` action is in the snapshot before the
    /// `ok`, and a second press finds it. A sign-in that ends `done` probes the machine again,
    /// so its new login, and the one-account hold rules on it (P5-C7), apply at once.
    fn act_on_tool(
        &mut self,
        req: String,
        host: &HostName,
        tool: Tool,
        kind: ToolActionKind,
    ) -> Result<(), ServeError> {
        let Some(config) = self.store.hosts().get(host).cloned() else {
            let why = format!("no machine is named {host}");
            return self.reply(Some(req), Err(error_of(ErrorCode::NotFound, &why)));
        };
        let actions = self
            .live
            .tool_actions
            .get(host)
            .cloned()
            .unwrap_or_default();
        if let Err(why) = crate::domain::tools::may_act(&config, tool, kind, &actions) {
            return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why)));
        }
        let action = ToolAction {
            tool,
            kind,
            state: ToolActionState::Running,
            tail: Vec::new(),
            code: None,
            url: None,
            started_at: self.store.now(),
        };
        let (no, (stop, stopped)) = self.tool_runs.begin();
        let queue = self.batches.queue.clone();
        let started = match kind {
            ToolActionKind::Install => self.hosts.install(host, tool).map(|stream| {
                let follow = tool_runs::follow_install(
                    host.clone(),
                    no,
                    action.clone(),
                    stream,
                    stopped,
                    queue,
                );
                (tokio::spawn(follow), None)
            }),
            ToolActionKind::SignIn => self.hosts.sign_in(host, tool).map(|stream| {
                let (codes, pasted) = mpsc::unbounded_channel();
                let follow = tool_runs::follow_sign_in(
                    host.clone(),
                    no,
                    action.clone(),
                    (stream, pasted),
                    stopped,
                    queue,
                );
                (tokio::spawn(follow), Some(codes))
            }),
        };
        let Some((task, codes)) = started else {
            let what = match kind {
                ToolActionKind::Install => "installs nothing",
                ToolActionKind::SignIn => "signs nothing in",
            };
            let why = format!("{host} is not connected: Jarvis {what} there now");
            return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why)));
        };
        tracing::info!(%host, ?tool, ?kind, "tool action started");
        self.tool_runs
            .hold((host.clone(), tool), no, stop, codes, task.abort_handle());
        self.set_tool_action(host, action);
        self.publish_live();
        self.reply(Some(req), Ok(None))
    }

    /// `tool.code` (D7, C1): the code the user pasted for the sign-in of `tool` on `host` that
    /// waits for one (`tools::waits_for_code`), handed to its task, which writes it to the
    /// sign-in; `not_found` with none waiting, `invalid` for a code that is not one line of
    /// text. The code is never logged nor put in a reply.
    fn paste_code(
        &mut self,
        req: String,
        host: &HostName,
        tool: Tool,
        code: &SignInCode,
    ) -> Result<(), ServeError> {
        let waits = self
            .live
            .tool_actions
            .get(host)
            .is_some_and(|actions| crate::domain::tools::waits_for_code(actions, tool));
        if !waits {
            let why = format!("no sign-in of {} waits for a code on {host}", tool.label());
            return self.reply(Some(req), Err(error_of(ErrorCode::NotFound, &why)));
        }
        let code = match code.checked() {
            Ok(code) => SignInCode(code),
            Err(why) => return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why))),
        };
        if !self.tool_runs.paste(host, tool, code) {
            let why = format!("no sign-in of {} runs on {host}", tool.label());
            return self.reply(Some(req), Err(error_of(ErrorCode::NotFound, &why)));
        }
        tracing::info!(%host, ?tool, "sign-in code pasted");
        self.reply(Some(req), Ok(None))
    }

    /// `tool.cancel`: the running install or sign-in of `tool` on `host` is asked to stop
    /// (`tool_runs`): the helper kills its group, and once its call ended the action reads
    /// `failed`, "cancelled"; until then a new install or sign-in of the tool there is refused.
    /// `not_found` when none runs.
    fn cancel_tool(&mut self, req: String, host: &HostName, tool: Tool) -> Result<(), ServeError> {
        if !self.tool_runs.stop(host, tool, "cancelled") {
            let why = format!("no install or sign-in of {} runs on {host}", tool.label());
            return self.reply(Some(req), Err(error_of(ErrorCode::NotFound, &why)));
        }
        tracing::info!(%host, ?tool, "tool action cancelled");
        self.reply(Some(req), Ok(None))
    }

    /// Stops each run on a machine `list` no longer ticks (Review Focus 1), which ends
    /// `failed` once its call ended; a machine `list` no longer holds has its runs and actions
    /// dropped at once.
    fn stop_tool_runs_off(&mut self, list: &HostList) {
        for (host, tool) in self.tool_runs.keys() {
            match list.get(&host) {
                None => self.tool_runs.drop_run(&host, tool),
                Some(config) if !config.settings.agents => {
                    self.tool_runs
                        .stop(&host, tool, "stopped: agents may not run on this machine");
                }
                Some(_) => {}
            }
        }
        self.live
            .tool_actions
            .retain(|host, _| list.get(host).is_some());
    }

    /// `action` as its machine's action on its tool, in place of the one before.
    fn set_tool_action(&mut self, host: &HostName, action: ToolAction) {
        let actions = self.live.tool_actions.entry(host.clone()).or_default();
        actions.retain(|kept| kept.tool != action.tool);
        actions.push(action);
        actions.sort_by_key(|kept| kept.tool);
    }

    /// User-flow P5 (D11, D12): takes the clones and the trust writes at a connect out of a
    /// commit's `work` and runs them here, each on a task of its own (no batch needs to run: the
    /// first launch connects before any batch exists); the rest goes to the tasks as before.
    fn run_connect_work(&mut self, work: Vec<Work>) -> Vec<Work> {
        let mut rest = Vec::new();
        for piece in work {
            match piece {
                Work::CloneRepo { repo, host } => self.start_clone(repo, host, false),
                Work::TrustAtConnect { repo, host } => self.trust_at_connect(repo, host),
                Work::ReadAccess { repo } => self.read_access(repo),
                other => rest.push(other),
            }
        }
        rest
    }

    /// Starts the clone of `repo` on `host` (`work::clone`), its state `cloning` (a live fact),
    /// unless one runs there: a second is the same clone. One that failed is cloned again only
    /// by Try again (`again`, `repo.clone`): a dispatch that asks for it each commit (review I2)
    /// never loops on a failing clone. Its new clone is trusted too when the repository's
    /// connect was the user's at the desktop (D12, P5-C13), never under the write guard.
    fn start_clone(&mut self, repo: RepoName, host: HostName, again: bool) {
        let key = (repo.clone(), host.clone());
        match self.live.clone_states.get(&key) {
            Some(CloneState::Cloning) => return,
            Some(CloneState::Failed { .. }) if !again => return,
            _ => {}
        }
        let trust = !self.batches.write_guard
            && self
                .store
                .state()
                .repos
                .get(&repo)
                .is_some_and(|entry| entry.by_setup_doc);
        self.live.clone_states.insert(key, CloneState::Cloning);
        tracing::info!(%repo, %host, "clones the repository");
        let order = crate::work::clone::CloneOrder { repo, host, trust };
        let hosts = self.hosts.tokens();
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            let (repo, host) = (order.repo.clone(), order.host.clone());
            let outcome = crate::work::clone::clone_repo(hosts, order).await;
            if let Some(queue) = queue.upgrade() {
                let message = EngineMessage::Cloned {
                    repo,
                    host,
                    outcome,
                };
                // An error means the actor is gone: no one is left to tell.
                let _ = queue.send(Inbound::Engine(message)).await;
            }
        });
    }

    /// Writes the trust entry of `repo`'s clone on `host` at a connect the user made (D12), on
    /// a task of its own; under the write guard one log line instead, as the trust write's. A
    /// write that fails is logged: the first start still writes a missing entry.
    fn trust_at_connect(&self, repo: RepoName, host: HostName) {
        if self.batches.write_guard {
            tracing::info!(%repo, %host, "would trust the clone (write guard)");
            return;
        }
        let hosts = self.hosts.tokens();
        tokio::spawn(async move {
            match crate::work::clone::trust_at_connect(hosts, repo.clone(), host.clone()).await {
                Ok(clone) => {
                    tracing::info!(%repo, %host, clone = %clone.display(), "trusted at connect");
                }
                Err(reason) => {
                    tracing::warn!(%repo, %host, reason, "the trust entry was not written at connect");
                }
            }
        });
    }

    /// Reads `repo`'s push right at its connect (D13, `work::repos::read_access`) on a task of
    /// its own, unless a read of it runs; its answer comes on the queue
    /// ([`EngineMessage::AccessRead`]).
    fn read_access(&mut self, repo: RepoName) {
        if !self.access_reads.insert(repo.clone()) {
            return;
        }
        let read = self.batches.runner.lookup(Lookup::Access(repo));
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            let Looked::Access { repo, read } = read.await else {
                // A runner that reads no GitHub: no push right is known.
                return;
            };
            if let Some(queue) = queue.upgrade() {
                // An error means the actor is gone: no one is left to tell.
                let _ = queue
                    .send(Inbound::Engine(EngineMessage::AccessRead { repo, read }))
                    .await;
            }
        });
    }

    /// `repo`'s push right was read (D13): kept on its entry, one commit
    /// (`setup_card::access_read`). A read that failed is logged, and the right stays unknown
    /// (`access` null) until the next start or GitHub's next turn to `ok` (P5-C15).
    fn access_was_read(
        &mut self,
        repo: &RepoName,
        read: Result<crate::domain::repo_setup::RepoAccess, ReadError>,
    ) {
        self.access_reads.remove(repo);
        match read {
            Ok(access) => {
                if let Some(next) =
                    crate::domain::setup_card::access_read(self.store.state(), repo, access)
                {
                    self.commit(Patch {
                        state: Some(next),
                        ..Patch::default()
                    });
                }
            }
            Err(error) => {
                tracing::warn!(%repo, %error, "the push right was not read at connect");
            }
        }
    }

    /// P5-C15: reads again, once each, the push right of every connected repository whose
    /// right is unknown (`setup_card::unknown_access`): at the engine's start and when
    /// GitHub's state turns `ok` again, never per commit.
    fn read_unknown_access(&mut self) {
        let work = crate::domain::setup_card::unknown_access(self.store.state());
        let rest = self.run_connect_work(work);
        debug_assert!(rest.is_empty(), "only push right reads");
    }

    /// A clone Jarvis made ended (D11): `failed` with its reason, or gone from the live states;
    /// either way the machine is scanned again, so the new clone shows, or a half-made one a scan
    /// listed while git ran no longer does (issue #74). `false` (nothing to publish) when
    /// no clone ran there: a machine taken off the list since.
    fn cloned(
        &mut self,
        repo: RepoName,
        host: &HostName,
        outcome: Result<std::path::PathBuf, String>,
    ) -> bool {
        let key = (repo, host.clone());
        if self.live.clone_states.get(&key) != Some(&CloneState::Cloning) {
            return false;
        }
        match outcome {
            Ok(_) => {
                // `cloning` until the machine's scan finds it (`Self::clones_scanned`).
                self.clones_landed.insert(key);
                let _ = self.hosts.rescan(host);
            }
            Err(reason) => {
                tracing::warn!(repo = %key.0, %host, reason, "the clone failed");
                // Issue #74: a scan while git ran may have listed its half-made folder, which
                // the helper removed before it answered; scanned again, the machine lists no
                // clone of the repository, and Try again is not refused as "holds a clone".
                let _ = self.hosts.rescan(host);
                self.live
                    .clone_states
                    .insert(key, CloneState::Failed { reason });
                // P5-R39: each task settles again, so an Item that waited for this clone says
                // it failed, and why.
                self.batches.tell_each(Vec::new(), &self.store);
            }
        }
        true
    }

    /// A scan of `host` landed: each clone Jarvis made there that it finds leaves `cloning`, its
    /// repository's Setup is read again when it waits for a read (`setup_card::clone_landed`:
    /// a read that failed for want of a clone is no reason to wait for ever), and every task
    /// settles again, so an Item that waited for the clone starts. `true` when a clone landed.
    ///
    /// It reads the scan the snapshot shows (`live.hosts`), not the host's slot, which a newer
    /// scan may hold before its event: the clone leaves `cloning` for `found`, never `missing`.
    fn clones_scanned(&mut self, host: &HostName) -> bool {
        let found: BTreeSet<RepoName> = self
            .live
            .hosts
            .get(host)
            .map(|facts| {
                facts
                    .scan
                    .clones
                    .iter()
                    .map(|clone| clone.repo.clone())
                    .collect()
            })
            .unwrap_or_default();
        let landed: Vec<(RepoName, HostName)> = self
            .clones_landed
            .iter()
            .filter(|(repo, on)| on == host && found.contains(repo))
            .cloned()
            .collect();
        if landed.is_empty() {
            return false;
        }
        let mut work = Vec::new();
        for key in landed {
            self.clones_landed.remove(&key);
            self.live.clone_states.remove(&key);
            let state = self.store.state();
            let reads = crate::domain::setup_card::a_task_reads(state)
                || crate::domain::batch_view::nothing_open(state);
            if let Some(patch) =
                crate::domain::setup_card::clone_landed(self.store.state(), &key.0, reads)
            {
                let more = patch.work.clone();
                if self.commit(patch) {
                    work.extend(more);
                }
            }
        }
        self.batches.tell_each(work, &self.store);
        true
    }

    /// `repo.clone` (Try again, D11): refused for a name that is no repository or one not
    /// connected (`invalid`), a machine not listed (`not_found`), not ticked, out of the
    /// repository's Tie or that holds the clone already (`invalid`); else the clone starts, `cloning` in the snapshot before the
    /// `ok`. A clone running there already is the same clone.
    fn clone_again(&mut self, req: String, repo: &str, host: &HostName) -> Result<(), ServeError> {
        let repo = match repo_named(repo) {
            Ok(repo) if self.store.state().repos.contains_key(&repo) => repo,
            Ok(repo) => {
                let why = format!("not a connected repository: {repo}");
                return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why)));
            }
            Err(refusal) => return self.reply(Some(req), Err(refusal)),
        };
        let Some(config) = self.store.hosts().get(host) else {
            let why = format!("no machine is named {host}");
            return self.reply(Some(req), Err(error_of(ErrorCode::NotFound, &why)));
        };
        if !config.settings.agents {
            let why = format!("agents may not run on {host}");
            return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why)));
        }
        if self.hosts.tokens().clones_on(host).contains_key(&repo) {
            let why = format!("{host} holds a clone of {repo} already");
            return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why)));
        }
        // Review M4: only onto a machine the repository is tied to.
        let tie = setup_of(self.store.state(), self.store.inbox(), repo.as_str())
            .machines
            .value;
        if let crate::domain::repo_setup::MachineTie::Order(names) = &tie
            && !names.contains(host)
        {
            let why = format!("{repo} is not tied to {host}");
            return self.reply(Some(req), Err(error_of(ErrorCode::Invalid, &why)));
        }
        self.start_clone(repo, host.clone(), true);
        // P5-R39: an Item held by the failed clone waits for the clone again.
        self.batches.tell_each(Vec::new(), &self.store);
        self.publish_live();
        self.reply(Some(req), Ok(None))
    }

    /// A live fact changed outside [`Self::learn`]: `rev` up and a snapshot, once the first one
    /// went out.
    fn publish_live(&mut self) {
        if self.greeted {
            self.store.advance();
            self.publish();
        }
    }

    /// Runs a test connection beside the actor, whose answer comes on its queue: run in this
    /// synchronous `handle` it would hold every reply and snapshot for as long as it takes. A kind
    /// the host list would refuse goes no further. The actor's blocking thread runs inside the
    /// runtime, so the task is spawned on it, and it holds the queue only for the send.
    fn test_host(
        &self,
        req: String,
        kind: HostKind,
        settings: HostSettings,
    ) -> Result<(), ServeError> {
        if let Some(reason) = kind.refusal() {
            return self.reply(Some(req), Err(wire(&StoreError::Invalid(reason))));
        }
        let test = self.hosts.test(kind, settings);
        let queue = self.batches.queue.clone();
        tokio::spawn(async move {
            let steps = test.await;
            if let Some(queue) = queue.upgrade() {
                let message = EngineMessage::HostTested { req, steps };
                // An error means the actor is gone: no one is left to answer.
                let _ = queue.send(Inbound::Engine(message)).await;
            }
        });
        Ok(())
    }

    fn put_asset(&mut self, asset: AssetMeta, base64: &str) -> Outcome {
        let bytes = STANDARD.decode(base64).map_err(|error| {
            error_of(
                ErrorCode::Invalid,
                &format!("the base64 does not decode: {error}"),
            )
        })?;
        let (record, _) = self
            .store
            .put_asset(asset, &bytes)
            .map_err(|error| wire(&error))?;
        // The reply is the frame's, as before `storedAt` (a store's own field, not the wire's).
        Ok(Some(serde_json::json!({
            "id": record.id,
            "name": record.name,
            "contentType": record.content_type,
            "sizeBytes": record.size_bytes,
        })))
    }

    fn get_asset(&self, id: &AssetId) -> Outcome {
        let (content_type, bytes) = self.store.get_asset(id).map_err(|error| wire(&error))?;
        Ok(Some(
            json!({ "contentType": content_type, "base64": STANDARD.encode(bytes) }),
        ))
    }

    /// Merges a patch into the HUD state (with `--dev` only), then raises a `notify` for each
    /// Question the patch added, after the reply.
    fn dev_apply(&mut self, req: String, patch: &Value) -> Result<(), ServeError> {
        if !self.config.dev {
            let refused = error_of(ErrorCode::Protocol, &"dev.apply needs --dev");
            return self.reply(Some(req), Err(refused));
        }
        let before = self.store.rev();
        let (asked, outcome) = match self.store.apply_patch(patch) {
            Ok((asked, _)) => (asked, Ok(None)),
            Err(error) => (Vec::new(), Err(wire(&error))),
        };
        self.batches.follow(&self.store);
        let Some(frame) = self.answer(req, before, outcome)? else {
            return Ok(());
        };
        for question in asked {
            let title = question_title(&frame.state, &question);
            self.send(Event::Notify { question, title })?;
        }
        Ok(())
    }

    /// Publishes the snapshot when the request committed, then replies; returns the published
    /// snapshot. The store's `rev` decides whether it committed, so an idempotent resend
    /// gets its reply at the current `rev` and no snapshot.
    fn answer(
        &mut self,
        req: String,
        before: u64,
        outcome: Outcome,
    ) -> Result<Option<Arc<SnapshotFrame>>, ServeError> {
        let published = (self.store.rev() != before).then(|| self.publish());
        self.reply(Some(req), outcome)?;
        Ok(published)
    }

    /// Hands the current snapshot to the writer, replacing any it has not written yet.
    fn publish(&mut self) -> Arc<SnapshotFrame> {
        if let Some(executor) = &self.batches.executor {
            tell_if_changed(
                &executor.machines,
                MachineFacts::new(self.machines(), self.clones()),
            );
        }
        let frame = Arc::new(to_wire(self.store.snapshot(), &self.live));
        self.snapshots.send_replace(Some(Arc::clone(&frame)));
        self.greeted = true;
        frame
    }

    fn reply(&self, req: Option<String>, outcome: Outcome) -> Result<(), ServeError> {
        let (result, error) = match outcome {
            Ok(result) => (result, None),
            Err(error) => {
                tracing::debug!(?req, code = ?error.code, message = %error.message, "refused");
                (None, Some(error))
            }
        };
        self.send(Event::Reply(Reply {
            req,
            ok: error.is_none(),
            rev: self.store.rev(),
            result,
            error,
        }))
    }

    fn send(&self, event: Event) -> Result<(), ServeError> {
        self.events.blocking_send(event).map_err(|_| {
            ServeError::Io(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the stdout writer stopped",
            ))
        })
    }
}

fn wire(error: &StoreError) -> ProtocolError {
    ProtocolError::from(error)
}

/// The reply to what a lookup read (D13): `IssueList`, or `SourcePreview` (a source that does
/// not read is its `error`); GitHub holding the read back is `io` with when it lifts, a refused
/// search `invalid` with GitHub's words.
fn looked_outcome(looked: Looked) -> Outcome {
    let value = match looked {
        Looked::Saved(Ok(saved)) => serde_json::to_value(saved),
        Looked::Saved(Err(error)) => {
            return Err(error_of(
                ErrorCode::Invalid,
                &crate::work::flow_file::save_refusal(&error),
            ));
        }
        Looked::Issues(Ok(list)) => serde_json::to_value(IssueList {
            issues: list
                .issues
                .into_iter()
                .map(|issue| IssueRow {
                    reference: issue.key.to_string(),
                    title: issue.title,
                    labels: issue.labels,
                    assignee: issue.assignee,
                })
                .collect(),
            more: list.more,
        }),
        // Pick from GitHub (user-flow P5, C10): the list, a limit's line, or why not (the
        // one-account line, P5-C7).
        Looked::Repos(Ok(choices)) => serde_json::to_value(choices),
        Looked::Issues(Err(ReadError::Wait(state)))
        | Looked::Repos(Err(ReadError::Wait(state)))
        | Looked::Preview(Previewed::Wait(state)) => {
            return Err(error_of(ErrorCode::Io, &held_back(&state)));
        }
        Looked::Issues(Err(ReadError::Permanent(reason)))
        | Looked::Repos(Err(ReadError::Permanent(reason)))
        | Looked::Unread(reason) => {
            return Err(error_of(ErrorCode::Invalid, &reason));
        }
        Looked::Preview(Previewed::Read(preview)) => serde_json::to_value(SourcePreview {
            understood: preview.understood,
            count: Some(preview.count),
            repo: preview.repo.map(|repo| repo.to_string()),
            error: None,
            repos: preview.repos,
            drafts: preview.drafts,
            rows: preview
                .rows
                .into_iter()
                .map(|row| ReviewRequestRow {
                    repo: row.repo.to_string(),
                    number: row.number,
                    title: row.title,
                    author: row.author,
                })
                .collect(),
        }),
        Looked::Preview(Previewed::NotASource(words) | Previewed::NoAccess(words)) => {
            serde_json::to_value(SourcePreview {
                understood: String::new(),
                count: None,
                repo: None,
                error: Some(words),
                repos: None,
                drafts: None,
                rows: Vec::new(),
            })
        }
        // The actor answers a preview's issue itself (`Actor::previewed`): it reads the store;
        // a push right is no request's (`Actor::read_access`).
        Looked::FlowIssue { .. } | Looked::Access { .. } => {
            return Err(error_of(
                ErrorCode::Io,
                &"a preview's read has no reply here",
            ));
        }
    };
    value
        .map(Some)
        .map_err(|error| wire(&StoreError::Io(error.into())))
}

/// Why GitHub gave no answer now, for the reply: "GitHub is rate-limited until <time>", or that
/// it does not answer.
fn held_back(state: &GithubState) -> String {
    match state {
        GithubState::Limited { until, .. } => {
            format!("GitHub is rate-limited until {}", until.as_str())
        }
        GithubState::Unreachable { reason, .. } => format!("GitHub is not answering: {reason}"),
        GithubState::Ok => "GitHub is not answering now".to_owned(),
    }
}

/// The repository `repo` names, or `invalid`.
fn repo_named(repo: &str) -> Result<RepoName, ProtocolError> {
    RepoName::new(repo)
        .map_err(|_| error_of(ErrorCode::Invalid, &format!("not a repository: {repo}")))
}

/// `value` as a reply's `result`.
fn json_result(value: &impl serde::Serialize) -> Outcome {
    serde_json::to_value(value)
        .map(Some)
        .map_err(|error| wire(&StoreError::Io(error.into())))
}

fn error_of(code: ErrorCode, message: &impl ToString) -> ProtocolError {
    ProtocolError {
        code,
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ended_kind, worker_side};
    use crate::domain::tools::ToolActionState;

    /// The log line names the kind of the end, never the reason: a reason may hold a sign-in code.
    #[test]
    fn the_end_of_a_tool_action_logs_its_kind_and_never_the_reason() {
        let failed = ToolActionState::Failed {
            reason: "code ABCD-1234 at https://example.test/device".to_owned(),
        };
        assert_eq!(ended_kind(&failed), "failed");
        assert_eq!(ended_kind(&ToolActionState::Done), "done");
    }

    /// No task runs in these tests.
    struct NoTasks;

    impl crate::work::Runner for NoTasks {
        fn start(
            &self,
            _start: crate::work::BatchStart,
            _results: super::BatchResults,
            _commands: tokio::sync::mpsc::UnboundedReceiver<crate::work::WorkCommand>,
        ) -> crate::work::BatchTask {
            Box::pin(std::future::pending())
        }

        fn executor(
            &self,
            _start: crate::work::ExecutorStart,
            _results: super::BatchResults,
            _commands: tokio::sync::mpsc::UnboundedReceiver<crate::work::WorkCommand>,
        ) -> crate::work::BatchTask {
            Box::pin(std::future::pending())
        }
    }

    /// Review (fix round 2): a clone or a trust write at connect that any commit hands out (the
    /// restart's resume, a scan, a landed clone, a batch's result) reaches the actor, which
    /// runs them: no task's queue drops it.
    #[tokio::test]
    async fn a_clone_any_commit_hands_out_reaches_the_actor() {
        let (queue, mut inbound) = tokio::sync::mpsc::channel(8);
        let batches = super::Batches::new(std::sync::Arc::new(NoTasks), queue.downgrade(), false);
        let repo = RepoName::new("acme/demo").unwrap();
        let clone = Work::CloneRepo {
            repo: repo.clone(),
            host: crate::domain::HostName::new("Laptop").unwrap(),
        };
        let routed = batches.route(&crate::domain::HudState::default(), vec![clone.clone()]);
        assert!(routed.is_empty(), "{routed:?}");
        let got = tokio::time::timeout(std::time::Duration::from_secs(5), inbound.recv())
            .await
            .expect("the actor is told")
            .expect("a message");
        match got {
            super::Inbound::Engine(super::EngineMessage::ConnectWork(work)) => {
                assert_eq!(work, vec![clone]);
            }
            _ => panic!("not the connect work"),
        }
    }
    use crate::domain::worker::StartKind;
    use crate::domain::{InboxId, IssueKey, ItemId, RepoName, Work};

    fn mixed() -> Vec<Work> {
        let repo = RepoName::new("acme/demo").unwrap();
        vec![
            Work::Dispatch {
                item: ItemId::new("acme-demo-7").unwrap(),
                port: None,
                stored: Some("fake-0001".to_owned()),
                orphan: false,
                kind: StartKind::First,
            },
            Work::Trust {
                repo: repo.clone(),
                host: None,
            },
            Work::ReadRequest {
                request: InboxId::new("1793534400000-request-r").unwrap(),
                key: IssueKey { repo, number: 9 },
                hold: None,
            },
        ]
    }

    /// Ruling 2A-P14: under the guard a Worker's work never reaches the Run's task; the
    /// rest of the commit's work does, in its order.
    #[test]
    fn under_the_guard_a_worker_work_is_refused() {
        let (kept, handed) = worker_side(mixed(), true);
        assert_eq!(kept, mixed()[2..].to_vec(), "the trust write is held too");
        assert_eq!(handed, Vec::new());
    }

    /// Plan 2B Task 6: under the guard every delivery is refused too: the row read a queued
    /// doc asks, the stop and the resume that deliver it, and a message's start on a branch.
    #[test]
    fn under_the_guard_every_delivery_is_refused() {
        let item = ItemId::new("acme-demo-7").unwrap();
        let doc = InboxId::new("1793534400500-message-m").unwrap();
        let resume = Work::Resume {
            item: item.clone(),
            session_id: "session-7".to_owned(),
            text: String::new(),
            since: None,
            rule: None,
            docs: vec![doc.clone()],
            orphan: false,
        };
        let deliveries = vec![
            Work::Tail { item: item.clone() },
            Work::Stop {
                item: item.clone(),
                id: "fake-7".to_owned(),
                then: Some(Box::new(resume.clone())),
            },
            resume,
            Work::Dispatch {
                item,
                port: None,
                stored: None,
                orphan: false,
                kind: StartKind::Branch {
                    head: None,
                    take_over: false,
                    branch: "fix/7".to_owned(),
                    text: "Rebase it.".to_owned(),
                    doc: Some(doc),
                    fork: None,
                },
            },
        ];

        let (kept, handed) = worker_side(deliveries, true);

        assert_eq!((kept, handed), (Vec::new(), Vec::new()));
    }

    /// 3B-U2: the design check, a read-only `-p` call, is handed under the guard too.
    #[test]
    fn under_the_guard_the_design_check_is_handed() {
        let item = ItemId::new("acme-demo-31").unwrap();
        let check = Work::DesignCheck {
            item: item.clone(),
            key: crate::domain::probe::PrKey {
                repo: RepoName::new("acme/demo").unwrap(),
                number: 31,
                item,
            },
            head: "a".repeat(40),
        };

        let (kept, handed) = worker_side(vec![check.clone()], true);

        assert_eq!((kept, handed), (Vec::new(), vec![check]));
    }

    /// Review desk Task 9: the change facts read and the quick read write nothing others see, so
    /// both are handed under the guard, each as its order with what the store holds of the
    /// review item: its PR, its base, step V1's read-only call.
    #[test]
    fn under_the_guard_the_review_desks_reads_are_handed_as_orders() {
        use super::{WorkCommand, worker_order};
        use crate::domain::HostName;
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let item: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        store
            .apply_patch(&serde_json::json!({"items": {"acme-api-482": item}}))
            .unwrap();
        let id = ItemId::new("acme-api-482").unwrap();
        let head = item["requestedReview"]["head"].as_str().unwrap().to_owned();
        let host = HostName::new("box").unwrap();
        let read = Work::QuickRead {
            item: id.clone(),
            head: head.clone(),
            host: host.clone(),
        };
        let changes = Work::ReadChanges {
            item: id.clone(),
            head: head.clone(),
        };

        let (kept, handed) = worker_side(vec![read.clone(), changes.clone()], true);
        assert_eq!(
            (kept, handed),
            (Vec::new(), vec![read.clone(), changes.clone()])
        );

        let Some(WorkCommand::QuickRead(order)) = worker_order(&store, read, true) else {
            panic!("no quick read order");
        };
        assert_eq!(
            (
                order.repo.as_str(),
                order.n,
                order.head.as_str(),
                order.base.as_str()
            ),
            ("acme/api", 482, head.as_str(), "main")
        );
        assert_eq!(order.host, host);
        assert_eq!(
            order.call.tools,
            crate::domain::cli_agent::ToolPolicy::read_only()
        );
        assert!(order.call.schema.is_some());
        let Some(WorkCommand::ReadChanges(order)) = worker_order(&store, changes, true) else {
            panic!("no change facts order");
        };
        assert_eq!((order.repo.as_str(), order.n), ("acme/api", 482));
    }

    /// Task 17b: a press's deep review reaches the executor as its order, never logged and
    /// dropped: the PR, its base and title, the reviewers and `runs_code` as the domain decided,
    /// and the repository's Tie, which the executor picks the machine of.
    #[test]
    fn a_deep_review_is_handed_as_its_order() {
        use super::{WorkCommand, worker_order};
        use crate::domain::repo_setup::MachineTie;
        use crate::domain::review::ReviewerSpec;
        use crate::domain::worker::WorkerName;
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let item: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        store
            .apply_patch(&serde_json::json!({"items": {"acme-api-482": item}}))
            .unwrap();
        let head = item["requestedReview"]["head"].as_str().unwrap().to_owned();
        let reviewers = vec![ReviewerSpec::Claude {
            class: None,
            effort: None,
        }];
        let deep = Work::DeepReview {
            item: ItemId::new("acme-api-482").unwrap(),
            head: head.clone(),
            worker: WorkerName::new("gh-482-deep").unwrap(),
            reviewers: reviewers.clone(),
            runs_code: false,
        };

        let (kept, handed) = worker_side(vec![deep.clone()], false);
        assert_eq!((kept, handed), (Vec::new(), vec![deep.clone()]));

        let Some(WorkCommand::DeepReview(order)) = worker_order(&store, deep, false) else {
            panic!("no deep review order");
        };
        assert_eq!(
            (
                order.repo.as_str(),
                order.n,
                order.head.as_str(),
                order.base.as_str(),
                order.worker.as_str()
            ),
            ("acme/api", 482, head.as_str(), "main", "gh-482-deep")
        );
        assert_eq!(order.reviewers, reviewers);
        assert!(!order.runs_code);
        assert_eq!(order.tie, MachineTie::All);
    }

    /// P3 Task 7 (the carry from Task 4a): an Item started on the second machine has every later
    /// step ordered there, never on the first machine that holds the clone: its stop, resume,
    /// relay, checks, review, QA, push, base fetch and clean up name its Worker's host.
    #[test]
    fn every_later_step_of_an_item_runs_on_its_workers_machine() {
        use super::{WorkCommand, worker_order};
        use crate::domain::carry::examples::{item, rated};
        use crate::domain::clean_up::Base;
        use crate::domain::{Decision, HostName, QuestionId, Worker, WorkerState};
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let box_host = HostName::new("box").unwrap();
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        entry.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("0b5c1e2d-0000-4000-8000-000000000007".to_owned()),
            host: Some(box_host.clone()),
            ..Worker::new(WorkerState::Working, None)
        });
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry}}))
            .unwrap();
        let id = ItemId::new("acme-demo-7").unwrap();
        let sha = "a".repeat(40);
        let pieces = vec![
            Work::Stop {
                item: id.clone(),
                id: "fake-7".to_owned(),
                then: None,
            },
            Work::Resume {
                item: id.clone(),
                session_id: "0b5c1e2d-0000-4000-8000-000000000007".to_owned(),
                text: "continue".to_owned(),
                since: None,
                rule: None,
                docs: Vec::new(),
                orphan: false,
            },
            Work::Relay {
                item: id.clone(),
                question: QuestionId::new("acme-demo-7-1").unwrap(),
                inbox: InboxId::new("1793534400000-approval-a").unwrap(),
                decision: Decision::Allow,
            },
            Work::RunChecks {
                item: id.clone(),
                sha: sha.clone(),
                round: 1,
            },
            Work::RunReview {
                item: id.clone(),
                sha: sha.clone(),
                round: 1,
                known: None,
            },
            Work::Qa {
                target: crate::domain::qa_port::QaFor::Item,
                item: id.clone(),
                url: "n/a".to_owned(),
                sha: sha.clone(),
            },
            Work::Push {
                item: id.clone(),
                sha: sha.clone(),
                expect: None,
                onto: "worktree-gh-7".to_owned(),
            },
            Work::FetchBase {
                item: id.clone(),
                repo: RepoName::new("acme/demo").unwrap(),
                base: "main".to_owned(),
                head: sha,
            },
            Work::CleanUp {
                item: id,
                name: crate::domain::worker::WorkerName::new("gh-7").unwrap(),
                id: Some("fake-7".to_owned()),
                base: Base::CloneHead,
                force: false,
            },
        ];
        for piece in pieces {
            let order = worker_order(&store, piece.clone(), false).expect("an order");
            let host = match order {
                WorkCommand::Stop(order) => order.host,
                WorkCommand::Resume(order) => order.host,
                WorkCommand::Relay(order) => order.worker.map(|worker| worker.host),
                WorkCommand::Checks(order) => order.host,
                WorkCommand::Review(order) => order.host,
                WorkCommand::Qa(order) => order.host,
                WorkCommand::Push(order) => order.host,
                WorkCommand::FetchBase(order) => order.host,
                WorkCommand::CleanUp(order) => order.host,
                other => panic!("{other:?}"),
            };
            assert_eq!(host.as_ref(), Some(&box_host), "{piece:?}");
        }
    }

    /// Ruling 2C-P7: the resume of a gone cause Agent's row (a copy, `--name` and the Tier's
    /// flags) names the Agent, `gh-7-cause`, on its role's cell `c3/medium`, never `gh-7` on the
    /// rating's Tier.
    #[test]
    fn a_resume_order_of_a_gone_agent_row_names_the_agent_on_its_roles_cell() {
        use crate::domain::Worker;
        use crate::domain::carry::examples::{item, rated};
        use crate::domain::examples::cell;
        use crate::domain::worker::Role;
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        entry.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("session-7".to_owned()),
            ..Worker::agent(Role::Cause)
        });
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry}}))
            .unwrap();

        let order = super::resume_order(
            &store,
            &ItemId::new("acme-demo-7").unwrap(),
            "session-7".to_owned(),
            "continue".to_owned(),
            None,
            None,
            &[],
            false,
        )
        .unwrap();

        assert_eq!(
            (order.name.as_str(), order.tier),
            ("gh-7-cause", Some(cell("c3/medium")))
        );
    }

    /// The final wave's U3, under issue #108 (it replaced the ruling of 2026-11-15 that resumed
    /// a session above a later-lowered ceiling as is): a later Run's resume copy of the kept
    /// ended Worker of an `in-review` Item that ran on `opus/high` runs within the ceiling
    /// lowered to `c2/high` since, `sonnet/high`.
    #[test]
    fn a_later_runs_resume_copy_runs_within_a_lowered_ceiling() {
        use std::collections::{BTreeMap, BTreeSet};

        use crate::domain::carry::examples::{hash, item, rated, state};
        use crate::domain::carry::{CarryMode, carry};
        use crate::domain::cli_agent::CliAgent;
        use crate::domain::cli_agent::SessionLock;
        use crate::domain::examples::{at, cell};
        use crate::domain::repo_settings::RepoSettings;
        use crate::domain::routing::Route;
        use crate::domain::worker::resume_argv;
        use crate::domain::{InboxDoc, Worker, WorkerState};
        use crate::store::{Store, SystemClock};

        let mut was = rated(
            item("acme/demo", 7, "in-review"),
            "c3/high",
            "standard",
            Some("h1"),
        );
        let bounds = RepoSettings::defaults().bounds();
        let mut route = Route::new(cell("c3/high"), &bounds);
        route.start_made(&bounds, &at("2026-11-01T12:00:00.000Z"));
        route.start_landed();
        was.route = Some(route);
        was.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("session-7".to_owned()),
            ..Worker::new(WorkerState::Done, None)
        });
        let lowered: InboxDoc = serde_json::from_value(serde_json::json!({"kind": "repoSettings",
            "repo": "acme/demo", "workerFloor": "c1/medium", "workerCeiling": "c2/high",
            "at": "2026-11-01T12:30:00.000Z", "doneAt": "2026-11-01T12:30:00.000Z",
            "note": null}))
        .unwrap();
        let inbox = BTreeMap::from([(InboxId::new("1793534400905-settings-l").unwrap(), lowered)]);
        let live = state(vec![("acme-demo-7", was)], vec![]);
        let fresh = state(
            vec![("acme-demo-7", item("acme/demo", 7, "in-review"))],
            vec![],
        );
        let hashes = BTreeMap::from([(ItemId::new("acme-demo-7").unwrap(), hash("h1"))]);
        let carried = carry(
            fresh,
            &live,
            &hashes,
            &BTreeSet::new(),
            &inbox,
            CarryMode::NewBatch,
            &crate::domain::Timestamp::new("2026-11-01T12:00:00.000Z").unwrap(),
        );
        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        store
            .apply_patch(&serde_json::json!({"items": {
                "acme-demo-7": carried.items[&ItemId::new("acme-demo-7").unwrap()]
            }}))
            .unwrap();
        for (id, doc) in &inbox {
            store.add_inbox(id.clone(), doc.clone()).unwrap();
        }

        let order = super::resume_order(
            &store,
            &ItemId::new("acme-demo-7").unwrap(),
            "session-7".to_owned(),
            "continue".to_owned(),
            None,
            None,
            &[],
            false,
        )
        .unwrap();

        let lock = SessionLock::on_host(std::path::Path::new("/home/u"));
        let argv = resume_argv(
            &order.session_id,
            &order.name,
            order.tier,
            CliAgent::Claude,
            &lock,
            &order.permissions,
        )
        .unwrap();
        let model = argv.iter().position(|word| word == "--model").unwrap();
        assert_eq!(
            argv[model..model + 4],
            ["--model", "sonnet", "--effort", "high"]
        );
    }

    /// The final wave's T8: with no planner Worker left (a new Run, a revise with no session),
    /// the review runs on the cell the plan's planner ran on, `c4/high`, never the default.
    #[test]
    fn a_plan_review_order_with_no_planner_left_reads_the_plans_cell() {
        use crate::domain::carry::examples::{item, rated};
        use crate::domain::examples::cell;
        use crate::domain::planner::WorkPlan;
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        entry.plan = Some(WorkPlan {
            planner_ran_on: Some(cell("c4/high")),
            ..WorkPlan::written("1. Add the button.".to_owned(), None)
        });
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry}}))
            .unwrap();

        let order =
            super::plan_review_order(&store, &ItemId::new("acme-demo-7").unwrap(), 0).unwrap();

        assert_eq!(order.planner, Some(cell("c4/high")));
    }

    /// Task 8: a request Item's review reads its text, not an issue; its answers and plan are
    /// the store's, its planner's cell the planner Worker's.
    #[test]
    fn a_request_items_plan_review_order_reads_its_text() {
        use crate::domain::Worker;
        use crate::domain::carry::examples::{item, rated};
        use crate::domain::examples::cell;
        use crate::domain::planner::WorkPlan;
        use crate::domain::worker::Role;
        use crate::domain::{ItemNumber, TextHash};
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        entry.n = ItemNumber::Text("req-3".to_owned());
        entry.title = "Export the visible rows".to_owned();
        // A Continue's What and Done when (Task 8 fix round 2, I6b): the orders read them too.
        entry.request_text = Some("Users want a CSV.".to_owned());
        entry.plan = Some(WorkPlan::written("1. Add the button.".to_owned(), None));
        entry.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("session-7".to_owned()),
            ..Worker::agent(Role::Plan)
        });
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-req-3": entry}}))
            .unwrap();
        let id = ItemId::new("acme-demo-req-3").unwrap();

        let order = super::plan_review_order(&store, &id, 0).unwrap();

        assert_eq!(order.issue, None);
        let words = "Export the visible rows\n\nUsers want a CSV.";
        assert_eq!(order.request.as_deref(), Some(words));
        let qa = super::qa_order(
            &store,
            &id,
            ("n/a".to_owned(), "3f9a2c1".to_owned()),
            crate::domain::qa_port::QaFor::Item,
        )
        .unwrap();
        assert_eq!(qa.request.as_deref(), Some(words));
        assert_eq!(order.n, ItemNumber::Text("req-3".to_owned()));
        assert_eq!(order.plan, "1. Add the button.");
        assert_eq!(order.hash, TextHash::of_text("1. Add the button."));
        assert_eq!(order.planner, Some(cell("c3/high")));
        // Another round: none.
        assert_eq!(super::plan_review_order(&store, &id, 1), None);
    }

    /// Review desk Task 17d: a deep review's QA author and run go to the machine the deep review
    /// ran on, where `gh-<n>-deep` is, not to the item's first machine with a clone; with none
    /// recorded neither order goes anywhere.
    #[test]
    fn a_deep_qas_orders_go_to_the_deep_reviews_machine() {
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut item: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        let head = item["requestedReview"]["head"].clone();
        item["requestedReview"]["deep"] = serde_json::json!({"head": head, "state": "ready",
            "worktree": "gh-482-deep", "machine": "wsl-box",
            "qa": {"verdicts": [], "state": "running", "url": "http://localhost:3000/",
                "tests": []}});
        store
            .apply_patch(&serde_json::json!({"items": {"acme-api-482": item}}))
            .unwrap();
        let id = ItemId::new("acme-api-482").unwrap();
        let head = head.as_str().unwrap().to_owned();
        let target = crate::domain::qa_port::QaFor::Deep { head: head.clone() };
        let at = crate::domain::Timestamp::new("2026-12-07T10:05:00.000Z").unwrap();
        let wsl = Some(crate::domain::HostName::new("wsl-box").unwrap());

        let author = super::qa_order(&store, &id, ("u".to_owned(), head.clone()), target.clone());
        let run = super::deep_qa_run_order(&store, &id, &head, at.clone());

        assert_eq!(author.map(|order| order.host), Some(wsl.clone()));
        assert_eq!(run.map(|order| order.host), Some(wsl));

        store
            .apply_patch(
                &serde_json::json!({"items": {"acme-api-482": {"requestedReview":
                {"deep": {"machine": null}}}}}),
            )
            .unwrap();
        assert!(super::qa_order(&store, &id, ("u".to_owned(), head.clone()), target).is_none());
        assert!(super::deep_qa_run_order(&store, &id, &head, at).is_none());
    }

    /// Issue #87: the user's note on Approve reaches the reviewer with the approved plan, and
    /// the QA author on its own.
    #[test]
    fn the_review_and_qa_orders_carry_the_users_note_on_approve() {
        use crate::domain::Worker;
        use crate::domain::WorkerState;
        use crate::domain::carry::examples::{item, rated};
        use crate::domain::planner::{PlanApprover, USER_NOTE, WorkPlan};
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        let note = "Cap the reports at ten a minute.";
        entry.plan = Some(WorkPlan {
            approved: Some(PlanApprover::User),
            reviewing: None,
            note: Some(note.to_owned()),
            ..WorkPlan::written("1. Add the button.".to_owned(), None)
        });
        entry.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("session-7".to_owned()),
            ..Worker::new(WorkerState::Working, None)
        });
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry}}))
            .unwrap();
        let id = ItemId::new("acme-demo-7").unwrap();

        let review = super::review_order(&store, &id, "3f9a2c1".to_owned(), None).unwrap();
        let qa = super::qa_order(
            &store,
            &id,
            ("n/a".to_owned(), "3f9a2c1".to_owned()),
            crate::domain::qa_port::QaFor::Item,
        )
        .unwrap();

        assert_eq!(
            review.plan.as_deref(),
            Some(format!("1. Add the button.\n\n{USER_NOTE}{note}").as_str())
        );
        assert_eq!(qa.note.as_deref(), Some(note));
    }

    /// Issue #81: the QA author's order carries the Worker's report, the PR text its newest
    /// `READY:` or `QA:` turn left; an Item whose Worker left none carries none.
    #[test]
    fn the_qa_order_carries_the_workers_report() {
        use crate::domain::Worker;
        use crate::domain::WorkerState;
        use crate::domain::carry::examples::{item, rated};
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let report =
            "Title: Add the export\n\nThe Export menu item does not exist: it cannot work.";
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        entry.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("session-7".to_owned()),
            pr_text: Some(report.to_owned()),
            ..Worker::new(WorkerState::Blocked, None)
        });
        let mut bare = rated(
            item("acme/demo", 8, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        bare.worker = Some(Worker::new(WorkerState::Blocked, None));
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry, "acme-demo-8": bare}}))
            .unwrap();
        let order = |n: &str| {
            super::qa_order(
                &store,
                &ItemId::new(n).unwrap(),
                ("n/a".to_owned(), "3f9a2c1".to_owned()),
                crate::domain::qa_port::QaFor::Item,
            )
            .unwrap()
        };

        assert_eq!(order("acme-demo-7").report.as_deref(), Some(report));
        assert_eq!(order("acme-demo-8").report, None);
    }

    /// Task 9 (review minor): a start the plan's rule holds that reaches the actor anyway (a
    /// rule bug, or a crafted store: an orphan of an Item planned first with no plan) is no
    /// start: its order carries the reason the fill fails with.
    #[test]
    fn a_start_order_the_plan_holds_fails_with_its_reason() {
        use crate::domain::carry::examples::{item, rated};
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut entry = serde_json::to_value(rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        ))
        .unwrap();
        // Planned first, with no plan.
        entry["rating"]["plan"] = serde_json::json!("needed");
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry}}))
            .unwrap();

        let order = super::start_order(
            &store,
            &ItemId::new("acme-demo-7").unwrap(),
            None,
            None,
            true,
            StartKind::First,
        )
        .unwrap();

        assert_eq!(
            order.plan,
            Err(crate::domain::planner::WAITS_FOR_ITS_PLAN.to_owned())
        );
    }

    /// Issue #107: a start's and a resume's orders carry the machine's "Agent tool hooks in
    /// Jarvis sessions": off with no `settings` doc, on once a taken doc turns them on.
    #[test]
    fn start_and_resume_orders_carry_the_machines_agent_hooks() {
        use crate::domain::Worker;
        use crate::domain::carry::examples::{item, rated};
        use crate::domain::cli_agent::AgentHooks;
        use crate::domain::{InboxDoc, InboxId};
        use crate::store::{Store, SystemClock};

        let dir = tempfile::TempDir::new().unwrap();
        let mut store = Store::open(dir.path(), std::sync::Arc::new(SystemClock)).unwrap();
        let mut entry = rated(
            item("acme/demo", 7, "todo"),
            "sonnet/high",
            "standard",
            None,
        );
        entry.worker = Some(Worker {
            id: Some("fake-7".to_owned()),
            session_id: Some("session-7".to_owned()),
            ..Worker::new(crate::domain::WorkerState::Done, None)
        });
        store
            .apply_patch(&serde_json::json!({"items": {"acme-demo-7": entry}}))
            .unwrap();
        let id = ItemId::new("acme-demo-7").unwrap();
        let hooks = |store: &Store| {
            let start = super::start_order(store, &id, None, None, false, StartKind::First)
                .unwrap()
                .hooks;
            let resume = super::resume_order(
                store,
                &id,
                "session-7".to_owned(),
                "continue".to_owned(),
                None,
                None,
                &[],
                false,
            )
            .unwrap()
            .permissions
            .hooks;
            (start, resume)
        };
        assert_eq!(hooks(&store), (AgentHooks::Off, AgentHooks::Off));
        let on: InboxDoc = serde_json::from_value(serde_json::json!({"kind": "settings",
            "agentHooks": true, "at": "2026-11-01T12:30:00.000Z",
            "doneAt": "2026-11-01T12:30:00.000Z", "note": null}))
        .unwrap();
        store
            .add_inbox(InboxId::new("1793534400905-settings-h").unwrap(), on)
            .unwrap();
        assert_eq!(hooks(&store), (AgentHooks::On, AgentHooks::On));
    }

    /// Without the guard a Worker start is handed to the Run apart, as its start.
    #[test]
    fn without_the_guard_a_worker_start_is_handed_apart() {
        let (kept, handed) = worker_side(mixed(), false);
        assert_eq!(kept, mixed()[1..].to_vec());
        assert_eq!(handed, mixed()[..1].to_vec());
    }
}
