//! The frames the engine writes to its stdout.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::domain::batch_report::BatchReport;
use crate::domain::fast_lane::LaneHold;
use crate::domain::flow::{MyDefaultsView, RepoFlows};
use crate::domain::remote_edit::RemoteChange;
use crate::domain::repo_setup::{AllowEntry, RepoAccess, ResolvedSetup, SetupState};
use crate::domain::step_strip::StepStrip;
use crate::domain::sweep::{Docker, PortKind};
use crate::domain::tailnet::{Channel, TailnetState};
use crate::domain::tools::{ToolAction, ToolCommand};
use crate::domain::{
    AccountFit, AskId, BatchId, CallHold, DEFAULT_GATEWAY_PORT, DeviceId, DeviceName, GithubState,
    HoldLine, HostKind, HostName, HostSettings, HostState, HudState, InboxEntry, ItemId,
    PAIR_BY_ITSELF_DEFAULT, PairedBy, QuestionId, RepoName, SessionActivity, StartWait, TestStep,
    Timestamp, test_passed,
};
use crate::helper::clones::{CloneEntry, CloneRoot};
use crate::host::HostCandidate;
use crate::host::protocol::{Auth, Probe};

/// One line the engine writes, `{type, …}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum Event {
    /// The state after `hello` and after every commit.
    #[serde(rename = "snapshot")]
    Snapshot(Box<SnapshotFrame>),
    /// The answer to one request.
    #[serde(rename = "reply")]
    Reply(Reply),
    /// A new Question: the shell raises an OS notification.
    #[serde(rename = "notify")]
    Notify {
        /// The Question asked.
        question: QuestionId,
        /// Its title, for the notification.
        title: String,
    },
}

/// The snapshot frame's body: the state the HUD shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct SnapshotFrame {
    /// The store's `rev`; it compares within one engine generation only.
    #[ts(type = "number")]
    pub rev: u64,
    /// The running engine's version, its `Cargo.toml`'s (`ENGINE_VERSION`), which About shows.
    pub engine_version: String,
    /// The `hud/state` doc.
    pub state: HudState,
    /// The inbox slice, ordered by id.
    pub inbox: Vec<InboxEntry>,
    /// The hosts, in the user's order, each with what the controller knows of it now.
    pub hosts: Vec<HostView>,
    /// The WSL distros Settings offers to add as hosts (Windows only; empty elsewhere).
    pub host_candidates: Vec<HostCandidate>,
    /// The desktop's ssh config aliases not listed as hosts (user-flow P5, D15), for the
    /// Machines screen's Test and add. Desktop only: a remote device's snapshot leaves it out,
    /// and it is left out when there are none (P5-R16).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub ssh_aliases: Vec<String>,
    /// The first launch's answers (P5-C6).
    #[serde(default)]
    #[ts(optional, as = "Option<FirstLaunchView>")]
    pub first_launch: FirstLaunchView,
    /// Whether the GitHub calls go through.
    pub github: GithubState,
    /// The gateway: its settings, whether it listens, and the paired devices, the same for
    /// every client (spec §5.3).
    pub gateway: GatewayView,
    /// The name the HUD shows for each model class: the provider's words, so the HUD never
    /// names a model itself.
    pub classes: ClassLabels,
    /// Each repository's flows (user-flow P4), by name: the connected repositories and those a
    /// taken `flows` doc names. No prompt's text: `prompt.get` reads one.
    pub flows: BTreeMap<RepoName, RepoFlows>,
    /// My defaults: the flows layer for every repository, the permission mode and allow list,
    /// the lowest and highest model.
    pub my_defaults: MyDefaultsView,
    /// The connected repositories, by name, each with its Setup as the rules read it.
    pub repos: Vec<RepoView>,
    /// Each Item's step strip (user-flow spec §5.5, board 5.14), by its id: derived from the
    /// Item and its repository's Setup, never stored.
    pub strips: BTreeMap<ItemId, StepStrip>,
    /// What the HUD shows of each Item beside it, by its id: derived, never stored.
    pub item_views: BTreeMap<ItemId, ItemView>,
    /// What the HUD shows of each batch beside it, by its id: derived, never stored.
    pub batch_views: BTreeMap<BatchId, BatchView>,
    /// The report of each batch that is done, or that is all done for now (board 6.3,
    /// `batch_report::reports`): derived on each snapshot, never stored.
    pub reports: BTreeMap<BatchId, BatchReport>,
    /// "What holds work now" (board 5.16; Task 7 fills it): each held Item and why.
    pub holds: Vec<HoldLine>,
    /// The model calls of no Item (a setup read, an issue draft) that wait for a model place
    /// (bounded resources): left out when none waits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<CallHold>>")]
    pub call_holds: Vec<CallHold>,
    /// What the sweep found on each machine (bounded resources, Task 13; board 3.13): every
    /// listed machine in order, unknown until the sweep read it, then each machine a record
    /// names that is no longer listed. Left out under the write guard, where no sweep runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<MachineResources>>")]
    pub resources: Vec<MachineResources>,
}

/// What the snapshot derives for one Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ItemView {
    /// Its batch's short mark (D4: `E40`, `I12`); `null` for a loose Item (the HUD shows
    /// `LOOSE`).
    pub batch_mark: Option<String>,
    /// Its start is sent and its row has not shown (D7, Ruling R14): its Worker is `working`
    /// with no job id yet, and the pause does not hold the start (`rules::start_in_flight`).
    /// The HUD's STARTING and MACHINE DOWN · STARTING read it.
    pub start_in_flight: bool,
    /// Its rating is sent and its answer has not landed (Ruling R48, board 4.5's RATING…;
    /// `carry::rating_in_flight`): false while it is parked, under an unanswered or Not now rate
    /// card, after a failed rating, and while the pause or the usage rules hold it. Absent:
    /// false (optional in TS from serde's `default` with `skip_serializing_if`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rating_in_flight: bool,
    /// Why its start waits (Ruling R43), as "What holds work now" lists it
    /// (`dispatch::holds_now`): the HUD's HELD reason. Absent when nothing listed holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub waits: Option<StartWait>,
    /// Whether its Worker's session runs a turn now (issue #102), as the agents poll last read
    /// it: `busy` runs an agent, `idle` runs none (its turn ended or was cut, or it waits on the
    /// user). Absent when not read: no Worker, a Worker not followed, its machine not read.
    /// The HUD's WORKING and its running agents read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session: Option<SessionActivity>,
    /// The newest read of its PR this engine made (issue #128): when, and GitHub's words when it
    /// failed. A live fact, never stored. Absent before the first read, and for an Item with no
    /// PR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pr_read: Option<PrReadView>,
    /// A review item's facts the HUD draws (the Review desk, Task 11), each derived on each
    /// snapshot, never stored. Absent for an Item that is no review item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub review: Option<ReviewItemView>,
}

/// What the snapshot derives for one review item (the Review desk): the states its row and its
/// Review card draw as fields, never a `next` string the HUD compares.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the wire's view: four derived facts the HUD draws, each its own yes or no"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ReviewItemView {
    /// Start listed it at its head and request round (`review_start::opened`): the desk puts a
    /// row Start did not list in no part of it.
    pub opened: bool,
    /// The user answered the round Start opened it at (`review_start::round_answered`): its
    /// Review card, or a review on GitHub. The desk's ANSWERED part reads it; absent while not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub answered: bool,
    /// Its quick read runs now (`quick_read::reading`): the HUD's `TODO · READING`.
    pub reading: bool,
    /// The login whose move it waits on after the user asked for changes, until the author
    /// asks for a review again (`review_card::waits_for`): the HUD's WAITING FOR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub waits_for: Option<String>,
    /// Its deep review's draft is of an older head than the PR's now
    /// (`deep_review::stale`): the card says so, and the draft goes at the commit it
    /// reviewed.
    pub draft_stale: bool,
    /// Its head is in a fork, or the read did not say: it runs no code of the PR (no Run QA).
    pub head_in_fork: bool,
    /// Where it stands with the fast lane (`fast_lane::lane`); absent for a row Start did not
    /// open at its head, or one that ended: such a row is on no part of the desk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lane: Option<LaneView>,
}

/// Where a review item Start opened stands with the fast lane (the Review desk, Task 13): FAST
/// LANE, or ONE AT A TIME with its reason or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct LaneView {
    /// It is in the fast lane: APPROVE n approves it, and it has no Review card.
    pub in_lane: bool,
    /// Why it is not, from the design's closed list; absent in the lane, and for a row out of
    /// it with no reason, which its card or its state says: its quick read is still to come,
    /// an earlier change request or comment of the user, a draft PR, a PR taken over, a round
    /// the user answered, or a review of the user still sending or not sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hold: Option<LaneHold>,
    /// The Send review step approves it by itself, with no APPROVE n and no confirm card
    /// (`fast_lane::approves_by_itself`).
    pub approves_by_itself: bool,
    /// A lane approval of it is on its way (a Confirm's or Automatic's): APPROVE n counts the
    /// rows in the lane that are not sending and do not approve by themselves, the rows its
    /// confirm card would list (`lane_approval::rows`).
    pub sending: bool,
    /// Why its newest lane approval at its head failed (GitHub's refusal, the commit GitHub
    /// put it on, a lost answer, the write guard), in the words of its history line
    /// (`lane_approval::failure`): such a row stays in the lane, and the desk says why under
    /// it (board R.7). Absent after any other end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failed: Option<String>,
}

/// The newest read of an Item's PR (issue #128): the HUD shows its time and its error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PrReadView {
    /// When the read landed.
    pub at: Timestamp,
    /// Why it failed (GitHub's words, or the engine's); absent for a read that landed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// What the snapshot derives for one batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct BatchView {
    /// Every Item of a growing source's open batch ended, with nothing of it in flight: "all
    /// done for now" (P3 Task 6, `batch_report::all_done_for_now`); for the Reviews batch, its
    /// newest round ended.
    pub all_done: bool,
    /// Its Items, the epic's own left out (the chip's second number, Ruling R41).
    pub items: u32,
    /// Its Items that ended: merged, closed, skipped or left blocked (the chip's first number,
    /// Ruling R15).
    pub ended: u32,
    /// Its Items left blocked (the user's "Leave it blocked" on the end card).
    pub left_blocked: u32,
    /// The Reviews batch's newest round (the Review desk, `review_round`); absent for any other
    /// batch and before its first Start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub round: Option<RoundView>,
}

/// A Reviews batch's newest round: from its Start until nothing of it waits on the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RoundView {
    /// When its Start was pressed.
    pub started_at: Timestamp,
    /// Nothing of it waits on the user any more: the batch is all done for now.
    pub ended: bool,
    /// Its review items.
    pub count: u32,
    /// Those that came to an outcome: a verdict sent, taken over, or ended before one.
    pub ended_count: u32,
}

/// One open issue `issues.list` found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct IssueRow {
    /// `owner/repo#n`.
    #[serde(rename = "ref")]
    #[ts(rename = "ref")]
    pub reference: String,
    /// Its title.
    pub title: String,
    /// Its labels.
    pub labels: Vec<String>,
    /// Its first assignee's login; `null`: none.
    pub assignee: Option<String>,
}

/// The `result` of an `issues.list` reply: at most 50 issues, and whether more matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct IssueList {
    /// The issues, in GitHub's order.
    pub issues: Vec<IssueRow>,
    /// More issues matched than the 50 listed.
    pub more: bool,
}

/// The `result` of a `source.preview` reply: what Jarvis understood of a source (D13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourcePreview {
    /// What the source is, in words.
    pub understood: String,
    /// How many Items it covers; `null` when not read.
    pub count: Option<u32>,
    /// The repository, when it names one.
    pub repo: Option<String>,
    /// Why it does not read.
    pub error: Option<String>,
    /// The Reviews source's: how many repositories the PRs it counts are in (board R.1's "in 4
    /// repositories"); absent for any other source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub repos: Option<u32>,
    /// The Reviews source's: how many draft PRs request the review; they are not counted and get
    /// no row until they are marked ready. Absent for any other source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub drafts: Option<u32>,
    /// The Reviews source's first PRs, no draft, in GitHub's order (board R.1); absent for any
    /// other source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<ReviewRequestRow>>")]
    pub rows: Vec<ReviewRequestRow>,
}

/// One PR of the Reviews source's preview (board R.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReviewRequestRow {
    /// Its repository, `owner/name`.
    pub repo: String,
    /// Its number.
    pub number: u32,
    /// Its title.
    pub title: String,
    /// Its author's login; a bot's ends in `[bot]`.
    pub author: String,
}

/// One connected repository as the snapshot shows it: where its Setup stands, the Setup itself
/// (each row with its source), whether no tests were found, and the hosts that hold its clone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RepoView {
    /// The repository, `owner/name`.
    pub repo: RepoName,
    /// Where its Setup stands.
    pub state: SetupState,
    /// Its Setup: `repo_setup::setup_of`.
    pub setup: ResolvedSetup,
    /// Its allow list as the newest layer stores it (`repo_setup::stored_allow_list`, Ruling
    /// R43): `setup`'s list is the one shown, which in Ask mode folds and derives; a doc that
    /// leaves the list unchanged writes this one back, and a change applies to it.
    pub stored_allow_list: Vec<AllowEntry>,
    /// The proposal found no tests: the Checks row says "none found".
    pub no_tests: bool,
    /// The hosts whose last scan found a clone of it, in the user's order.
    pub hosts: Vec<HostName>,
    /// The push right read at connect (user-flow P5, D13); `null` before it is read.
    pub access: Option<RepoAccess>,
    /// Its clone on each machine it is tied to, in the Tie's order (user-flow P5, D11): found,
    /// cloning, failed or missing. Live.
    pub clones: Vec<CloneView>,
}

/// A repository's clone on one machine (user-flow P5, D11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CloneView {
    /// The machine.
    pub host: HostName,
    /// Where its clone is.
    pub state: CloneState,
}

/// Where a repository's clone on one machine is: a live fact, never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum CloneState {
    /// The machine's scan found it.
    Found {
        /// Its folder on the machine.
        #[ts(type = "string")]
        path: std::path::PathBuf,
    },
    /// Jarvis clones it now.
    Cloning,
    /// Jarvis's clone failed; Try again is `repo.clone`.
    Failed {
        /// Why, in words.
        reason: String,
    },
    /// The machine has none.
    Missing,
}

/// One repository `github.repos` lists (user-flow P5, C10): the domain's own, the reply's
/// `result` a list of them.
pub use crate::domain::repo_setup::RepoChoice;

/// The provider's name for each model class, `c1` to `c4`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClassLabels {
    /// The small class's.
    pub c1: String,
    /// The mid class's.
    pub c2: String,
    /// The large class's.
    pub c3: String,
    /// The frontier class's.
    pub c4: String,
}

/// The gateway as the snapshot shows it: no token hash, no pairing code.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the wire's view: two stored switches and two live facts, each its own yes or no"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct GatewayView {
    /// Whether it is set to listen.
    pub enabled: bool,
    /// The loopback port it listens on.
    pub port: u16,
    /// Whether it listens now: its last try to bind took.
    pub listening: bool,
    /// Why its last try to bind failed; none while it listens or is off.
    pub error: Option<String>,
    /// Whether a join on the Tailscale-only channel by the desktop's own Tailscale user pairs
    /// by itself (D3, D7): stored, set by `gateway.set`.
    pub pair_by_itself: bool,
    /// Whether a paired device may change what runs (issue #10, "Paired devices can change
    /// commands and instructions"): stored, set by `gateway.set` at the desktop only; off by
    /// default.
    pub devices_change_what_runs: bool,
    /// The way Tailscale's requests come in (D1, D2, D17): `socket` on Mac and Linux,
    /// `loopback` on Windows and in WSL, and until a read found the program.
    pub channel: Channel,
    /// The desktop's Tailscale, a live fact (D9).
    pub tailscale: TailscaleView,
    /// The open pairing asks, a live fact (D15): each one a PAIR card.
    pub asks: Vec<PairingAskView>,
    /// The paired devices, in pairing order.
    pub devices: Vec<DeviceView>,
    /// The changes of what runs paired devices made (issue #10), oldest first: the settings'
    /// history names each device, and each `open` one is a notice on the desktop with Revoke
    /// and Keep.
    pub changes: Vec<RemoteChange>,
}

impl Default for GatewayView {
    /// Off, on its default port, not listening, no Tailscale, no ask, with no device.
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_GATEWAY_PORT,
            listening: false,
            error: None,
            pair_by_itself: PAIR_BY_ITSELF_DEFAULT,
            devices_change_what_runs: false,
            channel: Channel::default(),
            tailscale: TailscaleView::default(),
            asks: Vec::new(),
            devices: Vec::new(),
            changes: Vec::new(),
        }
    }
}

/// The desktop's Tailscale as the snapshot shows it (D9): read at engine start while the
/// Remote HUD is on, at `remote.on`, every 60 s while on, and at each join. Never stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct TailscaleView {
    /// Where Tailscale stands.
    pub state: TailnetState,
    /// The desktop's DNS name on the tailnet.
    pub dns_name: Option<String>,
    /// The desktop's own Tailscale login. Desktop only: a remote device's snapshot leaves it
    /// out (D9, as `sshAliases`, P5-R16).
    pub login: Option<String>,
    /// Whether the desktop's node is tagged.
    pub tagged: bool,
    /// Jarvis's own serve handler.
    pub serve: ServeView,
}

/// Jarvis's own serve handler, as the section shows it (D7, D8, D14).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ServeView {
    /// Jarvis serves nothing.
    #[default]
    Off,
    /// `remote.on` runs `serve`.
    Starting,
    /// Tailscale serves the HUD at `url`.
    On {
        /// The address Tailscale serves the HUD at.
        url: String,
    },
    /// The turn-on failed, in Tailscale's words or D8's.
    Failed {
        /// Why.
        reason: String,
        /// The address Tailscale printed for the user's act (T7), when it printed one.
        link: Option<String>,
        /// The command to copy (T8), when one fixes it.
        command: Option<String>,
    },
}

/// A **Pairing ask** as the snapshot shows it (D15): no code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct PairingAskView {
    /// Its id, which `gateway.answer` names.
    pub id: AskId,
    /// The device's name to be, from the fixed lists (D6).
    pub name: DeviceName,
    /// When it asked.
    pub asked_at: Timestamp,
    /// The first instant it no longer waits: 10 minutes on.
    pub expires_at: Timestamp,
}

/// A paired device as the snapshot shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct DeviceView {
    /// Its id, which `gateway.revoke` names.
    pub id: DeviceId,
    /// Its name.
    pub name: DeviceName,
    /// How it paired: with a code, or by itself.
    pub paired_by: PairedBy,
    /// When it was paired.
    pub paired_at: Timestamp,
    /// When it was last seen, up to a minute stale.
    pub last_seen_at: Timestamp,
    /// Whether it holds a socket on the gateway now: true from its first socket's open to its
    /// last one's close, a live fact the gateway reports (`GatewayLive`), never stored.
    pub connected: bool,
}

/// The `result` of a `gateway.pair` reply: the code to type on the device, when it stops
/// pairing, and the pair address the QR code shows (D5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct GatewayPairResult {
    /// 8 letters; the device may type them in any case.
    pub code: String,
    /// The first instant the code no longer pairs: 10 minutes on.
    pub expires_at: Timestamp,
    /// `https://<the desktop's DNS name>/#pair=<code>`: the code in the fragment, which the
    /// browser never sends to a server. Null while Tailscale has no DNS name.
    pub url: Option<String>,
}

/// One host as the snapshot shows it: its stored name, kind and settings, and its live facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct HostView {
    /// Its name, unique in the list.
    pub name: HostName,
    /// How its helper is launched.
    pub kind: HostKind,
    /// Its saved path overrides and clone folders, which Settings edits; known before any
    /// scan, so a `hosts.set` built from the snapshot keeps them (Ruling T13a).
    pub settings: HostSettings,
    /// Where its connection is.
    pub state: HostState,
    /// Its tools, once probed.
    pub probe: Option<Probe>,
    /// Its logins, once read.
    pub auth: Option<Auth>,
    /// Every clone its last scan found, even one an earlier host holds too.
    pub clones: Vec<CloneEntry>,
    /// The clone folders the last scan looked at, each with whether it found it; empty before
    /// the first. Settings reads it only for a folder's "not found".
    pub clone_roots: Vec<CloneRoot>,
    /// Where a clone Jarvis makes on it goes (user-flow P5, D11, P5-R23, P5-R24): the engine's
    /// own rule (`host::clone_root`), so the HUD never restates it; `null` until its probe named
    /// its home folder.
    #[ts(type = "string | null")]
    pub clone_folder: Option<std::path::PathBuf>,
    /// The machine's system in the user's word (P5-R25, A1): `Windows`, `macOS` or `Linux`, from
    /// its helper's `hello`; absent before it (or for another system). On every machine's view;
    /// the HUD names the local machine by it ("This PC · Windows").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub system: Option<String>,
    /// Whether the live Run waits for this host: a rating needs its clone while it is down,
    /// or the start step's login wait is held by it (`Live::awaited`).
    pub awaited: bool,
    /// Its tools' installs and sign-ins, each a live fact (user-flow P5, D6).
    pub actions: Vec<ToolAction>,
    /// The commands its tool rows offer to copy, for its own system (P5-C8,
    /// `tools::commands`): none until its helper named its system, and none for a tool with no
    /// command there. Left out when there are none: absent means no Copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<ToolCommand>>")]
    pub commands: Vec<ToolCommand>,
    /// Whether its GitHub sign-in is the workspace's account (user-flow P5, D5). Live.
    pub account: AccountFit,
    /// Jarvis's own tick proposal for it (user-flow P5, P5-C6, board 3.1): false for the local
    /// machine once its probe found no agent tool, else true. The HUD's first launch shows it;
    /// the stored `settings.agents` stays the user's until they act.
    #[ts(optional, as = "Option<bool>")]
    pub proposed: bool,
    /// Why the proposal is no tick, when it is not; left out when it is a tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub proposed_why: Option<String>,
    /// Its room as last read (bounded resources): its free disk and memory, rounded so the
    /// snapshot changes rarely, and whether a floor holds new work on it. Absent before the
    /// first read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub room: Option<RoomView>,
    /// What builds at once's Auto is on it now (bounded resources): its memory over 4 GiB, from
    /// 1 to 8, from its last room read; 2 before a read (`HostSettings.buildsAtOnce` none). The
    /// HUD shows it as "Auto (3)". Always sent; optional for an older engine's snapshot.
    #[ts(optional, as = "Option<u8>")]
    pub builds_auto: u8,
}

/// A machine's room as the HUD shows it (bounded resources): rounded, so a read changes the
/// snapshot only when a whole GB of disk or a tenth of a GB of memory moved, or a floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RoomView {
    /// The free disk of its fullest clone folder, in whole GB (10^9 bytes); none when no
    /// disk was read (never 0, which reads as a full disk).
    pub disk_free_gb: Option<u32>,
    /// Its available memory, in tenths of a GB; none when the memory was not read.
    pub memory_free_tenths_gb: Option<u32>,
    /// Which floor holds new work on it (`room::low`): its disk (DISK FULL), its memory or its
    /// memory's pressure (LOW MEMORY); none while no floor holds.
    pub low: Option<RoomLow>,
    /// The floor that holds, in tenths of a GB: the low disk's (the smaller of 10 GB and 5 % of
    /// the disk) or the memory's (2 GB); none under memory pressure and while no floor holds.
    pub floor_tenths_gb: Option<u32>,
}

/// Which floor holds new work on a machine ([`RoomView::low`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum RoomLow {
    /// A disk has less free than its floor.
    Disk,
    /// The memory has less available than its floor.
    Memory,
    /// The memory's pressure is high, though it has its floor available.
    Pressure,
}

/// What the first launch's Machines screen reads of the engine (user-flow P5, P5-C6): whether
/// its Continue may go on (`machine_setup::may_continue`), and why not; and where the Tie `All`
/// clones (`clones_on`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct FirstLaunchView {
    /// Continue may go on: one ticked machine with both tools signed in, on one account.
    pub may_continue: bool,
    /// Each reason it may not, in words; empty when it may.
    pub why: Vec<String>,
    /// The machine the Tie `All` clones a repository on that no machine holds (P5-R33): the
    /// first ticked machine that is up; null with none. The Repositories screen's clone line
    /// names it for a ticked row with no machine chip and no clone (P5-R32).
    pub clones_on: Option<HostName>,
}

/// The answer to one request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Reply {
    /// The request's `req`; `null` when the line could not be read as a request.
    pub req: Option<String>,
    /// Whether the request succeeded.
    pub ok: bool,
    /// The store's `rev` the reply is valid at.
    #[ts(type = "number")]
    pub rev: u64,
    /// What the request returns, when it returns something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown", optional)]
    pub result: Option<Value>,
    /// Why the request failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<ProtocolError>,
}

/// The `result` of a `host.test` reply: a failed test is still an `ok` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HostTestResult {
    /// The steps the test got to, in order; it stops at the first of reach, platform or helper
    /// that does not pass.
    pub steps: Vec<TestStep>,
    /// Whether Settings may add this host ([`test_passed`]), so the HUD does not restate the rule.
    pub passed: bool,
}

impl HostTestResult {
    /// The result of a test that came to `steps`.
    #[must_use]
    pub fn of(steps: Vec<TestStep>) -> Self {
        Self {
            passed: test_passed(&steps),
            steps,
        }
    }
}

/// A failure on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProtocolError {
    /// Which kind of failure.
    pub code: ErrorCode,
    /// For people and logs.
    pub message: String,
}

/// The kind of a wire failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request is malformed or leaves the state invalid.
    Invalid,
    /// An inbox doc with this id exists with other content.
    Exists,
    /// The inbox doc is already taken.
    Taken,
    /// There is no such inbox doc or attachment.
    NotFound,
    /// A line over 32 MiB, or a file over 20 MiB.
    TooLarge,
    /// The line is not a request, or the protocol differs.
    Protocol,
    /// Any other I/O error.
    Io,
    /// The engine restarted before it answered. Only the shell produces this one.
    EngineRestarted,
}

/// What the sweep found on one machine (bounded resources, Task 13; board 3.13, the resource
/// panel): report only. Sizes are in MB (10^6 bytes), ages in whole days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum MachineResources {
    /// The machine did not answer, or is no longer listed: "Jarvis cannot reach this
    /// machine". What Jarvis made there is unknown, never absent.
    Unknown {
        /// The machine; none for the records that name no machine.
        host: Option<HostName>,
        /// When the sweep last read it, in this engine's run; none when it never did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        last_read: Option<Timestamp>,
    },
    /// The machine answered.
    Known {
        /// The machine.
        host: Option<HostName>,
        /// When the sweep read it.
        read_at: Timestamp,
        /// Sessions: the rows the record names, of Items in use; none when the rows were not
        /// read (the machine has no clone to read them in): unknown, never none.
        sessions: Option<Vec<ResourceSession>>,
        /// Worktrees: the ones the record names in use, and the kept ones with their age.
        worktrees: Vec<ResourceWorktree>,
        /// Servers and ports: the setups' ports that listen.
        ports: Vec<ResourcePort>,
        /// Processes in worktrees; none when the machine's helper cannot read them (Windows):
        /// unknown, never none.
        processes: Option<Vec<ResourceProcess>>,
        /// What is known of Docker there.
        docker: Docker,
        /// Containers whose Compose project is in a worktree the record names.
        containers: Vec<ResourceContainer>,
        /// Not in Jarvis's record: listed, never removed.
        unnamed: Vec<UnnamedResource>,
        /// Leftovers: what the record names of an ended Item whose clean up never landed.
        leftovers: Vec<ResourceLeftover>,
    },
}

/// A session the record names (`claude agents`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResourceSession {
    /// Its Item.
    pub item: ItemId,
    /// The Worker's or Agent's name.
    pub name: String,
    /// `working`, `blocked`, `done` or `stopped`, as the row says.
    pub state: Option<String>,
}

/// A worktree the record names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResourceWorktree {
    /// Its Item.
    pub item: ItemId,
    /// The Worker's or Agent's name.
    pub name: String,
    /// Its folder.
    pub path: String,
    /// Its size in MB; none when it could not be measured.
    pub mb: Option<u32>,
    /// Whole days since the card's Keep, for a worktree kept 14 days ago or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kept_days: Option<u32>,
}

/// A setup's port that listens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResourcePort {
    /// The port.
    pub port: u16,
    /// What its setup serves on it: a dev server (its own port or a Worker port) or the QA
    /// server (the fixed QA port).
    pub kind: PortKind,
    /// The Item whose Worker serves on it; none for a repository's own dev server or a port
    /// no Worker names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub item: Option<ItemId>,
}

/// A process in a worktree the record names: its program's name only, never its arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResourceProcess {
    /// Its Item.
    pub item: ItemId,
    /// The worktree's name.
    pub name: String,
    /// Its pid.
    pub pid: u32,
    /// Its program's name.
    pub program: String,
}

/// A container whose Compose project is in a worktree the record names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResourceContainer {
    /// Its Item.
    pub item: ItemId,
    /// The worktree's name.
    pub name: String,
    /// The container's name.
    pub container: String,
    /// Its image, as `docker ps` names it.
    pub image: String,
    /// Its state, as `docker ps` says it (`running`, `exited`, ...); none when it did not say.
    pub state: Option<String>,
}

/// A thing on the machine that no record names: listed, never removed (anti-goal 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum UnnamedResource {
    /// A `gh-*` session.
    Session {
        /// Its name.
        name: String,
        /// Its state, as the row says.
        state: Option<String>,
    },
    /// A `.claude/worktrees/gh-*` worktree.
    Worktree {
        /// Its folder.
        path: String,
        /// Its size in MB, when measured.
        mb: Option<u32>,
    },
    /// A folder of the helper's stage folder.
    Stage {
        /// Its name.
        folder: String,
        /// Its size in MB.
        mb: u32,
    },
    /// A process in such a worktree.
    Process {
        /// Its pid.
        pid: u32,
        /// Its program's name.
        program: String,
        /// The worktree.
        path: String,
    },
    /// A container in such a worktree.
    Container {
        /// Its name.
        container: String,
        /// The worktree.
        path: String,
    },
}

/// A leftover: a record of an ended Item whose clean up never landed and that no Keep kept,
/// with what of it the machine holds (it may hold none: the record is still listed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ResourceLeftover {
    /// Its Item.
    pub item: ItemId,
    /// The Worker's or Agent's name.
    pub name: String,
    /// Its repository.
    pub repo: RepoName,
    /// Whole days since its Item ended; none when the Item left the state.
    pub ended_days: Option<u32>,
    /// Its worktree, when the machine holds it.
    pub path: Option<String>,
    /// Whether a clone of its repository was read there: only then does no `path` mean the
    /// machine holds none of it; else its worktree is unknown.
    pub worktree_read: bool,
    /// Its worktree's size in MB, when measured.
    pub mb: Option<u32>,
    /// Its sessions' job ids that are still listed; none when the rows were not read.
    pub sessions: Option<Vec<String>>,
    /// Its stage folders that are there.
    pub stages: Vec<String>,
    /// The processes in its worktree; none when they were not read (Windows), or when its
    /// worktree was not read (`worktree_read`).
    pub processes: Option<Vec<ResourceProcess>>,
    /// The containers in its worktree; none when Docker's list was not read, or when its
    /// worktree was not read (`worktree_read`).
    pub containers: Option<Vec<String>>,
}
