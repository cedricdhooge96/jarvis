//! The QA server's port and environment values (issue #83): a sign-in works in QA only on the
//! address the identity provider allows, and with the auth base URL of that address.
//!
//! Two Setup rows, both machine rows (`repo_setup::MACHINE_ROWS`: they say how a server runs):
//!
//! - `serverEnv` ([`ServerEnvValue`]): environment values a Worker's dev server runs with, each
//!   value with a `{port}` placeholder ([`PORT`]) that is the server's port: the Worker's own
//!   port in its start prompt (`worker::extras_text`), the QA port in the engine's QA server
//!   (`rules::Work::ServeQa`, bounded resources Task 11: only for a command that names its port,
//!   [`names_its_port`], ruling R15), a preview's or such a command's `qa-serve:` message and a
//!   restart of the QA server ([`env_sentence`]), and the QA author reads them as data
//!   ([`filled`], `qa::QaInput::server_env`).
//! - `qaPort` ("QA needs a fixed port"): the QA serves on that port and not on the Worker's own
//!   ([`serve_port`]). One Item at a time holds it ([`holds_the_port`]: the engine started its QA
//!   server since its newest `READY:`, and the Item is not blocked or ended), counted over the
//!   whole workspace (a remote machine's QA reaches the user's machine through a tunnel on the
//!   same port). The fixed port is never a Worker's own port (`ResolvedSetup::worker_ports`).
//!
//! The queue is derived, never stored. With a fixed port, an Item whose checks passed waits at
//! the QA step: the line [`wait_line`] (its commit) and `next` [`waits_next`]. Each commit
//! (`rules::dispatched`, on every view, with the whole workspace's Items) hands a free port to
//! the Item that waited longest ([`turns`]), the same commit when the port is free; the
//! QA server then starts as it would have at its pass, through the pause's router. The port
//! goes free at the holder's next `READY:` (after `qa: pass`, or after a QA fail's fix), at the
//! answer of a QA card the engine served (the line `QA answered at <sha12>`,
//! `checks::qa_answered`, ruling R19), or when the holder is blocked, stopped or ended.
//!
//! A deep review's QA (the Review desk, Task 17d, `deep_review::qa`) takes the same port in the
//! same line: it holds it from its serve to its run's end and waits for it before, each derived
//! from its `DeepQa` state ([`QaFor`], [`QaKind`]). One that took a Worker port of its own, its
//! Setup having no fixed port (Task 17e, `DeepQa.port`), is in no line and holds no fixed port. Its server runs in `gh-<n>-deep`, keyed by the
//! item and [`QaKind::Deep`], so it never replaces or stops the Item's own.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::checks::{is_qa_serve_line, qa_serving};
use super::flow_step::FlowStep;
use super::ids::{InboxId, ItemId};
use super::inbox::InboxDoc;
use super::item::{Class, Item, WorkerState, has_live_worker};
use super::repo_setup::{DevServer, DevServerAt, ResolvedSetup, setup_of};
use super::worker::sha12;

/// The placeholder of a value that is the server's port.
pub const PORT: &str = "{port}";

/// The most environment values a Setup holds.
const MAX_VALUES: usize = 32;

/// The longest name of an environment value.
const MAX_NAME: usize = 128;

/// The longest value of an environment value.
const MAX_VALUE: usize = 2048;

/// The lowest port a fixed QA port may be: a lower one needs the administrator.
const FIRST_UNPRIVILEGED_PORT: u16 = 1024;

/// The lead of the history line of an Item that waits for the fixed QA port:
/// `QA port :3000: waits at <sha12>`.
const WAIT_LEAD: &str = "QA port :";

/// The middle of that line, before the commit.
const WAIT_AT: &str = ": waits at ";

/// The lead of the `next` of an Item that waits for the fixed QA port.
pub(crate) const WAITS_FOR_THE_QA_PORT: &str = "waits for the QA port :";

/// Whose QA a QA work serves (the Review desk, Task 17d): an Item's own, in its Worker's worktree,
/// or a review item's deep review at `head`, in `gh-<n>-deep`. One author, server and runner
/// serve both; only the rules that take their outcomes differ. A stored work of before Task 17d
/// reads as the Item's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum QaFor {
    /// The Item's own QA (step 10).
    #[default]
    Item,
    /// The deep review's QA at `head`, a full oid: an outcome of another head is stale.
    Deep {
        /// The head the deep review read.
        head: String,
    },
}

impl QaFor {
    /// Whether it is an Item's own QA, for `skip_serializing_if`.
    #[must_use]
    pub fn is_item(&self) -> bool {
        *self == Self::Item
    }

    /// Its kind: the key of its QA server beside the Item's id.
    #[must_use]
    pub fn kind(&self) -> QaKind {
        match self {
            Self::Item => QaKind::Item,
            Self::Deep { .. } => QaKind::Deep,
        }
    }
}

/// The kind of a [`QaFor`]: an item may hold its own QA server and its deep review's at once,
/// so a QA server, a holder of the QA port and a waiter are each keyed by the item and this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QaKind {
    /// The Item's own QA.
    Item,
    /// Its deep review's QA.
    Deep,
}

/// One environment value of a Worker's dev server (the Setup row `serverEnv`): its name and its
/// value, where `{port}` is the server's port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ServerEnvValue {
    /// The name: `BASE_URL`. A letter or `_` first, then letters, digits and `_`.
    pub name: String,
    /// The value: `http://localhost:{port}`. One line.
    pub value: String,
}

impl ServerEnvValue {
    /// This value with `{port}` replaced by `port`, as the server reads it: `NAME=value`.
    #[must_use]
    pub fn filled(&self, port: u16) -> String {
        format!(
            "{}={}",
            self.name,
            self.value.replace(PORT, &port.to_string())
        )
    }

    fn refusal(&self) -> Option<String> {
        let name = &self.name;
        let mut chars = name.chars();
        let first_fits = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        if !first_fits
            || name.len() > MAX_NAME
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Some(format!(
                "{name:?} is no name: a letter or _ first, then letters, digits and _"
            ));
        }
        if self.value.len() > MAX_VALUE || self.value.chars().any(char::is_control) {
            return Some(format!("the value of {name} must be one line"));
        }
        None
    }
}

/// Why `values` are refused: more than [`MAX_VALUES`], a name twice, or a value that is none
/// ([`ServerEnvValue::refusal`]). None when they keep every rule.
#[must_use]
pub fn env_refusal(values: &[ServerEnvValue]) -> Option<String> {
    if values.len() > MAX_VALUES {
        return Some(format!("at most {MAX_VALUES} environment values"));
    }
    for (at, value) in values.iter().enumerate() {
        if let Some(why) = value.refusal() {
            return Some(why);
        }
        if values[..at].iter().any(|other| other.name == value.name) {
            return Some(format!("{} is named twice", value.name));
        }
    }
    None
}

/// Why `port` is no fixed QA port: below 1024. None when it is one.
#[must_use]
pub fn port_refusal(port: u16) -> Option<String> {
    (port < FIRST_UNPRIVILEGED_PORT)
        .then(|| format!("the QA port is {FIRST_UNPRIVILEGED_PORT} or above, not {port}"))
}

/// `values` filled with `port`, each `NAME=value`.
#[must_use]
pub fn filled(values: &[ServerEnvValue], port: u16) -> Vec<String> {
    values.iter().map(|value| value.filled(port)).collect()
}

/// The sentence that asks a Worker to start its dev server on `port` with `values`; none
/// without values.
#[must_use]
pub fn env_sentence(values: &[ServerEnvValue], port: u16) -> Option<String> {
    if values.is_empty() {
        return None;
    }
    let list: Vec<String> = filled(values, port)
        .into_iter()
        .map(|value| format!("`{value}`"))
        .collect();
    Some(format!(
        "Start the dev server on port {port} with these environment values set in its \
         environment, over any value a copied file holds: {}.",
        list.join(", ")
    ))
}

/// The port of the QA served at `url` (a QA card's address): its own, else the port the QA of a
/// Worker on `worker_port` serves on ([`serve_port`]); none for `n/a` with no Worker port.
#[must_use]
pub fn port_of_qa(setup: &ResolvedSetup, url: &str, worker_port: Option<u16>) -> Option<u16> {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.port_or_known_default())
        .or_else(|| worker_port.map(|port| serve_port(setup, port)))
}

/// The fixed QA port of `setup`: its `qaPort`, unless that is the own port of one of its dev
/// servers (the engine runs that server from the clone, so the Item's commit could not be
/// served there). None: the QA serves on the Worker's own port.
#[must_use]
pub fn fixed_port(setup: &ResolvedSetup) -> Option<u16> {
    let port = setup.qa_port.value?;
    let own = setup.dev_servers().iter().any(|at| at.server.port == port);
    (!own && port_refusal(port).is_none()).then_some(port)
}

/// The history line of an Item whose Setup's fixed QA port is not used ([`fixed_port`]): a dev
/// server of another layer listens on it. None when the Setup's `qaPort` is used, or is none.
#[must_use]
pub(crate) fn unused_port_line(setup: &ResolvedSetup) -> Option<String> {
    let port = setup.qa_port.value?;
    fixed_port(setup).is_none().then(|| {
        format!("QA port :{port} is the dev server's own port: the QA serves on the Worker's port")
    })
}

/// The port the QA of a Worker on `worker_port` serves on: the fixed QA port, else its own.
#[must_use]
pub fn serve_port(setup: &ResolvedSetup, worker_port: u16) -> u16 {
    fixed_port(setup).unwrap_or(worker_port)
}

/// Whether `item` holds the QA port it serves on: the engine started its QA server (or a
/// `qa-serve:` went to its Worker) since its newest `READY:` (`checks::qa_serving`), its QA
/// card that the engine served is not answered (`checks::qa_answered`, ruling R19), its Worker
/// lives, and it is not blocked or ended.
#[must_use]
pub(crate) fn holds_the_port(item: &Item) -> bool {
    qa_serving(item)
        && !super::checks::qa_answered(item)
        && has_live_worker(item)
        && !matches!(item.class, Class::Blocked | Class::Done | Class::Skipped)
}

/// The QA servers the engine may keep running (bounded resources, Task 11): each Item's in its
/// QA step that holds its QA port ([`holds_the_port`]: the server started since its newest
/// `READY:`, its Worker lives, and it is not blocked or ended), and each deep review's whose QA
/// holds the port (Task 17d, `deep_review::qa::holds_the_port`: at the PR's head, its item not
/// ended). The executor stops every other one.
#[must_use]
pub fn qa_servers_wanted(state: &HudState) -> BTreeSet<(ItemId, QaKind)> {
    state
        .items
        .iter()
        .filter(|(_, item)| item.step == Some(FlowStep::Qa) && holds_the_port(item))
        .map(|(id, _)| (id.clone(), QaKind::Item))
        .chain(super::deep_review::qa::servers_wanted(state).map(|id| (id.clone(), QaKind::Deep)))
        .collect()
}

/// Whether `item`'s QA of `kind` holds the QA port: its own ([`holds_the_port`]) or its deep
/// review's. One rule for both, so an Item and a deep review wait for each other in one line.
fn holds(item: &Item, kind: QaKind) -> bool {
    match kind {
        QaKind::Item => holds_the_port(item),
        QaKind::Deep => super::deep_review::qa::holds_the_port(item),
    }
}

/// When `item`'s QA of `kind` began to wait for the fixed QA port, on which port, at which
/// commit: its own ([`waiting_at`]) or its deep review's.
fn waits(item: &Item, kind: QaKind) -> Option<(u64, u16, String)> {
    match kind {
        QaKind::Item => waiting_at(item),
        QaKind::Deep => super::deep_review::qa::waiting_at(item),
    }
}

/// Both kinds of QA, in the order a tie between them is broken.
const KINDS: [QaKind; 2] = [QaKind::Item, QaKind::Deep];

/// Every Item of the workspace: the view's (as this commit leaves them), then those of
/// `workspace` (the whole state before it, `WorkContext::workspace`) outside the view.
fn whole<'a>(
    view: &'a HudState,
    workspace: Option<&'a HudState>,
) -> impl Iterator<Item = (&'a ItemId, &'a Item)> {
    let outside = workspace
        .into_iter()
        .flat_map(|whole| whole.items.iter())
        .filter(|(id, _)| !view.items.contains_key(*id));
    view.items.iter().chain(outside)
}

/// The Item that holds the fixed QA port `port` with a QA other than `id`'s of `kind`, over the
/// whole workspace ([`whole`]): its own QA or its deep review's, on a repository whose fixed QA
/// port is `port`.
#[must_use]
pub(crate) fn holder<'a>(
    (view, workspace): (&'a HudState, Option<&'a HudState>),
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, kind): (&ItemId, QaKind),
    port: u16,
) -> Option<&'a Item> {
    whole(view, workspace).find_map(|(other, item)| {
        (KINDS
            .into_iter()
            .any(|held| (other, held) != (id, kind) && holds(item, held))
            && fixed_port(&setup_of(view, inbox, item.repo.as_str())) == Some(port))
        .then_some(item)
    })
}

/// The history line of an Item whose checks passed at `sha` with the fixed QA port `port`: it
/// waits for its turn on the port, which the same commit gives it when the port is free.
#[must_use]
pub(crate) fn wait_line(port: u16, sha: &str) -> String {
    format!("{WAIT_LEAD}{port}{WAIT_AT}{}", sha12(sha))
}

/// The port and commit of a [`wait_line`]; none for any other line.
#[must_use]
pub(crate) fn wait_of(line: &str) -> Option<(u16, String)> {
    let (port, sha) = line.strip_prefix(WAIT_LEAD)?.split_once(WAIT_AT)?;
    Some((port.parse().ok()?, sha.to_owned()))
}

/// The `next` of an Item that waits for the QA port `port`, with the Item that holds it.
#[must_use]
pub(crate) fn waits_next(port: u16, holder: Option<&Item>) -> String {
    match holder {
        Some(holder) => format!("{WAITS_FOR_THE_QA_PORT}{port} (#{} is in QA)", holder.n),
        None => format!("{WAITS_FOR_THE_QA_PORT}{port}"),
    }
}

/// The port and commit `item` waits at, with the line's key (when it began to wait): its newest
/// line of a QA server start (or a `qa-serve:`), a `READY:` or a wait is a [`wait_line`], its `next` still
/// [`waits_next`] (a `retry` or the write guard changed it), and its Worker waits idle (a
/// session, its turn ended, nothing pending) on an Item that is not blocked or ended.
#[must_use]
pub(crate) fn waiting_at(item: &Item) -> Option<(u64, u16, String)> {
    let idle = item.worker.as_ref().is_some_and(|worker| {
        worker.state == WorkerState::Blocked
            && worker.session_id.is_some()
            && worker.pending.is_none()
    });
    let waits = item
        .next
        .as_deref()
        .is_some_and(|next| next.starts_with(WAITS_FOR_THE_QA_PORT));
    if !idle || !waits || matches!(item.class, Class::Blocked | Class::Done | Class::Skipped) {
        return None;
    }
    let (at, line) = item.history.iter().rev().find(|(_, line)| {
        is_qa_serve_line(line) || line.starts_with("ready at ") || line.starts_with(WAIT_LEAD)
    })?;
    let (port, sha) = line.strip_prefix(WAIT_LEAD)?.split_once(WAIT_AT)?;
    Some((*at, port.parse().ok()?, sha.to_owned()))
}

/// What one waiting Item of the view does at a commit ([`turns`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Turn {
    /// The port is free and it waited longest: its `qa-serve:` goes now.
    Serve,
    /// It waits on: its `next` ([`waits_next`]).
    Wait(String),
}

/// What each QA of `view` that waits for a fixed QA port does at a commit, an Item's own or a
/// deep review's (Task 17d), with its port and commit: for each port, the QA of the whole
/// workspace that waited longest serves once no other QA holds the port ([`holder`]); every
/// other one waits on, its `next` naming the holder. A QA of another view that waited longer
/// gets the port at that view's dispatch.
#[must_use]
pub(crate) fn turns(
    (view, workspace): (&HudState, Option<&HudState>),
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Vec<(ItemId, QaKind, u16, String, Turn)> {
    let mut first: BTreeMap<u16, (u64, (&ItemId, QaKind))> = BTreeMap::new();
    for (id, item) in whole(view, workspace) {
        for kind in KINDS {
            if let Some((at, port, _)) = waits(item, kind)
                && first.get(&port).is_none_or(|(since, _)| at < *since)
            {
                first.insert(port, (at, (id, kind)));
            }
        }
    }
    view.items
        .iter()
        .flat_map(|(id, item)| KINDS.into_iter().map(move |kind| (id, item, kind)))
        .filter_map(|(id, item, kind)| {
            let (_, port, sha) = waits(item, kind)?;
            let held = holder((view, workspace), inbox, (id, kind), port);
            let turn =
                if held.is_none() && first.get(&port).is_some_and(|(_, at)| *at == (id, kind)) {
                    Turn::Serve
                } else {
                    Turn::Wait(waits_next(port, held))
                };
            Some((id.clone(), kind, port, sha, turn))
        })
        .collect()
}

/// The program and arguments of the engine's QA server on `port` (bounded resources, Task 11):
/// the dev server's command with the QA port in place of the server's own one, a word that is
/// that port or ends `=<port>` or `:<port>` (`--port 4100`, `--host=localhost:4100`), and in
/// place of each `{port}` ([`PORT`]). A command that names no port reads it from `PORT`
/// ([`qa_server_env`]).
#[must_use]
pub fn qa_server_argv(dev: &DevServer, port: u16) -> Vec<String> {
    let (own, qa) = (dev.port.to_string(), port.to_string());
    dev.command
        .words()
        .iter()
        .map(|word| {
            let word = word.replace(PORT, &qa);
            if word == own {
                return qa.clone();
            }
            for sign in ['=', ':'] {
                if let Some(lead) = word.strip_suffix(&format!("{sign}{own}")) {
                    return format!("{lead}{sign}{qa}");
                }
            }
            word
        })
        .collect()
}

/// Whether the engine can put its QA server on the QA port (bounded resources, Task 11; ruling
/// R15): the dev server's command names its own port (a word that is it, or ends `=<port>` or
/// `:<port>`) or holds `{port}` ([`qa_server_argv`]). A command that names no port (a port in
/// the server's own config) may not read `PORT` either, so its QA is served by the session's
/// `qa-serve:` message, as a production preview's is.
#[must_use]
pub fn names_its_port(dev: &DevServer) -> bool {
    let own = dev.port.to_string();
    dev.command.words().iter().any(|word| {
        word.contains(PORT)
            || *word == own
            || word.ends_with(&format!("={own}"))
            || word.ends_with(&format!(":{own}"))
    })
}

/// Whether the engine serves the QA of `item`'s change at `sha` itself (ruling R15): the dev
/// server its QA runs ([`qa_server_of`], with the Parts the change touches) names its port
/// ([`names_its_port`]).
#[must_use]
pub(crate) fn engine_serves(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &Item,
    sha: &str,
) -> bool {
    let setup = setup_of(state, inbox, item.repo.as_str());
    let parts = super::dispatch::qa_parts(state, inbox, item, sha);
    qa_server_of(&setup, &parts).is_some_and(|at| names_its_port(&at.server))
}

/// The engine's start of Item `id`'s QA server at `sha` on `port` with the Setup's server
/// environment values `env` ([`Work::ServeQa`](super::rules::Work::ServeQa)), in its Worker's
/// worktree on its machine; none without a Worker name.
#[must_use]
pub(crate) fn serve_qa_work(
    id: &ItemId,
    item: &Item,
    sha: &str,
    port: u16,
    env: &[ServerEnvValue],
) -> Option<super::rules::Work> {
    let name = super::worker::WorkerName::of_item(item)?;
    Some(serve_qa_in(
        id,
        (&name, QaFor::Item, item.machine().cloned()),
        (sha, port, env),
    ))
}

/// The engine's start of a QA server for `target` of item `id` in the worktree `name` on
/// `machine` (none: the first that holds the clone), at `sha` on `port` with `env`: one serve
/// for an Item's QA and a deep review's.
#[must_use]
pub(crate) fn serve_qa_in(
    id: &ItemId,
    (name, target, machine): (&super::worker::WorkerName, QaFor, Option<super::HostName>),
    (sha, port, env): (&str, u16, &[ServerEnvValue]),
) -> super::rules::Work {
    super::rules::Work::ServeQa {
        item: id.clone(),
        host: machine,
        worktree: std::path::PathBuf::from(super::worker::worktree_folder(name)),
        port,
        sha: sha12(sha).to_owned(),
        env: env.to_vec(),
        target,
    }
}

/// The environment of the engine's QA server on `port`: `PORT`, then the Setup's `values`
/// filled with that port ([`ServerEnvValue::filled`]), a value named `PORT` over the first.
#[must_use]
pub fn qa_server_env(values: &[ServerEnvValue], port: u16) -> BTreeMap<String, String> {
    let mut env = BTreeMap::from([("PORT".to_owned(), port.to_string())]);
    for value in values {
        env.insert(
            value.name.clone(),
            value.value.replace(PORT, &port.to_string()),
        );
    }
    env
}

/// The dev server the engine's QA server runs for a change that touches the Parts `parts`
/// (`ResolvedSetup::qa_parts`): the first such Part's, the server of the code the change
/// touches, else the whole repository's; none without a dev server.
#[must_use]
pub fn qa_server_of(setup: &ResolvedSetup, parts: &[String]) -> Option<DevServerAt> {
    let servers = setup.qa_servers(parts);
    let part = servers.iter().position(|at| at.part.is_some());
    servers.into_iter().nth(part.unwrap_or(0))
}

#[cfg(test)]
mod tests;
