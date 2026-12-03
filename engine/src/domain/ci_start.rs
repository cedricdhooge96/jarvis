//! CI that did not start on a PR's head (issue #152), and an approved PR that waits on CI.
//!
//! Two reads of a head with zero checks, where the head's workflows run on a push to a PR
//! (`PrFacts::ci_workflows`, `pr_merge::ci_did_not_start_line`), mean CI did not start. Jarvis
//! then starts it once per head ([`next_move`]): where a reopen runs one of those workflows
//! (`PrFacts::ci_on_reopen`) it closes and reopens the PR, which keeps its approvals
//! (`rules`' `Work::StartCi`, its line [`starting_line`], then [`started_line`],
//! [`would_start_line`] under the write guard or [`could_not_start_line`]). A read that finds
//! the PR closed while that runs is Jarvis's own close ([`starting`]). Once the start settled
//! and [`START_WAIT`] passed with still no check (at once when GitHub refused it, or when no
//! reopen would run a workflow), the CI card asks the user (`pr_merge::ci_card`).
//!
//! The PR card's wait then says [`CI_DID_NOT_START`] in place of "Checks have not started"
//! ([`wait_of`]): CI's while Jarvis starts it, the user's once the CI card asked them.
//!
//! An approved PR that waits on CI (its checks not started or still running) is never left
//! unseen: from the first read that found its head so (`Pr::ci_wait_since`, [`track_wait`]),
//! after [`APPROVED_WAIT`] the CI card asks the user once per head, unless a card of the Item
//! is open already. Each wait ends in a wake ([`deadline`]) whose read decides afresh: a head
//! no CI reports on moves no probe line.

use std::collections::BTreeMap;
use std::time::Duration;

use super::HudState;
use super::ids::{InboxId, ItemId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{GateWord, Gates, Item, Pr, PrWait, WaitOwner};
use super::pr_facts::{PrFacts, ReviewDecision};
use super::pr_merge;

/// How long after Jarvis's start of CI a head with still no check asks the CI card.
pub(crate) const START_WAIT: Duration = Duration::from_mins(5);

/// How long an approved PR waits on CI before the CI card asks the user (NEED YOU).
pub(crate) const APPROVED_WAIT: Duration = Duration::from_hours(1);

/// The PR card's wait once CI is known not to have started on its head.
pub(crate) const CI_DID_NOT_START: &str = "CI did not start";

/// The line of Jarvis's start of CI on PR #`number` at `head12`, written as it goes out: once
/// per head.
#[must_use]
pub(crate) fn starting_line(number: u32, head12: &str) -> String {
    format!("closing and reopening PR #{number} to start CI on {head12}")
}

/// The line of a start of CI that GitHub took.
#[must_use]
pub(crate) fn started_line(number: u32, head12: &str) -> String {
    format!("closed and reopened PR #{number} to start CI on {head12}")
}

/// The line of a start of CI the write guard held.
#[must_use]
pub(crate) fn would_start_line(number: u32, head12: &str) -> String {
    format!("would close and reopen PR #{number} to start CI on {head12}")
}

/// The lead of [`could_not_start_line`] at `head12`.
fn could_not_start_lead(head12: &str) -> String {
    format!("could not start CI on {head12}: ")
}

/// The line of a start of CI GitHub refused, with its words.
#[must_use]
pub(crate) fn could_not_start_line(head12: &str, reason: &str) -> String {
    format!("{}{reason}", could_not_start_lead(head12))
}

/// What Jarvis does on a read that found CI did not start at its head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CiMove {
    /// Close and reopen the PR (`Work::StartCi`).
    Start,
    /// Its start goes or settled less than [`START_WAIT`] ago.
    Wait,
    /// Ask the CI card.
    Ask,
}

/// What Jarvis does on a read of Item `item`'s PR #`number` that found CI did not start at
/// `head12` (see the module's head), at `now`; `reopen_runs`: a reopen runs one of the head's
/// workflows.
#[must_use]
pub(crate) fn next_move(
    item: &Item,
    (number, head12): (u32, &str),
    reopen_runs: bool,
    now: &Timestamp,
) -> CiMove {
    match settled_at(item, number, head12) {
        None if !reopen_runs => CiMove::Ask,
        None => CiMove::Start,
        Some(Settled::Refused) => CiMove::Ask,
        Some(Settled::At(at)) if passed(at, START_WAIT, now) => CiMove::Ask,
        Some(Settled::At(_)) => CiMove::Wait,
    }
}

/// Whether Jarvis's start of CI on Item `item`'s PR #`number` at `head12` is going out now: its
/// line written less than [`START_WAIT`] ago and nothing landed. A read that finds the PR closed
/// then is Jarvis's own close.
#[must_use]
pub(crate) fn starting(item: &Item, (number, head12): (u32, &str), now: &Timestamp) -> bool {
    let landed = [
        started_line(number, head12),
        would_start_line(number, head12),
    ];
    let lead = could_not_start_lead(head12);
    line_at(item, &starting_line(number, head12)).is_some_and(|at| !passed(at, START_WAIT, now))
        && !item
            .lines_since(None)
            .any(|line| landed.iter().any(|done| done == line) || line.starts_with(&lead))
}

/// How a start of CI settled.
enum Settled {
    /// GitHub took it, or the guard held it (or it never landed: its own line's time), then.
    At(i64),
    /// GitHub refused it.
    Refused,
}

/// How Jarvis's start of CI on PR #`number` at `head12` settled; none when it never went.
fn settled_at(item: &Item, number: u32, head12: &str) -> Option<Settled> {
    let started = line_at(item, &starting_line(number, head12))?;
    let lead = could_not_start_lead(head12);
    if item.lines_since(None).any(|line| line.starts_with(&lead)) {
        return Some(Settled::Refused);
    }
    let landed = line_at(item, &started_line(number, head12))
        .or_else(|| line_at(item, &would_start_line(number, head12)));
    Some(Settled::At(landed.unwrap_or(started)))
}

/// The time (ms) of the newest history line `line` of `item`.
fn line_at(item: &Item, line: &str) -> Option<i64> {
    item.history
        .iter()
        .rev()
        .find(|(_, written)| written.as_str() == line)
        .and_then(|(at, _)| i64::try_from(*at).ok())
}

/// Whether `wait` passed since `since` (ms) at `now`.
fn passed(since: i64, wait: Duration, now: &Timestamp) -> bool {
    now.epoch_millis() >= since.saturating_add(millis(wait))
}

fn millis(wait: Duration) -> i64 {
    i64::try_from(wait.as_millis()).unwrap_or(i64::MAX)
}

/// Whether the PR `facts` read is approved and waits on CI: its checks not started or still
/// running, its wait CI's (`pr.wait`, as `pr_facts::hud_of_with` gave it).
fn approved_waits_on_ci(pr: &Pr, facts: &PrFacts) -> bool {
    let approved =
        facts.review == Some(ReviewDecision::Approved) || !facts.approved_on_head.is_empty();
    let on_ci = pr
        .wait
        .as_ref()
        .is_some_and(|wait| wait.owner == WaitOwner::Ci);
    let checks = matches!(&pr.gates, Gates::Words(words) if matches!(words[1], GateWord::Na | GateWord::Run) && words[2] == GateWord::Ok);
    approved && on_ci && checks
}

/// Keeps `pr.ci_wait_since` after a read of `facts` written on `pr` at `now` (`was`, the PR as
/// the read before left it): since the first read that found this head approved and waiting on
/// CI; none once it is not.
pub(crate) fn track_wait(was: Option<&Pr>, pr: &mut Pr, facts: &PrFacts, now: &Timestamp) {
    pr.ci_wait_since = if approved_waits_on_ci(pr, facts) {
        let same_head = was.is_some_and(|was| was.head.as_deref() == Some(facts.head_oid.as_str()));
        was.filter(|_| same_head)
            .and_then(|was| was.ci_wait_since)
            .or_else(|| u64::try_from(now.epoch_millis()).ok())
    } else {
        None
    };
}

/// Whether the approved PR `pr` waited on CI for [`APPROVED_WAIT`] at `now`.
#[must_use]
pub(crate) fn waited_too_long(pr: &Pr, now: &Timestamp) -> bool {
    pr.ci_wait_since
        .and_then(|since| i64::try_from(since).ok())
        .is_some_and(|since| passed(since, APPROVED_WAIT, now))
}

/// The wait of Item `id`'s PR read with `facts` once CI is known not to have started at its
/// head (its line written): [`CI_DID_NOT_START`], the user's once the CI card asked; none
/// otherwise, and the wait as `pr_facts` gave it stands.
#[must_use]
pub(crate) fn wait_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    facts: &PrFacts,
) -> Option<PrWait> {
    let item = state.items.get(id)?;
    let known = pr_merge::ran_no_checks(facts)
        && item.has_line_since(
            &pr_merge::ci_did_not_start_line(&facts.head, &facts.ci_workflows),
            None,
        );
    if !known {
        return None;
    }
    let owner = if pr_merge::ci_card_asked(state, inbox, id, &facts.head) {
        WaitOwner::You
    } else {
        WaitOwner::Ci
    };
    Some(PrWait {
        owner,
        who: None,
        text: CI_DID_NOT_START.to_owned(),
    })
}

/// When Item `id`'s CI wait ends (ms), for the wake whose read decides afresh: the end of
/// [`START_WAIT`] after its start of CI settled at its head (its checks still not started),
/// or of [`APPROVED_WAIT`] of its approved PR; none once the CI card was asked at its head.
#[must_use]
pub(crate) fn deadline(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<i64> {
    let item = state.items.get(id)?;
    let pr = item.pr.as_ref()?;
    let head12 = pr.head.as_deref()?.get(..12)?;
    if pr_merge::ci_card_asked(state, inbox, id, head12) {
        return None;
    }
    let no_checks = matches!(&pr.gates, Gates::Words(words) if words[1] == GateWord::Na);
    let start = match settled_at(item, pr.number, head12) {
        Some(Settled::At(at)) if no_checks => Some(at.saturating_add(millis(START_WAIT))),
        _ => None,
    };
    let approved = pr
        .ci_wait_since
        .and_then(|since| i64::try_from(since).ok())
        .map(|since| since.saturating_add(millis(APPROVED_WAIT)));
    start.into_iter().chain(approved).min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::examples::at;

    fn item() -> Item {
        serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap()
    }

    const HEAD: &str = "a1b2c3d4e5f6";

    #[test]
    fn a_head_never_started_starts_when_a_reopen_runs_ci_and_asks_when_none_does() {
        let now = at("2026-11-01T12:00:00Z");

        assert_eq!(next_move(&item(), (31, HEAD), true, &now), CiMove::Start);
        assert_eq!(next_move(&item(), (31, HEAD), false, &now), CiMove::Ask);
    }

    #[test]
    fn a_start_waits_then_asks_and_a_refused_one_asks_at_once() {
        let start = at("2026-11-01T12:00:00Z");
        let mut started = item();
        started.add_line(&start, starting_line(31, HEAD));
        started.add_line(&start, started_line(31, HEAD));
        let mut refused = item();
        refused.add_line(&start, starting_line(31, HEAD));
        refused.add_line(&start, could_not_start_line(HEAD, "no right"));

        assert!(!starting(&started, (31, HEAD), &start));
        assert_eq!(
            next_move(&started, (31, HEAD), true, &at("2026-11-01T12:04:59Z")),
            CiMove::Wait
        );
        assert_eq!(
            next_move(&started, (31, HEAD), true, &at("2026-11-01T12:05:01Z")),
            CiMove::Ask
        );
        assert_eq!(next_move(&refused, (31, HEAD), true, &start), CiMove::Ask);
    }

    #[test]
    fn a_start_with_nothing_landed_is_going_out_for_its_wait_only() {
        let start = at("2026-11-01T12:00:00Z");
        let mut going = item();
        going.add_line(&start, starting_line(31, HEAD));

        assert!(starting(&going, (31, HEAD), &start));
        assert!(!starting(&going, (31, HEAD), &at("2026-11-01T12:05:00Z")));
        assert!(!starting(&going, (31, "ffffffffffff"), &start));
    }
}
