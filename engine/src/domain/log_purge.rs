//! The purge of the agents' session logs (spec §5.6 "Clean up": the session log is kept for 14
//! days; plan P1 Task 16b; fact F13: `claude rm` removes a session's row and worktree and keeps
//! its transcript, `<config>/projects/<slug of cwd>/<session id>.jsonl`).
//!
//! Pure. The record ([`SessionLogs`], `HudState.sessionLogs`, engine-only) holds, per Item and
//! Worker or Agent name, each session that landed for it, and each job id (a start, a resume
//! copy, a relay copy: user-flow P2 Task 10), whose rows the clean up stops and removes
//! (`clean_up::session_ids`). [`noted`] keeps it at the commit of
//! each Run result: a session that landed is added, and the commit's [`clean_up::cleaned_up`]
//! line of that same name starts the clock (a session that lands after it stops the clock: the
//! worktree lives again). Each record has its own clock (Ruling R41): an Agent's logs
//! (`gh-<n>-plan`, `-cause`, `-design`) are purged 14 days after its own worktree's clean up,
//! never on the Item's Worker's line, so no log goes while its worktree is kept. The clean up
//! after the merge names each of them (P1 Task 16, `clean_up::others_of` reads this record), so
//! each gets its clock there. A kept worktree (the card's Keep) writes no such line, so it
//! purges nothing.
//!
//! When a record goes: one whose clock never started stays while its Item is in the state, and
//! is dropped by the first Run result's commit whose state no longer holds the Item (a new Run's
//! Board commit whose board does not name it); its logs are then kept, never purged. A clean up
//! runs after the merge in the Run of the merge, while the Item is still there. One whose clock
//! runs outlives its Item (and any Run) until its purge lands ([`purged`]).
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

use serde::{Deserialize, Serialize};

use super::HudState;
use super::agents::is_claude_id;
use super::clean_up;
use super::guard::WOULD;
use super::host::HostName;
use super::ids::{ItemId, RepoName, Timestamp};
use super::item::Item;
use super::rules::{Patch, Work};
use super::worker::WorkerName;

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

/// Keeps `next.session_logs`, the commit of a Run result on `before`: each session that landed
/// on an Item's Worker (its `sessionId` new or changed) is added under the Worker's name, and
/// stops that record's clock; so is each job id that landed (its `id` new or changed: a start,
/// a resume copy, a relay copy, an adopted row), into the record's `ids`. Each new
/// [`clean_up::cleaned_up`] line starts the clock of its name's record (with the Item's
/// Worker's session, when the record had not seen it land: a store from before the record). A
/// record whose clock never started goes with its Item.
pub(crate) fn noted(before: &HudState, next: &mut HudState) {
    let mut logs = std::mem::take(&mut next.session_logs);
    for (id, item) in &next.items {
        let was = before.items.get(id);
        if let Some((name, session)) = session_of(item)
            && was.and_then(session_of).map(|(_, before)| before) != Some(session)
        {
            note(&mut logs, id, item, &name, Landed::Session(session));
        }
        if let Some(job) = job_of(item)
            && was.and_then(job_of).as_ref() != Some(&job)
        {
            note(&mut logs, id, item, &job.0, Landed::Job(job.1));
        }
        let new_lines = item
            .history
            .iter()
            .filter(|(key, _)| !was.is_some_and(|was| was.history.contains_key(key)));
        for (key, line) in new_lines {
            if let Some((name, session)) = session_of(item)
                && *line == clean_up::cleaned_up(&name)
            {
                note(&mut logs, id, item, &name, Landed::Session(session));
            }
            for record in logs.iter_mut().filter(|record| record.item == *id) {
                let cleaned = WorkerName::new(record.name.as_str())
                    .is_some_and(|name| *line == clean_up::cleaned_up(&name));
                if cleaned {
                    record.cleaned_at = Some(*key);
                }
            }
        }
    }
    logs.retain(|record| record.cleaned_at.is_some() || next.items.contains_key(&record.item));
    next.session_logs = logs;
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

/// `landed` of Item `id`'s `name` in `logs`, which stops that record's clock: the worktree
/// runs a session again.
fn note(logs: &mut Vec<SessionLogs>, id: &ItemId, item: &Item, name: &WorkerName, landed: Landed) {
    let at = logs
        .iter()
        .position(|record| record.item == *id && record.name == name.as_str());
    let at = if let Some(at) = at {
        at
    } else {
        let Some(repo) = item.repo_name() else {
            return;
        };
        logs.push(SessionLogs {
            item: id.clone(),
            repo,
            name: name.as_str().to_owned(),
            sessions: Vec::new(),
            ids: Vec::new(),
            cleaned_at: None,
            host: None,
        });
        logs.len() - 1
    };
    let Some(record) = logs.get_mut(at) else {
        return;
    };
    if let Some(host) = item.machine() {
        record.host = Some(host.clone());
    }
    let (known, new) = match landed {
        Landed::Session(session) => (&mut record.sessions, session),
        Landed::Job(job) => (&mut record.ids, job),
    };
    if !known.iter().any(|known| known == new) {
        known.push(new.to_owned());
        record.cleaned_at = None;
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
        noted(before, &mut next);
        next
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

    #[test]
    fn a_record_whose_clock_runs_outlives_its_item_and_any_other_goes_with_it() {
        let mut before = with(None);
        before.session_logs = vec![
            record("gh-7", &["work-1"], Some(CLEANED_AT)),
            record("gh-7-plan", &["plan-1"], None),
        ];

        let gone = noted_after(&before, |next| next.items.clear());

        assert_eq!(
            gone.session_logs,
            vec![record("gh-7", &["work-1"], Some(CLEANED_AT))]
        );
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
