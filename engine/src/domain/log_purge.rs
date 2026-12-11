//! The purge of the agents' session logs (spec §5.6 "Clean up": the session log is kept for 14
//! days; plan P1 Task 16b; fact F13: `claude rm` removes a session's row and worktree and keeps
//! its transcript, `<config>/projects/<slug of cwd>/<session id>.jsonl`).
//!
//! Pure. The record ([`SessionLogs`], `HudState.sessionLogs`, engine-only) holds, per Item and
//! Worker or Agent name, what Jarvis made for it: each session that landed, and each job id (a
//! start, a resume copy, a relay copy: user-flow P2 Task 10), whose rows the clean up stops and
//! removes (`clean_up::session_ids`); since schema 12 (bounded resources, Task 2) also when the
//! record was made (`made_at`), its keep (`kept_at`), the Item's own branch and each helper
//! stage folder (`stages`: the plan's, the QA run's, the design check's and, final review I6,
//! each inbox doc's attachment folder a start or resume stages). [`made_by`] writes a name
//! before the thing it names is made: it runs
//! last in `rules::held_out`, so a [`Work`] that starts, resumes or pins a worktree, or stages a
//! folder, makes or refreshes the record in the commit that hands the work out (never for work a
//! pause, the usage hold or an Ask me card holds: that is named when it leaves them), and a
//! start that fails still leaves its name for the clean up and the sweep. [`noted`] keeps the
//! rest at each commit: a session that landed is added, and the commit's
//! [`clean_up::cleaned_up`] line of that same name starts the clock (the clean up's outcome
//! also closes the record by itself, [`closed`], so one whose Item left is closed too; a
//! session that lands after
//! it, or a new start, stops the clock: the
//! worktree lives again). The card's Keep writes a [`clean_up::kept`] line, which sets
//! `kept_at` and starts no clock. Each record has its own clock (Ruling R41): an Agent's logs
//! (`gh-<n>-plan`, `-cause`, `-design`) are purged 14 days after its own worktree's clean up,
//! never on the Item's Worker's line, so no log goes while its worktree is kept. The clean up
//! after the merge names each of them (P1 Task 16, `clean_up::others_of` reads this record), so
//! each gets its clock there. A kept worktree (the card's Keep) writes no such line, so it
//! purges nothing.
//!
//! When a record goes: only when its purge lands ([`purged`]). A record is the only name of what
//! Jarvis made, so one whose clean up never landed stays after its Item left the state (the
//! sweep names it as a leftover, never drops it), and one whose clock runs outlives its Item
//! and any Run until its purge lands. Before schema 12 a record whose clock never started went
//! with its Item.
//!
//! [`due`] is the Board commit's check (a new Run's, and a resumed Run's after a restart):
//! [`LOG_DAYS`] after the line, one [`Work::PurgeLog`] per record; under the write guard the
//! line [`would_purge`] once per Run and nothing sent, the record kept for a Run without the
//! guard. [`purged`] takes what came of it: the line [`purged_line`] (or [`found_none`] when the
//! host held none of the sessions' logs) and the record gone, or the line [`could_not`] once per
//! Run and the record kept for the next Board commit. The domain does not log: the Run logs each
//! purge it is handed and each result (`work::purge_logs`). The helper
//! deletes, in the worktree's slug folder, only each named session's file and its own folder
//! (`helper::transcript`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::HudState;
use super::agents::is_claude_id;
use super::clean_up;
use super::guard::WOULD;
use super::host::HostName;
use super::ids::{InboxId, ItemId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::item::Item;
use super::rules::{Patch, Work};
use super::worker::{self, Role, StartKind, WorkerName};
use super::{design_check, planner, qa_run};

/// How many days a session's log is kept after its worktree's clean up.
pub const LOG_DAYS: u64 = 14;

/// A day in milliseconds.
const DAY_MILLIS: u64 = 24 * 60 * 60 * 1000;

/// The lead of [`purged_line`].
const PURGED: &str = "purged the session logs of ";

/// The lead of [`found_none`].
const FOUND_NONE: &str = "found no session logs of ";

/// The lead of [`could_not`].
const COULD_NOT: &str = "could not purge the session logs of ";

/// The lead of [`would_purge`].
const WOULD_PURGE: &str = "would purge the session logs of ";

/// The sessions one Worker or Agent of an Item had, and when its worktree was cleaned up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionLogs {
    /// The Item.
    pub item: ItemId,
    /// Its repository: the clone's host holds the logs.
    pub repo: RepoName,
    /// The Worker's or Agent's name, which names its worktree (the sessions' folder).
    pub name: String,
    /// Each session's id, in the order they landed.
    pub sessions: Vec<String>,
    /// Each job id its starts, resume copies and relay copies got, in the order they landed
    /// (user-flow P2 Task 10): the clean up stops and removes each (`claude stop`, `claude
    /// rm`), so no row of it stays in `claude agents`. A stored record from before has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// The key (epoch ms) of its [`clean_up::cleaned_up`] line; none before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaned_at: Option<u64>,
    /// The machine its sessions ran on (`Item::machine` when one landed, P3 Task 7): the purge
    /// runs there. A stored record from before has none: the first machine with the clone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<HostName>,
    /// The time (epoch ms) of the commit that first named the record: a Work that starts,
    /// resumes or pins the worktree, a Work that stages a folder, or a session that lands. A
    /// stored record from before schema 12 has none. The sweep reads it as the record's age.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_at: Option<u64>,
    /// The key (epoch ms) of its [`clean_up::kept`] line, the card's Keep; none before it. It
    /// never starts the purge clock ([`SessionLogs::cleaned_at`] does), so a kept worktree's
    /// logs stay. A new start or session in the worktree clears it: the worktree runs again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_at: Option<u64>,
    /// The Item's own branch (issue #89, `Item.branch`) when the worktree is on it and it is not
    /// `worktree-<name>`: the clean up removes this branch, so the record names it. None when
    /// the branch is `worktree-<name>`, which is derived from `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The helper stage folders made for this Item's worktree, in the order they were made
    /// (`qa-run-<item>-<ms>`, `plan-<item>`, `design-<item>`, `design-<item>-shots-<head12>`):
    /// the clean up removes each, so the record names it before the folder is made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<String>,
}

/// The line of a purge that ran: "purged the session logs of <name>".
#[must_use]
pub fn purged_line(name: &WorkerName) -> String {
    format!("{PURGED}{name}")
}

/// The line of a purge that found none of the sessions' logs: "found no session logs of <name>".
#[must_use]
pub fn found_none(name: &WorkerName) -> String {
    format!("{FOUND_NONE}{name}")
}

/// The line of a purge that did not run: "could not purge the session logs of <name>: <reason>".
#[must_use]
pub fn could_not(name: &WorkerName, reason: &str) -> String {
    format!("{COULD_NOT}{name}: {reason}")
}

/// The line of a purge the write guard held: "would purge the session logs of <name>".
#[must_use]
pub fn would_purge(name: &WorkerName) -> String {
    debug_assert!(WOULD_PURGE.starts_with(WOULD));
    format!("{WOULD_PURGE}{name}")
}

/// Keeps `next.session_logs`, the record of what Jarvis makes, on the commit `next` of `before`,
/// for what landed: each session that landed on an Item's Worker (its `sessionId` new or
/// changed) is added under the Worker's name, and stops that record's clock; so is each job id
/// that landed (its `id` new or changed: a start, a resume copy, a relay copy, an adopted row),
/// into the record's `ids`. Each new [`clean_up::cleaned_up`] line starts the clock of its
/// name's record (with the Item's Worker's session, when the record had not seen it land: a
/// store from before the record), and each new [`clean_up::kept`] line sets its `kept_at`.
/// `now` is the commit's time: the `made_at` of a record this call makes.
///
/// What Jarvis is about to make is [`made_by`]'s: the work that leaves the routers.
///
/// No record goes here: the record is the only name of a leftover, so only its purge
/// ([`purged`]) drops it, whether its Item is still in the state or not.
pub(crate) fn noted(before: &HudState, next: &mut HudState, now: &Timestamp) {
    let now_ms = u64::try_from(now.epoch_millis()).unwrap_or_default();
    let mut logs = std::mem::take(&mut next.session_logs);
    for (id, item) in &next.items {
        let was = before.items.get(id);
        if let Some((name, session)) = session_of(item)
            && was.and_then(session_of).map(|(_, before)| before) != Some(session)
        {
            note(
                &mut logs,
                (id, item),
                &name,
                Landed::Session(session),
                now_ms,
            );
        }
        if let Some(job) = job_of(item)
            && was.and_then(job_of).as_ref() != Some(&job)
        {
            note(&mut logs, (id, item), &job.0, Landed::Job(job.1), now_ms);
        }
        let new_lines = item
            .history
            .iter()
            .filter(|(key, _)| !was.is_some_and(|was| was.history.contains_key(key)));
        for (key, line) in new_lines {
            if let Some((name, session)) = session_of(item)
                && *line == clean_up::cleaned_up(&name)
            {
                note(
                    &mut logs,
                    (id, item),
                    &name,
                    Landed::Session(session),
                    now_ms,
                );
            }
            for record in logs.iter_mut().filter(|record| record.item == *id) {
                let Some(name) = WorkerName::new(record.name.as_str()) else {
                    continue;
                };
                if *line == clean_up::cleaned_up(&name) {
                    record.cleaned_at = Some(*key);
                } else if *line == clean_up::kept(&name) {
                    record.kept_at = Some(*key);
                }
            }
        }
    }
    next.session_logs = logs;
}

/// `state` with the record of Item `id`'s worktree `name` closed: its clean up removed it, and
/// its clock starts at `at` (the key of its [`clean_up::cleaned_up`] line, or the time the
/// removal landed when the Item left the state). The clean up's outcome closes it by itself
/// (bounded resources, Ruling R6), so a record whose Item is gone is closed too; [`noted`] then
/// finds the same key on the line.
pub(crate) fn closed(state: &mut HudState, id: &ItemId, name: &WorkerName, at: u64) {
    if let Some(record) = state
        .session_logs
        .iter_mut()
        .find(|record| record.item == *id && record.name == name.as_str())
    {
        record.cleaned_at = Some(at);
    }
}

/// `patch` with the record of what its work makes, before the work runs: each [`Work`] of
/// `patch` that starts, resumes or pins a worktree makes or refreshes the record of its
/// `(Item, name)`, and each that stages a folder adds the folder to that record's `stages`
/// ([`made`]). It runs last in `rules::held_out`, the one chain every commit's work passes, so
/// only the work that goes out is named: a start the pause, the usage hold or an Ask me card
/// holds is named when it leaves them. The commit is written before the work runs, so a start
/// that fails, or a restart that cuts it off, still leaves its name. `state` is the state the
/// commit is made on, the one `patch` leaves when it holds none; `inbox` is the inbox as the
/// commit leaves it (`rules::held_out` passes `patch`'s docs over it), the one the start reads
/// once the commit lands, so an answer the commit takes is a taken answer (residual I6).
pub(crate) fn made_by(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    patch: &mut Patch,
    now: &Timestamp,
) {
    if patch.work.is_empty() {
        return;
    }
    let now_ms = u64::try_from(now.epoch_millis()).unwrap_or_default();
    let after = patch.state.as_ref().unwrap_or(state);
    let mut logs = after.session_logs.clone();
    for work in &patch.work {
        made(&mut logs, (after, inbox), work, now_ms);
    }
    if logs != after.session_logs {
        let mut next = after.clone();
        next.session_logs = logs;
        patch.state = Some(next);
    }
}

/// What `work` makes on a host, as the record names it: the worktree of the Worker or Agent it
/// starts, resumes or pins (a [`Work::Dispatch`], also the planner's pin of its worktree; a
/// [`Work::Resume`] or [`Work::Relay`] of the Item's Worker; a [`Work::Stop`]'s `then`; a
/// review item's deep review, [`Work::DeepReview`], by its `worker`), and each helper stage
/// folder it makes.
///
/// A worktree's name is the one the Item's Worker has in `state` (a resume, a relay) or the
/// start's own role (a start), as [`session_of`] names it. A stage folder is attached to the
/// worktree of the Worker or Agent that reads it: the plan's folder, the QA run's folder and the
/// design check's folders to the Item's Worker, the design copies of a design Agent's start to
/// that Agent. An inbox doc's attachment folder (`<inbox id>`, final review I6, Ruling R23) to
/// the Worker or Agent whose start or resume stages it: each answer and message doc with
/// attachments a start carries (`worker::start_facts`), and each such doc a resume delivers.
/// So the clean up of that record unstages it on the Item's machine, and the sweep names it.
fn made(
    logs: &mut Vec<SessionLogs>,
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    work: &Work,
    now_ms: u64,
) {
    match work {
        Work::Dispatch {
            item, kind, port, ..
        } => {
            let Some(found) = state.items.get(item) else {
                return;
            };
            let role = kind.role();
            // The plan is staged for a Worker's start on an approved plan (`planner::start_plan`
            // judges the same, with the flow's rule for when a plan is made at all).
            let plan_taken = matches!(kind, StartKind::First | StartKind::Escalation { .. })
                && found.pr.is_none()
                && found.cherry_pick_of.is_none()
                && planner::approved_plan(found).is_some();
            let Some(record) = record_of(logs, (item, found), role, now_ms) else {
                return;
            };
            // A start makes its worktree again: no clean up or keep stands.
            record.cleaned_at = None;
            record.kept_at = None;
            if role == Some(Role::Design) {
                stage(record, design_check::copies_folder(item));
            }
            if plan_taken {
                stage(record, planner::plan_folder(item));
            }
            if let Some(facts) = worker::start_facts(state, inbox, item, *port, kind) {
                for doc in facts.attachment_docs() {
                    stage(record, doc.as_str().to_owned());
                }
            }
        }
        Work::Resume { item, docs, .. } => {
            let Some(found) = state.items.get(item) else {
                return;
            };
            if let Some(worker) = &found.worker
                && let Some(record) = record_of(logs, (item, found), worker.role, now_ms)
            {
                let staged = docs.iter().filter(|doc| {
                    inbox
                        .get(*doc)
                        .is_some_and(|doc| !doc.attachments().is_empty())
                });
                for doc in staged {
                    stage(record, doc.as_str().to_owned());
                }
            }
        }
        Work::Relay { item, .. } => {
            let Some(found) = state.items.get(item) else {
                return;
            };
            if let Some(worker) = &found.worker {
                record_of(logs, (item, found), worker.role, now_ms);
            }
        }
        Work::Stop {
            then: Some(then), ..
        } => made(logs, (state, inbox), then, now_ms),
        Work::RunQa { item, at, .. } => {
            if let Some(found) = state.items.get(item)
                && let Some(record) = record_of(logs, (item, found), None, now_ms)
            {
                stage(record, qa_run::run_folder(item, at));
            }
        }
        Work::DeepReview { item, worker, .. } => {
            if let Some(found) = state.items.get(item)
                && let Some(record) = record_named(logs, (item, found), worker, now_ms)
            {
                // A new press makes the worktree again: no clean up or keep stands.
                record.cleaned_at = None;
                record.kept_at = None;
            }
        }
        Work::DesignCheck { item, head, .. } => {
            if let Some(found) = state.items.get(item)
                && let Some(record) = record_of(logs, (item, found), None, now_ms)
            {
                stage(record, design_check::copies_folder(item));
                stage(record, design_check::shots_folder(item, head));
            }
        }
        _ => {}
    }
}

/// `folder` in `record`'s `stages`, once.
fn stage(record: &mut SessionLogs, folder: String) {
    if !record.stages.contains(&folder) {
        record.stages.push(folder);
    }
}

/// The record of Item `id`'s worktree of `role` (none: the Item's own Worker), made at `now_ms`
/// when the state has none, and refreshed: the machine the Item's Worker runs on and the
/// Item's own branch ([`clean_up::branch_of`], kept only when it is not `worktree-<name>`).
/// None when no name fits the Item or its repository is no `owner/name`.
fn record_of<'a>(
    logs: &'a mut Vec<SessionLogs>,
    (id, item): (&ItemId, &Item),
    role: Option<Role>,
    now_ms: u64,
) -> Option<&'a mut SessionLogs> {
    let name = WorkerName::of_item_as(item, role)?;
    record_named(logs, (id, item), &name, now_ms)
}

/// [`record_of`] of the worktree `name`.
fn record_named<'a>(
    logs: &'a mut Vec<SessionLogs>,
    (id, item): (&ItemId, &Item),
    name: &WorkerName,
    now_ms: u64,
) -> Option<&'a mut SessionLogs> {
    let at = logs
        .iter()
        .position(|record| record.item == *id && record.name == name.as_str());
    let at = if let Some(at) = at {
        at
    } else {
        logs.push(SessionLogs {
            item: id.clone(),
            repo: item.repo_name()?,
            name: name.as_str().to_owned(),
            sessions: Vec::new(),
            ids: Vec::new(),
            cleaned_at: None,
            host: None,
            made_at: Some(now_ms),
            kept_at: None,
            branch: None,
            stages: Vec::new(),
        });
        logs.len() - 1
    };
    let record = logs.get_mut(at)?;
    if let Some(host) = item.machine() {
        record.host = Some(host.clone());
    }
    let branch = clean_up::branch_of(Some(item), name);
    if branch != format!("worktree-{name}") {
        record.branch = Some(branch);
    }
    Some(record)
}

/// The name and the session of `item`'s Worker or Agent, when its session id may name a file.
fn session_of(item: &Item) -> Option<(WorkerName, &str)> {
    let worker = item.worker.as_ref()?;
    let session = worker.session_id.as_deref().filter(|id| is_claude_id(id))?;
    Some((WorkerName::of_item_as(item, worker.role)?, session))
}

/// The name and the job id of `item`'s Worker or Agent, when its id may go on a command line.
fn job_of(item: &Item) -> Option<(WorkerName, &str)> {
    let worker = item.worker.as_ref()?;
    let job = worker.id.as_deref().filter(|id| is_claude_id(id))?;
    Some((WorkerName::of_item_as(item, worker.role)?, job))
}

/// What landed for a Worker or Agent: a session, or a job id.
#[derive(Clone, Copy)]
enum Landed<'a> {
    Session(&'a str),
    Job(&'a str),
}

/// `landed` of Item `id`'s `name` in `logs`, which stops that record's clock and ends its keep:
/// the worktree runs a session again.
fn note(
    logs: &mut Vec<SessionLogs>,
    item: (&ItemId, &Item),
    name: &WorkerName,
    landed: Landed,
    now_ms: u64,
) {
    let Some(record) = record_named(logs, item, name, now_ms) else {
        return;
    };
    let (known, new) = match landed {
        Landed::Session(session) => (&mut record.sessions, session),
        Landed::Job(job) => (&mut record.ids, job),
    };
    if !known.iter().any(|known| known == new) {
        known.push(new.to_owned());
        record.cleaned_at = None;
        record.kept_at = None;
    }
}

/// The purges due at `now` (a Board commit): each record [`LOG_DAYS`] past its clean up, as a
/// [`Work::PurgeLog`]; under the write guard (`guarded`) none, and the line [`would_purge`] on
/// its Item once since `began_at`.
pub(crate) fn due(
    next: &mut HudState,
    now: &Timestamp,
    guarded: bool,
    began_at: Option<u64>,
) -> Vec<Work> {
    let now_ms = u64::try_from(now.epoch_millis()).unwrap_or_default();
    let mut work = Vec::new();
    for record in &next.session_logs {
        let Some(cleaned_at) = record.cleaned_at else {
            continue;
        };
        if cleaned_at.saturating_add(LOG_DAYS * DAY_MILLIS) > now_ms {
            continue;
        }
        let Some(name) = WorkerName::new(record.name.as_str()) else {
            continue;
        };
        if guarded {
            if let Some(item) = next.items.get_mut(&record.item) {
                item.add_once(now, would_purge(&name), began_at);
            }
            continue;
        }
        work.push(Work::PurgeLog {
            item: record.item.clone(),
            repo: record.repo.clone(),
            name,
            session_ids: record.sessions.clone(),
            host: record.host.clone(),
        });
    }
    work
}

/// What a [`Work::PurgeLog`] of Item `id`'s `name` came to: done, with the count of sessions
/// whose log the host held and deleted, the line [`purged_line`] (or [`found_none`] for none)
/// and the record gone; else the line [`could_not`] once since the Run began, the record kept.
pub(crate) fn purged(
    state: &HudState,
    id: &ItemId,
    name: &WorkerName,
    outcome: &Result<u32, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let began_at = state.workspace.began_at();
    let mut next = state.clone();
    match outcome {
        Ok(deleted) => {
            next.session_logs
                .retain(|record| !(record.item == *id && record.name == name.as_str()));
            if let Some(item) = next.items.get_mut(id) {
                let line = if *deleted == 0 {
                    found_none(name)
                } else {
                    purged_line(name)
                };
                item.add_line(now, line);
            }
        }
        Err(reason) => {
            if let Some(item) = next.items.get_mut(id) {
                item.add_once(now, could_not(name, reason), began_at);
            }
        }
    }
    (next != *state).then(|| Patch {
        state: Some(next),
        ..Patch::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::carry::examples::{item, state};
    use crate::domain::examples::{at, item_id};
    use crate::domain::item::Worker;
    use crate::domain::planner::{WorkPlan, plan_folder};
    use crate::domain::probe::PrKey;
    use crate::domain::worker::{Role, StartKind};

    const CLEANED_AT: u64 = 1_793_534_400_000;
    const NOW: &str = "2026-11-01T12:00:00.000Z";

    /// A Worker (an Agent of `role`, when given) whose session is `session`.
    fn worker(session: &str, role: Option<&str>) -> Worker {
        serde_json::from_value(json!({
            "state": "working", "port": null, "id": null, "sessionId": session,
            "host": "local", "role": role
        }))
        .unwrap()
    }

    /// acme/demo#7 with `worker`, alone in a state.
    fn with(worker: Option<Worker>) -> HudState {
        let mut seven = item("acme/demo", 7, "todo");
        seven.worker = worker;
        state(vec![("acme-demo-7", seven)], Vec::new())
    }

    fn seven(state: &mut HudState) -> &mut Item {
        state.items.get_mut(&item_id("acme-demo-7")).unwrap()
    }

    /// `before` changed by `change`, then noted.
    fn noted_after(before: &HudState, change: impl FnOnce(&mut HudState)) -> HudState {
        let mut next = before.clone();
        change(&mut next);
        noted(before, &mut next, &at(NOW));
        next
    }

    /// `before` after `change` and the commit of `work` at [`NOW`]: the record `made_by` writes
    /// into the patch that hands `work` out.
    fn noted_with(
        before: &HudState,
        work: &[Work],
        change: impl FnOnce(&mut HudState),
    ) -> HudState {
        noted_in(before, &BTreeMap::new(), work, change)
    }

    /// [`noted_with`] with the inbox `inbox`.
    fn noted_in(
        before: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        work: &[Work],
        change: impl FnOnce(&mut HudState),
    ) -> HudState {
        let mut next = before.clone();
        change(&mut next);
        let mut patch = Patch {
            state: Some(next),
            work: work.to_vec(),
            ..Patch::default()
        };
        made_by(before, inbox, &mut patch, &at(NOW));
        patch.state.unwrap()
    }

    /// The epoch ms of [`NOW`], what `made_at` holds for a record made at that commit.
    fn made() -> u64 {
        u64::try_from(at(NOW).epoch_millis()).unwrap()
    }

    /// A start of acme/demo#7's Worker, or of its Agent of `role`.
    fn dispatch(role: Option<Role>) -> Work {
        Work::Dispatch {
            item: item_id("acme-demo-7"),
            port: None,
            stored: None,
            orphan: false,
            kind: StartKind::first_of(role),
        }
    }

    /// The names of the records of `state`, in order.
    fn names(state: &HudState) -> Vec<&str> {
        state
            .session_logs
            .iter()
            .map(|record| record.name.as_str())
            .collect()
    }

    fn record(name: &str, sessions: &[&str], cleaned_at: Option<u64>) -> SessionLogs {
        SessionLogs {
            item: item_id("acme-demo-7"),
            host: Some(crate::domain::HostName::new("local").unwrap()),
            repo: RepoName::new("acme/demo").unwrap(),
            name: name.to_owned(),
            sessions: sessions.iter().map(|&session| session.to_owned()).collect(),
            ids: Vec::new(),
            cleaned_at,
            made_at: Some(made()),
            kept_at: None,
            branch: None,
            stages: Vec::new(),
        }
    }

    /// A Worker (an Agent of `role`, when given) of job `job` and session `session`.
    fn job(job: &str, session: &str, role: Option<&str>) -> Worker {
        let mut worker = worker(session, role);
        worker.id = Some(job.to_owned());
        worker
    }

    /// User-flow P2 Task 10: each job id a start, a resume copy or a relay copy got is noted
    /// under its Worker's or Agent's name, once, in the order they landed; one that may not
    /// go on a command line never is.
    #[test]
    fn every_job_id_is_noted_under_its_name() {
        let planned = noted_after(&with(None), |next| {
            seven(next).worker = Some(job("job-plan", "plan-1", Some("plan")));
        });
        let started = noted_after(&planned, |next| {
            seven(next).worker = Some(job("job-1", "work-1", None));
        });
        // A relay's copy: a new job id and a new session in the same worktree.
        let copied = noted_after(&started, |next| {
            seven(next).worker = Some(job("job-2", "work-2", None));
        });
        // A failed relay writes the copy's id with no new session.
        let failed = noted_after(&copied, |next| {
            seven(next).worker.as_mut().unwrap().id = Some("job-3".to_owned());
        });
        let odd = noted_after(&failed, |next| {
            seven(next).worker.as_mut().unwrap().id = Some("-rf".to_owned());
        });

        let ids: Vec<(&str, Vec<&str>)> = odd
            .session_logs
            .iter()
            .map(|record| {
                (
                    record.name.as_str(),
                    record.ids.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            ids,
            vec![
                ("gh-7-plan", vec!["job-plan"]),
                ("gh-7", vec!["job-1", "job-2", "job-3"]),
            ]
        );
    }

    fn gh7() -> WorkerName {
        WorkerName::new("gh-7").unwrap()
    }

    #[test]
    fn each_session_of_a_worker_and_an_agent_is_noted_under_its_name() {
        let empty = with(None);
        let planned = noted_after(&empty, |next| {
            seven(next).worker = Some(worker("plan-1", Some("plan")));
        });
        let started = noted_after(&planned, |next| {
            seven(next).worker = Some(worker("work-1", None));
        });
        // An escalation: a new session in the same worktree.
        let escalated = noted_after(&started, |next| {
            seven(next).worker = Some(worker("work-2", None));
        });
        // A session id that may not name a file is never noted.
        let odd = noted_after(&escalated, |next| {
            seven(next).worker = Some(worker("../x", None));
        });

        assert_eq!(
            odd.session_logs,
            vec![
                record("gh-7-plan", &["plan-1"], None),
                record("gh-7", &["work-1", "work-2"], None),
            ]
        );
    }

    #[test]
    fn the_clean_up_line_starts_the_clock_and_a_new_session_stops_it() {
        let started = noted_after(&with(None), |next| {
            seven(next).worker = Some(worker("work-1", None));
        });
        let cleaned = noted_after(&started, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT, clean_up::cleaned_up(&gh7()));
        });
        assert_eq!(
            cleaned.session_logs,
            vec![record("gh-7", &["work-1"], Some(CLEANED_AT))]
        );

        // The worktree runs a session again: no clock until its next clean up.
        let again = noted_after(&cleaned, |next| {
            seven(next).worker = Some(worker("work-2", None));
        });
        assert_eq!(
            again.session_logs,
            vec![record("gh-7", &["work-1", "work-2"], None)]
        );
    }

    #[test]
    fn a_clean_up_line_notes_a_session_the_record_never_saw_land() {
        // A store from before the record: the Worker's session was there already.
        let before = with(Some(worker("work-1", None)));

        let cleaned = noted_after(&before, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT, clean_up::cleaned_up(&gh7()));
        });

        assert_eq!(
            cleaned.session_logs,
            vec![record("gh-7", &["work-1"], Some(CLEANED_AT))]
        );
    }

    /// Task 2 of the bounded-resources plan: the record is the only name of what Jarvis made, so
    /// a start that never landed a session still has one.
    #[test]
    fn a_start_makes_the_record_before_a_session_lands() {
        let started = noted_with(&with(None), &[dispatch(None)], |_| {});

        let [record] = started.session_logs.as_slice() else {
            panic!("one record: {:?}", started.session_logs);
        };
        assert_eq!(record.item, item_id("acme-demo-7"));
        assert_eq!(record.name, "gh-7");
        assert_eq!(record.repo, RepoName::new("acme/demo").unwrap());
        assert_eq!(record.made_at, Some(made()));
        assert_eq!(record.sessions, Vec::<String>::new());
        assert_eq!(record.ids, Vec::<String>::new());
        assert_eq!(record.cleaned_at, None);
    }

    #[test]
    fn a_planner_pin_makes_the_record_of_the_plan_worktree() {
        let pinned = noted_with(&with(None), &[dispatch(Some(Role::Plan))], |_| {});

        assert_eq!(names(&pinned), vec!["gh-7-plan"]);
        assert_eq!(pinned.session_logs[0].made_at, Some(made()));
    }

    /// A resume or a relay copy makes (or finds) the record of the worktree the Item's Worker
    /// runs in, whichever Agent it is.
    #[test]
    fn a_resume_and_a_relay_name_the_worktree_the_items_worker_runs_in() {
        let resume = Work::Resume {
            item: item_id("acme-demo-7"),
            session_id: "plan-1".to_owned(),
            text: "go on".to_owned(),
            since: None,
            rule: None,
            docs: Vec::new(),
            orphan: false,
        };
        let relay = Work::Relay {
            item: item_id("acme-demo-7"),
            question: crate::domain::QuestionId::new("acme-demo-7-q1").unwrap(),
            inbox: crate::domain::InboxId::new("1793534400000-approval-a").unwrap(),
            decision: crate::domain::Decision::Allow,
        };
        let planning = with(Some(worker("plan-1", Some("plan"))));

        let resumed = noted_with(&planning, std::slice::from_ref(&resume), |_| {});
        assert_eq!(names(&resumed), vec!["gh-7-plan"]);
        let relayed = noted_with(&planning, std::slice::from_ref(&relay), |_| {});
        assert_eq!(names(&relayed), vec!["gh-7-plan"]);

        // A stop whose `then` is the resume names it too; a bare stop makes nothing.
        let stop = |then| Work::Stop {
            item: item_id("acme-demo-7"),
            id: "job-1".to_owned(),
            then,
        };
        let stopped = noted_with(&planning, &[stop(Some(Box::new(resume)))], |_| {});
        assert_eq!(names(&stopped), vec!["gh-7-plan"]);
        let bare = noted_with(&planning, &[stop(None)], |_| {});
        assert_eq!(names(&bare), Vec::<&str>::new());
    }

    /// The commit that starts the Worker again refreshes the record it had: the first commit's
    /// `made_at` stays, the host follows the Item's machine, and the clean up that landed
    /// before no longer stands (the worktree is made again).
    #[test]
    fn a_new_start_refreshes_the_record_and_keeps_when_it_was_made() {
        let mut before = with(None);
        let mut cleaned = record("gh-7", &["work-1"], Some(CLEANED_AT));
        cleaned.made_at = Some(1);
        cleaned.kept_at = Some(CLEANED_AT - 1);
        cleaned.host = None;
        before.session_logs = vec![cleaned];

        let again = noted_with(&before, &[dispatch(None)], |next| {
            let mut started = worker("work-2", None);
            started.host = Some(crate::domain::HostName::new("local").unwrap());
            seven(next).worker = Some(started);
        });

        let [record] = again.session_logs.as_slice() else {
            panic!("one record: {:?}", again.session_logs);
        };
        assert_eq!(record.made_at, Some(1));
        assert_eq!(record.cleaned_at, None);
        assert_eq!(record.kept_at, None);
        assert_eq!(
            record.host,
            Some(crate::domain::HostName::new("local").unwrap())
        );
    }

    /// Issue #89: the Item's own branch, when it is not `worktree-<name>`, is in the record.
    #[test]
    fn the_items_own_branch_is_in_the_record_unless_it_is_the_default_one() {
        let mut with_branch = with(None);
        seven(&mut with_branch).branch = Some("feat/7-sort".to_owned());
        let named = noted_with(&with_branch, &[dispatch(None)], |_| {});
        assert_eq!(named.session_logs[0].branch.as_deref(), Some("feat/7-sort"));

        let default = noted_with(&with(None), &[dispatch(None)], |_| {});
        assert_eq!(default.session_logs[0].branch, None);

        // The Agent's worktree is on `worktree-<name>` whatever the Item's branch is.
        let agent = noted_with(&with_branch, &[dispatch(Some(Role::Plan))], |_| {});
        assert_eq!(agent.session_logs[0].branch, None);
    }

    #[test]
    fn a_staged_folder_is_recorded() {
        let ask = at(NOW);
        let run = Work::RunQa {
            item: item_id("acme-demo-7"),
            question: crate::domain::QuestionId::new("acme-demo-7-qa-1").unwrap(),
            at: ask.clone(),
        };
        let once = noted_with(&with(None), std::slice::from_ref(&run), |_| {});
        let folder = format!("qa-run-acme-demo-7-{}", ask.epoch_millis());
        assert_eq!(once.session_logs[0].name, "gh-7");
        assert_eq!(once.session_logs[0].stages, vec![folder.clone()]);

        // The same run handed out twice names its folder once; a later run adds its own.
        let twice = noted_with(&once, std::slice::from_ref(&run), |_| {});
        assert_eq!(twice.session_logs[0].stages, vec![folder.clone()]);
        let later = Work::RunQa {
            item: item_id("acme-demo-7"),
            question: crate::domain::QuestionId::new("acme-demo-7-qa-1").unwrap(),
            at: Timestamp::from_epoch_millis(ask.epoch_millis() + 5),
        };
        let both = noted_with(&twice, &[later], |_| {});
        assert_eq!(both.session_logs[0].stages.len(), 2);
        assert_eq!(both.session_logs[0].stages[0], folder);
    }

    /// The design Agent's copies folder is the Agent's; the design check stages the copies and
    /// the screenshots of a head for the Item's Worker's PR; a Worker started on an approved
    /// plan reads the plan's folder.
    #[test]
    fn the_design_and_plan_folders_are_recorded_where_they_are_staged() {
        let designed = noted_with(&with(None), &[dispatch(Some(Role::Design))], |_| {});
        assert_eq!(names(&designed), vec!["gh-7-design"]);
        assert_eq!(designed.session_logs[0].stages, vec!["design-acme-demo-7"]);

        let check = Work::DesignCheck {
            item: item_id("acme-demo-7"),
            key: PrKey {
                repo: RepoName::new("acme/demo").unwrap(),
                number: 70,
                item: item_id("acme-demo-7"),
            },
            head: "0123456789abcdef0123".to_owned(),
        };
        let checked = noted_with(&with(None), &[check], |_| {});
        assert_eq!(names(&checked), vec!["gh-7"]);
        assert_eq!(
            checked.session_logs[0].stages,
            vec![
                "design-acme-demo-7",
                "design-acme-demo-7-shots-0123456789ab"
            ]
        );

        let mut planned = with(None);
        seven(&mut planned).plan = Some(
            serde_json::from_value::<WorkPlan>(json!({"text": "the plan", "approved": "user"}))
                .unwrap(),
        );
        let started = noted_with(&planned, &[dispatch(None)], |_| {});
        assert_eq!(
            started.session_logs[0].stages,
            vec![plan_folder(&item_id("acme-demo-7"))]
        );
        // A plan nobody approved is staged for no Worker.
        let mut unapproved = with(None);
        seven(&mut unapproved).plan =
            Some(serde_json::from_value::<WorkPlan>(json!({"text": "the plan"})).unwrap());
        let held = noted_with(&unapproved, &[dispatch(None)], |_| {});
        assert_eq!(held.session_logs[0].stages, Vec::<String>::new());
    }

    /// Final review I6 (Ruling R23): each inbox doc's attachment folder (`<inbox id>`) that a
    /// start or a resume stages is named by the record of the Worker that reads it, so its
    /// clean up unstages it on the Item's machine and the sweep names it. A doc with no
    /// attachment stages nothing.
    #[test]
    fn a_docs_attachment_folder_is_recorded_where_it_is_staged() {
        let message = |id: &str, attached: bool| {
            let mut doc: serde_json::Value =
                serde_json::from_str(include_str!("../../../fixtures/samples/inbox-message.json"))
                    .unwrap();
            doc["item"] = json!("acme-demo-7");
            if attached {
                doc["attachments"] = json!([{"id": "a1b2", "name": "log.txt",
                    "contentType": "text/plain", "sizeBytes": 12}]);
            }
            (
                InboxId::new(id).unwrap(),
                serde_json::from_value::<InboxDoc>(doc).unwrap(),
            )
        };
        let inbox = BTreeMap::from([
            message("1793534400000-message-m1", true),
            message("1793534400001-message-m2", false),
        ]);
        let branch_start = |doc: &str| Work::Dispatch {
            item: item_id("acme-demo-7"),
            port: None,
            stored: None,
            orphan: false,
            kind: StartKind::Branch {
                head: None,
                take_over: false,
                branch: "feat/7".to_owned(),
                text: "Look at the log.".to_owned(),
                doc: Some(InboxId::new(doc).unwrap()),
                fork: None,
            },
        };
        let started = noted_in(
            &with(None),
            &inbox,
            &[branch_start("1793534400000-message-m1")],
            |_| {},
        );
        assert_eq!(
            started.session_logs[0].stages,
            vec!["1793534400000-message-m1"]
        );
        let bare = noted_in(
            &with(None),
            &inbox,
            &[branch_start("1793534400001-message-m2")],
            |_| {},
        );
        assert_eq!(bare.session_logs[0].stages, Vec::<String>::new());

        let resume = Work::Resume {
            item: item_id("acme-demo-7"),
            session_id: "s-7".to_owned(),
            text: String::new(),
            since: None,
            rule: None,
            docs: inbox.keys().cloned().collect(),
            orphan: false,
        };
        let resumed = noted_in(&with(Some(worker("s-7", None))), &inbox, &[resume], |_| {});
        assert_eq!(resumed.session_logs[0].name, "gh-7");
        assert_eq!(
            resumed.session_logs[0].stages,
            vec!["1793534400000-message-m1"]
        );
    }

    #[test]
    fn a_kept_line_sets_kept_at_and_never_starts_the_purge_clock() {
        let started = noted_after(&with(None), |next| {
            seven(next).worker = Some(worker("work-1", None));
        });

        let kept = noted_after(&started, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT, clean_up::kept(&gh7()));
        });

        let [record] = kept.session_logs.as_slice() else {
            panic!("one record: {:?}", kept.session_logs);
        };
        assert_eq!(record.kept_at, Some(CLEANED_AT));
        assert_eq!(record.cleaned_at, None);
        // A kept line of another name leaves this record as it was.
        let other = noted_after(&started, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT, clean_up::kept(&plan()));
        });
        assert_eq!(other.session_logs[0].kept_at, None);
        // A session that lands in the kept worktree later ends the keep: it runs again.
        let again = noted_after(&kept, |next| {
            seven(next).worker = Some(worker("work-2", None));
        });
        assert_eq!(again.session_logs[0].kept_at, None);
    }

    #[test]
    fn a_record_without_a_landed_session_stays_while_its_item_lives() {
        let made_by_a_start = noted_with(&with(None), &[dispatch(None)], |_| {});

        assert_eq!(made_by_a_start.session_logs.len(), 1);

        // The commits after it hand out no work and land no session.
        let later = noted_after(&made_by_a_start, |next| {
            seven(next).next = Some("waits".to_owned());
        });

        assert_eq!(later.session_logs, made_by_a_start.session_logs);
    }

    /// The record is the only name of a leftover: while its worktree was not cleaned up it stays
    /// after its Item left the state, so the sweep can still name it. One whose clean up
    /// landed stays until its purge does (`purged`), as before.
    #[test]
    fn a_record_is_dropped_only_by_its_purge_never_with_its_item() {
        let mut before = with(None);
        before.session_logs = vec![
            record("gh-7", &["work-1"], Some(CLEANED_AT)),
            record("gh-7-plan", &["plan-1"], None),
            record("gh-7-design", &[], None),
        ];

        let gone = noted_after(&before, |next| next.items.clear());

        assert_eq!(gone.session_logs, before.session_logs);
    }

    #[test]
    fn a_log_is_purged_14_days_after_the_clean_up() {
        let mut state = with(None);
        state.session_logs = vec![record("gh-7", &["work-1", "work-2"], Some(CLEANED_AT))];
        let days = |days: u64| {
            let millis = CLEANED_AT + days * DAY_MILLIS;
            Timestamp::from_epoch_millis(i64::try_from(millis).unwrap())
        };

        assert_eq!(
            due(&mut state.clone(), &days(LOG_DAYS - 1), false, None),
            vec![]
        );
        assert_eq!(
            due(&mut state, &days(LOG_DAYS), false, None),
            vec![Work::PurgeLog {
                item: item_id("acme-demo-7"),
                host: Some(crate::domain::HostName::new("local").unwrap()),
                repo: RepoName::new("acme/demo").unwrap(),
                name: gh7(),
                session_ids: vec!["work-1".to_owned(), "work-2".to_owned()],
            }]
        );
    }

    #[test]
    fn a_kept_worktree_purges_nothing() {
        // The card's Keep: its line starts no clock.
        let started = noted_after(&with(None), |next| {
            seven(next).worker = Some(worker("work-1", None));
        });
        let mut kept = noted_after(&started, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT, clean_up::kept(&gh7()));
        });

        let late = Timestamp::from_epoch_millis(i64::MAX);
        assert_eq!(due(&mut kept, &late, false, None), vec![]);
    }

    #[test]
    fn under_the_guard_it_is_a_would_line() {
        let mut state = with(None);
        state.session_logs = vec![record("gh-7", &["work-1"], Some(CLEANED_AT))];
        let late = Timestamp::from_epoch_millis(i64::MAX);

        assert_eq!(due(&mut state, &late, true, None), vec![]);
        assert_eq!(due(&mut state, &late, true, None), vec![]);

        let lines: Vec<&String> = seven(&mut state).history.values().collect();
        assert_eq!(lines, vec!["would purge the session logs of gh-7"]);
        assert_eq!(
            state.session_logs.len(),
            1,
            "kept for a Run without the guard"
        );
    }

    #[test]
    fn a_done_purge_forgets_its_record_and_a_failed_one_keeps_it() {
        let mut state = with(None);
        state.session_logs = vec![
            record("gh-7", &["work-1"], Some(CLEANED_AT)),
            record("gh-7-plan", &["plan-1"], Some(CLEANED_AT)),
        ];
        let now = at(NOW);

        let failed = purged(
            &state,
            &item_id("acme-demo-7"),
            &gh7(),
            &Err("down".into()),
            &now,
        )
        .unwrap()
        .state
        .unwrap();
        assert_eq!(failed.session_logs, state.session_logs);
        let lines: Vec<&String> = failed.items[0].history.values().collect();
        assert_eq!(
            lines,
            vec!["could not purge the session logs of gh-7: down"]
        );

        let done = purged(&failed, &item_id("acme-demo-7"), &gh7(), &Ok(1), &now)
            .unwrap()
            .state
            .unwrap();
        assert_eq!(
            done.session_logs,
            vec![record("gh-7-plan", &["plan-1"], Some(CLEANED_AT))]
        );
        assert!(
            done.items[0]
                .history
                .values()
                .any(|line| line == "purged the session logs of gh-7")
        );

        // The host held none of them: said so, and the record is gone all the same.
        let none = purged(&done, &item_id("acme-demo-7"), &plan(), &Ok(0), &now)
            .unwrap()
            .state
            .unwrap();
        assert_eq!(none.session_logs, vec![]);
        assert!(
            none.items[0]
                .history
                .values()
                .any(|line| line == "found no session logs of gh-7-plan")
        );
    }

    fn plan() -> WorkerName {
        WorkerName::new("gh-7-plan").unwrap()
    }

    #[test]
    fn an_agents_record_without_a_clock_stays_while_its_item_does() {
        let mut before = with(None);
        before.session_logs = vec![record("gh-7-plan", &["plan-1"], None)];

        // The Item's Worker's clean up starts no Agent's clock (Ruling R41).
        let cleaned = noted_after(&before, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT, clean_up::cleaned_up(&gh7()));
        });
        assert_eq!(cleaned.session_logs, before.session_logs);

        // Its own clean up does.
        let own = noted_after(&cleaned, |next| {
            seven(next)
                .history
                .insert(CLEANED_AT + 1, clean_up::cleaned_up(&plan()));
        });
        assert_eq!(
            own.session_logs,
            vec![record("gh-7-plan", &["plan-1"], Some(CLEANED_AT + 1))]
        );
    }
}
