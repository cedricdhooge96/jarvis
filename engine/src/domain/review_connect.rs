//! A review item's repository after Start (the Review desk, Task 6c). A review item connects
//! nothing before Start lists it at its head (`review_start::opened`), so a repository it is
//! the first to need is connected here, never by `setup_card::connected`'s first-Item rule.
//!
//! For each repository with an opened review item, in this order:
//!
//! 1. **The clone** on the Tie's machine (`dispatch::clone_hold`, the board Items' own rule):
//!    the Setup read needs a clone to read, and one without it asks a failed card.
//! 2. **The Setup read**: the repository connected (or its failed read read again) through
//!    `setup_card`, which owns the entry; one read per repository.
//! 3. **The setup card**, which `setup_card::setup_read` asks once per repository.
//! 4. **The user's confirm**: the card's Looks right or a `repoSetup` doc. The entry is the
//!    truth, not [`ConnectWait`]: a confirm in Settings clears the wait as Looks right does.
//!
//! Each step is derived again at every dispatch ([`steps`]), so an outcome (a clone found, a
//! read landed, an answer) moves `RequestedReview.connect` on with no outcome of its own. The
//! clone is sent again at each dispatch while it is missing, as `dispatch::clone_waits` sends
//! a board Item's: the actor starts a clone once, and an engine restart then still clones.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::clean_up::ended;
use super::dispatch::{Held, Places, clone_hold};
use super::repo_setup::{SetupState, setup_of};
use super::review_items::is_review_item;
use super::review_start::opened;
use super::rules::Work;
use super::setup_card;
use super::{HostName, HudState, InboxDoc, InboxId, Item, RepoName, Timestamp};

/// The step an opened review item waits on before its repository can be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ConnectWait {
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

/// Where one repository stands for its opened review items.
enum Step {
    /// It waits on `wait`, with the work that moves it on, if any.
    Waits(ConnectWait, Vec<Work>),
    /// A confirmed Setup and a clone: nothing to wait on.
    Connected,
    /// No machine may clone it, or no task reads now: each item keeps what it waited on.
    Stays,
}

/// Whether `item` may connect its repository by itself, as a board Item's first sight does: any
/// Item but a review item, whose repository only [`steps`] connects, after Start.
#[must_use]
pub(crate) fn connects_by_itself(item: &Item) -> bool {
    !is_review_item(item)
}

/// Whether the Board commit must not read `repo`'s Setup again: every Item of it is a review
/// item that Start has not opened at its head (a push after Start, say). No token before Start.
#[must_use]
pub(crate) fn read_held(state: &HudState, repo: &RepoName) -> bool {
    let mut items = state
        .items
        .values()
        .filter(|item| item.repo == repo.as_str())
        .peekable();
    items.peek().is_some() && items.all(|item| is_review_item(item) && !waits_to_connect(item))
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
        } else if review.connect.is_some() {
            review.connect = None;
        }
    }
    let mut work = Vec::new();
    for repo in repos {
        let wait = match step(next, inbox, places, &repo, now) {
            Step::Waits(wait, more) => {
                work.extend(more);
                Some(wait)
            }
            Step::Connected => None,
            Step::Stays => continue,
        };
        for item in next
            .items
            .values_mut()
            .filter(|item| item.repo == repo.as_str() && waits_to_connect(item))
        {
            if let Some(review) = item.requested_review.as_mut()
                && review.connect != wait
            {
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

/// `repo`'s step for its opened review items, its entry in `next` connected or read again when
/// the step is the Setup read.
fn step(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    places: &Places<'_>,
    repo: &RepoName,
    now: &Timestamp,
) -> Step {
    let tie = setup_of(next, inbox, repo.as_str()).machines.value;
    match clone_hold(places, repo.as_str(), &tie) {
        Some(Held::Cloning(machine)) => {
            let clone = Work::CloneRepo {
                repo: repo.clone(),
                host: machine.clone(),
            };
            return Step::Waits(ConnectWait::Clone { machine }, vec![clone]);
        }
        // Try again in Settings clones it again (P5-R39): nothing to send meanwhile.
        Some(Held::CloneFailed(machine, _)) => {
            return Step::Waits(ConnectWait::Clone { machine }, Vec::new());
        }
        Some(_) => return Step::Stays,
        None => {}
    }
    let card_open = setup_card::card_of(next, repo).is_some();
    let reads = setup_card::a_task_reads(next);
    match next.repos.get_mut(repo) {
        Some(entry) if entry.state == SetupState::Confirmed => Step::Connected,
        Some(entry) if entry.state == SetupState::Reading => {
            Step::Waits(ConnectWait::Setup, Vec::new())
        }
        Some(entry) if entry.state == SetupState::Proposed || card_open => {
            Step::Waits(ConnectWait::SetupCard, Vec::new())
        }
        _ if !reads => Step::Stays,
        Some(entry) => {
            let read = setup_card::read_again(entry, repo.clone());
            Step::Waits(ConnectWait::Setup, vec![read])
        }
        None => {
            let work = setup_card::connect_one(next, repo.clone(), now, true);
            Step::Waits(ConnectWait::Setup, work)
        }
    }
}
