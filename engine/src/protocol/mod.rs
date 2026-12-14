//! The protocol: the JSON-lines frames between the shell and the engine, and the relay
//! frames between the shell and the UI.
//!
//! The domain docs (`HudState`, `Question`, `InboxDoc`, `InboxEntry`) travel inside the
//! frames, without their engine-only fields but a few named ones (`scrub_engine_only`). The
//! frames are the DTO layer, and this module holds the only two translations: [`to_wire`] turns
//! a store [`Snapshot`] and the [`Live`] facts into a [`SnapshotFrame`], and [`ProtocolError`]
//! is made from a [`StoreError`]. Among the live facts is the sweep's last report
//! ([`Swept`], bounded resources Task 13), which `to_wire` shows as the snapshot's `resources`,
//! sizes in MB and ages in days.

#[cfg(test)]
mod engine_only_tests;
mod event;
pub mod gate;
mod gateway_req;
mod relay;
mod request;

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::batch_report;
use crate::domain::batch_view::{Focus, focus_of_item};
use crate::domain::dispatch;
use crate::domain::flow::{self, RepoFlows};
use crate::domain::machine_setup;
use crate::domain::park;
use crate::domain::repo_setup;
use crate::domain::room::{self, Room};
use crate::domain::routing::ModelClass;
use crate::domain::rules;
use crate::domain::step_strip::{self, StepStrip};
use crate::domain::sweep::{
    InUse, KeptWorktree, Leftover, MachineReport, NamedProc, NamedWorktree, SweepReport, Unnamed,
};
use crate::domain::tailnet::{Channel, TailnetFacts};
use crate::domain::tools::ToolAction;
use crate::domain::{
    BatchId, BatchState, CallHold, CallOf, CliAgent, DeviceId, GatewayStatus, GithubSignIn,
    GithubState, HoldLine, HostConfig, HostKind, HostList, HostName, HostState, HudState, InboxDoc,
    InboxEntry, InboxId, ItemId, Machine, PairingAsk, RepoName, SessionActivity, StartWait,
    Timestamp, account_fit,
};
use crate::host::protocol::Probe;
use crate::host::{HostCandidate, HostFacts};
use crate::store::{Snapshot, StoreError};

pub use event::{
    BatchView, ClassLabels, CloneState, CloneView, DeviceView, ErrorCode, Event, FirstLaunchView,
    GatewayPairResult, GatewayView, HostTestResult, HostView, IssueList, IssueRow, ItemView,
    LaneView, MachineResources, PairingAskView, PrReadView, ProtocolError, Reply, RepoChoice,
    RepoView, ResourceContainer, ResourceLeftover, ResourcePort, ResourceProcess, ResourceSession,
    ResourceWorktree, ReviewItemView, ReviewRequestRow, RoomLow, RoomView, RoundView, ServeView,
    SnapshotFrame, SourcePreview, TailscaleView, UnnamedResource,
};
pub use gate::{MAX_LINE_BYTES, SEND_LIMIT, SHELL_REQ_PREFIX};
pub use gateway_req::GatewayReqId;
pub use relay::{EngineState, EngineStatus, RelayFrame, RelayPayload};
pub use request::{REQUEST_TYPES, Request, unread_request};

/// The protocol version the engine speaks; `ui/src/protocol/version.ts` holds the same number
/// (50: the Review desk, the review item: `Item.requestedReview` (`RequestedReview`, its
/// `QuickRead`, `ChangeFacts`, `SentVerdict`, `DeepReview` and `TakeOver`, and
/// `ReviewEvent`), its engine-only `request`, `started`, `listedAt`, `connect` (Task 6c),
/// `pendingSend`, `unsent`, `unlisted`, `checks`, `laneOutcome`, `mergedByMergeStep` and `prEnded` left out of every frame, and the Reviews start card's `StartRow.review`, `StartRow.read` (`StartRead`), `StartRow.newRow`, and the `start` Question's `automatic` (`StartAutomatic`) and `since`, and the Reviews preview's `SourcePreview` `repos`, `drafts` and `rows` (`ReviewRequestRow`); the Review card, `Question`'s `review` answered by a `reviewAnswer` doc, and `ItemView.review`; the fast lane, `ItemView.review.lane` (`LaneView`, `LaneHold`) and the `outOfLane` command; the deep review's `deepReview` and `deepReviewQa` commands and `DeepQa`'s `state`, `url` and `tests` (`DeepQaState`); APPROVE n, the `batchSettings` doc's `approveLane` and its confirm card's `choice` `lane` (`LaneFacts`, `LaneRow`); the review round, `BatchView.round` (`RoundView`), `BatchReport.round` (`RoundReport`) and the `ReportOutcome`s `approved`, `changesAsked`, `commented` and `takenOver`;
/// and, changed in place under 50 before it shipped: `ChangeFacts`' `additions`, `deletions` and
/// `files` (in place of `lines`), `bumpFiles` (`BumpFiles`) and `devDependencies`, `LaneView.failed`,
/// `DeepQa.port`, `RoundView.endedCount`, `ReviewDraft.threads` as `DraftThread` and its
/// `findings`, `reviewers` and `checks` (`DraftChecks`), and `ReviewItemView.answered`; 49 was bounded resources, a machine's room and its floors: `StartWait` `disk` and `memory`, the
/// HUD's DISK FULL and LOW MEMORY, and `HostView.room` (`RoomView`, its floor `RoomLow`), the
/// sweep's `resources` and the model calls' `callHolds`; 48 was issue #154, the report's "Done by hand": `BatchReport.byHand`, each step a person did outside the flow (`ByHand`, `HandStep`); 47 was issue #128, the PR Item's actions: the commands `readPr` and `mergePr`, and
/// `ItemView.prRead`, the newest read of its PR (its time and error); 46 was issue #96, the report's tokens: `BatchReport.tokens`, `ReportRow.tokens` and `steps`
/// (`StepTokens`), read from the agent sessions' transcripts; 45 was issue #107, the `settings` doc's `agentHooks`, "Agent tool hooks in Jarvis sessions";
/// 44 was issue #107's model limit in the HUD: the strip box's `aboveLimit`, a report row's
/// `ranOn` and `aboveLimit`, the report's `aboveLimit`; 43 was issue #114, the `settings` doc's
/// `keepWorktrees`; 42 was issue #139, a QA test's `by`: `person` for a test the automated QA run cannot do, which
/// it skips and the card shows as one a person runs; 41 was issue #130, the Setup row
/// `prFooter`, the line a PR body ends with in place of the template's footer; 40 was issue #77, the QA card's `qaDecision`: whether the change needs
/// manual QA and why; 39 was issue #85, the QA plan's mode: the Setup row `previewServer` and
/// the QA card's `serve`;
/// 38 was issue #83, the QA server's port and environment values: the Setup rows `serverEnv`
/// and `qaPort`; 37 was issue #84, the QA readiness check: the Setup row `qaReady`, the QA card's `ready` and
/// the commands `checkQaServer` and `restartQaServer`; 36 was issue #95, a QA test's `kept` (a
/// kept PASS's round and commit) and `why` (why a later round asks it); 35 was issue #94, the
/// Plan card's `overlaps`, the other plans of the batch that change the same files, and the
/// `planAnswer` doc's `runAfter`; 34 was issue #87, a `planAnswer` Approve's
/// `text`: the user's note on the plan; 33 was
/// issue #96, `UsageRules.holdNewAbove`, the new-work rule: above it of the five hours an
/// Item that never started waits; 32 was issue #102, `ItemView.session`, whether an Item's agent
/// session runs a turn now; 31 was
/// issue #92, the Plan card's detail `claims`, each claim with its mark; 30 was issue #89,
/// the Setup row `branchPattern`, the name of each Item's own branch; 29 was issue #90, an Item done without a PR: `ReportOutcome::NoPr`, `ReportRow.writes`,
/// `BatchReport.noPr` and `Rating.noCode`).
/// Any change to a UI–engine frame bumps it (Ruling RB-8): a remote tab can be older than its
/// engine, and a test holds the generated bindings' hash beside the number.
pub const PROTOCOL_VERSION: u32 = 50;

/// The running engine's version, its `Cargo.toml`'s, which every snapshot carries (spec S6).
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a snapshot carries besides the store's state: facts of the running engine, never
/// stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Live {
    /// What is known of each host, by name; a listed host without an entry is connecting.
    pub hosts: BTreeMap<HostName, HostFacts>,
    /// The WSL distros to offer as hosts.
    pub host_candidates: Vec<HostCandidate>,
    /// Whether the GitHub calls go through.
    pub github: GithubState,
    /// The hosts the live Run waits for: a rating's host that is down, or the host the start
    /// step's login wait is held by. Empty once the Run's task ends.
    pub awaited: BTreeSet<HostName>,
    /// Whether the gateway listens, as its task last reported.
    pub gateway: GatewayLive,
    /// Each machine's tool installs and sign-ins (user-flow P5, D6), by name.
    pub tool_actions: BTreeMap<HostName, Vec<ToolAction>>,
    /// The clones Jarvis makes or failed to make (user-flow P5, D11), by repository and
    /// machine: `cloning` or `failed`; a found or missing clone is read from the scans.
    pub clone_states: BTreeMap<(RepoName, HostName), CloneState>,
    /// The desktop's ssh config aliases not listed as hosts (user-flow P5, D15).
    pub ssh_aliases: Vec<String>,
    /// Which followed Workers' sessions run a turn now, as the agents poll last read them
    /// (issue #102): `ItemView.session`. A Worker left out is not known.
    pub sessions: BTreeMap<ItemId, SessionActivity>,
    /// The newest read of each Item's PR (issue #128): `ItemView.prRead`.
    pub pr_reads: BTreeMap<ItemId, PrReadView>,
    /// What each Item's one-shot work waits for now, as the executor last said (bounded
    /// resources, `work::room`: checks, an own command, an automated QA run, a dev server's or
    /// an agent's start waiting for room): "What holds work now" and `ItemView.waits` list it
    /// beside the dispatch's holds. An Item left out waits for nothing the executor holds.
    pub waits: BTreeMap<ItemId, StartWait>,
    /// The model calls of no Item (a setup read, an issue draft) that wait for a model place,
    /// each with the machine it waits on, as the executor last said (bounded resources, fix
    /// round 1, I1): the snapshot's `callHolds`, and a setup read's Items say MODEL PLACE.
    pub call_waits: BTreeMap<CallWaiter, HostName>,
    /// What the sweep found (bounded resources, Task 13): the snapshot's `resources`. None
    /// under the write guard, where no sweep runs; a default one before the first sweep, which
    /// shows every machine unknown.
    pub sweep: Option<Swept>,
}

/// The sweep's last report, when it was made, and when each machine was last read (bounded
/// resources, Task 13): live facts, never stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Swept {
    /// The last report.
    pub report: SweepReport,
    /// When the last sweep's report was made; none before the first.
    pub read_at: Option<Timestamp>,
    /// When the sweep last found each machine answering, in this engine's run.
    pub last_read: BTreeMap<HostName, Timestamp>,
}

impl Swept {
    /// Takes the report `report` made at `at`: each machine it knows was read then.
    pub(crate) fn took(&mut self, report: SweepReport, at: Timestamp) {
        for (host, machine) in &report.machines {
            if let (Some(host), MachineReport::Known { .. }) = (host, machine) {
                self.last_read.insert(host.clone(), at.clone());
            }
        }
        self.report = report;
        self.read_at = Some(at);
    }
}

/// A model call of no Item (bounded resources): what it is, its repository, and a draft's
/// request.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CallWaiter {
    /// A setup read or an issue draft.
    pub what: CallOf,
    /// The repository.
    pub repo: RepoName,
    /// A draft's request; none for a setup read.
    pub request: Option<InboxId>,
}

/// The gateway's listener as its task reports each try to bind: live, never stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GatewayLive {
    /// The newest start known, from a report or new settings; a report of an older one is
    /// stale.
    start: Option<u64>,
    /// Whether it listens.
    pub listening: bool,
    /// Why its last try failed.
    pub error: Option<String>,
    /// The devices that hold a socket on it now, as its last report of the newest start said.
    pub connected: BTreeSet<DeviceId>,
    /// The way Tailscale's requests come in (D17), from the program the last read found;
    /// `loopback` until a read found one that gives the socket.
    pub channel: Channel,
    /// Why the channel is `loopback` where the program would give the socket (D1: a socket
    /// path over the system's limit); shown as the gateway's `error` while no listener error
    /// stands.
    pub channel_note: Option<String>,
    /// What the engine last read of the desktop's Tailscale (D9); none read (Tailscale
    /// `missing`) until the first read.
    pub tailnet: TailnetFacts,
    /// Jarvis's own serve handler (D7, D8).
    pub serve: ServeView,
    /// The open pairing asks, in the order they came (D15): Task 10 makes them; none until then.
    pub asks: Vec<PairingAsk>,
}

impl GatewayLive {
    /// Takes the report of the try for start `start_no`; `false` when it is of an older start
    /// than the newest one known, or changes nothing.
    pub(crate) fn changed(&mut self, start_no: u64, status: GatewayStatus) -> bool {
        if !self.takes(start_no) {
            return false;
        }
        let (listening, error) = match status {
            GatewayStatus::Listening => (true, None),
            GatewayStatus::Failed(reason) => (false, Some(reason)),
        };
        let changed = self.listening != listening || self.error != error;
        self.listening = listening;
        self.error = error;
        changed
    }

    /// Takes the report, for start `start_no`, of the devices that hold a socket now (spec S6:
    /// a device is connected from its first socket's open to its last one's close); `false` when
    /// it is of an older start than the newest one known, or changes nothing.
    pub(crate) fn connected(&mut self, start_no: u64, devices: BTreeSet<DeviceId>) -> bool {
        if !self.takes(start_no) || self.connected == devices {
            return false;
        }
        self.connected = devices;
        true
    }

    /// The settings changed and made start `start_no`: the listener of the old ones is going,
    /// any report of an older start is stale however late it comes, and the new one's first
    /// try has not reported yet. Its sockets are closing too; a listener the new start keeps
    /// reports its own again.
    pub(crate) fn reset(&mut self, start_no: u64) {
        self.start = Some(start_no);
        self.listening = false;
        self.error = None;
        self.connected.clear();
    }

    /// Whether a report of start `start_no` is current: not older than the newest start known,
    /// which it then becomes.
    fn takes(&mut self, start_no: u64) -> bool {
        if self.start.is_some_and(|newest| start_no < newest) {
            return false;
        }
        self.start = Some(start_no);
        true
    }
}

/// `state` without the engine-only fields (`#[ts(skip)]`) that fill each snapshot and go to
/// each paired browser (pre-public review P2): the texts and lists (an Item's plan, review,
/// research, route, a Worker's PR text and last message, a PR's design rows and round, the
/// session logs), and the marks no frame reader needs. The store keeps them all.
///
/// Kept on the wire, though the HUD's types do not have them (Rulings P5-R51, P5-R52):
/// - `workspace.batchIds`: the shell's debug "Play a sequence" reads it
///   (`shell/src/tray/sequence.rs`, `holds_a_real_run`) to refuse to write over a real Run;
/// - `workspace.trusted`, a batch's `boardAwaited`, a Worker's `id`, `sessionId` and
///   `pending`, a PR's `designHead` and `designCopy`: the engine's integration tests
///   (`engine/tests/run_*.rs`) follow the engine by them in the frames.
///
/// Most are a few bytes. A Worker's `pending` is not always: a pending resume carries the text
/// that goes on the Worker's stdin (the user's words, a fix round). The desktop's frame keeps it
/// for those tests; a paired device's does not (`stdio::writer::for_remote` clears it).
fn scrub_engine_only(state: &mut crate::domain::HudState) {
    let workspace = &mut state.workspace;
    if let Some(paused) = workspace.paused.as_mut() {
        paused.held.clear();
        paused.before.clear();
    }
    workspace.usage_held = crate::domain::UsageHeld::default();
    workspace.token_budget = crate::domain::token_budget::TokenBudget::default();
    workspace.question_ids.clear();
    workspace.trusting.clear();
    for batch in workspace.batches.values_mut() {
        batch.boarded = false;
        batch.elsewhere.clear();
        batch.usage_marks = None;
        batch.pace = crate::domain::rating_pace::RatePace::default();
        batch.status_options.clear();
    }
    state.session_logs.clear();
    // The flow files' versions hold prompt texts (P4 Task 11): the snapshot's `flows.<repo>.file`
    // shows where each stands.
    state.flow_files.clear();
    // What a seed wrote (issue #15): the test data card says what the user needs of it.
    state.seeded = None;
    for item in state.items.values_mut() {
        scrub_item(item);
    }
}

/// `item` without its engine-only fields, its Worker's and its PR's, but the kept ones
/// ([`scrub_engine_only`]).
fn scrub_item(item: &mut crate::domain::Item) {
    // An Item's copy of its flow holds prompt texts (P4, cut 8).
    item.flow_run = None;
    // The own branch's name is the engine's: the HUD reads the PR's (issue #89).
    item.branch = None;
    item.step_ask = None;
    item.granted_steps.clear();
    item.retried_steps.clear();
    item.own_done.clear();
    item.own_runs.clear();
    item.research = None;
    item.brainstorm = None;
    item.class_before_hold = None;
    item.cherry_pick_of = None;
    item.merged_head = None;
    item.checked_ignored = None;
    item.review = None;
    item.start_taken_back_at = None;
    item.held_for_yes = false;
    item.kept_from_batch = false;
    item.request_text = None;
    item.labels.clear();
    item.assigned_to_others.clear();
    item.changed_paths = None;
    item.qa_decision = None;
    item.left_blocked = false;
    item.tokens = crate::domain::token_use::TokenUse::default();
    item.route = None;
    item.plan = None;
    // A pending send (and an unsent one) holds the user's review text, and the Start record and
    // the card's listing are the rules' own keys of a round, and the connect step is the rules'
    // own sequencing: none is the HUD's, nor a paired device's. What the HUD needs of the Start
    // reaches it derived, as `ItemView.review` (`opened`, `answered`), so it never restates the
    // engine's round rule. The lane's checks reach the HUD as
    // `ItemView.review.lane`, never raw. A deep review's diff lines only fit its threads at
    // the send; its machine and its QA's login only route its QA's calls. A take over's wait for its
    // Worker, whether its head is Jarvis's own push and where its Issue step stands are the rules'
    // own sequencing too. How the PR ended only feeds the round's report and the archive.
    if let Some(review) = item.requested_review.as_mut() {
        review.request = 0;
        review.started = None;
        review.listed_at = None;
        review.connect = None;
        review.pending_send = None;
        review.unsent = None;
        review.unlisted = false;
        review.checks = None;
        review.lane_outcome = None;
        review.merged_by_merge_step = false;
        review.pr_ended = false;
        if let Some(taken) = review.taken_over.as_mut() {
            taken.worker_waits = false;
            taken.before_push = None;
            taken.pushed = false;
            taken.issue_step = crate::domain::review_items::IssueStep::NotRun;
        }
        if let Some(deep) = review.deep.as_mut() {
            deep.diff_lines = None;
            deep.machine = None;
            if let Some(qa) = deep.qa.as_mut() {
                qa.login = None;
            }
        }
    }
    if let Some(worker) = item.worker.as_mut() {
        worker.last_result = None;
        worker.resumed = false;
        worker.delivered = false;
        worker.held = false;
        worker.blocked_after_deny = false;
        worker.conflict = None;
        worker.last_message = None;
        worker.escalated = false;
        worker.granted = false;
        worker.window_held = false;
        worker.try_began = None;
        worker.pr_text = None;
        worker.fix_turn = None;
        worker.resume_turn = None;
    }
    if let Some(pr) = item.pr.as_mut() {
        pr.head = None;
        pr.head_ref = None;
        pr.head_repo = None;
        pr.design_rows = None;
        pr.design_against = None;
        pr.open_round = None;
    }
}

/// `doc` with no prompt text (P4, the rulings' cut 8): a `flows` or `myDefaults` doc's full
/// prompts are left out of the snapshot; `prompt.get` reads one, and the snapshot's `flows`
/// says which are set. A request doc's engine-only `draftsFor` is left out too (P5-R52).
fn without_prompts(mut doc: InboxDoc) -> InboxDoc {
    if let InboxDoc::Request { drafts_for, .. } = &mut doc {
        *drafts_for = None;
    }
    let layer = match &mut doc {
        InboxDoc::Flows { layer, .. } => Some(&mut **layer),
        InboxDoc::MyDefaults { flows, .. } => flows.as_deref_mut(),
        _ => None,
    };
    if let Some(layer) = layer {
        flow::scrub_prompts(layer);
    }
    doc
}

/// The snapshot frame of `snapshot` and `live`: the inbox map becomes a list, ordered by id,
/// each stored host, in the stored order, gets its live facts, each connected repository
/// its Setup ([`repo_views`]), and each Item its step strip; the engine-only work the state
/// stores is scrubbed ([`scrub_engine_only`]).
#[must_use]
pub(crate) fn to_wire(mut snapshot: Snapshot, live: &Live) -> SnapshotFrame {
    went_down_lines(&mut snapshot.state, live);
    let sign_ins = github_sign_ins(&snapshot.hosts, live);
    let repos = repo_views(&snapshot, live);
    let strips = strips(&snapshot);
    let holds = holds(&snapshot, live);
    let item_views = item_views(&snapshot.state, &snapshot.inbox, &holds, live);
    let batch_views = batch_views(&snapshot);
    let flows = flows_view(&snapshot);
    let my_defaults = flow::my_defaults_view(&snapshot.inbox);
    let reports = snapshot.batches.reports;
    scrub_engine_only(&mut snapshot.state);
    SnapshotFrame {
        rev: snapshot.rev,
        engine_version: ENGINE_VERSION.to_owned(),
        state: snapshot.state,
        inbox: snapshot
            .inbox
            .into_iter()
            .map(|(id, doc)| InboxEntry {
                id,
                doc: without_prompts(doc),
            })
            .collect(),
        hosts: snapshot
            .hosts
            .as_slice()
            .iter()
            .map(|host| host_view(host, live, &sign_ins))
            .collect(),
        first_launch: first_launch(&snapshot.hosts, live),
        host_candidates: candidates(&snapshot.hosts, live),
        ssh_aliases: live.ssh_aliases.clone(),
        github: live.github.clone(),
        gateway: GatewayView {
            enabled: snapshot.gateway.settings.enabled,
            port: snapshot.gateway.settings.port(),
            listening: live.gateway.listening,
            error: live
                .gateway
                .error
                .clone()
                .or_else(|| live.gateway.channel_note.clone()),
            pair_by_itself: snapshot.gateway.pair_by_itself,
            devices_change_what_runs: snapshot.gateway.devices_change_what_runs,
            channel: live.gateway.channel,
            tailscale: tailscale_view(&live.gateway.tailnet, &live.gateway.serve),
            asks: live
                .gateway
                .asks
                .iter()
                .map(|ask| PairingAskView {
                    id: ask.id.clone(),
                    name: ask.name.clone(),
                    asked_at: ask.asked_at.clone(),
                    expires_at: ask.expires_at.clone(),
                })
                .collect(),
            devices: snapshot
                .gateway
                .devices
                .into_iter()
                .map(|device| DeviceView {
                    connected: live.gateway.connected.contains(&device.id),
                    id: device.id,
                    name: device.name,
                    paired_by: device.paired_by,
                    paired_at: device.paired_at,
                    last_seen_at: device.last_seen_at,
                })
                .collect(),
            changes: snapshot.gateway.changes,
        },
        classes: class_labels(CliAgent::Claude),
        flows,
        my_defaults,
        repos,
        strips,
        item_views,
        batch_views,
        reports,
        holds,
        call_holds: call_holds(live),
        resources: live
            .sweep
            .as_ref()
            .map(|swept| resources(&snapshot.hosts, &live.hosts, swept))
            .unwrap_or_default(),
    }
}

/// Each batch's view: its counts and whether it is all done for now (P3 Task 6).
fn batch_views(snapshot: &Snapshot) -> BTreeMap<BatchId, BatchView> {
    snapshot
        .state
        .workspace
        .batches
        .values()
        .map(|batch| {
            let counts = snapshot
                .batches
                .counts
                .get(&batch.id)
                .copied()
                .unwrap_or_default();
            let round = snapshot.batches.rounds.get(&batch.id);
            let view = BatchView {
                all_done: batch_report::all_done_for_now(batch, counts, round),
                items: counts.items,
                ended: counts.ended,
                left_blocked: counts.left_blocked,
                round: round.map(|round| RoundView {
                    started_at: round.started_at.clone(),
                    ended: round.ended,
                    count: u32::try_from(round.items.len()).unwrap_or(u32::MAX),
                    ended_count: round.ended_items,
                }),
            };
            (batch.id.clone(), view)
        })
        .collect()
}

/// Jarvis's tick proposal for stored host `host` (P5-C6): its probe says whether the agent
/// tool is there.
fn proposal_of(host: &HostConfig, live: &Live) -> machine_setup::TickProposal {
    let probe = live
        .hosts
        .get(&host.name)
        .and_then(|facts| facts.probe.as_ref());
    machine_setup::proposed_tick(
        &host.name,
        host.kind == HostKind::Local,
        probe.map(|probe| probe.claude.is_some()),
    )
}

/// The desktop's Tailscale as the snapshot shows it (D9): what the engine last read, with
/// Jarvis's own serve handler. The login is the desktop's; a remote device's writer leaves it
/// out (`stdio::writer`).
fn tailscale_view(facts: &TailnetFacts, serve: &ServeView) -> TailscaleView {
    TailscaleView {
        state: facts.state.clone(),
        dns_name: facts.dns_name.clone(),
        login: facts.login.clone(),
        tagged: facts.tagged,
        serve: serve.clone(),
    }
}

/// The WSL candidates with Jarvis's own tick proposal on each (D3, P5-C6): `proposed` where the
/// look found the agent tool and the distro is not listed.
fn candidates(hosts: &HostList, live: &Live) -> Vec<HostCandidate> {
    let unlisted = |distro: &str| {
        !hosts
            .as_slice()
            .iter()
            .any(|host| matches!(&host.kind, HostKind::Wsl { distro: listed } if listed == distro))
    };
    let looks: Vec<machine_setup::DistroLook> = live
        .host_candidates
        .iter()
        .map(|candidate| machine_setup::DistroLook {
            distro: candidate.distro.clone(),
            has_agent_tool: candidate.has_claude && unlisted(&candidate.distro),
        })
        .collect();
    let proposed = machine_setup::preticked(&looks);
    live.host_candidates
        .iter()
        .map(|candidate| HostCandidate {
            proposed: proposed.contains(&candidate.distro),
            ..candidate.clone()
        })
        .collect()
}

/// One stored host as the snapshot shows it: its stored name, kind and settings, its live
/// facts, the engine's clone folder (P5-R24), its system (P5-R25), its actions and commands,
/// its account fit and Jarvis's proposal (P5-C6).
fn host_view(host: &HostConfig, live: &Live, sign_ins: &[GithubSignIn]) -> HostView {
    let facts = live.hosts.get(&host.name).cloned().unwrap_or_default();
    let clone_folder = facts
        .probe
        .as_ref()
        .and_then(|probe| probe.home.as_deref())
        .and_then(|home| {
            crate::host::clone_root(&host.kind, &host.settings.clone_roots, Some(home))
        });
    HostView {
        name: host.name.clone(),
        kind: host.kind.clone(),
        settings: host.settings.clone(),
        state: facts.state,
        // The config folder is the engine's, not the HUD's; the searched `PATH` is the HUD's
        // too since protocol 15 (Settings › Machines, issue #24); the helper's clock never
        // gets this far (`HostFacts::apply`).
        probe: facts.probe.map(|probe| Probe {
            config: None,
            ..probe
        }),
        auth: facts.auth,
        clones: facts.scan.clones,
        clone_roots: facts.scan.roots,
        clone_folder,
        system: facts.os.as_deref().and_then(system_name).map(str::to_owned),
        awaited: live.awaited.contains(&host.name),
        actions: live
            .tool_actions
            .get(&host.name)
            .cloned()
            .unwrap_or_default(),
        commands: facts
            .os
            .as_deref()
            .and_then(crate::domain::tools::Platform::from_os)
            .map(crate::domain::tools::commands)
            .unwrap_or_default(),
        account: account_fit(sign_ins, &host.name),
        proposed: proposal_of(host, live).agents,
        proposed_why: proposal_of(host, live).why,
        room: facts.room.as_ref().map(room_view),
        builds_auto: crate::domain::builds_auto(
            facts
                .room
                .and_then(|room| room.memory)
                .map(|memory| memory.total),
        ),
    }
}

/// The user's word for a helper's system (`std::env::consts::OS`, its `hello`; P5-R25): none
/// for a system Jarvis does not run on.
fn system_name(os: &str) -> Option<&'static str> {
    match os {
        "windows" => Some("Windows"),
        "macos" => Some("macOS"),
        "linux" => Some("Linux"),
        _ => None,
    }
}

/// Whether the Machines screen's Continue may go on (P5-C6, `machine_setup::may_continue`),
/// over the stored hosts and their live tools, logins and account fits; and the machine the
/// Tie `All` clones a repository on that no machine holds (P5-R33, `repo_setup::all_clones_on`).
fn first_launch(hosts: &HostList, live: &Live) -> FirstLaunchView {
    use machine_setup::{MachineReady, ToolReady};
    let sign_ins = github_sign_ins(hosts, live);
    let ready = |found: bool, signed_in: bool| match (found, signed_in) {
        (false, _) => ToolReady::Missing,
        (true, false) => ToolReady::SignedOut,
        (true, true) => ToolReady::SignedIn,
    };
    let machines: Vec<MachineReady> = hosts
        .as_slice()
        .iter()
        .map(|host| {
            let facts = live.hosts.get(&host.name);
            let probe = facts.and_then(|facts| facts.probe.as_ref());
            let auth = facts.and_then(|facts| facts.auth.as_ref());
            MachineReady {
                name: host.name.clone(),
                ticked: host.settings.agents,
                claude: ready(
                    probe.is_some_and(|probe| probe.claude.is_some()),
                    auth.is_some_and(|auth| auth.claude.logged_in),
                ),
                gh: ready(
                    probe.is_some_and(|probe| probe.gh.is_some()),
                    auth.is_some_and(|auth| auth.gh.logged_in),
                ),
                account: account_fit(&sign_ins, &host.name),
            }
        })
        .collect();
    let answer = machine_setup::may_continue(&machines);
    FirstLaunchView {
        may_continue: answer.ok,
        why: answer.why,
        clones_on: repo_setup::all_clones_on(&self::machines(hosts, live), |_| false),
    }
}

/// Each stored host's GitHub sign-in, in order (D5): its tick and its live `gh` login, while
/// `gh` is signed in. What the one-account rule reads (`domain::account_fit`).
pub(crate) fn github_sign_ins(hosts: &HostList, live: &Live) -> Vec<GithubSignIn> {
    hosts
        .as_slice()
        .iter()
        .map(|host| GithubSignIn {
            name: host.name.clone(),
            ticked: host.settings.agents,
            login: live
                .hosts
                .get(&host.name)
                .and_then(|facts| facts.auth.as_ref())
                .filter(|auth| auth.gh.logged_in)
                .and_then(|auth| auth.gh.login.clone()),
        })
        .collect()
}

/// The machines the dispatch reads (P3 Task 7, P5 Task 2): the stored hosts in the user's
/// order, each with its agents at once, whether it takes a start now
/// (`HostState::takes_starts`), its tick and its GitHub account's fit. The one boundary the
/// actor's dispatch and the snapshot's holds share.
pub(crate) fn machines(hosts: &HostList, live: &Live) -> Vec<Machine> {
    let sign_ins = github_sign_ins(hosts, live);
    hosts
        .as_slice()
        .iter()
        .map(|host| Machine {
            name: host.name.clone(),
            agents_at_once: host.settings.agents_at_once,
            up: live
                .hosts
                .get(&host.name)
                .is_none_or(|facts| facts.state.takes_starts()),
            ticked: host.settings.agents,
            account: account_fit(&sign_ins, &host.name),
            low: live
                .hosts
                .get(&host.name)
                .and_then(|facts| facts.room.as_ref())
                .and_then(room::low),
        })
        .collect()
}

/// "What holds work now" (Ruling R43, `dispatch::holds_now`): over the [`machines`], and the
/// Items the inbox slice parks; then each Item's one-shot work the executor holds for room
/// (`Live::waits`, `dispatch::live_hold`) that the dispatch does not list, in id order. An Item
/// held for its repository's setup while the setup read waits for a model place waits for that
/// place (`Live::call_waits`, fix round 1, I1): its line names the machine.
fn holds(snapshot: &Snapshot, live: &Live) -> Vec<HoldLine> {
    let machines = machines(&snapshot.hosts, live);
    let parked = park::parked(&snapshot.state, &snapshot.inbox);
    let mut lines = dispatch::holds_now(&snapshot.state, &parked, &machines);
    for line in lines
        .iter_mut()
        .filter(|line| line.wait == StartWait::Setup)
    {
        let repo = snapshot
            .state
            .items
            .get(&line.item)
            .and_then(|item| RepoName::new(item.repo.as_str()).ok());
        let place = repo.and_then(|repo| {
            live.call_waits.get(&CallWaiter {
                what: CallOf::Setup,
                repo,
                request: None,
            })
        });
        if let Some(host) = place {
            line.wait = StartWait::CallPlace;
            line.reason = format!("{}{host}", dispatch::WAITS_FOR_A_MODEL_PLACE_ON);
        }
    }
    let live_lines: Vec<HoldLine> = live
        .waits
        .iter()
        .filter(|(id, _)| !parked.contains(*id) && !lines.iter().any(|line| line.item == **id))
        .filter_map(|(id, wait)| {
            let item = snapshot.state.items.get(id)?;
            Some(HoldLine {
                item: id.clone(),
                reason: dispatch::live_hold(item, *wait)?,
                wait: *wait,
            })
        })
        .collect();
    if !live_lines.is_empty() {
        lines.extend(live_lines);
        lines.sort_by(|left, right| left.item.cmp(&right.item));
    }
    lines
}

/// The snapshot's `resources` (bounded resources, Task 13; board 3.13): each machine of
/// `hosts` in order, unknown until the sweep read it and while it is not up now (`facts`: a
/// machine that went since the last sweep is unknown with its `lastRead`, fix round 1, I3),
/// then each machine the report names that is no longer listed (and the records that name no
/// machine), as unknown.
fn resources(
    hosts: &HostList,
    facts: &BTreeMap<HostName, HostFacts>,
    swept: &Swept,
) -> Vec<MachineResources> {
    let listed: Vec<Option<HostName>> = hosts
        .as_slice()
        .iter()
        .map(|host| Some(host.name.clone()))
        .collect();
    let others = swept
        .report
        .machines
        .keys()
        .filter(|host| !listed.contains(host))
        .cloned();
    let unknown = |host: &Option<HostName>| MachineResources::Unknown {
        host: host.clone(),
        last_read: host
            .as_ref()
            .and_then(|host| swept.last_read.get(host))
            .cloned(),
    };
    let mut out: Vec<MachineResources> = listed
        .iter()
        .map(|host| {
            let up = host
                .as_ref()
                .and_then(|host| facts.get(host))
                .is_some_and(|facts| facts.state == HostState::Ok);
            match (swept.report.machines.get(host), &swept.read_at) {
                (
                    Some(MachineReport::Known {
                        leftovers,
                        kept,
                        unnamed,
                        live,
                    }),
                    Some(at),
                ) if up => known_resources(host.clone(), at, (leftovers, kept, unnamed, live)),
                _ => unknown(host),
            }
        })
        .collect();
    out.extend(others.map(|host| unknown(&host)));
    out
}

/// Bytes as whole MB (10^6), at most `u32::MAX`.
fn mb(bytes: u64) -> u32 {
    u32::try_from(bytes / 1_000_000).unwrap_or(u32::MAX)
}

/// Whole days from `from` (epoch ms) to `at`.
fn days_since(from: u64, at: &Timestamp) -> u32 {
    let now = u64::try_from(at.epoch_millis()).unwrap_or_default();
    u32::try_from(now.saturating_sub(from) / (24 * 60 * 60 * 1000)).unwrap_or(u32::MAX)
}

/// A path as the HUD shows it.
fn shown(path: &std::path::Path) -> String {
    path.display().to_string()
}

/// A machine the sweep read at `at`, as the snapshot shows it.
fn known_resources(
    host: Option<HostName>,
    at: &Timestamp,
    (leftovers, kept, unnamed, live): (&[Leftover], &[KeptWorktree], &[Unnamed], &InUse),
) -> MachineResources {
    let worktree = |tree: &NamedWorktree, kept_days: Option<u32>| ResourceWorktree {
        item: tree.owner.item.clone(),
        name: tree.owner.name.clone(),
        path: shown(&tree.path),
        mb: tree.bytes.map(mb),
        kept_days,
    };
    MachineResources::Known {
        host,
        read_at: at.clone(),
        sessions: live.rows_read.then(|| {
            live.sessions
                .iter()
                .map(|row| ResourceSession {
                    item: row.owner.item.clone(),
                    name: row.owner.name.clone(),
                    state: row.state.clone(),
                })
                .collect()
        }),
        worktrees: live
            .worktrees
            .iter()
            .map(|tree| worktree(tree, None))
            .chain(kept.iter().map(|kept| {
                worktree(
                    &kept.worktree,
                    Some(u32::try_from(kept.days).unwrap_or(u32::MAX)),
                )
            }))
            .collect(),
        ports: live
            .ports
            .iter()
            .map(|port| ResourcePort {
                port: port.port,
                kind: port.kind,
                item: port.item.clone(),
            })
            .collect(),
        processes: live
            .procs_read
            .then(|| live.procs.iter().map(process_resource).collect()),
        docker: live.docker,
        containers: live
            .containers
            .iter()
            .map(|container| ResourceContainer {
                item: container.owner.item.clone(),
                name: container.owner.name.clone(),
                container: container.name.clone(),
                image: container.image.clone(),
                state: container.state.clone(),
            })
            .collect(),
        unnamed: unnamed.iter().map(unnamed_resource).collect(),
        leftovers: leftovers
            .iter()
            .map(|left| leftover_resource(left, at))
            .collect(),
    }
}

/// A thing no record names, as the snapshot shows it.
fn unnamed_resource(thing: &Unnamed) -> UnnamedResource {
    match thing {
        Unnamed::Row { name, state, .. } => UnnamedResource::Session {
            name: name.clone(),
            state: state.clone(),
        },
        Unnamed::Worktree { path, bytes } => UnnamedResource::Worktree {
            path: shown(path),
            mb: bytes.map(mb),
        },
        Unnamed::Stage(stage) => UnnamedResource::Stage {
            folder: stage.folder.clone(),
            mb: mb(stage.bytes),
        },
        Unnamed::Proc { pid, program, root } => UnnamedResource::Process {
            pid: *pid,
            program: program.clone(),
            path: shown(root),
        },
        Unnamed::Container { name, root } => UnnamedResource::Container {
            container: name.clone(),
            path: shown(root),
        },
    }
}

/// A process in a worktree the record names, as the snapshot shows it.
fn process_resource(proc: &NamedProc) -> ResourceProcess {
    ResourceProcess {
        item: proc.owner.item.clone(),
        name: proc.owner.name.clone(),
        pid: proc.pid,
        program: proc.program.clone(),
    }
}

/// A leftover, as the snapshot shows it at `at`.
fn leftover_resource(left: &Leftover, at: &Timestamp) -> ResourceLeftover {
    ResourceLeftover {
        item: left.owner.item.clone(),
        name: left.owner.name.clone(),
        repo: left.repo.clone(),
        ended_days: left.ended_at.map(|ended| days_since(ended, at)),
        path: left.worktree.as_ref().map(|tree| shown(&tree.path)),
        worktree_read: left.worktree_read,
        mb: left.worktree.as_ref().and_then(|tree| tree.bytes).map(mb),
        sessions: left.rows.clone(),
        stages: left
            .stages
            .iter()
            .map(|stage| stage.folder.clone())
            .collect(),
        processes: left
            .procs
            .as_ref()
            .map(|procs| procs.iter().map(process_resource).collect()),
        containers: left.containers.as_ref().map(|containers| {
            containers
                .iter()
                .map(|container| container.name.clone())
                .collect()
        }),
    }
}

/// The model calls of no Item that wait for a model place (`Live::call_waits`): the snapshot's
/// `callHolds`, in their order.
fn call_holds(live: &Live) -> Vec<CallHold> {
    live.call_waits
        .iter()
        .map(|(waiter, host)| CallHold {
            what: waiter.what,
            repo: waiter.repo.clone(),
            request: waiter.request.clone(),
            host: host.clone(),
            reason: format!("{}{host}", dispatch::WAITS_FOR_A_MODEL_PLACE_ON),
            wait: StartWait::CallPlace,
        })
        .collect()
}

/// A machine's room as the HUD shows it ([`RoomView`]): the free disk of its fullest folder in
/// whole GB, its available memory in tenths of a GB, and which floor holds new work
/// (`room::low`) with its value.
#[must_use]
pub(crate) fn room_view(room: &Room) -> RoomView {
    let rounded =
        |bytes: u64, unit: u64| u32::try_from((bytes + unit / 2) / unit).unwrap_or(u32::MAX);
    let (low, floor) = match room::low(room) {
        Some(room::Low::Disk { folder, .. }) => (
            Some(RoomLow::Disk),
            room.disks
                .iter()
                .find(|disk| disk.folder == folder)
                .map(|disk| room::disk_floor(disk.total)),
        ),
        Some(room::Low::Memory { available }) if available < room::MEMORY_FLOOR_BYTES => {
            (Some(RoomLow::Memory), Some(room::MEMORY_FLOOR_BYTES))
        }
        Some(room::Low::Memory { .. }) => (Some(RoomLow::Pressure), None),
        None => (None, None),
    };
    RoomView {
        disk_free_gb: room
            .disks
            .iter()
            .map(|disk| disk.free)
            .min()
            .map(|free| rounded(free, 1_000_000_000)),
        memory_free_tenths_gb: room
            .memory
            .map(|memory| rounded(memory.available, 100_000_000)),
        low,
        floor_tenths_gb: floor.map(|bytes| rounded(bytes, 100_000_000)),
    }
}

/// Each Item's view: its batch's mark; none (the HUD shows `LOOSE`) for a loose Item, for one
/// the loose group follows now (a running Item of a batch that ended, Task 12 review M3), and
/// for one whose batch is closed or gone; whether its start is in flight; whether its rating is
/// (Ruling R48, the parked set and the rate cards read from `inbox`); why it waits, from
/// `holds` (Ruling R43); and whether its Worker's session runs a turn, from `sessions` (issue
/// #102, the agents poll's last read), for an Item with a Worker.
fn item_views(
    state: &HudState,
    inbox: &BTreeMap<crate::domain::InboxId, crate::domain::InboxDoc>,
    holds: &[HoldLine],
    live: &Live,
) -> BTreeMap<ItemId, ItemView> {
    let parked = park::parked(state, inbox);
    let rate_held = crate::domain::start_card::rate_cards_waiting(state, inbox);
    state
        .items
        .iter()
        .map(|(id, item)| {
            let loose = focus_of_item(state, item) == Some(Focus::Loose);
            let batch_mark = item
                .batch
                .as_ref()
                .filter(|_| !loose)
                .and_then(|batch| state.workspace.batches.get(batch))
                .filter(|batch| batch.state != BatchState::Closed)
                .map(|batch| batch.mark.clone());
            let start_in_flight = rules::start_in_flight(state, id);
            let rating_in_flight =
                crate::domain::carry::rating_in_flight(state, &parked, &rate_held, id);
            (
                id.clone(),
                ItemView {
                    batch_mark,
                    start_in_flight,
                    rating_in_flight,
                    waits: holds
                        .iter()
                        .find(|hold| hold.item == *id)
                        .map(|hold| hold.wait),
                    session: item
                        .worker
                        .as_ref()
                        .and_then(|_| live.sessions.get(id).copied()),
                    pr_read: item
                        .pr
                        .as_ref()
                        .and_then(|_| live.pr_reads.get(id).cloned()),
                    review: review_view((state, inbox), id, item),
                },
            )
        })
        .collect()
}

/// The review facts of review item `id` (`item`) of `state` the HUD draws; none for an Item that
/// is no review item. A fork state that was not read counts as a fork: such a head runs no code.
fn review_view(
    (state, inbox): (
        &HudState,
        &BTreeMap<crate::domain::InboxId, crate::domain::InboxDoc>,
    ),
    id: &ItemId,
    item: &crate::domain::Item,
) -> Option<ReviewItemView> {
    use crate::domain::fast_lane::{Lane, approves_by_itself, lane};
    let review = item.requested_review.as_ref()?;
    let lane = lane(item).map(|lane| LaneView {
        in_lane: lane == Lane::In,
        hold: match lane {
            Lane::Held(hold) => Some(hold),
            Lane::In | Lane::Out => None,
        },
        approves_by_itself: approves_by_itself(state, inbox, item),
        sending: review.pending_send.as_ref().is_some_and(|send| send.lane),
        failed: crate::domain::lane_approval::failure(item).map(str::to_owned),
    });
    Some(ReviewItemView {
        opened: crate::domain::review_start::opened(item),
        answered: crate::domain::review_start::round_answered(item),
        reading: crate::domain::quick_read::reading(state, id),
        waits_for: crate::domain::review_card::waits_for(item).map(str::to_owned),
        draft_stale: crate::domain::deep_review::stale(item),
        head_in_fork: !crate::domain::deep_review::runs_code(item),
        lane,
    })
}

/// D7: each Item whose start is in flight (`rules::start_in_flight`) on a machine that is
/// unreachable now says so in its `next` (`dispatch::went_down_before_the_start`), so the HUD's
/// MACHINE DOWN · STARTING panel line is the engine's. Derived on each snapshot from the live
/// host facts, never stored: the line goes when the machine is back or the start lands.
fn went_down_lines(state: &mut HudState, live: &Live) {
    let down: Vec<(ItemId, HostName)> = state
        .items
        .iter()
        .filter(|(id, _)| rules::start_in_flight(state, id))
        .filter_map(|(id, item)| {
            let host = item.worker.as_ref()?.host.as_ref()?;
            let unreachable = live
                .hosts
                .get(host)
                .is_some_and(|facts| matches!(facts.state, HostState::Unreachable { .. }));
            unreachable.then(|| (id.clone(), host.clone()))
        })
        .collect();
    for (id, host) in down {
        if let Some(item) = state.items.get_mut(&id) {
            item.next = Some(dispatch::went_down_before_the_start(&host));
        }
    }
}

/// Each Item's step strip (user-flow P2, board 5.14): `step_strip::strip` of the Item under its
/// flow and each step's verdict (`flow::item_verdicts`, P4 Task 3), whether an open Question of
/// it waits on the user, and, while it has a Worker, that session's cell in the provider's
/// words and whether it runs above the ceiling (`step_strip::session_of`: an Agent's its role's
/// cell; on the Review step the Claude reviewer's, issue #107) and its host.
fn strips(snapshot: &Snapshot) -> BTreeMap<ItemId, StepStrip> {
    let state = &snapshot.state;
    state
        .items
        .iter()
        .map(|(id, item)| {
            let worker = item.worker.as_ref();
            let (flow, verdicts) =
                crate::domain::flow::item_verdicts(state, &snapshot.inbox, Some(id), item);
            let session = step_strip::session_of(item, &flow, &snapshot.inbox);
            let host = worker
                .and_then(|worker| worker.host.as_ref())
                .map(HostName::as_str);
            let waits = step_strip::waits_on_you(state, &snapshot.inbox, id);
            let strip = step_strip::strip(item, (&flow, &verdicts), waits, session.as_ref(), host);
            (id.clone(), strip)
        })
        .collect()
}

/// Each connected repository of `snapshot`'s state, by name: where its Setup stands, the Setup
/// `repo_setup::setup_of` reads from the state and the inbox slice (which keeps each
/// repository's newest taken `repoSetup` doc) and its allow list as stored (Ruling R43),
/// whether its proposal found no tests, and the
/// stored hosts, in order, whose last scan in `live` found its clone.
fn repo_views(snapshot: &Snapshot, live: &Live) -> Vec<RepoView> {
    snapshot
        .state
        .repos
        .iter()
        .map(|(repo, entry)| RepoView {
            repo: repo.clone(),
            state: entry.state,
            setup: repo_setup::setup_of(&snapshot.state, &snapshot.inbox, repo.as_str()),
            stored_allow_list: repo_setup::stored_allow_list(
                &snapshot.state,
                &snapshot.inbox,
                repo.as_str(),
            ),
            no_tests: entry
                .proposal
                .as_ref()
                .is_some_and(|proposal| proposal.no_tests),
            hosts: snapshot
                .hosts
                .as_slice()
                .iter()
                .filter(|host| {
                    live.hosts.get(&host.name).is_some_and(|facts| {
                        facts.scan.clones.iter().any(|clone| clone.repo == *repo)
                    })
                })
                .map(|host| host.name.clone())
                .collect(),
            // The push right read at connect (D13): `null` until the read landed.
            access: entry.access,
            clones: clone_views(snapshot, live, repo),
        })
        .collect()
}

/// `repo`'s clone on each machine it is tied to that may run agents, in the Tie's order
/// (user-flow P5, D10, D11): `All`, every ticked machine in host order; an `Order`, its listed,
/// ticked machines in its order. A live clone state first, then the machine's scan (found),
/// else missing.
fn clone_views(snapshot: &Snapshot, live: &Live, repo: &RepoName) -> Vec<CloneView> {
    let listed = snapshot.hosts.as_slice();
    let tied: Vec<&HostConfig> =
        match repo_setup::setup_of(&snapshot.state, &snapshot.inbox, repo.as_str())
            .machines
            .value
        {
            repo_setup::MachineTie::All => listed.iter().collect(),
            repo_setup::MachineTie::Order(names) => names
                .iter()
                .filter_map(|name| listed.iter().find(|host| host.name == *name))
                .collect(),
        };
    tied.into_iter()
        .filter(|host| host.settings.agents)
        .map(|host| {
            let found = live
                .hosts
                .get(&host.name)
                .and_then(|facts| facts.scan.clones.iter().find(|clone| clone.repo == *repo));
            let state = match (
                live.clone_states.get(&(repo.clone(), host.name.clone())),
                found,
            ) {
                (Some(state), _) => state.clone(),
                (None, Some(clone)) => CloneState::Found {
                    path: clone.path.clone(),
                },
                (None, None) => CloneState::Missing,
            };
            CloneView {
                host: host.name.clone(),
                state,
            }
        })
        .collect()
}

/// The name `agent` gives each model class, for the HUD.
fn class_labels(agent: CliAgent) -> ClassLabels {
    let label = |class| agent.label(class).to_owned();
    ClassLabels {
        c1: label(ModelClass::C1),
        c2: label(ModelClass::C2),
        c3: label(ModelClass::C3),
        c4: label(ModelClass::C4),
    }
}

/// Each repository's flows (user-flow P4): every connected repository and every one a taken
/// `flows` doc of the slice names, as `flow::flows_of` reads the state and the slice (which keeps
/// each repository's newest taken `flows` doc and the newest taken `myDefaults` doc).
fn flows_view(snapshot: &Snapshot) -> BTreeMap<RepoName, RepoFlows> {
    let named = snapshot.inbox.values().filter_map(|doc| match doc {
        InboxDoc::Flows {
            repo,
            done_at: Some(_),
            ..
        } => RepoName::new(repo.as_str()).ok(),
        _ => None,
    });
    snapshot
        .state
        .repos
        .keys()
        .chain(snapshot.state.flow_files.keys())
        .cloned()
        .chain(named)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|repo| {
            let flows = flow::flows_of(&snapshot.state, &snapshot.inbox, &repo);
            (repo, flows)
        })
        .collect()
}

impl From<&StoreError> for ProtocolError {
    /// `Unreadable` only reaches a request as a failure of the disk, so it is `io`.
    fn from(error: &StoreError) -> Self {
        let code = match error {
            StoreError::Invalid(_) => ErrorCode::Invalid,
            StoreError::Exists => ErrorCode::Exists,
            StoreError::Taken => ErrorCode::Taken,
            StoreError::NotFound => ErrorCode::NotFound,
            StoreError::TooLarge => ErrorCode::TooLarge,
            StoreError::Unreadable { .. } | StoreError::Io(_) => ErrorCode::Io,
        };
        Self {
            code,
            message: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::error::Error;
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::json;
    use tempfile::TempDir;

    use super::{ENGINE_VERSION, PROTOCOL_VERSION};
    use super::{
        EngineState, EngineStatus, ErrorCode, Event, Live, ProtocolError, REQUEST_TYPES,
        RelayFrame, RelayPayload, Reply, Request, SnapshotFrame, to_wire, unread_request,
    };
    use crate::domain::{BatchId, BatchState, HoldLine, SessionActivity, StartWait};
    use crate::domain::{
        Device, DeviceId, DeviceName, GatewaySettings, GatewayStatus, HostConfig, HostKind,
        HostList, HostName, HostSettings, HostState, InboxDoc, InboxId, ItemId, PairedBy,
        Timestamp, Token,
    };
    use crate::host::protocol::Probe;
    use crate::host::{HostEvent, HostFacts};
    use crate::store::{BatchFacts, Fixture, Store, StoreError};

    type TestResult = Result<(), Box<dyn Error>>;

    fn fixture(name: &str) -> Result<Fixture, Box<dyn Error>> {
        let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures")
            .join(format!("{name}.json"));
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    #[test]
    fn request_inbox_add_parses_contract_shape() -> TestResult {
        let line = r#"{"type":"inbox.add","req":"r-7","id":"1793353560000-settings-ab12","doc":{"kind":"settings","usageRules":{"askAbove":70,"holdAbove":null},"at":"2026-10-30T10:00:00.000Z","doneAt":null,"note":null}}"#;
        let Request::InboxAdd { req, id, doc } = serde_json::from_str(line)? else {
            return Err("not an inbox.add".into());
        };
        assert_eq!(req, "r-7");
        assert_eq!(id, InboxId::new("1793353560000-settings-ab12")?);
        assert!(
            matches!(doc, InboxDoc::Settings { usage_rules: Some(rules), .. }
            if rules.ask_above == Some(70) && rules.hold_above.is_none())
        );
        Ok(())
    }

    #[test]
    fn every_request_has_its_contract_name() -> TestResult {
        for (line, name) in [
            (
                json!({"type":"hello","req":"r","protocol":PROTOCOL_VERSION}),
                "hello",
            ),
            (
                json!({"type":"inbox.withdraw","req":"r","id":"i"}),
                "inbox.withdraw",
            ),
            (
                json!({"type":"asset.put","req":"r","asset":{"id":"a","name":"é 🎉.png","contentType":"image/png"},"base64":"AAEC"}),
                "asset.put",
            ),
            (json!({"type":"asset.get","req":"r","id":"a"}), "asset.get"),
            (
                json!({"type":"asset.delete","req":"r","id":"a"}),
                "asset.delete",
            ),
            (
                json!({"type":"dev.apply","req":"r","patch":{"run":null}}),
                "dev.apply",
            ),
            (
                json!({"type":"hosts.set","req":"r","hosts":[{"name":"This PC",
                    "kind":{"type":"local"},
                    "settings":{"claudePath":null,"ghPath":null,"cloneRoots":["/r"],"qaAddress":null,"agentsAtOnce":2,"agents":true,
                        "buildsAtOnce":null,"callsAtOnce":4}}]}),
                "hosts.set",
            ),
            (
                json!({"type":"host.rescan","req":"r","name":"This PC"}),
                "host.rescan",
            ),
            (
                json!({"type":"host.test","req":"r","kind":{"type":"ssh","alias":"acme-box"},
                    "settings":{"claudePath":null,"ghPath":null,"cloneRoots":[],"qaAddress":null,"agentsAtOnce":2,"agents":true,
                        "buildsAtOnce":3,"callsAtOnce":4}}),
                "host.test",
            ),
            (
                json!({"type":"gateway.set","req":"r","enabled":true,"port":18765}),
                "gateway.set",
            ),
            (json!({"type":"gateway.pair","req":"r"}), "gateway.pair"),
            (
                json!({"type":"gateway.set","req":"r","enabled":true,"port":18765,"pairByItself":false}),
                "gateway.set",
            ),
            (
                json!({"type":"gateway.set","req":"r","pairByItself":false}),
                "gateway.set",
            ),
            (
                json!({"type":"gateway.answer","req":"r","ask":"5e1f0a2b3c4d6e7f","pair":true}),
                "gateway.answer",
            ),
            (json!({"type":"remote.on","req":"r"}), "remote.on"),
            (json!({"type":"remote.off","req":"r"}), "remote.off"),
            (json!({"type":"remote.check","req":"r"}), "remote.check"),
            (
                json!({"type":"gateway.revoke","req":"r","device":"00000000000000a1"}),
                "gateway.revoke",
            ),
            (
                json!({"type":"tool.install","req":"r","host":"Ubuntu","tool":"claude"}),
                "tool.install",
            ),
            (
                json!({"type":"tool.signIn","req":"r","host":"Ubuntu","tool":"gh"}),
                "tool.signIn",
            ),
            (
                json!({"type":"tool.code","req":"r","host":"Ubuntu","tool":"claude","code":"AB-12"}),
                "tool.code",
            ),
            (
                json!({"type":"tool.cancel","req":"r","host":"Ubuntu","tool":"gh"}),
                "tool.cancel",
            ),
            (
                json!({"type":"repo.clone","req":"r","repo":"acme/demo","host":"Ubuntu"}),
                "repo.clone",
            ),
            (
                json!({"type":"github.repos","req":"r","query":"dem"}),
                "github.repos",
            ),
        ] {
            let request: Request = serde_json::from_value(line.clone())?;
            assert_eq!(serde_json::to_value(&request)?, line, "{name}");
            assert_eq!(request.kind(), name);
        }
        Ok(())
    }

    /// Fix round 1 (M2): the pasted code of a `tool.code` is never in a `{:?}`.
    #[test]
    fn a_tool_code_hides_its_code_in_debug() -> TestResult {
        let request: Request = serde_json::from_value(
            json!({"type":"tool.code","req":"r","host":"Ubuntu","tool":"gh","code":"ABCD-1234"}),
        )?;
        assert!(!format!("{request:?}").contains("ABCD"), "{request:?}");
        Ok(())
    }

    /// `REQUEST_TYPES` is every request's `type`, each once: what tells a known request whose
    /// fields do not read (`invalid`) from a line that is no request (`protocol`).
    #[test]
    fn the_request_types_are_every_requests_type() -> TestResult {
        let samples = [
            json!({"type":"hello","req":"r","protocol":PROTOCOL_VERSION}),
            json!({"type":"inbox.add","req":"r","id":"i","doc":{"kind":"settings","maxWorkers":3,
                "at":"2026-10-30T10:00:00.000Z","doneAt":null,"note":null}}),
            json!({"type":"inbox.withdraw","req":"r","id":"i"}),
            json!({"type":"asset.put","req":"r","asset":{"id":"a","name":"a.png",
                "contentType":"image/png"},"base64":""}),
            json!({"type":"asset.get","req":"r","id":"a"}),
            json!({"type":"asset.delete","req":"r","id":"a"}),
            json!({"type":"flow.preview","req":"r","repo":"acme/demo","flow":"feature",
                "ref":"acme/demo#7"}),
            json!({"type":"flows.export","req":"r","repo":"acme/demo","flow":null}),
            json!({"type":"flows.history","req":"r","repo":"acme/demo"}),
            json!({"type":"flows.compare","req":"r","repo":"acme/demo","flow":"feature"}),
            json!({"type":"flows.import","req":"r","repo":"acme/demo","text":"{}"}),
            json!({"type":"flows.restore","req":"r","repo":"acme/demo","version":"v"}),
            json!({"type":"flows.save","req":"r","repo":"acme/demo"}),
            json!({"type":"prompt.get","req":"r","repo":"acme/demo","flow":"feature",
                "step":"rate","which":"main"}),
            json!({"type":"hosts.set","req":"r","hosts":[]}),
            json!({"type":"host.rescan","req":"r","name":"This PC"}),
            json!({"type":"host.test","req":"r","kind":{"type":"local"},"settings":{
                "claudePath":null,"ghPath":null,"cloneRoots":[],"qaAddress":null,"agentsAtOnce":2}}),
            json!({"type":"gateway.set","req":"r","enabled":true,"port":18765}),
            json!({"type":"gateway.pair","req":"r"}),
            json!({"type":"gateway.revoke","req":"r","device":"00000000000000a1"}),
            json!({"type":"gateway.keep","req":"r","change":"1796000000000-repoSetup-r"}),
            json!({"type":"gateway.answer","req":"r","ask":"5e1f0a2b3c4d6e7f","pair":false}),
            json!({"type":"remote.on","req":"r"}),
            json!({"type":"remote.off","req":"r"}),
            json!({"type":"remote.check","req":"r"}),
            json!({"type":"issues.list","req":"r","repo":"acme/demo","search":null,
                "assignedToMe":true,"label":null,"milestone":null}),
            json!({"type":"source.preview","req":"r","source":{"type":"epic","ref":"acme/demo#40"}}),
            json!({"type":"tool.install","req":"r","host":"Ubuntu","tool":"claude"}),
            json!({"type":"tool.signIn","req":"r","host":"Ubuntu","tool":"gh"}),
            json!({"type":"tool.code","req":"r","host":"Ubuntu","tool":"gh","code":"AB-12"}),
            json!({"type":"tool.cancel","req":"r","host":"Ubuntu","tool":"gh"}),
            json!({"type":"repo.clone","req":"r","repo":"acme/demo","host":"Ubuntu"}),
            json!({"type":"github.repos","req":"r","query":null}),
            json!({"type":"dev.apply","req":"r","patch":{}}),
        ];
        let mut kinds: Vec<&str> = Vec::new();
        for line in samples {
            let request: Request = serde_json::from_value(line.clone())?;
            assert_eq!(line["type"], request.kind());
            kinds.push(request.kind());
        }
        assert_eq!(kinds, REQUEST_TYPES);
        Ok(())
    }

    /// User-flow P1 Task 6: the profiles are gone, so `profile.put` and `profile.remove` are no
    /// requests: an older HUD's frame is `protocol` "not a request", never `invalid`.
    #[test]
    fn profile_frames_are_unknown_requests() {
        for line in [
            json!({"type": "profile.put", "req": "r", "name": "acme", "profile": {"match": []}}),
            json!({"type": "profile.remove", "req": "r", "name": "acme"}),
        ] {
            let Err(error) = serde_json::from_value::<Request>(line.clone()) else {
                panic!("{line} reads as a request");
            };
            let refusal = unread_request(&line, &error);
            assert_eq!(refusal.code, ErrorCode::Protocol, "{line}");
            assert!(refusal.message.starts_with("not a request: "), "{line}");
        }
    }

    /// P4 Task 1 (D15): the old prompt frames are gone; the flow requests read as their shapes,
    /// and a remote tab may send each (they read).
    #[test]
    fn the_old_prompt_frames_are_gone() -> TestResult {
        for kind in ["skill.get", "skill.put", "skill.remove"] {
            let line = json!({"type": kind, "req": "r", "repo": "acme/demo", "skill": "rater",
                "file": "main.md", "text": ""});
            assert!(serde_json::from_value::<Request>(line).is_err(), "{kind}");
            assert!(!super::request::REQUEST_TYPES.contains(&kind), "{kind}");
        }
        for line in [
            json!({"type": "flow.preview", "req": "r", "repo": "acme/demo", "flow": "feature",
                "ref": "acme/demo#7"}),
            json!({"type": "flows.export", "req": "r", "repo": "acme/demo", "flow": null}),
            json!({"type": "flows.history", "req": "r", "repo": "acme/demo"}),
            json!({"type": "flows.compare", "req": "r", "repo": "acme/demo", "flow": "quick-fix"}),
            json!({"type": "prompt.get", "req": "r", "repo": "acme/demo", "flow": "feature",
                "step": "plan", "which": "planReviewer"}),
        ] {
            let request: Request = serde_json::from_value(line.clone())?;
            assert_eq!(serde_json::to_value(&request)?, line);
            assert_eq!(request.req(), "r");
            assert!(request.remote_allowed(), "{line}");
        }
        Ok(())
    }

    /// The rulings' cut 8: the snapshot's flows say that a prompt is set and where from; no
    /// prompt text is on the wire, in the flows nor in the inbox slice's `flows` doc.
    #[test]
    fn the_snapshot_carries_no_prompt_text() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let doc: crate::domain::InboxDoc = serde_json::from_value(json!({"kind": "flows",
            "repo": "acme/demo", "layer": {"shared": {"prompt": "THE RATER'S TEXT"},
                "flows": {"feature": {"steps": {"plan": {"prompt": "THE PLANNER'S TEXT"}}}}},
            "at": "2026-11-22T09:00:00.000Z", "doneAt": "2026-11-22T09:00:00.000Z", "note": null}))?;
        store.add_inbox(crate::domain::InboxId::new("1795000000000-flows-a")?, doc)?;

        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;

        let text = wire.to_string();
        assert!(!text.contains("TEXT"), "{text}");
        let feature = &wire["flows"]["acme/demo"]["flows"][0];
        assert_eq!(feature["id"], "feature");
        let plan = feature["steps"]
            .as_array()
            .ok_or("no steps")?
            .iter()
            .find(|step| step["key"] == "plan")
            .ok_or("no plan step")?;
        assert_eq!(plan["promptSet"], "setHere");
        assert!(wire["myDefaults"]["permissionMode"].is_object());
        assert!(wire.get("skills").is_none());
        Ok(())
    }

    /// Spec §3: the HUD shows a class in the provider's words, which only the engine knows.
    #[test]
    fn the_snapshot_names_each_class_label() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;
        assert_eq!(
            wire["classes"],
            json!({"c1": "haiku", "c2": "sonnet", "c3": "opus", "c4": "fable"})
        );
        Ok(())
    }

    #[test]
    fn reply_without_req_serializes_null() -> TestResult {
        let reply = Reply {
            req: None,
            ok: false,
            rev: 4,
            result: None,
            error: Some(ProtocolError {
                code: ErrorCode::TooLarge,
                message: "line over 32 MiB".to_owned(),
            }),
        };
        let value = serde_json::to_value(Event::Reply(reply))?;
        assert_eq!(
            value,
            json!({"type":"reply","req":null,"ok":false,"rev":4,
                   "error":{"code":"too_large","message":"line over 32 MiB"}})
        );
        Ok(())
    }

    #[test]
    fn error_codes_are_snake_case() -> TestResult {
        for (code, text) in [
            (ErrorCode::Invalid, "invalid"),
            (ErrorCode::Exists, "exists"),
            (ErrorCode::Taken, "taken"),
            (ErrorCode::NotFound, "not_found"),
            (ErrorCode::TooLarge, "too_large"),
            (ErrorCode::Protocol, "protocol"),
            (ErrorCode::Io, "io"),
            (ErrorCode::EngineRestarted, "engine_restarted"),
        ] {
            assert_eq!(serde_json::to_value(code)?, text);
            assert_eq!(serde_json::from_value::<ErrorCode>(json!(text))?, code);
        }
        Ok(())
    }

    #[test]
    fn engine_state_is_kebab_case() -> TestResult {
        for (state, text) in [
            (EngineState::Starting, "starting"),
            (EngineState::Ready, "ready"),
            (EngineState::Restarting, "restarting"),
            (EngineState::Stopped, "stopped"),
            (EngineState::OutOfDate, "out-of-date"),
        ] {
            assert_eq!(serde_json::to_value(state)?, text);
        }
        Ok(())
    }

    #[test]
    fn relay_frames_round_trip_both_payloads() -> TestResult {
        let status = RelayFrame {
            generation: 2,
            frame: RelayPayload::Engine(EngineStatus {
                state: EngineState::Stopped,
                message: Some("store.json is unreadable".to_owned()),
                stderr_tail: vec!["line".to_owned()],
            }),
        };
        let notify = RelayFrame {
            generation: 3,
            frame: RelayPayload::Event(Event::Notify {
                question: crate::domain::QuestionId::new("acme-demo-101-1")?,
                title: "Which one?".to_owned(),
            }),
        };
        for frame in [status, notify] {
            let text = serde_json::to_string(&frame)?;
            assert_eq!(serde_json::from_str::<RelayFrame>(&text)?, frame, "{text}");
        }
        Ok(())
    }

    #[test]
    fn engine_events_round_trip_alone_and_relayed() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let snapshot = Event::Snapshot(Box::new(to_wire(store.snapshot(), &Live::default())));
        let reply = Event::Reply(Reply {
            req: Some("r-9".to_owned()),
            ok: false,
            rev: 5,
            result: Some(json!({"deleted": false, "ids": ["a", "b"]})),
            error: Some(ProtocolError {
                code: ErrorCode::Exists,
                message: "already there".to_owned(),
            }),
        });
        for event in [snapshot, reply] {
            let line = serde_json::to_string(&event)?;
            assert_eq!(serde_json::from_str::<Event>(&line)?, event, "event");

            let relayed = RelayFrame {
                generation: 4,
                frame: RelayPayload::Event(event),
            };
            let line = serde_json::to_string(&relayed)?;
            assert_eq!(serde_json::from_str::<RelayFrame>(&line)?, relayed, "relay");
        }
        Ok(())
    }

    #[test]
    fn store_errors_map_to_wire_codes() {
        for (error, code) in [
            (StoreError::Invalid("x".to_owned()), ErrorCode::Invalid),
            (StoreError::Exists, ErrorCode::Exists),
            (StoreError::Taken, ErrorCode::Taken),
            (StoreError::NotFound, ErrorCode::NotFound),
            (StoreError::TooLarge, ErrorCode::TooLarge),
            (
                StoreError::Unreadable {
                    path: PathBuf::from("store.json"),
                    reason: "EOF".to_owned(),
                },
                ErrorCode::Io,
            ),
            (StoreError::Io(std::io::Error::other("disk")), ErrorCode::Io),
        ] {
            let wire = ProtocolError::from(&error);
            assert_eq!(wire.code, code, "{error}");
            assert_eq!(wire.message, error.to_string());
        }
    }

    /// The snapshot line lists the Items in the order the state holds them (dispatch order),
    /// not in id order.
    #[test]
    fn the_snapshot_line_keeps_the_items_order() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let template = snapshot
            .state
            .items
            .values()
            .next()
            .cloned()
            .ok_or("the fixture has Items")?;
        snapshot.state.items.clear();
        let order = ["acme-demo-9", "acme-api-12", "acme-demo-10"];
        for id in order {
            snapshot
                .state
                .items
                .insert(ItemId::new(id)?, template.clone());
        }
        let frame = Event::Snapshot(Box::new(to_wire(snapshot, &Live::default())));
        let line = serde_json::to_string(&frame)?;
        let at = |id: &str| line.find(&format!("\"{id}\":{{"));
        assert!(at(order[0]).is_some(), "{line}");
        assert!(
            at(order[0]) < at(order[1]) && at(order[1]) < at(order[2]),
            "{line}"
        );
        Ok(())
    }

    /// Ruling R48: an unrated Item of an open batch has its rating in flight; not under its
    /// batch's unanswered rate card, not while the usage hold or the pause holds its rating,
    /// not after a failed rating (`blocked`), and not in a closed batch.
    #[test]
    fn an_unrated_items_rating_is_in_flight_until_something_holds_it() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let id = ItemId::new("acme-demo-102")?;
        {
            let item = snapshot.state.items.get_mut(&id).ok_or("no 102")?;
            item.tier = None;
            item.rating = None;
        }
        let in_flight = |snapshot: &crate::store::Snapshot| -> Result<bool, Box<dyn Error>> {
            let frame = to_wire(snapshot.clone(), &Live::default());
            let views = serde_json::to_value(&frame.item_views)?;
            Ok(views["acme-demo-102"]["ratingInFlight"] == json!(true))
        };
        assert!(in_flight(&snapshot)?, "sent, no answer yet");
        assert!(
            !in_flight(&{
                let rated = snapshot.clone();
                let mut rated = rated;
                rated.state.items.get_mut(&id).ok_or("no 102")?.tier = Some("c2/high".parse()?);
                rated
            })?,
            "rated: landed"
        );

        let mut card = snapshot.clone();
        card.state.questions.insert(
            crate::domain::QuestionId::new("run-rate-1")?,
            serde_json::from_value(json!({"kind": "confirm", "item": null, "repo": "",
                "question": "Rate these 11 Items?", "recommended": null,
                "evidence": "Each rating is one paid call.", "options": ["Rate", "Not now"],
                "draft": null, "items": ["acme-demo-102"],
                "askedAt": "2026-11-20T12:00:00.000Z"}))?,
        );
        assert!(!in_flight(&card)?, "under its unanswered rate card");

        let rate = crate::domain::Work::Rate {
            item: id.clone(),
            subject: crate::domain::RatingSubject::Issue(crate::domain::IssueKey {
                repo: crate::domain::RepoName::new("acme/demo")?,
                number: 102,
            }),
        };
        let mut usage = snapshot.clone();
        usage.state.workspace.usage_held.held = vec![rate.clone()];
        assert!(!in_flight(&usage)?, "the usage rules hold it");
        let mut paused = snapshot.clone();
        paused.state.workspace.paused = Some(crate::domain::Paused {
            at: Timestamp::new("2026-11-20T12:00:00.000Z")?,
            held: vec![rate],
            before: std::collections::BTreeMap::new(),
        });
        assert!(!in_flight(&paused)?, "the pause holds it");

        // Issue #13: held for a later wave of its batch, it waits unrated.
        let mut paced = snapshot.clone();
        paced.state.workspace.batches[&BatchId::new("run")?]
            .pace
            .held
            .push(id.clone());
        assert!(!in_flight(&paced)?, "a later wave rates it");

        let mut failed = snapshot.clone();
        failed.state.items.get_mut(&id).ok_or("no 102")?.class = crate::domain::Class::Blocked;
        assert!(!in_flight(&failed)?, "its rating failed");

        let mut closed = snapshot;
        closed.state.workspace.batches[&BatchId::new("run")?].state = BatchState::Closed;
        assert!(!in_flight(&closed)?, "no group rates it");
        Ok(())
    }

    /// Final review M1: the pause's held work and kept `next` lines are the engine's (the HUD
    /// reads neither): no frame carries them, though the store keeps them.
    #[test]
    fn to_wire_sends_no_held_work_of_the_pause() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let item = ItemId::new("acme-demo-101")?;
        snapshot.state.workspace.paused = Some(crate::domain::Paused {
            at: Timestamp::new("2026-11-20T12:00:00.000Z")?,
            held: vec![crate::domain::Work::WakeAt {
                at: Timestamp::new("2026-11-20T13:00:00.000Z")?,
            }],
            before: std::collections::BTreeMap::from([(item, Some("the words before".to_owned()))]),
        });
        snapshot.state.workspace.usage_held.held = vec![crate::domain::Work::WakeAt {
            at: Timestamp::new("2026-11-20T14:00:00.000Z")?,
        }];
        let line = serde_json::to_string(&to_wire(snapshot, &Live::default()))?;
        let frame: serde_json::Value = serde_json::from_str(&line)?;
        assert!(
            frame["state"]["workspace"].get("usageHeld").is_none(),
            "{line}"
        );
        assert_eq!(
            frame["state"]["workspace"]["paused"],
            serde_json::json!({"at": "2026-11-20T12:00:00.000Z"}),
            "{line}"
        );
        assert!(!line.contains("the words before"), "{line}");
        Ok(())
    }

    #[test]
    fn to_wire_lists_the_inbox_in_id_order() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let snapshot = store.snapshot();
        let frame: SnapshotFrame = to_wire(snapshot.clone(), &Live::default());
        let ids: Vec<&str> = frame.inbox.iter().map(|entry| entry.id.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted);
        assert_eq!(ids.len(), snapshot.inbox.len());
        assert_eq!(frame.rev, snapshot.rev);
        Ok(())
    }

    /// P3 Task 6: each batch's view counts its ended and left-blocked Items (Ruling R15), and an
    /// Item the loose group follows now, or one of a closed batch, shows no batch mark (Task 12
    /// review M3: the HUD shows `LOOSE`).
    #[test]
    fn batch_views_count_ended_items_and_marks_follow_the_batch() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let run = BatchId::new("run")?;
        let item = |id: &str| ItemId::new(id);
        {
            let state = &mut snapshot.state;
            let left = state
                .items
                .get_mut(&item("acme-demo-111")?)
                .ok_or("no 111")?;
            left.left_blocked = true;
            left.worker = None;
        }
        snapshot.batches = BatchFacts::of(&snapshot.state, &store_inbox(&store));
        let frame = to_wire(snapshot.clone(), &Live::default());
        let view = &frame.batch_views[&run];
        // 103, 108, 112 merged, 109 skipped, 111 left blocked.
        assert_eq!(
            (view.ended, view.left_blocked, view.all_done),
            (5, 1, false)
        );
        assert_eq!(
            frame.item_views[&item("acme-demo-102")?]
                .batch_mark
                .as_deref(),
            Some("I3")
        );
        // The batch is done, and a running Item of it is the loose group's now.
        snapshot.state.workspace.batches[&run].state = BatchState::Done;
        let frame = to_wire(snapshot.clone(), &Live::default());
        assert_eq!(frame.item_views[&item("acme-demo-101")?].batch_mark, None);
        assert_eq!(
            frame.item_views[&item("acme-demo-103")?]
                .batch_mark
                .as_deref(),
            Some("I3")
        );
        // Closed: no Item shows its mark.
        snapshot.state.workspace.batches[&run].state = BatchState::Closed;
        let frame = to_wire(snapshot, &Live::default());
        assert!(
            frame
                .item_views
                .values()
                .all(|view| view.batch_mark.is_none())
        );
        Ok(())
    }

    /// Review desk Task 17a: `draftStale` is the domain's rule on the wire: false while the
    /// deep review's draft is of the head, true once the head moved past it.
    #[test]
    fn the_view_says_whether_the_deep_draft_is_stale() -> TestResult {
        use crate::domain::review_items::{DeepReview, DeepState, ReviewDraft};
        use crate::domain::review_write::ReviewEvent;

        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let mut row = |n: u32, moved: bool| -> Result<ItemId, Box<dyn Error>> {
            let mut item: crate::domain::Item = serde_json::from_str(include_str!(
                "../../../fixtures/samples/item-review-request.json"
            ))?;
            item.n = crate::domain::ItemNumber::Int(n);
            let review = item.requested_review.as_mut().ok_or("no review")?;
            review.deep = Some(DeepReview {
                head: review.head.clone(),
                state: DeepState::Ready,
                draft: Some(ReviewDraft {
                    summary: "No findings.".to_owned(),
                    threads: Vec::new(),
                    proposed: ReviewEvent::Approve,
                    findings: None,
                    reviewers: None,
                    checks: None,
                }),
                qa: None,
                worktree: format!("gh-{n}-deep"),
                diff_lines: None,
                machine: None,
            });
            if moved {
                review.head = "9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d".to_owned();
            }
            let id = ItemId::new(format!("acme-api-{n}"))?;
            snapshot.state.items.insert(id.clone(), item);
            Ok(id)
        };
        let at_head = row(482, false)?;
        let moved = row(483, true)?;

        let wire = serde_json::to_value(to_wire(snapshot, &Live::default()))?;

        assert_eq!(
            wire["itemViews"][at_head.as_str()]["review"]["draftStale"],
            json!(false)
        );
        assert_eq!(
            wire["itemViews"][moved.as_str()]["review"]["draftStale"],
            json!(true)
        );
        Ok(())
    }

    /// Review desk Task 13: two lane rows, each opened by a Start that said its repository
    /// approves by itself; only acme/api's Send review step is on Automatic now, so only its row
    /// approves by itself. A row Start did not open has no lane.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one desk whose rows are each a case of the lane view, read in one frame"
    )]
    fn the_view_says_which_rows_approve_by_themselves() -> TestResult {
        use crate::domain::fast_lane::{HeadChecks, LaneHold};
        use crate::domain::pr_facts::CheckCounts;
        use crate::domain::review_items::ReviewStart;

        type Edit = fn(&mut crate::domain::review_items::RequestedReview);
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let mut lane_row = |repo: &str, n: u32, edit: Edit| -> Result<ItemId, Box<dyn Error>> {
            let mut item: crate::domain::Item = serde_json::from_str(include_str!(
                "../../../fixtures/samples/item-review-request.json"
            ))?;
            item.repo = repo.to_owned();
            item.n = crate::domain::ItemNumber::Int(n);
            let review = item.requested_review.as_mut().ok_or("no review")?;
            review.started = Some(ReviewStart {
                head: review.head.clone(),
                request: 0,
                card: crate::domain::QuestionId::new("b3-1")?,
                at: Timestamp::new("2026-12-07T09:00:00.000Z")?,
                automatic: true,
                answered: false,
                kept: false,
                by_rule: false,
            });
            review.checks = Some(HeadChecks {
                head: review.head.clone(),
                counts: CheckCounts {
                    pass: 1,
                    ..CheckCounts::default()
                },
                truncated: false,
            });
            edit(review);
            let id = ItemId::new(format!("{}-{n}", repo.replace('/', "-")))?;
            snapshot.state.items.insert(id.clone(), item);
            Ok(id)
        };
        let api = lane_row("acme/api", 482, |_| {})?;
        let web = lane_row("acme/web-app", 77, |_| {})?;
        let unopened = lane_row("acme/engine-core", 9, |review| review.started = None)?;
        let held = lane_row("acme/web-app", 78, |review| {
            if let Some(checks) = review.checks.as_mut() {
                checks.counts.pending = 1;
            }
        })?;
        let asked_changes = lane_row("acme/web-app", 79, |review| {
            review.verdict = Some(crate::domain::review_items::SentVerdict {
                event: crate::domain::review_write::ReviewEvent::RequestChanges,
                commit: review.head.clone(),
                at: None,
                on_github: false,
            });
        })?;
        // Task 15 fix round 1: a row whose lane approval is on its way says so, so APPROVE n
        // does not count it.
        let sending = lane_row("acme/web-app", 80, |review| {
            review.pending_send = Some(crate::domain::review_write::PendingSend {
                head: review.head.clone(),
                event: crate::domain::review_write::ReviewEvent::Approve,
                body: String::new(),
                threads: Vec::new(),
                phase: crate::domain::review_write::SendPhase::Sending,
                lane: true,
                automatic: false,
                draft: false,
                guarded: false,
                sending_at: None,
                left_at: None,
                lost_at: None,
            });
        })?;
        // Task 16 round 2: a row whose lane approval GitHub refused says why (board R.7).
        let failed = lane_row("acme/web-app", 81, |review| {
            review.lane_outcome = Some(crate::domain::lane_approval::LaneOutcome {
                head: review.head.clone(),
                end: crate::domain::lane_approval::LaneEnd::Failed,
                reason: Some("could not send the review: Something went wrong".to_owned()),
            });
        })?;
        let automatic: InboxDoc = serde_json::from_value(json!({
            "kind": "flows", "repo": "acme/api",
            "layer": {"flows": {"review-request": {"steps": {
                "sendReview": {"decides": "automatic"}}}}},
            "at": "2026-12-07T08:00:00.000Z", "doneAt": "2026-12-07T08:00:01.000Z", "note": null
        }))?;
        snapshot
            .inbox
            .insert(InboxId::new("1796630000000-flows-ab12")?, automatic);

        let frame = to_wire(snapshot, &Live::default());

        let lane = |id: &ItemId| {
            frame.item_views[id]
                .review
                .as_ref()
                .and_then(|review| review.lane.clone())
        };
        let api_lane = lane(&api).ok_or("acme/api has no lane")?;
        let web_lane = lane(&web).ok_or("acme/web-app has no lane")?;
        assert!(api_lane.in_lane && web_lane.in_lane);
        assert!(api_lane.approves_by_itself);
        assert!(!web_lane.approves_by_itself);
        assert_eq!(lane(&unopened), None);
        let wire = serde_json::to_value(api_lane)?;
        assert_eq!(
            wire,
            json!({"inLane": true, "approvesByItself": true, "sending": false}),
            "{wire}"
        );
        assert_eq!(
            serde_json::to_value(lane(&held).ok_or("the held row has no lane")?)?,
            json!({"inLane": false, "hold": "checksNotGreen", "approvesByItself": false,
                "sending": false})
        );
        assert_eq!(
            serde_json::to_value(lane(&asked_changes).ok_or("the row has no lane")?)?,
            json!({"inLane": false, "approvesByItself": false, "sending": false})
        );
        assert_eq!(
            serde_json::to_value(lane(&sending).ok_or("the sending row has no lane")?)?,
            json!({"inLane": true, "approvesByItself": false, "sending": true})
        );
        assert_eq!(
            serde_json::to_value(lane(&failed).ok_or("the failed row has no lane")?)?,
            json!({"inLane": true, "approvesByItself": false, "sending": false,
                "failed": "could not send the review: Something went wrong"})
        );
        assert_eq!(
            serde_json::to_value(LaneHold::NotABumpOrDocsOrTests)?,
            json!("notABumpOrDocsOrTests")
        );
        Ok(())
    }

    /// D7, Ruling R14 (P3 Task 7): an Item whose start is sent and whose row has not shown is
    /// `startInFlight`, unless the pause holds its start; while its machine is unreachable its
    /// `next` says the machine went down before the agent started, derived on each snapshot:
    /// gone once the machine is back or the row shows.
    #[test]
    fn a_start_in_flight_is_shown_and_its_down_machine_named() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let id = ItemId::new("acme-demo-101")?;
        let box_host = HostName::new("Build box")?;
        {
            let worker = snapshot
                .state
                .items
                .get_mut(&id)
                .and_then(|item| item.worker.as_mut())
                .ok_or("no Worker on 101")?;
            worker.state = crate::domain::WorkerState::Working;
            worker.id = None;
            worker.host = Some(box_host.clone());
        }
        let down = |state| {
            let mut facts = HostFacts::default();
            facts.apply(HostEvent::StateChanged(box_host.clone(), state));
            Live {
                hosts: [(box_host.clone(), facts)].into(),
                ..Live::default()
            }
        };
        let unreachable = HostState::Unreachable {
            since: crate::domain::Timestamp::new("2026-11-09T12:00:00.000Z")?,
            reason: "ssh: connect refused".to_owned(),
        };

        let frame = to_wire(snapshot.clone(), &down(unreachable));
        assert!(frame.item_views[&id].start_in_flight);
        assert_eq!(
            frame.state.items[&id].next.as_deref(),
            Some(
                "Build box went down before the agent started. Jarvis starts it again when the machine is back."
            )
        );

        let up = to_wire(snapshot.clone(), &down(HostState::Ok));
        assert!(up.item_views[&id].start_in_flight);
        assert_eq!(up.state.items[&id].next, snapshot.state.items[&id].next);

        let mut paused = snapshot.clone();
        paused.state.workspace.paused = Some(crate::domain::Paused {
            at: crate::domain::Timestamp::new("2026-11-09T12:00:00.000Z")?,
            held: vec![crate::domain::Work::Dispatch {
                item: id.clone(),
                port: None,
                stored: None,
                orphan: false,
                kind: crate::domain::worker::StartKind::First,
            }],
            before: std::collections::BTreeMap::new(),
        });
        assert!(
            !to_wire(paused, &Live::default()).item_views[&id].start_in_flight,
            "a start the pause holds is not sent"
        );

        let mut landed = snapshot;
        if let Some(worker) = landed
            .state
            .items
            .get_mut(&id)
            .and_then(|item| item.worker.as_mut())
        {
            worker.id = Some("job-101".to_owned());
        }
        let frame = to_wire(landed, &Live::default());
        assert!(!frame.item_views[&id].start_in_flight, "its row showed");
        Ok(())
    }

    /// Issue #102: each Item's `session` is the agents poll's last read of its Worker's session,
    /// busy or idle; an Item the poll did not read has none, and so has one with no Worker.
    #[test]
    fn an_items_session_is_the_polls_last_read() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let snapshot = store.snapshot();
        // 101 and 105 run a Worker, 104's waits on the user; 102 has none.
        let (busy, idle) = (ItemId::new("acme-demo-101")?, ItemId::new("acme-demo-105")?);
        let unread = ItemId::new("acme-demo-104")?;
        let no_worker = ItemId::new("acme-demo-102")?;
        let gone = ItemId::new("acme-demo-999")?;
        let live = Live {
            sessions: [
                (busy.clone(), SessionActivity::Busy),
                (idle.clone(), SessionActivity::Idle),
                (no_worker.clone(), SessionActivity::Busy),
                (gone.clone(), SessionActivity::Busy),
            ]
            .into(),
            ..Live::default()
        };
        let frame = to_wire(snapshot, &live);
        assert_eq!(frame.item_views[&busy].session, Some(SessionActivity::Busy));
        assert_eq!(frame.item_views[&idle].session, Some(SessionActivity::Idle));
        assert_eq!(frame.item_views[&unread].session, None);
        assert_eq!(frame.item_views[&no_worker].session, None);
        assert!(!frame.item_views.contains_key(&gone));
        let wire = serde_json::to_value(&frame.item_views[&busy])?;
        assert_eq!(wire["session"], "busy");
        assert!(
            serde_json::to_value(&frame.item_views[&unread])?
                .get("session")
                .is_none()
        );
        Ok(())
    }

    /// Ruling R43: the snapshot's `holds` is "What holds work now", over the stored hosts' live
    /// states; each held Item's view carries its reason for the HUD's HELD word.
    #[test]
    fn the_snapshot_lists_what_holds_work_now() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let host = snapshot
            .hosts
            .as_slice()
            .first()
            .ok_or("no host")?
            .name
            .clone();
        let id = snapshot
            .state
            .items
            .iter()
            .find(|(_, item)| item.worker.is_none())
            .map(|(id, _)| id.clone())
            .ok_or("no Item without a Worker")?;
        if let Some(item) = snapshot.state.items.get_mut(&id) {
            item.next = Some(format!("waits for a free agent place on {host}"));
        }
        let live = |state| {
            let mut facts = HostFacts::default();
            facts.apply(HostEvent::StateChanged(host.clone(), state));
            Live {
                hosts: [(host.clone(), facts)].into(),
                ..Live::default()
            }
        };

        let full = to_wire(snapshot.clone(), &live(HostState::Ok));
        assert_eq!(
            full.holds,
            vec![HoldLine {
                item: id.clone(),
                reason: format!("waits for a free agent place on {host}"),
                wait: StartWait::Agent,
            }]
        );
        assert_eq!(full.item_views[&id].waits, Some(StartWait::Agent));

        let unreachable = HostState::Unreachable {
            since: crate::domain::Timestamp::new("2026-11-09T12:00:00.000Z")?,
            reason: "ssh: connect refused".to_owned(),
        };
        let down = to_wire(snapshot, &live(unreachable));
        assert_eq!(
            down.holds
                .iter()
                .map(|hold| (hold.wait, hold.reason.as_str()))
                .collect::<Vec<_>>(),
            [(StartWait::MachineDown, format!("{host} is down").as_str())]
        );
        assert_eq!(down.item_views[&id].waits, Some(StartWait::MachineDown));
        Ok(())
    }

    /// acme-demo-99's leftover `gh-99`, its Item ended at `ended`: its worktree there (2.5 MB),
    /// its rows and Docker read, its processes not.
    fn gh_99_leftover(ended: u64) -> Result<crate::domain::sweep::Leftover, Box<dyn Error>> {
        use crate::domain::RepoName;
        use crate::domain::sweep::{Leftover, NamedWorktree, Owner};
        let owner = Owner {
            item: ItemId::new("acme-demo-99")?,
            name: "gh-99".to_owned(),
        };
        Ok(Leftover {
            owner: owner.clone(),
            repo: RepoName::new("acme/demo")?,
            ended_at: Some(ended),
            worktree: Some(NamedWorktree {
                owner,
                path: "/home/user/code/demo/.claude/worktrees/gh-99".into(),
                bytes: Some(2_500_000),
            }),
            worktree_read: true,
            rows: Some(Vec::new()),
            stages: Vec::new(),
            procs: None,
            containers: Some(Vec::new()),
        })
    }

    /// Bounded resources, Task 13 (Review Focus 1): the snapshot's `resources` lists every
    /// machine in host order, unknown until the sweep read it, then a machine a record names
    /// that is no longer listed, unknown; a read machine shows its leftovers, sizes in MB and
    /// ages in days, and what it did not read as null. No sweep (the write guard): left out. A
    /// machine that went since the sweep read it is unknown, with its last read (fix round 1,
    /// I3).
    #[test]
    fn the_resources_list_each_machine_unknown_until_the_sweep_read_it() -> TestResult {
        use crate::domain::sweep::{InUse, MachineReport, SweepReport};
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let snapshot = store.snapshot();
        let here = snapshot
            .hosts
            .as_slice()
            .first()
            .ok_or("no host")?
            .name
            .clone();
        let gone = HostName::new("old-box")?;
        let day = 24 * 60 * 60 * 1000;
        let read_at = Timestamp::from_epoch_millis(1_793_491_200_000 + 3 * day);
        let ended = u64::try_from(read_at.epoch_millis() - 2 * day)?;

        let off = to_wire(snapshot.clone(), &Live::default());
        assert_eq!(serde_json::to_value(&off)?.get("resources"), None);

        let unread = Live {
            sweep: Some(super::Swept::default()),
            ..Live::default()
        };
        assert_eq!(
            serde_json::to_value(to_wire(snapshot.clone(), &unread))?["resources"],
            json!([{"kind": "unknown", "host": here.as_str()}])
        );

        let leftover = gh_99_leftover(ended)?;
        let mut swept = super::Swept::default();
        swept.took(
            SweepReport {
                machines: [
                    (
                        Some(here.clone()),
                        MachineReport::Known {
                            leftovers: vec![leftover],
                            kept: Vec::new(),
                            unnamed: Vec::new(),
                            live: InUse {
                                procs_read: true,
                                ..InUse::default()
                            },
                        },
                    ),
                    (Some(gone.clone()), MachineReport::Unknown),
                ]
                .into(),
            },
            read_at.clone(),
        );
        let mut up = HostFacts::default();
        up.apply(HostEvent::StateChanged(here.clone(), HostState::Ok));
        let read = Live {
            hosts: [(here.clone(), up)].into(),
            sweep: Some(swept.clone()),
            ..Live::default()
        };
        let frame = serde_json::to_value(to_wire(snapshot.clone(), &read))?;
        assert_eq!(
            frame["resources"],
            json!([
                {"kind": "known", "host": here.as_str(), "readAt": read_at, "sessions": null,
                 "worktrees": [], "ports": [], "processes": [], "docker": "absent",
                 "containers": [], "unnamed": [], "leftovers": [{"item": "acme-demo-99",
                 "name": "gh-99", "repo": "acme/demo", "endedDays": 2,
                 "path": "/home/user/code/demo/.claude/worktrees/gh-99", "worktreeRead": true,
                 "mb": 2, "sessions": [], "stages": [], "processes": null,
                 "containers": []}]},
                {"kind": "unknown", "host": gone.as_str()},
            ])
        );

        // The machine went since the sweep read it: unknown, with its last read.
        let mut down = HostFacts::default();
        down.apply(HostEvent::StateChanged(
            here.clone(),
            HostState::Unreachable {
                since: read_at.clone(),
                reason: "the link went".to_owned(),
            },
        ));
        let went = Live {
            hosts: [(here.clone(), down)].into(),
            sweep: Some(swept),
            ..Live::default()
        };
        assert_eq!(
            serde_json::to_value(to_wire(snapshot, &went))?["resources"][0],
            json!({"kind": "unknown", "host": here.as_str(), "lastRead": read_at})
        );
        Ok(())
    }

    /// Bounded resources, fix round 1 (I1, Ruling R11): a model call of no Item that waits for
    /// a model place is in `callHolds` while it waits and leaves it once it has its place; an
    /// Item held for its repository's setup while the setup read waits for a place waits for
    /// that place, its line naming the machine.
    #[test]
    fn a_call_of_no_item_waiting_for_a_model_place_shows_in_call_holds() -> TestResult {
        use crate::domain::{CallOf, RepoName, dispatch};
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let host = HostName::new("build-box")?;
        let id = snapshot
            .state
            .items
            .iter()
            .find(|(_, item)| item.worker.is_none())
            .map(|(id, _)| id.clone())
            .ok_or("no Item without a Worker")?;
        let repo = RepoName::new(snapshot.state.items[&id].repo.as_str())?;
        if let Some(item) = snapshot.state.items.get_mut(&id) {
            item.next = Some(dispatch::WAITS_FOR_THE_SETUP.to_owned());
        }
        let request = InboxId::new("1793534400001-request-r1")?;
        let draft = super::CallWaiter {
            what: CallOf::Draft,
            repo: repo.clone(),
            request: Some(request.clone()),
        };
        let setup = super::CallWaiter {
            what: CallOf::Setup,
            repo: repo.clone(),
            request: None,
        };

        let held = to_wire(snapshot.clone(), &Live::default());
        assert_eq!(held.item_views[&id].waits, Some(StartWait::Setup));
        assert_eq!(held.call_holds, Vec::new());
        assert_eq!(
            serde_json::to_value(&held)?.get("callHolds"),
            None,
            "left out when none waits"
        );

        let waiting = Live {
            call_waits: [(draft.clone(), host.clone()), (setup, host.clone())].into(),
            ..Live::default()
        };
        let frame = to_wire(snapshot.clone(), &waiting);
        let reason = format!("waits for a model place on {host}");
        assert_eq!(
            serde_json::to_value(&frame)?["callHolds"],
            json!([
                {"what": "setup", "repo": repo.as_str(), "host": host.as_str(), "reason": reason, "wait": "callPlace"},
                {"what": "draft", "repo": repo.as_str(), "request": request.as_str(), "host": host.as_str(), "reason": reason, "wait": "callPlace"},
            ])
        );
        let line = frame
            .holds
            .iter()
            .find(|line| line.item == id)
            .ok_or("no line")?;
        assert_eq!(
            (line.wait, line.reason.as_str()),
            (StartWait::CallPlace, reason.as_str())
        );
        assert_eq!(frame.item_views[&id].waits, Some(StartWait::CallPlace));

        // The draft took its place: it leaves `callHolds`; the setup read still waits.
        let placed = Live {
            call_waits: [(
                super::CallWaiter {
                    what: CallOf::Setup,
                    repo: repo.clone(),
                    request: None,
                },
                host.clone(),
            )]
            .into(),
            ..Live::default()
        };
        let after = to_wire(snapshot, &placed);
        assert_eq!(
            after
                .call_holds
                .iter()
                .map(|hold| hold.what)
                .collect::<Vec<_>>(),
            vec![CallOf::Setup]
        );
        Ok(())
    }

    /// Bounded resources: a host's room read shows rounded on its view (`RoomView`), its floor
    /// is the dispatch's `Machine.low`, and an Item whose one-shot work the executor holds for
    /// room (`Live::waits`) is a line of `holds` with its machine's words, and its view's wait.
    #[test]
    fn a_room_under_the_floor_shows_and_holds_new_work() -> TestResult {
        use crate::domain::room::{DiskRoom, Low, MemoryRoom, Room};
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;
        let mut snapshot = store.snapshot();
        let host = snapshot
            .hosts
            .as_slice()
            .first()
            .ok_or("no host")?
            .name
            .clone();
        // The local host's name is the OS's ("This PC" on Windows), the fixture's Workers run on
        // "This machine": the running Item is put on the snapshot's first host.
        let id = snapshot
            .state
            .items
            .iter()
            .find(|(_, item)| {
                item.worker
                    .as_ref()
                    .is_some_and(|worker| worker.host.is_some())
            })
            .map(|(id, _)| id.clone())
            .ok_or("no running Item")?;
        snapshot
            .state
            .items
            .get_mut(&id)
            .and_then(|item| item.worker.as_mut())
            .ok_or("no Worker")?
            .host = Some(host.clone());
        let id = &id;
        let item = snapshot.state.items.get(id).ok_or("no Item")?;
        let room = Room {
            disks: vec![DiskRoom {
                folder: "/home/user/Repositories".into(),
                free: 9_400_000_000,
                total: 2_000_000_000_000,
            }],
            memory: Some(MemoryRoom {
                available: 6_260_000_000,
                total: 16_000_000_000,
                pressure_high: false,
            }),
        };
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::StateChanged(host.clone(), HostState::Ok));
        facts.apply(HostEvent::Roomed(host.clone(), Some(room)));
        let live = Live {
            hosts: [(host.clone(), facts)].into(),
            waits: [(id.clone(), StartWait::Disk)].into(),
            ..Live::default()
        };

        let machines = super::machines(&snapshot.hosts, &live);
        assert!(matches!(machines[0].low, Some(Low::Disk { free, .. }) if free == 9_400_000_000));
        let frame = to_wire(snapshot.clone(), &live);
        assert_eq!(
            frame.hosts[0].room,
            Some(super::RoomView {
                disk_free_gb: Some(9),
                memory_free_tenths_gb: Some(63),
                low: Some(super::RoomLow::Disk),
                floor_tenths_gb: Some(100),
            })
        );
        assert_eq!(
            serde_json::to_value(frame.hosts[0].room)?,
            serde_json::json!({"diskFreeGb": 9, "memoryFreeTenthsGb": 63, "low": "disk",
                "floorTenthsGb": 100})
        );
        assert_eq!(
            frame.holds,
            vec![HoldLine {
                item: id.clone(),
                reason: format!("waits for free disk on {host}"),
                wait: StartWait::Disk,
            }]
        );
        assert_eq!(frame.item_views[id].waits, Some(StartWait::Disk));
        assert!(item.worker.is_some(), "a running Item's own work waits");

        // R8: a room whose disk and memory were not read shows none of them, never 0 GB.
        assert_eq!(
            super::room_view(&Room::default()),
            super::RoomView {
                disk_free_gb: None,
                memory_free_tenths_gb: None,
                low: None,
                floor_tenths_gb: None,
            }
        );
        // I1: a read that failed is unknown, as before any read.
        let mut failed = live.hosts[&host].clone();
        failed.apply(HostEvent::Roomed(host.clone(), None));
        assert_eq!(failed.room, None);
        let unread = to_wire(snapshot, &Live::default());
        assert_eq!(unread.hosts[0].room, None, "no read yet");
        assert_eq!(unread.holds, Vec::new());
        Ok(())
    }

    /// Fix round 1 of Task 14 (Ruling R18): the view names the floor `room::low` holds, never a
    /// guess from the rounded free disk: a small disk is low under 5 % of it, a disk above its
    /// floor leaves the memory's floor or its pressure, and a disk that rounds to its floor is
    /// still low.
    #[test]
    fn a_room_view_names_the_floor_that_holds() {
        use crate::domain::room::{DiskRoom, MemoryRoom, Room};
        let room = |free: u64, total: u64, available: u64, pressure_high: bool| Room {
            disks: vec![DiskRoom {
                folder: "/home/user/Repositories".into(),
                free,
                total,
            }],
            memory: Some(MemoryRoom {
                available,
                total: 16_000_000_000,
                pressure_high,
            }),
        };
        let shown = |room: &Room| {
            let view = super::room_view(room);
            (view.disk_free_gb, view.low, view.floor_tenths_gb)
        };
        let (gb, tb) = (1_000_000_000, 1_000_000_000_000);
        let plenty = 8 * gb;
        assert_eq!(
            shown(&room(9_600_000_000, 2 * tb, plenty, false)),
            (Some(10), Some(super::RoomLow::Disk), Some(100)),
            "9.6 GB free on 2 TB rounds to the floor and is still under it"
        );
        assert_eq!(
            shown(&room(6 * gb, 128 * gb, plenty, false)),
            (Some(6), Some(super::RoomLow::Disk), Some(64)),
            "a 128 GB disk's floor is 5 % of it"
        );
        assert_eq!(
            shown(&room(8 * gb, 128 * gb, 1_500_000_000, false)),
            (Some(8), Some(super::RoomLow::Memory), Some(20)),
            "8 GB free is above a 128 GB disk's floor: the memory holds"
        );
        assert_eq!(
            shown(&room(50 * gb, 2 * tb, 3 * gb, true)),
            (Some(50), Some(super::RoomLow::Pressure), None),
            "high pressure with more than 2 GB available"
        );
        assert_eq!(
            shown(&room(50 * gb, 2 * tb, plenty, false)),
            (Some(50), None, None)
        );
    }

    /// The whole inbox of `store`.
    fn store_inbox(store: &Store) -> std::collections::BTreeMap<InboxId, InboxDoc> {
        store.inbox().clone()
    }

    #[test]
    fn to_wire_lists_the_stored_hosts_in_order_with_their_live_facts() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let remote = HostConfig {
            name: HostName::new("acme-box")?,
            kind: HostKind::Ssh {
                alias: "acme-box".to_owned(),
            },
            settings: HostSettings::default(),
        };
        let local = store.hosts().as_slice()[0].clone();
        store.set_hosts(HostList::new(vec![remote.clone(), local.clone()])?)?;
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::StateChanged(local.name.clone(), HostState::Ok));
        let live = Live {
            hosts: [(local.name.clone(), facts)].into(),
            ..Live::default()
        };
        let frame = to_wire(store.snapshot(), &live);
        let shown: Vec<(&HostName, &HostState)> = frame
            .hosts
            .iter()
            .map(|host| (&host.name, &host.state))
            .collect();
        assert_eq!(
            shown,
            [
                (&remote.name, &HostState::Connecting),
                (&local.name, &HostState::Ok)
            ],
            "a host without facts yet is connecting"
        );
        let wire = serde_json::to_value(&frame)?;
        assert_eq!(wire["github"], json!({"state": "ok"}));
        assert_eq!(wire["hostCandidates"], json!([]));
        assert_eq!(wire["hosts"][0]["cloneRoots"], json!([]));
        Ok(())
    }

    /// Issue #24: Settings › Machines shows the `PATH` the helper searched and where it came
    /// from; the config folder and the clock stay the engine's.
    #[test]
    fn the_snapshot_shows_the_probes_path_and_leaves_out_its_config_and_clock() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let local = store.hosts().as_slice()[0].name.clone();
        let probe = Probe {
            home: Some(PathBuf::from("/home/reviewer-a")),
            path: vec![PathBuf::from("/usr/bin")],
            path_from: Some(crate::host::protocol::PathFrom::Own),
            started_without_shell_path: true,
            config: Some(PathBuf::from("/home/reviewer-a/.claude")),
            now: Some(crate::domain::Timestamp::new("2026-11-09T12:00:00.000Z")?),
            ..Probe::default()
        };
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::Probed(local.clone(), Box::new(probe)));
        let live = Live {
            hosts: [(local, facts)].into(),
            ..Live::default()
        };
        let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;
        assert_eq!(
            wire["hosts"][0]["probe"],
            json!({"claude": null, "gh": null, "git": null, "home": "/home/reviewer-a",
                "path": ["/usr/bin"], "pathFrom": "own", "startedWithoutShellPath": true,
                "apiKey": false})
        );
        Ok(())
    }

    #[test]
    fn to_wire_shows_each_hosts_saved_settings_before_any_scan() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let settings = HostSettings {
            claude_path: Some(PathBuf::from("/opt/acme/claude")),
            gh_path: Some(PathBuf::from("/opt/acme/gh")),
            clone_roots: vec![PathBuf::from("/home/reviewer-a/acme")],
            qa_address: Some("acme-box".to_owned()),
            agents_at_once: 3,
            agents: true,
            builds_at_once: Some(5),
            calls_at_once: 2,
        };
        let local = HostConfig {
            settings: settings.clone(),
            ..store.hosts().as_slice()[0].clone()
        };
        let distro = HostConfig {
            name: HostName::new("globex")?,
            kind: HostKind::Wsl {
                distro: "globex".to_owned(),
            },
            settings: HostSettings {
                claude_path: None,
                gh_path: None,
                clone_roots: vec![PathBuf::from("/home/reviewer-a/globex")],
                ..HostSettings::default()
            },
        };
        store.set_hosts(HostList::new(vec![local.clone(), distro.clone()])?)?;
        // The local host never answered; the distro is unreachable; neither ever scanned.
        let mut down = HostFacts::default();
        down.apply(HostEvent::StateChanged(
            distro.name.clone(),
            HostState::Unreachable {
                since: Timestamp::new("2026-11-02T09:00:00Z")?,
                reason: "wsl.exe exited 1".to_owned(),
            },
        ));
        let live = Live {
            hosts: [(distro.name.clone(), down)].into(),
            ..Live::default()
        };
        let frame = to_wire(store.snapshot(), &live);
        let shown: Vec<(&HostSettings, bool)> = frame
            .hosts
            .iter()
            .map(|host| (&host.settings, host.clone_roots.is_empty()))
            .collect();
        assert_eq!(
            shown,
            [(&settings, true), (&distro.settings, true)],
            "the saved settings reach the snapshot while the scan has nothing"
        );
        let wire = serde_json::to_value(&frame)?;
        assert_eq!(
            wire["hosts"][0]["settings"],
            json!({
                "claudePath": "/opt/acme/claude",
                "ghPath": "/opt/acme/gh",
                "cloneRoots": ["/home/reviewer-a/acme"],
                "qaAddress": "acme-box",
                "agentsAtOnce": 3,
                "agents": true,
                "buildsAtOnce": 5,
                "callsAtOnce": 2,
            })
        );
        Ok(())
    }

    /// User-flow P6 (the plan's "Interfaces of the wire"): the HUD's samples of the gateway on
    /// Tailscale and of a pairing ask read as the engine's types and write back the same.
    #[test]
    fn the_new_samples_round_trip() -> TestResult {
        let gateway: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/gateway-view-tailscale.json"
        ))?;
        let view: super::GatewayView = serde_json::from_value(gateway.clone())?;
        assert_eq!(serde_json::to_value(&view)?, gateway);
        assert_eq!(view.channel, crate::domain::tailnet::Channel::Socket);
        assert!(matches!(view.tailscale.serve, super::ServeView::On { .. }));
        assert_eq!(
            view.devices
                .iter()
                .map(|device| device.paired_by)
                .collect::<Vec<_>>(),
            [PairedBy::Code, PairedBy::Itself]
        );
        let ask: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/pairing-ask.json"))?;
        let read: super::PairingAskView = serde_json::from_value(ask.clone())?;
        assert_eq!(serde_json::to_value(&read)?, ask);
        assert_eq!(gateway["asks"][0], ask, "the view's ask is the sample's");
        for serve in [
            json!({"kind": "off"}),
            json!({"kind": "starting"}),
            json!({"kind": "on", "url": "https://desk.tail-example.invalid/"}),
            json!({"kind": "failed", "reason": "Serve is not enabled on your tailnet.",
                "link": "https://login.example.invalid/f/serve", "command": null}),
        ] {
            let read: super::ServeView = serde_json::from_value(serve.clone())?;
            assert_eq!(serde_json::to_value(&read)?, serve);
        }
        Ok(())
    }

    /// Spec §5.3: the snapshot shows each device's id, name and times, the same for every
    /// client; its token hash stays in the store.
    #[test]
    fn the_snapshot_shows_the_gateway_and_no_token_hash() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let token = Token::from_bytes([0x5a; 32]);
        store.set_gateway(GatewaySettings::new(true, 18800)?, None)?;
        store.pair_device(Device {
            id: DeviceId::new("00000000000000a1")?,
            name: DeviceName::new("Pixel 9")?,
            paired_by: PairedBy::Code,
            token_hash: token.hash(),
            paired_at: Timestamp::new("2026-11-09T12:00:00.000Z")?,
            last_seen_at: Timestamp::new("2026-11-09T12:01:30.000Z")?,
        })?;
        let mut live = Live::default();
        live.gateway
            .changed(1, GatewayStatus::Failed("port 18800 is taken".to_owned()));

        let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;

        let sample: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/gateway-view.json"))?;
        assert_eq!(wire["gateway"], sample);
        let text = wire.to_string();
        assert!(!text.contains(token.hash().as_str()), "{text}");
        assert!(!text.contains("tokenHash"), "{text}");
        Ok(())
    }

    /// P1: each connected repository is a `repos` entry with its Setup as `setup_of` reads it
    /// (the confirmed proposal's sources, a taken `repoSetup` doc's rows `setHere`), whether
    /// no tests were found, and the hosts whose scan found its clone. The sample is the HUD's.
    #[test]
    fn the_snapshot_shows_each_connected_repository_with_its_setup() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let mut snapshot = store.snapshot();
        snapshot.state.repos = serde_json::from_value(json!({"acme/demo": {
            "state": "confirmed",
            "proposal": {
                "setup": {"install": "npm ci", "checks": ["npm test"]},
                "sources": {"install": {"kind": "found", "file": "package-lock.json"}},
                "noTests": false
            },
            "connectedAt": "2026-11-18T09:00:00.000Z"
        }}))?;
        let doc: InboxDoc = serde_json::from_value(json!({"kind": "repoSetup",
            "repo": "acme/demo", "rows": {"mergeAsk": false},
            "at": "2026-11-18T09:50:00.000Z", "doneAt": "2026-11-18T09:50:01.000Z",
            "note": null}))?;
        snapshot
            .inbox
            .insert(InboxId::new("1795000000000-repoSetup-a")?, doc);
        let local = snapshot.hosts.as_slice()[0].name.clone();
        let snapshot_local_name = local.to_string();
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::Scanned(
            local.clone(),
            crate::helper::clones::CloneScan {
                clones: vec![crate::helper::clones::CloneEntry {
                    repo: crate::domain::RepoName::new("acme/demo")?,
                    path: PathBuf::from("/home/reviewer-a/Repositories/demo"),
                }],
                roots: Vec::new(),
            },
        ));
        let live = Live {
            hosts: [(local, facts)].into(),
            ..Live::default()
        };

        let wire = serde_json::to_value(to_wire(snapshot, &live))?;

        let mut sample: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/repo-view.json"))?;
        // The local host's name is the platform's ("This PC" on Windows), not the sample's.
        sample["hosts"] = json!([snapshot_local_name]);
        sample["clones"][0]["host"] = json!(snapshot_local_name);
        assert_eq!(wire["repos"], json!([sample]));
        Ok(())
    }

    /// User-flow P5 (Interfaces of the wire): a machine's tool actions and account fit, and a
    /// repository's clone on each machine (found, cloning, failed or missing), as the HUD's
    /// samples hold them; `sshAliases` is left out when there are none.
    #[test]
    fn the_snapshot_carries_actions_and_clones() -> TestResult {
        use crate::domain::tools::{Tool, ToolAction, ToolActionKind, ToolActionState};
        use crate::helper::clones::{CloneEntry, CloneScan};
        use crate::host::protocol::{Auth, ClaudeAuth, GhAuth, ToolInfo};

        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let local = store.hosts().as_slice()[0].clone();
        let distro = HostConfig {
            name: HostName::new("Ubuntu")?,
            kind: HostKind::Wsl {
                distro: "Ubuntu".to_owned(),
            },
            settings: HostSettings {
                clone_roots: vec![PathBuf::from("/home/dev/Repositories")],
                ..HostSettings::default()
            },
        };
        store.set_hosts(HostList::new(vec![local.clone(), distro.clone()])?)?;
        let mut snapshot = store.snapshot();
        snapshot.state.repos = serde_json::from_value(json!({"acme/demo": {
            "state": "confirmed", "proposal": null, "connectedAt": "2026-11-27T09:00:00.000Z",
            "access": "write"
        }}))?;
        let repo = crate::domain::RepoName::new("acme/demo")?;
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::StateChanged(local.name.clone(), HostState::Ok));
        facts.apply(HostEvent::Scanned(
            local.name.clone(),
            CloneScan {
                clones: vec![CloneEntry {
                    repo: repo.clone(),
                    path: PathBuf::from("/home/dev/Repositories/demo"),
                }],
                roots: Vec::new(),
            },
        ));
        let mut ubuntu = HostFacts::default();
        ubuntu.apply(HostEvent::StateChanged(distro.name.clone(), HostState::Ok));
        // P5-C8: its helper is Linux, so its rows' commands to copy are Linux's.
        ubuntu.apply(HostEvent::Greeted(distro.name.clone(), "linux".to_owned()));
        ubuntu.apply(HostEvent::Probed(
            distro.name.clone(),
            Box::new(Probe {
                claude: Some(ToolInfo {
                    path: PathBuf::from("/home/dev/.local/bin/claude"),
                    version: Some("2.1.332 (Claude Code)".to_owned()),
                }),
                home: Some(PathBuf::from("/home/dev")),
                api_key: true,
                ..Probe::default()
            }),
        ));
        ubuntu.apply(HostEvent::Authed(
            distro.name.clone(),
            Auth {
                claude: ClaudeAuth {
                    logged_in: true,
                    account: Some("dev@example.org".to_owned()),
                },
                gh: GhAuth::default(),
            },
        ));
        let action = ToolAction {
            tool: Tool::Gh,
            kind: ToolActionKind::Install,
            state: ToolActionState::Running,
            tail: vec!["Downloading gh_2.98.0_linux_amd64.tar.gz".to_owned()],
            code: None,
            url: None,
            started_at: Timestamp::new("2026-11-27T10:00:00.000Z")?,
        };
        let live = Live {
            hosts: [(local.name.clone(), facts), (distro.name.clone(), ubuntu)].into(),
            tool_actions: [(distro.name.clone(), vec![action])].into(),
            clone_states: [(
                (repo, distro.name.clone()),
                super::CloneState::Failed {
                    reason: "the folder /home/dev/Repositories/demo exists".to_owned(),
                },
            )]
            .into(),
            ..Live::default()
        };

        let wire = serde_json::to_value(to_wire(snapshot, &live))?;

        let host: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/host-view-actions.json"
        ))?;
        assert_eq!(wire["hosts"][1], host);
        let mut clones: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/repo-view-clones.json"
        ))?;
        // The local host's name is the platform's ("This PC" on Windows), not the sample's.
        clones["hosts"] = json!([local.name]);
        clones["clones"][0]["host"] = json!(local.name);
        assert_eq!(wire["repos"][0], clones);
        assert_eq!(wire.get("sshAliases"), None);
        Ok(())
    }

    /// P5-R24: each machine's `cloneFolder` is the engine's own clone-folder rule
    /// (`host::clone_root`): a fresh machine whose only clone folder is its home clones into
    /// `<home>/Repositories` (P5-R23); `null` until its probe named its home. The probed one is
    /// the WSL machine: its folder is a POSIX path on every controller, Windows' too (P5-R38).
    #[test]
    fn the_snapshot_carries_each_machines_clone_folder() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let mut local = store.hosts().as_slice()[0].clone();
        local.settings.clone_roots = vec![PathBuf::from("/home/dev")];
        let other = HostConfig {
            name: HostName::new("Ubuntu")?,
            kind: HostKind::Wsl {
                distro: "Ubuntu".to_owned(),
            },
            settings: HostSettings {
                clone_roots: vec![PathBuf::from("/home/dev")],
                ..HostSettings::default()
            },
        };
        store.set_hosts(HostList::new(vec![local, other.clone()])?)?;
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::Probed(
            other.name.clone(),
            Box::new(Probe {
                home: Some(PathBuf::from("/home/dev")),
                ..Probe::default()
            }),
        ));
        let live = Live {
            hosts: [(other.name.clone(), facts)].into(),
            ..Live::default()
        };

        let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;

        assert_eq!(
            wire["hosts"][0]["cloneFolder"],
            json!(null),
            "not probed yet"
        );
        assert_eq!(
            wire["hosts"][1]["cloneFolder"],
            json!("/home/dev/Repositories")
        );
        Ok(())
    }

    /// P5-R25 (A1): a machine's view names its system in the user's word once its helper said
    /// hello (`Windows`, `macOS`, `Linux`); absent before.
    #[test]
    fn a_machines_view_names_its_system() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let local = store.hosts().as_slice()[0].clone();
        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;
        assert_eq!(wire["hosts"][0].get("system"), None);
        for (os, system) in [
            ("linux", "Linux"),
            ("macos", "macOS"),
            ("windows", "Windows"),
        ] {
            let mut facts = HostFacts::default();
            facts.apply(HostEvent::Greeted(local.name.clone(), os.to_owned()));
            let live = Live {
                hosts: [(local.name.clone(), facts)].into(),
                ..Live::default()
            };
            let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;
            assert_eq!(wire["hosts"][0]["system"], json!(system));
        }
        Ok(())
    }

    /// P5-R33, P5-R32: the Repositories screen's clone line names the machine the Tie `All`
    /// clones a repository on that no machine holds (`repo_setup::all_clones_on`): the first
    /// ticked machine that is up; none with no such machine. The HUD shows the engine's answer.
    #[test]
    fn the_first_launch_view_names_the_machine_all_clones_on() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let mut local = store.hosts().as_slice()[0].clone();
        local.settings.agents = true;
        store.set_hosts(HostList::new(vec![local.clone()])?)?;
        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;
        assert_eq!(wire["firstLaunch"]["clonesOn"], json!(local.name));
        local.settings.agents = false;
        store.set_hosts(HostList::new(vec![local])?)?;
        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;
        assert_eq!(wire["firstLaunch"]["clonesOn"], serde_json::Value::Null);
        Ok(())
    }

    /// P5-C6: the snapshot carries the engine's answers for the first launch: whether the
    /// Machines screen's Continue may go on (with why not), and Jarvis's own tick proposal on
    /// each WSL candidate (D3: only where its look found the agent tool, and not one listed).
    #[test]
    fn the_first_launch_view_says_may_continue_and_the_proposed_candidates() -> TestResult {
        use crate::host::protocol::{Auth, ClaudeAuth, GhAuth, ToolInfo};

        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let local = store.hosts().as_slice()[0].clone();
        let candidate = |distro: &str, has_claude: bool| crate::host::HostCandidate {
            distro: distro.to_owned(),
            has_claude,
            proposed: false,
        };
        let mut live = Live {
            host_candidates: vec![candidate("Ubuntu", true), candidate("Debian", false)],
            ..Live::default()
        };
        let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;
        assert_eq!(wire["firstLaunch"]["mayContinue"], false);
        let why = format!("{}: install Claude Code.", local.name);
        assert_eq!(wire["firstLaunch"]["why"][0], json!(why));
        assert_eq!(
            wire["hostCandidates"],
            json!([
                {"distro": "Ubuntu", "hasClaude": true, "proposed": true},
                {"distro": "Debian", "hasClaude": false, "proposed": false}
            ])
        );

        let tool = |path: &str| ToolInfo {
            path: PathBuf::from(path),
            version: None,
        };
        let mut facts = HostFacts::default();
        facts.apply(HostEvent::Probed(
            local.name.clone(),
            Box::new(Probe {
                claude: Some(tool("/usr/bin/claude")),
                gh: Some(tool("/usr/bin/gh")),
                ..Probe::default()
            }),
        ));
        facts.apply(HostEvent::Authed(
            local.name.clone(),
            Auth {
                claude: ClaudeAuth {
                    logged_in: true,
                    account: None,
                },
                gh: GhAuth {
                    logged_in: true,
                    login: Some("reviewer-a".to_owned()),
                },
            },
        ));
        live.hosts.insert(local.name.clone(), facts);
        let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;
        assert_eq!(
            wire["firstLaunch"],
            json!({"mayContinue": true, "why": [], "clonesOn": local.name})
        );
        assert_eq!(
            (
                &wire["hosts"][0]["proposed"],
                &wire["hosts"][0]["proposedWhy"]
            ),
            (&json!(true), &json!(null))
        );

        // Board 3.1: this machine's probe found no agent tool: Jarvis proposes it unticked,
        // with why, and its stored tick stays the user's.
        let mut bare = HostFacts::default();
        bare.apply(HostEvent::Probed(local.name.clone(), Box::default()));
        live.hosts.insert(local.name.clone(), bare);
        let wire = serde_json::to_value(to_wire(store.snapshot(), &live))?;
        assert_eq!(wire["hosts"][0]["proposed"], false);
        assert_eq!(
            wire["hosts"][0]["proposedWhy"],
            json!(format!(
                "{} has no agent tool: install Claude Code to run agents here.",
                local.name
            ))
        );
        assert_eq!(wire["hosts"][0]["settings"]["agents"], true);
        Ok(())
    }

    /// Ruling R43: in Ask mode a repository's view shows the allow list folded with the
    /// baseline, and carries beside it the list as stored, so the HUD writes back what is
    /// stored: the user's ticked `npm test` folds into the baseline in `setup` and stays in
    /// `storedAllowList`.
    #[test]
    fn the_repository_view_carries_the_stored_allow_list() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        let mut snapshot = store.snapshot();
        snapshot.state.repos = serde_json::from_value(json!({"acme/demo": {
            "state": "confirmed",
            "proposal": {"setup": {"checks": ["npm test"]}, "sources": {}, "noTests": false},
            "connectedAt": "2026-11-18T09:00:00.000Z"
        }}))?;
        let stored = json!([{"text": "npm test", "match": "exact", "granted": true,
            "source": "proposed"}]);
        let doc: InboxDoc = serde_json::from_value(json!({"kind": "repoSetup",
            "repo": "acme/demo", "rows": {"permissionMode": "ask", "allowList": stored},
            "at": "2026-11-18T09:50:00.000Z", "doneAt": "2026-11-18T09:50:01.000Z",
            "note": null}))?;
        snapshot
            .inbox
            .insert(InboxId::new("1795000000000-repoSetup-a")?, doc);

        let wire = serde_json::to_value(to_wire(snapshot, &Live::default()))?;

        let view = &wire["repos"][0];
        assert_eq!(view["storedAllowList"], stored);
        let shown = view["setup"]["allowList"]["value"]
            .as_array()
            .ok_or("no shown list")?;
        let test = shown
            .iter()
            .find(|entry| entry["text"] == "npm test")
            .ok_or("no npm test")?;
        assert_eq!(test["source"], "baseline");
        Ok(())
    }

    /// User-flow P2 Task 2 (board 5.14): each Item's step strip, derived from the Item, its
    /// Setup and its open Questions: acme-demo-101 follows its PR and asks the user, on its
    /// Worker's host, in the provider's words; acme-demo-102 has not started.
    #[test]
    fn the_snapshot_carries_the_strip() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("working")?)?;

        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;

        let following = &wire["strips"]["acme-demo-101"];
        assert_eq!(
            following["marks"][12],
            json!({"key": "follow", "number": "12", "mark": "yours"})
        );
        assert_eq!(
            following["marks"][11],
            json!({"key": "publish", "number": "11", "mark": "done"})
        );
        assert_eq!(following["current"]["step"], "follow");
        assert_eq!(following["current"]["agent"], "gh-101");
        assert_eq!(following["current"]["model"], "sonnet/high");
        assert_eq!(following["current"]["machine"], "This machine");
        let waiting = &wire["strips"]["acme-demo-102"];
        assert_eq!(
            waiting["marks"][0],
            json!({"key": "issue", "number": "1", "mark": "done"})
        );
        assert_eq!(waiting["current"], json!(null));
        Ok(())
    }

    /// Spec S6: About reads the engine's own version off the snapshot, its `Cargo.toml`'s.
    #[test]
    fn the_snapshot_carries_the_engines_version() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;

        let wire = serde_json::to_value(to_wire(store.snapshot(), &Live::default()))?;

        assert_eq!(ENGINE_VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(wire["engineVersion"], ENGINE_VERSION);
        Ok(())
    }

    /// Spec S6: a device reads `connected` while the gateway's report of the current start holds
    /// it, and not once a later report leaves it out.
    #[test]
    fn a_device_is_connected_while_the_gateways_report_holds_it() -> TestResult {
        let dir = TempDir::new()?;
        let mut store = Store::seed(dir.path(), fixture("stopped")?)?;
        let id = DeviceId::new("00000000000000a1")?;
        store.pair_device(Device {
            id: id.clone(),
            name: DeviceName::new("Pixel 9")?,
            paired_by: PairedBy::Code,
            token_hash: Token::from_bytes([0x5a; 32]).hash(),
            paired_at: Timestamp::new("2026-11-09T12:00:00.000Z")?,
            last_seen_at: Timestamp::new("2026-11-09T12:00:00.000Z")?,
        })?;
        let mut live = Live::default();
        let connected = |live: &Live| -> Result<serde_json::Value, Box<dyn Error>> {
            let wire = serde_json::to_value(to_wire(store.snapshot(), live))?;
            Ok(wire["gateway"]["devices"][0]["connected"].clone())
        };
        assert_eq!(connected(&live)?, json!(false), "no report yet");

        assert!(live.gateway.connected(1, [id.clone()].into()));
        assert_eq!(connected(&live)?, json!(true));

        assert!(live.gateway.connected(1, BTreeSet::new()));
        assert_eq!(connected(&live)?, json!(false));
        Ok(())
    }

    /// A connected report of an older start is dropped as a listener's is, and new settings end
    /// what the old start's sockets showed until the new start reports.
    #[test]
    fn a_connected_report_of_an_older_start_is_dropped_and_a_new_start_clears_them() -> TestResult {
        let id = DeviceId::new("00000000000000a1")?;
        let mut live = Live::default();
        assert!(live.gateway.connected(2, [id.clone()].into()));
        assert!(
            !live.gateway.connected(1, BTreeSet::new()),
            "an older start's"
        );
        assert!(!live.gateway.connected(2, [id.clone()].into()), "no change");
        assert!(live.gateway.connected.contains(&id));

        live.gateway.reset(3);

        assert!(live.gateway.connected.is_empty());
        assert!(!live.gateway.connected(2, [id].into()), "the old start's");
        Ok(())
    }

    #[test]
    fn a_gateway_report_of_an_older_start_is_dropped() {
        let mut live = Live::default();
        assert!(live.gateway.changed(2, GatewayStatus::Listening));
        assert!(
            !live
                .gateway
                .changed(1, GatewayStatus::Failed("taken".to_owned())),
            "an older start's"
        );
        assert_eq!((live.gateway.listening, &live.gateway.error), (true, &None));
        assert!(
            !live.gateway.changed(2, GatewayStatus::Listening),
            "no change"
        );
        assert!(
            live.gateway
                .changed(3, GatewayStatus::Failed("taken".to_owned()))
        );
        assert_eq!(
            (live.gateway.listening, live.gateway.error.as_deref()),
            (false, Some("taken"))
        );
    }

    /// The UI's `ui/src/protocol/version.ts`, as text.
    fn version_ts() -> Result<String, Box<dyn Error>> {
        Ok(fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/protocol/version.ts"),
        )?)
    }

    /// The value of `export const <name> = <value>;` in `text`, quotes dropped.
    fn ts_const<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        let start = format!("export const {name} = ");
        text.lines()
            .find_map(|line| line.strip_prefix(start.as_str()))
            .map(|value| value.trim_end_matches(';').trim_matches('"'))
    }

    /// Ruling RB-8: the UI's number is the engine's.
    #[test]
    fn the_uis_protocol_version_is_the_engines() -> TestResult {
        let text = version_ts()?;
        let ui: u32 = ts_const(&text, "PROTOCOL_VERSION")
            .ok_or("no PROTOCOL_VERSION in version.ts")?
            .parse()?;
        assert_eq!(ui, PROTOCOL_VERSION);
        Ok(())
    }

    /// The SHA-256 of `ui/src/protocol/generated/*.ts`, by file name, each file's name, a NUL,
    /// its text with `\r\n` read as `\n`, and a NUL.
    fn bindings_hash() -> Result<String, Box<dyn Error>> {
        use sha2::{Digest as _, Sha256};
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/protocol/generated");
        let mut names: Vec<String> = fs::read_dir(&dir)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<Result<_, _>>()?;
        names.retain(|name| Path::new(name).extension().is_some_and(|ext| ext == "ts"));
        names.sort();
        let mut hasher = Sha256::new();
        for name in names {
            let text = fs::read_to_string(dir.join(&name))?.replace("\r\n", "\n");
            hasher.update(name.as_bytes());
            hasher.update([0]);
            hasher.update(text.as_bytes());
            hasher.update([0]);
        }
        Ok(hasher
            .finalize()
            .iter()
            .fold(String::new(), |mut hex, byte| {
                use std::fmt::Write as _;
                let _ = write!(hex, "{byte:02x}");
                hex
            }))
    }

    /// Ruling RB-8: every protocol's bindings hash, oldest first. A bump adds a row; no row is
    /// ever edited. A test cannot know the number the bindings had before (it has no history),
    /// so the one cheat it cannot stop is editing the newest row's hash under the same number:
    /// this table makes that a changed row that keeps its number, a one-line diff a reviewer
    /// reads as "a frame changed without a bump". Protocols 1 and 2 had no hash.
    ///
    /// The one exception is row 5 (ruling A2 of the rater and planner plan): protocol 5 never
    /// left its unmerged branch while its Tasks 4a and 4b built it, so 4a added the row and 4b
    /// replaced its hash and pinned it. From Task 4b on, row 5 is edited no more. Row 6 is the
    /// same case: the user-flow MVP's Task 12 added it and Part 2's final fix wave replaced it.
    /// Row 7 too: the user-flow P1's Task 1 adds it and its later tasks replace it. Row 49 too:
    /// the bounded resources plan's Task 14 fix round replaced it (Ruling R18). Row 50 too: the
    /// Review desk plan's Task 3a adds it and its later tasks replace it.
    const BINDINGS_BY_PROTOCOL: &[(u32, &str)] = &[
        (
            3,
            "5ff5226bb4dd14f6c9bcb079e8584d1b75c83b4630f155bb9ef9c1494bce01e3",
        ),
        (
            4,
            "4a4bfb5c704d39c940b0e5ec110c1a2a01e3fcc7d0fefd1ed7b70c37f3fd24f2",
        ),
        // A2: added by Task 4a, replaced by Task 4b (its fix round too) and pinned there.
        (
            5,
            "0aec243b86d9db6c669f078282f5d7cfa2bc4b9588e18bb3bb2b18ba440cf35d",
        ),
        // User-flow MVP Part 2, Task 12 (its fix round 1, Ruling 2-R22): the MERGE? and clean-up
        // cards' facts. Replaced once by Part 2's final fix wave (finding 6: `MergeFacts.method`
        // the `MergeMethod` enum), as row 5 was: protocol 6 had not left its unmerged branch.
        (
            6,
            "5c08853de0f86d8a0cf3b69a4768203bd0c9bf71b6843e9cdb9fe6953a0e45e2",
        ),
        // User-flow P1, Task 1: a repository's Setup (`repos`, the `repoSetup` doc), `Item.step`
        // and `Pr.rounds`. The later P1 tasks that change an exported type replace this hash
        // (the P1 plan's Global Constraints: protocol 7 leaves the branch once, as 5 and 6 did).
        // Task 11: `FixRound.by` names a checks round's failing check (Ruling R37).
        (
            7,
            "fb41f2f7bc80882e88b144bfdc7ce843ee9b531c245d4fb82a7aeb535e9701f8",
        ),
        // User-flow P2, Task 1: the `plan` Question and the `planAnswer` doc, no `attach`
        // Question, a `permission` Question's `rule` and `always`, an approval's `always`, the
        // Setup's permission mode, allow list and Review step (no Copilot row), `Item.stepAt`,
        // `FlowStep::Review` and the snapshot's `strips`. The later P2 tasks that change an
        // exported type replace this hash (the P2 plan's Global Constraints).
        // Task 2: `Item.step` and `Item.stepAt` name their one setter, `enter_step`.
        // Task 4: `Probe.reviewers`, the command reviewers found on a host.
        // Task 8: `Question::Confirm.window` (`WindowFacts`, `WindowSpan`), the Usage card's bar.
        // Merge of Task 8 into the engine track: the hash of both.
        // Task 5: `AllowEntry.source` and `AllowSource` (Ruling R10); its fix round: the
        // entry's doc (Ruling R24). Task 6: the `permission` Question's docs (`tool` and
        // `command` the bare target, Ruling R11; `rule` joined, D12). Track merge fix:
        // `RepoView.storedAllowList`, the allow list as stored (Ruling R43).
        (
            8,
            "86f961fa4762b56c96491888097d72a36672da11df2a830e3f425ddcd4ebda1c",
        ),
        // User-flow P3, Task 1: the workspace and its batches (`HudState.workspace`, no `run`),
        // the `newBatch`, `addWork`, `batchSettings` and `issueDraft` docs (no `start`), the
        // `pause`, `resume` and `stopAgent` commands (no `stop`), the usage rules, `Item.batch`
        // and `startOn`, the `start` and `draft` Questions, `issues.list` and `source.preview`,
        // each host's agents at once and the snapshot's views, reports and holds. The later P3
        // tasks that change an exported type replace this hash (the P3 plan's Global Constraints).
        // Task 4a: `StartRow.follows` and `StartRow.startsNow` (Ruling R22) and its doc.
        // Task 4b: `batchSettings.startAgain` (Ruling R31). Task 4c: `StartRow.resumes` (R37).
        // Task 6: `BatchView.ended` and `leftBlocked` (R15), `UsagePeak.weekRise`, `ReportRow`'s
        // `ReportPr` (number and url) and `reason`; fix round 1: `ReportOutcome::Closed`,
        // `BatchReport.closed`, `BatchView.items` (Rulings R41, R42). Task 7a:
        // `ItemView.startInFlight` (Ruling R14), the `Worker.host` and `StartRow.startsNow` docs.
        // Task 7b: `StartWait`, `StartRow.waits` (Ruling R34), `ItemView.waits` and
        // `HoldLine.wait` (R43), the `UsageRules` docs (1 to 100); fix round 1: `StartRow.usageAbove`
        // (M1) and the rules' "above" docs (Ruling R44).
        // Task 9: `Toggles` gone with `Batch.toggles` and `newBatch.toggles` (R20); the
        // repository's `newItems` gone from `RepoSettings` and the `repoSettings` doc (R32).
        // Protocol 9 is unreleased: its row was replaced in place by the final review's fix
        // wave (the `settings` doc's `rateAskAbove`, I2; `ItemView.ratingInFlight`, R48).
        (
            9,
            "d841c315f7ad77ca0eebbefbe9cccfe1d3a89b1126e10453775233e6d3ac0fde",
        ),
        // User-flow P4 Task 1: the flows (`Flow`, its steps and settings, the layers, the
        // `flows` and `myDefaults` docs, `changeFlow`, `addWork.flows`, `request.flow`,
        // `RowChoice.flow`, `StartRow.flow` and `flows`), the five new steps, the `report`,
        // `design` and `flowFile` Questions, `Item.flow`, the `MyDefault` sources; the Setup's
        // moved rows, the repository settings' moved values, the Track and the old prompt texts gone.
        // The later P4 tasks that change an exported type replace this hash (the P4 plan's
        // Global Constraints); Task 1b replaced it once (the old prompt source left the bindings); Task 6
        // once (`Item.flowProposed`, the docs of `LabelRule` and `StartRow.flow`), and its fix
        // round once (`StepOptions::OpenPr`, `LinkedPr`, Ruling R21); Task 9 once (the Plan
        // card's `fields` and `wordLimit`, its flow's step 5's); Task 10 once (`prompt.get`'s
        // optional `below` and its `@mine` scope), and its fix round once (step 5's
        // `reviewerPrompt` its own step key, Ruling R29, with its source in `StepSources`);
        // Task 11 once (`flows.import`, `flows.restore` and `flows.save` with `FlowsChange`,
        // `FlowsImport` and `FlowsSaved`; the `flows` doc's `via`), and its fix round once
        // (`FlowsSaved.held`, the file card's `leftOut`, the layer's `ownIds` gone, Ruling R33)
        // and its second round once (`FlowsChange.leftOut`); the final fix once (Ruling R41:
        // `StepView.below`, `StepBelow`, `FlowView.ownBelow`, `RepoFlows.labelRulesBelow`), and
        // again (Ruling R46: the strip's `Mark` `asks`).
        (
            10,
            "ba274b41701e7b46a76809afd5a150bb6516d444dd4c5bd877f4bb70454921ff",
        ),
        // User-flow P5 Task 1: machines on the wire. `HostSettings.agents`, `AccountFit`, the
        // host view's `actions` and `account`, `Probe.apiKey`, `ClaudeAuth.account`, the
        // snapshot's `sshAliases`, `Workspace.setupPassed`, the `setupPassed` command, the
        // Setup row `machines` (`MachineTie`), `RepoAccess`, `CloneView` and `CloneState`, the
        // `tool.*`, `repo.clone` and `github.repos` requests, `RepoChoice` and the `ToolAction`
        // types. The later P5 tasks that change an exported type replace this hash (the P5
        // plan's Global Constraints). Task 1's fix round replaced it once (`SignInCode`, the
        // pasted code of `tool.code`, hidden in a `{:?}`). Task 6 replaced it (`RepoEntry.access`,
        // the push right read at connect). Task 17's fix round 2 replaced it (`HostView.cloneFolder`,
        // the engine's clone-folder rule, P5-R24). The final fix wave replaced it (`StartWait`
        // `cloning`, final review I2; `FirstLaunchView.clonesOn`, P5-R33; `HostView.system`,
        // P5-R25; `StartWait` `cloneFailed`, P5-R39).
        (
            11,
            "ffa932855d41f1243cec4fe09558ff19ed1bff7a10fe13e8a2640d43b13f4cca",
        ),
        // User-flow P6 (Task 6): the Remote HUD on the wire: `GatewayView`'s `pairByItself`,
        // `channel`, `tailscale` and `asks`, `DeviceView.pairedBy`, `GatewayPairResult.url`,
        // `gateway.set`'s `pairByItself`, `gateway.pair`'s optional `name`, `gateway.answer`,
        // `remote.on` and `remote.off`; Task 9 added `remote.check`. A later P6 task that changes an exported type updates
        // this row's hash (the plan's Global Constraints: one row for the merged branch).
        (
            12,
            "b7b56430e3dfcb46a700ff9aafedf3d5a22907e0675812c9cbf14d2aebb8c83f",
        ),
        // Issue #3: the design pick's `round` on a `choice` (a `Revise:` answer asks the pick
        // again with new proposals, and the HUD names the round on its card).
        (
            13,
            "7f6d955da899890244bbdd74f0f3fcf6f36b21370649a1454db665c64ab330a7",
        ),
        // Issue #9: a dev server's `startTimeoutSecs` (the Setup's `devServer` row and each
        // Part's; 30 s when left out).
        (
            14,
            "e24811c5dddc63699cd4d25f7297724b1332e0d73adb89483403d9a4d7483f34",
        ),
        // Issue #10: paired devices may change what runs behind the desktop's switch:
        // `GatewayView`'s `devicesChangeWhatRuns` and `changes` (`RemoteChange`), `gateway.set`'s
        // `devicesChangeWhatRuns` and `gateway.keep`.
        (
            15,
            "7fbef41dce5c14eb789d2f83b19c3b9e7648b9e87a8c57cea8e491ad320b3a82",
        ),
        // Issue #24: a host's probe carries the `PATH` it searched (`path`), where it came
        // from (`pathFrom`) and `startedWithoutShellPath` (a Dock start's launchd `PATH`).
        (
            16,
            "bed4a5053afea057a1e6c95ded1202441238d5f46824f1d0a5a515adb0665135",
        ),
        // Issue #12: a start card's row names who has another person's issue: `StartRow`'s
        // `assignedTo`.
        (
            17,
            "f0d4d2c561b6eb172164466a9a2ff2855169b580b2d7003c7149f69dea9d9281",
        ),
        // Issue #25: a `choice`'s and a `confirm`'s `why` (why Jarvis recommends its option);
        // a rating Question's `recommended` is its option's index (`Recommended`, a stored
        // rating's free text still reads) and it has a `why`.
        (
            18,
            "48e2d7816f4d755c2bcd61876c725ad6ff06ffe4ae9a169aefd7d13d5748af4d",
        ),
        // The follow-up to issue #10: a `myDefaults` doc's `via`; `RemoteChange`'s optional
        // `repo` (My defaults), `highestModel`, `always` and `undo` (`Undo`).
        (
            19,
            "ae1125291d10de7ad8ac6ed33d174f94bb1801355032755c57cc6f9faa7b4701",
        ),
        // Issue #13: the `settings` doc's `questionsAtOnce`, the open rating Questions a batch
        // holds (its ratings in flight counted with them) before it rates more.
        (
            20,
            "1cec8f104b61e9bc1633c3adab5724cbd6d4aa82e961c73c42bbe766cbf7c50d",
        ),
        // Issue #45: an Item names its issue's parent (`Item.parent`), so the hive draws an
        // umbrella's children on one ground.
        (
            21,
            "1b2d002f8653246e23fd548be8650f2bc9fb9b995daad58dcd244418c0781eb1",
        ),
        // Issue #32: the Setup rows `prTitlePattern` (the PR title rule) and `prTextChecks`
        // (the checks on the PR text).
        (
            22,
            "20aa69f67555fbfafb3b91f0bfb5a91fbad74fb793adc0c56b872206151e18ea",
        ),
        // Issue #14: a `batchSettings` doc's `dropQuestions` (a close keeps the Items that did
        // not start in the closed batch and drops their open Questions) and `remove` (a closed
        // batch's Remove).
        (
            23,
            "6355f15265d9ebca89c39b61c12b6747af0f79e006e0ccc68ea2fa47d5d04ec9",
        ),
        // Issue #30: a start's wait on another person's open work, `StartWait` `person`.
        (
            24,
            "e144e5f41244f55b31485a9f766aa3b25905e1e93af4a40a7bbc511039db6857",
        ),
        // Issue #31: a `choice`'s `dispute` (`DisputeFacts`): the review finding the Worker
        // disputes and its reason, on the dispute card.
        (
            25,
            "cbbcf750e1c1749a3abb9f2de8adaaa2ed55fde29d40201a7f87c70c24ed136f",
        ),
        // Issue #26: a `choice`'s `link`, the design pick's one Design artifact whose
        // artboards its options name.
        (
            26,
            "3a43f23b3a61b01d3469ea9de6225dd7d1920a0c19df7477b149fc3a421bf11e",
        ),
        // Issue #35: a batch has no agents at once of its own (`Batch.agentsAtOnce`, the
        // `newBatch` and `batchSettings` docs' `agentsAtOnce` and the `batch` StartWait go): the
        // machine's is the one limit.
        (
            27,
            "5894f37ba007466c7e3c80addae55ab7715444199f7d25563f036f6207544cff",
        ),
        // Issue #67: the QA card's Run automated QA: the `runAutomatedQa` command, a `qa`
        // Question's `automated` (`QaRun`) and each test's `automated` (`QaRunResult`).
        (
            28,
            "d4c10885a85a20a3f9adf26f30380253e09329218229a8af6f2a49e258908cee",
        ),
        // Issue #90: an Item done without a PR: `ReportOutcome::NoPr`, `ReportRow.writes`,
        // `BatchReport.noPr` and the rating's engine-written `noCode`.
        (
            29,
            "b2c0fceedf27bad5c5373c2a145ca222a9413ebca7c958089791fb9dfac6c04c",
        ),
        // Issue #89: the Setup row `branchPattern`, the name of each Item's own branch.
        (
            30,
            "b348c3724e1d40816d1c6e0dd6638e98ed5921cb50ef26c35c1bc82d3f3fb309",
        ),
        // Issue #92: the Plan card's detail `claims`, each claim with its mark.
        (
            31,
            "8a8b1e01820bf2bc423863289f961b6b93f55460cff5c85522d88ba1c5425bae",
        ),
        // Issue #102: `ItemView.session`, whether an Item's agent session runs a turn now.
        (
            32,
            "bcde30953c3d8e7aa93ec680cf2f230c2c08d72b939a59f59f81cde2782d607f",
        ),
        // Issue #96: `UsageRules.holdNewAbove`, the new-work rule.
        (
            33,
            "9eac68e20e20e1aa0233122aa04c6f51171fc221c768e49ef50cfa3754867691",
        ),
        // Issue #87: a `planAnswer` Approve's `text`, the user's note on the plan.
        (
            34,
            "e1e6d66ba59660a3469b18adc22f278e9fafd645bf8642947195298b5a7ca0d7",
        ),
        // Issue #94: the Plan card's `overlaps` and the `planAnswer` doc's `runAfter`.
        (
            35,
            "47cdecfa760fe82f81586065db22586dcf1eab698648e869cd86d01833a08fd9",
        ),
        // Issue #95: a QA test's `kept` and `why`.
        (
            36,
            "73ccc27acd2b4618865d1a3f10b66ee16c2afc324dc11ae8cc1cd82fe8202b67",
        ),
        // Issue #84: the QA readiness check: the Setup row `qaReady`, the QA card's `ready`,
        // the commands `checkQaServer` and `restartQaServer`.
        (
            37,
            "6d2d5aa5027d78741b8a43154f478498ec73ffae2c55cf5bd5fc5e5ee9727b6f",
        ),
        // Issue #83: the Setup rows `serverEnv` and `qaPort`.
        (
            38,
            "8c86995583c92a49a8352a626892472f04b43588f8f78dc876cf6239f3a025c6",
        ),
        // Issue #85: the Setup row `previewServer` and the QA card's `serve`.
        (
            39,
            "18f01cb883ebb9254a5d62ee6da37f17539b8e5c6510e3c552b284dc3e7096f5",
        ),
        // Issue #77: the QA card's `qaDecision`.
        (
            40,
            "719a9dcc77d3a5882b146fd14307193aadaa87f0cb6c94a4a25438e1c8e1ff00",
        ),
        // Issue #130: the Setup row `prFooter`, the line a PR body ends with.
        (
            41,
            "96776fbf0ef9a61896ebe7ec63572998ee6bdad4b2e2ff8250f0f4283b4594c8",
        ),
        // Issue #139: a QA test's `by`.
        (
            42,
            "d53de98638c2b3187a1647238b1f4f3615c222e8fe26aa4413a850e75bcbda1c",
        ),
        // Issue #114: the `settings` doc's `keepWorktrees`.
        (
            43,
            "68489cdab3c6479b1c210e36f42f46795e28e0327d34fd10a0b791b73f585775",
        ),
        // Issue #107: the strip box's `aboveLimit`, a report row's `ranOn` and `aboveLimit`,
        // and the report's `aboveLimit`.
        (
            44,
            "b82821d10b1bf220fbcfa518c726e9ec70506b5882e7826e6ff67388a0373be4",
        ),
        // Issue #107: the `settings` doc's `agentHooks`.
        (
            45,
            "85a9d27cfdc5009598d61cf4e5355d0e2b5ace4567de2b43247ff03c4f7a2ae8",
        ),
        // Issue #96: the report's tokens per Item and per step.
        (
            46,
            "2d0d945516e1d2b4c4a14068c7e28c1ad62637d67dfd544babebd0f63b48cbf9",
        ),
        // Issue #128: the commands `readPr` and `mergePr`, and `ItemView.prRead`.
        (
            47,
            "ded73295cdb549d46e6130f1262203163c1800b760825f81132ceceafe435079",
        ),
        // Issue #154: `BatchReport.byHand`, with `ByHand` and `HandStep`.
        (
            48,
            "b142e0efc2ee1305dfa4e009f17635a256433f9ad98c49ec66722560b2f8114c",
        ),
        // Bounded resources: `StartWait` `disk`, `memory`, `buildPlace` and `callPlace`, `HostView.room`
        // (`RoomView`) and `buildsAuto`, `HostSettings.buildsAtOnce` and `callsAtOnce`, and the
        // snapshot's `callHolds` (`CallHold`, `CallOf`); the sweep's report, the snapshot's
        // `resources` (`MachineResources`, `Docker`, `UnnamedResource` and the `Resource*` rows).
        // Edited once under the same number (Ruling R18, Task 14's fix round 1: protocol 49 never
        // left its branch): `RoomView.low` names its floor (`RoomLow`) with `floorTenthsGb`,
        // `CallHold.host`, `ResourcePort.kind` (`PortKind`), `ResourceContainer.image` and `state`.
        (
            49,
            "7193d9f3485faf60ef96e5ea06d939f4ffeab1dfa4e7fd15d641b7821595187f",
        ),
        // The Review desk, Task 3a: `Item.requestedReview` (`RequestedReview`, `QuickRead`
        // (`ReadRisk`), `ChangeFacts` (`ChangeKind`), `SentVerdict`, `DeepReview` (`DeepState`,
        // `ReviewDraft`, `DeepQa`) and `TakeOver`), and `ReviewEvent`, `ReviewThread` and
        // `DiffSide`. The plan's later tasks that change an exported type replace this hash
        // in place, each with its line here, while protocol 50 has not left its branch.
        // Task 3b: `Source`'s `reviews`, the Reviews batch.
        // Task 7a: `FlowKind`'s `reviewRequest`, `BuiltInStep`'s `quickRead` and `sendReview`,
        // `RunWhen`'s `takenOver` and `approvedOrTakenOver`, the Review request flow.
        // Task 6a: `StartRow.review`, and `ChangeFacts.security`'s evidence rule.
        // Task 10 fix round 1: `SentVerdict.at` optional, GitHub's time or none.
        // Task 11: `Question`'s `review` (`PrSize`, `CheckCounts`, `ReviewAnswer`,
        // `UnsentReview`), `InboxDoc`'s `reviewAnswer`, and `ItemView.review`
        // (`ReviewItemView`).
        // Task 13: `ReviewItemView.lane` (`LaneView`, `LaneHold`) and `CommandType`'s
        // `outOfLane`.
        // Task 15: `Question` `choice`'s `lane` (`LaneFacts`, `LaneRow`), `InboxDoc`
        // `batchSettings`' `approveLane`, and the lane view's docs; fix round 1: `LaneView.sending`.
        // Task 17a: `CommandType`'s `deepReview`, and `ReviewItemView.draftStale`'s doc.
        // Task 17d: `CommandType`'s `deepReviewQa`, `DeepQa`'s `state`, `url` and `tests`,
        // and `DeepQaState`; fix round 1: `DeepQaState`'s doc.
        // Task 17e: `DeepQa.port`, the Worker port of a QA with no fixed QA port.
        // Task 18c: the `draft` Question's `item` and `request` docs, a taken-over PR's draft.
        // Task 19a: `ReportOutcome`'s `approved`, `changesAsked`, `commented` and `takenOver`,
        // `BatchReport.round` (`RoundReport`), `BatchView.round` (`RoundView`) and its
        // `allDone` doc; fix round 1: `RoundView.endedCount`.
        // Task 6b fix round 1: `StartRow.read` (`StartRead`), the `start` Question's
        // `automatic` (`StartAutomatic`), and `SourcePreview`'s `repos`, `drafts` and `rows`
        // (`ReviewRequestRow`); fix round 2: `StartRow.newRow` and the `start` Question's `since`; fix round 3:
        // the `automatic` doc names the Merge step too.
        // Task 14: `ChangeFacts`' `additions`, `deletions` and `files` (in place of `lines`),
        // `bumpFiles` (`BumpFiles`) and `devDependencies`, the desk's lane rows.
        // Task 16 round 2: `LaneView.failed`, why a row's lane approval failed.
        // Task 19b: `ReviewDraft.threads` as `DraftThread` (`blocks`), and `ReviewDraft`'s
        // `findings`, `reviewers` and `checks` (`DraftChecks`).
        // Final review: `ReviewItemView.answered`, the round's answer the desk reads.
        (
            50,
            "1a6e89d3415e511926f5fa5fecd3e2d2b0fde4078f4456f2d7775c7dcffa33a1",
        ),
    ];

    /// The newest row of [`BINDINGS_BY_PROTOCOL`].
    fn newest_bindings() -> Result<(u32, &'static str), Box<dyn Error>> {
        Ok(*BINDINGS_BY_PROTOCOL.last().ok_or("no bindings row")?)
    }

    /// The rows count up by one and end at `PROTOCOL_VERSION`: new bindings under a kept or
    /// lowered number have no row of their own to match, and a row skipped or reordered shows.
    #[test]
    fn the_bindings_rows_count_up_to_the_protocol_version() -> TestResult {
        for pair in BINDINGS_BY_PROTOCOL.windows(2) {
            assert_eq!(pair[1].0, pair[0].0 + 1, "{pair:?}");
        }
        assert_eq!(newest_bindings()?.0, PROTOCOL_VERSION);
        Ok(())
    }

    /// Ruling RB-8: a binding that changes under the same number fails here. The bindings are
    /// rewritten by ts-rs's own export tests, which may run beside this one (a file is
    /// truncated, then written), so a hash that differs is read again for up to 2 s first.
    #[test]
    fn the_bindings_change_only_with_a_new_protocol_version() -> TestResult {
        let (number, pinned) = newest_bindings()?;
        let mut hash = bindings_hash()?;
        for _ in 0..20 {
            if hash == pinned {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            hash = bindings_hash()?;
        }
        let next = number + 1;
        assert_eq!(
            hash, pinned,
            "ui/src/protocol/generated changed under protocol {number}: bump PROTOCOL_VERSION to \
             {next} (engine/src/protocol/mod.rs and ui/src/protocol/version.ts), add the row \
             ({next}, \"{hash}\") to BINDINGS_BY_PROTOCOL; never edit the row of {number}"
        );
        Ok(())
    }

    #[test]
    fn inbox_slice_of_the_stopped_fixture() -> TestResult {
        let dir = TempDir::new()?;
        let store = Store::seed(dir.path(), fixture("stopped")?)?;
        insta::assert_yaml_snapshot!(serde_json::to_value(
            to_wire(store.snapshot(), &Live::default()).inbox
        )?);
        Ok(())
    }

    #[test]
    fn reply_of_a_commit() -> TestResult {
        let reply = Reply {
            req: Some("r-7".to_owned()),
            ok: true,
            rev: 2,
            result: Some(
                json!({"id":"a","name":"é 🎉.png","contentType":"image/png","sizeBytes":3}),
            ),
            error: None,
        };
        insta::assert_yaml_snapshot!(serde_json::to_value(Event::Reply(reply))?);
        Ok(())
    }
}
