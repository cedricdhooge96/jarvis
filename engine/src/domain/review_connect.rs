//! A review item's repository after Start (the Review desk, Task 6c). A review item connects
//! nothing before Start lists it at its head (`review_start::opened`), so a repository it is
//! the first to need is connected here, never by `setup_card::connected`'s first-Item rule.
//!
//! For each repository with an opened review item, in this order:
//!
//! 1. **The clone** on the Tie's machine (`dispatch::clone_hold`, the board Items' own rule):
//!    the Setup read needs a clone to read, and one without it asks a failed card. The
//!    repository is connected unread first, as a board Item's is (P5-R38), so Settings' Try
//!    again and the Tie editor reach it and the landed clone reads it
//!    (`setup_card::clone_landed`). The item's `next` says what the clone waits for, in the
//!    board Item's words.
//! 2. **The Setup read**: the repository's read again through `setup_card`, which owns the
//!    entry; one read per repository.
//! 3. **The setup card**, which `setup_card::setup_read` asks once per repository.
//! 4. **The user's confirm**: the card's Looks right or a `repoSetup` doc. The entry is the
//!    truth, not [`ConnectWait`]: a confirm in Settings clears the wait as Looks right does.
//!
//! `RequestedReview.connect` is none only for an item Start has not opened (or that ended), or
//! one whose repository has a confirmed Setup and a clone: Task 8's quick read reads that.
//! Each step is derived again at every dispatch ([`steps`]), so an outcome (a clone found, a
//! read landed, an answer) moves it on with no outcome of its own. The clone is sent again at
//! each dispatch while it is missing, as `dispatch::clone_waits` sends a board Item's: the actor
//! starts a clone once, and an engine restart then still clones.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::clean_up::ended;
use super::dispatch::{Held, Places, clone_hold, is_clone_line};
use super::repo_setup::{SetupState, setup_of};
use super::review_items::is_review_item;
use super::review_start::opened;
use super::rules::Work;
use super::setup_card;
use super::{HostName, HudState, InboxDoc, InboxId, Item, ItemId, RepoName, Timestamp};

/// The step an opened review item waits on before its repository can be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ConnectWait {
    /// A machine of its Tie that is up and ticked, to clone it on.
    Machine,
    /// Its clone on the Tie's machine.
    Clone {
        /// The machine the clone goes to.
        machine: HostName,
    },
    /// The read of its repository's Setup.
    Setup,
    /// The user's answer on the repository's setup card.
    SetupCard,
}

impl ConnectWait {
    /// Whether the repository has no clone yet: its Setup is not read.
    fn before_the_clone(&self) -> bool {
        matches!(self, Self::Machine | Self::Clone { .. })
    }
}

/// Whether `item` may connect its repository by itself, as a board Item's first sight does: any
/// Item but a review item, whose repository only [`steps`] connects, after Start.
#[must_use]
pub(crate) fn connects_by_itself(item: &Item) -> bool {
    !is_review_item(item)
}

/// Whether `repo`'s Setup must not be read now, on the Items of `view` and of the rest of
/// `whole` (the workspace; none when `view` is it): an opened review item of it still waits
/// for its clone, or every Item of it is a review item that Start has not opened at its head (a
/// push after Start, say: no token before a new Start). An Item of another batch that needs the
/// repository reads it.
#[must_use]
pub(crate) fn read_held(view: &HudState, whole: Option<&HudState>, repo: &RepoName) -> bool {
    let others = whole.into_iter().flat_map(|whole| {
        whole
            .items
            .iter()
            .filter(|(id, _)| !view.items.contains_key(*id))
    });
    let items: Vec<&Item> = view
        .items
        .iter()
        .chain(others)
        .map(|(_, item)| item)
        .filter(|item| item.repo == repo.as_str())
        .collect();
    let waits_for_its_clone = items.iter().any(|item| {
        waits_to_connect(item)
            && item
                .requested_review
                .as_ref()
                .and_then(|review| review.connect.as_ref())
                .is_some_and(ConnectWait::before_the_clone)
    });
    let none_opened = !items.is_empty()
        && items
            .iter()
            .all(|item| is_review_item(item) && !waits_to_connect(item));
    waits_for_its_clone || none_opened
}

/// `next` with each opened review item's `connect` moved to its repository's step, and the
/// work of each step; every other review item's `connect` cleared.
#[must_use]
pub(crate) fn steps(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    now: &Timestamp,
) -> Vec<Work> {
    let mut repos = BTreeSet::new();
    for item in next.items.values_mut() {
        let waits = waits_to_connect(item);
        let Some(review) = item.requested_review.as_mut() else {
            continue;
        };
        if waits {
            repos.extend(RepoName::new(&item.repo).ok());
            continue;
        }
        review.connect = None;
        // Its clone line would ask the clone again (`dispatch::clone_writes`).
        if item.next.as_deref().is_some_and(is_clone_line) {
            item.next = None;
        }
    }
    let mut work = Vec::new();
    for repo in repos {
        let (wait, line, more) = step(next, inbox, places, &repo, now);
        work.extend(more);
        let items: Vec<ItemId> = next
            .items
            .iter()
            .filter(|(_, item)| item.repo == repo.as_str() && waits_to_connect(item))
            .map(|(id, _)| id.clone())
            .collect();
        for id in items {
            let Some(item) = next.items.get_mut(&id) else {
                continue;
            };
            match &line {
                Some(line) => item.next = Some(line.clone()),
                // The clone's line goes with its wait; a review item's other lines stay.
                None if item.next.as_deref().is_some_and(is_clone_line) => item.next = None,
                None => {}
            }
            if let Some(review) = item.requested_review.as_mut() {
                review.connect.clone_from(&wait);
            }
        }
    }
    work
}

/// Whether review item `item` may connect its repository now: Start opened it, and it has not
/// ended.
fn waits_to_connect(item: &Item) -> bool {
    opened(item) && !ended(item)
}

/// `repo`'s step for its opened review items: the wait (none: connected), the clone hold's
/// `next` line while the clone waits, and the work. Its entry in `next` is connected, or read
/// again, as the step needs.
fn step(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    repo: &RepoName,
    now: &Timestamp,
) -> (Option<ConnectWait>, Option<String>, Vec<Work>) {
    let tie = setup_of(next, inbox, repo.as_str()).machines.value;
    if let Some(held) = clone_hold(places, repo.as_str(), &tie) {
        let mut work = if next.repos.contains_key(repo) {
            Vec::new()
        } else {
            setup_card::connect_one(next, repo.clone(), now, false)
        };
        let wait = match &held {
            Held::Cloning(machine) => {
                work.push(Work::CloneRepo {
                    repo: repo.clone(),
                    host: machine.clone(),
                });
                ConnectWait::Clone {
                    machine: machine.clone(),
                }
            }
            // Try again in Settings clones it again (P5-R39): nothing to send meanwhile.
            Held::CloneFailed(machine, _) => ConnectWait::Clone {
                machine: machine.clone(),
            },
            _ => ConnectWait::Machine,
        };
        return (Some(wait), Some(held.next()), work);
    }
    let card_open = setup_card::card_of(next, repo).is_some();
    let reads = setup_card::a_task_reads(next);
    let (wait, work) = match next.repos.get_mut(repo) {
        Some(entry) if entry.state == SetupState::Confirmed => (None, Vec::new()),
        Some(entry) if entry.state == SetupState::Reading => (Some(ConnectWait::Setup), Vec::new()),
        Some(entry) if entry.state == SetupState::Proposed || card_open => {
            (Some(ConnectWait::SetupCard), Vec::new())
        }
        // The next Board commit reads it, as it reads a board Item's.
        _ if !reads => (Some(ConnectWait::Setup), Vec::new()),
        Some(entry) => {
            let read = setup_card::read_again(entry, repo.clone());
            (Some(ConnectWait::Setup), vec![read])
        }
        None => {
            let work = setup_card::connect_one(next, repo.clone(), now, true);
            (Some(ConnectWait::Setup), work)
        }
    };
    (wait, None, work)
}
