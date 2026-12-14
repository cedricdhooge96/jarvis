//! QA on a deep review's worktree (the Review desk, Task 17d): the user's `deepReviewQa` on a
//! deep review whose draft is ready at the PR's head serves the head in `gh-<n>-deep` on the
//! fixed QA port, or on a free Worker port with none (Task 17e), asks the QA author for its tests, and has the automated QA run drive them. The
//! verdicts land in the draft's QA (`DeepReview.qa`, [`DeepQa`]); no `qa` Question is asked, no
//! Worker is told and the item's `next` stays as it is.
//!
//! The author, the server and the runner are the Item's own (`qa::author`, `DevServers`,
//! `qa_run::run`), driven by the worktree's name: each work carries `QaFor::Deep { head }`, and
//! each outcome of it comes here, never to the Item's QA rules.
//!
//! - [`take`] is the command. A head that runs no code is refused before it is stored
//!   ([`super::qa_refusal`]). A Setup with no dev server, or one whose command names no port,
//!   fails the QA at once with why: there is no session that could serve it otherwise. With a
//!   fixed QA port the QA waits for it: the line [`wait_line`] is its place in the one queue
//!   `qa_port::turns` keeps for Items and deep reviews alike, and the same commit serves it
//!   when the port is free ([`serve`]). With none (Task 17e, the maintainer's decision of
//!   2026-12-11) it takes the first free Worker port (`dispatch::free_port`, `DeepQa.port`) and
//!   serves at once: it holds that port itself, so it waits in no line; no free port fails it
//!   ([`NO_FREE_PORT`]). While it is in flight `dispatch::held_ports` counts the port
//!   ([`held_port`]), so no Worker starts on it.
//! - From its serve to its run's end it holds the fixed QA port ([`holds_the_port`]), or its
//!   own; the QA server runs while it does (`qa_port::qa_servers_wanted`). It holds only while the PR's head is the
//!   deep review's and the item has not ended, so a push or an end frees the port and stops the
//!   server with no rule of its own.
//! - Each outcome ([`served`], [`authored`], [`ran`]) is taken only while the QA is in the state
//!   that waits for it at that head; any other is stale and dropped. The run's end, done or
//!   failed, stops the server.
//! - The pause and the usage hold hold the serve, the author and the run as an Item's; one they
//!   drop because the item ended fails ([`not_run`]), and so does one a restart cut off
//!   ([`lost`]): an outcome that will never come would hold the port for good. Under the write
//!   guard the command is the line [`WOULD_RUN`].

use std::collections::{BTreeMap, BTreeSet};

use super::super::clean_up::ended;
use super::super::dispatch::{free_port, held_ports};
use super::super::qa::QaOutcome;
use super::super::qa_port::{self, QaFor};
use super::super::qa_run::{RanTest, tests_to_run};
use super::super::question::{QaRunResult, QaRunVerdict, QaVerdict};
use super::super::repo_setup::setup_of;
use super::super::review_items::{DeepQa, DeepQaState, DeepReview, DeepState};
use super::super::rules::Work;
use super::super::worker::sha12;
use super::super::{HudState, InboxDoc, InboxId, Item, ItemId, Timestamp};
use super::{NOT_ON_THE_DESK, runs_code, worktree};

/// Why a `deepReviewQa` on a head that may run no code is refused.
pub(crate) const FORK: &str = "the head is in a fork: no QA runs on it";

/// Why a press with no ready draft at the PR's head is noted.
pub(crate) const NO_DRAFT: &str = "the deep review has no draft at the PR's head";

/// Why a press while its QA waits or runs is noted.
pub(crate) const RUNS_ALREADY: &str = "QA of this deep review runs already";

/// The line of a press under the write guard.
pub(crate) const WOULD_RUN: &str = "would run QA on the deep review";

/// The lead of the line of a deep review's QA that failed.
pub(crate) const FAILED: &str = "deep review QA failed: ";

/// Why the QA fails with no dev server in the Setup.
pub(crate) const NO_DEV_SERVER: &str = "the Setup has no dev server";

/// Why the QA fails when the dev server's command names no port the engine can set.
pub(crate) const NO_PORT_WORD: &str =
    "the dev server's command names no port, so the engine cannot serve the deep review's head";

/// Why the QA fails when its Setup has no fixed QA port and every Worker port is taken.
pub(crate) const NO_FREE_PORT: &str = "no Worker port is free: run QA again when one is";

/// Why the QA fails when the machine the deep review ran on is not known: its worktree is
/// there, and on another machine there is none.
pub(crate) const NO_MACHINE: &str =
    "the machine the deep review ran on is not known: run the deep review again";

/// Why a run fails when it could do none of the tests it was asked.
pub(crate) const NO_TEST_RAN: &str = "no test could run";

/// Why a QA in flight fails at the engine's start: its outcome died with the engine.
pub(crate) const RESTARTED: &str = "the engine restarted";

/// Why a QA whose held work was dropped fails: its item ended first.
pub(crate) const ENDED_FIRST: &str = "the PR ended before it ran";

/// Why a QA fails when a push moved the PR's head while it ran.
pub(crate) const HEAD_MOVED: &str = "the PR's head moved";

/// The lead of the line that holds a deep review's place in the QA port's queue, before
/// `qa_port::wait_line`.
const WAIT_LEAD: &str = "deep review ";

/// The deep review of `item`.
fn deep_of(item: &Item) -> Option<&DeepReview> {
    item.requested_review.as_ref()?.deep.as_ref()
}

/// The QA of `item`'s deep review while it is current: the deep review's head is the PR's and
/// the item has not ended.
fn current(item: &Item) -> Option<(&DeepReview, &DeepQa)> {
    let review = item.requested_review.as_ref()?;
    let deep = review.deep.as_ref()?;
    let qa = deep.qa.as_ref()?;
    (deep.head == review.head && !ended(item)).then_some((deep, qa))
}

/// Whether `item`'s deep review's QA serves: from its serve to its run's end, while it is
/// current (a push or an end stops it), on the fixed QA port or on its own Worker port.
fn serves(item: &Item) -> bool {
    current(item).is_some_and(|(_, qa)| qa.state.holds_the_port())
}

/// Whether `item`'s deep review's QA holds the fixed QA port: it serves ([`serves`]) and took
/// no Worker port of its own (Task 17e), so the line `qa_port::turns` keeps counts it.
#[must_use]
pub(crate) fn holds_the_port(item: &Item) -> bool {
    serves(item) && current(item).is_some_and(|(_, qa)| qa.port.is_none())
}

/// The Worker port `item`'s deep review's QA holds (Task 17e): the one it took with no fixed
/// QA port, while it is current and in flight. Derived from its state, so its end, a push or
/// the item's end gives the port back with no release of its own.
#[must_use]
pub(crate) fn held_port(item: &Item) -> Option<u16> {
    current(item)
        .filter(|(_, qa)| qa.state == DeepQaState::Waiting || qa.state.holds_the_port())
        .and_then(|(_, qa)| qa.port)
}

/// Whether `item`'s deep review's QA is in flight: it waits for the port at the PR's head, or
/// from its serve to its run's end at any head (an outcome is still to come, and its server may
/// still run in the worktree). A new deep review would reset that worktree under it.
#[must_use]
pub(crate) fn in_flight(item: &Item) -> bool {
    let waits = current(item).is_some_and(|(_, qa)| qa.state == DeepQaState::Waiting);
    waits
        || deep_of(item)
            .and_then(|deep| deep.qa.as_ref())
            .is_some_and(|qa| qa.state.holds_the_port())
}

/// The line that puts a deep review's QA in the queue for the fixed QA port `port` at `head`.
#[must_use]
pub(crate) fn wait_line(port: u16, head: &str) -> String {
    format!("{WAIT_LEAD}{}", qa_port::wait_line(port, head))
}

/// When `item`'s deep review's QA began to wait for the QA port, on which port, at which head
/// (12 characters): its newest [`wait_line`], while it is current and waits.
#[must_use]
pub(crate) fn waiting_at(item: &Item) -> Option<(u64, u16, String)> {
    let (_, qa) = current(item)?;
    if qa.state != DeepQaState::Waiting {
        return None;
    }
    item.history.iter().rev().find_map(|(at, line)| {
        let (port, head) = qa_port::wait_of(line.strip_prefix(WAIT_LEAD)?)?;
        Some((*at, port, head))
    })
}

/// What the `deepReviewQa` command on review item `id` does in `next` at `now` (see the module
/// head); `guarded` is the write guard. With no fixed QA port it takes a Worker port free over
/// the whole `workspace` and not among the ports `listening`. The note when it does nothing.
///
/// # Errors
/// The note the command is taken with when nothing changes.
pub(crate) fn take(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    next: &mut HudState,
    (now, guarded): (&Timestamp, bool),
    (workspace, listening): (&HudState, &BTreeSet<u16>),
) -> Result<Vec<Work>, &'static str> {
    let item = state.items.get(id).ok_or(NOT_ON_THE_DESK)?;
    if item.requested_review.is_none() || ended(item) {
        return Err(NOT_ON_THE_DESK);
    }
    let review = item.requested_review.as_ref().ok_or(NOT_ON_THE_DESK)?;
    if review.taken_over.is_some() {
        return Err(super::TAKEN_OVER);
    }
    let deep = review
        .deep
        .as_ref()
        .filter(|deep| {
            deep.state == DeepState::Ready && deep.draft.is_some() && deep.head == review.head
        })
        .ok_or(NO_DRAFT)?;
    if !runs_code(item) {
        return Err(FORK);
    }
    if deep
        .qa
        .as_ref()
        .is_some_and(|qa| qa.state == DeepQaState::Waiting || qa.state.holds_the_port())
    {
        return Err(RUNS_ALREADY);
    }
    let head = deep.head.clone();
    let setup = setup_of(state, inbox, item.repo.as_str());
    let failure = match qa_port::qa_server_of(&setup, &[]) {
        _ if deep.machine.is_none() => Some(NO_MACHINE),
        None => Some(NO_DEV_SERVER),
        Some(at) if !qa_port::names_its_port(&at.server) => Some(NO_PORT_WORD),
        Some(_) => None,
    };
    let fixed = qa_port::fixed_port(&setup);
    let item = next.items.get_mut(id).ok_or(NOT_ON_THE_DESK)?;
    if guarded {
        item.add_line(now, WOULD_RUN.to_owned());
        return Ok(Vec::new());
    }
    let own_port = || free_port(&setup, &held_ports(workspace), listening);
    let (qa, line) = match (failure, fixed) {
        (Some(why), _) => (failed_qa(why), format!("{FAILED}{why}")),
        (None, Some(port)) => (empty_qa(), wait_line(port, &head)),
        (None, None) => {
            let Some(port) = own_port() else {
                set_qa(item, failed_qa(NO_FREE_PORT));
                item.add_line(now, format!("{FAILED}{NO_FREE_PORT}"));
                return Ok(Vec::new());
            };
            set_qa(
                item,
                DeepQa {
                    port: Some(port),
                    ..empty_qa()
                },
            );
            return Ok(serve(id, item, port, &setup.server_env.value, now)
                .into_iter()
                .collect());
        }
    };
    set_qa(item, qa);
    item.add_line(now, line);
    Ok(Vec::new())
}

fn set_qa(item: &mut Item, qa: DeepQa) {
    if let Some(deep) = deep_mut(item) {
        deep.qa = Some(qa);
    }
}

/// A deep review's QA with nothing in it yet: it waits for the fixed QA port.
fn empty_qa() -> DeepQa {
    DeepQa {
        verdicts: Vec::new(),
        error: None,
        state: DeepQaState::Waiting,
        url: None,
        tests: Vec::new(),
        login: None,
        port: None,
    }
}

/// A deep review's QA that failed with `why` before it began.
fn failed_qa(why: &str) -> DeepQa {
    DeepQa {
        state: DeepQaState::Failed,
        error: Some(why.to_owned()),
        ..empty_qa()
    }
}

fn deep_mut(item: &mut Item) -> Option<&mut DeepReview> {
    item.requested_review.as_mut()?.deep.as_mut()
}

fn qa_mut(item: &mut Item) -> Option<&mut DeepQa> {
    deep_mut(item)?.qa.as_mut()
}

/// The QA port's turn of review item `id`'s deep review's QA on `port` (`qa_port::turns`): its
/// server starts in `gh-<n>-deep` at the deep review's head, with the Setup's values `env`, and
/// the QA holds the port from now. None when it no longer waits.
#[must_use]
pub(crate) fn serve(
    id: &ItemId,
    item: &mut Item,
    port: u16,
    env: &[qa_port::ServerEnvValue],
    now: &Timestamp,
) -> Option<Work> {
    let (deep, _) = current(item).filter(|(_, qa)| qa.state == DeepQaState::Waiting)?;
    let (head, machine) = (deep.head.clone(), deep.machine.clone());
    let name = worktree(item)?;
    let work = qa_port::serve_qa_in(
        id,
        (&name, QaFor::Deep { head: head.clone() }, machine),
        (&head, port, env),
    );
    qa_mut(item)?.state = DeepQaState::Serving;
    item.add_line(
        now,
        format!("deep review QA server starts at {}", sha12(&head)),
    );
    Some(work)
}

/// The next state and work after an outcome of review item `id`'s deep review's QA at `head`,
/// which its QA waited for in state `waits`: none when the outcome is stale (another state, a
/// newer deep review). A QA whose PR's head moved, or whose item ended, meanwhile fails, and its
/// server stops. Else `go` writes what the outcome came to on the QA, the item's line and the
/// work it asks.
fn on_outcome(
    state: &HudState,
    id: &ItemId,
    (head, waits): (&str, DeepQaState),
    now: &Timestamp,
    go: impl FnOnce(&ItemId, &mut Item) -> Vec<Work>,
) -> Option<(HudState, Vec<Work>)> {
    let item = state.items.get(id)?;
    let review = item.requested_review.as_ref()?;
    let deep = review.deep.as_ref()?;
    if deep.head != head || deep.qa.as_ref()?.state != waits {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let work = if review.head != head {
        fail(item, HEAD_MOVED, now);
        vec![stop(id, head)]
    } else if ended(item) {
        fail(item, ENDED_FIRST, now);
        vec![stop(id, head)]
    } else {
        go(id, item)
    };
    Some((next, work))
}

/// `item`'s deep review's QA failed at `now`, with `why`.
fn fail(item: &mut Item, why: &str, now: &Timestamp) {
    if let Some(qa) = qa_mut(item) {
        qa.state = DeepQaState::Failed;
        qa.error = Some(why.to_owned());
    }
    item.add_line(now, format!("{FAILED}{why}"));
}

/// The stop of review item `id`'s deep review's QA server at `head`.
fn stop(id: &ItemId, head: &str) -> Work {
    Work::StopQa {
        item: id.clone(),
        target: QaFor::Deep {
            head: head.to_owned(),
        },
    }
}

/// What the QA server of review item `id`'s deep review at `head` came to (`outcome`): its
/// address asks the QA author in `gh-<n>-deep`; a server that did not start fails the QA.
#[must_use]
pub(crate) fn served(
    state: &HudState,
    id: &ItemId,
    head: &str,
    outcome: &Result<String, String>,
    now: &Timestamp,
) -> Option<(HudState, Vec<Work>)> {
    on_outcome(
        state,
        id,
        (head, DeepQaState::Serving),
        now,
        |id, item| match outcome {
            Ok(url) => {
                if let Some(qa) = qa_mut(item) {
                    qa.state = DeepQaState::Authoring;
                    qa.url = Some(url.clone());
                }
                item.add_line(now, format!("deep review QA: {url} @ {}", sha12(head)));
                vec![Work::Qa {
                    item: id.clone(),
                    url: url.clone(),
                    sha: head.to_owned(),
                    target: QaFor::Deep {
                        head: head.to_owned(),
                    },
                }]
            }
            Err(reason) => {
                fail(item, &format!("the QA server did not start: {reason}"), now);
                vec![stop(id, head)]
            }
        },
    )
}

/// What the QA author came to for review item `id`'s deep review at `head` (`outcome`): its
/// tests, which the automated QA run drives ([`Work::RunDeepQa`]); none it can run (no test
/// possible, or only tests a person runs) ends the QA done with no verdict; a failed author
/// fails it. A plan's production preview is not served: the engine's QA server is the dev
/// server, and the run drives the tests against it.
#[must_use]
pub(crate) fn authored(
    state: &HudState,
    id: &ItemId,
    head: &str,
    outcome: &QaOutcome,
    now: &Timestamp,
) -> Option<(HudState, Vec<Work>)> {
    on_outcome(
        state,
        id,
        (head, DeepQaState::Authoring),
        now,
        |id, item| {
            let done = |item: &mut Item, line: String| {
                if let Some(qa) = qa_mut(item) {
                    qa.state = DeepQaState::Done;
                }
                item.add_line(now, line);
                vec![stop(id, head)]
            };
            match outcome {
                QaOutcome::Plan(plan) => {
                    let runnable = tests_to_run(&plan.tests).len();
                    if let Some(qa) = qa_mut(item) {
                        qa.tests.clone_from(&plan.tests);
                        qa.login = Some(plan.login.clone()).filter(|login| !login.is_empty());
                    }
                    if runnable == 0 {
                        return done(
                            item,
                            "deep review QA: every test is one a person runs".to_owned(),
                        );
                    }
                    if let Some(qa) = qa_mut(item) {
                        qa.state = DeepQaState::Running;
                    }
                    item.add_line(
                        now,
                        format!("deep review QA: automated QA asked for {runnable} tests"),
                    );
                    vec![Work::RunDeepQa {
                        item: id.clone(),
                        head: head.to_owned(),
                        at: now.clone(),
                    }]
                }
                QaOutcome::None(why) => {
                    done(item, format!("deep review QA: no test possible: {why}"))
                }
                QaOutcome::Failed(reason) => {
                    fail(item, &format!("the QA author failed: {reason}"), now);
                    vec![stop(id, head)]
                }
            }
        },
    )
}

/// What the automated QA run of review item `id`'s deep review at `head` came to (`outcome`):
/// each test it answered holds its result (`QaTest.automated`), and a passed or failed one its
/// verdict by title; a test the run could not do has no verdict, never a pass. Done, or failed
/// with why; the server stops either way.
#[must_use]
pub(crate) fn ran(
    state: &HudState,
    id: &ItemId,
    head: &str,
    outcome: &Result<Vec<RanTest>, String>,
    now: &Timestamp,
) -> Option<(HudState, Vec<Work>)> {
    on_outcome(state, id, (head, DeepQaState::Running), now, |id, item| {
        match outcome {
            Ok(ran) => {
                if let Some(qa) = qa_mut(item) {
                    for test in &mut qa.tests {
                        test.automated =
                            ran.iter().find(|r| r.id == test.id).map(|r| QaRunResult {
                                verdict: r.verdict,
                                evidence: r.evidence.clone(),
                                screenshot: r.shot.as_ref().map(|(asset, _)| asset.clone()),
                            });
                    }
                    qa.verdicts = qa
                        .tests
                        .iter()
                        .filter_map(|test| {
                            let verdict = match test.automated.as_ref()?.verdict {
                                QaRunVerdict::Passed => QaVerdict::Pass,
                                QaRunVerdict::Failed => QaVerdict::Fail,
                                QaRunVerdict::Blocked => return None,
                            };
                            Some((test.title.clone(), verdict))
                        })
                        .collect();
                    qa.state = DeepQaState::Done;
                }
                let none_ran = qa_mut(item).is_some_and(|qa| qa.verdicts.is_empty());
                let count =
                    |verdict: QaRunVerdict| ran.iter().filter(|r| r.verdict == verdict).count();
                item.add_line(
                    now,
                    format!(
                        "deep review QA: {} passed, {} failed, {} could not run",
                        count(QaRunVerdict::Passed),
                        count(QaRunVerdict::Failed),
                        count(QaRunVerdict::Blocked)
                    ),
                );
                if none_ran {
                    fail(item, NO_TEST_RAN, now);
                }
            }
            Err(reason) => fail(item, &format!("automated QA failed: {reason}"), now),
        }
        vec![stop(id, head)]
    })
}

/// The head of a deep review's QA `work` (its serve, author or run); none for any other work.
#[must_use]
pub(crate) fn head_of(work: &Work) -> Option<&str> {
    match work {
        Work::ServeQa {
            target: QaFor::Deep { head },
            ..
        }
        | Work::Qa {
            target: QaFor::Deep { head },
            ..
        }
        | Work::RunDeepQa { head, .. } => Some(head),
        _ => None,
    }
}

/// Whether held `work` still goes out for `item`: a deep review's QA work only while that QA is
/// current at its head and in flight. Any other work is not this rule's.
#[must_use]
pub(crate) fn still_wanted(item: &Item, work: &Work) -> bool {
    head_of(work).is_none_or(|head| {
        current(item).is_some_and(|(deep, qa)| deep.head == head && qa.state.holds_the_port())
    })
}

/// `state` with the deep review's QA of the held `work` failed, when it still waits on it: the
/// hold dropped it because the item ended or the PR's head moved, and a QA left in flight
/// would hold the QA port for good. Any other work changes nothing.
pub(crate) fn not_run(state: &mut HudState, work: &Work, now: &Timestamp) {
    let Some(head) = head_of(work) else {
        return;
    };
    let Some(id) = work.item() else {
        return;
    };
    if let Some(item) = state.items.get_mut(id).filter(|item| {
        deep_of(item).is_some_and(|deep| {
            deep.head == head && deep.qa.as_ref().is_some_and(|qa| qa.state.holds_the_port())
        })
    }) {
        let moved = item
            .requested_review
            .as_ref()
            .is_some_and(|review| review.head != head);
        fail(item, if moved { HEAD_MOVED } else { ENDED_FIRST }, now);
    }
}

/// `item`'s deep review's QA in flight at the engine's start, failed: its outcome died with the
/// engine, and a QA left in flight would hold the QA port for good. A press runs it again. True
/// when it failed one.
pub(crate) fn lost(item: &mut Item, now: &Timestamp) -> bool {
    let in_flight = deep_of(item)
        .and_then(|deep| deep.qa.as_ref())
        .is_some_and(|qa| qa.state.holds_the_port());
    if in_flight {
        fail(item, RESTARTED, now);
    }
    in_flight
}

/// The QA server `state` wants for deep reviews: each item whose deep review's QA serves, on
/// the fixed QA port or on its own.
pub(crate) fn servers_wanted(state: &HudState) -> impl Iterator<Item = &ItemId> {
    state
        .items
        .iter()
        .filter(|(_, item)| serves(item))
        .map(|(id, _)| id)
}
