//! The quick read's rules (the Review desk, step V1; `domain::quick_read`): when a review
//! item's change facts are read, when its quick read goes out, and what each outcome stores.
//!
//! - [`with_change_reads`]: a reader's read (the Board read, a poll's change, a probe) sends a
//!   [`Work::ReadChanges`] for each review item whose change facts are not at its head. It is a
//!   GitHub read with no token, so it runs before Start too; one that failed is sent again at
//!   the next probe, not at once.
//! - [`reads`], in the dispatch: an item Start opened at its head stores its read by rule with
//!   no work (no token), else gets one [`Work::QuickRead`] once its change facts are read at the
//!   head, its repository is connected (`RequestedReview.connect` none after Start, a confirmed
//!   Setup) and a machine of its Tie that is up holds its clone, which runs it. A read of the
//!   head that is stored, failed or not, sends no call: a failed read asks its Review card, and
//!   a moved head waits for the next Start (`review_start::opened`).
//! - [`changes_read`] and [`landed`] store each outcome at the item's current head only; one of
//!   an older head is dropped.

use super::super::change_facts::{PrFiles, change_facts};
use super::super::clean_up::ended;
use super::super::dispatch::Places;
use super::super::quick_read::{QuickRead, ReadRisk, by_rule, failed_read, wants_a_read};
use super::super::repo_setup::{SetupState, setup_of};
use super::super::review_start::opened;
use super::super::{HudState, InboxDoc, InboxId, ItemId, RepoName, Timestamp};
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
/// the module head).
pub(super) fn reads(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    now: &Timestamp,
) -> Vec<Work> {
    let unread: Vec<ItemId> = next
        .items
        .iter()
        .filter(|(_, item)| opened(item) && !ended(item) && !read_at_head(item))
        .map(|(id, _)| id.clone())
        .collect();
    let mut work = Vec::new();
    for id in unread {
        let Some(item) = next.items.get_mut(&id) else {
            continue;
        };
        if let Some(read) = by_rule(item, now) {
            if let Some(review) = item.requested_review.as_mut() {
                review.read = Some(read);
            }
            item.add_line(now, READ_BY_RULE.to_owned());
            continue;
        }
        let Some(item) = next.items.get(&id) else {
            continue;
        };
        let Some(review) = item.requested_review.as_ref() else {
            continue;
        };
        let facts_at_head = review
            .changes
            .as_ref()
            .is_some_and(|changes| changes.head == review.head);
        if !wants_a_read(item) || !facts_at_head || review.connect.is_some() {
            continue;
        }
        let Ok(repo) = RepoName::new(&item.repo) else {
            continue;
        };
        let confirmed = next
            .repos
            .get(&repo)
            .is_some_and(|entry| entry.state == SetupState::Confirmed);
        let tie = setup_of(next, inbox, repo.as_str()).machines.value;
        if let Some(host) = places.tied_clone(repo.as_str(), &tie).filter(|_| confirmed) {
            work.push(Work::QuickRead {
                item: id.clone(),
                head: review.head.clone(),
                host,
            });
        }
    }
    work
}

/// Whether `item` holds a quick read of its current head, failed or not.
fn read_at_head(item: &super::super::Item) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review
            .read
            .as_ref()
            .is_some_and(|read| read.head == review.head)
    })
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
    if review.head != head || !opened(item) || ended(item) || read_at_head(item) {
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
