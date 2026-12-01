//! The frames the shell writes to the engine's stdin.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::{ErrorCode, ProtocolError};
use crate::domain::flow::{PromptWhich, StepKey};
use crate::domain::tools::{SignInCode, Tool};
use crate::domain::{
    AskId, AssetId, DeviceId, FlowId, HostConfig, HostKind, HostName, HostSettings, InboxDoc,
    InboxId, Source,
};
use crate::store::AssetMeta;

/// One request line, `{type, req, …}`. `req` is the caller's id; the reply echoes it.
///
/// A `newBatch` or `batchSettings` doc's `agentsAtOnce` must be 1 to 4: the doc's type is a
/// `u8`, so the range is checked where the request becomes a store call, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum Request {
    /// The handshake; a protocol other than the engine's gets exit code 3.
    #[serde(rename = "hello")]
    Hello {
        /// The caller's request id.
        req: String,
        /// The protocol version the shell speaks.
        protocol: u32,
    },
    /// A new inbox doc, with the id and `at` the UI stamped.
    #[serde(rename = "inbox.add")]
    InboxAdd {
        /// The caller's request id.
        req: String,
        /// The doc's key in the inbox.
        id: InboxId,
        /// The doc.
        doc: InboxDoc,
    },
    /// Deletes an inbox doc Jarvis has not taken.
    #[serde(rename = "inbox.withdraw")]
    InboxWithdraw {
        /// The caller's request id.
        req: String,
        /// The doc to delete.
        id: InboxId,
    },
    /// An attachment: its metadata and its bytes in base64.
    #[serde(rename = "asset.put")]
    AssetPut {
        /// The caller's request id.
        req: String,
        /// The id, name and media type.
        asset: AssetMeta,
        /// The file's bytes, base64.
        base64: String,
    },
    /// Reads an attachment.
    #[serde(rename = "asset.get")]
    AssetGet {
        /// The caller's request id.
        req: String,
        /// The attachment.
        id: AssetId,
    },
    /// Deletes an attachment.
    #[serde(rename = "asset.delete")]
    AssetDelete {
        /// The caller's request id.
        req: String,
        /// The attachment.
        id: AssetId,
    },
    /// The preview of a flow on one issue (board 3.7, D22: it never rates): the reply's
    /// `result` is `FlowPreview`. `not_found` until P4 Task 3 builds it.
    #[serde(rename = "flow.preview")]
    FlowPreview {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
        /// The flow.
        flow: FlowId,
        /// The issue, `owner/repo#n` or its link.
        #[serde(rename = "ref")]
        #[ts(rename = "ref")]
        reference: String,
    },
    /// A repository's own flows (or one) in the flow file's format: every flow and label rule
    /// of the accepted flow file and the repository's own layer (`flow::own_layer`), never step
    /// 2: the reply's `result` is `FlowsExport`.
    #[serde(rename = "flows.export")]
    FlowsExport {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
        /// The flow; none: every flow.
        flow: Option<FlowId>,
    },
    /// A repository's saved versions of its flows, newest first: the reply's `result` is a list
    /// of `FlowVersion`.
    #[serde(rename = "flows.history")]
    FlowsHistory {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
    },
    /// What one flow changes against the built-in flow of its kind: the reply's `result` is a
    /// list of `FlowChange`; `not_found` for a flow the repository does not have.
    #[serde(rename = "flows.compare")]
    FlowsCompare {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
        /// The flow.
        flow: FlowId,
    },
    /// What importing a flow file's `text` would change (P4 Task 11, Ruling R9), read only:
    /// the reply's `result` is `FlowsImport`, the changes from now over every layer, each new
    /// command and text, and the layer the HUD sends as a `flows` doc with `imported`; or the
    /// line that does not read and why.
    #[serde(rename = "flows.import")]
    FlowsImport {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
        /// The flow file's text.
        text: String,
    },
    /// What restoring the saved version `version` would change from now (History's Restore,
    /// Ruling R9), read only: the reply's `result` is `FlowsChange` with no `layer` (a
    /// `flows` doc with `restores` makes the engine take the version's whole layer, prompts
    /// included); `not_found` for no such version.
    #[serde(rename = "flows.restore")]
    FlowsRestore {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
        /// The saved version: its `flows` doc's id (`FlowVersion.doc`).
        version: InboxId,
    },
    /// Save to the repository (D19): the repository's own flows (`flows.export`'s text) as a
    /// plumbing commit on the default branch, pushed to `jarvis/flows-<k>` with the user's
    /// credentials, and a PR onto the default branch: the reply's `result` is `FlowsSaved`.
    /// `invalid` "Export only on this machine" when the plumbing fails on the clone's kind of
    /// host; under the write guard nothing is written or pushed. Desktop only.
    #[serde(rename = "flows.save")]
    FlowsSave {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`.
        repo: String,
    },
    /// One step's prompt: the editable text and the engine's frame (the snapshot never carries
    /// a prompt's text): the reply's `result` is `PromptView` (`domain::prompt::view`).
    /// `not_found` for no such flow or step, a step no agent runs, or a `repo` that is neither.
    #[serde(rename = "prompt.get")]
    PromptGet {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`, or `@mine` for My defaults.
        repo: String,
        /// The flow.
        flow: FlowId,
        /// The step.
        step: StepKey,
        /// Which of the step's prompts.
        which: PromptWhich,
        /// True: the text the layers under the scope give (what a Reset there goes back to:
        /// My defaults' under a repository, the built-in text under My defaults). Absent or
        /// false: the text the scope reads, with its `source`: its own, exactly as its layer
        /// stored it, else the nearest layer's under it, else the built-in text (`default`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        below: Option<bool>,
    },
    /// Replaces the host list with `hosts`, in the user's order. `invalid` with every reason
    /// when the list breaks a rule of [`crate::domain::HostList`].
    #[serde(rename = "hosts.set")]
    HostsSet {
        /// The caller's request id.
        req: String,
        /// The whole list.
        hosts: Vec<HostConfig>,
    },
    /// Probes, scans and reads the logins of host `name` again. The reply comes at once;
    /// the results come as snapshots.
    #[serde(rename = "host.rescan")]
    HostRescan {
        /// The caller's request id.
        req: String,
        /// The host.
        name: HostName,
    },
    /// Runs the real connect path against a host that need not be listed, on a throwaway
    /// connection, and answers with its steps (`HostTestResult`). No state changes. It installs the
    /// helper when the host needs it. `invalid` for a kind [`crate::domain::HostList`] refuses.
    #[serde(rename = "host.test")]
    HostTest {
        /// The caller's request id.
        req: String,
        /// How its helper is launched.
        kind: HostKind,
        /// Its path overrides and clone folders.
        settings: HostSettings,
    },
    /// Turns the gateway on or off, on `port`, and sets "pair by itself" (D7). `invalid` for a
    /// port below 1024. Off keeps the paired devices; on again needs no new pairing. A change
    /// of `pairByItself` alone closes no socket. Each field left out stays as stored: the
    /// Remote HUD section's Apply sends `pairByItself` alone, so it never undoes a `remote.on`
    /// in flight (TURN ON is an action, D7); `enabled` and `port` are for the e2e harness and a
    /// port conflict.
    #[serde(rename = "gateway.set")]
    GatewaySet {
        /// The caller's request id.
        req: String,
        /// Whether it listens; absent: as stored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        enabled: Option<bool>,
        /// The loopback port it listens on; absent: as stored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        port: Option<u16>,
        /// Whether a join by the desktop's own Tailscale user on the Tailscale-only channel
        /// pairs by itself; absent: as stored.
        #[serde(
            rename = "pairByItself",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        #[ts(optional)]
        pair_by_itself: Option<bool>,
        /// Whether a paired device may change what runs (issue #10: "Paired devices can change
        /// commands and instructions", `remote_edit::judge`); absent: as stored. A change of it
        /// alone closes no socket, and a remote doc is judged on the switch as stored when the
        /// actor takes it, so off refuses the next one at once.
        #[serde(
            rename = "devicesChangeWhatRuns",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        #[ts(optional)]
        devices_change_what_runs: Option<bool>,
    },
    /// Asks for a pairing code; the reply's `result` is `GatewayPairResult` (the code, when it
    /// ends, 10 minutes on, and the pair address the QR code shows, D5). It replaces any
    /// pending code. The device's name comes from its browser, by the fixed lists (D6), when
    /// its code makes an ask.
    #[serde(rename = "gateway.pair")]
    GatewayPair {
        /// The caller's request id.
        req: String,
    },
    /// PAIR or DENY on a PAIR card (D4, D15): `pair` true pairs the asking device, false closes
    /// its socket `4403 denied`. From the desktop or a paired device; `not_found` for an ask
    /// that ended.
    #[serde(rename = "gateway.answer")]
    GatewayAnswer {
        /// The caller's request id.
        req: String,
        /// The ask.
        ask: AskId,
        /// PAIR (true) or DENY (false).
        pair: bool,
    },
    /// TURN ON WITH TAILSCALE (D7): an action, not a setting. The engine reads Tailscale, runs
    /// `serve` for its channel unless Jarvis's handler is there already (D8), then turns the
    /// gateway on. `invalid` with D8's or D14's line, and nothing changed, when it cannot.
    /// Desktop only.
    #[serde(rename = "remote.on")]
    RemoteOn {
        /// The caller's request id.
        req: String,
    },
    /// TURN OFF (D7): removes Jarvis's own serve handler (D8) and turns the gateway off.
    /// Desktop only.
    #[serde(rename = "remote.off")]
    RemoteOff {
        /// The caller's request id.
        req: String,
    },
    /// RE-CHECK (board 7.4): reads Tailscale now, whether the Remote HUD is on or off, and
    /// answers `ok` once `gateway.tailscale` shows the read. Desktop only.
    #[serde(rename = "remote.check")]
    RemoteCheck {
        /// The caller's request id.
        req: String,
    },
    /// Forgets a paired device and its token: its sockets close. `not_found` for an id no
    /// device has.
    #[serde(rename = "gateway.revoke")]
    GatewayRevoke {
        /// The caller's request id.
        req: String,
        /// The device.
        device: DeviceId,
    },
    /// Keep on a remote change's notice (issue #10): closes the desktop's notice of the change
    /// doc `change` made; the change stays, and the setting's history still names the device.
    /// `not_found` when no open notice is that doc's. Desktop only.
    #[serde(rename = "gateway.keep")]
    GatewayKeep {
        /// The caller's request id.
        req: String,
        /// The `repoSetup` or `flows` doc whose change the notice shows.
        change: InboxId,
    },
    /// Lists a connected repository's open issues for Pick issues (D13): the reply's `result`
    /// is `IssueList`, at most 50 (one GitHub search, `repo:<r> is:issue is:open` and the
    /// filters). No state changes. A repository that is not connected is `invalid` "not a
    /// connected repository: <repo>"; GitHub holding the read back is `io` ("GitHub is
    /// rate-limited until <time>").
    #[serde(rename = "issues.list")]
    IssuesList {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`; text, so a refusal can word a bad one.
        repo: String,
        /// A free-text search; `null`: none.
        search: Option<String>,
        /// Only issues assigned to the user.
        #[serde(rename = "assignedToMe")]
        #[ts(rename = "assignedToMe")]
        assigned_to_me: bool,
        /// Only issues with this label; `null`: any.
        label: Option<String>,
        /// Only issues of this milestone; `null`: any.
        milestone: Option<String>,
    },
    /// Reads what a source would cover for New batch (D13): the reply's `result` is
    /// `SourcePreview` ("epic #40 · 9 sub-issues in acme/demo"; a source that does not read is
    /// its `error`, "Not a source: <what Jarvis read>. Give an issue, an epic, a board link or a
    /// label."). No state changes. GitHub holding the read back is `io`.
    #[serde(rename = "source.preview")]
    SourcePreview {
        /// The caller's request id.
        req: String,
        /// The source.
        source: Source,
    },
    /// Installs `tool` on machine `host` with the tool's official installer (user-flow P5, D6):
    /// `ok` once it started, its progress the machine's `actions`. Desktop only. `not_found` for
    /// an unknown machine; `invalid` on one not ticked, not connected, or with an action on the
    /// tool running (`tools::may_act`).
    #[serde(rename = "tool.install")]
    ToolInstall {
        /// The caller's request id.
        req: String,
        /// The machine.
        host: HostName,
        /// The tool.
        tool: Tool,
    },
    /// Signs `tool` in on machine `host` with the tool's own sign-in (D7): `ok` once it
    /// started, its URL and code in the machine's `actions`. Desktop only.
    #[serde(rename = "tool.signIn")]
    ToolSignIn {
        /// The caller's request id.
        req: String,
        /// The machine.
        host: HostName,
        /// The tool.
        tool: Tool,
    },
    /// The code the user pasted for a sign-in that waits for one: `ok`, `not_found` with no
    /// sign-in waiting. Desktop only.
    #[serde(rename = "tool.code")]
    ToolCode {
        /// The caller's request id.
        req: String,
        /// The machine.
        host: HostName,
        /// The tool.
        tool: Tool,
        /// The code, as pasted; never in a `{:?}`.
        code: SignInCode,
    },
    /// Stops a running install or sign-in of `tool` on `host`: its process group is killed.
    /// Desktop only.
    #[serde(rename = "tool.cancel")]
    ToolCancel {
        /// The caller's request id.
        req: String,
        /// The machine.
        host: HostName,
        /// The tool.
        tool: Tool,
    },
    /// Clones `repo` on machine `host` again after a failed clone (Try again, D11): `ok` once
    /// it started, its progress the repository's `clones`. Desktop only. `invalid` for a
    /// repository not connected, a machine not ticked or one that holds the clone; `not_found`
    /// for a machine not listed.
    #[serde(rename = "repo.clone")]
    RepoClone {
        /// The caller's request id.
        req: String,
        /// The repository, `owner/name`; text, so a refusal can word a bad one.
        repo: String,
        /// The machine.
        host: HostName,
    },
    /// The repositories the user may pick from GitHub on the Repositories screen (C10): the
    /// reply's `result` is a list of `RepoChoice`, at most 100, newest push first. No state
    /// changes. Desktop only.
    #[serde(rename = "github.repos")]
    GithubRepos {
        /// The caller's request id.
        req: String,
        /// A text the repository's name holds; `null`: any.
        query: Option<String>,
    },
    /// Merges a patch into the HUD state; the engine accepts it only with `--dev`.
    #[serde(rename = "dev.apply")]
    DevApply {
        /// The caller's request id.
        req: String,
        /// The merge patch.
        #[ts(type = "unknown")]
        patch: Value,
    },
}

/// Every request's `type`, as the frames name them.
pub const REQUEST_TYPES: [&str; 34] = [
    "hello",
    "inbox.add",
    "inbox.withdraw",
    "asset.put",
    "asset.get",
    "asset.delete",
    "flow.preview",
    "flows.export",
    "flows.history",
    "flows.compare",
    "flows.import",
    "flows.restore",
    "flows.save",
    "prompt.get",
    "hosts.set",
    "host.rescan",
    "host.test",
    "gateway.set",
    "gateway.pair",
    "gateway.revoke",
    "gateway.keep",
    "gateway.answer",
    "remote.on",
    "remote.off",
    "remote.check",
    "issues.list",
    "source.preview",
    "tool.install",
    "tool.signIn",
    "tool.code",
    "tool.cancel",
    "repo.clone",
    "github.repos",
    "dev.apply",
];

/// Why `value`, a JSON object, did not read as a request (`error`): a `type` no request has
/// is `protocol` "not a request: …"; a request of a known type whose fields do not read (a
/// field missing, a word no type takes, such as a cell that is no step of the ladder) is
/// `invalid` with the reason alone, as a refusal of what it holds.
#[must_use]
pub fn unread_request(value: &Value, error: &serde_json::Error) -> ProtocolError {
    let known = value
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| REQUEST_TYPES.contains(&kind));
    if known {
        ProtocolError {
            code: ErrorCode::Invalid,
            message: error.to_string(),
        }
    } else {
        ProtocolError {
            code: ErrorCode::Protocol,
            message: format!("not a request: {error}"),
        }
    }
}

impl Request {
    /// The request's `type`, one of [`REQUEST_TYPES`].
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::InboxAdd { .. } => "inbox.add",
            Self::InboxWithdraw { .. } => "inbox.withdraw",
            Self::AssetPut { .. } => "asset.put",
            Self::AssetGet { .. } => "asset.get",
            Self::AssetDelete { .. } => "asset.delete",
            Self::FlowPreview { .. } => "flow.preview",
            Self::FlowsExport { .. } => "flows.export",
            Self::FlowsHistory { .. } => "flows.history",
            Self::FlowsCompare { .. } => "flows.compare",
            Self::FlowsImport { .. } => "flows.import",
            Self::FlowsRestore { .. } => "flows.restore",
            Self::FlowsSave { .. } => "flows.save",
            Self::PromptGet { .. } => "prompt.get",
            Self::HostsSet { .. } => "hosts.set",
            Self::HostRescan { .. } => "host.rescan",
            Self::HostTest { .. } => "host.test",
            Self::GatewaySet { .. } => "gateway.set",
            Self::GatewayPair { .. } => "gateway.pair",
            Self::GatewayRevoke { .. } => "gateway.revoke",
            Self::GatewayKeep { .. } => "gateway.keep",
            Self::GatewayAnswer { .. } => "gateway.answer",
            Self::RemoteOn { .. } => "remote.on",
            Self::RemoteOff { .. } => "remote.off",
            Self::RemoteCheck { .. } => "remote.check",
            Self::IssuesList { .. } => "issues.list",
            Self::SourcePreview { .. } => "source.preview",
            Self::ToolInstall { .. } => "tool.install",
            Self::ToolSignIn { .. } => "tool.signIn",
            Self::ToolCode { .. } => "tool.code",
            Self::ToolCancel { .. } => "tool.cancel",
            Self::RepoClone { .. } => "repo.clone",
            Self::GithubRepos { .. } => "github.repos",
            Self::DevApply { .. } => "dev.apply",
        }
    }

    /// The caller's request id, which the reply echoes.
    #[must_use]
    pub fn req(&self) -> &str {
        match self {
            Self::Hello { req, .. }
            | Self::InboxAdd { req, .. }
            | Self::InboxWithdraw { req, .. }
            | Self::AssetPut { req, .. }
            | Self::AssetGet { req, .. }
            | Self::AssetDelete { req, .. }
            | Self::FlowPreview { req, .. }
            | Self::FlowsExport { req, .. }
            | Self::FlowsHistory { req, .. }
            | Self::FlowsCompare { req, .. }
            | Self::FlowsImport { req, .. }
            | Self::FlowsRestore { req, .. }
            | Self::FlowsSave { req, .. }
            | Self::PromptGet { req, .. }
            | Self::HostsSet { req, .. }
            | Self::HostRescan { req, .. }
            | Self::HostTest { req, .. }
            | Self::GatewaySet { req, .. }
            | Self::GatewayPair { req, .. }
            | Self::GatewayRevoke { req, .. }
            | Self::GatewayKeep { req, .. }
            | Self::GatewayAnswer { req, .. }
            | Self::RemoteOn { req }
            | Self::RemoteOff { req }
            | Self::RemoteCheck { req }
            | Self::IssuesList { req, .. }
            | Self::SourcePreview { req, .. }
            | Self::ToolInstall { req, .. }
            | Self::ToolSignIn { req, .. }
            | Self::ToolCode { req, .. }
            | Self::ToolCancel { req, .. }
            | Self::RepoClone { req, .. }
            | Self::GithubRepos { req, .. }
            | Self::DevApply { req, .. } => req,
        }
    }

    /// Gives the request the id `req`: the gateway's `web<conn>-<req>` renaming (Ruling RB-16).
    pub(crate) fn rename(&mut self, req: String) {
        match self {
            Self::Hello { req: id, .. }
            | Self::InboxAdd { req: id, .. }
            | Self::InboxWithdraw { req: id, .. }
            | Self::AssetPut { req: id, .. }
            | Self::AssetGet { req: id, .. }
            | Self::AssetDelete { req: id, .. }
            | Self::FlowPreview { req: id, .. }
            | Self::FlowsExport { req: id, .. }
            | Self::FlowsHistory { req: id, .. }
            | Self::FlowsCompare { req: id, .. }
            | Self::FlowsImport { req: id, .. }
            | Self::FlowsRestore { req: id, .. }
            | Self::FlowsSave { req: id, .. }
            | Self::PromptGet { req: id, .. }
            | Self::HostsSet { req: id, .. }
            | Self::HostRescan { req: id, .. }
            | Self::HostTest { req: id, .. }
            | Self::GatewaySet { req: id, .. }
            | Self::GatewayPair { req: id, .. }
            | Self::GatewayRevoke { req: id, .. }
            | Self::GatewayKeep { req: id, .. }
            | Self::GatewayAnswer { req: id, .. }
            | Self::RemoteOn { req: id }
            | Self::RemoteOff { req: id }
            | Self::RemoteCheck { req: id }
            | Self::IssuesList { req: id, .. }
            | Self::SourcePreview { req: id, .. }
            | Self::ToolInstall { req: id, .. }
            | Self::ToolSignIn { req: id, .. }
            | Self::ToolCode { req: id, .. }
            | Self::ToolCancel { req: id, .. }
            | Self::RepoClone { req: id, .. }
            | Self::GithubRepos { req: id, .. }
            | Self::DevApply { req: id, .. } => *id = req,
        }
    }

    /// Whether a remote client may send this request: everything but what changes the
    /// desktop's own set-up. `hello` is the gate's rule, not this one
    /// ([`crate::protocol::gate::admit`]).
    #[must_use]
    pub fn remote_allowed(&self) -> bool {
        self.remote_refusal().is_none()
    }

    /// Why a remote client may not send this request, naming its kind; none when it may.
    #[must_use]
    pub fn remote_refusal(&self) -> Option<&'static str> {
        // No wildcard: a new request kind must be ruled on here.
        match self {
            Self::HostsSet { .. } => {
                Some("hosts.set changes the desktop's hosts; set them at the desktop")
            }
            Self::HostTest { .. } => {
                Some("host.test runs a host's connect path; test a host at the desktop")
            }
            // Issue #10: "pair by itself" and "Paired devices can change commands and
            // instructions" too: a paired device never widens its own reach.
            Self::GatewaySet { .. } => Some(
                "gateway.set turns the desktop's gateway on or off and sets what paired devices \
                 may do; set it at the desktop",
            ),
            Self::GatewayPair { .. } => {
                Some("gateway.pair pairs a new device; ask for a code at the desktop")
            }
            Self::GatewayRevoke { .. } => {
                Some("gateway.revoke forgets a paired device; revoke one at the desktop")
            }
            Self::GatewayKeep { .. } => Some(
                "gateway.keep closes the desktop's notice of a remote change; keep it at the \
                 desktop",
            ),
            // User-flow P6 (D4, §10 rule 7): the switch changes the desktop's Tailscale.
            Self::RemoteOn { .. } => {
                Some("remote.on turns the Remote HUD on; turn it on at the desktop")
            }
            Self::RemoteOff { .. } => {
                Some("remote.off turns the Remote HUD off; turn it off at the desktop")
            }
            Self::RemoteCheck { .. } => {
                Some("remote.check reads the desktop's Tailscale; check it at the desktop")
            }
            Self::DevApply { .. } => Some("dev.apply is the desktop's debug seam"),
            // User-flow P5 (Global Constraints, §10 rule 7): what changes a machine stays the
            // desktop's, and the setup screens that pick from GitHub are the desktop's (D2).
            Self::ToolInstall { .. } => {
                Some("tool.install installs a tool on a machine; install it at the desktop")
            }
            Self::ToolSignIn { .. } => {
                Some("tool.signIn signs a tool in on a machine; sign in at the desktop")
            }
            Self::ToolCode { .. } => {
                Some("tool.code answers a sign-in on a machine; paste the code at the desktop")
            }
            Self::ToolCancel { .. } => Some(
                "tool.cancel stops an install or a sign-in on a machine; stop it at the desktop",
            ),
            Self::RepoClone { .. } => {
                Some("repo.clone clones a repository on a machine; clone it at the desktop")
            }
            Self::GithubRepos { .. } => {
                Some("github.repos lists the repositories to connect; connect them at the desktop")
            }
            Self::FlowsSave { .. } => Some(
                "flows.save pushes with the desktop user's credentials; save to the repository \
                 at the desktop",
            ),
            Self::Hello { .. }
            | Self::InboxAdd { .. }
            | Self::InboxWithdraw { .. }
            | Self::AssetPut { .. }
            | Self::AssetGet { .. }
            | Self::AssetDelete { .. }
            | Self::FlowPreview { .. }
            | Self::FlowsExport { .. }
            | Self::FlowsHistory { .. }
            | Self::FlowsCompare { .. }
            | Self::FlowsImport { .. }
            | Self::FlowsRestore { .. }
            | Self::PromptGet { .. }
            | Self::HostRescan { .. }
            | Self::IssuesList { .. }
            | Self::SourcePreview { .. }
            // D4: a paired device may press PAIR or DENY on a PAIR card (spec §5.7).
            | Self::GatewayAnswer { .. } => None,
        }
    }
}
