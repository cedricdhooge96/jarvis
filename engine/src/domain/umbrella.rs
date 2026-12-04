//! Umbrellas (Plan 3A Task 14, spec "The merge"; each poll reads them, as the Run never
//! ends): an Item of Class `umbrella` whose children are all closed is closed by
//! the app with one comment line per child (its PR and merge date) when this Run merged at
//! least one of them; one whose children others closed asks the `confirm` "Close umbrella
//! #<n>?" instead, once per Run. The "closed umbrella" line (or the guard's "would close
//! umbrella") is the once-guard. Issue #42: the close also waits for every task of the
//! umbrella's body to be checked and for no open PR that closes it, and moves its card to the
//! done word with it (`rules`); before that, once every open child is in review, its card goes
//! to the review word ([`goes_to_review`]), never with a Setup that moves no card. Issue #37:
//! an umbrella an open issue blocks (a parent whose user's part was split off) keeps the blocked
//! work as its own, so neither its close nor its review move comes while the blocker is open. The
//! children's read, the comment, the close and the moves are I/O (`work/poll`, `work/writes`);
//! this module only decides.

use std::collections::{BTreeMap, BTreeSet};

use super::HudState;
use super::answers::asked_before_the_batch;
use super::board::{IssueKey, StatusWords, UmbrellaChild};
use super::github::IssueComment;
use super::guard;
use super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::Item;
use super::pr_merge::{move_failed, move_landed};
use super::question::{Question, YesNo};
use super::repo_asks::taken_answer;

/// The close `confirm`'s `evidence`, which tells it from every other Question.
const CLOSE_EVIDENCE: &str = "every child is closed and this batch merged none of them";

/// [`CLOSE_EVIDENCE`] as a store of schema 7 holds it on an open close `confirm`, which
/// [`is_close_confirm`] still finds.
const CLOSE_EVIDENCE_SCHEMA_7: &str = "every child is closed and this Run merged none of them";

/// Why the close `confirm` recommends Yes (issue #25).
const CLOSE_WHY: &str = "Every child issue is closed, so the umbrella has no work left.";

/// What the close rule asks of an umbrella whose children are all closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Close {
    /// This Run merged a child: close it at once with this comment.
    Now(String),
    /// Others closed every child: ask the user first, with this comment as the draft.
    Ask(String),
}

/// The close rule of the umbrella `item` over its `children` (the read's): none once a close
/// landed or the guard held one this Run ([`closed_once`] since `since`, the Run's
/// `beganAt`, while `guarded`), with no child or any child open, or while its body holds an
/// unchecked task or an open PR closes it (issue #42: every item of it closed first); else
/// [`Close::Now`] when a child is in `merged_by_batch` ([`merged_by_batch`]), [`Close::Ask`] when
/// none is. Each carries [`body`].
#[must_use]
pub(crate) fn close_rule(
    item: &Item,
    children: &[UmbrellaChild],
    merged_by_batch: &BTreeSet<IssueKey>,
    since: Option<u64>,
    guarded: bool,
) -> Option<Close> {
    let n = item.n.int()?;
    if closed_once(item, n, since, guarded)
        || children.is_empty()
        || children.iter().any(|child| child.open)
        || holds_open_work(item)
    {
        return None;
    }
    let text = body(children);
    if children
        .iter()
        .any(|child| merged_by_batch.contains(&child.key))
    {
        Some(Close::Now(text))
    } else {
        Some(Close::Ask(text))
    }
}

/// Whether the umbrella `item`'s body holds an unchecked task, an open issue blocks it (issue
/// #37), or an open PR closes it (issue #42): something of it is left that no child holds, so
/// it is not closed.
fn holds_open_work(item: &Item) -> bool {
    item.unfinished
        .is_some_and(|unfinished| unfinished.open_tasks > 0 || unfinished.open_blockers > 0)
        || item.pr.is_some()
}

/// Whether the umbrella `item`'s card goes to the review word of `words` now (issue #42): it
/// has an open child, every open child is in review ([`UmbrellaChild::in_review`]: a ready PR
/// closes it, nothing blocks it, no card of it is on hold), its body holds no unchecked task and
/// no open issue blocks it (issue #37),
/// and no move to that word landed or failed since `since` (the Run's `beganAt`; a held one
/// only while `guarded`): once per Run, and a failed one is `retry`'s. Every child closed is
/// the close's ([`close_rule`]), which moves it to done.
#[must_use]
pub(crate) fn goes_to_review(
    item: &Item,
    children: &[UmbrellaChild],
    words: &StatusWords,
    since: Option<u64>,
    guarded: bool,
) -> bool {
    let review = &words.in_review;
    children.iter().any(|child| child.open)
        && children
            .iter()
            .all(|child| !child.open || child.in_review(&words.hold))
        && item
            .unfinished
            .is_none_or(|unfinished| unfinished.open_tasks == 0 && unfinished.open_blockers == 0)
        && !move_landed(item, review, since, guarded)
        && !move_failed(item, review, since, guarded)
}

/// The umbrella's comment: one line per child, "<owner/name>#<m>: <PR url>, merged
/// <YYYY-MM-DD>", or "<owner/name>#<m>: closed without a PR".
#[must_use]
fn body(children: &[UmbrellaChild]) -> String {
    children
        .iter()
        .map(|child| match &child.pr {
            Some((url, merged_at)) => format!("{}: {url}, merged {}", child.key, date(merged_at)),
            None => format!("{}: closed without a PR", child.key),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `YYYY-MM-DD` of `at` (an ISO 8601 timestamp).
fn date(at: &Timestamp) -> &str {
    at.as_str().get(..10).unwrap_or(at.as_str())
}

/// The issues of the Items whose PR this Run merged and followed up: their
/// [`super::follow::MERGED`] line at or after `run.beganAt`, past the gate's follow-up (a
/// merge only shown, another's PR under `showOnly` or a left-out Item's, writes
/// [`super::follow::MERGED_SHOWN`], never read here: Ruling 3B-P10).
#[cfg(test)]
#[must_use]
pub(crate) fn merged_by_batch(state: &HudState) -> BTreeSet<IssueKey> {
    merged_since(state, state.workspace.began_at())
}

/// The issues of the Items of `state` whose PR Jarvis merged and followed up at or after
/// `began_at` ([`merged_by_batch`] of a batch over the whole workspace, Ruling R11: a child
/// another batch merged counts).
#[must_use]
pub(crate) fn merged_since(state: &HudState, began_at: Option<u64>) -> BTreeSet<IssueKey> {
    state
        .items
        .values()
        .filter(|item| item.has_line_since(super::follow::MERGED, began_at))
        .filter_map(Item::issue_key)
        .collect()
}

/// The line of an umbrella the app closed: "closed umbrella #<n>".
#[must_use]
pub(crate) fn closed_umbrella(n: u32) -> String {
    format!("closed umbrella #{n}")
}

/// Whether `line` is a [`closed_umbrella`] line, of any umbrella.
#[must_use]
pub(crate) fn is_closed_umbrella(line: &str) -> bool {
    line.strip_prefix("closed umbrella #")
        .is_some_and(|number| number.parse::<u32>().is_ok())
}

/// The line of an umbrella close the write guard held: "would close umbrella #<n>".
#[must_use]
pub(crate) fn would_close_umbrella(n: u32) -> String {
    format!("would close umbrella #{n}")
}

/// The line of an umbrella close that failed: "could not close umbrella #<n>: <reason>"; the
/// `next` carries it, and a `retry` tries again.
#[must_use]
pub(crate) fn could_not_close_umbrella(n: u32, reason: &str) -> String {
    format!("could not close umbrella #{n}: {reason}")
}

/// The line of an umbrella whose children did not read: "could not read umbrella #<n>:
/// <reason>".
#[must_use]
pub(crate) fn could_not_read_umbrella(n: u32, reason: &str) -> String {
    format!("could not read umbrella #{n}: {reason}")
}

/// Whether the umbrella `item` (#`n`) was closed by the app (its [`closed_umbrella`] line,
/// whatever Run wrote it), or the guard held its close in this Run (its
/// [`would_close_umbrella`] line since `since`, the Run's `beganAt`, and only while
/// `guarded`, Ruling 3B-P3, I7): the once-guard. Without the guard a held close is sent.
#[must_use]
pub(crate) fn closed_once(item: &Item, n: u32, since: Option<u64>, guarded: bool) -> bool {
    let closed = closed_umbrella(n);
    let would = would_close_umbrella(n);
    item.history.iter().any(|(at, line)| {
        *line == closed
            || (*line == would
                && since.is_none_or(|from| *at >= from)
                && guard::holds(line, guarded))
    })
}

/// Whether `item`'s history holds a close of umbrella #`n`, landed or held, in any Run and mode:
/// the Item's kind, no once-guard (after the first close its Class is `done`).
#[must_use]
pub(crate) fn names_a_close(item: &Item, n: u32) -> bool {
    closed_once(item, n, None, true)
}

/// The reason of a children read that came back with more than one page: the read cannot tell
/// whether every child is closed, so nothing closes or asks.
pub const MORE_THAN_A_PAGE_OF_CHILDREN: &str = "more than 50 children";

/// The line of an umbrella with more than one page of children: "umbrella #<n> has more than
/// 50 children: close it by hand".
#[must_use]
pub(crate) fn too_many_children(n: u32) -> String {
    format!("umbrella #{n} has {MORE_THAN_A_PAGE_OF_CHILDREN}: close it by hand")
}

/// Whether the umbrella `item` (#`n`) stopped on a failure: its `next` is the line of a close
/// that failed ([`could_not_close_umbrella`]), of children that did not read
/// ([`could_not_read_umbrella`]) or that run past one page ([`too_many_children`]). No automatic
/// close or read follows until a `retry` clears it.
#[must_use]
pub(crate) fn stopped(item: &Item, n: u32) -> bool {
    let next = item.next.as_deref().unwrap_or_default();
    next.starts_with(&could_not_close_umbrella(n, ""))
        || next.starts_with(&could_not_read_umbrella(n, ""))
        || next == too_many_children(n)
}

/// The line of a `retry` of a stopped umbrella #`n`.
#[must_use]
pub(crate) fn retry_line(n: u32) -> String {
    format!("retry: umbrella #{n} read again")
}

/// The close `confirm` "Close umbrella #<n>?" of Item `id`, with the comment `draft`.
#[must_use]
pub(crate) fn close_confirm(id: &ItemId, n: u32, draft: String, now: &Timestamp) -> Question {
    Question::yes_no(
        id,
        format!("Close umbrella #{n}?"),
        CLOSE_EVIDENCE.to_owned(),
        Some(draft),
        YesNo::Yes.because(CLOSE_WHY),
        now,
    )
}

/// Whether `question` is an umbrella's close `confirm` ([`close_confirm`]).
#[must_use]
pub(crate) fn is_close_confirm(question: &Question) -> bool {
    matches!(
        question,
        Question::Confirm { evidence, .. }
            if evidence == CLOSE_EVIDENCE || evidence == CLOSE_EVIDENCE_SCHEMA_7
    )
}

/// What became of Item `id`'s close `confirm` in this Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// None was asked in this Run.
    Not,
    /// One is open (no answer taken but a clarify): its id.
    Open(QuestionId),
    /// It was answered Yes.
    Yes,
    /// It was answered anything else (No): nothing more this Run.
    No,
}

/// Whether, and how, this Run asked Item `id`'s close `confirm` (a `confirm` a Run before
/// asked counts as none: it is asked once per Run).
#[must_use]
pub(crate) fn asked(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, id: &ItemId) -> Asked {
    let mut found = Asked::Not;
    for (qid, question) in state.questions.iter().filter(|(_, question)| {
        is_close_confirm(question)
            && question.item() == Some(id)
            && !asked_before_the_batch(state, question)
    }) {
        found = match taken_answer(qid, question, inbox) {
            Some(answer) if YesNo::read(answer) == Some(YesNo::Yes) => return Asked::Yes,
            Some(_) => Asked::No,
            None if found == Asked::Not => Asked::Open(qid.clone()),
            None => found,
        };
    }
    found
}

/// Whether `body` is already among an issue's `comments`: the comment half of a close the
/// engine died in, or sent twice, is not posted again.
#[must_use]
pub(crate) fn posted(comments: &[IssueComment], body: &str) -> bool {
    comments
        .iter()
        .any(|comment| comment.body.trim() == body.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::RepoName;
    use crate::domain::carry::examples::item;
    use crate::domain::epic::Unfinished;

    /// Task 9 fix round 1: the close `confirm` names the batch; one a store of schema 7 asked,
    /// with the old words, is still found.
    #[test]
    fn a_close_confirm_is_found_by_its_evidence_old_or_new() {
        let id = ItemId::new("acme-demo-18").unwrap();
        let now = Timestamp::new("2026-11-01T12:00:00Z").unwrap();
        let asked = close_confirm(&id, 18, "closed".to_owned(), &now);
        assert!(is_close_confirm(&asked));
        let mut old = serde_json::to_value(&asked).unwrap();
        old["evidence"] = serde_json::json!(CLOSE_EVIDENCE_SCHEMA_7);
        assert!(is_close_confirm(
            &serde_json::from_value(old.clone()).unwrap()
        ));
        old["evidence"] = serde_json::json!("every child is closed");
        assert!(!is_close_confirm(&serde_json::from_value(old).unwrap()));
    }

    fn key(n: u32) -> IssueKey {
        IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: n,
        }
    }

    fn merged(n: u32, pr: u32, at: &str) -> UmbrellaChild {
        UmbrellaChild {
            pr: Some((
                format!("https://github.com/acme/demo/pull/{pr}"),
                Timestamp::new(at).unwrap(),
            )),
            ..closed_without_a_pr(n)
        }
    }

    fn closed_without_a_pr(n: u32) -> UmbrellaChild {
        UmbrellaChild {
            key: key(n),
            open: false,
            pr: None,
            ready_pr: false,
            blocked: false,
            statuses: Vec::new(),
        }
    }

    /// An open child a ready PR closes, its card at `status`.
    fn in_review(n: u32, status: &str) -> UmbrellaChild {
        UmbrellaChild {
            open: true,
            ready_pr: true,
            statuses: vec![status.to_owned()],
            ..closed_without_a_pr(n)
        }
    }

    fn with_tasks(mut umbrella: Item, open_tasks: u32) -> Item {
        umbrella.unfinished = Some(Unfinished {
            open_sub_issues: 0,
            sub_issues: 2,
            open_tasks,
            open_blockers: 0,
        });
        umbrella
    }

    /// An umbrella that another open issue blocks (issue #37): the work the blocker holds is
    /// its own, not a child's.
    fn blocked(mut umbrella: Item) -> Item {
        umbrella.unfinished = Some(Unfinished {
            open_sub_issues: 0,
            sub_issues: 1,
            open_tasks: 0,
            open_blockers: 1,
        });
        umbrella
    }

    // Issue #37: a blocked parent that is an umbrella for the user's split part.

    #[test]
    fn an_open_blocker_keeps_the_umbrella_open_when_every_child_closed() {
        let umbrella = blocked(item("acme/demo", 23, "umbrella"));
        let children = [merged(24, 34, "2026-11-01T15:00:00Z")];

        assert_eq!(
            close_rule(
                &umbrella,
                &children,
                &BTreeSet::from([key(24)]),
                None,
                false
            ),
            None
        );
    }

    #[test]
    fn an_open_blocker_keeps_the_umbrella_from_the_review_word() {
        let umbrella = blocked(item("acme/demo", 23, "umbrella"));
        let children = [in_review(24, "In Review")];

        assert!(!goes_to_review(&umbrella, &children, &words(), None, false));
    }

    // Issue #42: the umbrella's close and its review move.

    #[test]
    fn an_unchecked_task_keeps_the_umbrella_open() {
        let umbrella = with_tasks(item("acme/demo", 23, "umbrella"), 1);
        let children = [merged(24, 34, "2026-11-01T15:00:00Z")];

        assert_eq!(
            close_rule(
                &umbrella,
                &children,
                &BTreeSet::from([key(24)]),
                None,
                false
            ),
            None
        );
        assert!(
            close_rule(
                &with_tasks(item("acme/demo", 23, "umbrella"), 0),
                &children,
                &BTreeSet::from([key(24)]),
                None,
                false
            )
            .is_some(),
            "a task list with every task checked closes"
        );
    }

    #[test]
    fn an_open_pr_that_closes_the_umbrella_keeps_it_open() {
        let mut umbrella = item("acme/demo", 23, "umbrella");
        umbrella.pr = Some(crate::domain::item::Pr::opened(40));
        let children = [merged(24, 34, "2026-11-01T15:00:00Z")];

        assert_eq!(
            close_rule(
                &umbrella,
                &children,
                &BTreeSet::from([key(24)]),
                None,
                false
            ),
            None
        );
    }

    fn words() -> StatusWords {
        StatusWords::default()
    }

    #[test]
    fn an_umbrella_goes_to_review_with_its_last_open_child() {
        let umbrella = item("acme/demo", 23, "umbrella");
        let children = [
            merged(24, 34, "2026-11-01T15:00:00Z"),
            in_review(25, "In Review"),
            in_review(26, "In Progress"),
        ];

        assert!(goes_to_review(&umbrella, &children, &words(), None, false));
    }

    #[test]
    fn an_open_child_not_in_review_keeps_the_umbrella_where_it_is() {
        let umbrella = item("acme/demo", 23, "umbrella");
        let review = in_review(25, "In Review");
        let not_yet = |child: UmbrellaChild| {
            !goes_to_review(&umbrella, &[review.clone(), child], &words(), None, false)
        };

        assert!(not_yet(UmbrellaChild {
            ready_pr: false,
            ..in_review(26, "In Progress")
        }));
        assert!(not_yet(in_review(26, "On Hold")), "a child on hold");
        assert!(not_yet(UmbrellaChild {
            blocked: true,
            ..in_review(26, "In Review")
        }));
    }

    #[test]
    fn an_umbrella_with_every_child_closed_or_a_task_open_does_not_go_to_review() {
        let umbrella = item("acme/demo", 23, "umbrella");
        let closed = [merged(24, 34, "2026-11-01T15:00:00Z")];
        let review = [in_review(25, "In Review")];

        assert!(
            !goes_to_review(&umbrella, &closed, &words(), None, false),
            "its close moves it"
        );
        assert!(!goes_to_review(&umbrella, &[], &words(), None, false));
        assert!(!goes_to_review(
            &with_tasks(umbrella, 1),
            &review,
            &words(),
            None,
            false
        ));
    }

    #[test]
    fn an_umbrella_goes_to_review_once_per_run() {
        let mut umbrella = item("acme/demo", 23, "umbrella");
        let review = [in_review(25, "In Review")];
        umbrella.add_line(
            &Timestamp::from_epoch_millis(5_000),
            crate::domain::pr_merge::moved_to("In Review"),
        );

        assert!(!goes_to_review(
            &umbrella,
            &review,
            &words(),
            Some(1_000),
            false
        ));
        assert!(
            goes_to_review(&umbrella, &review, &words(), Some(9_000), false),
            "a new Run moves it again"
        );
    }

    #[test]
    fn an_umbrella_whose_child_this_run_merged_closes_with_one_line_per_child() {
        let umbrella = item("acme/demo", 23, "umbrella");
        let children = [
            merged(21, 31, "2026-11-07T10:00:00Z"),
            merged(24, 34, "2026-11-01T15:00:00Z"),
            closed_without_a_pr(25),
        ];

        let close = close_rule(
            &umbrella,
            &children,
            &BTreeSet::from([key(21)]),
            None,
            false,
        );

        assert_eq!(
            close,
            Some(Close::Now(
                "acme/demo#21: https://github.com/acme/demo/pull/31, merged 2026-11-07\n\
                 acme/demo#24: https://github.com/acme/demo/pull/34, merged 2026-11-01\n\
                 acme/demo#25: closed without a PR"
                    .to_owned()
            ))
        );
    }

    #[test]
    fn an_umbrella_closed_by_others_asks_the_confirm() {
        let umbrella = item("acme/demo", 23, "umbrella");
        let children = [
            merged(24, 34, "2026-11-01T15:00:00Z"),
            closed_without_a_pr(25),
        ];

        let close = close_rule(
            &umbrella,
            &children,
            &BTreeSet::from([key(26)]),
            None,
            false,
        );

        assert!(matches!(close, Some(Close::Ask(body)) if body.lines().count() == 2));
    }

    #[test]
    fn an_open_child_keeps_it_open() {
        let umbrella = item("acme/demo", 23, "umbrella");
        let mut open = closed_without_a_pr(25);
        open.open = true;
        let children = [merged(24, 34, "2026-11-01T15:00:00Z"), open];

        assert_eq!(
            close_rule(&umbrella, &children, &BTreeSet::from([key(24)]), None, true),
            None
        );
        assert_eq!(
            close_rule(&umbrella, &[], &BTreeSet::new(), None, false),
            None,
            "an umbrella the read shows no child closes on nothing"
        );
    }

    #[test]
    fn the_closed_line_is_the_once_guard() {
        let mut umbrella = item("acme/demo", 23, "umbrella");
        let children = [merged(24, 34, "2026-11-01T15:00:00Z")];
        let at = Timestamp::from_epoch_millis(5_000);
        umbrella.add_line(&at, could_not_close_umbrella(23, "refused"));
        assert!(close_rule(&umbrella, &children, &BTreeSet::from([key(24)]), None, true).is_some());

        umbrella.add_line(&at, would_close_umbrella(23));
        assert_eq!(
            close_rule(&umbrella, &children, &BTreeSet::from([key(24)]), None, true),
            None
        );
        let mut closed = item("acme/demo", 23, "umbrella");
        closed.add_line(&at, closed_umbrella(23));
        assert_eq!(
            close_rule(&closed, &children, &BTreeSet::new(), None, false),
            None,
            "a landed close holds in any mode"
        );
    }

    #[test]
    fn a_would_close_umbrella_line_of_an_earlier_run_holds_nothing() {
        let mut umbrella = item("acme/demo", 23, "umbrella");
        umbrella.add_line(
            &Timestamp::from_epoch_millis(2_000),
            would_close_umbrella(23),
        );

        assert!(
            !closed_once(&umbrella, 23, Some(3_000), true),
            "an earlier Run's held close"
        );
        assert!(
            !closed_once(&umbrella, 23, Some(1_000), false),
            "the guard is off"
        );
        assert!(!closed_once(&umbrella, 23, None, false));
    }

    #[test]
    fn a_would_close_umbrella_line_holds_its_run_under_the_guard() {
        let mut umbrella = item("acme/demo", 23, "umbrella");
        umbrella.add_line(
            &Timestamp::from_epoch_millis(2_000),
            would_close_umbrella(23),
        );
        let children = [merged(24, 34, "2026-11-01T15:00:00Z")];

        assert!(closed_once(&umbrella, 23, Some(1_000), true));
        assert_eq!(
            close_rule(
                &umbrella,
                &children,
                &BTreeSet::from([key(24)]),
                Some(1_000),
                true
            ),
            None
        );
        assert!(
            close_rule(
                &umbrella,
                &children,
                &BTreeSet::from([key(24)]),
                Some(1_000),
                false
            )
            .is_some(),
            "without the guard the held close is sent"
        );
    }

    #[test]
    fn a_posted_body_is_not_posted_again() {
        let comments = [IssueComment {
            author: Some("acme-demo".to_owned()),
            body: "acme/demo#24: closed without a PR\n".to_owned(),
        }];

        assert!(posted(&comments, "acme/demo#24: closed without a PR"));
        assert!(!posted(&comments, "acme/demo#25: closed without a PR"));
    }
}
