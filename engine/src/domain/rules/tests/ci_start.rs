//! Issue #152: CI that did not start on a PR's head is started once by Jarvis (the PR closed and
//! reopened), the PR card's wait says "CI did not start", and an approved PR that waits on CI for
//! over an hour asks the CI card (NEED YOU).

use super::pr_reads::{in_review, open, open_case};
use super::*;
use crate::domain::ci_start;
use crate::domain::item::WaitOwner;
use crate::domain::pr_facts::{PrFacts, PrRead};
use crate::domain::{PrNodeId, WriteOutcome};

const ITEM: &str = "acme-demo-15";

/// Five minutes and a second past [`NOW`]: past [`ci_start::START_WAIT`].
const SIX_MINUTES_ON: &str = "2026-11-01T12:06:00.000Z";

/// Fifty-nine minutes past [`NOW`]: inside [`ci_start::APPROVED_WAIT`].
const FIFTY_NINE_MINUTES_ON: &str = "2026-11-01T12:59:00.000Z";

/// An hour and a minute past [`NOW`]: past [`ci_start::APPROVED_WAIT`].
const AN_HOUR_ON: &str = "2026-11-01T13:01:00.000Z";

fn apply_when(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    when: &str,
) -> Option<Patch> {
    in_context(&at(when), &[], |ctx| apply(state, inbox, result, ctx))
}

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item_id(ITEM)]
        .history
        .values()
        .cloned()
        .collect()
}

/// "no checks yet" with the head's `pr.yml` run on a PR push and on a reopen.
fn ci_did_not_start() -> PrFacts {
    let mut facts = open_case("no checks yet");
    facts.ci_workflows = vec!["pr.yml".to_owned()];
    facts.ci_on_reopen = vec!["pr.yml".to_owned()];
    facts
}

/// The state after two reads of `facts`' head with zero checks, and the second read's patch.
fn read_twice(facts: &PrFacts) -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, inbox) = in_review();
    let first = apply_at(&state, &inbox, &open(facts.clone())).unwrap();
    let second = apply_at(&first.state.unwrap(), &inbox, &open(facts.clone())).unwrap();
    (second.state.clone().unwrap(), inbox, second)
}

fn start_of(work: &[Work]) -> Option<&Work> {
    work.iter()
        .find(|work| matches!(work, Work::StartCi { .. }))
}

fn started(outcome: Result<WriteOutcome, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::CiStarted {
            item: item_id(ITEM),
            number: 31,
            head: ci_did_not_start().head,
            outcome,
        },
    )
}

/// Where a reopen runs the head's workflows, the second read with zero checks starts CI once
/// (the PR closed and reopened, `Work::StartCi`) with its line, and asks no card yet.
#[test]
fn ci_that_did_not_start_is_started_once_by_a_close_and_reopen() {
    let facts = ci_did_not_start();
    let (state, inbox, second) = read_twice(&facts);

    let Some(Work::StartCi {
        item,
        key,
        pr,
        head,
    }) = start_of(&second.work)
    else {
        panic!("{:?}", second.work)
    };
    assert_eq!(
        (item.as_str(), key.number, pr, head.as_str()),
        (
            ITEM,
            31,
            &PrNodeId::new(facts.id.clone()),
            facts.head.as_str()
        )
    );
    assert!(second.asked.is_empty(), "{:?}", second.asked);
    assert!(
        lines(&state).contains(&ci_start::starting_line(31, &facts.head)),
        "{:?}",
        lines(&state)
    );

    let third = apply_at(&state, &inbox, &open(facts));
    assert!(
        third.is_none_or(|patch| start_of(&patch.work).is_none()),
        "once per head"
    );
}

/// A workflow whose `types` leave out `reopened` is not started by a reopen: the CI card asks at
/// once, as before.
#[test]
fn ci_a_reopen_cannot_start_asks_the_card_at_once() {
    let mut facts = ci_did_not_start();
    facts.ci_on_reopen.clear();

    let (_, _, second) = read_twice(&facts);

    assert!(start_of(&second.work).is_none(), "{:?}", second.work);
    assert_eq!(second.asked.len(), 1, "{:?}", second.asked);
}

/// The start that landed writes its line and a wake at the end of the wait; a read inside the
/// wait asks nothing, and one past it that still finds zero checks asks the CI card.
#[test]
fn a_start_that_landed_asks_the_ci_card_only_past_the_wait() {
    let facts = ci_did_not_start();
    let (state, inbox, _) = read_twice(&facts);

    let landed = apply_at(&state, &inbox, &started(Ok(WriteOutcome::Sent))).unwrap();
    let state = landed.state.clone().unwrap();
    assert!(
        lines(&state).contains(&ci_start::started_line(31, &facts.head)),
        "{:?}",
        lines(&state)
    );
    let wake = landed.work.iter().find_map(|work| match work {
        Work::WakeAt { at } => Some(at.epoch_millis()),
        _ => None,
    });
    let wait = i64::try_from(ci_start::START_WAIT.as_millis()).unwrap();
    assert!(
        wake.is_some_and(|wake| wake >= now().epoch_millis() + wait),
        "{:?}",
        landed.work
    );

    let inside = apply_at(&state, &inbox, &open(facts.clone()));
    assert!(inside.is_none_or(|patch| patch.asked.is_empty()));

    let past = apply_when(&state, &inbox, &open(facts), SIX_MINUTES_ON).unwrap();
    assert_eq!(past.asked.len(), 1, "{:?}", past.asked);
    assert!(past.asked[0].as_str().starts_with("ci-acme-demo-15-"));
}

/// The wake past the wait reads the PR again (a head no CI reports on moves no probe line).
#[test]
fn the_wake_past_the_wait_reads_the_pr() {
    let facts = ci_did_not_start();
    let (state, inbox, _) = read_twice(&facts);
    let state = apply_at(&state, &inbox, &started(Ok(WriteOutcome::Sent)))
        .unwrap()
        .state
        .unwrap();

    let woke = apply_when(
        &state,
        &inbox,
        &result(START, WorkOutcome::WindowWake),
        SIX_MINUTES_ON,
    )
    .unwrap();

    assert!(
        woke.work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{:?}",
        woke.work
    );
}

/// Under the write guard the start sends nothing: its "would …" line.
#[test]
fn a_guarded_start_writes_its_would_line() {
    let facts = ci_did_not_start();
    let (state, inbox, _) = read_twice(&facts);

    let held = apply_at(&state, &inbox, &started(Ok(WriteOutcome::Guarded)))
        .unwrap()
        .state
        .unwrap();

    assert!(
        lines(&held).contains(&ci_start::would_start_line(31, &facts.head)),
        "{:?}",
        lines(&held)
    );
}

/// A start GitHub refused writes why and reads the PR again, whose read asks the card at once.
#[test]
fn a_refused_start_asks_the_ci_card_at_once() {
    let facts = ci_did_not_start();
    let (state, inbox, _) = read_twice(&facts);

    let refused = apply_at(&state, &inbox, &started(Err("no right".to_owned()))).unwrap();
    let state = refused.state.clone().unwrap();
    assert!(
        lines(&state).contains(&ci_start::could_not_start_line(&facts.head, "no right")),
        "{:?}",
        lines(&state)
    );
    assert!(
        refused
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. }))
    );

    let read = apply_at(&state, &inbox, &open(facts)).unwrap();
    assert_eq!(read.asked.len(), 1, "{:?}", read.asked);
}

/// A read that finds the PR closed while Jarvis closes and reopens it is its own close: dropped.
#[test]
fn a_closed_read_while_ci_starts_is_dropped() {
    let facts = ci_did_not_start();
    let (state, inbox, _) = read_twice(&facts);

    let closed = result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(PrRead::Closed),
        },
    );

    assert_eq!(apply_at(&state, &inbox, &closed), None);
}

/// Once CI is known not to have started, the PR card waits on "CI did not start", CI's while
/// Jarvis starts it, and the user's once the CI card asks them.
#[test]
fn the_pr_card_waits_on_ci_did_not_start() {
    let facts = ci_did_not_start();
    let (state, inbox, _) = read_twice(&facts);
    let wait = |state: &HudState| {
        state.items[&item_id(ITEM)]
            .pr
            .as_ref()
            .and_then(|pr| pr.wait.clone())
            .unwrap()
    };
    assert_eq!(wait(&state).text, ci_start::CI_DID_NOT_START);
    assert_eq!(wait(&state).owner, WaitOwner::Ci);

    let state = apply_at(&state, &inbox, &started(Ok(WriteOutcome::Sent)))
        .unwrap()
        .state
        .unwrap();
    let asked = apply_when(&state, &inbox, &open(facts), SIX_MINUTES_ON)
        .unwrap()
        .state
        .unwrap();

    assert_eq!(wait(&asked).text, ci_start::CI_DID_NOT_START);
    assert_eq!(wait(&asked).owner, WaitOwner::You);
}

/// "101 checks (truncated)": approved, its checks still running.
fn approved_and_running() -> PrFacts {
    let mut facts = open_case("101 checks (truncated)");
    facts.review = Some(crate::domain::pr_facts::ReviewDecision::Approved);
    facts.approved_on_head = vec!["reviewer-a".to_owned()];
    facts
}

/// An approved PR whose checks run for over an hour asks the CI card once (it shows in NEED
/// YOU); not before the hour.
#[test]
fn an_approved_pr_that_waits_on_ci_over_an_hour_asks_the_ci_card() {
    let (state, inbox) = in_review();
    let facts = approved_and_running();
    let first = apply_at(&state, &inbox, &open(facts.clone())).unwrap();
    let state = first.state.unwrap();
    assert!(first.asked.is_empty(), "{:?}", first.asked);

    let inside = apply_when(&state, &inbox, &open(facts.clone()), FIFTY_NINE_MINUTES_ON);
    assert!(inside.is_none_or(|patch| patch.asked.is_empty()));

    let past = apply_when(&state, &inbox, &open(facts.clone()), AN_HOUR_ON).unwrap();
    assert_eq!(past.asked.len(), 1, "{:?}", past.asked);
    let after = past.state.unwrap();
    let Question::Choice {
        question, options, ..
    } = &after.questions[&past.asked[0]]
    else {
        panic!()
    };
    assert!(question.contains("over an hour"), "{question}");
    assert_eq!(options.len(), 2, "{options:?}");

    let again = apply_when(&after, &inbox, &open(facts), AN_HOUR_ON);
    assert!(
        again.is_none_or(|patch| patch.asked.is_empty()),
        "once per head"
    );
}

/// The hour counts from the first read that found the approved head waiting on CI: a wake past
/// it reads the PR again.
#[test]
fn the_hour_of_an_approved_pr_wakes_a_read() {
    let (state, inbox) = in_review();
    let first = apply_at(&state, &inbox, &open(approved_and_running())).unwrap();
    let wait = i64::try_from(ci_start::APPROVED_WAIT.as_millis()).unwrap();
    assert!(
        first.work.iter().any(|work| matches!(
            work,
            Work::WakeAt { at } if at.epoch_millis() >= now().epoch_millis() + wait
        )),
        "{:?}",
        first.work
    );

    let woke = apply_when(
        &first.state.unwrap(),
        &inbox,
        &result(START, WorkOutcome::WindowWake),
        AN_HOUR_ON,
    )
    .unwrap();

    assert!(
        woke.work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        woke.work
    );
}

/// A PR that is not approved waits on its reviewer, not unseen on CI: no card at the hour.
#[test]
fn a_pr_not_approved_asks_no_card_at_the_hour() {
    let (state, inbox) = in_review();
    let mut facts = approved_and_running();
    facts.review = Some(crate::domain::pr_facts::ReviewDecision::ReviewRequired);
    facts.approved_on_head.clear();
    facts.gates[2] = false;
    let state = apply_at(&state, &inbox, &open(facts.clone()))
        .unwrap()
        .state
        .unwrap();

    let past = apply_when(&state, &inbox, &open(facts), AN_HOUR_ON);

    assert!(past.is_none_or(|patch| patch.asked.is_empty()));
}
