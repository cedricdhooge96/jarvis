//! The probe while a Run waits (spec §3, Polling; D6): what one cheap look at the scope sees,
//! and what changed since the last one. `fixtures/port-cases/probe.json` holds the cases.
//!
//! A [`BoardProbe`] has one line per Item of the source (its board Status, else its issue's
//! state, and its issue's `updatedAt`) and one per blocker of each On Hold Item, so a closed
//! blocker is a change the batch reacts to. [`probe_diff`] names the Items whose lines differ: a blocker's
//! change is its Item's. The line holds `updatedAt` on purpose: it moves
//! on a body or a comment, and only a different text hash then rates the Item again.
//!
//! The review search (the Review desk) has one line per PR that requests the user's review,
//! [`ProbeKey::Review`], its head and draft state, never an `updatedAt`. A line one complete read
//! does not list stays in the baseline for one more ([`BoardProbe::keep_missed_reviews`]), so
//! only a second miss in a row is in [`ReviewLines::gone`]: a lagging search index withdraws
//! nothing. Those gone lines are the change's `unlisted` ([`BoardChange::unlisted`]): a review
//! item is read as a PR, never through [`gone_as`], which reads issues. A draft PR is still
//! listed, so a PR back to draft is never gone. A PR that left the search after the user's
//! verdict and comes back is a new request ([`listed_again`]).
//!
//! What a change commits is `rules`'; [`BoardChange`] is the poll's reaction, as data.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::board::{Issue, IssueKey, IssueState, PullRequestState, Row};
use super::carry::blocked_by_the_batch;
use super::hold::HoldMove;
use super::ids::{ItemId, RepoName, Timestamp};
use super::item::Item;
use super::pr_facts::Mergeable;
use super::rating::TextHash;
use super::review_items::{RequestedReview, ReviewHit};

/// The `next` of an Item whose issue closed and left the scope.
pub(crate) const GONE_CLOSED: &str = "closed";

/// The `next` of an Item that left the scope while its issue is open.
pub(crate) const GONE_LEFT_THE_SCOPE: &str = "left the scope";

/// The lead of the line of an Item that ends because it left the board's rows, before how it
/// ended (`done`, [`GONE_CLOSED`], [`GONE_LEFT_THE_SCOPE`]): its clean up counts from this line
/// (`clean_up::sent_at`; bounded resources, Task 3).
pub(crate) const GONE_FROM_THE_BOARD: &str = "gone from the board: ";

/// What one probe line is about: an Item of the scope, or a blocker of an On Hold Item.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProbeKey {
    /// An Item's issue.
    Item(IssueKey),
    /// A blocker of the On Hold Item `item`.
    Blocker {
        /// The held Item.
        item: IssueKey,
        /// The issue it waits on.
        blocker: IssueKey,
    },
    /// The PR `number` the Run follows for the Item `item` (Plan 3A): its line moves with a
    /// push, a state or draft change, the checks' rollup and `updatedAt`, and is never its
    /// Item's change ([`ProbeDiff::pulls`]). Keyed by the Item's id, so a request-born
    /// Item (`req-<k>`, no issue) is followed too.
    Pull {
        /// The Item.
        item: ItemId,
        /// Its PR's number.
        number: u32,
    },
    /// The PR `number` the review search lists, for the review item `item` it makes. Its own
    /// key, never an [`IssueKey`]: a PR's number read as an issue answers `NOT_FOUND`.
    Review {
        /// The review item.
        item: ItemId,
        /// The PR's number.
        number: u32,
    },
}

/// What a probe saw of one key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProbeLine {
    /// The board Status, else the issue's state (`OPEN`, `CLOSED`); a blocker's state.
    pub status: Option<String>,
    /// When the issue last changed, when the probe reads it.
    pub updated_at: Option<Timestamp>,
    /// A review line the last complete read did not list, kept for one more read
    /// ([`BoardProbe::keep_missed_reviews`]); no part of what the line says.
    pub missed: bool,
}

impl ProbeLine {
    /// Whether the two lines say the same: the miss mark aside.
    fn says_the_same(&self, other: &Self) -> bool {
        self.status == other.status && self.updated_at == other.updated_at
    }
}

/// What one `ProbePulls` read saw of one followed PR: what moves when the PR's facts may have
/// changed (a push, a state or draft change, the checks' rollup, a conflict, a reply, a
/// review).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullLine {
    /// Open, closed or merged.
    pub state: PullRequestState,
    /// A draft.
    pub draft: bool,
    /// When the PR last changed (claim D: a thread reply and a resolve move it, 5 to 10 s late).
    pub updated_at: Timestamp,
    /// The full head commit oid.
    pub head_oid: String,
    /// The head commit's check rollup state (`SUCCESS`, `PENDING`, `FAILURE`, …); none before
    /// any check.
    pub rollup: Option<String>,
    /// Whether it merges cleanly: a base-branch change that makes it conflict moves no
    /// `updatedAt`, so this is the conflict trigger.
    pub mergeable: Mergeable,
}

/// One probe of a scope: a line per key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardProbe(pub BTreeMap<ProbeKey, ProbeLine>);

impl BoardProbe {
    /// Adds the line of the Item `key`.
    pub fn item(&mut self, key: IssueKey, status: Option<String>, updated_at: Option<Timestamp>) {
        self.0.insert(
            ProbeKey::Item(key),
            ProbeLine {
                status,
                updated_at,
                missed: false,
            },
        );
    }

    /// Adds the line of the review search's PR `hit`: its head and whether it is a draft. A
    /// title, a comment or a time is no change of it (the search reads no `updatedAt`); a
    /// push is, and a draft marked ready is, which gives the PR its row.
    pub fn review(&mut self, hit: &ReviewHit) {
        let draft = if hit.draft { "draft" } else { "ready" };
        self.0.insert(
            ProbeKey::Review {
                item: ItemId::of_issue(&hit.repo, hit.n),
                number: hit.n,
            },
            ProbeLine {
                status: Some(format!("{} {draft}", hit.head)),
                updated_at: None,
                missed: false,
            },
        );
    }

    /// Keeps each review line of `last` (the baseline) that this complete read does not list
    /// and `last` had listed, marked missed: only a second miss in a row lets it go. A
    /// search's index can lag a moment; a request is withdrawn on two reads, never on one.
    pub(crate) fn keep_missed_reviews(&mut self, last: &Self) {
        let missed: Vec<(ProbeKey, ProbeLine)> = last
            .0
            .iter()
            .filter(|(key, line)| {
                matches!(key, ProbeKey::Review { .. }) && !line.missed && !self.0.contains_key(key)
            })
            .map(|(key, line)| {
                let mut kept = line.clone();
                kept.missed = true;
                (key.clone(), kept)
            })
            .collect();
        self.0.extend(missed);
    }

    /// Adds a review line marked missed for review item `item` (PR `number`) when this read
    /// does not list it: the stored item a resumed read lacks counts as missed once, so one
    /// more complete miss puts it in the gone lines.
    pub(crate) fn missed_review(&mut self, item: ItemId, number: u32) {
        self.0
            .entry(ProbeKey::Review { item, number })
            .or_insert(ProbeLine {
                status: None,
                updated_at: None,
                missed: true,
            });
    }

    /// Takes the review lines of `last` in place of this probe's: a read that does not
    /// search (the PR lines alone) keeps what the last search saw.
    pub(crate) fn keep_reviews(&mut self, last: &Self) {
        self.0
            .retain(|key, _| !matches!(key, ProbeKey::Review { .. }));
        self.0.extend(
            last.0
                .iter()
                .filter(|(key, _)| matches!(key, ProbeKey::Review { .. }))
                .map(|(key, line)| (key.clone(), line.clone())),
        );
    }

    /// Replaces the blocker lines of the held Item `item` with `blockers`, each with its state.
    pub(crate) fn hold(
        &mut self,
        item: &IssueKey,
        blockers: impl IntoIterator<Item = (IssueKey, IssueState)>,
    ) {
        self.0
            .retain(|key, _| !matches!(key, ProbeKey::Blocker { item: held, .. } if held == item));
        for (blocker, state) in blockers {
            let status = match state {
                IssueState::Open => "OPEN",
                IssueState::Closed => "CLOSED",
            };
            self.0.insert(
                ProbeKey::Blocker {
                    item: item.clone(),
                    blocker,
                },
                ProbeLine {
                    status: Some(status.to_owned()),
                    updated_at: None,
                    missed: false,
                },
            );
        }
    }

    /// Drops the blocker lines of each Item not in `held`: its blockers are not watched any more.
    pub(crate) fn keep_held(&mut self, held: &BTreeSet<IssueKey>) {
        self.0.retain(
            |key, _| !matches!(key, ProbeKey::Blocker { item, .. } if !held.contains(item)),
        );
    }

    /// Sets the Status of the Item `key`'s line, as a move the Run made itself: the next
    /// probe sees it, and must not take it for a change.
    pub(crate) fn set_status(&mut self, key: &IssueKey, status: &str) {
        if let Some(line) = self.0.get_mut(&ProbeKey::Item(key.clone())) {
            line.status = Some(status.to_owned());
        }
    }

    /// Adds the line of the PR `number` the Run follows for the Item `item`: its status is
    /// the PR's state, draft, head, check rollup and conflict bit joined, its `updatedAt` kept
    /// (claim D: a reply or a resolve moves it, 5 to 10 s late; a check run or a base-branch
    /// change does not, so the rollup is the check trigger and the conflict bit the conflict's:
    /// `CONFLICTING` alone, `UNKNOWN` counting as clean).
    pub(crate) fn pull(&mut self, item: ItemId, number: u32, line: &PullLine) {
        let state = match line.state {
            PullRequestState::Open => "OPEN",
            PullRequestState::Closed => "CLOSED",
            PullRequestState::Merged => "MERGED",
        };
        let draft = if line.draft { "draft" } else { "ready" };
        let rollup = line.rollup.as_deref().unwrap_or("none");
        // A conflict bit only: `UNKNOWN` is no conflict (as `pr_facts` reads it), so the
        // MERGEABLE, UNKNOWN, MERGEABLE swing after a push reads nothing more. A facts read that
        // found `UNKNOWN` is read again by its own rule (`PrRead::awaits_mergeability`).
        let conflict = if line.mergeable == Mergeable::Conflicting {
            "conflict"
        } else {
            "clean"
        };
        self.0.insert(
            ProbeKey::Pull { item, number },
            ProbeLine {
                status: Some(format!(
                    "{state} {draft} {} {rollup} {conflict}",
                    line.head_oid
                )),
                updated_at: Some(line.updated_at.clone()),
                missed: false,
            },
        );
    }

    /// Takes the PR lines of `last` in place of this probe's for each PR `unread` names (by
    /// its Item and number): a repository whose `ProbePulls` failed keeps what the last probe
    /// saw of its PRs, so it wakes nothing, and every other PR keeps this probe's line.
    pub(crate) fn keep_pulls(&mut self, last: &Self, unread: impl Fn(&ItemId, u32) -> bool) {
        let failed = |key: &ProbeKey| matches!(key, ProbeKey::Pull { item, number } if unread(item, *number));
        self.0.retain(|key, _| !failed(key));
        self.0.extend(
            last.0
                .iter()
                .filter(|(key, _)| failed(key))
                .map(|(key, line)| (key.clone(), line.clone())),
        );
    }

    /// The Items the probe saw.
    fn items(&self) -> impl Iterator<Item = &IssueKey> {
        self.0.keys().filter_map(|key| match key {
            ProbeKey::Item(item) => Some(item),
            ProbeKey::Blocker { .. } | ProbeKey::Pull { .. } | ProbeKey::Review { .. } => None,
        })
    }

    /// The review items the probe saw.
    fn reviews(&self) -> impl Iterator<Item = &ItemId> {
        self.0.keys().filter_map(|key| match key {
            ProbeKey::Review { item, .. } => Some(item),
            ProbeKey::Item(_) | ProbeKey::Blocker { .. } | ProbeKey::Pull { .. } => None,
        })
    }
}

/// What changed between two probes, each Item once, in key order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProbeDiff {
    /// The Items new in the scope.
    pub added: Vec<IssueKey>,
    /// The Items whose line, or a blocker's line, differs.
    pub changed: Vec<IssueKey>,
    /// The Items no longer in the scope.
    pub gone: Vec<IssueKey>,
    /// The followed PRs whose line is new or differs (Plan 3A): each a facts read, never a
    /// change of the board. A line that went names nothing.
    pub pulls: Vec<(ItemId, u32)>,
    /// The review search's lines that came, moved or went, by review item: kept apart from
    /// the issues, which a change reads as issues.
    pub reviews: ReviewLines,
}

/// What changed in the review search's lines between two probes, each review item once, in
/// key order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewLines {
    /// The PRs the search lists that the last probe did not.
    pub added: Vec<ItemId>,
    /// The PRs whose head or draft state moved.
    pub changed: Vec<ItemId>,
    /// The PRs two complete reads in a row did not list.
    pub gone: Vec<ItemId>,
}

impl ReviewLines {
    /// Whether no review line came, moved or went.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.gone.is_empty()
    }
}

impl ProbeDiff {
    /// The issues a change reads: the added, changed and gone ones, and each Item of `scope`
    /// (the scope as the change read it afresh) whose issue no earlier read holds (`known`):
    /// an Item that came on the board between the probe and that read is read too, never
    /// left with no issue (which reads as "issue not readable with this token", issue #71).
    /// Each once, in that order.
    #[must_use]
    pub(crate) fn issues_to_read(
        &self,
        scope: &[IssueKey],
        known: impl Fn(&IssueKey) -> bool,
    ) -> Vec<IssueKey> {
        let mut seen = BTreeSet::new();
        let unread = scope.iter().filter(|key| !known(key));
        self.added
            .iter()
            .chain(&self.changed)
            .chain(&self.gone)
            .chain(unread)
            .filter(|key| seen.insert((*key).clone()))
            .cloned()
            .collect()
    }

    /// Whether nothing on the board changed: the [`ProbeDiff::pulls`] are no board change
    /// (a pushed head reads that PR, it does not read the board again).
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.changed.is_empty()
            && self.gone.is_empty()
            && self.reviews.is_empty()
    }
}

/// What changed from `before` to `after` (`changeReport`'s keys): an Item line that is new
/// is added, one that went is gone, one that differs is changed; a blocker line that is new,
/// gone or differs makes its Item changed, unless the Item itself is added or gone. A PR
/// line that is new or differs is a pull, and never its Item's change.
#[must_use]
pub fn probe_diff(before: &BoardProbe, after: &BoardProbe) -> ProbeDiff {
    let was: BTreeSet<&IssueKey> = before.items().collect();
    let now: BTreeSet<&IssueKey> = after.items().collect();
    let differs = |key: &ProbeKey| match (before.0.get(key), after.0.get(key)) {
        (Some(was), Some(now)) => !was.says_the_same(now),
        (was, now) => was.is_some() || now.is_some(),
    };
    let changed: BTreeSet<&IssueKey> = before
        .0
        .keys()
        .chain(after.0.keys())
        .filter(|key| differs(key))
        .filter_map(|key| match key {
            ProbeKey::Item(item) | ProbeKey::Blocker { item, .. } => Some(item),
            ProbeKey::Pull { .. } | ProbeKey::Review { .. } => None,
        })
        .filter(|item| was.contains(item) && now.contains(item))
        .collect();
    let pulls = after
        .0
        .keys()
        .filter(|key| differs(key))
        .filter_map(|key| match key {
            ProbeKey::Pull { item, number } => Some((item.clone(), *number)),
            ProbeKey::Item(_) | ProbeKey::Blocker { .. } | ProbeKey::Review { .. } => None,
        })
        .collect();
    ProbeDiff {
        added: now.difference(&was).map(|key| (*key).clone()).collect(),
        changed: changed.into_iter().cloned().collect(),
        gone: was.difference(&now).map(|key| (*key).clone()).collect(),
        pulls,
        reviews: review_lines(before, after),
    }
}

/// The review lines that came, moved or went from `before` to `after`. A missed line the
/// poller kept is in both, so it went nowhere.
fn review_lines(before: &BoardProbe, after: &BoardProbe) -> ReviewLines {
    let was: BTreeSet<&ItemId> = before.reviews().collect();
    let now: BTreeSet<&ItemId> = after.reviews().collect();
    let changed = after
        .0
        .iter()
        .filter_map(|(key, line)| match key {
            ProbeKey::Review { item, .. } => before
                .0
                .get(key)
                .filter(|was| !was.says_the_same(line))
                .map(|_| item.clone()),
            ProbeKey::Item(_) | ProbeKey::Blocker { .. } | ProbeKey::Pull { .. } => None,
        })
        .collect();
    ReviewLines {
        added: now.difference(&was).map(|item| (*item).clone()).collect(),
        changed,
        gone: was.difference(&now).map(|item| (*item).clone()).collect(),
    }
}

/// The search lists the review item's PR (again). A PR that left the search after the user's
/// verdict and is back was asked again: a new request, one round up. A listing that never went
/// away, or a PR that left with no verdict, is the same request: comparing times would take a
/// late search index after the verdict for a new request.
pub(crate) fn listed_again(review: &mut RequestedReview) {
    if review.unlisted && review.verdict.is_some() {
        review.request = review.request.saturating_add(1);
    }
    review.unlisted = false;
}

/// A PR the Run follows: its repository and number, and its Item.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrKey {
    /// The PR's repository (the Item's).
    pub repo: RepoName,
    /// Its number.
    pub number: u32,
    /// The Item.
    pub item: ItemId,
}

/// Whether the Run reads `item`'s PR: its Class follows one, or the Run itself blocked it
/// ([`blocked_by_the_batch`], Ruling 3B-P11: so a merge or a close by hand ends the block; no
/// step is taken on it and no gate lists it).
#[must_use]
pub(crate) fn reads_its_pr(item: &Item) -> bool {
    item.class.follows_a_pr() || blocked_by_the_batch(item)
}

/// The PRs the Run follows in `state` (Plan 3A): the `pr` of each Item whose PR it reads
/// ([`reads_its_pr`]), by Item, a request-born one (`req-<k>`) too: the PR reads need only its
/// repository and number. Also a closed review item's that the search still lists
/// (`review_items::may_reopen`): only its read can tell a reopen.
#[must_use]
pub(crate) fn followed_prs(state: &HudState) -> BTreeMap<ItemId, PrKey> {
    state
        .items
        .iter()
        .filter(|(_, item)| reads_its_pr(item) || super::review_items::may_reopen(item))
        .filter_map(|(id, item)| Some((id.clone(), item.pr_key(id)?)))
        .collect()
}

/// How an Item that left the scope ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoneAs {
    /// A linked pull request merged: the Item is `done`.
    Done,
    /// Its issue closed: `skipped`, `next: "closed"`.
    Closed,
    /// Its issue is open (or the token cannot read it): `skipped`, `next: "left the scope"`.
    LeftScope,
}

impl GoneAs {
    /// How an Item ends whose issue, read again, is `issue` (none: it could not be read).
    #[must_use]
    pub(crate) fn of(issue: Option<&Issue>) -> Self {
        let Some(issue) = issue.filter(|issue| issue.state == IssueState::Closed) else {
            return Self::LeftScope;
        };
        let merged = issue
            .closed_by_pull_requests_references
            .nodes
            .iter()
            .any(|pr| pr.state == PullRequestState::Merged);
        if merged { Self::Done } else { Self::Closed }
    }
}

/// How each Item of the `gone` issues ends, from its issue read again in `read` (missing or
/// none: it could not be read), as [`GoneAs::of`] says. The poll's reaction and a resumed
/// Run's start step share it (Ruling B-T11e).
#[must_use]
pub(crate) fn gone_as(
    gone: &[IssueKey],
    read: &BTreeMap<IssueKey, Option<Issue>>,
) -> BTreeMap<ItemId, GoneAs> {
    gone.iter()
        .map(|key| {
            let issue = read.get(key).and_then(Option::as_ref);
            (ItemId::of_issue(&key.repo, key.number), GoneAs::of(issue))
        })
        .collect()
}

/// The poll's reaction to a probe that changed (D7): the whole scope classified again, the
/// text hash of each changed Item the Run holds a rating for, the Items that left the scope,
/// and the On Hold moves the reaction made. Applied in one commit (`rules`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardChange {
    /// When the probe's answer was in.
    pub at: Timestamp,
    /// The scope's rows, classified again, in dispatch order.
    pub rows: Vec<Row>,
    /// The text hash of each changed Item that was rated, read again.
    pub hashes: BTreeMap<ItemId, TextHash>,
    /// The Items that left the scope, and how.
    pub gone: BTreeMap<ItemId, GoneAs>,
    /// The On Hold moves the reaction made, each with what came of it.
    pub holds: Vec<HoldMove>,
    /// The Items whose probe line changed (the diff's `changed`): a failed rating is paid
    /// again only for one of these (Ruling B-T10g).
    pub changed: BTreeSet<ItemId>,
    /// The review items whose PR the review search no longer lists (the review lines' `gone`:
    /// a second complete read in a row missed it). A draft PR has no row but is still listed,
    /// so it is not here.
    pub unlisted: BTreeSet<ItemId>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{BoardProbe, GoneAs, Mergeable, ProbeDiff, PullLine, followed_prs, probe_diff};
    use crate::domain::examples::at;
    use crate::domain::{HudState, Issue, IssueKey, IssueState, PullRequestState, RepoName};

    fn key(text: &str) -> IssueKey {
        let (repo, number) = text.split_once('#').unwrap();
        IssueKey {
            repo: RepoName::new(repo).unwrap(),
            number: number.parse().unwrap(),
        }
    }

    fn keys(texts: &[&str]) -> Vec<IssueKey> {
        texts.iter().map(|text| key(text)).collect()
    }

    /// Issue #71: the probe saw #20 come; the scope, read again for it, holds #17 too, which
    /// came on the board after the probe. #17's issue is read with #20's, the changed and the
    /// gone ones; #10, read before, is not.
    #[test]
    fn an_item_that_came_after_the_probe_has_its_issue_read_with_the_change() {
        let diff = ProbeDiff {
            added: keys(&["acme/demo#20"]),
            changed: keys(&["acme/demo#22"]),
            gone: keys(&["acme/demo#9"]),
            pulls: Vec::new(),
            reviews: super::ReviewLines::default(),
        };
        let scope = keys(&[
            "acme/demo#10",
            "acme/demo#17",
            "acme/demo#20",
            "acme/demo#22",
        ]);
        let known = keys(&["acme/demo#9", "acme/demo#10", "acme/demo#22"]);

        let read = diff.issues_to_read(&scope, |key| known.contains(key));

        assert_eq!(
            read,
            keys(&[
                "acme/demo#20",
                "acme/demo#22",
                "acme/demo#9",
                "acme/demo#17"
            ])
        );
    }

    /// A case's probe as its lines say it: a project's items with their Status and
    /// the blockers of each On Hold one, or another scope's issue states.
    fn probe_of(side: &Value) -> BoardProbe {
        let mut probe = BoardProbe::default();
        if let Some(lines) = side["issueLines"].as_array() {
            for line in lines {
                let item = key(&format!("{}#{}", line["repo"].as_str().unwrap(), line["n"]));
                probe.item(item, line["state"].as_str().map(str::to_owned), None);
            }
            return probe;
        }
        for listed in side["items"].as_array().unwrap() {
            let content = &listed["content"];
            let text = format!(
                "{}#{}",
                content["repository"].as_str().unwrap(),
                content["number"]
            );
            let status = listed["status"].as_str().map(str::to_owned);
            probe.item(key(&text), status.clone(), None);
            if status.as_deref() == Some("On Hold") {
                let nodes = side["issues"][&text]["blockedBy"]["nodes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                probe.hold(
                    &key(&text),
                    nodes.iter().map(|blocker| {
                        let blocker_key = format!(
                            "{}#{}",
                            blocker["repository"]["nameWithOwner"].as_str().unwrap(),
                            blocker["number"]
                        );
                        let state = serde_json::from_value(blocker["state"].clone()).unwrap();
                        (key(&blocker_key), state)
                    }),
                );
            }
        }
        probe
    }

    /// The Items a case's report names: `+`/`-` item lines are added/gone, `~` item
    /// lines changed, and any blocker line its Item's change.
    fn named_by(report: &str) -> ProbeDiff {
        let mut diff = ProbeDiff::default();
        for line in report.lines().skip(1) {
            let (sign, rest) = line.split_once(' ').unwrap();
            let mut words = rest.split(' ');
            let kind = words.next().unwrap();
            let item = key(words.next().unwrap());
            let list = match (kind, sign) {
                ("item", "+") => &mut diff.added,
                ("item", "-") => &mut diff.gone,
                _ => &mut diff.changed,
            };
            if !list.contains(&item) {
                list.push(item);
            }
        }
        for list in [&mut diff.added, &mut diff.changed, &mut diff.gone] {
            list.sort();
        }
        diff
    }

    #[test]
    fn the_cases_give_the_scripts_changed_keys() {
        let file: Value =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/probe.json")).unwrap();
        let cases = file["cases"].as_array().unwrap();
        assert!(cases.len() > 4);
        for case in cases.iter().filter(|case| case["rustOnly"] != true) {
            let name = case["name"].as_str().unwrap();
            let diff = probe_diff(&probe_of(&case["before"]), &probe_of(&case["after"]));
            assert_eq!(diff, named_by(case["report"].as_str().unwrap()), "{name}");
            assert!(!diff.is_empty(), "{name}");
        }
    }

    #[test]
    fn the_diff_names_added_changed_and_gone_items_and_a_blocker_change_is_its_items() {
        let mut before = BoardProbe::default();
        before.item(
            key("acme/demo#12"),
            Some("On Hold".to_owned()),
            Some(at("2026-10-22T09:12:00Z")),
        );
        before.hold(
            &key("acme/demo#12"),
            [(key("acme/api#9"), IssueState::Open)],
        );
        before.item(
            key("acme/demo#15"),
            Some("Todo".to_owned()),
            Some(at("2026-10-25T09:15:00Z")),
        );
        before.item(
            key("acme/demo#16"),
            Some("Todo".to_owned()),
            Some(at("2026-10-26T09:16:00Z")),
        );
        before.item(
            key("acme/demo#18"),
            Some("Todo".to_owned()),
            Some(at("2026-10-10T09:18:00Z")),
        );
        let mut after = before.clone();
        // A body edit moves #15's `updatedAt`; #18 leaves; #20 comes; #12's blocker closes.
        after.item(
            key("acme/demo#15"),
            Some("Todo".to_owned()),
            Some(at("2026-11-01T12:00:00Z")),
        );
        after.0.remove(&super::ProbeKey::Item(key("acme/demo#18")));
        after.item(
            key("acme/demo#20"),
            Some("Todo".to_owned()),
            Some(at("2026-10-12T09:20:00Z")),
        );
        after.hold(
            &key("acme/demo#12"),
            [(key("acme/api#9"), IssueState::Closed)],
        );

        let diff = probe_diff(&before, &after);

        assert_eq!(diff.added, keys(&["acme/demo#20"]));
        assert_eq!(diff.changed, keys(&["acme/demo#12", "acme/demo#15"]));
        assert_eq!(diff.gone, keys(&["acme/demo#18"]));
        assert!(probe_diff(&after, &after).is_empty(), "the same probe");
    }

    #[test]
    fn a_blocker_of_an_item_that_left_names_only_the_gone_item() {
        let mut before = BoardProbe::default();
        before.item(key("acme/demo#12"), Some("On Hold".to_owned()), None);
        before.hold(
            &key("acme/demo#12"),
            [(key("acme/api#9"), IssueState::Open)],
        );
        let after = BoardProbe::default();

        let diff = probe_diff(&before, &after);

        assert_eq!(diff.gone, keys(&["acme/demo#12"]));
        assert!(diff.changed.is_empty(), "{diff:?}");
    }

    fn issue(state: &str, pr: Option<&str>) -> Issue {
        let prs: Vec<Value> = pr
            .map(|state| {
                json!({"url": "https://github.com/acme/demo/pull/40", "state": state,
                "isDraft": false, "headRefName": "gh-15"})
            })
            .into_iter()
            .collect();
        serde_json::from_value(json!({
            "state": state, "title": "Issue 15", "updatedAt": "2026-11-01T12:00:00Z", "body": "",
            "assignees": {"nodes": []}, "parent": null, "blockedBy": {"nodes": []},
            "subIssuesSummary": {"total": 0, "completed": 0}, "subIssues": {"nodes": []},
            "closedByPullRequestsReferences": {"nodes": prs}
        }))
        .unwrap()
    }

    #[test]
    fn a_gone_item_is_done_by_a_merged_pr_closed_or_out_of_the_scope() {
        assert_eq!(
            GoneAs::of(Some(&issue("CLOSED", Some("MERGED")))),
            GoneAs::Done
        );
        assert_eq!(GoneAs::of(Some(&issue("CLOSED", None))), GoneAs::Closed);
        assert_eq!(
            GoneAs::of(Some(&issue("CLOSED", Some("OPEN")))),
            GoneAs::Closed
        );
        assert_eq!(GoneAs::of(Some(&issue("OPEN", None))), GoneAs::LeftScope);
        assert_eq!(
            GoneAs::of(None),
            GoneAs::LeftScope,
            "the token cannot read it"
        );
    }

    // Plan 3A Task 5: the probe's PR lines.

    use crate::domain::ItemId;

    /// The id of the Item of the issue `text` (`owner/name#n`).
    fn item_of(text: &str) -> ItemId {
        let key = key(text);
        ItemId::of_issue(&key.repo, key.number)
    }

    fn pull_line(head: &str, rollup: Option<&str>) -> PullLine {
        PullLine {
            state: PullRequestState::Open,
            draft: false,
            updated_at: at("2026-11-06T12:00:00Z"),
            head_oid: head.to_owned(),
            rollup: rollup.map(str::to_owned),
            mergeable: Mergeable::Mergeable,
        }
    }

    /// A pushed head is a pull, never its Item's change: the board's reaction does not run
    /// for it, and the Item line beside it is unchanged.
    #[test]
    fn a_pull_line_change_is_a_pull_not_an_item_change() {
        let mut before = BoardProbe::default();
        before.item(key("acme/demo#21"), Some("In Review".to_owned()), None);
        before.pull(
            item_of("acme/demo#21"),
            31,
            &pull_line("a1", Some("SUCCESS")),
        );
        let mut after = before.clone();
        after.pull(
            item_of("acme/demo#21"),
            31,
            &pull_line("b2", Some("SUCCESS")),
        );

        let diff = probe_diff(&before, &after);

        assert_eq!(diff.pulls, vec![(item_of("acme/demo#21"), 31)]);
        assert!(diff.changed.is_empty(), "{diff:?}");
        assert!(diff.is_empty(), "no board change: {diff:?}");
        assert_eq!(after.items().count(), 1, "a pull line is no Item");
        assert!(
            probe_diff(&after, &after).pulls.is_empty(),
            "the same probe"
        );
    }

    /// A case side's pull lines (`pulls`: each `item`, `number` and the `ProbePulls` fields).
    fn with_pulls(side: &Value) -> BoardProbe {
        let mut probe = probe_of(side);
        for pull in side["pulls"].as_array().unwrap() {
            let line = PullLine {
                state: serde_json::from_value(pull["state"].clone()).unwrap(),
                draft: pull["isDraft"].as_bool().unwrap(),
                updated_at: at(pull["updatedAt"].as_str().unwrap()),
                head_oid: pull["headRefOid"].as_str().unwrap().to_owned(),
                rollup: pull["rollup"].as_str().map(str::to_owned),
                mergeable: serde_json::from_value(pull["mergeable"].clone()).unwrap(),
            };
            let number = u32::try_from(pull["number"].as_u64().unwrap()).unwrap();
            probe.pull(item_of(pull["item"].as_str().unwrap()), number, &line);
        }
        probe
    }

    /// The `rustOnly` cases of `probe.json`: the pulls each names, and the Items it names changed (none for a pull
    /// line alone).
    #[test]
    fn the_rust_only_probe_cases() {
        let file: Value =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/probe.json")).unwrap();
        let cases: Vec<&Value> = file["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| case["rustOnly"] == true)
            .collect();
        assert!(cases.len() >= 4, "{}", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let diff = probe_diff(&with_pulls(&case["before"]), &with_pulls(&case["after"]));
            let pulls: Vec<(ItemId, u32)> = case["pulls"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pull| {
                    let number = u32::try_from(pull["number"].as_u64().unwrap()).unwrap();
                    (item_of(pull["item"].as_str().unwrap()), number)
                })
                .collect();
            let changed: Vec<&str> = case["changed"]
                .as_array()
                .unwrap()
                .iter()
                .map(|key| key.as_str().unwrap())
                .collect();
            assert_eq!(diff.pulls, pulls, "{name}");
            assert_eq!(diff.changed, keys(&changed), "{name}");
        }
    }

    /// Every `in-review` Item with a PR is followed, by its issue and PR number; an Item
    /// in another Class (a `done` one with a PR too), or one with no PR, is not.
    #[test]
    fn followed_prs_lists_in_review_items_with_a_pr() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/working.json")).unwrap();
        let state: HudState = serde_json::from_value(fixture["hud"].clone()).unwrap();

        let followed = followed_prs(&state);

        let listed: Vec<(String, u32, String)> = followed
            .iter()
            .map(|(id, pr)| (id.to_string(), pr.number, pr.item.to_string()))
            .collect();
        let expected = [
            ("acme-demo-101", 120, "acme-demo-101"),
            ("acme-demo-104", 204, "acme-demo-104"),
            ("acme-demo-106", 206, "acme-demo-106"),
            ("acme-demo-107", 207, "acme-demo-107"),
            ("acme-demo-110", 210, "acme-demo-110"),
        ]
        .map(|(id, number, item)| (id.to_owned(), number, item.to_owned()));
        assert_eq!(listed, expected);
        assert!(followed.values().all(|pr| pr.repo.as_str() == "acme/demo"));
    }

    /// Ruling 3B-P11: a `blocked` Item with a PR is followed only when the Run blocked it.
    #[test]
    fn followed_prs_includes_a_run_blocked_item_with_a_pr() {
        let mut state: HudState = serde_json::from_value(serde_json::json!({
            "run": null, "items": {}, "questions": {}
        }))
        .unwrap();
        let blocked = |n: u32, next: Option<&str>| {
            let mut item = crate::domain::carry::examples::item("acme/demo", n, "blocked");
            item.pr = Some(crate::domain::item::Pr::opened(n + 30));
            item.next = next.map(str::to_owned);
            item
        };
        // Its PR closed unmerged: the Run's own block.
        let by_the_run = ItemId::new("acme-demo-5").unwrap();
        state.items.insert(
            by_the_run.clone(),
            blocked(5, Some(crate::domain::follow::PR_CLOSED)),
        );
        // The board's `blocked` row: its `why`, no line and no Worker.
        state.items.insert(
            ItemId::new("acme-demo-6").unwrap(),
            blocked(6, Some("waits for legal")),
        );

        let followed = followed_prs(&state);

        assert_eq!(followed.keys().collect::<Vec<_>>(), [&by_the_run]);
        assert_eq!(followed[&by_the_run].number, 35);
    }

    /// A request-born Item (`req-<k>`) in review with a PR is followed too: the PR reads
    /// need only its repository and number.
    #[test]
    fn a_request_item_in_review_with_a_pr_is_followed() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/working.json")).unwrap();
        let mut state: HudState = serde_json::from_value(fixture["hud"].clone()).unwrap();
        let mut request = state.items[&ItemId::new("acme-demo-101").unwrap()].clone();
        request.n = serde_json::from_value(serde_json::json!("req-3")).unwrap();
        request.source = "hud".to_owned();
        let id = ItemId::new("acme-demo-req-3").unwrap();
        state.items.insert(id.clone(), request);

        let followed = followed_prs(&state);

        let key = &followed[&id];
        assert_eq!(
            (key.repo.as_str(), key.number, &key.item),
            ("acme/demo", 120, &id)
        );
    }

    /// The review search's lines (the Review desk): the poller's count of a PR that left the
    /// search, and what a return means.
    mod reviews {
        use super::super::{BoardProbe, ProbeKey, listed_again, probe_diff};
        use crate::domain::review_items::{RequestedReview, ReviewHit, SentVerdict};
        use crate::domain::review_write::ReviewEvent;
        use crate::domain::{ItemId, RepoName, Timestamp};

        const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";

        fn hit(head: &str) -> ReviewHit {
            ReviewHit {
                repo: RepoName::new("acme/api").unwrap(),
                n: 482,
                title: "Add retry to the export job".to_owned(),
                created_at: Timestamp::new("2026-12-07T08:43:16Z").unwrap(),
                head: head.to_owned(),
                base: "main".to_owned(),
                draft: false,
                head_in_fork: Some(false),
                author: "teammate-a".to_owned(),
                author_is_bot: false,
            }
        }

        fn listing(hits: &[ReviewHit]) -> BoardProbe {
            let mut probe = BoardProbe::default();
            for hit in hits {
                probe.review(hit);
            }
            probe
        }

        /// One complete read as the poller takes it: what the last one listed and this one does
        /// not stays for one more read.
        fn read(last: &BoardProbe, hits: &[ReviewHit]) -> BoardProbe {
            let mut probe = listing(hits);
            probe.keep_missed_reviews(last);
            probe
        }

        fn id() -> ItemId {
            ItemId::new("acme-api-482").unwrap()
        }

        fn reviewed() -> RequestedReview {
            let mut review = RequestedReview::of_hit(&hit(HEAD));
            review.verdict = Some(SentVerdict {
                event: ReviewEvent::Approve,
                commit: HEAD.to_owned(),
                at: Some(Timestamp::new("2026-12-07T09:00:00Z").unwrap()),
                on_github: false,
            });
            review
        }

        /// A search can miss a PR once (its index lags): only the second complete read in a
        /// row that does not list it puts it in the diff's gone lines.
        #[test]
        fn a_review_line_is_gone_at_the_second_complete_read() {
            let listed = listing(&[hit(HEAD)]);
            let first = read(&listed, &[]);
            let diff = probe_diff(&listed, &first);
            assert!(diff.reviews.gone.is_empty(), "{diff:?}");
            assert!(diff.is_empty(), "one miss is no change: {diff:?}");
            assert!(first.0.contains_key(&ProbeKey::Review {
                item: id(),
                number: 482
            }));

            let second = read(&first, &[]);
            let diff = probe_diff(&first, &second);
            assert_eq!(diff.reviews.gone, [id()]);
            assert!(!diff.is_empty());
        }

        /// A miss and a return is no new listing: the line never left the baseline.
        #[test]
        fn a_line_missed_once_and_back_is_no_change() {
            let listed = listing(&[hit(HEAD)]);
            let missed = read(&listed, &[]);
            let back = read(&missed, &[hit(HEAD)]);
            let diff = probe_diff(&missed, &back);
            assert!(diff.is_empty(), "{diff:?}");
        }

        /// The line is the head and the draft state: a title, a comment or another time moves
        /// nothing (the search reads no `updatedAt`); a push does.
        #[test]
        fn a_review_lines_updated_at_is_no_change() {
            let listed = listing(&[hit(HEAD)]);
            let line = &listed.0[&ProbeKey::Review {
                item: id(),
                number: 482,
            }];
            assert_eq!(line.updated_at, None);
            let mut renamed = hit(HEAD);
            renamed.title = "Add retry and backoff to the export job".to_owned();
            renamed.created_at = Timestamp::new("2026-12-07T10:00:00Z").unwrap();
            assert!(probe_diff(&listed, &read(&listed, &[renamed])).is_empty());

            let pushed = hit("0000000000000000000000000000000000000009");
            let diff = probe_diff(&listed, &read(&listed, &[pushed]));
            assert_eq!(diff.reviews.changed, [id()]);
            let mut drafted = hit(HEAD);
            drafted.draft = true;
            let diff = probe_diff(&listed, &read(&listed, &[drafted]));
            assert_eq!(diff.reviews.changed, [id()]);
        }

        /// The maintainer's point 5: a PR back to draft loses its row, but the search still
        /// lists it, so no read puts it in the gone lines and its item is never unlisted.
        #[test]
        fn a_pr_back_to_draft_is_never_gone() {
            let listed = listing(&[hit(HEAD)]);
            let mut drafted = hit(HEAD);
            drafted.draft = true;
            let first = read(&listed, std::slice::from_ref(&drafted));
            let second = read(&first, std::slice::from_ref(&drafted));
            assert_eq!(
                probe_diff(&listed, &first).reviews.gone,
                Vec::<ItemId>::new()
            );
            assert_eq!(
                probe_diff(&first, &second).reviews.gone,
                Vec::<ItemId>::new()
            );
        }

        /// The user's verdict drops the request and the PR leaves the search; a new request
        /// brings it back: the return is a new request.
        #[test]
        fn a_return_after_the_verdict_is_a_new_request() {
            let mut review = reviewed();
            let listed = listing(&[hit(HEAD)]);
            let missed = read(&listed, &[]);
            let gone = read(&missed, &[]);
            let diff = probe_diff(&missed, &gone);
            assert_eq!(diff.reviews.gone, [id()]);
            // What the rules mark on the item whose line went (Task 4).
            review.unlisted = true;

            let back = read(&gone, &[hit(HEAD)]);
            let diff = probe_diff(&gone, &back);
            assert_eq!(diff.reviews.added, [id()]);
            listed_again(&mut review);

            assert_eq!(review.request, 1);
            assert!(!review.unlisted);
        }

        /// A search that lists the PR on after the verdict (a late index) asks nothing new:
        /// the listing never went away.
        #[test]
        fn a_listing_that_never_went_away_is_no_new_request() {
            let mut review = reviewed();
            let listed = listing(&[hit(HEAD)]);
            let again = read(&listed, &[hit(HEAD)]);
            assert!(probe_diff(&listed, &again).is_empty());

            listed_again(&mut review);

            assert_eq!(review.request, 0);
        }

        /// A PR that left the search with no verdict of the user and came back is the same
        /// request: nothing was answered.
        #[test]
        fn a_return_with_no_verdict_is_the_same_request() {
            let mut review = RequestedReview::of_hit(&hit(HEAD));
            review.unlisted = true;
            listed_again(&mut review);
            assert_eq!(review.request, 0);
            assert!(!review.unlisted);
        }
    }
}
