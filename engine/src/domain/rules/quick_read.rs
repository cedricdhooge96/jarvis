//! The quick read's rules (the Review desk, step V1; `domain::quick_read`): when a review
//! item's change facts are read, when its quick read goes out, and what each outcome stores.
//!
//! - [`with_change_reads`]: each reader's read (the Board read, a poll's change, a probe) sends
//!   a [`Work::ReadChanges`] for each review item whose change facts are not at its head. It is
//!   a GitHub read with no token, so it runs before Start too; one that failed is sent again at
//!   the next reader's read, never by its own outcome.
//! - [`reads`], in the dispatch: an item Start opened at its head stores its read by rule with
//!   no work (no token), else gets one [`Work::QuickRead`] once its change facts are read at the
//!   head, its repository is connected (`RequestedReview.connect` none after Start, a confirmed
//!   Setup) and a machine of its Tie that is up holds its clone, which runs it (while none does,
//!   its `next` says so). A read of the head that counts sends no call: a failed one counts
//!   until the next Start (`quick_read::read_of_head`), whose card lists it again, and a moved
//!   head waits for the next Start (`review_start::opened`).
//! - [`changes_read`] and [`landed`] store each outcome at the item's current head only; one of
//!   an older head is dropped.

use super::super::change_facts::{PrFiles, change_facts};
use super::super::clean_up::ended;
use super::super::dispatch::Places;
use super::super::quick_read::{
    QuickRead, ReadRisk, WAITS_FOR_A_MACHINE, by_rule, failed_read, read_of_head, wants_a_read,
};
use super::super::repo_setup::{SetupState, setup_of};
use super::super::review_start::opened;
use super::super::{HostName, HudState, InboxDoc, InboxId, ItemId, RepoName, Timestamp};
use super::{Patch, Work};

use std::collections::BTreeMap;

/// The history line of a read by rule.
pub(crate) const READ_BY_RULE: &str =
    "read by rule: a plain bump of a trusted bot, every commit signed for it";

/// The lead of the history line of a quick read that failed.
pub(crate) const READ_FAILED: &str = "quick read failed: ";

/// The lead of the history line of a change facts read that failed.
pub(crate) const CHANGES_NOT_READ: &str = "change facts not read: ";

/// `patch` (a reader's read of `state`) with a [`Work::ReadChanges`] for each review item of
/// the state it leaves whose change facts are not at its head, and has not ended.
#[must_use]
pub(super) fn with_change_reads(state: &HudState, mut patch: Patch) -> Patch {
    let after = patch.state.as_ref().unwrap_or(state);
    let reads: Vec<Work> = after
        .items
        .iter()
        .filter(|(_, item)| !ended(item))
        .filter_map(|(id, item)| {
            let review = item.requested_review.as_ref()?;
            let read = review
                .changes
                .as_ref()
                .is_none_or(|changes| changes.head != review.head);
            read.then(|| Work::ReadChanges {
                item: id.clone(),
                head: review.head.clone(),
            })
        })
        .collect();
    for work in reads {
        if !patch.work.contains(&work) {
            patch.work.push(work);
        }
    }
    patch
}

/// `next` with each opened review item's read by rule stored, and the quick reads to send (see
/// the module head). An item whose read waits only for a machine of its Tie that is up and
/// holds the clone says so in its `next` ([`WAITS_FOR_A_MACHINE`]), and the line goes once it
/// no longer waits for one.
pub(super) fn reads(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    now: &Timestamp,
) -> Vec<Work> {
    let opened_now: Vec<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| opened(item) && !ended(item))
        .map(|(id, _)| id.clone())
        .collect();
    let mut work = Vec::new();
    for id in opened_now {
        let wait = match read_wanted(next, inbox, places, &id, now) {
            Wanted::Nothing => None,
            Wanted::Read { head, host } => {
                work.push(Work::QuickRead {
                    item: id.clone(),
                    head,
                    host,
                });
                None
            }
            Wanted::Machine => Some(WAITS_FOR_A_MACHINE.to_owned()),
        };
        let Some(item) = next.items.get_mut(&id) else {
            continue;
        };
        if wait.is_some() {
            item.next = wait;
        } else if item.next.as_deref() == Some(WAITS_FOR_A_MACHINE) {
            item.next = None;
        }
    }
    work
}

/// What an opened review item needs for its quick read.
enum Wanted {
    /// No call: a read of its head counts, its read by rule was just stored, or it waits for
    /// its change facts or its repository.
    Nothing,
    /// A [`Work::QuickRead`] of `head` on `host`.
    Read { head: String, host: HostName },
    /// Only a machine of its Tie that is up and holds the clone.
    Machine,
}

/// What review item `id` of `next` needs for its quick read at `now`; its read by rule is
/// stored in `next` with its line.
fn read_wanted(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    id: &ItemId,
    now: &Timestamp,
) -> Wanted {
    let Some(item) = next.items.get_mut(id) else {
        return Wanted::Nothing;
    };
    let Some(review) = item.requested_review.as_ref() else {
        return Wanted::Nothing;
    };
    if read_of_head(review).is_some() {
        return Wanted::Nothing;
    }
    if let Some(read) = by_rule(item, now) {
        if let Some(review) = item.requested_review.as_mut() {
            review.read = Some(read);
        }
        item.add_line(now, READ_BY_RULE.to_owned());
        return Wanted::Nothing;
    }
    let facts_at_head = review
        .changes
        .as_ref()
        .is_some_and(|changes| changes.head == review.head);
    if !wants_a_read(item) || !facts_at_head || review.connect.is_some() {
        return Wanted::Nothing;
    }
    let head = review.head.clone();
    let Ok(repo) = RepoName::new(&item.repo) else {
        return Wanted::Nothing;
    };
    let confirmed = next
        .repos
        .get(&repo)
        .is_some_and(|entry| entry.state == SetupState::Confirmed);
    if !confirmed {
        return Wanted::Nothing;
    }
    let tie = setup_of(next, inbox, repo.as_str()).machines.value;
    match places.tied_clone(repo.as_str(), &tie) {
        Some(host) => Wanted::Read { head, host },
        None => Wanted::Machine,
    }
}

/// What a change facts read of review item `id` commits on `state` at `now`: the facts of a
/// read at its head, or the line of a read that failed (once in a row); none for a read of an
/// older head, or facts as stored.
#[must_use]
pub(super) fn changes_read(
    state: &HudState,
    id: &ItemId,
    outcome: &Result<PrFiles, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let review = item.requested_review.as_mut()?;
    match outcome {
        Ok(files) => {
            if files.head != review.head {
                return None;
            }
            let facts = change_facts(review, files);
            if review.changes.as_ref() == Some(&facts) {
                return None;
            }
            review.changes = Some(facts);
        }
        Err(reason) => {
            let line = format!("{CHANGES_NOT_READ}{reason}");
            if item.newest_line_is(&line) {
                return None;
            }
            item.add_line(now, line);
        }
    }
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// What a quick read of review item `id` at `head` commits on `state` at `now`: the read, or a
/// failed read with its `error` and the line `quick read failed: <reason>`. None for a read of
/// a head that is not the item's now (or not the one Start opened), of an item that ended, or
/// of a head that already holds a read.
#[must_use]
pub(super) fn landed(
    state: &HudState,
    id: &ItemId,
    head: &str,
    outcome: &Result<QuickRead, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let item = state.items.get(id)?;
    let review = item.requested_review.as_ref()?;
    if review.head != head || !opened(item) || ended(item) || read_of_head(review).is_some() {
        return None;
    }
    let (read, line) = match outcome {
        Ok(read) if read.head == head => (read.clone(), read_line(read)),
        Ok(read) => {
            let reason = format!("the read is of {}, not of the head", read.head);
            (
                failed_read(head, &reason, now),
                format!("{READ_FAILED}{reason}"),
            )
        }
        Err(reason) => (
            failed_read(head, reason, now),
            format!("{READ_FAILED}{reason}"),
        ),
    };
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    item.requested_review.as_mut()?.read = Some(read);
    item.add_line(now, line);
    Some(Patch {
        state: Some(next),
        ..Patch::default()
    })
}

/// The history line of a quick read that landed: `quick read: <risk> risk`, and that it read a
/// cut diff.
fn read_line(read: &QuickRead) -> String {
    let risk = match read.risk {
        ReadRisk::Low => "low",
        ReadRisk::Medium => "medium",
        ReadRisk::High => "high",
    };
    if read.over_cap {
        format!("quick read: {risk} risk, over the size cap")
    } else {
        format!("quick read: {risk} risk")
    }
}
