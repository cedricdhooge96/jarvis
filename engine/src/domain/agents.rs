//! The rows of `claude agents --json --all` (spec §1 and §3; Task 1's claims 5 and 7): what
//! one row says, whether it is a Worker's, where its turn is, and whether its session runs an
//! agent now ([`session_activity`], issue #102: the snapshot's live `ItemView.session`).
//!
//! The agents list is the record of the Workers: the engine follows a Worker by its stored id
//! and sessionId ([`followed`]), and finds one by name and cwd under the clone only to adopt it
//! ([`adoptable`]). The words are the ones `claude` 2.1.317 wrote, and
//! 2.1.318's ended turn (the 2A real try):
//!
//! | The session | `status` | `state` | `waitingFor` |
//! | --- | --- | --- | --- |
//! | just started (to ~1.8 s; no `pid`, `cwd` the clone) | null | `working` | none |
//! | booting (from ~1.9 s; `pid`, `cwd` the worktree) | `idle` | `working` | none |
//! | mid-turn | `busy` | `working` | none |
//! | a held call in auto mode | `waiting` | `blocked` | `input needed` |
//! | a held call seen on the Mac (claim 1) | `idle` | `blocked` | none |
//! | its turn ended (2.1.318; no pending call in the tail) | `idle` | `blocked` | none |
//! | its turn ended (2.1.317) | `idle` | `done` | none |
//! | its turn ended (2.1.328, the P2 try 2; its process lives on as `claude bg-spare`) | `idle` | `working` | none |
//! | stopped | null | `done` (turn ended) or `stopped` (mid-turn) | none |
//! | gone | not in the list | | |
//!
//! Neither `pid` nor `status` alone tells a just-started row from a stopped one, nor a booting
//! row from one whose turn ended: [`AgentRow::is_live`] and [`turn`] read `state` first. A
//! wordless `blocked` row is [`told_by_tail`]: its transcript's pending call decides.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::host::HostName;
use super::item::{Item, SessionActivity, WorkerState};
use super::transcript::TranscriptTail;
use super::worker::WorkerName;

/// The `kind` of a `--bg` session's row; an interactive session's row has none.
const BACKGROUND: &str = "background";

/// One row of `claude agents --json --all`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRow {
    /// The job id: `claude stop <id>`.
    pub id: String,
    /// The session's id: its transcript, and `--resume`. None while a just-started row does
    /// not show it yet: such a row is "not yet" to [`followed`], [`reconcile`] and
    /// [`adopted`].
    #[serde(default, deserialize_with = "lenient")]
    pub session_id: Option<String>,
    /// The session's name, such as `gh-101`.
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<String>,
    /// Where it runs: a live `--worktree` row's worktree; the clone right after the start and
    /// once stopped.
    #[serde(default, deserialize_with = "lenient")]
    pub cwd: Option<PathBuf>,
    /// `background` for a `--bg` session.
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<String>,
    /// When it started, in epoch milliseconds (claim 7).
    #[serde(default, deserialize_with = "lenient")]
    pub started_at: Option<u64>,
    /// Its process; none right after the start and once stopped.
    #[serde(default, deserialize_with = "lenient")]
    pub pid: Option<u32>,
    /// `busy`, `waiting` or `idle`; null once stopped.
    #[serde(default, deserialize_with = "lenient")]
    pub status: Option<String>,
    /// `working`, `blocked`, `done` or `stopped`.
    #[serde(default, deserialize_with = "lenient")]
    pub state: Option<String>,
    /// What a waiting row waits for, only when there is a word.
    #[serde(default, deserialize_with = "lenient")]
    pub waiting_for: Option<String>,
}

/// An optional field of another type than the row's is none: one odd field does not lose the
/// whole list.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// Why the agents list could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum AgentsError {
    /// Not a JSON array of objects.
    #[error("the agents list is not a list of rows: {0}")]
    Shape(String),
}

/// The agents list as [`parse_rows`] read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentRows {
    /// The rows with a string `id`.
    pub rows: Vec<AgentRow>,
    /// How many `background` rows had no string `id`: dropped, for the caller to log.
    pub dropped: usize,
}

/// The rows of `claude agents --json --all`: lenient on unknown fields and on the type of an
/// optional one (`sessionId` too: a just-started row may not show it yet), strict on the
/// string `id` alone. A row without one is dropped: a row of another `kind` is never a
/// Worker's ([`is_background`]; an interactive row has no `id`, claude 2.1.318, the 2A real
/// try), and a `background` one is counted in [`AgentRows::dropped`], so one odd row does
/// not blind the engine to a host's other Workers.
///
/// # Errors
///
/// [`AgentsError::Shape`] when `json` is not an array of objects.
pub(crate) fn parse_rows(json: &str) -> Result<AgentRows, AgentsError> {
    let shape = |error: serde_json::Error| AgentsError::Shape(error.to_string());
    let values: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_str(json).map_err(shape)?;
    let mut read = AgentRows {
        rows: Vec::with_capacity(values.len()),
        dropped: 0,
    };
    for value in values {
        let background = value.get("kind").and_then(serde_json::Value::as_str) == Some(BACKGROUND);
        match serde_json::from_value::<AgentRow>(serde_json::Value::Object(value)) {
            Ok(row) => read.rows.push(row),
            Err(_) if background => read.dropped += 1,
            Err(_) => {}
        }
    }
    Ok(read)
}

impl AgentRow {
    /// Whether the session lives: a row with a `status`, or one whose `state` is `working`
    /// (a row right after its `--bg` has no `pid` and a null `status` for ~1.8 s). A stopped
    /// row has a null `status` and `state` `done`, `stopped` or `blocked`.
    #[must_use]
    pub(crate) fn is_live(&self) -> bool {
        self.status.is_some() || AgentRow::says(self.state.as_ref(), "working")
    }

    fn says(field: Option<&String>, word: &str) -> bool {
        field.is_some_and(|value| value == word)
    }
}

/// Whether `row` is a `--bg` session's: only such a row is a Worker's. An interactive
/// session's row (no `kind`, or another one) is never adopted.
#[must_use]
fn is_background(row: &AgentRow) -> bool {
    AgentRow::says(row.kind.as_ref(), BACKGROUND)
}

/// Where a Worker's turn is, by its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Turn {
    /// The turn ended: its result line, or none, is in the transcript.
    Ended,
    /// The session waits on the user, with the row's word when it has one. The word does not
    /// tell a permission wait from an input wait in auto mode (claim 5): [`user_wait`] on the
    /// transcript's pending call does.
    WaitsOnUser(Option<WaitingFor>),
    /// Mid-turn.
    Working,
    /// `working` with `status: idle`: booting or ended, the tail decides. A booting session
    /// shows it, and claude 2.1.318 and 2.1.328 also left a turn that ended on its result line
    /// so (the 2B real try, the P2 try 2): only the transcript's [`TranscriptTail::ended`]
    /// tells them apart. Such a row is no resumed turn: a stop before a resume stops it.
    Settled,
}

/// The row's `waitingFor` word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WaitingFor {
    /// `permission prompt` (a session in `default` mode, fact 4).
    PermissionPrompt,
    /// `input needed` (a held call in auto mode, claim 5).
    InputNeeded,
    /// Another word.
    Other(String),
}

impl WaitingFor {
    /// The word as the type.
    #[must_use]
    fn of_word(word: &str) -> WaitingFor {
        match word {
            "permission prompt" => Self::PermissionPrompt,
            "input needed" => Self::InputNeeded,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// Where the turn of the Worker whose row is `row` is (none: the row is gone), by `state`
/// first, since `status` is `idle` both while a session boots and once its turn ended:
///
/// - a gone row is [`Turn::Ended`];
/// - `working` is [`Turn::Working`] with `status` null (right after the start) or `busy`,
///   [`Turn::Settled`] with `idle` (while it boots, and after some ended turns: the tail
///   decides), and [`Turn::WaitsOnUser`] with `waiting`;
/// - `blocked` with a `status` is [`Turn::WaitsOnUser`], with a word or without (the Mac's
///   `idle` and `blocked`, claim 1); with `status` null it was stopped on a held call:
///   [`Turn::Ended`];
/// - `done` or `stopped` is [`Turn::Ended`], whatever `status` says;
/// - a row with no `state` or another one goes by `status`: `waiting` waits, null or `idle`
///   ended, anything else works.
#[must_use]
pub(crate) fn turn(row: Option<&AgentRow>) -> Turn {
    let Some(row) = row else {
        return Turn::Ended;
    };
    let (state, status) = (row.state.as_deref(), row.status.as_deref());
    let ended = matches!(state, Some("done" | "stopped"));
    if (status == Some("waiting") && !ended) || (state == Some("blocked") && status.is_some()) {
        return Turn::WaitsOnUser(row.waiting_for.as_deref().map(WaitingFor::of_word));
    }
    match state {
        Some("working") if status == Some("idle") => Turn::Settled,
        Some("working") => Turn::Working,
        Some("blocked" | "done" | "stopped") => Turn::Ended,
        _ if matches!(status, None | Some("idle")) => Turn::Ended,
        _ => Turn::Working,
    }
}

/// Whether the session whose row is `row` (none: gone) runs an agent now (issue #102): busy
/// only while its turn is [`Turn::Working`] (mid-turn, or right after its start). A settled
/// `working`/`idle` row is idle: booting for a second or two, or a turn that ended or was
/// cut (a usage limit) while the session lives on, which only its tail tells apart.
#[must_use]
pub(crate) fn session_activity(row: Option<&AgentRow>) -> SessionActivity {
    if turn(row) == Turn::Working {
        SessionActivity::Busy
    } else {
        SessionActivity::Idle
    }
}

/// The tool whose call is a question to the user, not a call to permit.
const ASK_USER_QUESTION: &str = "AskUserQuestion";

/// What a waiting Worker waits for, by its transcript's pending `tool_use`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UserWait {
    /// A tool call waits to be permitted (a `permission` Question; 2B relays it).
    Permission,
    /// The session waits for input: no call is pending, or the call is `AskUserQuestion`.
    Input,
}

/// What a Worker whose turn [`Turn::WaitsOnUser`] waits for: a pending call of a tool is a
/// permission wait; no pending call (or a blank tool name), or `AskUserQuestion`, is an input
/// wait. The row's word does not decide (claim 5).
#[must_use]
pub(crate) fn user_wait(pending_tool: Option<&str>) -> UserWait {
    match pending_tool.map(str::trim) {
        Some(tool) if !tool.is_empty() && tool != ASK_USER_QUESTION => UserWait::Permission,
        _ => UserWait::Input,
    }
}

/// The row a Worker the engine follows has now: the row with its stored `id`, else the row
/// with its stored `session_id` (a resume of a gone row goes on under the sessionId). None:
/// the row is gone.
#[must_use]
pub(crate) fn followed<'a>(
    rows: &'a [AgentRow],
    id: Option<&str>,
    session_id: Option<&str>,
) -> Option<&'a AgentRow> {
    id.and_then(|id| rows.iter().find(|row| row.id == id))
        .or_else(|| {
            session_id.and_then(|session| {
                rows.iter()
                    .find(|row| row.session_id.as_deref() == Some(session))
            })
        })
}

/// The live background row named `name` under `clone`, the newest first, whose id is not the
/// Item's stored `worker.id`: the one rule adopts it instead of a start (review 1, I5: the
/// Item's own stored row is no reason to skip a start the rules asked for). A stopped row is
/// never adopted. A resume adopts it only when handed out again; on its first hand-out the row
/// is a stray that `work::workers::resume_worker` stops before its own call (Ruling P5-R53).
#[must_use]
pub(crate) fn adoptable<'a>(
    rows: &'a [AgentRow],
    name: &str,
    clone: &Path,
    stored: Option<&str>,
) -> Option<&'a AgentRow> {
    candidates(rows, name, clone).find(|row| Some(row.id.as_str()) != stored)
}

/// Whether only the transcript tells where `row`'s turn is: `blocked` with a `status` and no
/// `waitingFor` word. claude 2.1.318 shows an ended turn so, and the Mac showed a held call
/// so (claim 1): a pending call in the tail is a wait, none is an ended turn. The caller
/// reads the tail of such a row before [`adoptable_unstored`] or [`adopted`] decides.
#[must_use]
pub(crate) fn told_by_tail(row: &AgentRow) -> bool {
    turn(Some(row)) == Turn::WaitsOnUser(None)
}

/// Whether the adoption reads `row`'s tail before it decides: a row [`told_by_tail`], and a
/// [`Turn::Settled`] one, which its tail tells booting from ended. Unlike the former, a
/// settled row whose tail does not read is adopted, as a booting one is.
#[must_use]
pub(crate) fn tail_decides(row: &AgentRow) -> bool {
    matches!(turn(Some(row)), Turn::WaitsOnUser(None) | Turn::Settled)
}

/// [`turn`] of `row` as its tail `tail` (none: not read) tells it: [`Turn::Ended`] for a row
/// [`told_by_tail`] with no call pending and for a [`Turn::Settled`] one whose tail ended, which
/// stays settled on a tail not read or found (a booting session's). `unread_ended` is what a row
/// [`told_by_tail`] is when its tail was not read or found: ended, so the adoption never adopts
/// it blind, or still a wait, for the poll that reads it again.
#[must_use]
pub(crate) fn turn_told(
    row: Option<&AgentRow>,
    tail: Option<&TranscriptTail>,
    unread_ended: bool,
) -> Turn {
    let by_row = turn(row);
    let ended = match by_row {
        Turn::WaitsOnUser(None) => tail
            .filter(|tail| tail.found)
            .map_or(unread_ended, |tail| tail.pending.is_none()),
        Turn::Settled => tail.is_some_and(TranscriptTail::settled_ended),
        Turn::Ended | Turn::Working | Turn::WaitsOnUser(Some(_)) => false,
    };
    if ended { Turn::Ended } else { by_row }
}

/// [`adoptable`] for an Item that holds no `worker.id`: only a row whose turn is going on
/// (`Working`) or waits on the user, `tail` (that row's, read when it is [`told_by_tail`])
/// deciding a wordless `blocked` row. A live row whose turn ended is finished work, likely an
/// earlier Run's Worker of the same name (D12 never removes one): adopting it would act on
/// its old last line, a stale `PR:` (Task 14 review). The trade-off: a held call whose tail
/// does not read is not adopted either, and a first start then runs its own `--bg`.
#[must_use]
pub(crate) fn adoptable_unstored<'a>(
    rows: &'a [AgentRow],
    name: &str,
    clone: &Path,
    tail: Option<&TranscriptTail>,
) -> Option<&'a AgentRow> {
    adoptable(rows, name, clone, None).filter(|row| turn_told(Some(row), tail, true) != Turn::Ended)
}

/// How far a host's clock may run behind the engine's before a row of this Run (or of this
/// resume) reads as older than its bound: a row's `startedAt` is the host's clock, the bound
/// (`run.beganAt`, a Resume's `since`) the engine's, and a WSL2 clock drifts after a sleep.
/// A minute covers the drift seen; an earlier Run's row is older by far more (a Run's board
/// read, ratings and gate, a resume's first turn), so the margin lets none of them in.
pub(super) const CLOCK_SKEW: u64 = 60_000;

/// The rows a Worker's start (or resume) bound by `since` (epoch milliseconds: the Run's
/// `beganAt`, a Resume's `since`) may adopt: those that started at or after it, less
/// [`CLOCK_SKEW`]. An earlier Run's row of the same name (yesterday's finished Worker), or
/// the Worker's own earlier row at a resume, is no start of this one, so its old `PR:` or
/// `QA:` line is never acted on. A row with no `startedAt` is left out too: its age is
/// unknown and claim 7 says every row carries one (an orphan start fails on such a row,
/// [`ageless`]). None (a Run or Resume from before the field) keeps every row.
#[must_use]
pub(crate) fn started_since(rows: &[AgentRow], since: Option<u64>) -> Vec<AgentRow> {
    let bound = since.map(|since| since.saturating_sub(CLOCK_SKEW));
    rows.iter()
        .filter(|row| bound.is_none_or(|bound| row.started_at.is_some_and(|at| at >= bound)))
        .cloned()
        .collect()
}

/// The live background row named `name` under `clone` that shows no `startedAt`, whose id
/// is not `stored`: [`started_since`] hides it, so an orphan start (whose own row it may be)
/// fails on it with why rather than run a second `--bg` beside it.
#[must_use]
pub(crate) fn ageless<'a>(
    rows: &'a [AgentRow],
    name: &str,
    clone: &Path,
    stored: Option<&str>,
) -> Option<&'a AgentRow> {
    candidates(rows, name, clone)
        .filter(|row| row.started_at.is_none())
        .find(|row| Some(row.id.as_str()) != stored)
}

/// The live background rows named `name` whose `cwd` is the clone or under it (by components:
/// a live `--worktree` row's cwd is its worktree), the newest `started_at` first (a row without
/// it last). For adoption only: a followed Worker is found by [`followed`].
fn candidates<'a>(
    rows: &'a [AgentRow],
    name: &str,
    clone: &Path,
) -> impl Iterator<Item = &'a AgentRow> {
    let mut found: Vec<&AgentRow> = rows
        .iter()
        .filter(|row| is_background(row) && row.is_live())
        .filter(|row| row.name.as_deref() == Some(name))
        .filter(|row| row.cwd.as_deref().is_some_and(|cwd| cwd.starts_with(clone)))
        .collect();
    found.sort_by_key(|row| (row.started_at.is_none(), Reverse(row.started_at)));
    found.into_iter()
}

/// What the reconcile of a resumed Run finds of one Item's Worker (D7, Task 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reconciled {
    /// A live background row by the Worker's name, its cwd under the clone, newer than the
    /// stored row and with another id (a copy or an escalation whose id the engine never
    /// stored): its id and sessionId go on the Item.
    Adopt {
        /// The job id.
        id: String,
        /// The session's id.
        session_id: String,
    },
    /// The stored row stays the Worker's: it is the newest live one, it stopped with no newer
    /// live one, or it is gone (`turn(None)` is [`Turn::Ended`]: the resume-once row of Task
    /// 13, review 1, I6). An Item with no live Worker, or no stored id, is kept too.
    Kept,
}

/// Which reconcile of a host a Run runs: its first (a Run's start, a relaunch's resume), or one
/// on a connection that replaced a lost one mid-Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReconcileOn {
    /// The Run's first list of the host: any newer live row of the name may be adopted.
    FirstConnect,
    /// A host lost and back mid-Run (spec §4.6): only a row that started since the Worker's
    /// own row (its `startedAt` in the list), else since the Run began (`began_at`, epoch ms),
    /// less [`CLOCK_SKEW`] ([`started_since`]), may be adopted.
    Reconnect {
        /// The Run's `beganAt`.
        began_at: Option<u64>,
    },
}

/// The reconcile of `item`'s Worker against the `rows` of its host, `clone` its repository's
/// clone there (spec §3, "Match the row"): the newest live background row named as the
/// Worker under the clone is adopted when its id is not the stored `worker.id` and it did not
/// start before the stored row (both `startedAt` known); else [`Reconciled::Kept`]. On a
/// [`ReconcileOn::Reconnect`] only the rows that started since the Worker's row, or the Run,
/// are candidates: a stored row that left the list never lets an older row of the name in. A
/// row whose id or sessionId may not go on a command line is never adopted. Rows the state
/// does not name are left alone: the caller acts on the Items only.
#[must_use]
pub(crate) fn reconcile(
    item: &Item,
    rows: &[AgentRow],
    clone: &Path,
    on: ReconcileOn,
) -> Reconciled {
    let Some(worker) = item.worker.as_ref().filter(|worker| worker.state.is_live()) else {
        return Reconciled::Kept;
    };
    let (Some(stored), Some(name)) = (worker.id.as_deref(), WorkerName::of_item(item)) else {
        return Reconciled::Kept;
    };
    let bounded;
    let rows = match on {
        ReconcileOn::FirstConnect => rows,
        ReconcileOn::Reconnect { began_at } => {
            let own = rows
                .iter()
                .find(|row| row.id == stored)
                .and_then(|row| row.started_at);
            bounded = started_since(rows, own.or(began_at));
            bounded.as_slice()
        }
    };
    let Some(newest) = candidates(rows, name.as_str(), clone).next() else {
        return Reconciled::Kept;
    };
    if newest.id == stored {
        return Reconciled::Kept;
    }
    let started = rows
        .iter()
        .find(|row| row.id == stored)
        .and_then(|row| row.started_at);
    if let (Some(newest), Some(stored)) = (newest.started_at, started)
        && newest < stored
    {
        return Reconciled::Kept;
    }
    // A row without its sessionId yet is adopted at a later poll, once it shows.
    let Some(session_id) = newest.session_id.as_deref().filter(|id| is_claude_id(id)) else {
        return Reconciled::Kept;
    };
    if !is_claude_id(&newest.id) {
        return Reconciled::Kept;
    }
    Reconciled::Adopt {
        id: newest.id.clone(),
        session_id: session_id.to_owned(),
    }
}

/// A live background row a new Run's board step adopts as an Item's Worker (I12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptedRow {
    /// The job id.
    pub id: String,
    /// The session's id.
    pub session_id: String,
    /// The host it runs on.
    pub host: HostName,
    /// From the row's turn: `blocked` while it waits on the user, else `working`.
    pub state: WorkerState,
}

/// The row of `rows` (host `host`'s) a new Run adopts for the Worker named `name` of an Item
/// whose clone is `clone`: the newest live background row by that name under the clone
/// ([`adoptable_unstored`], `tail` that row's when it is [`told_by_tail`]), when its id and
/// sessionId may go on a command line.
#[must_use]
pub(crate) fn adopted(
    rows: &[AgentRow],
    name: &str,
    clone: &Path,
    host: &HostName,
    tail: Option<&TranscriptTail>,
) -> Option<AdoptedRow> {
    let row = adoptable_unstored(rows, name, clone, tail)?;
    let session_id = row.session_id.as_deref().filter(|id| is_claude_id(id))?;
    if !is_claude_id(&row.id) {
        return None;
    }
    // `adoptable_unstored` left no ended turn: a wait, or a turn going on.
    let state = if matches!(turn(Some(row)), Turn::WaitsOnUser(_)) {
        WorkerState::Blocked
    } else {
        WorkerState::Working
    };
    Some(AdoptedRow {
        id: row.id.clone(),
        session_id: session_id.to_owned(),
        host: host.clone(),
        state,
    })
}

/// Whether `text` may be a `claude` id or sessionId on a command line: `^[A-Za-z0-9_-]+$`,
/// and not led by `-`, which `claude` would read as a flag (the real ids are hex and UUIDs).
#[must_use]
pub(crate) fn is_claude_id(text: &str) -> bool {
    text.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::{Value, json};

    use super::{
        AgentRow, CLOCK_SKEW, ReconcileOn, Reconciled, Turn, UserWait, WaitingFor, adoptable,
        adoptable_unstored, adopted, ageless, followed, is_background, is_claude_id, parse_rows,
        reconcile, session_activity, started_since, tail_decides, told_by_tail, turn, turn_told,
        user_wait,
    };
    use crate::domain::host::HostName;
    use crate::domain::item::{Item, SessionActivity, Worker, WorkerState};
    use crate::domain::transcript::{PendingCall, TranscriptTail};

    const CLONE: &str = "/home/me/src/demo";

    /// A row in the words of the real tool: a live `--bg` row mid-turn in its worktree.
    fn row(id: &str, name: &str, fields: &Value) -> AgentRow {
        let mut value = json!({
            "id": id,
            "sessionId": format!("{id}-session"),
            "name": name,
            "cwd": format!("{CLONE}/.claude/worktrees/{name}"),
            "kind": "background",
            "startedAt": 1_793_530_000_000_u64,
            "pid": 4242,
            "status": "busy",
            "state": "working",
        });
        for (key, field) in fields.as_object().unwrap() {
            if field.is_null() {
                value.as_object_mut().unwrap().remove(key);
            } else {
                value[key] = field.clone();
            }
        }
        parse_rows(&Value::Array(vec![value]).to_string())
            .unwrap()
            .rows
            .remove(0)
    }

    #[test]
    fn the_rows_parse_the_recorded_words_and_an_unknown_field_is_ignored() {
        let json = r#"[
            {"cwd": "/home/me/src/demo/.claude/worktrees/gh-1", "id": "a1b2c3d4", "kind": "background",
             "name": "gh-1", "pid": 4242, "sessionId": "0f1e2d3c-1111-4a01-8a01-000000000001",
             "startedAt": 1793530000000, "state": "blocked", "status": "waiting",
             "waitingFor": "input needed", "somethingNew": {"x": 1}},
            {"cwd": "/home/me/src/demo", "id": "e5f6a7b8", "kind": "background", "name": "gh-2",
             "pid": null, "sessionId": "0f1e2d3c-2222-4a01-8a01-000000000002",
             "startedAt": 1793530001000, "state": "done", "status": null},
            {"cwd": "/home/me", "id": "c9d0e1f2", "name": "chat", "pid": 77,
             "sessionId": "0f1e2d3c-3333-4a01-8a01-000000000003", "startedAt": "odd", "status": "idle"}
        ]"#;
        let rows = parse_rows(json).unwrap().rows;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].waiting_for.as_deref(), Some("input needed"));
        assert_eq!(rows[0].started_at, Some(1_793_530_000_000));
        assert_eq!(rows[0].pid, Some(4242));
        assert_eq!(rows[1].status, None);
        assert_eq!(rows[1].state.as_deref(), Some("done"));
        assert_eq!(rows[2].kind, None);
        assert_eq!(rows[2].started_at, None, "a field of another type is none");
        assert!(parse_rows(r#"{"id": "a1", "sessionId": "s1"}"#).is_err());
        assert!(parse_rows("[1]").is_err(), "a row is an object");
    }

    #[test]
    fn a_background_row_without_its_session_id_yet_reads_with_none() {
        let read = parse_rows(r#"[{"id": "a1", "kind": "background", "name": "gh-1"}]"#).unwrap();
        assert_eq!(read.dropped, 0);
        assert_eq!(read.rows[0].session_id, None);
        let odd = parse_rows(r#"[{"id": "a1", "kind": "background", "sessionId": 7}]"#).unwrap();
        assert_eq!(
            odd.rows[0].session_id, None,
            "a sessionId of another type is none"
        );
    }

    #[test]
    fn a_background_row_without_a_string_id_is_dropped_and_the_others_read() {
        let read = parse_rows(
            r#"[{"id": 1, "sessionId": "s1", "kind": "background"},
                {"sessionId": "s2", "kind": "background"},
                {"id": "a3", "sessionId": "s3", "kind": "background", "name": "gh-3"}]"#,
        )
        .unwrap();
        assert_eq!(read.dropped, 2);
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.rows[0].id, "a3");
    }

    #[test]
    fn a_matching_row_without_its_session_id_is_not_yet_followed_reconciled_or_adopted() {
        let mut fresh = row("copy", "gh-1", &json!({"startedAt": 2_000}));
        fresh.session_id = None;
        let rows = vec![fresh];
        let host = HostName::new("local").unwrap();
        assert!(followed(&rows, None, Some("copy-session")).is_none());
        assert_eq!(
            followed(&rows, Some("copy"), None).map(|row| row.id.as_str()),
            Some("copy"),
            "by its id it is the row"
        );
        assert_eq!(
            reconcile(
                &working_on("old"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Kept
        );
        assert_eq!(adopted(&rows, "gh-1", Path::new(CLONE), &host, None), None);
    }

    #[test]
    fn an_interactive_row_without_an_id_is_dropped_and_the_list_still_reads() {
        // claude 2.1.318: an interactive session's row has no `id` (the 2A real try).
        let json = r#"[
            {"pid": 3907, "cwd": "/home/me/src/demo", "kind": "interactive",
             "startedAt": 1793776994883, "sessionId": "0f1e2d3c-4444-4a01-8a01-000000000004",
             "name": "demo-17", "status": "busy"},
            {"cwd": "/home/me/src/demo", "id": "e5f6a7b8", "kind": "background", "name": "gh-2",
             "sessionId": "0f1e2d3c-2222-4a01-8a01-000000000002", "state": "working",
             "status": null}
        ]"#;
        let rows = parse_rows(json).unwrap().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "e5f6a7b8");
    }

    /// Issue #102: only a session mid-turn (or right after its start) runs an agent; a live
    /// session whose turn ended or was cut (a usage limit), one that waits on the user and a
    /// gone one run none.
    #[test]
    fn a_session_is_busy_only_mid_turn() {
        let busy = |fields: &Value| session_activity(Some(&row("a1", "gh-1", fields)));
        assert_eq!(busy(&json!({})), SessionActivity::Busy, "busy/working");
        assert_eq!(
            busy(&json!({"pid": null, "status": null, "cwd": CLONE})),
            SessionActivity::Busy,
            "just started"
        );
        assert_eq!(
            busy(&json!({"status": "idle"})),
            SessionActivity::Idle,
            "idle/working: booting, or its turn ended (stopped at the usage limit)"
        );
        assert_eq!(
            busy(&json!({"status": "waiting", "state": "blocked", "waitingFor": "input needed"})),
            SessionActivity::Idle
        );
        assert_eq!(
            busy(&json!({"status": "idle", "state": "done"})),
            SessionActivity::Idle
        );
        assert_eq!(session_activity(None), SessionActivity::Idle, "gone");
    }

    #[test]
    fn turn_ended_for_idle_stopped_and_gone_rows() {
        let ended = row("a1", "gh-1", &json!({"status": "idle", "state": "done"}));
        let stopped_done = row(
            "a1",
            "gh-1",
            &json!({"pid": null, "status": null, "state": "done"}),
        );
        let stopped_mid_turn = row(
            "a1",
            "gh-1",
            &json!({"pid": null, "status": null, "state": "stopped"}),
        );
        assert_eq!(turn(None), Turn::Ended);
        assert_eq!(turn(Some(&ended)), Turn::Ended);
        assert_eq!(turn(Some(&stopped_done)), Turn::Ended);
        assert_eq!(turn(Some(&stopped_mid_turn)), Turn::Ended);
        let stopped_on_a_held_call = row(
            "a1",
            "gh-1",
            &json!({"pid": null, "status": null, "state": "blocked"}),
        );
        assert_eq!(turn(Some(&stopped_on_a_held_call)), Turn::Ended);
        assert!(!stopped_on_a_held_call.is_live());
        assert!(!stopped_done.is_live());
        assert!(!stopped_mid_turn.is_live());
    }

    #[test]
    fn turn_reads_the_state_first_so_a_starting_or_booting_row_works() {
        let just_started = row(
            "a1",
            "gh-1",
            &json!({"pid": null, "status": null, "state": "working", "cwd": CLONE}),
        );
        let booting = row("a1", "gh-1", &json!({"status": "idle", "state": "working"}));
        let mid_turn = row("a1", "gh-1", &json!({"status": "busy", "state": "working"}));
        let waiting_while_working = row(
            "a1",
            "gh-1",
            &json!({"status": "waiting", "state": "working", "waitingFor": "input needed"}),
        );
        assert!(just_started.is_live(), "no pid and no status yet, but live");
        assert_eq!(turn(Some(&just_started)), Turn::Working);
        assert!(booting.is_live());
        assert_eq!(
            turn(Some(&booting)),
            Turn::Settled,
            "idle while booting, or after an end (2B try): the tail decides"
        );
        assert_eq!(turn(Some(&mid_turn)), Turn::Working);
        assert_eq!(
            turn(Some(&waiting_while_working)),
            Turn::WaitsOnUser(Some(super::WaitingFor::InputNeeded))
        );
        for state in ["done", "stopped"] {
            let waiting_but_over = row("a1", "gh-1", &json!({"status": "waiting", "state": state}));
            assert_eq!(
                turn(Some(&waiting_but_over)),
                Turn::Ended,
                "{state} ends the turn"
            );
        }
    }

    #[test]
    fn waiting_rows_name_what_they_wait_for() {
        let held = row(
            "a1",
            "gh-1",
            &json!({"status": "waiting", "state": "blocked", "waitingFor": "input needed"}),
        );
        let prompt = row(
            "a1",
            "gh-1",
            &json!({"status": "waiting", "state": "blocked", "waitingFor": "permission prompt"}),
        );
        let other = row(
            "a1",
            "gh-1",
            &json!({"status": "waiting", "waitingFor": "a review"}),
        );
        let mac = row("a1", "gh-1", &json!({"status": "idle", "state": "blocked"}));
        assert_eq!(
            turn(Some(&held)),
            Turn::WaitsOnUser(Some(WaitingFor::InputNeeded))
        );
        assert_eq!(
            turn(Some(&prompt)),
            Turn::WaitsOnUser(Some(WaitingFor::PermissionPrompt))
        );
        assert_eq!(
            turn(Some(&other)),
            Turn::WaitsOnUser(Some(WaitingFor::Other("a review".to_owned())))
        );
        assert_eq!(
            turn(Some(&mac)),
            Turn::WaitsOnUser(None),
            "blocked and idle waits"
        );
        // The pending call decides, not the word.
        assert_eq!(user_wait(Some("Bash")), UserWait::Permission);
        assert_eq!(user_wait(Some("Write")), UserWait::Permission);
        assert_eq!(user_wait(Some("AskUserQuestion")), UserWait::Input);
        assert_eq!(user_wait(Some(" ")), UserWait::Input);
        assert_eq!(user_wait(None), UserWait::Input);
    }

    #[test]
    fn adoption_matches_by_name_and_cwd_under_the_clone_newest_first() {
        let rows = vec![
            row("old", "gh-1", &json!({"startedAt": 1_000, "pid": 1})),
            row(
                "stopped",
                "gh-1",
                &json!({"startedAt": 9_000, "pid": null, "status": null, "state": "done", "cwd": CLONE}),
            ),
            row(
                "new",
                "gh-1",
                &json!({"startedAt": 5_000, "pid": null, "status": null, "cwd": CLONE}),
            ),
            row("other", "gh-2", &json!({"startedAt": 8_000})),
            row(
                "elsewhere",
                "gh-1",
                &json!({"startedAt": 8_000, "cwd": "/home/me/src/demo-2"}),
            ),
        ];
        let clone = Path::new(CLONE);
        assert!(adoptable(&rows, "gh-3", clone, None).is_none());
        assert!(
            adoptable(&rows[4..], "gh-1", clone, None).is_none(),
            "demo-2 is not under demo: components, not text"
        );
        // Adoption: a live row whose id is not the stored one.
        assert_eq!(adoptable(&rows, "gh-1", clone, None).unwrap().id, "new");
        assert_eq!(
            adoptable(&rows, "gh-1", clone, Some("new")).unwrap().id,
            "old"
        );
        assert!(
            adoptable(&rows[1..3], "gh-1", clone, Some("new")).is_none(),
            "never a stopped row"
        );
        // Following: by the stored id, else the sessionId.
        assert_eq!(followed(&rows, Some("other"), None).unwrap().id, "other");
        assert_eq!(
            followed(&rows, Some("gone"), Some("old-session"))
                .unwrap()
                .id,
            "old"
        );
        assert!(followed(&rows, Some("gone"), None).is_none());
    }

    #[test]
    fn an_interactive_row_is_never_a_worker() {
        let interactive = row("a1", "gh-1", &json!({"kind": null, "state": null}));
        let other_kind = row("a2", "gh-1", &json!({"kind": "interactive"}));
        let rows = vec![interactive, other_kind];
        assert!(!is_background(&rows[0]));
        assert!(!is_background(&rows[1]));
        assert!(adoptable(&rows, "gh-1", Path::new(CLONE), None).is_none());
    }

    /// acme/demo#1 with a live Worker whose stored row is `stored`.
    fn working_on(stored: &str) -> Item {
        let mut item = crate::domain::carry::examples::item("acme/demo", 1, "todo");
        item.worker = Some(Worker {
            state: WorkerState::Working,
            port: None,
            id: Some(stored.to_owned()),
            session_id: Some(format!("{stored}-session")),
            host: None,
            last_result: None,
            resumed: false,
            delivered: false,
            role: None,
            pending: None,
            held: false,
            blocked_after_deny: false,
            conflict: None,
            last_message: None,
            escalated: false,
            granted: false,
            window_held: false,
            try_began: None,
            pr_text: None,
            fix_turn: None,
            resume_turn: None,
            answers_at_qa: false,
            start_unconfirmed: false,
        });
        item
    }

    #[test]
    fn a_live_row_whose_turn_ended_is_not_adopted_by_an_item_without_an_id() {
        let ended = vec![row(
            "old",
            "gh-1",
            &json!({"status": "idle", "state": "done", "cwd": CLONE}),
        )];
        let host = HostName::new("local").unwrap();
        assert!(
            adoptable(&ended, "gh-1", Path::new(CLONE), None).is_some(),
            "live"
        );
        assert_eq!(
            adoptable_unstored(&ended, "gh-1", Path::new(CLONE), None),
            None
        );
        assert_eq!(adopted(&ended, "gh-1", Path::new(CLONE), &host, None), None);
        let waiting = vec![row(
            "w",
            "gh-1",
            &json!({"status": "waiting", "state": "blocked", "waitingFor": "input needed"}),
        )];
        assert!(adoptable_unstored(&waiting, "gh-1", Path::new(CLONE), None).is_some());
        let working = vec![row("n", "gh-1", &json!({}))];
        assert!(adoptable_unstored(&working, "gh-1", Path::new(CLONE), None).is_some());
    }

    fn tail(pending: Option<&str>) -> TranscriptTail {
        TranscriptTail {
            found: true,
            last_text: Some("PR: https://github.com/acme/demo/pull/9".to_owned()),
            ended: pending.is_none(),
            pending: pending.map(|tool| PendingCall {
                tool: tool.to_owned(),
                input: json!({}),
                cwd: None,
            }),
            ..TranscriptTail::default()
        }
    }

    #[test]
    fn the_tail_tells_a_wordless_wait_and_a_settled_row_and_the_caller_says_what_unread_means() {
        let wordless = row("a1", "gh-1", &json!({"status": "idle", "state": "blocked"}));
        let settled = row("a1", "gh-1", &json!({"status": "idle", "state": "working"}));
        let waits = Turn::WaitsOnUser(None);
        let held = tail(Some("Bash"));
        let ended = tail(None);
        let not_found = TranscriptTail {
            found: false,
            ..tail(None)
        };
        let mid_turn = TranscriptTail {
            ended: false,
            ..tail(None)
        };
        for (unread_ended, unread) in [(true, Turn::Ended), (false, waits.clone())] {
            let told = |tail| turn_told(Some(&wordless), tail, unread_ended);
            assert_eq!(told(None), unread);
            assert_eq!(told(Some(&not_found)), unread);
            assert_eq!(told(Some(&held)), waits);
            assert_eq!(told(Some(&ended)), Turn::Ended);
            let told = |tail| turn_told(Some(&settled), tail, unread_ended);
            assert_eq!(told(None), Turn::Settled);
            assert_eq!(told(Some(&not_found)), Turn::Settled);
            assert_eq!(told(Some(&mid_turn)), Turn::Settled);
            assert_eq!(told(Some(&ended)), Turn::Ended);
        }
    }

    /// claude 2.1.318 also left an ended turn `working`/`idle` (the 2B try), as a booting
    /// session shows: the tail decides, and a tail not read is a booting one's.
    #[test]
    fn a_working_idle_row_is_adopted_unless_its_tail_ended() {
        let settled = vec![row(
            "s",
            "gh-1",
            &json!({"status": "idle", "state": "working"}),
        )];
        let clone = Path::new(CLONE);
        let host = HostName::new("local").unwrap();
        assert!(tail_decides(&settled[0]));
        assert!(!told_by_tail(&settled[0]));
        assert_eq!(
            adoptable_unstored(&settled, "gh-1", clone, Some(&tail(None))),
            None,
            "an ended tail: finished work"
        );
        let booting = TranscriptTail {
            found: true,
            ..TranscriptTail::default()
        };
        for tail in [None, Some(&booting), Some(&TranscriptTail::default())] {
            assert_eq!(
                adopted(&settled, "gh-1", clone, &host, tail).map(|row| row.state),
                Some(WorkerState::Working),
                "{tail:?}: booting"
            );
        }
        assert!(!tail_decides(&row(
            "b",
            "gh-1",
            &json!({"status": "busy", "state": "working"})
        )));
    }

    /// claude 2.1.318 shows an ended turn `blocked`/`idle` with no word, as the Mac showed a
    /// held call: only the tail's pending call tells them apart.
    #[test]
    fn a_wordless_blocked_row_is_told_by_its_tail() {
        let quiet = vec![row(
            "q",
            "gh-1",
            &json!({"status": "idle", "state": "blocked"}),
        )];
        let clone = Path::new(CLONE);
        let host = HostName::new("local").unwrap();
        assert!(told_by_tail(&quiet[0]));
        let ended = tail(None);
        assert_eq!(
            adoptable_unstored(&quiet, "gh-1", clone, Some(&ended)),
            None,
            "no pending call: an ended turn"
        );
        assert_eq!(adopted(&quiet, "gh-1", clone, &host, Some(&ended)), None);
        assert_eq!(
            adoptable_unstored(&quiet, "gh-1", clone, None),
            None,
            "an unread tail adopts nothing"
        );
        let unfound = TranscriptTail::default();
        assert_eq!(adopted(&quiet, "gh-1", clone, &host, Some(&unfound)), None);
        let held = tail(Some("Bash"));
        assert!(adoptable_unstored(&quiet, "gh-1", clone, Some(&held)).is_some());
        assert_eq!(
            adopted(&quiet, "gh-1", clone, &host, Some(&held)).map(|row| row.state),
            Some(WorkerState::Blocked),
            "a held call waits on the user"
        );
        let worded = row(
            "w",
            "gh-1",
            &json!({"status": "waiting", "state": "blocked", "waitingFor": "input needed"}),
        );
        assert!(!told_by_tail(&worded));
        assert!(!told_by_tail(&row("n", "gh-1", &json!({}))));
    }

    #[test]
    fn a_live_row_with_the_name_and_cwd_and_another_id_is_adopted() {
        let rows = vec![
            row(
                "old",
                "gh-1",
                &json!({"startedAt": 1_000, "pid": null, "status": null, "state": "done", "cwd": CLONE}),
            ),
            row("copy", "gh-1", &json!({"startedAt": 2_000})),
        ];
        assert_eq!(
            reconcile(
                &working_on("old"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Adopt {
                id: "copy".to_owned(),
                session_id: "copy-session".to_owned()
            }
        );
    }

    /// Ruling 2C-P7: the cause Agent's reconcile matches its own name, `gh-1-cause`, never
    /// the Item's Worker's row `gh-1` under the same clone, newer though it is.
    #[test]
    fn the_reconcile_adopts_the_cause_row_not_the_items() {
        let rows = vec![
            row(
                "old",
                "gh-1-cause",
                &json!({"startedAt": 1_000, "pid": null, "status": null, "state": "done", "cwd": CLONE}),
            ),
            row("cause-copy", "gh-1-cause", &json!({"startedAt": 2_000})),
            row("worker", "gh-1", &json!({"startedAt": 3_000})),
        ];
        let mut cause = working_on("old");
        cause.worker.as_mut().unwrap().role = Some(crate::domain::worker::Role::Cause);

        assert_eq!(
            reconcile(&cause, &rows, Path::new(CLONE), ReconcileOn::FirstConnect),
            Reconciled::Adopt {
                id: "cause-copy".to_owned(),
                session_id: "cause-copy-session".to_owned()
            }
        );
        assert_eq!(
            reconcile(
                &working_on("old"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Adopt {
                id: "worker".to_owned(),
                session_id: "worker-session".to_owned()
            },
            "the Item's own Worker matches gh-1"
        );
    }

    #[test]
    fn the_stored_live_row_is_kept() {
        let rows = vec![
            row("older", "gh-1", &json!({"startedAt": 1_000})),
            row("stored", "gh-1", &json!({"startedAt": 2_000})),
        ];
        assert_eq!(
            reconcile(
                &working_on("stored"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Kept
        );
    }

    #[test]
    fn a_stored_stopped_row_with_no_newer_live_one_is_kept() {
        let stopped = json!({"startedAt": 2_000, "pid": null, "status": null, "state": "stopped", "cwd": CLONE});
        let rows = vec![
            row("stored", "gh-1", &stopped),
            // A live one that started before the stored row is no newer row.
            row("older", "gh-1", &json!({"startedAt": 1_000})),
        ];
        assert_eq!(
            reconcile(
                &working_on("stored"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Kept
        );
        assert_eq!(
            reconcile(
                &working_on("stored"),
                &rows[..1],
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Kept
        );
    }

    #[test]
    fn a_gone_row_is_kept_and_its_turn_has_ended() {
        let rows = vec![row("someone-else", "gh-2", &json!({}))];
        assert_eq!(
            reconcile(
                &working_on("gone"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Kept
        );
        assert_eq!(
            turn(followed(&rows, Some("gone"), Some("gone-session"))),
            Turn::Ended
        );
    }

    #[test]
    fn a_row_under_another_clone_is_not_this_items() {
        let rows = vec![
            row(
                "elsewhere",
                "gh-1",
                &json!({"startedAt": 5_000, "cwd": "/home/me/src/other/.claude/worktrees/gh-1"}),
            ),
            row(
                "demo-2",
                "gh-1",
                &json!({"startedAt": 6_000, "cwd": "/home/me/src/demo-2/.claude/worktrees/gh-1"}),
            ),
            row(
                "interactive",
                "gh-1",
                &json!({"startedAt": 7_000, "kind": null}),
            ),
        ];
        assert_eq!(
            reconcile(
                &working_on("stored"),
                &rows,
                Path::new(CLONE),
                ReconcileOn::FirstConnect
            ),
            Reconciled::Kept,
            "another clone's gh-1 (same number, another repository), and no interactive row"
        );
    }

    #[test]
    fn a_claude_id_is_letters_digits_dash_and_underscore_never_led_by_a_dash() {
        assert!(is_claude_id("a1b2-c3_D4"));
        assert!(is_claude_id("0f1e2d3c-1111-4a01-8a01-000000000001"));
        for bad in ["", "-", "--all", "-a1", "a b", "a;b", "a/b", "ä", "a\n"] {
            assert!(!is_claude_id(bad), "{bad:?}");
        }
    }

    /// Fix round 2: a start of a Run adopts no row that started before the Run began, nor a
    /// row with no `startedAt`; a Run with no `beganAt` keeps every row.
    #[test]
    fn a_start_keeps_only_the_rows_of_its_own_run() {
        let rows = vec![
            row("before1", "gh-1", &json!({"startedAt": 1_000})),
            row("at1", "gh-1", &json!({"startedAt": 2_000})),
            row("after1", "gh-1", &json!({"startedAt": 3_000})),
            row("ageless1", "gh-1", &json!({"startedAt": null})),
        ];
        let ids = |kept: Vec<AgentRow>| kept.into_iter().map(|row| row.id).collect::<Vec<_>>();

        assert_eq!(
            ids(started_since(&rows, Some(2_000 + CLOCK_SKEW))),
            ["at1", "after1"]
        );
        assert_eq!(ids(started_since(&rows, None)).len(), 4);
    }

    /// Fix round 3: a host clock up to [`CLOCK_SKEW`] behind the engine's hides no row of
    /// the Run; a row one millisecond older than that margin is left out.
    #[test]
    fn a_host_clock_behind_by_the_margin_hides_no_row_of_the_run() {
        let since = 1_793_534_400_000_u64;
        let rows = vec![
            row("edge1", "gh-1", &json!({"startedAt": since - CLOCK_SKEW})),
            row(
                "past1",
                "gh-1",
                &json!({"startedAt": since - CLOCK_SKEW - 1}),
            ),
        ];
        let kept: Vec<String> = started_since(&rows, Some(since))
            .into_iter()
            .map(|row| row.id)
            .collect();

        assert_eq!(kept, ["edge1"]);
    }

    /// Fix round 3: the live row of a Worker's name under the clone with no `startedAt`, not
    /// the stored one: what an orphan start fails on rather than run a second `--bg`.
    #[test]
    fn an_ageless_row_is_found_by_name_never_the_stored_one() {
        let rows = vec![
            row("timed1", "gh-1", &json!({})),
            row("stored1", "gh-1", &json!({"startedAt": null})),
            row("other1", "gh-2", &json!({"startedAt": null})),
            row(
                "gone1",
                "gh-1",
                &json!({"startedAt": null, "status": null, "state": "done"}),
            ),
        ];
        let clone = Path::new(CLONE);

        assert_eq!(ageless(&rows, "gh-1", clone, Some("stored1")), None);
        assert_eq!(
            ageless(&rows, "gh-1", clone, None).map(|row| row.id.as_str()),
            Some("stored1")
        );
    }
}
