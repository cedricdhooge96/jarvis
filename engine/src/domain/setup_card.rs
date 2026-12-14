//! A connected repository and its setup card (user-flow spec §5.3, §10 rule 2; board 3.5,
//! Decision D1): the rules from a repository's first Item to its confirmed Setup.
//!
//! - **Connect.** A repository is connected by its first Item (a review item's only after
//!   Start, its clone first: `review_connect`), or by a `repoSetup` doc (the
//!   Setup tab's "Set up" sends an empty one): it gets a [`RepoEntry`]. While the live Run's
//!   task can read it, the entry is `reading` and the same commit sends [`Work::ReadSetup`];
//!   else it is `unset`, and the next Board commit reads it; with no work open at all (no
//!   batch, no loose Item: the first launch's Repositories screen) no Board commit is to come,
//!   so it is read at once ([`nothing_open`](crate::domain::batch_view::nothing_open), P5-C10;
//!   the actor starts the workspace's executor for the read). A doc whose Tie clones it, with no tied machine holding a clone,
//!   reads at the clone's landing instead ([`clone_landed`]; a read before it finds no clone
//!   and asks a failed card, Task 17 review I1). A new Item of a repository whose
//!   read failed, or a new empty doc of it, reads it again (Ruling R12). A read never holds
//!   the Run's `Settled` (`work/`): an Item of an unread repository is held anyway.
//! - **The Board commit** ([`connected`] with `at_board`) reads again each entry whose read
//!   never landed (`reading`, or `unset` with no failure: the read died with the task before
//!   it, or a doc connected it with no Run), never one whose read failed (R12); for a
//!   repository with an Item of the Run it asks again the card that a new Run's carry dropped
//!   (it keeps only the Questions of carried Items, and the card has no Item): a `proposed`
//!   entry's, and a failed read's on the defaults.
//! - **The read** ([`setup_read`]) lands on a `reading` entry: the entry is `proposed` with
//!   the proposal, and the card `setup-<owner>--<name>` is asked, "How Jarvis works in
//!   <repo>", Looks right or Edit, with a [`SetupCard`] block (each row's value and source). A
//!   read that failed leaves the entry `unset` with its reason (`failed`), writes "could not
//!   read the setup of <repo>: <reason>" once on each Item of the repository, and asks the
//!   card with the defaults, every row [`RowSource::Empty`] ("set this or leave it"). A read
//!   that lands on a `confirmed` repository (Looks right or a doc came while it ran) is
//!   stored quietly only when it runs no other command than the confirmed layers resolve to;
//!   else the repository is `proposed` again and the card asks, the doc's rows on top
//!   (Ruling R18): no command the user never saw runs.
//! - **The answer** ([`take_setup_answer`]): Looks right confirms the repository (the proposal
//!   becomes its layer, `repo_setup::setup_of`); Edit changes nothing and asks the card again
//!   in place (the HUD opens Settings), so it stays open.
//! - **A doc** ([`doc_taken`], Ruling R15): an empty one only connects (or reads a failed read
//!   again); one that sets or clears a row confirms a repository that is not confirmed yet
//!   (`unset`, `reading` or `proposed`; one with no entry is connected `confirmed`, unread)
//!   and takes its card away; an answer to that card after
//!   it is taken with [`CONFIRMED_IN_SETTINGS`].
//!
//! - **The Tie and the trust at connect** (user-flow P5, D10 to D12, P5-R14): a taken doc's
//!   Tie sends a clone ([`Work::CloneRepo`]) to each machine of an `Order` that is ticked and
//!   up and has none; `All` runs where the clones are, and clones on the first ticked machine
//!   that is up only when no machine holds one (`repo_setup::all_clones_on`, P5-R33). A doc
//!   that connects the repository is the user's trust consent: it writes the trust entry at once on each
//!   tied, ticked machine that holds the clone ([`Work::TrustAtConnect`]), and the entry keeps
//!   `bySetupDoc`, so its card does not say the sentence again ([`SetupCard::trust`] false).
//!   A repository its first Item connected gets no trust write before its first start, and its
//!   card says "Agents may run this repository's own hooks and tools.". The Tie is no row that
//!   confirms (P5-C10): a doc whose only row is `machines` reads the Setup as an empty one.
//!
//! - **The push right** (user-flow P5, D13): every connect, by a doc or by a first Item, with
//!   or without a task to read the Setup, sends [`Work::ReadAccess`]; its answer lands through
//!   [`access_read`] on the entry (`RepoEntry.access`, the snapshot's `repos[].access`). A
//!   right still unknown (a read that failed, a P4 store's repositories) is read again once at
//!   the engine's start and when GitHub's state turns `ok` again ([`unknown_access`], P5-C15).
//!
//! The card has one id per repository, asked again under it: an answer matches its asking by
//! `askedAt`. Any device may answer it (Decision D4). The hold of the repository's Items until
//! it is confirmed is `dispatch`'s (`Held::Setup`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::answers::SUPERSEDED;
use super::dispatch::{REPO_ANSWERED_RETRY, WAITS_FOR_THE_SETUP};
use super::host::{HostName, Machine};
use super::ids::{InboxId, QuestionId, RepoName, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, Item, has_live_worker};
use super::question::Question;
use super::repo_setup::{
    self, MachineTie, RepoAccess, RepoEntry, RepoSetup, ResolvedSetup, SetupProposal, SetupRow,
    SetupSource, SetupState, Shown, all_clones_on, tied_machines,
};
use super::rules::{Patch, Taking, Work, noted, taken};
use super::{CloneCandidate, HudState};

/// The card's option that confirms the repository's Setup.
pub(crate) const LOOKS_RIGHT: &str = "Looks right";

/// The card's option that opens the Setup tab and changes nothing.
pub(crate) const EDIT: &str = "Edit";

/// The note of an answer to a card whose repository a `repoSetup` doc confirmed.
pub(crate) const CONFIRMED_IN_SETTINGS: &str = "confirmed in Settings";

/// The note of an answer to the card that is neither option.
const ANSWER_LOOKS_RIGHT_OR_EDIT: &str = "answer Looks right or Edit";

/// What the card asks, before the repository.
const HOW: &str = "How Jarvis works in ";

/// The setup card's block (board 3.5): the repository and each row of its Setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct SetupCard {
    /// The repository.
    pub repo: RepoName,
    /// Each row of the Setup, in [`SetupRow`] order.
    pub rows: Vec<SetupCardRow>,
    /// No tests were found: the Checks row says "none found".
    pub no_tests: bool,
    /// Whether the card says "Agents may run this repository's own hooks and tools." (user-flow
    /// P5, D12, P5-R14, P5-C11): true for a repository its first Item connected, whose trust
    /// waits for its first start; false for one the user connected with a `repoSetup` doc,
    /// whose press said it. Absent (an older engine's card): true.
    #[serde(default = "says_the_trust")]
    #[ts(optional, as = "Option<bool>")]
    pub trust: bool,
}

/// An absent `trust` (a card stored before user-flow P5): the card says the sentence.
fn says_the_trust() -> bool {
    true
}

/// One row of the setup card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetupCardRow {
    /// The row.
    pub name: SetupRow,
    /// Its value, as the row's type in `RepoSetup` writes it.
    #[ts(type = "unknown")]
    pub value: Value,
    /// Where it comes from.
    pub source: RowSource,
    /// The file it was found in; only on a `found` row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file: Option<String>,
}

/// Where a row of the setup card comes from, as its chip says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RowSource {
    /// A built-in default (DEFAULT).
    Default,
    /// Read from a file of the repository (FOUND).
    Found,
    /// Proposed by the setup call (PROPOSED).
    Proposed,
    /// Nothing found: the row is empty, "set this or leave it".
    Empty,
    /// Set by the user in a `repoSetup` doc, over the proposal (SET HERE).
    SetHere,
    /// My defaults, the layer for every repository (MY DEFAULT, user-flow P4).
    MyDefault,
}

/// The line of a setup read that failed.
#[must_use]
pub(crate) fn could_not_read(repo: &RepoName, reason: &str) -> String {
    format!("could not read the setup of {repo}: {reason}")
}

/// Whether `question` is a setup card.
#[must_use]
pub(crate) fn is_setup_card(question: &Question) -> bool {
    matches!(question, Question::Choice { setup: Some(_), .. })
}

/// The card of `repo` in `state`, when it is asked.
pub(crate) fn card_of<'a>(state: &'a HudState, repo: &RepoName) -> Option<&'a Question> {
    state
        .questions
        .get(&QuestionId::of_setup(repo))
        .filter(|question| matches!(question, Question::Choice { setup: Some(card), .. } if card.repo == *repo))
}

/// The card of `repo` asked at `now`: the rows of the proposal the read gave, with the rows
/// of the repository's newest taken doc in `inbox` on top (SET HERE, Ruling R18), or, for a
/// read that failed with its line, the defaults, every row empty.
fn card(
    (repo, trust): (&RepoName, bool),
    read: Result<&SetupProposal, &str>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> Question {
    let (rows, no_tests, evidence) = match read {
        Ok(proposal) => {
            let shown = repo_setup::proposed_under_the_doc(proposal, inbox, repo);
            let rows = rows_of(&shown, false);
            let evidence = evidence_of(&rows, proposal.no_tests);
            (rows, proposal.no_tests, evidence)
        }
        Err(line) => (
            rows_of(&ResolvedSetup::defaults(), true),
            false,
            line.to_owned(),
        ),
    };
    Question::Choice {
        item: None,
        repo: Some(repo.to_string()),
        question: format!("{HOW}{repo}"),
        recommended: Some(LOOKS_RIGHT.to_owned()),
        why: None,
        evidence,
        options: vec![LOOKS_RIGHT.to_owned(), EDIT.to_owned()],
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: Some(SetupCard {
            repo: repo.clone(),
            rows,
            no_tests,
            trust,
        }),
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// What the card says it read: the files rows were found in, and no tests.
fn evidence_of(rows: &[SetupCardRow], no_tests: bool) -> String {
    let mut files: Vec<&str> = rows.iter().filter_map(|row| row.file.as_deref()).collect();
    files.sort_unstable();
    files.dedup();
    let found = if files.is_empty() {
        "nothing found in the repository's files".to_owned()
    } else {
        format!("found in {}", files.join(", "))
    };
    if no_tests {
        format!("{found}; no tests found")
    } else {
        found
    }
}

/// The card's rows of `setup`, in [`SetupRow`] order; `failed`: every row empty.
fn rows_of(setup: &ResolvedSetup, failed: bool) -> Vec<SetupCardRow> {
    fn row<T: Serialize>(name: SetupRow, shown: &Shown<T>, failed: bool) -> SetupCardRow {
        #[expect(
            clippy::expect_used,
            reason = "a Setup row is plain data (strings, numbers, lists, maps with text keys): \
                      its serialization cannot fail"
        )]
        let value = serde_json::to_value(&shown.value).expect("a Setup row serializes");
        let empty = match &value {
            Value::Null => true,
            Value::Array(values) => values.is_empty(),
            _ => false,
        };
        let (source, file) = match &shown.source {
            _ if failed => (RowSource::Empty, None),
            SetupSource::Found { file } => (RowSource::Found, Some(file.clone())),
            SetupSource::Proposed => (RowSource::Proposed, None),
            SetupSource::SetHere => (RowSource::SetHere, None),
            SetupSource::MyDefault => (RowSource::MyDefault, None),
            SetupSource::Default if empty => (RowSource::Empty, None),
            SetupSource::Default => (RowSource::Default, None),
        };
        SetupCardRow {
            name,
            value,
            source,
            file,
        }
    }
    vec![
        row(SetupRow::Install, &setup.install, failed),
        row(SetupRow::Checks, &setup.checks, failed),
        row(SetupRow::Parts, &setup.parts, failed),
        row(SetupRow::DevServer, &setup.dev_server, failed),
        row(SetupRow::FilesToCopy, &setup.files_to_copy, failed),
        row(SetupRow::PrTemplate, &setup.pr_template, failed),
        row(SetupRow::Reviewers, &setup.reviewers, failed),
        row(SetupRow::Board, &setup.board, failed),
        row(SetupRow::PermissionMode, &setup.permission_mode, failed),
        row(SetupRow::AllowList, &setup.allow_list, failed),
    ]
}

/// Whether the live batch's task can read a repository's Setup now: a batch that is booting
/// or open. The caller knows whether its Board commit has landed.
#[must_use]
pub(crate) fn a_task_reads(state: &HudState) -> bool {
    state.workspace.live().is_some()
}

/// A new entry of `repo` connected at `now`: `reading` when `reads`, with its read, else
/// `unset`; and the read of its push right (D13).
pub(crate) fn connect_one(
    next: &mut HudState,
    repo: RepoName,
    now: &Timestamp,
    reads: bool,
) -> Vec<Work> {
    let state = if reads {
        SetupState::Reading
    } else {
        SetupState::Unset
    };
    next.repos.insert(
        repo.clone(),
        RepoEntry {
            state,
            proposal: None,
            connected_at: now.clone(),
            failed: None,
            by_setup_doc: false,
            access: None,
        },
    );
    // D13: the push right is read at every connect, with or without a task to read the Setup.
    let access = Work::ReadAccess { repo: repo.clone() };
    if reads {
        vec![Work::ReadSetup { repo }, access]
    } else {
        vec![access]
    }
}

/// `entry` of `repo` read again: `reading`, its failure cleared; the read.
pub(crate) fn read_again(entry: &mut RepoEntry, repo: RepoName) -> Work {
    entry.state = SetupState::Reading;
    entry.failed = None;
    Work::ReadSetup { repo }
}

/// `patch` (decided on `state`) with each repository of its Items that has no entry connected
/// at `now`, and each `unset` repository of a new Item (one `state` does not hold) read again
/// (a repository whose Items wait for their clone connected unread: its landed clone reads
/// it, P5-R38),
/// its read in the work: the caller calls it only while the live Run's task reads
/// ([`a_task_reads`], its Board commit landed or this is it). `at_board`: the Board commit,
/// which first reads again each entry whose read never landed and asks again each card a new
/// Run dropped (see the module's doc).
#[must_use]
pub(crate) fn connected(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mut patch: Patch,
    (now, at_board): (&Timestamp, bool),
    whole: Option<&HudState>,
) -> Patch {
    let base = patch.state.as_ref().unwrap_or(state);
    // P5-R38: a repository whose Items wait for its clone (no machine holds one) is not read
    // before the clone lands: the read finds no clone and asks a failed card (Task 17 review
    // I1); the landed clone reads it (`clone_landed`).
    // No token before Start, and no read before a review item's clone: decided on the whole
    // workspace, so an issue batch's Item of the repository still reads it.
    let may_read = |repo: &RepoName| {
        !base
            .items
            .values()
            .any(|item| item.repo == repo.as_str() && super::dispatch::waits_for_a_clone(item))
            && !super::review_connect::read_held(base, whole, repo)
    };
    // A review item's repository is connected after Start, its clone first
    // (`review_connect::steps`).
    let wanted: BTreeSet<RepoName> = base
        .items
        .iter()
        .filter(|(_, item)| super::review_connect::connects_by_itself(item))
        .filter_map(|(id, item)| {
            let repo = item.repo_name()?;
            let unread = base.repos.get(&repo).is_none_or(|entry| {
                entry.state == SetupState::Unset && !state.items.contains_key(id)
            });
            unread.then_some(repo)
        })
        .collect();
    if wanted.is_empty() && !at_board {
        return patch;
    }
    let mut next = base.clone();
    if at_board {
        let in_the_run: BTreeSet<RepoName> = next
            .items
            .values()
            .filter(|item| super::review_start::may_connect(item))
            .filter_map(Item::repo_name)
            .collect();
        let repos: Vec<RepoName> = next.repos.keys().cloned().collect();
        for repo in repos {
            // A repository a new Item reads again below asks its card when that read lands.
            let shown = card_of(&next, &repo).is_some()
                || !in_the_run.contains(&repo)
                || wanted.contains(&repo);
            let Some(entry) = next.repos.get_mut(&repo) else {
                continue;
            };
            let trust = !entry.by_setup_doc;
            let card = match (entry.state, &entry.failed, &entry.proposal) {
                (SetupState::Reading, ..) | (SetupState::Unset, None, _) if !may_read(&repo) => {
                    entry.state = SetupState::Unset;
                    continue;
                }
                (SetupState::Reading, ..) | (SetupState::Unset, None, _) => {
                    patch.work.push(read_again(entry, repo));
                    continue;
                }
                (SetupState::Unset, Some(reason), _) if !shown => card(
                    (&repo, trust),
                    Err(&could_not_read(&repo, reason)),
                    inbox,
                    now,
                ),
                (SetupState::Proposed, _, Some(proposal)) if !shown => {
                    card((&repo, trust), Ok(proposal), inbox, now)
                }
                _ => continue,
            };
            let id = QuestionId::of_setup(&repo);
            next.questions.insert(id.clone(), card);
            patch.asked.push(id);
        }
    }
    for repo in wanted {
        let reads = may_read(&repo);
        match next.repos.get_mut(&repo) {
            Some(entry) if entry.state == SetupState::Unset && reads => {
                patch.work.push(read_again(entry, repo));
            }
            Some(_) => {}
            None => patch.work.extend(connect_one(&mut next, repo, now, reads)),
        }
    }
    if next != *patch.state.as_ref().unwrap_or(state) {
        patch.state = Some(next);
    }
    patch
}

/// What a taken `repoSetup` doc of `repo` setting `rows` does to `state` at `now` (Ruling
/// R15; `reads`: the live Run's task reads now, else the next Board commit does; a Tie whose
/// clone is still to come reads at its landing, [`clone_landed`]). An empty doc
/// ("Set up") connects a repository with no entry, and reads again one that is `unset` (a read
/// that failed, R12); it confirms nothing. A doc that sets or clears a row confirms a
/// repository that is not confirmed (connecting one with no entry, its read sent too, whose
/// proposal then lands under the doc) and takes its card away. None when it changes nothing.
#[must_use]
pub(crate) fn doc_taken(
    state: &HudState,
    repo: &RepoName,
    rows: &RepoSetup,
    (now, reads, remote): (&Timestamp, bool, bool),
    (machines, clones): (&[Machine], &[CloneCandidate]),
) -> Option<(HudState, Vec<Work>)> {
    // P5-C13: a remote device's connect is no trust consent.
    let consents = !remote && !state.repos.contains_key(repo);
    let tie = rows.machines.clone().unwrap_or_default();
    let tie_work = tie_work(repo, &tie, (machines, clones), consents);
    // Task 17 review I1: while the clone is still to come (the Tie clones it and no tied machine
    // holds one), a read now finds none and asks a failed card: the landed clone reads instead.
    let clone_pending = tie_work
        .iter()
        .any(|piece| matches!(piece, Work::CloneRepo { .. }))
        && !tied_machines(&tie, machines).iter().any(|host| {
            clones
                .iter()
                .any(|clone| clone.host == *host && clone.repo == *repo)
        });
    let reads = reads && !clone_pending;
    let Some((next, mut work)) = connect_or_confirm(state, repo, rows, (now, reads), !remote)
    else {
        return (!tie_work.is_empty()).then(|| (state.clone(), tie_work));
    };
    work.extend(tie_work);
    Some((next, work))
}

/// Whether `rows` set or clear a row that confirms a repository: any row but the Tie (P5-C10:
/// a connect whose only row is `machines` still reads the Setup and asks the card).
fn sets_a_row(rows: &RepoSetup) -> bool {
    RepoSetup {
        machines: None,
        ..rows.clone()
    } != RepoSetup::default()
}

/// The work a taken doc's Tie `tie` of `repo` sends (D11, D12): on each tied machine
/// (`repo_setup::tied_machines`: listed, ticked and up, so never an unticked one) that holds
/// the clone, its trust entry when `trust` (the doc connects the repository: the user's
/// consent, P5-R14); on each machine of an `Order` that has none, its clone. `All` runs where
/// the clones are (Review Focus 4), and clones on one machine only when no machine holds one
/// (`repo_setup::all_clones_on`, P5-R33).
fn tie_work(
    repo: &RepoName,
    tie: &MachineTie,
    (machines, clones): (&[Machine], &[CloneCandidate]),
    trust: bool,
) -> Vec<Work> {
    let holds = |host: &HostName| {
        clones
            .iter()
            .any(|clone| clone.host == *host && clone.repo == *repo)
    };
    let clone = |host| Work::CloneRepo {
        repo: repo.clone(),
        host,
    };
    let mut work: Vec<Work> = tied_machines(tie, machines)
        .into_iter()
        .filter_map(|host| {
            if holds(&host) {
                trust.then(|| Work::TrustAtConnect {
                    repo: repo.clone(),
                    host,
                })
            } else {
                matches!(tie, MachineTie::Order(_)).then(|| clone(host))
            }
        })
        .collect();
    if matches!(tie, MachineTie::All) {
        work.extend(all_clones_on(machines, holds).map(clone));
    }
    work
}

/// [`doc_taken`]'s connect and confirm (Ruling R15), without its Tie's work.
fn connect_or_confirm(
    state: &HudState,
    repo: &RepoName,
    rows: &RepoSetup,
    (now, reads): (&Timestamp, bool),
    consents: bool,
) -> Option<(HudState, Vec<Work>)> {
    let sets_a_row = sets_a_row(rows);
    let mut next = state.clone();
    let mut work = Vec::new();
    match next.repos.get_mut(repo) {
        Some(entry) if entry.state == SetupState::Confirmed => return None,
        Some(entry) if !sets_a_row => {
            if entry.state != SetupState::Unset || !reads {
                return None;
            }
            work.push(read_again(entry, repo.clone()));
        }
        Some(_) => {}
        // A doc that sets rows confirms the repository it connects, which is not read (its
        // rows are the user's own); one that sets none is read now, or at the Board commit.
        None => {
            work.extend(connect_one(
                &mut next,
                repo.clone(),
                now,
                reads && !sets_a_row,
            ));
            if let Some(entry) = next.repos.get_mut(repo) {
                entry.by_setup_doc = consents;
            }
        }
    }
    if sets_a_row {
        confirm(&mut next, repo);
        if card_of(&next, repo).is_some() {
            next.questions.remove(&QuestionId::of_setup(repo));
        }
    }
    Some((next, work))
}

/// `state` with `repo`'s push right `access` read at its connect (D13, [`Work::ReadAccess`]):
/// the snapshot's `repos[].access`. None when it changes nothing: the same right, or a
/// repository no longer connected.
#[must_use]
pub(crate) fn access_read(
    state: &HudState,
    repo: &RepoName,
    access: RepoAccess,
) -> Option<HudState> {
    let entry = state.repos.get(repo)?;
    if entry.access == Some(access) {
        return None;
    }
    let mut next = state.clone();
    if let Some(entry) = next.repos.get_mut(repo) {
        entry.access = Some(access);
    }
    Some(next)
}

/// The push right reads of each connected repository whose right is unknown (P5-C15): what
/// the engine's start and GitHub's turn back to `ok` send, once each.
#[must_use]
pub(crate) fn unknown_access(state: &HudState) -> Vec<Work> {
    state
        .repos
        .iter()
        .filter(|(_, entry)| entry.access.is_none())
        .map(|(repo, _)| Work::ReadAccess { repo: repo.clone() })
        .collect()
}

/// What a clone of `repo` that Jarvis made and a scan found commits (D11): an `unset` entry
/// (its read never ran, or failed, perhaps for want of a clone) is read again when a task
/// reads now (`reads`), else its failure is cleared, so the next Board commit reads it. None
/// for any other entry.
#[must_use]
pub(crate) fn clone_landed(state: &HudState, repo: &RepoName, reads: bool) -> Option<Patch> {
    let entry = state.repos.get(repo)?;
    if entry.state != SetupState::Unset || (!reads && entry.failed.is_none()) {
        return None;
    }
    let mut next = state.clone();
    let entry = next.repos.get_mut(repo)?;
    let work = if reads {
        vec![read_again(entry, repo.clone())]
    } else {
        entry.failed = None;
        Vec::new()
    };
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// `repo`'s entry in `next` confirmed: its Items may start. A restart the setup held (an old
/// store's Worker that failed into its escalation, a `retry`) loses the hold's line, as a
/// repository's answered card releases it (Ruling 3C-P14): a `blocked` Item's becomes
/// [`REPO_ANSWERED_RETRY`], the start only a `retry` makes; one that follows a PR's becomes
/// `""`. A `todo` Item's is the dispatch's to write.
fn confirm(next: &mut HudState, repo: &RepoName) {
    if let Some(entry) = next.repos.get_mut(repo) {
        entry.state = SetupState::Confirmed;
    }
    for item in next.items.values_mut().filter(|item| {
        item.repo == repo.as_str()
            && !has_live_worker(item)
            && item.next.as_deref() == Some(WAITS_FOR_THE_SETUP)
    }) {
        if item.class == Class::Blocked {
            item.next = Some(REPO_ANSWERED_RETRY.to_owned());
        } else if item.class.follows_a_pr() {
            item.next = Some(String::new());
        }
    }
}

/// `proposal` with Board words when it has none (issue #30): the words of the Status options a
/// live batch that holds `repo` read of its project's board (`Batch::status_options`,
/// [`repo_setup::board_from_options`]), `proposed`, so the card asks them; else as it is. A
/// project with none of the four words proposes none.
fn with_board_words(proposal: &SetupProposal, state: &HudState, repo: &RepoName) -> SetupProposal {
    let mut proposal = proposal.clone();
    if proposal.setup.board.is_some() {
        return proposal;
    }
    let board = state
        .workspace
        .batches
        .values()
        .filter(|batch| batch.is_live() && batch.repos.contains(repo.as_str()))
        .find_map(|batch| repo_setup::board_from_options(&batch.status_options));
    if let Some(board) = board {
        proposal.setup.board = Some(board);
        proposal
            .sources
            .insert(SetupRow::Board, SetupSource::Proposed);
    }
    proposal
}

/// What the read of `repo`'s Setup commits against `state` and `inbox` at `now` (see the
/// module's doc): on a `reading` entry the proposal and its card, or the failure. On a
/// `confirmed` entry (Looks right or a doc came while it was read; Ruling R18) the proposal
/// is stored quietly when it runs no other command than the confirmed layers resolve to;
/// else the repository is `proposed` again and its card asks, the doc's rows on top, so no
/// command the user never saw runs. None otherwise (a read that came twice).
#[must_use]
pub(crate) fn setup_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    outcome: &Result<SetupProposal, String>,
    now: &Timestamp,
) -> Option<Patch> {
    let entry = state.repos.get(repo)?;
    if entry.state == SetupState::Confirmed {
        let Ok(proposal) = outcome else {
            return None;
        };
        if entry.proposal.as_ref() == Some(proposal) {
            return None;
        }
        let mut next = state.clone();
        next.repos.get_mut(repo)?.proposal = Some(proposal.clone());
        let before = repo_setup::setup_of(state, inbox, repo.as_str());
        let after = repo_setup::setup_of(&next, inbox, repo.as_str());
        if repo_setup::same_commands(&before, &after) {
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        next.repos.get_mut(repo)?.state = SetupState::Proposed;
        let id = QuestionId::of_setup(repo);
        let trust = !entry.by_setup_doc;
        next.questions
            .insert(id.clone(), card((repo, trust), Ok(proposal), inbox, now));
        return Some(Patch {
            state: Some(next),
            asked: vec![id],
            ..Patch::default()
        });
    }
    if entry.state != SetupState::Reading {
        return None;
    }
    let mut next = state.clone();
    let entry = next.repos.get_mut(repo)?;
    let trust = !entry.by_setup_doc;
    let question = match outcome {
        Ok(proposal) => {
            let proposal = with_board_words(proposal, state, repo);
            entry.state = SetupState::Proposed;
            entry.proposal = Some(proposal.clone());
            card((repo, trust), Ok(&proposal), inbox, now)
        }
        Err(reason) => {
            entry.state = SetupState::Unset;
            entry.failed = Some(reason.clone());
            let line = could_not_read(repo, reason);
            for item in next
                .items
                .values_mut()
                .filter(|item| item.repo == repo.as_str())
            {
                item.add_line(now, line.clone());
            }
            card((repo, trust), Err(&line), inbox, now)
        }
    };
    let id = QuestionId::of_setup(repo);
    next.questions.insert(id.clone(), question);
    Some(Patch {
        state: Some(next),
        asked: vec![id],
        ..Patch::default()
    })
}

/// Whether the Question `id`, gone from `state`, was the card of a repository a `repoSetup`
/// doc confirmed: confirmed, with a taken doc in `inbox` that sets or clears a row (not a
/// Looks right whose card a new Run dropped). An answer to it is taken with
/// [`CONFIRMED_IN_SETTINGS`].
#[must_use]
pub(crate) fn confirmed_in_settings(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &QuestionId,
) -> bool {
    !state.questions.contains_key(id)
        && state.repos.iter().any(|(repo, entry)| {
            entry.state == SetupState::Confirmed
                && QuestionId::of_setup(repo) == *id
                && inbox.values().any(|doc| {
                    doc.done_at().is_some()
                        && doc
                            .repo_setup()
                            .is_some_and(|(named, rows)| named == *repo && sets_a_row(rows))
                })
        })
}

/// What the answer `doc` (id `id`) to the setup card `question` (`asked`, as it was asked)
/// does at `now`: Looks right confirms the repository, whatever its read did since; Edit
/// asks the card again in place, so it stays open; a clarify is taken, nothing else; other
/// text is noted [`ANSWER_LOOKS_RIGHT_OR_EDIT`] and the card asked again in place. A card of a
/// repository confirmed already (another device's Looks right) is [`SUPERSEDED`].
/// Needs no Run: the entry is the repository's, and the next dispatch reads it.
#[must_use]
pub(crate) fn take_setup_answer(
    state: &HudState,
    (id, doc): (&InboxId, &InboxDoc),
    question: &QuestionId,
    asked: &Question,
    now: &Timestamp,
) -> Taking {
    let (
        InboxDoc::Answer {
            answer, clarify, ..
        },
        Question::Choice {
            setup: Some(card), ..
        },
    ) = (doc, asked)
    else {
        return noted(id, doc, now, None);
    };
    let entry = state.repos.get(&card.repo).map(|entry| entry.state);
    if entry.is_none_or(|entry| entry == SetupState::Confirmed) {
        return noted(id, doc, now, Some(SUPERSEDED));
    }
    if *clarify {
        return noted(id, doc, now, None);
    }
    let said = answer.trim();
    let mut next = state.clone();
    let note = if said.eq_ignore_ascii_case(LOOKS_RIGHT) {
        confirm(&mut next, &card.repo);
        None
    } else {
        if let Some(open) = next.questions.get_mut(question) {
            open.ask_again(now);
        }
        (!said.eq_ignore_ascii_case(EDIT)).then(|| ANSWER_LOOKS_RIGHT_OR_EDIT.to_owned())
    };
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, now, note),
        ..Patch::default()
    })
}

/// States the tests of other modules build on.
#[cfg(test)]
pub(crate) mod examples {
    use super::{RepoAccess, RepoEntry, RepoName, SetupState};
    use crate::domain::HudState;
    use crate::domain::examples::at;
    use crate::domain::review::{ReviewSetup, ReviewerSpec};

    /// The repositories the tests name.
    pub(crate) const REPOS: [&str; 3] = ["acme/demo", "acme/api", "globex/api"];

    /// `state` with each repository of [`REPOS`] connected and confirmed, with no proposal:
    /// their Items may start on the defaults.
    pub(crate) fn confirm_all(state: &mut HudState) {
        for repo in REPOS {
            state.repos.insert(
                RepoName::new(repo).unwrap(),
                RepoEntry {
                    state: SetupState::Confirmed,
                    proposal: None,
                    connected_at: at("2026-11-01T09:00:00.000Z"),
                    failed: None,
                    by_setup_doc: false,
                    access: Some(RepoAccess::Write),
                },
            );
        }
    }

    /// `inbox` with each repository of [`REPOS`] whose Review step (step 9 of its flows, user-flow
    /// P4) runs `reviewers` (the rest stays the defaults). The Run's rules tests begin with none
    /// (`rules::tests::support::begin`): their Items go from the checks to the QA or the
    /// publish as before the Review step; its own tests set a reviewer.
    pub(crate) fn review_by(
        inbox: &mut std::collections::BTreeMap<crate::domain::InboxId, crate::domain::InboxDoc>,
        reviewers: &[ReviewerSpec],
    ) {
        let review = ReviewSetup {
            reviewers: reviewers.to_vec(),
            ..ReviewSetup::default()
        };
        for repo in REPOS {
            crate::domain::examples::set_flows(
                inbox,
                repo,
                serde_json::json!({ "review": review }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::examples::at;
    use crate::domain::repo_setup::{Command, DevServer, Part};

    /// What a read of a monorepo with no tests proposes: `npm ci` found in
    /// `package-lock.json`, the part `apps/web` with a dev server the call proposed.
    fn monorepo() -> SetupProposal {
        let mut proposal = SetupProposal {
            no_tests: true,
            ..SetupProposal::default()
        };
        proposal.setup.install = Some(Command::parse("npm ci").unwrap());
        proposal.setup.parts = Some(vec![Part {
            path: "apps/web".to_owned(),
            checks: Vec::new(),
            dev_server: Some(DevServer {
                command: Command::parse("npm run dev --workspace web").unwrap(),
                port: 5173,
                worker_ports: 5183,
                start_timeout_secs: crate::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS,
            }),
        }]);
        proposal.sources.insert(
            SetupRow::Install,
            SetupSource::Found {
                file: "package-lock.json".to_owned(),
            },
        );
        proposal
    }

    fn sample() -> Value {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice-setup.json"
        ))
        .unwrap()
    }

    /// The sample is the card the engine asks: each row of the proposal over the defaults,
    /// in `SetupRow` order, and it round-trips as written.
    #[test]
    fn the_card_of_a_proposal_is_the_sample() {
        let repo = RepoName::new("acme/demo").unwrap();
        let asked = card(
            (&repo, true),
            Ok(&monorepo()),
            &BTreeMap::new(),
            &at("2026-11-18T09:30:00.000Z"),
        );
        assert_eq!(serde_json::to_value(&asked).unwrap(), sample());
        let read: Question = serde_json::from_value(sample()).unwrap();
        assert_eq!(read, asked);
        assert!(is_setup_card(&read));
    }

    /// A card with nothing found says so; one with no file found names none.
    #[test]
    fn the_evidence_names_the_files_read() {
        let repo = RepoName::new("acme/demo").unwrap();
        let Question::Choice { evidence, .. } = card(
            (&repo, true),
            Ok(&SetupProposal::default()),
            &BTreeMap::new(),
            &at("2026-11-18T09:30:00.000Z"),
        ) else {
            unreachable!("a choice");
        };
        assert_eq!(evidence, "nothing found in the repository's files");
    }

    fn machine(name: &str, ticked: bool) -> Machine {
        Machine {
            name: HostName::new(name).unwrap(),
            agents_at_once: 1,
            up: true,
            ticked,
            account: crate::domain::host::AccountFit::Same,
            low: None,
        }
    }

    /// Desktop and Laptop ticked, Ubuntu not.
    fn three() -> Vec<Machine> {
        vec![
            machine("Desktop", true),
            machine("Laptop", true),
            machine("Ubuntu", false),
        ]
    }

    /// acme/demo's clone on each of `hosts`.
    fn clones_on(hosts: &[&str]) -> Vec<CloneCandidate> {
        hosts
            .iter()
            .map(|host| CloneCandidate {
                repo: RepoName::new("acme/demo").unwrap(),
                folder: "demo".to_owned(),
                host: HostName::new(*host).unwrap(),
            })
            .collect()
    }

    fn rows(value: serde_json::Value) -> RepoSetup {
        serde_json::from_value(value).unwrap()
    }

    fn demo() -> RepoName {
        RepoName::new("acme/demo").unwrap()
    }

    fn now() -> Timestamp {
        at("2026-11-28T10:00:00.000Z")
    }

    fn trusts(work: &[Work]) -> Vec<&str> {
        work.iter()
            .filter_map(|piece| match piece {
                Work::TrustAtConnect { host, .. } => Some(host.as_str()),
                _ => None,
            })
            .collect()
    }

    fn clones(work: &[Work]) -> Vec<&str> {
        work.iter()
            .filter_map(|piece| match piece {
                Work::CloneRepo { host, .. } => Some(host.as_str()),
                _ => None,
            })
            .collect()
    }

    /// D12, P5-R14: a connect the user made (a `repoSetup` doc) is the trust consent: the
    /// entry is written at once on each tied, ticked machine that holds the clone, never on an
    /// unticked one; the repository remembers that its connect was the user's.
    #[test]
    fn a_connect_by_a_repo_setup_doc_writes_the_trust_entry_on_each_tied_ticked_machine() {
        let state = HudState::default();
        let machines = three();
        let held = clones_on(&["Desktop", "Laptop", "Ubuntu"]);
        let (next, work) = doc_taken(
            &state,
            &demo(),
            &RepoSetup::default(),
            (&now(), true, false),
            (&machines, &held),
        )
        .unwrap();
        assert_eq!(trusts(&work), ["Desktop", "Laptop"]);
        assert!(next.repos[&demo()].by_setup_doc);
        // A later doc of a connected repository is no new consent: no trust write.
        let (_, again) = doc_taken(
            &next,
            &demo(),
            &rows(json!({"machines": {"kind": "order", "machines": ["Laptop"]}})),
            (&now(), true, false),
            (&machines, &held),
        )
        .unwrap_or_default();
        assert_eq!(trusts(&again), Vec::<&str>::new());
    }

    /// P5-C13: a connect from a remote device is no trust consent: no trust entry is written,
    /// the entry is not `bySetupDoc`, and its card says the sentence (the first start writes
    /// the entry).
    #[test]
    fn a_connect_by_a_remote_device_writes_no_trust_and_its_card_says_the_sentence() {
        let (next, work) = doc_taken(
            &HudState::default(),
            &demo(),
            &RepoSetup::default(),
            (&now(), true, true),
            (&three(), &clones_on(&["Desktop"])),
        )
        .unwrap();
        assert_eq!(trusts(&work), Vec::<&str>::new());
        assert!(!next.repos[&demo()].by_setup_doc);
        let patch = setup_read(
            &next,
            &BTreeMap::new(),
            &demo(),
            &Ok(SetupProposal::default()),
            &now(),
        )
        .unwrap();
        match &patch.state.unwrap().questions[&QuestionId::of_setup(&demo())] {
            Question::Choice {
                setup: Some(card), ..
            } => assert!(card.trust),
            other => panic!("{other:?}"),
        }
    }

    /// D11: a Tie to a machine that has no clone sends its clone; a machine that has one, and
    /// the default `All`, clone nothing.
    #[test]
    fn a_tie_to_a_machine_without_the_clone_sends_its_clone() {
        let machines = three();
        let on_desktop = clones_on(&["Desktop"]);
        let order = rows(json!({"machines": {"kind": "order", "machines": ["Laptop", "Desktop"]}}));
        let (_, work) = doc_taken(
            &HudState::default(),
            &demo(),
            &order,
            (&now(), true, false),
            (&machines, &on_desktop),
        )
        .unwrap();
        assert_eq!(clones(&work), ["Laptop"]);
        assert_eq!(
            trusts(&work),
            ["Desktop"],
            "the clone that is there is trusted"
        );
        // On a confirmed repository too: a Tie that changes clones where it now needs one.
        let mut confirmed = HudState::default();
        examples::confirm_all(&mut confirmed);
        let (_, work) = doc_taken(
            &confirmed,
            &demo(),
            &order,
            (&now(), true, false),
            (&machines, &on_desktop),
        )
        .unwrap();
        assert_eq!(clones(&work), ["Laptop"]);
        let (_, all) = doc_taken(
            &HudState::default(),
            &demo(),
            &RepoSetup::default(),
            (&now(), true, false),
            (&machines, &on_desktop),
        )
        .unwrap();
        assert_eq!(clones(&all), Vec::<&str>::new());
    }

    /// A connect doc of `repo` with the Tie `All` (no chip ticked) over `machines` and `held`.
    fn all_connect(machines: &[Machine], held: &[CloneCandidate]) -> (HudState, Vec<Work>) {
        doc_taken(
            &HudState::default(),
            &demo(),
            &RepoSetup::default(),
            (&now(), true, false),
            (machines, held),
        )
        .unwrap()
    }

    /// P5-R33 (A9): under `All`, a repository no listed machine holds is cloned on one
    /// machine: the first ticked machine in order that is up, and no other.
    #[test]
    fn all_with_no_clone_anywhere_clones_on_the_first_ticked_up_machine() {
        let (_, work) = all_connect(&three(), &[]);
        assert_eq!(clones(&work), ["Desktop"]);
        let mut down = three();
        down[0].up = false;
        let (_, work) = all_connect(&down, &[]);
        assert_eq!(clones(&work), ["Laptop"]);
    }

    /// P5-R33: under `All`, a clone on a machine that is down is still the clone: nothing is
    /// cloned elsewhere, and its Items wait for that machine.
    #[test]
    fn all_with_a_clone_on_a_down_machine_clones_nothing() {
        let mut down = three();
        down[0].up = false;
        let (_, work) = all_connect(&down, &clones_on(&["Desktop"]));
        assert_eq!(clones(&work), Vec::<&str>::new());
    }

    /// P5-R33: under `All`, a clone on one machine is the one: no second copy on another.
    /// A clone on an unticked machine counts too (its Items wait AGENTS OFF until the user
    /// ticks it or sets an `Order`): the fix wave's reading of A9's "any listed machine".
    #[test]
    fn all_with_a_clone_on_one_machine_clones_on_no_other() {
        let (_, work) = all_connect(&three(), &clones_on(&["Laptop"]));
        assert_eq!(clones(&work), Vec::<&str>::new());
        let (_, work) = all_connect(&three(), &clones_on(&["Ubuntu"]));
        assert_eq!(clones(&work), Vec::<&str>::new());
    }

    /// P5-R33, final review I1: a link pasted on the Repositories screen with no machine chip
    /// ticked (the Tie `All`) ends with a clone and, once it lands, a Setup read.
    #[test]
    fn a_pasted_link_with_no_chip_ends_with_a_clone_and_a_setup_read() {
        let (next, work) = all_connect(&three(), &[]);
        assert_eq!(clones(&work), ["Desktop"]);
        assert!(
            !work.contains(&Work::ReadSetup { repo: demo() }),
            "{work:?}"
        );
        let landed = clone_landed(&next, &demo(), true).unwrap();
        assert_eq!(landed.work, vec![Work::ReadSetup { repo: demo() }]);
    }

    /// Global Constraints, Review Focus 1: nothing changes on a machine that is not ticked: no
    /// clone and no trust write goes to it, whatever the Tie names.
    #[test]
    fn no_clone_goes_to_an_unticked_machine() {
        let machines = three();
        let order = rows(json!({"machines": {"kind": "order", "machines": ["Ubuntu"]}}));
        let (_, work) = doc_taken(
            &HudState::default(),
            &demo(),
            &order,
            (&now(), true, false),
            (&machines, &[]),
        )
        .unwrap();
        assert_eq!(clones(&work), Vec::<&str>::new());
        assert_eq!(trusts(&work), Vec::<&str>::new());
    }

    /// P5-C10: `machines` is no row that confirms: a connect doc whose only row is the Tie
    /// reads the Setup and asks the card.
    #[test]
    fn a_connect_doc_whose_only_row_is_the_tie_still_reads_the_setup() {
        let order = rows(json!({"machines": {"kind": "order", "machines": ["Desktop"]}}));
        let (next, work) = doc_taken(
            &HudState::default(),
            &demo(),
            &order,
            (&now(), true, false),
            (&three(), &clones_on(&["Desktop"])),
        )
        .unwrap();
        assert_eq!(next.repos[&demo()].state, SetupState::Reading);
        assert!(work.contains(&Work::ReadSetup { repo: demo() }));
    }

    /// Task 17 review I1: a connect whose Tie sends a clone, with no tied machine holding one,
    /// does not read before the clone lands (that read finds no clone and asks a failed card
    /// whose Looks right would confirm an empty Setup). The entry is `unset` with no failure, and
    /// the landed clone reads it.
    #[test]
    fn a_connect_that_clones_reads_the_setup_after_the_clone() {
        let order = rows(json!({"machines": {"kind": "order", "machines": ["Desktop"]}}));
        let (next, work) = doc_taken(
            &HudState::default(),
            &demo(),
            &order,
            (&now(), true, false),
            (&three(), &clones_on(&["Laptop"])),
        )
        .unwrap();
        assert!(work.contains(&Work::CloneRepo {
            repo: demo(),
            host: HostName::new("Desktop").unwrap()
        }));
        assert!(
            !work.contains(&Work::ReadSetup { repo: demo() }),
            "{work:?}"
        );
        assert_eq!(next.repos[&demo()].state, SetupState::Unset);
        assert_eq!(next.repos[&demo()].failed, None);

        let landed = clone_landed(&next, &demo(), true).unwrap();
        assert_eq!(landed.work, vec![Work::ReadSetup { repo: demo() }]);
        assert_eq!(
            landed.state.unwrap().repos[&demo()].state,
            SetupState::Reading
        );
    }

    /// D12, P5-R14: a repository its first Item connected gets no trust write at the connect:
    /// its trust waits for the first start, as before.
    #[test]
    fn a_repository_its_first_item_connected_gets_no_trust_before_its_first_start() {
        let mut state = HudState::default();
        let item = crate::domain::carry::examples::item("acme/demo", 1, "todo");
        state
            .items
            .insert(crate::domain::ItemId::new("acme-demo-1").unwrap(), item);
        let patch = connected(
            &HudState::default(),
            &BTreeMap::new(),
            Patch {
                state: Some(state),
                ..Patch::default()
            },
            (&now(), false),
            None,
        );
        let next = patch.state.unwrap();
        assert!(!next.repos[&demo()].by_setup_doc);
        assert_eq!(trusts(&patch.work), Vec::<&str>::new());
        assert_eq!(
            patch.work,
            vec![
                Work::ReadSetup { repo: demo() },
                Work::ReadAccess { repo: demo() }
            ]
        );
    }

    /// P5-R14, D13: an issue link in Add work makes a loose Item, which connects its
    /// repository by itself: its push right is read, and no trust entry is written (the trust
    /// waits for the first start).
    #[test]
    fn an_add_work_issue_link_connects_with_no_trust_write() {
        let mut state = HudState::default();
        let item = crate::domain::carry::examples::item("acme/demo", 17, "todo");
        state
            .items
            .insert(crate::domain::ItemId::new("acme-demo-17").unwrap(), item);
        let patch = connected(
            &HudState::default(),
            &BTreeMap::new(),
            Patch {
                state: Some(state),
                ..Patch::default()
            },
            (&now(), false),
            None,
        );
        assert!(patch.work.contains(&Work::ReadAccess { repo: demo() }));
        assert_eq!(trusts(&patch.work), Vec::<&str>::new());
        assert!(!patch.state.unwrap().repos[&demo()].by_setup_doc);
    }

    /// P5-R38: an Item that connects a repository no machine holds connects it unread: the read
    /// would find no clone and ask a failed card; the landed clone reads it (`clone_landed`).
    #[test]
    fn an_item_of_a_repository_no_machine_holds_connects_it_unread() {
        let mut state = HudState::default();
        let mut item = crate::domain::carry::examples::item("acme/demo", 17, "todo");
        item.tier = None;
        item.next = Some(crate::domain::dispatch::WAITS_FOR_A_CLONE.to_owned());
        state
            .items
            .insert(crate::domain::ItemId::new("acme-demo-17").unwrap(), item);
        let patch = connected(
            &HudState::default(),
            &BTreeMap::new(),
            Patch {
                state: Some(state),
                ..Patch::default()
            },
            (&now(), false),
            None,
        );
        assert_eq!(patch.work, vec![Work::ReadAccess { repo: demo() }]);
        let next = patch.state.unwrap();
        assert_eq!(next.repos[&demo()].state, SetupState::Unset);
        assert_eq!(next.repos[&demo()].failed, None);
        let landed = clone_landed(&next, &demo(), true).unwrap();
        assert_eq!(landed.work, vec![Work::ReadSetup { repo: demo() }]);
    }

    /// D13: a connect by a `repoSetup` doc reads the push right at once, with no batch to read
    /// the Setup (the first launch's Repositories screen); a doc of a connected repository
    /// reads it no more.
    #[test]
    fn a_connect_reads_the_push_right() {
        let (next, work) = doc_taken(
            &HudState::default(),
            &demo(),
            &RepoSetup::default(),
            (&now(), false, false),
            (&three(), &clones_on(&["Desktop"])),
        )
        .unwrap();
        assert!(
            work.contains(&Work::ReadAccess { repo: demo() }),
            "{work:?}"
        );
        assert_eq!(next.repos[&demo()].access, None, "not read yet");
        let again = doc_taken(
            &next,
            &demo(),
            &rows(json!({"install": "npm ci"})),
            (&now(), false, false),
            (&three(), &clones_on(&["Desktop"])),
        )
        .map(|(_, work)| work)
        .unwrap_or_default();
        assert!(!again.contains(&Work::ReadAccess { repo: demo() }));
    }

    /// P5-C15: at the engine's start and when GitHub's state turns `ok` again, each connected
    /// repository whose push right is unknown is read again, once; one whose right is known
    /// is not.
    #[test]
    fn each_repository_with_no_known_push_right_is_read_again() {
        let mut state = HudState::default();
        examples::confirm_all(&mut state);
        let api = RepoName::new("acme/api").unwrap();
        if let Some(entry) = state.repos.get_mut(&api) {
            entry.access = None;
        }
        assert_eq!(unknown_access(&state), vec![Work::ReadAccess { repo: api }]);
    }

    /// D13: the push right read lands on its repository's entry: `read` is "read only: Jarvis
    /// cannot open a PR here"; the same right again, or a repository no longer connected,
    /// changes nothing.
    #[test]
    fn a_read_push_right_is_kept_on_the_repository() {
        let (state, _) = doc_taken(
            &HudState::default(),
            &demo(),
            &RepoSetup::default(),
            (&now(), false, false),
            (&three(), &[]),
        )
        .unwrap();
        let next = access_read(&state, &demo(), RepoAccess::Read).unwrap();
        assert_eq!(next.repos[&demo()].access, Some(RepoAccess::Read));
        assert_eq!(access_read(&next, &demo(), RepoAccess::Read), None);
        let gone = RepoName::new("acme/gone").unwrap();
        assert_eq!(access_read(&next, &gone, RepoAccess::Write), None);
    }

    /// D12, P5-C11: the card of a repository its first Item connected says "Agents may run
    /// this repository's own hooks and tools." (`trust` true); one the user connected with a
    /// doc said it beside the press, and its card does not (`trust` false).
    #[test]
    fn its_setup_card_carries_the_trust_sentence() {
        let trust_of = |by_setup_doc: bool| {
            let mut state = HudState::default();
            state.repos.insert(
                demo(),
                RepoEntry {
                    state: SetupState::Reading,
                    proposal: None,
                    connected_at: now(),
                    failed: None,
                    by_setup_doc,
                    access: None,
                },
            );
            let patch = setup_read(
                &state,
                &BTreeMap::new(),
                &demo(),
                &Ok(SetupProposal::default()),
                &now(),
            )
            .unwrap();
            let next = patch.state.unwrap();
            match &next.questions[&QuestionId::of_setup(&demo())] {
                Question::Choice {
                    setup: Some(card), ..
                } => card.trust,
                other => panic!("{other:?}"),
            }
        };
        assert!(trust_of(false), "its first Item connected it");
        assert!(!trust_of(true), "the user connected it");
        let old: SetupCard =
            serde_json::from_value(json!({"repo": "acme/demo", "rows": [], "noTests": false}))
                .unwrap();
        assert!(old.trust, "an older card says the sentence");
    }

    /// D11: a clone that landed reads again a Setup whose read failed (for want of a clone),
    /// at once while a task reads, else at the next Board commit (its failure cleared).
    #[test]
    fn a_landed_clone_reads_a_failed_setup_again() {
        let mut state = HudState::default();
        state.repos.insert(
            demo(),
            RepoEntry {
                state: SetupState::Unset,
                proposal: None,
                connected_at: now(),
                failed: Some("no host holds a clone".to_owned()),
                by_setup_doc: true,
                access: None,
            },
        );
        let patch = clone_landed(&state, &demo(), true).unwrap();
        assert_eq!(patch.work, vec![Work::ReadSetup { repo: demo() }]);
        assert_eq!(
            patch.state.unwrap().repos[&demo()].state,
            SetupState::Reading
        );
        let later = clone_landed(&state, &demo(), false).unwrap();
        assert_eq!(later.work, Vec::new());
        assert_eq!(later.state.unwrap().repos[&demo()].failed, None);
        let mut confirmed = HudState::default();
        examples::confirm_all(&mut confirmed);
        assert_eq!(clone_landed(&confirmed, &demo(), true), None);
    }

    #[test]
    fn the_card_id_names_the_repository() {
        let repo = RepoName::new("acme/demo").unwrap();
        assert_eq!(QuestionId::of_setup(&repo).as_str(), "setup-acme--demo");
        // Ruling R14: owners hold no `--`, so two repositories never share an id.
        assert_ne!(
            QuestionId::of_setup(&RepoName::new("a-b/c").unwrap()),
            QuestionId::of_setup(&RepoName::new("a/b-c").unwrap())
        );
        assert_eq!(
            could_not_read(&repo, "the hosts stopped"),
            "could not read the setup of acme/demo: the hosts stopped"
        );
    }
}
