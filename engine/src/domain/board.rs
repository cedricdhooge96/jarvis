//! The board rules of the start step: each scope Item's Class and why, the dispatch order, the
//! brief and the issue facts of an unrated Item, the Run's first state, and which of an
//! issue's own cards a reader with no card of it moves ([`card_to_move`], Rulings R25 and R25-b:
//! none when two or more boards have the word and none is the reader's own).
//!
//! The issue facts keep the shape GitHub's GraphQL gives them (`blockedBy.nodes`, …), so the
//! board read decodes into them and the shared cases are that JSON. Each row carries what its
//! issue's sub-issues and task list leave open (`epic::Unfinished`, issue #42) to its Item, and
//! an umbrella's line names its open tasks.
//!
//! Issue #30: each block the table makes says what ends it (`Row::unblocks`, after the why in
//! `next`); an In Review Item whose open work is other people's waits on them ([`WAITS_ON`],
//! a hold the HUD shows HELD, not BLOCKED); an In Progress card with no open PR is `todo`; and a
//! `retry` of a block the board made reads the board again ([`blocked_by_the_board`],
//! [`read_again_line`]).
//!
//! Issue #37: the umbrella row comes before the blockers' rows, so a parent with sub-issues in
//! the scope is an umbrella also while an open issue blocks it (its blocker is its "Blocked by"
//! link, and its own open work, `Unfinished::open_blockers`); an Item blocked by another
//! person's issue names its blocker for the split card ([`blocked_by_another`], `split`).
//!
//! The Review desk: a review search's PR ([`BoardItem::review`]) is `in-review` before any
//! issue row, has no key, and makes the review item on its PR ([`item_of`]); a draft PR gets no
//! row until it is marked ready; a newer hit refreshes only what the PR is ([`carry_review`]).
//!
//! The Status words Done, In Progress, In Review and On Hold come from the repository's
//! Setup, its Board row ([`StatusWords`], spec §3, "Board Status names"). `fixtures/port-cases/` holds the cases; a
//! case the old Node port could not say is tagged `rustOnly`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::LazyLock;

use icu_collator::options::CollatorOptions;
use icu_collator::{CollatorBorrowed, CollatorPreferences};
// `regex!` hides an `expect` on its literal; it cannot fire: every literal here compiles on
// the first case of `briefs_from_the_shared_cases`.
use regex::regex;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::HudState;
use super::carry::FROM_THE_HUD;
use super::dispatch::WAITS_FOR_A_CLONE;
use super::epic::{Unfinished, open_tasks};
use super::host::HostName;
use super::ids::{FlowId, ItemId, RepoName, Timestamp};
use super::item::{Class, Gates, History, Item, ItemNumber, Link, Pr};
use super::review_items::{RequestedReview, ReviewHit};
use super::workspace::{Iteration, Workspace};

/// A brief is at most this many UTF-16 units, its ellipsis included.
const BRIEF_LENGTH: usize = 280;
/// Paragraphs join until the brief has this many UTF-16 units.
const BRIEF_MIN: usize = 80;
/// The `why` of a held Item whose blockers all closed: only the user's Yes makes it Todo, and
/// the start step asks them.
pub(crate) const HELD_BLOCKERS_CLOSED: &str = "on hold, its blockers are closed";
/// The `why` of an old store's Item whose repository had no clone on any host, and the lead of
/// every line that says so ([`NO_CLONE_HINT`]): [`blocked_for_no_clone`] reads it.
const NO_CLONE: &str = "no local clone";
/// The why segment of the `next` of an old store's Item `blocked` for no local clone, before
/// its issue facts (P5-R38: a Retry reads it again, and it then waits for the clone its Tie
/// makes). Its shared state case is `rustOnly`.
pub const NO_CLONE_HINT: &str = "no local clone: Retry, and Jarvis clones it";

/// The board Status words the Class table reads and the card moves write: the Setup's
/// Board row's words (`repo_setup::Board`), Done (`done`), In Progress (`progress`), In Review
/// (`review`, settable since P1) and On Hold (`hold`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StatusWords {
    /// A finished Item.
    pub done: String,
    /// An Item a worker is on.
    #[serde(rename = "progress")]
    pub in_progress: String,
    /// An Item whose PR is under review.
    #[serde(rename = "review")]
    pub in_review: String,
    /// The user's own hold, or a wait on a blocker that Jarvis watches.
    pub hold: String,
}

impl Default for StatusWords {
    /// The built-in default Setup's words.
    fn default() -> Self {
        Self {
            done: "Done".to_owned(),
            in_progress: "In Progress".to_owned(),
            in_review: "In Review".to_owned(),
            hold: "On Hold".to_owned(),
        }
    }
}

/// An issue by repository and number: `owner/name#n`.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub struct IssueKey {
    /// The repository.
    pub repo: RepoName,
    /// The issue number.
    pub number: u32,
}

impl fmt::Display for IssueKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.repo, self.number)
    }
}

/// An umbrella row's line: "<completed>/<total> children closed", then ", <k> task(s) open"
/// while its body holds unchecked tasks (issue #42: its close waits for them).
#[must_use]
fn children_closed(completed: u32, total: u32, body: &str) -> String {
    let line = format!("{completed}/{total} children closed");
    match open_tasks(body) {
        0 => line,
        1 => format!("{line}, 1 task open"),
        tasks => format!("{line}, {tasks} tasks open"),
    }
}

/// Whether an umbrella row's line ([`children_closed`]) reads every child closed (Task 14:
/// its children are read then).
#[must_use]
pub(crate) fn reads_all_children_closed(line: &str) -> bool {
    line.strip_suffix(" children closed")
        .and_then(|counts| counts.split_once('/'))
        .and_then(|(completed, total)| {
            Some((completed.parse::<u32>().ok()?, total.parse::<u32>().ok()?))
        })
        .is_some_and(|(completed, total)| total > 0 && completed == total)
}

/// One sub-issue of an umbrella, as the umbrella read sees it: what its close rule and its
/// review move read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmbrellaChild {
    /// The sub-issue.
    pub key: IssueKey,
    /// It is open.
    pub open: bool,
    /// The first merged PR that closed it: its URL and `mergedAt`; none when no merged PR did.
    pub pr: Option<(String, Timestamp)>,
    /// An open PR that is no draft closes it (issue #42).
    pub ready_pr: bool,
    /// An open issue blocks it.
    pub blocked: bool,
    /// The Status of each of its cards.
    pub statuses: Vec<String>,
}

impl UmbrellaChild {
    /// Whether it is in review (issue #42): open, a ready PR closes it, nothing blocks it and
    /// no card of it is at the hold word `hold`. A closed child is done, not in review.
    #[must_use]
    pub(crate) fn in_review(&self, hold: &str) -> bool {
        self.open
            && self.ready_pr
            && !self.blocked
            && !self.statuses.iter().any(|status| status == hold)
    }
}

/// A GraphQL connection's page of nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nodes<T> {
    /// The nodes.
    pub nodes: Vec<T>,
}

impl<T> Default for Nodes<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

/// An issue's or a PR's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum IssueState {
    /// Open.
    Open,
    /// Closed.
    Closed,
}

/// A pull request's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum PullRequestState {
    /// Open, a draft or ready.
    Open,
    /// Closed without a merge.
    Closed,
    /// Merged.
    Merged,
}

/// A user on an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignee {
    /// The GitHub login.
    pub login: String,
}

/// The repository of an issue GitHub names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository {
    /// `owner/name`.
    pub name_with_owner: RepoName,
}

/// An issue's parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentIssue {
    /// Its number.
    pub number: u32,
    /// Its URL.
    pub url: String,
}

impl ParentIssue {
    /// Its Item's id (issue #45), its repository read from its URL's `…/<owner>/<name>/issues/<n>`;
    /// none when the URL names no repository.
    fn item(&self) -> Option<ItemId> {
        let found = regex!(r"/([^/]+/[^/]+)/issues/[0-9]+$").captures(&self.url)?;
        let repo = RepoName::new(&found[1]).ok()?;
        Some(ItemId::of_issue(&repo, self.number))
    }
}

/// An issue that blocks another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocker {
    /// Its number.
    pub number: u32,
    /// Open or closed.
    pub state: IssueState,
    /// Its URL; an issue the token cannot see may have none.
    #[serde(default)]
    pub url: Option<String>,
    /// Its repository.
    pub repository: Repository,
    /// Who has it.
    pub assignees: Nodes<Assignee>,
}

impl Blocker {
    fn key(&self) -> IssueKey {
        IssueKey {
            repo: self.repository.name_with_owner.clone(),
            number: self.number,
        }
    }
}

/// How many sub-issues an issue has, and how many are closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubIssuesSummary {
    /// Every sub-issue.
    pub total: u32,
    /// The closed ones.
    pub completed: u32,
}

/// A sub-issue of an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubIssue {
    /// Its number.
    pub number: u32,
    /// Its repository.
    pub repository: Repository,
}

/// A pull request that closes an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedPr {
    /// Its URL, `…/pull/<n>`.
    pub url: String,
    /// Open, closed or merged.
    pub state: PullRequestState,
    /// Whether it is a draft.
    pub is_draft: bool,
    /// Its branch.
    pub head_ref_name: String,
}

/// The facts of one issue the Class table reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    /// Open or closed.
    pub state: IssueState,
    /// Its title.
    pub title: String,
    /// When it last changed.
    pub updated_at: Timestamp,
    /// Its body, Markdown.
    #[serde(default)]
    pub body: String,
    /// Who has it.
    pub assignees: Nodes<Assignee>,
    /// Its parent issue.
    #[serde(default)]
    pub parent: Option<ParentIssue>,
    /// The issues that block it.
    pub blocked_by: Nodes<Blocker>,
    /// How many sub-issues it has.
    pub sub_issues_summary: SubIssuesSummary,
    /// Its sub-issues.
    pub sub_issues: Nodes<SubIssue>,
    /// The pull requests that close it.
    pub closed_by_pull_requests_references: Nodes<LinkedPr>,
    /// Its labels (user-flow P4 Task 3: a step's Run when reads them); none when the read
    /// selected none.
    #[serde(default)]
    pub labels: Nodes<LabelName>,
}

/// One label of an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelName {
    /// The label's name.
    pub name: String,
}

/// An Item's project fields, as `projectItems` maps a project listing: the board Status, the
/// priority, the estimate (a number written as JS's `String` writes it), and the iteration's
/// title. A scope without a board has none of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct BoardFields {
    /// The single-select field named `Status`.
    #[serde(default, deserialize_with = "text_or_number")]
    pub status: Option<String>,
    /// The first field whose name matches `/priority/i`; a blank text is none (`priority_of`).
    #[serde(default, deserialize_with = "priority_text")]
    pub priority: Option<String>,
    /// The number or text field named `Estimate`.
    #[serde(default, deserialize_with = "text_or_number")]
    pub estimate: Option<String>,
    /// The iteration field's title.
    #[serde(default)]
    pub iteration: Option<String>,
}

/// One field value of a project item, as GraphQL's `fieldValues` gives it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "__typename")]
pub(crate) enum FieldValue {
    /// A single-select option.
    #[serde(rename = "ProjectV2ItemFieldSingleSelectValue")]
    SingleSelect {
        /// The option's name.
        name: Option<String>,
        /// The field.
        field: FieldName,
    },
    /// A text.
    #[serde(rename = "ProjectV2ItemFieldTextValue")]
    Text {
        /// The text.
        text: Option<String>,
        /// The field.
        field: FieldName,
    },
    /// A number.
    #[serde(rename = "ProjectV2ItemFieldNumberValue")]
    Number {
        /// The number.
        number: Option<serde_json::Number>,
        /// The field.
        field: FieldName,
    },
    /// An iteration.
    #[serde(rename = "ProjectV2ItemFieldIterationValue")]
    Iteration {
        /// The iteration's title.
        title: String,
        /// The field.
        field: FieldName,
    },
    /// Any other kind of value (a date, the repository, labels, …): not read.
    #[serde(other)]
    Other,
}

impl FieldValue {
    /// The name of the field it belongs to; none for a kind not read.
    #[must_use]
    pub(crate) fn field_name(&self) -> Option<&str> {
        match self {
            Self::SingleSelect { field, .. }
            | Self::Text { field, .. }
            | Self::Number { field, .. }
            | Self::Iteration { field, .. } => Some(field.name.as_str()),
            Self::Other => None,
        }
    }

    /// The value as the board read writes it: an option's name, a text, a number as JS's
    /// `String` writes it, an iteration's title; none for an empty value or a kind not read.
    #[must_use]
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Self::SingleSelect { name, .. } => name.clone(),
            Self::Text { text, .. } => text.clone(),
            Self::Number { number, .. } => number.as_ref().map(js_number),
            Self::Iteration { title, .. } => Some(title.clone()),
            Self::Other => None,
        }
    }
}

/// The field a value belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct FieldName {
    /// The field's name on the board.
    pub name: String,
}

/// One Item of the scope as read: its issue (none for a draft or a PR on the board), number,
/// title and project fields.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct BoardItem {
    /// `owner/name` of an issue; none for a draft item or a pull request on the board.
    pub repo: Option<RepoName>,
    /// The issue's (or the board PR's) number; none for a draft.
    pub n: Option<u32>,
    /// Its title.
    pub title: String,
    /// Its project fields.
    #[serde(flatten)]
    pub fields: BoardFields,
    /// The review search's PR it is; none for every other scope's Item. Never read from a
    /// case file: only the search makes one.
    #[serde(skip)]
    pub review: Option<ReviewHit>,
}

impl BoardItem {
    /// Its issue; none for a draft, a board's PR or a review search's PR, whose number is no
    /// issue's.
    fn key(&self) -> Option<IssueKey> {
        if self.review.is_some() {
            return None;
        }
        Some(IssueKey {
            repo: self.repo.clone()?,
            number: self.n?,
        })
    }
}

/// One scope Item and its issue's facts: none when it is no issue or the token cannot read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct BoardEntry {
    /// The Item.
    pub item: BoardItem,
    /// Its issue.
    pub issue: Option<Issue>,
}

/// What the Class table reads beside the Item: the user, the scope's issues, the clones and
/// the Status words.
pub(crate) struct ClassifyContext<'a> {
    /// The user's GitHub login: their blocker chains, another's blocks.
    pub me: &'a str,
    /// Every issue of the scope.
    pub board: &'a BTreeSet<IssueKey>,
    /// The issues of the workspace's other groups (the other batches, the loose group): an
    /// umbrella whose children are there is an umbrella still (Ruling R11, I3).
    pub elsewhere: &'a BTreeSet<IssueKey>,
    /// Every host's clones, the hosts in order: whether one holds the repository (P5-R38:
    /// none, the Item waits for its clone).
    pub clones: &'a [CloneCandidate],
    /// The board Status words.
    pub status: &'a StatusWords,
}

/// What [`rows_of`] reads beside the entries; the scope's issues come from the entries.
pub(crate) struct BoardContext<'a> {
    /// The user's GitHub login.
    pub me: &'a str,
    /// Every host's clones, the hosts in order.
    pub clones: &'a [CloneCandidate],
    /// The issues of the workspace's other groups ([`ClassifyContext::elsewhere`]).
    pub elsewhere: &'a BTreeSet<IssueKey>,
    /// The board Status words of a repository's Item: its own Setup's, so the Class
    /// table reads the hold word the On Hold move writes. An Item of no repository gets
    /// today's words.
    pub status: &'a dyn Fn(&RepoName) -> StatusWords,
}

/// The why of a draft item or a pull request on the board.
const NOT_AN_ISSUE: &str = "not an issue (a draft item or a pull request on the board)";
/// The why of an issue the token cannot read.
const NOT_READABLE: &str = "issue not readable with this token";
/// The why of an In Review Item with no open PR that closes it and no other person's work.
const IN_REVIEW_WITHOUT_A_PR: &str = "In Review without an open PR that closes it";
/// The lead of the why of a foreign blocker's Item: "blocked by <key> (<logins>)".
const BLOCKED_BY: &str = "blocked by ";
/// The lead of the why of an In Review Item with no open PR that closes it whose open work is
/// assigned to other people only (issue #30): "waits on @<login>, @<login>: …". The dispatch
/// reads it as a hold on those people (`StartWait::Person`), so the HUD shows it waiting, not
/// blocked.
const WAITS_ON: &str = "waits on @";

/// Whether `line`, an Item's `next`, says its open work waits on other people ([`WAITS_ON`]).
#[must_use]
pub(crate) fn waits_on_a_person(line: &str) -> bool {
    line.starts_with(WAITS_ON)
}

/// Whether `item` is `blocked` by its board row's why (issue #30): a board Item with no Worker
/// whose `next` leads with a why of the Class table's blocks (not an issue, not readable, a
/// foreign blocker, In Review without a closing PR, another person's work, On Hold with its
/// blockers closed). A `retry` reads its issue again ([`crate::domain::Work::ClassifyAgain`]).
#[must_use]
pub(crate) fn blocked_by_the_board(item: &Item) -> bool {
    item.class == Class::Blocked
        && item.source != FROM_THE_HUD
        && item.worker.is_none()
        && item.pr.is_none()
        && item.next.as_deref().is_some_and(|next| {
            [
                NOT_AN_ISSUE,
                NOT_READABLE,
                IN_REVIEW_WITHOUT_A_PR,
                BLOCKED_BY,
                WAITS_ON,
                HELD_BLOCKERS_CLOSED,
            ]
            .iter()
            .any(|why| next.starts_with(why))
        })
}

/// The blocker of an Item [`blocked_by_the_board`] by another person's open issue (issue #37):
/// the key its why "blocked by <key> (<logins>)" names; none for any other Item.
#[must_use]
pub(crate) fn blocked_by_another(item: &Item) -> Option<&str> {
    if !blocked_by_the_board(item) {
        return None;
    }
    let rest = item.next.as_deref()?.strip_prefix(BLOCKED_BY)?;
    rest.split(" (").next().filter(|key| !key.is_empty())
}

/// The line a `retry` of an Item [`blocked_by_the_board`] writes (issue #30): its issue is read
/// again, and the read's change says what it found ([`read_again_line`]).
pub(crate) const READS_THE_BOARD_AGAIN: &str = "retried from the HUD: reads the board again";

/// What the board read again after a `retry` ([`READS_THE_BOARD_AGAIN`]) found for `item`: "the
/// board read again: still blocked: <why>", or "the board read again: <class> now".
#[must_use]
pub(crate) fn read_again_line(item: &Item) -> String {
    if item.class == Class::Blocked {
        let why = item
            .next
            .as_deref()
            .and_then(|next| next.split(" · ").next())
            .unwrap_or_default();
        return format!("the board read again: still blocked: {why}");
    }
    let class = serde_json::to_value(item.class)
        .ok()
        .and_then(|class| class.as_str().map(str::to_owned))
        .unwrap_or_default();
    format!("the board read again: {class} now")
}

/// The Class of one Item and why: the first row of the table that matches wins (the shared
/// cases read it; the rows read [`classified`]).
#[cfg(test)]
#[must_use]
pub(crate) fn classify(entry: &BoardEntry, ctx: &ClassifyContext<'_>) -> (Class, Option<String>) {
    let (class, why, _) = classified(entry, ctx);
    (class, why)
}

/// The Class of one Item, why, and for a block the board makes what ends it (issue #30): the
/// first row of the Class table that matches wins; what ends a block is the action a person
/// or an outside event takes, which the Item's `next` says after the why.
#[expect(
    clippy::too_many_lines,
    reason = "the Class table, one row after the other in its order"
)]
fn classified(
    entry: &BoardEntry,
    ctx: &ClassifyContext<'_>,
) -> (Class, Option<String>, Option<String>) {
    let because = |class: Class, why: &str| (class, Some(why.to_owned()), None);
    let blocked = |why: String, ends: String| (Class::Blocked, Some(why), Some(ends));
    let item = &entry.item;
    // A review search's PR is in review by what it is: it has no issue to read, and the issue
    // rows below would read it as a board's PR, blocked.
    if item.review.is_some() {
        return (Class::InReview, None, None);
    }
    let Some(repo) = &item.repo else {
        return blocked(
            NOT_AN_ISSUE.to_owned(),
            "waits for it to become an issue".to_owned(),
        );
    };
    let Some(issue) = &entry.issue else {
        let key = item
            .key()
            .map_or_else(|| repo.as_str().to_owned(), |key| key.to_string());
        return blocked(
            NOT_READABLE.to_owned(),
            format!("waits for this token to read {key}"),
        );
    };
    let status = item.fields.status.as_deref();
    let is = |word: &str| status == Some(word);
    if is(&ctx.status.done) || issue.state == IssueState::Closed {
        return (Class::Done, None, None);
    }
    // On Hold without a blocker is the user's own hold. On Hold with a blocker is a wait Jarvis
    // watches: still blocked, it stays blocked or chained; its blockers all closed, it stays
    // blocked, and only the user's Yes makes it Todo.
    let is_held = is(&ctx.status.hold);
    if is_held && issue.blocked_by.nodes.is_empty() {
        return because(Class::Skipped, &format!("{} on the board", ctx.status.hold));
    }
    // Issue #37: a parent with sub-issues in the scope is an umbrella, also while an open issue
    // blocks it (On Hold too): its blocker is the umbrella's "Blocked by" link (`Row.blockers`),
    // and its sub-issues start by their own blockers, never by the parent's.
    let has_child_in_scope = issue.sub_issues.nodes.iter().any(|child| {
        let key = IssueKey {
            repo: child.repository.name_with_owner.clone(),
            number: child.number,
        };
        ctx.board.contains(&key) || ctx.elsewhere.contains(&key)
    });
    let summary = issue.sub_issues_summary;
    if summary.total > 0 && has_child_in_scope {
        return because(
            Class::Umbrella,
            &children_closed(summary.completed, summary.total, &issue.body),
        );
    }
    let open: Vec<&Blocker> = issue
        .blocked_by
        .nodes
        .iter()
        .filter(|blocker| blocker.state == IssueState::Open)
        .collect();
    let is_mine = |blocker: &Blocker| {
        blocker
            .assignees
            .nodes
            .iter()
            .any(|assignee| assignee.login == ctx.me)
    };
    let foreign: Vec<&&Blocker> = open.iter().filter(|blocker| !is_mine(blocker)).collect();
    if let Some(first) = foreign.first() {
        let logins: Vec<&str> = first
            .assignees
            .nodes
            .iter()
            .map(|assignee| assignee.login.as_str())
            .collect();
        let owner = if logins.is_empty() {
            "unassigned".to_owned()
        } else {
            logins.join(",")
        };
        // The block ends once every foreign blocker closed (the user's own then chain it).
        let keys: Vec<String> = foreign
            .iter()
            .map(|blocker| blocker.key().to_string())
            .collect();
        return blocked(
            format!("{BLOCKED_BY}{} ({owner})", first.key()),
            format!("waits for {} to close", keys.join(" and ")),
        );
    }
    if !open.is_empty() {
        let keys: Vec<String> = open
            .iter()
            .map(|blocker| blocker.key().to_string())
            .collect();
        return because(Class::Chained, &format!("after {}", keys.join(",")));
    }
    let prs = open_prs(issue);
    if prs.iter().any(|pr| !pr.is_draft) {
        return (Class::InReview, None, None);
    }
    // Issue #30: only an open linked PR (a draft here) is work to resume; an In Progress card
    // with none is todo, as the rater reads no branch a PR does not name (Ruling B-T2f).
    if !prs.is_empty() {
        return (Class::Resume, None, None);
    }
    if is(&ctx.status.in_review) {
        let n = item.n.unwrap_or_default();
        let ends = format!(
            "waits for a PR that closes #{n}, a close of #{n}, or a move to {}",
            ctx.status.in_progress
        );
        // Issue #30: its open work is other people's (the user is not among its assignees): it
        // waits on them, which the HUD shows as a wait, not a block.
        let logins: Vec<&str> = issue
            .assignees
            .nodes
            .iter()
            .map(|assignee| assignee.login.as_str())
            .collect();
        let mine = logins
            .iter()
            .any(|login| login.eq_ignore_ascii_case(ctx.me));
        if logins.is_empty() || mine {
            return blocked(IN_REVIEW_WITHOUT_A_PR.to_owned(), ends);
        }
        let why = format!(
            "{WAITS_ON}{}: In Review, and its open work is theirs",
            logins.join(", @")
        );
        return blocked(why, ends);
    }
    if !ctx.clones.iter().any(|clone| clone.repo == *repo) {
        // P5-R38: no machine holds its clone: it waits for it, and its Tie clones it (the
        // dispatch's `clone_waits`), as a connect's Items do; its read again classifies the rest.
        return because(Class::Todo, WAITS_FOR_A_CLONE);
    }
    if is_held {
        blocked(
            HELD_BLOCKERS_CLOSED.to_owned(),
            "waits for your Yes to continue it".to_owned(),
        )
    } else {
        (Class::Todo, None, None)
    }
}

/// Whether an Item's `next` says it is `chained` after the issue `blocker`: the Class table's
/// why, `after <key>,<key>` (each key whole: `acme/demo#1` is not `acme/demo#17`), leads it.
#[must_use]
pub(crate) fn waits_after(next: &str, blocker: &IssueKey) -> bool {
    let Some(after) = next.strip_prefix("after ") else {
        return false;
    };
    let keys = after.split(" · ").next().unwrap_or_default();
    let blocker = blocker.to_string();
    keys.split(',').any(|key| key.trim() == blocker)
}

/// One clone a host's scan found: the repository its `origin` names, its folder and its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CloneCandidate {
    /// The repository its `origin` remote names.
    pub repo: RepoName,
    /// The clone's folder name (the last part of its path).
    pub folder: String,
    /// The host it is on (a start card's row names it, D14).
    pub host: HostName,
}

/// Whether `item`, a scope Item (not a request's: no probe reads it), is `blocked` because no
/// host held a clone of its repository when the board was read: its `next` leads with
/// [`NO_CLONE`] (the hint or a near miss's line). A clone found since makes it read again
/// (`rules::clones_found`, a `retry`).
#[must_use]
pub(crate) fn blocked_for_no_clone(item: &Item) -> bool {
    item.class == Class::Blocked
        && item.source != FROM_THE_HUD
        && item.worker.is_none()
        && item
            .next
            .as_deref()
            .is_some_and(|next| next.starts_with(NO_CLONE))
}

/// The open pull requests that close the issue.
fn open_prs(issue: &Issue) -> Vec<&LinkedPr> {
    issue
        .closed_by_pull_requests_references
        .nodes
        .iter()
        .filter(|pr| pr.state == PullRequestState::Open)
        .collect()
}

/// The ids of a project's board that a Status move names: what the board read finds and
/// the Run keeps, so the move and its result travel as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardIds {
    /// The project's node id.
    pub project_id: String,
    /// The `Status` field's id.
    pub status_field_id: String,
    /// Each Status option's id, by its name.
    pub options: BTreeMap<String, String>,
}

/// One card of an issue, as the issue's own project items name it (Ruling R25): the project
/// item's node id and the ids of its project's board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueCard {
    /// The project item's node id.
    pub card: String,
    /// Its project's board ids.
    pub board: BoardIds,
}

/// Why a reader with no card of an issue moves none of its cards ([`card_to_move`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoCardToMove {
    /// The issue has no card on a board with a Status field: "no card for #N".
    NoCard,
    /// It has cards, and no board of them has the Status word: "no such Status".
    NoSuchStatus,
    /// Two or more of its boards have the word, and none is the reader's own (Ruling R25-b):
    /// the user moves the card by hand ([`on_many_boards_line`]); `boards` is how many boards
    /// the issue is on.
    OnManyBoards {
        /// The boards the issue is on.
        boards: usize,
    },
}

/// The card of an issue a reader with no card for it moves to `status` (Rulings R25, R25-b):
/// the one on the reader's own project (`own`); else the only card whose board has that
/// Status. Two or more such cards, none the reader's own, move none: the write would land on
/// a board the user may not mean.
///
/// # Errors
/// [`NoCardToMove`]: no card at all, no board with the word, or the word on many boards.
pub fn card_to_move(
    cards: Vec<IssueCard>,
    own: Option<&str>,
    status: &str,
) -> Result<IssueCard, NoCardToMove> {
    if cards.is_empty() {
        return Err(NoCardToMove::NoCard);
    }
    let boards = cards.len();
    if let Some(index) = cards
        .iter()
        .position(|card| own == Some(card.board.project_id.as_str()))
    {
        return cards.into_iter().nth(index).ok_or(NoCardToMove::NoCard);
    }
    let mut with_status: Vec<IssueCard> = cards
        .into_iter()
        .filter(|card| card.board.options.contains_key(status))
        .collect();
    match with_status.len() {
        0 => Err(NoCardToMove::NoSuchStatus),
        1 => with_status.pop().ok_or(NoCardToMove::NoSuchStatus),
        _ => Err(NoCardToMove::OnManyBoards { boards }),
    }
}

/// The refusal of a card move for issue `#n`, on `boards` boards, none the reader's own
/// (Ruling R25-b): the history line's reason.
#[must_use]
pub fn on_many_boards_line(n: u32, boards: usize) -> String {
    format!("#{n} is on {boards} boards, none is this batch's: move its card by hand")
}

/// One classified scope Item: what the first state and the dispatch read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The Item's id: `<owner>-<name>-<n>`, or `draft-<title>` for no issue.
    pub id: ItemId,
    /// The issue; none for a draft or a PR on the board.
    pub key: Option<IssueKey>,
    /// The number (0 for a draft).
    pub n: u32,
    /// The Class.
    pub class: Class,
    /// Why, for a Class that needs one.
    pub why: Option<String>,
    /// What ends a block the board makes (issue #30): "waits for <key> to close", …; none for
    /// any other row.
    pub unblocks: Option<String>,
    /// The project fields.
    pub fields: BoardFields,
    /// The open PR that closes it, a ready one before a draft.
    pub pr: Option<LinkedPr>,
    /// Every open PR that closes it, in GitHub's order (`follow::followed_pr` picks one).
    pub prs: Vec<LinkedPr>,
    /// Its title.
    pub title: String,
    /// When its issue last changed.
    pub updated_at: Option<Timestamp>,
    /// The brief of its body.
    pub brief: String,
    /// Who has it.
    pub assignees: Vec<String>,
    /// Who has it when the user is not among them: other people's issue (issue #12); none when
    /// the user has it or nobody does.
    pub others: Vec<String>,
    /// Its parent issue.
    pub parent: Option<ParentIssue>,
    /// Its open blockers that have a URL.
    pub blockers: Vec<Blocker>,
    /// Its issue's labels.
    pub labels: Vec<String>,
    /// What its issue's sub-issues and task list leave open (issue #42); none when nothing is.
    pub unfinished: Option<Unfinished>,
    /// The review search's PR it is (the Review desk); none for every other row. Its `key` is
    /// then none: the number is a PR's.
    pub review: Option<ReviewHit>,
}

/// The classified rows of the scope in dispatch order: in-review, resume, todo, then the
/// rest; within each, an Item that blocks another of the scope's first, then the priority as
/// text (none last), the smaller estimate, the number.
#[must_use]
pub(crate) fn rows_of(entries: &[BoardEntry], ctx: &BoardContext<'_>) -> Vec<Row> {
    let board: BTreeSet<IssueKey> = entries
        .iter()
        .filter_map(|entry| entry.item.key())
        .collect();
    let mut rows: Vec<Row> = entries
        .iter()
        // The maintainer's point 5: a draft PR asks no review yet; it gets its row once it
        // is marked ready, which moves its probe line.
        .filter(|entry| !entry.item.review.as_ref().is_some_and(|hit| hit.draft))
        .map(|entry| {
            let status = entry
                .item
                .repo
                .as_ref()
                .map_or_else(StatusWords::default, ctx.status);
            let classify_ctx = ClassifyContext {
                me: ctx.me,
                board: &board,
                elsewhere: ctx.elsewhere,
                clones: ctx.clones,
                status: &status,
            };
            row_of(entry, &classify_ctx)
        })
        .collect();
    let blocking: BTreeSet<IssueKey> = entries
        .iter()
        .filter_map(|entry| entry.issue.as_ref())
        .flat_map(|issue| &issue.blocked_by.nodes)
        .filter(|blocker| blocker.state == IssueState::Open)
        .map(Blocker::key)
        .filter(|key| board.contains(key))
        .collect();
    // A stable sort, as `toSorted` is: equal rows keep the scope's order.
    rows.sort_by(|left, right| dispatch_order(left, right, &blocking));
    rows
}

fn row_of(entry: &BoardEntry, ctx: &ClassifyContext<'_>) -> Row {
    let (class, why, unblocks) = classified(entry, ctx);
    let item = &entry.item;
    let issue = entry.issue.as_ref();
    let prs = issue.map(open_prs).unwrap_or_default();
    let pr = prs
        .iter()
        .find(|pr| !pr.is_draft)
        .or_else(|| prs.first())
        .map(|pr| (*pr).clone());
    let prs = prs.into_iter().cloned().collect();
    let id = match &item.repo {
        Some(repo) => ItemId::of_issue(repo, item.n.unwrap_or_default()),
        None => ItemId::of_draft(&item.title),
    };
    let assignees: Vec<String> = issue.map_or_else(Vec::new, |issue| {
        issue
            .assignees
            .nodes
            .iter()
            .map(|assignee| assignee.login.clone())
            .collect()
    });
    // Issue #12: another person's issue is one whose assignees do not hold the user.
    let others = if assignees
        .iter()
        .any(|login| login.eq_ignore_ascii_case(ctx.me))
    {
        Vec::new()
    } else {
        assignees.clone()
    };
    Row {
        id,
        key: item.key(),
        n: item.n.unwrap_or_default(),
        class,
        why,
        unblocks,
        fields: item.fields.clone(),
        pr,
        prs,
        title: item.title.clone(),
        updated_at: issue.map(|issue| issue.updated_at.clone()),
        brief: brief_of(issue.map_or("", |issue| issue.body.as_str())),
        assignees,
        others,
        parent: issue.and_then(|issue| issue.parent.clone()),
        blockers: issue.map_or_else(Vec::new, |issue| {
            issue
                .blocked_by
                .nodes
                .iter()
                .filter(|blocker| blocker.state == IssueState::Open && blocker.url.is_some())
                .cloned()
                .collect()
        }),
        labels: issue.map_or_else(Vec::new, |issue| {
            issue
                .labels
                .nodes
                .iter()
                .map(|label| label.name.clone())
                .collect()
        }),
        // Issue #37: a parent's open blockers hold its own work (its close waits for them).
        unfinished: issue.and_then(|issue| {
            let open_blockers = issue
                .blocked_by
                .nodes
                .iter()
                .filter(|blocker| blocker.state == IssueState::Open)
                .count();
            Unfinished::of_parent(
                issue.sub_issues_summary,
                &issue.body,
                u32::try_from(open_blockers).unwrap_or(u32::MAX),
            )
        }),
        review: item.review.clone(),
    }
}

/// `dispatchOrder`: the Class's rank, an Item that blocks another first, the priority (none
/// last), the smaller estimate, the number.
fn dispatch_order(left: &Row, right: &Row, blocking: &BTreeSet<IssueKey>) -> Ordering {
    let blocks = |row: &Row| row.key.as_ref().is_some_and(|key| blocking.contains(key));
    rank(left.class)
        .cmp(&rank(right.class))
        .then_with(|| blocks(right).cmp(&blocks(left)))
        .then_with(|| {
            priority_order(
                left.fields.priority.as_deref(),
                right.fields.priority.as_deref(),
            )
        })
        .then_with(|| {
            // Two estimates without a number are both infinite: equal, as JS's `NaN || …` is.
            number_or_infinity(left.fields.estimate.as_deref())
                .total_cmp(&number_or_infinity(right.fields.estimate.as_deref()))
        })
        .then_with(|| left.n.cmp(&right.n))
}

/// In-review first, then resume, then todo, then the rest.
fn rank(class: Class) -> u8 {
    match class {
        Class::InReview | Class::CherryPick => 0,
        Class::Resume => 1,
        Class::Todo => 2,
        _ => 3,
    }
}

/// `numberOrInfinity`: the digits and dots of the text read as `parseFloat` reads them (the
/// longest number at the start, `1.2.3` is 1.2); infinite when there is none.
fn number_or_infinity(text: Option<&str>) -> f64 {
    let kept: String = text
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let whole = kept
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(kept.len());
    let rest = &kept[whole..];
    let fraction = rest
        .strip_prefix('.')
        .map_or(0, |digits| 1 + digits.find('.').unwrap_or(digits.len()));
    let number = &kept[..whole + fraction];
    if number.chars().any(|c| c.is_ascii_digit()) {
        number.parse().unwrap_or(f64::INFINITY)
    } else {
        f64::INFINITY
    }
}

/// The first paragraphs of an issue body as plain text, joined until 80 UTF-16 units (a
/// GitHub issue or PR URL counts as its `owner/repo#n`), at most 280: the brief of an Item
/// with no rating yet. HTML comments, headings, quotes, fences, tables, images and markup go.
#[must_use]
pub(crate) fn brief_of(body: &str) -> String {
    // The classes are JS's: `\s` is `[[\s\x{FEFF}]--\x{85}]` (JS has U+FEFF, not U+0085),
    // `\S` its complement, `\w` and `\d` ASCII.
    let body = regex!(r"(?s)<!--.*?-->").replace_all(body, "");
    let body = regex!(r"!\[[^\]]*\]\([^)]*\)").replace_all(&body, "");
    let paragraphs = regex!(r"\n[[\s\x{FEFF}]--\x{85}]*\n")
        .split(&body)
        .map(|paragraph| {
            let kept: Vec<&str> = paragraph
                .split('\n')
                .filter(|line| !regex!(r"^[[\s\x{FEFF}]--\x{85}]*(#|>|```|\|)").is_match(line))
                .collect();
            plain_text(&kept.join(" "))
        })
        .filter(|text| !text.is_empty());
    let mut brief = String::new();
    for paragraph in paragraphs {
        if utf16_len(&brief) >= BRIEF_MIN {
            break;
        }
        if !brief.is_empty() {
            brief.push(' ');
        }
        brief.push_str(&paragraph);
    }
    if utf16_len(&brief) <= BRIEF_LENGTH {
        return brief;
    }
    // JS cuts at 279 UTF-16 units; a pair the cut would split is left out whole.
    let mut units = 0;
    let cut: String = brief
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units < BRIEF_LENGTH
        })
        .collect();
    format!("{}…", cut.trim_end_matches(is_js_space))
}

/// One paragraph's text without its markup, its whitespace one space.
fn plain_text(text: &str) -> String {
    let text = regex!(r"\[([^\]]*)\]\([^)]*\)").replace_all(text, "$1");
    let text = regex!(
        r"https://github\.com/([0-9A-Za-z_.-]+/[0-9A-Za-z_.-]+)/(?:issues|pull)/([0-9]+)(?:[^\s\x{FEFF}]|\x{85})*"
    )
    .replace_all(&text, "${1}#${2}");
    let text = regex!(r"[*_`]").replace_all(&text, "");
    let text = regex!(r"^[[\s\x{FEFF}]--\x{85}]*[-*+][[\s\x{FEFF}]--\x{85}]+").replace(&text, "");
    let text = regex!(r"[[\s\x{FEFF}]--\x{85}]+").replace_all(&text, " ");
    text.trim_matches(is_js_space).to_owned()
}

/// JS's whitespace (`\s`, `trim`): Rust's `White_Space` without U+0085, with U+FEFF.
fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// A string's length as JS counts it.
fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// What an unrated Item shows: its brief, its parent and open blockers as links, and why, what
/// ends a block the board makes (issue #30), who has it and since when in `next`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct IssueFacts {
    /// The brief; none when the body says nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tldr: Option<String>,
    /// The parent and the open blockers; none when it has neither.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<Link>>,
    /// `<why> · assigned to <logins> · updated <date>`.
    pub next: String,
}

/// The facts an unrated Item shows, with `why` as the first segment of `next`.
fn facts_with_why(row: &Row, why: Option<&str>) -> IssueFacts {
    let parent = row.parent.iter().map(|parent| Link {
        label: format!("Parent #{}", parent.number),
        url: parent.url.clone(),
    });
    let blockers = row.blockers.iter().filter_map(|blocker| {
        Some(Link {
            label: format!("Blocked by #{}", blocker.number),
            url: blocker.url.clone()?,
        })
    });
    let links: Vec<Link> = parent.chain(blockers).collect();
    let who = if row.assignees.is_empty() {
        "unassigned".to_owned()
    } else {
        format!("assigned to {}", row.assignees.join(", "))
    };
    let updated = row
        .updated_at
        .as_ref()
        .and_then(|at| at.as_str().get(..10))
        .map(|day| format!("updated {day}"));
    let facts: Vec<String> = why
        .filter(|why| !why.is_empty())
        .map(str::to_owned)
        .into_iter()
        .chain(row.unblocks.clone())
        .chain([who])
        .chain(updated)
        .collect();
    IssueFacts {
        tldr: (!row.brief.is_empty()).then(|| row.brief.clone()),
        links: (!links.is_empty()).then_some(links),
        next: facts.join(" · "),
    }
}

/// A number as JS's `String` writes it: a whole float without its `.0`.
fn js_number(number: &serde_json::Number) -> String {
    if number.is_i64() || number.is_u64() {
        return number.to_string();
    }
    match number.as_f64() {
        Some(float) if float.fract() == 0.0 && float.abs() < 1e21 => format!("{float:.0}"),
        Some(float) => float.to_string(),
        None => number.to_string(),
    }
}

/// What the live batch's first state holds beside the rows.
pub(crate) struct FirstState<'a> {
    /// The project's iteration title.
    pub iteration: Option<&'a str>,
    /// The repositories of the source.
    pub repos: &'a BTreeSet<RepoName>,
    /// The workspace before the read: its live batch takes the read, the rest stays.
    pub workspace: &'a Workspace,
}

/// The live batch's first state: the workspace as it was, its live batch with the read's
/// iteration (and the mark it gives) and repositories, and one Item per row, in the rows' order
/// (dispatch order), each in that batch (in none for the loose group's read); an unrated Item
/// shows its issue facts (ratings come later). No Questions: carrying the previous state's
/// ratings and Questions is Plan B.
#[must_use]
pub(crate) fn first_state(rows: &[Row], input: &FirstState<'_>) -> HudState {
    let mut workspace = input.workspace.clone();
    let batch = workspace.live_mut().map(|batch| {
        batch.iteration = input
            .iteration
            .map(|title| Iteration::Title(title.to_owned()));
        batch.mark = batch.source.mark(batch.iteration.as_ref());
        batch.repos = input
            .repos
            .iter()
            .map(|repo| repo.as_str().to_owned())
            .collect();
        batch.id.clone()
    });
    // The loose group's stand-in batch (`batch_view::loose_batch`) is no batch an Item is in:
    // its Items stay loose (no batch) through the rules of its read, as at its every other
    // commit, so a held Item's open loose card is not dropped and asked again (R33).
    let batch = batch.filter(|batch| !batch.is_loose());
    let items = rows
        .iter()
        .map(|row| {
            let mut item = item_of(row);
            item.batch.clone_from(&batch);
            (row.id.clone(), item)
        })
        .collect();
    HudState {
        workspace,
        items,
        questions: BTreeMap::new(),
        // The carry keeps the live state's connected repositories and its session logs.
        repos: BTreeMap::new(),
        session_logs: Vec::new(),
        flow_files: BTreeMap::new(),
        seeded: None,
    }
}

/// The `next` of a row that is no issue: its why, then what ends its block (issue #30).
fn draft_next(row: &Row) -> Option<String> {
    let next: Vec<&str> = row
        .why
        .iter()
        .chain(&row.unblocks)
        .map(String::as_str)
        .collect();
    (!next.is_empty()).then(|| next.join(" · "))
}

/// One row's first Item: the board's facts, no rating; an unrated Class shows its issue facts.
#[expect(
    clippy::too_many_lines,
    reason = "one line per field of the Item a row makes"
)]
pub(super) fn item_of(row: &Row) -> Item {
    let unrated = |n: ItemNumber, repo: String, class: Class, next: Option<String>| Item {
        batch: None,
        start_on: None,
        n,
        repo,
        title: row.title.clone(),
        item_type: None,
        source: "board".to_owned(),
        class,
        tier: None,
        flow: None,
        flow_proposed: None,
        flow_run: None,
        branch: None,
        own_done: Vec::new(),
        own_runs: Vec::new(),
        research: None,
        brainstorm: None,
        no_code: None,
        tokens: super::token_use::TokenUse::default(),
        step_ask: None,
        granted_steps: Vec::new(),
        retried_steps: Vec::new(),
        rated_at: None,
        rated_hash: None,
        rating: None,
        class_before_hold: None,
        cherry_pick_of: None,
        merged_head: None,
        checked_ignored: None,
        review: None,
        disputes: crate::domain::dispute::Disputes::default(),
        notes_round: crate::domain::review::NotesRound::default(),
        pr_template: None,
        start_taken_back_at: None,
        held_for_yes: false,
        kept_from_batch: false,
        request_text: None,
        labels: row.labels.clone(),
        assigned_to_others: row.others.clone(),
        unfinished: row.unfinished,
        changed_paths: None,
        qa_decision: None,
        left_blocked: false,
        route: None,
        plan: None,
        step: None,
        step_at: None,
        url: None,
        tldr: None,
        links: None,
        parent: row.parent.as_ref().and_then(ParentIssue::item),
        worker: None,
        pr: None,
        requested_review: None,
        next,
        history: History::default(),
    };
    // Before the key check: a review row has no key, and is no draft item of the board.
    if let Some(hit) = &row.review {
        let mut item = unrated(
            ItemNumber::Int(hit.n),
            hit.repo.as_str().to_owned(),
            row.class,
            None,
        );
        item.flow = Some(FlowId::review_request());
        item.pr = Some(pr_at(hit.n, hit));
        item.requested_review = Some(RequestedReview::of_hit(hit));
        return item;
    }
    let Some(key) = &row.key else {
        return unrated(
            ItemNumber::Text(row.id.as_str().to_owned()),
            "-".to_owned(),
            Class::Blocked,
            draft_next(row),
        );
    };
    let why = row.why.clone().filter(|why| !why.is_empty());
    let mut item = unrated(
        ItemNumber::Int(key.number),
        key.repo.as_str().to_owned(),
        row.class,
        why,
    );
    item.pr = row
        .pr
        .as_ref()
        .and_then(|pr| regex!(r"/pull/([0-9]+)$").captures(&pr.url))
        .and_then(|found| found[1].parse::<u32>().ok())
        .filter(|number| *number != 0)
        .map(|number| Pr {
            number,
            review: None,
            gates: Gates::Legacy([None; 4]),
            wait: None,
            fork: false,
            head: None,
            head_ref: None,
            head_repo: None,
            design_head: None,
            design_rows: None,
            design_against: None,
            design_copy: None,
            rounds: Vec::new(),
            open_round: None,
            ci_wait_since: None,
            heads_seen: Vec::new(),
            merge_sent: false,
            merged_by_hand_at: None,
        });
    if row.class == Class::Todo && row.why.as_deref() == Some(WAITS_FOR_A_CLONE) {
        // P5-R38: it waits for its clone; the dispatch names the machine (`clone_waits`).
        item.next = Some(WAITS_FOR_A_CLONE.to_owned());
    }
    if rank(row.class) == 3 {
        // An old store's hint says what Retry does; the rest of the facts as any row.
        let why = match row.why.as_deref() {
            Some(NO_CLONE) => Some(NO_CLONE_HINT),
            why => why,
        };
        let facts = facts_with_why(row, why);
        item.tldr = facts.tldr;
        item.links = facts.links;
        item.next = Some(facts.next);
    }
    item
}

/// The PR a review item is on, at the hit's head.
fn pr_at(number: u32, hit: &ReviewHit) -> Pr {
    Pr {
        number,
        review: None,
        gates: Gates::Legacy([None; 4]),
        wait: None,
        // A fork state the search did not give reads as a fork's: such a head runs no code.
        fork: hit.head_in_fork.unwrap_or(true),
        head: Some(hit.head.clone()),
        head_ref: None,
        head_repo: None,
        design_head: None,
        design_rows: None,
        design_against: None,
        design_copy: None,
        rounds: Vec::new(),
        open_round: None,
        ci_wait_since: None,
        heads_seen: Vec::new(),
        merge_sent: false,
        merged_by_hand_at: None,
    }
}

/// The carry of a review item (`fresh`, the read's row) over the one the state holds (`was`):
/// `was` stays whole, its read, its verdict, its history and its PR's facts, and only what a
/// newer hit says the PR is now is taken: its head, base, draft state, title and fork state.
/// A return to the search after the user's verdict is a new request
/// ([`super::probe::listed_again`]). False, and nothing changed, unless both are review items.
pub(crate) fn carry_review(fresh: &mut Item, was: &Item) -> bool {
    if was.requested_review.is_none() {
        return false;
    }
    let Some(newer) = fresh.requested_review.take() else {
        return false;
    };
    let batch = fresh.batch.take();
    let title = std::mem::take(&mut fresh.title);
    *fresh = was.clone();
    fresh.batch = batch;
    fresh.title = title;
    if let Some(pr) = fresh.pr.as_mut() {
        pr.head = Some(newer.head.clone());
        pr.fork = newer.head_in_fork.unwrap_or(true);
    }
    if let Some(review) = fresh.requested_review.as_mut() {
        review.refresh(&newer);
        super::probe::listed_again(review);
    }
    true
}

/// The words of a project filter that takes every assignee's Items (issue #12).
pub(crate) const ALL_ASSIGNEES: &str = "all assignees";

/// The words of a project filter that takes only the user's Items (`assignee:@me`).
pub(crate) const ASSIGNED_TO_ME: &str = "assigned to me";

/// A project filter's terms: its words, a double-quoted value with its spaces one word
/// (`label:"needs review"`), as GitHub's filter bar reads them.
fn filter_terms(filter: &str) -> Vec<&str> {
    let mut terms = Vec::new();
    let mut start = None;
    let mut quoted = false;
    for (at, letter) in filter.char_indices() {
        if letter == '"' {
            quoted = !quoted;
        }
        if is_js_space(letter) && !quoted {
            if let Some(begun) = start.take() {
                terms.push(&filter[begun..at]);
            }
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(begun) = start {
        terms.push(&filter[begun..]);
    }
    terms
}

/// Whom a project filter takes Items of (issue #12), as a batch's name says it: "assigned to
/// <logins>" for its `assignee:` values (`@me` read "me"), "no assignee" for `no:assignee`,
/// "not assigned to <logins>" for its `-assignee:` values, else [`ALL_ASSIGNEES`]. A quoted
/// value is never a qualifier.
#[must_use]
pub(crate) fn assignee_words(filter: Option<&str>) -> String {
    let terms = filter.map(filter_terms).unwrap_or_default();
    let values = |qualifier: &str| -> Vec<String> {
        terms
            .iter()
            .filter_map(|term| term.strip_prefix(qualifier))
            .flat_map(|value| value.split(','))
            .filter(|login| !login.is_empty())
            .map(|login| {
                if login.eq_ignore_ascii_case("@me") {
                    "me".to_owned()
                } else {
                    login.trim_matches('"').to_owned()
                }
            })
            .collect()
    };
    let assigned = values("assignee:");
    if !assigned.is_empty() {
        return format!("assigned to {}", assigned.join(", "));
    }
    if terms
        .iter()
        .any(|term| term.eq_ignore_ascii_case("no:assignee"))
    {
        return "no assignee".to_owned();
    }
    let not = values("-assignee:");
    if !not.is_empty() {
        return format!("not assigned to {}", not.join(", "));
    }
    ALL_ASSIGNEES.to_owned()
}

/// A project view's saved filter joined with the scope's own query: the board read's filter.
/// A term of the query the view's filter already holds is not said twice (issue #12: "My
/// iteration" over a view adds `iteration:@current assignee:@me` to a view that may filter the
/// current iteration itself).
#[must_use]
pub(crate) fn view_query(view_filter: Option<&str>, query: Option<&str>) -> String {
    let held: BTreeSet<&str> = view_filter
        .map(filter_terms)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let own = query.map(|query| {
        let terms = filter_terms(query);
        if terms.iter().any(|term| held.contains(term)) {
            terms
                .into_iter()
                .filter(|term| !held.contains(term))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            query.to_owned()
        }
    });
    let parts: Vec<&str> = [view_filter, own.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(" ").trim_matches(is_js_space).to_owned()
}

/// An Item's project fields from its GraphQL `fieldValues`, mapped as `projectItems` maps a
/// project listing.
#[must_use]
pub(crate) fn project_entry(fields: &[FieldValue]) -> BoardFields {
    let status = fields.iter().find_map(|value| match value {
        FieldValue::SingleSelect { name, field } if field.name == "Status" => name.clone(),
        _ => None,
    });
    let priority = fields
        .iter()
        .find(|value| {
            value
                .field_name()
                .is_some_and(|name| name.to_lowercase().contains("priority"))
        })
        .and_then(FieldValue::text);
    let priority = priority_of(priority);
    let estimate = fields.iter().find_map(|value| match value {
        FieldValue::Number { field, .. } | FieldValue::Text { field, .. }
            if field.name == "Estimate" =>
        {
            value.text()
        }
        _ => None,
    });
    let iteration = fields.iter().find_map(|value| match value {
        FieldValue::Iteration { title, .. } => Some(title.clone()),
        _ => None,
    });
    BoardFields {
        status,
        priority,
        estimate,
        iteration,
    }
}

/// An Item's priority as read: a blank or whitespace-only text is no priority, so it sorts
/// with the Items that have none.
fn priority_of(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.trim_matches(is_js_space).is_empty())
}

/// A row's priority field: text or a number, as `text_or_number` reads it, then `priority_of`.
fn priority_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    text_or_number(deserializer).map(priority_of)
}

/// Two priorities, an Item with none after every priority (a literal `~` included), two with
/// none equal. Two priorities as `localeCompare` orders them: ICU's root collation, the one
/// Node's default (`en-US`, which CLDR does not tailor) uses, at its default strength.
fn priority_order(left: Option<&str>, right: Option<&str>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        // The collator is built from data compiled into the binary, so it cannot fail in a
        // build whose tests pass (`the_root_collator_builds`); the text order is never reached.
        (Some(left), Some(right)) => COLLATOR
            .as_ref()
            .map_or_else(|| left.cmp(right), |collator| collator.compare(left, right)),
    }
}

/// The root collator, built once.
static COLLATOR: LazyLock<Option<CollatorBorrowed<'static>>> = LazyLock::new(|| {
    CollatorBorrowed::try_new(CollatorPreferences::default(), CollatorOptions::default()).ok()
});

/// A board field that is text, or a number as JS's `String` writes it.
fn text_or_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(Value::Number(number)) => Ok(Some(js_number(&number))),
        Some(other) => Err(serde::de::Error::custom(format!(
            "a board field is text or a number, not {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::dispatch::WAITS_FOR_A_CLONE;
    use std::collections::BTreeSet;

    use super::{
        BoardContext, BoardEntry, BoardFields, BoardIds, BoardItem, ClassifyContext,
        CloneCandidate, FieldValue, FirstState, IssueCard, IssueKey, NO_CLONE_HINT, NoCardToMove,
        StatusWords, Unfinished, blocked_for_no_clone, brief_of, card_to_move, classify,
        facts_with_why, first_state, item_of, on_many_boards_line, project_entry, rows_of,
        view_query,
    };
    use crate::domain::item::Class;
    use crate::domain::{
        Batch, BatchId, BatchState, ItemId, NewItems, OldScope, RepoName, Source, Workspace,
    };
    use serde_json::{Map, Value, json};

    fn cases(name: &str) -> Value {
        let text = match name {
            "classify" => include_str!("../../../fixtures/port-cases/classify.json"),
            "order" => include_str!("../../../fixtures/port-cases/order.json"),
            "brief" => include_str!("../../../fixtures/port-cases/brief.json"),
            "facts" => include_str!("../../../fixtures/port-cases/facts.json"),
            "state" => include_str!("../../../fixtures/port-cases/state.json"),
            "scope" => include_str!("../../../fixtures/port-cases/scope.json"),
            "fields" => include_str!("../../../fixtures/port-cases/fields.json"),
            other => panic!("no case file {other}.json"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// A case's entry over the file's `item` and `issue` defaults (`issue: null` stays null).
    fn entry_of(file: &Value, entry: &Value) -> BoardEntry {
        let over = |defaults: &Value, value: &Value| {
            let mut merged = defaults.as_object().unwrap().clone();
            for (key, field) in value.as_object().unwrap() {
                merged.insert(key.clone(), field.clone());
            }
            Value::Object(merged)
        };
        let issue = if entry["issue"].is_null() {
            Value::Null
        } else {
            over(&file["issue"], &entry["issue"])
        };
        serde_json::from_value(json!({"item": over(&file["item"], &entry["item"]), "issue": issue}))
            .unwrap()
    }

    fn key(text: &str) -> IssueKey {
        let (repo, number) = text.split_once('#').unwrap();
        IssueKey {
            repo: RepoName::new(repo).unwrap(),
            number: number.parse().unwrap(),
        }
    }

    /// The case file's clones, each in a folder of its repository's name.
    fn clones(file: &Value) -> Vec<CloneCandidate> {
        let repos: Vec<RepoName> = serde_json::from_value(file["clones"].clone()).unwrap();
        repos
            .into_iter()
            .map(|repo| CloneCandidate {
                folder: repo.name().to_owned(),
                host: crate::domain::HostName::new("local").unwrap(),
                repo,
            })
            .collect()
    }

    fn candidate(repo: &str, folder: &str) -> CloneCandidate {
        CloneCandidate {
            repo: RepoName::new(repo).unwrap(),
            folder: folder.to_owned(),
            host: crate::domain::HostName::new("local").unwrap(),
        }
    }

    fn rows(file: &Value, entries: &Value) -> Vec<super::Row> {
        let entries: Vec<BoardEntry> = entries
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry_of(file, entry))
            .collect();
        let clones = clones(file);
        let status = |_: &RepoName| StatusWords::default();
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &BTreeSet::new(),
            status: &status,
        };
        rows_of(&entries, &ctx)
    }

    #[test]
    fn classes_from_the_shared_cases() {
        let file = cases("classify");
        let board: BTreeSet<IssueKey> = file["board"]
            .as_array()
            .unwrap()
            .iter()
            .map(|text| key(text.as_str().unwrap()))
            .collect();
        let clones = clones(&file);
        let all = file["cases"].as_array().unwrap();
        assert!(all.iter().any(|case| case["rustOnly"] == true));
        for case in all {
            let status = case["board"]
                .as_object()
                .map_or_else(StatusWords::default, words_of_case);
            let ctx = ClassifyContext {
                me: file["me"].as_str().unwrap(),
                board: &board,
                elsewhere: &BTreeSet::new(),
                clones: &clones,
                status: &status,
            };
            let (class, why) = classify(&entry_of(&file, &case["entry"]), &ctx);
            assert_eq!(
                (serde_json::to_value(class).unwrap(), json!(why)),
                (case["class"].clone(), case["why"].clone()),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn dispatch_order_from_the_shared_cases() {
        let file = cases("order");
        for case in file["cases"].as_array().unwrap() {
            let ids: Vec<String> = rows(&file, &case["entries"])
                .into_iter()
                .map(|row| row.id.as_str().to_owned())
                .collect();
            assert_eq!(json!(ids), case["order"], "{}", case["name"]);
        }
    }

    /// The priorities as `localeCompare` orders them: the engine's collation agrees.
    #[test]
    fn priorities_order_as_locale_compare_from_the_shared_cases() {
        let expected: Vec<String> =
            serde_json::from_value(cases("order")["priorities"].clone()).unwrap();
        let mut sorted = expected.clone();
        sorted.reverse();
        sorted.sort_by(|left, right| super::priority_order(Some(left), Some(right)));
        assert_eq!(sorted, expected);
    }

    #[test]
    fn the_root_collator_builds() {
        assert!(super::COLLATOR.is_some());
    }

    #[test]
    fn no_priority_comes_after_every_priority() {
        for priority in ["P0", "⭐ P1", "~", "~~", "高"] {
            assert_eq!(
                super::priority_order(None, Some(priority)),
                std::cmp::Ordering::Greater,
                "none after {priority:?}"
            );
            assert_eq!(
                super::priority_order(Some(priority), None),
                std::cmp::Ordering::Less,
                "{priority:?} before none"
            );
        }
    }

    #[test]
    fn two_items_with_no_priority_tie_on_priority() {
        assert_eq!(super::priority_order(None, None), std::cmp::Ordering::Equal);
    }

    #[test]
    fn a_literal_tilde_keeps_its_collation_place() {
        assert_eq!(
            super::priority_order(Some("~"), Some("P0")),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn briefs_from_the_shared_cases() {
        for case in cases("brief").as_array().unwrap() {
            let body = case["body"].as_str().unwrap_or_default();
            assert_eq!(
                brief_of(body),
                case["brief"].as_str().unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn a_cut_brief_never_splits_a_character() {
        let brief = brief_of(&format!("{}😀😀", "a".repeat(278)));
        assert_eq!(brief, format!("{}…", "a".repeat(278)));
    }

    #[test]
    fn issue_facts_from_the_shared_cases() {
        let file = cases("facts");
        for case in file["cases"].as_array().unwrap() {
            let entries = json!([case["entry"], {"item": {"n": 16}, "issue": {}}]);
            let n = case["entry"]["item"]["n"].as_u64().unwrap();
            let row = rows(&file, &entries)
                .into_iter()
                .find(|row| u64::from(row.n) == n)
                .unwrap();
            assert_eq!(
                serde_json::to_value(row.class).unwrap(),
                case["class"],
                "{}",
                case["name"]
            );
            assert_eq!(
                serde_json::to_value(facts_with_why(&row, row.why.as_deref())).unwrap(),
                case["facts"],
                "{}",
                case["name"]
            );
        }
    }

    /// The first state of a shared state case, as the booting batch `b1` of its source.
    fn state_of_case(file: &Value, case: &Value) -> crate::domain::HudState {
        let rows = rows(file, &case["entries"]);
        let repos: BTreeSet<RepoName> = serde_json::from_value(case["repos"].clone()).unwrap();
        let source: Source = serde_json::from_value::<OldScope>(case["scope"].clone())
            .unwrap()
            .into();
        let mut workspace = Workspace::default();
        let id = BatchId::new("b1").unwrap();
        workspace.batches.insert(
            id.clone(),
            Batch {
                id,
                name: source.label(),
                mark: source.mark(None),
                source,
                iteration: None,
                state: BatchState::Booting,
                new_items: NewItems::Ask,
                repos: BTreeSet::new(),
                began_at: 0,
                done_at: None,
                boarded: false,
                board_awaited: false,
                board_error: None,
                elsewhere: std::collections::BTreeMap::new(),
                usage_marks: None,
                pace: crate::domain::rating_pace::RatePace::default(),
                status_options: Vec::new(),
            },
        );
        first_state(
            &rows,
            &FirstState {
                iteration: case["iteration"].as_str(),
                repos: &repos,
                workspace: &workspace,
            },
        )
    }

    /// P5-R38: a no-clone row waits for its clone (its Tie makes it); no hint of a clone folder.
    #[test]
    fn the_no_clone_row_waits_for_its_clone() {
        let file = cases("state");
        let id = ItemId::new("globex-tool-3").unwrap();
        let case = file["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["state"]["items"].get(id.as_str()).is_some())
            .unwrap();
        let state = state_of_case(&file, case);
        assert_eq!(state.items[&id].next.as_deref(), Some(WAITS_FOR_A_CLONE));
    }

    /// The case's doc is the reference, its `run` read as the batch. The engine's adds each
    /// Item's `history` (`{}`, a field `Item` always writes) and its `batch`.
    #[test]
    fn first_states_from_the_shared_cases() {
        let file = cases("state");
        let all = file["cases"].as_array().unwrap();
        assert!(all.iter().any(|case| case["rustOnly"] == true));
        for case in all {
            let state = state_of_case(&file, case);
            let mut wire = serde_json::to_value(&state).unwrap();
            // The case's `run` is the batch's iteration and repositories.
            let batch = &wire["workspace"]["batches"]["b1"];
            let run = &case["state"]["run"];
            for key in ["iteration", "repos"] {
                assert_eq!(batch[key], run[key], "{} {key}", case["name"]);
            }
            wire.as_object_mut().unwrap().remove("workspace");
            for item in wire["items"].as_object_mut().unwrap().values_mut() {
                assert_eq!(item["history"], json!({}));
                assert_eq!(item["batch"], json!("b1"), "each Item is in the batch");
                item.as_object_mut().unwrap().remove("history");
                item.as_object_mut().unwrap().remove("batch");
            }
            let mut expected = case["state"].clone();
            expected.as_object_mut().unwrap().remove("run");
            assert_eq!(wire, expected, "{}", case["name"]);
        }
    }

    /// A shared case's `board`: its `status` words over the default Setup's (the cases keep
    /// the old profile's shape).
    fn words_of_case(board: &Map<String, Value>) -> StatusWords {
        let mut words = serde_json::to_value(StatusWords::default()).unwrap();
        for (key, word) in board["status"].as_object().unwrap() {
            words[key] = word.clone();
        }
        serde_json::from_value(words).unwrap()
    }

    /// The Setup's Board row's words are what the Class table reads, its in-review word too
    /// (settable since P1): a row in that word with no open PR is held as In Review's is.
    #[test]
    fn the_board_words_come_from_the_setup_and_in_review_is_settable() {
        let mut state: crate::domain::HudState =
            serde_json::from_value(json!({"run": null, "items": {}, "questions": {}})).unwrap();
        crate::domain::examples::set_up(
            &mut state,
            "acme/demo",
            json!({"board": {"words": {"done": "Shipped", "progress": "Doing",
                "review": "Code review", "hold": "Paused"}}}),
        );
        let setup = crate::domain::repo_setup::setup_of(
            &state,
            &std::collections::BTreeMap::new(),
            "acme/demo",
        );
        let words = &setup.status_words();
        assert_eq!(
            (
                words.done.as_str(),
                words.in_progress.as_str(),
                words.in_review.as_str(),
                words.hold.as_str()
            ),
            ("Shipped", "Doing", "Code review", "Paused")
        );
        assert!(
            setup.moves_cards(),
            "a Setup that names its board moves cards"
        );
        let file = cases("classify");
        let board: BTreeSet<IssueKey> = BTreeSet::new();
        let clones = clones(&file);
        let ctx = ClassifyContext {
            me: file["me"].as_str().unwrap(),
            board: &board,
            elsewhere: &BTreeSet::new(),
            clones: &clones,
            status: words,
        };
        let entry = json!({"item": {"n": 36, "status": "Code review"}, "issue": {}});
        assert_eq!(
            classify(&entry_of(&file, &entry), &ctx),
            (
                Class::Blocked,
                Some("In Review without an open PR that closes it".to_owned())
            )
        );
        let default = crate::domain::repo_setup::ResolvedSetup::defaults();
        assert_eq!(default.status_words(), StatusWords::default());
        assert!(
            !default.moves_cards(),
            "the default Setup names no board: no card moves, as the default profile"
        );
    }

    /// Issue #12: a row names who has its issue when the user is not among them (another
    /// person's issue); none when the user has it, or nobody does. Its Item keeps them.
    #[test]
    fn a_row_names_other_people_only_when_the_user_is_not_among_them() {
        let file = cases("classify");
        let clones = clones(&file);
        let status = |_: &RepoName| StatusWords::default();
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &BTreeSet::new(),
            status: &status,
        };
        let assigned = |n: u32, logins: &[&str]| {
            let nodes: Vec<Value> = logins.iter().map(|login| json!({"login": login})).collect();
            entry_of(
                &file,
                &json!({"item": {"n": n}, "issue": {"assignees": {"nodes": nodes}}}),
            )
        };
        let entries = [
            assigned(1, &["ann", "bob"]),
            assigned(2, &["acme-demo", "bob"]),
            assigned(3, &[]),
        ];

        let rows = rows_of(&entries, &ctx);
        let others = |n: u32| {
            let row = rows.iter().find(|row| row.n == n).unwrap();
            (row.others.clone(), item_of(row).assigned_to_others)
        };

        assert_eq!(
            others(1),
            (
                vec!["ann".to_owned(), "bob".to_owned()],
                vec!["ann".to_owned(), "bob".to_owned()]
            )
        );
        assert_eq!(others(2), (Vec::new(), Vec::new()), "the user has it too");
        assert_eq!(others(3), (Vec::new(), Vec::new()), "nobody has it");
    }

    /// Issue #45: an Item names its issue's parent, in its own repository or another, so the
    /// HUD can draw an umbrella's children on its ground; none without a parent.
    #[test]
    fn an_item_names_its_parent_issue() {
        let file = cases("classify");
        let clones = clones(&file);
        let status = |_: &RepoName| StatusWords::default();
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &BTreeSet::new(),
            status: &status,
        };
        let with_parent = |n: u32, parent: Value| {
            entry_of(
                &file,
                &json!({"item": {"n": n}, "issue": {"parent": parent}}),
            )
        };
        let entries = [
            with_parent(
                1,
                json!({"number": 40, "url": "https://github.com/acme/demo/issues/40"}),
            ),
            with_parent(
                2,
                json!({"number": 7, "url": "https://github.com/acme/api/issues/7"}),
            ),
            with_parent(3, Value::Null),
        ];

        let rows = rows_of(&entries, &ctx);
        let parent = |n: u32| item_of(rows.iter().find(|row| row.n == n).unwrap()).parent;

        assert_eq!(parent(1), Some(ItemId::new("acme-demo-40").unwrap()));
        assert_eq!(
            parent(2),
            Some(ItemId::new("acme-api-7").unwrap()),
            "another repository"
        );
        assert_eq!(parent(3), None, "no parent");
    }

    /// Issue #12: the words of whom a project filter takes Items of: its `assignee:` values
    /// (`@me` read "me"), `no:assignee`, a `-assignee:`, else every assignee.
    #[test]
    fn a_filters_assignee_words() {
        for (filter, words) in [
            (None, "all assignees"),
            (Some(""), "all assignees"),
            (Some("iteration:@current"), "all assignees"),
            (Some("iteration:@current assignee:@me"), "assigned to me"),
            (Some("assignee:ann,@me label:bug"), "assigned to ann, me"),
            (Some("assignee:ann assignee:bob"), "assigned to ann, bob"),
            (Some("no:assignee"), "no assignee"),
            (Some("-assignee:ann,bob"), "not assigned to ann, bob"),
            (Some("label:\"assignee:ann\""), "all assignees"),
        ] {
            assert_eq!(super::assignee_words(filter), words, "{filter:?}");
        }
    }

    #[test]
    fn view_queries_from_the_shared_cases() {
        for case in cases("scope")["viewQueries"].as_array().unwrap() {
            assert_eq!(
                view_query(case["filter"].as_str(), case["query"].as_str()),
                case["joined"].as_str().unwrap(),
                "{case}"
            );
        }
    }

    /// The recorded board through GraphQL gives the Items `projectItems` gives from the same
    /// board's `gh project item-list` listing (spec §3, "The project fields").
    #[test]
    fn project_fields_map_as_project_items_does() {
        let expected: Vec<BoardItem> =
            serde_json::from_value(cases("fields")["items"].clone()).unwrap();
        let recorded: Value = serde_json::from_str(include_str!(
            "../../../fixtures/github/project-acme-7-items.graphql.json"
        ))
        .unwrap();
        let mut items = Vec::new();
        let mut iterations = BTreeSet::new();
        for response in recorded["responses"].as_array().unwrap() {
            let page = &response["body"]["data"]["repositoryOwner"]["projectV2"]["items"];
            for node in page["nodes"].as_array().unwrap() {
                let content = &node["content"];
                let values: Vec<FieldValue> =
                    serde_json::from_value(node["fieldValues"]["nodes"].clone()).unwrap();
                let mut fields = project_entry(&values);
                iterations.insert(fields.iteration.take());
                let repo = (content["__typename"] == "Issue").then(|| {
                    RepoName::new(content["repository"]["nameWithOwner"].as_str().unwrap()).unwrap()
                });
                items.push(BoardItem {
                    repo,
                    n: content["number"]
                        .as_u64()
                        .map(|n| u32::try_from(n).unwrap()),
                    title: content["title"].as_str().unwrap().to_owned(),
                    fields,
                    review: None,
                });
            }
        }
        assert_eq!(items, expected);
        assert_eq!(
            iterations,
            BTreeSet::from([None, Some("Iteration 4".to_owned())])
        );
    }

    #[test]
    fn a_number_field_reads_as_javascript_writes_it() {
        let fields: BoardFields =
            serde_json::from_value(json!({"priority": 1, "estimate": 2.5, "status": null}))
                .unwrap();
        assert_eq!(
            (
                fields.priority.as_deref(),
                fields.estimate.as_deref(),
                fields.status
            ),
            (Some("1"), Some("2.5"), None)
        );
        let whole: BoardFields = serde_json::from_value(json!({"estimate": 2.0})).unwrap();
        assert_eq!(whole.estimate.as_deref(), Some("2"));
    }

    #[test]
    fn the_first_priority_field_wins_and_status_is_the_single_select_named_status() {
        let values: Vec<FieldValue> = serde_json::from_value(json!([
            {"__typename": "ProjectV2ItemFieldTextValue", "text": "Todo", "field": {"name": "Status"}},
            {"__typename": "ProjectV2ItemFieldSingleSelectValue", "name": "In Progress", "field": {"name": "Status"}},
            {"__typename": "ProjectV2ItemFieldRepositoryValue"},
            {"__typename": "ProjectV2ItemFieldNumberValue", "number": 3, "field": {"name": "Sub-priority"}},
            {"__typename": "ProjectV2ItemFieldSingleSelectValue", "name": "P0", "field": {"name": "Priority"}},
            {"__typename": "ProjectV2ItemFieldTextValue", "text": "3 pts", "field": {"name": "Estimate"}},
        ]))
        .unwrap();
        let fields = project_entry(&values);
        assert_eq!(
            (
                fields.status.as_deref(),
                fields.priority.as_deref(),
                fields.estimate.as_deref()
            ),
            (Some("In Progress"), Some("3"), Some("3 pts"))
        );
    }

    #[test]
    fn a_blank_priority_text_on_the_board_is_no_priority() {
        for blank in ["", "  ", "\u{a0}\t"] {
            let values: Vec<FieldValue> = serde_json::from_value(json!([
                {"__typename": "ProjectV2ItemFieldTextValue", "text": blank, "field": {"name": "Priority"}},
            ]))
            .unwrap();
            assert_eq!(project_entry(&values).priority, None, "{blank:?}");
        }
    }

    #[test]
    fn a_blank_priority_in_a_row_is_no_priority() {
        let fields: BoardFields = serde_json::from_value(json!({"priority": "  "})).unwrap();
        assert_eq!(fields.priority, None);
    }

    /// P5-R38: a row whose repository no machine holds, a near miss or not, is `todo` and waits
    /// for its clone (its Tie makes it); the Item's `next` says so, and no hint of a clone folder.
    #[test]
    fn a_row_with_no_clone_waits_for_its_clone_near_miss_or_not() {
        let file = cases("classify");
        let entry = entry_of(
            &file,
            &json!({"item": {"repo": "acme/web", "n": 5}, "issue": {}}),
        );
        let mut clones = clones(&file);
        clones.push(candidate("globex/web", "web"));
        let status = |_: &RepoName| StatusWords::default();
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &BTreeSet::new(),
            status: &status,
        };

        let rows = rows_of(&[entry], &ctx);

        assert_eq!(
            (rows[0].class, rows[0].why.as_deref()),
            (Class::Todo, Some(WAITS_FOR_A_CLONE))
        );
        assert_eq!(item_of(&rows[0]).next.as_deref(), Some(WAITS_FOR_A_CLONE));
    }

    /// I3 (R11): an umbrella whose children are all in another group of the workspace (none
    /// on its own board) is an umbrella still, never `todo`.
    #[test]
    fn an_umbrella_whose_children_are_elsewhere_is_an_umbrella() {
        let file = cases("classify");
        let clones = clones(&file);
        let status = |_: &RepoName| StatusWords::default();
        let entry = entry_of(
            &file,
            &json!({"item": {"n": 100, "title": "Audit trail"}, "issue": {
                "subIssuesSummary": {"total": 1, "completed": 0},
                "subIssues": {"nodes": [{"number": 16, "repository": {"nameWithOwner": "acme/demo"}}]}}}),
        );
        let classed = |elsewhere: &BTreeSet<IssueKey>| {
            let ctx = BoardContext {
                me: file["me"].as_str().unwrap(),
                clones: &clones,
                elsewhere,
                status: &status,
            };
            rows_of(std::slice::from_ref(&entry), &ctx)[0].class
        };

        assert_eq!(classed(&BTreeSet::new()), Class::Todo, "no child known");
        assert_eq!(
            classed(&BTreeSet::from([key("acme/demo#16")])),
            Class::Umbrella
        );
    }

    /// Issue #42: an issue's open sub-issues and unchecked tasks travel to its Item, and an
    /// umbrella's line names its open tasks beside its children.
    #[test]
    fn an_epics_unfinished_work_reaches_its_item_and_its_umbrella_line() {
        let file = cases("classify");
        let clones = clones(&file);
        let status = |_: &RepoName| StatusWords::default();
        let elsewhere = BTreeSet::from([key("acme/demo#16")]);
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &elsewhere,
            status: &status,
        };
        let row = |issue: Value| {
            let entry = entry_of(
                &file,
                &json!({"item": {"n": 100, "title": "Audit trail"}, "issue": issue}),
            );
            rows_of(std::slice::from_ref(&entry), &ctx).remove(0)
        };
        let umbrella = row(json!({
            "body": "- [ ] docs\n- [x] api",
            "subIssuesSummary": {"total": 3, "completed": 1},
            "subIssues": {"nodes": [{"number": 16, "repository": {"nameWithOwner": "acme/demo"}}]}}));
        let checklist = row(json!({"body": "- [ ] docs\n- [ ] api"}));
        let finished = row(json!({"body": "- [x] docs"}));

        assert_eq!(umbrella.class, Class::Umbrella);
        assert_eq!(
            umbrella.why.as_deref(),
            Some("1/3 children closed, 1 task open")
        );
        assert_eq!(
            item_of(&umbrella).unfinished,
            Some(Unfinished {
                open_sub_issues: 2,
                sub_issues: 3,
                open_tasks: 1,
                open_blockers: 0,
            })
        );
        assert_eq!(checklist.class, Class::Todo);
        assert_eq!(
            item_of(&checklist)
                .unfinished
                .map(|unfinished| unfinished.open_tasks),
            Some(2)
        );
        assert_eq!(item_of(&finished).unfinished, None);
    }

    /// Issue #37: a parent another person's open issue blocks is an umbrella once its sub-issue
    /// is in the scope; its blocker is its "Blocked by" link, and the blocked work stays its own.
    #[test]
    fn a_blocked_parent_is_an_umbrella_with_its_blocker_as_a_link() {
        let file = cases("classify");
        let clones = clones(&file);
        let status = |_: &RepoName| StatusWords::default();
        let elsewhere = BTreeSet::from([key("acme/demo#21")]);
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &elsewhere,
            status: &status,
        };
        let entry = entry_of(
            &file,
            &json!({"item": {"n": 12, "title": "Frame access"}, "issue": {
                "blockedBy": {"nodes": [{"number": 3, "state": "OPEN",
                    "url": "https://github.com/acme/api/issues/3",
                    "repository": {"nameWithOwner": "acme/api"},
                    "assignees": {"nodes": [{"login": "reviewer-a"}]}}]},
                "subIssuesSummary": {"total": 1, "completed": 0},
                "subIssues": {"nodes": [{"number": 21, "repository": {"nameWithOwner": "acme/demo"}}]}}}),
        );
        let row = rows_of(std::slice::from_ref(&entry), &ctx).remove(0);
        let item = item_of(&row);

        assert_eq!(item.class, Class::Umbrella);
        let links = item.links.unwrap();
        assert!(
            links.iter().any(|link| link.label == "Blocked by #3"
                && link.url == "https://github.com/acme/api/issues/3"),
            "{links:?}"
        );
        assert_eq!(
            item.unfinished.map(|unfinished| unfinished.open_blockers),
            Some(1)
        );
    }

    /// Issue #30: the HUD's fixture engine reads another person's wait by this lead, from the
    /// shared `fixtures/hud-lines.json`.
    #[test]
    fn the_wait_on_a_person_is_the_huds() {
        let lines: Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["waitsOn"], super::WAITS_ON);
    }

    /// An Item blocked for no local clone is told by its line, the hint or a near miss's.
    #[test]
    fn an_item_blocked_for_no_clone_is_told_by_its_line() {
        let file = cases("classify");
        let clones = clones(&file);
        let status = |_: &RepoName| StatusWords::default();
        let ctx = BoardContext {
            me: file["me"].as_str().unwrap(),
            clones: &clones,
            elsewhere: &BTreeSet::new(),
            status: &status,
        };
        let item = |repo: &str| {
            let entry = entry_of(&file, &json!({"item": {"repo": repo, "n": 5}, "issue": {}}));
            item_of(&rows_of(&[entry], &ctx)[0])
        };
        // An old store's Items: blocked with the hint, or with a near miss's line.
        let stored = |next: &str| {
            let mut item = item("acme/web");
            item.class = Class::Blocked;
            item.next = Some(next.to_owned());
            item
        };
        let mut other = stored("In Review without an open PR that closes it");
        other.class = Class::Blocked;

        assert!(blocked_for_no_clone(&stored(NO_CLONE_HINT)), "the hint");
        assert!(
            blocked_for_no_clone(&stored(
                "no local clone of acme/web: found web with origin globex/web; fix its remote · unassigned"
            )),
            "a near miss"
        );
        assert!(
            !blocked_for_no_clone(&item("acme/web")),
            "P5-R38: a todo Item waiting for its clone"
        );
        assert!(!blocked_for_no_clone(&other), "another block");
        assert!(!blocked_for_no_clone(&item("acme/demo")), "a todo Item");
    }

    /// A card on `project`, whose board has the Status words `words`.
    fn card_on(card: &str, project: &str, words: &[&str]) -> IssueCard {
        IssueCard {
            card: card.to_owned(),
            board: BoardIds {
                project_id: project.to_owned(),
                status_field_id: format!("{project}-status"),
                options: words
                    .iter()
                    .map(|word| ((*word).to_owned(), format!("{project}-{word}")))
                    .collect(),
            },
        }
    }

    fn moved(cards: Vec<IssueCard>, own: Option<&str>) -> Result<String, NoCardToMove> {
        card_to_move(cards, own, "Done").map(|card| card.card)
    }

    /// Ruling R25: a reader with no card of the issue moves the issue's own card.
    #[test]
    fn the_issues_one_card_is_the_card_to_move() {
        let cards = vec![card_on("PVTI_1", "PVT_a", &["Todo", "Done"])];

        assert_eq!(moved(cards, None), Ok("PVTI_1".to_owned()));
    }

    #[test]
    fn a_card_on_the_readers_own_project_comes_first() {
        let cards = vec![
            card_on("PVTI_1", "PVT_a", &["Done"]),
            card_on("PVTI_2", "PVT_b", &["Done"]),
        ];

        assert_eq!(moved(cards, Some("PVT_b")), Ok("PVTI_2".to_owned()));
    }

    /// Ruling R25-b: with no own card, the only card whose board has the word moves.
    #[test]
    fn else_the_only_card_whose_board_has_the_status() {
        let cards = vec![
            card_on("PVTI_1", "PVT_a", &["Todo"]),
            card_on("PVTI_2", "PVT_b", &["Done"]),
        ];

        assert_eq!(moved(cards, Some("PVT_x")), Ok("PVTI_2".to_owned()));
    }

    /// Ruling R25-b: two boards with the word, none the reader's own, move nothing; the
    /// refusal counts every board the issue is on.
    #[test]
    fn two_boards_with_the_status_and_none_own_move_no_card() {
        let cards = vec![
            card_on("PVTI_1", "PVT_a", &["Todo"]),
            card_on("PVTI_2", "PVT_b", &["Done"]),
            card_on("PVTI_3", "PVT_c", &["Done"]),
        ];

        assert_eq!(
            moved(cards, Some("PVT_x")),
            Err(NoCardToMove::OnManyBoards { boards: 3 })
        );
        assert_eq!(
            on_many_boards_line(21, 3),
            "#21 is on 3 boards, none is this batch's: move its card by hand"
        );
    }

    /// Cards on no board with the word: the move says "no such Status", never "no card".
    #[test]
    fn cards_without_the_status_are_no_such_status() {
        let cards = vec![card_on("PVTI_1", "PVT_a", &["Todo"])];

        assert_eq!(moved(cards, None), Err(NoCardToMove::NoSuchStatus));
    }

    #[test]
    fn an_issue_on_no_board_has_no_card_to_move() {
        assert_eq!(moved(Vec::new(), None), Err(NoCardToMove::NoCard));
    }

    /// The Review desk's carrier: a review search hit through the Class table and `item_of`.
    mod reviews {
        use super::super::{
            BoardContext, BoardEntry, BoardFields, BoardItem, StatusWords, carry_review, item_of,
            rows_of,
        };
        use crate::domain::item::{Class, ItemNumber};
        use crate::domain::quick_read::QuickRead;
        use crate::domain::review_items::{ReviewHit, SentVerdict};
        use crate::domain::review_write::ReviewEvent;
        use crate::domain::{FlowId, Item, ItemId, RepoName, Timestamp};
        use std::collections::BTreeSet;

        const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
        const NEWER: &str = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706";

        fn hit(head: &str) -> ReviewHit {
            ReviewHit {
                repo: RepoName::new("acme/api").unwrap(),
                n: 482,
                title: "Bump serde from 1.0.210 to 1.0.215".to_owned(),
                created_at: Timestamp::new("2026-12-06T08:12:00.000Z").unwrap(),
                head: head.to_owned(),
                base: "main".to_owned(),
                draft: false,
                head_in_fork: Some(false),
                author: "dependabot[bot]".to_owned(),
                author_is_bot: true,
            }
        }

        fn entry(hit: &ReviewHit) -> BoardEntry {
            BoardEntry {
                item: BoardItem {
                    repo: Some(hit.repo.clone()),
                    n: Some(hit.n),
                    title: hit.title.clone(),
                    fields: BoardFields::default(),
                    review: Some(hit.clone()),
                },
                issue: None,
            }
        }

        fn rows(entries: &[BoardEntry]) -> Vec<super::super::Row> {
            let status = |_: &RepoName| StatusWords::default();
            let elsewhere = BTreeSet::new();
            rows_of(
                entries,
                &BoardContext {
                    me: "acme-demo",
                    clones: &[],
                    elsewhere: &elsewhere,
                    status: &status,
                },
            )
        }

        fn item(hit: &ReviewHit) -> Item {
            item_of(&rows(&[entry(hit)])[0])
        }

        /// A hit is the review item of its PR: in review, on its PR at the hit's head, with
        /// the request read from the hit. It is no issue (no key) and no draft item of the
        /// board, though the Class table reads no issue for it.
        #[test]
        fn a_hit_becomes_an_in_review_item_on_its_pr() {
            let rows = rows(&[entry(&hit(HEAD))]);
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert_eq!(row.id, ItemId::new("acme-api-482").unwrap());
            assert_eq!(row.class, Class::InReview);
            assert_eq!(row.key, None);
            let item = item_of(row);
            assert_eq!(item.class, Class::InReview);
            assert_eq!(item.n, ItemNumber::Int(482));
            assert_eq!(item.repo, "acme/api");
            let pr = item.pr.as_ref().unwrap();
            assert_eq!(pr.number, 482);
            assert_eq!(pr.head.as_deref(), Some(HEAD));
            assert!(!pr.fork);
            let review = item.requested_review.as_ref().unwrap();
            assert_eq!(review.author, "dependabot[bot]");
            assert!(review.author_is_bot);
            assert_eq!(review.head, HEAD);
            assert_eq!(review.base, "main");
            assert_eq!(item.issue_key(), None);
            assert_eq!(
                item.flow,
                Some(FlowId::new(crate::domain::flow::REVIEW_REQUEST_FLOW).unwrap())
            );
            assert_eq!(item.next, None, "no blocked draft item's why");
        }

        /// F17: the heads a review item stores are the full oid, never the 12 characters a
        /// facts line shows.
        #[test]
        fn every_stored_head_is_a_full_oid() {
            let item = item(&hit(HEAD));
            assert_eq!(item.pr.unwrap().head.unwrap().len(), 40);
            assert_eq!(item.requested_review.unwrap().head.len(), 40);
        }

        /// The maintainer's point 5: a draft PR gets no row; it gets one once marked ready.
        #[test]
        fn a_draft_pr_gets_no_row() {
            let mut draft = hit(HEAD);
            draft.draft = true;
            assert_eq!(rows(&[entry(&draft)]), Vec::new());
        }

        /// A head in a fork whose state the read did not give runs no code: its PR reads as a
        /// fork's, which no fix round pushes to.
        #[test]
        fn an_unread_fork_state_reads_as_a_fork() {
            let mut unread = hit(HEAD);
            unread.head_in_fork = None;
            let item = item(&unread);
            assert!(item.pr.unwrap().fork);
            assert_eq!(item.requested_review.unwrap().head_in_fork, None);
        }

        /// A newer hit refreshes what the PR is (its head, base, draft, title, fork) and keeps
        /// everything the item learnt: its read, its verdict, its history, its PR's gates.
        #[test]
        fn a_newer_hit_keeps_the_items_read() {
            let at = Timestamp::new("2026-12-07T09:30:00.000Z").unwrap();
            let mut was = item(&hit(HEAD));
            {
                let review = was.requested_review.as_mut().unwrap();
                let read: QuickRead = serde_json::from_value(serde_json::json!({
                    "head": HEAD, "summary": "A patch bump.", "risk": "low",
                    "proposed": "approve", "byRule": true, "at": "2026-12-07T09:30:00.000Z"}))
                .unwrap();
                review.read = Some(read);
                review.verdict = Some(SentVerdict {
                    event: ReviewEvent::Comment,
                    commit: HEAD.to_owned(),
                    at: Some(at.clone()),
                    on_github: false,
                });
                review.request = 1;
            }
            was.add_line(&at, "listed by the review search".to_owned());
            was.pr.as_mut().unwrap().review = Some("REVIEW_REQUIRED".to_owned());
            let mut newer = hit(NEWER);
            newer.title = "Bump serde from 1.0.210 to 1.0.216".to_owned();
            newer.base = "release".to_owned();
            newer.head_in_fork = Some(true);
            let mut fresh = item(&newer);

            assert!(carry_review(&mut fresh, &was));

            let review = fresh.requested_review.as_ref().unwrap();
            let kept = was.requested_review.as_ref().unwrap();
            assert_eq!(review.read, kept.read);
            assert_eq!(review.verdict, kept.verdict);
            assert_eq!(review.request, 1);
            assert_eq!(review.head, NEWER);
            assert_eq!(review.base, "release");
            assert_eq!(review.head_in_fork, Some(true));
            assert_eq!(fresh.title, "Bump serde from 1.0.210 to 1.0.216");
            assert_eq!(fresh.history, was.history);
            let pr = fresh.pr.as_ref().unwrap();
            assert_eq!(pr.head.as_deref(), Some(NEWER));
            assert!(pr.fork);
            assert_eq!(pr.review.as_deref(), Some("REVIEW_REQUIRED"));
        }

        /// The carry of a review item applies to review items only.
        #[test]
        fn an_issue_item_is_no_review_carry() {
            let mut fresh = item(&hit(HEAD));
            let mut was = fresh.clone();
            was.requested_review = None;
            assert!(!carry_review(&mut fresh, &was));
            assert!(
                fresh.requested_review.is_some(),
                "a refused carry leaves the fresh row as it was"
            );
        }
    }
}
