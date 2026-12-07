//! Review desk Task 4: a review item lives by its PR, not by the search. The rows lacking it
//! end nothing; a second complete miss of the search reads its PR once, and each read of its PR
//! decides: merged, closed, the request withdrawn, or a review the user sent on GitHub.

use super::*;

use crate::domain::item::Item;
use crate::domain::pr_facts::PrRead;
use crate::domain::pr_facts::examples::{read_of_case, read_of_edited_case};
use crate::domain::review_items::{REVIEWED_ON_GITHUB, RequestedReview, SentVerdict, WITHDRAWN};
use crate::domain::review_write::ReviewEvent;

const REVIEW: &str = "acme-api-482";
const QUESTION: &str = "acme-api-482-1";
/// The head of the shared case "ready to merge", which every read below is made of.
const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";
const OLDER: &str = "0f9e8d7c6b5a0f9e8d7c6b5a0f9e8d7c6b5a0f9e";

/// An open Reviews batch `b1` that holds the sample review item #482, with a Question about it.
fn reviews_batch() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state.items.clear();
    state.questions.clear();
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    let mut item: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.batch = Some(first_batch());
    state.items.insert(item_id(REVIEW), item);
    state.questions.insert(
        qid(QUESTION),
        serde_json::from_value(json!({
            "kind": "choice", "item": REVIEW, "question": "Which way?", "evidence": "",
            "options": ["This", "That"], "draft": null, "askedAt": NOW
        }))
        .unwrap(),
    );
    (state, inbox)
}

fn review_of(state: &HudState) -> &RequestedReview {
    state.items[&item_id(REVIEW)]
        .requested_review
        .as_ref()
        .unwrap()
}

fn review_mut(state: &mut HudState) -> &mut RequestedReview {
    state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
}

/// A poll's change whose rows lack the review item; `unlisted` when the search stopped
/// listing its PR (a second complete miss in a row).
fn left_the_rows(unlisted: bool) -> BoardChange {
    let mut change = change(Vec::new());
    if unlisted {
        change.unlisted.insert(item_id(REVIEW));
    }
    change
}

/// What one read `read` of the review item's PR commits.
fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Option<Patch> {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome))
}

/// An open read with the user's (`dev-a`, the case's login) own latest review `state` on
/// `commit` (none: no review of theirs).
fn read_with_mine(state: Option<&str>, commit: &str) -> PrRead {
    read_with_mine_at(state, commit, SUBMITTED)
}

/// When [`read_with_mine`]'s review was submitted: an hour before [`NOW`].
const SUBMITTED: &str = "2026-11-01T11:00:00.000Z";

/// [`read_with_mine`] with the review submitted at `submitted`.
fn read_with_mine_at(state: Option<&str>, commit: &str, submitted: &str) -> PrRead {
    read_of_edited_case("ready to merge", |pr| {
        if let Some(state) = state {
            pr["latestReviews"]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "state": state,
                    "submittedAt": submitted,
                    "author": {"login": "dev-a", "__typename": "User", "id": "U_dev_a"},
                    "commit": {"oid": commit},
                }));
        }
    })
}

fn its_question_stays(state: &HudState) -> bool {
    state.questions.contains_key(&qid(QUESTION))
}

fn read_pr_work() -> Work {
    Work::read_pr(&item_id(REVIEW), RepoName::new("acme/api").unwrap(), 482)
}

/// The rows lacking a review item end nothing: it stays in review, its Question stays, and
/// nothing is cleaned up or read while the search may still list it.
#[test]
fn a_reviewed_pr_that_left_the_search_stays() {
    let (mut state, inbox) = reviews_batch();
    review_mut(&mut state).verdict = Some(SentVerdict {
        event: ReviewEvent::Approve,
        commit: HEAD.to_owned(),
        at: now(),
        on_github: false,
    });

    let patch = changed(&state, &inbox, left_the_rows(false));

    let next = patch.state.as_ref().unwrap_or(&state);
    let item = &next.items[&item_id(REVIEW)];
    assert_eq!(item.class, Class::InReview);
    assert!(its_question_stays(next));
    assert!(!review_of(next).unlisted);
    assert_eq!(patch.work, Vec::<Work>::new(), "no clean up, no read");
}

/// The maintainer's point 5: a PR back to draft has no row while the search still lists it.
/// That is no unlisting, so a verdict before it never makes its return a new request.
#[test]
fn a_pr_back_to_draft_is_not_unlisted() {
    let (state, inbox) = reviews_batch();

    let patch = changed(&state, &inbox, left_the_rows(false));

    let next = patch.state.as_ref().unwrap_or(&state);
    assert!(!review_of(next).unlisted);
    assert_eq!(review_of(next).request, 0);
}

/// A merged PR ends its review item `done` on the line of a merge made on GitHub, cleaned up,
/// its Question gone; no follow-up (no card move, close or branch delete of a teammate's PR).
#[test]
fn a_merged_review_pr_ends_done() {
    let (state, inbox) = reviews_batch();

    let patch = read_pr(&state, &inbox, read_of_case("merged")).unwrap();

    let next = patch.state.unwrap();
    let item = &next.items[&item_id(REVIEW)];
    assert_eq!(item.class, Class::Done);
    assert!(
        item.history
            .values()
            .any(|line| line == crate::domain::follow::MERGED_ON_GITHUB)
    );
    assert!(!its_question_stays(&next));
    assert!(
        patch
            .work
            .iter()
            .all(|work| !matches!(work, Work::DeleteBranch { .. })),
        "{:?}",
        patch.work
    );
}

/// A PR closed without a merge ends its review item skipped "closed", its Question gone.
#[test]
fn a_closed_review_pr_ends_skipped_closed() {
    let (state, inbox) = reviews_batch();

    let patch = read_pr(&state, &inbox, read_of_case("closed without a merge")).unwrap();

    let next = patch.state.unwrap();
    let item = &next.items[&item_id(REVIEW)];
    assert_eq!(item.class, Class::Skipped);
    assert_eq!(item.next.as_deref(), Some(GONE_CLOSED));
    assert!(!its_question_stays(&next));
}

/// The search stopped listing the PR: the item is `unlisted` and its PR read once. That read
/// finds no review of the user: the request was withdrawn, and the item ends skipped.
#[test]
fn a_request_gone_with_no_review_is_withdrawn() {
    let (state, inbox) = reviews_batch();

    let patch = changed(&state, &inbox, left_the_rows(true));

    let unlisted = patch.state.clone().unwrap();
    assert!(review_of(&unlisted).unlisted);
    assert_eq!(unlisted.items[&item_id(REVIEW)].class, Class::InReview);
    assert!(
        its_question_stays(&unlisted),
        "the read decides, not the rows"
    );
    assert_eq!(patch.work, [read_pr_work()]);
    let again = changed(&unlisted, &inbox, left_the_rows(true));
    assert!(
        !again.work.contains(&read_pr_work()),
        "one read: {:?}",
        again.work
    );

    let patch = read_pr(&unlisted, &inbox, read_with_mine(None, HEAD)).unwrap();

    let next = patch.state.unwrap();
    let item = &next.items[&item_id(REVIEW)];
    assert_eq!(item.class, Class::Skipped);
    assert_eq!(item.next.as_deref(), Some(WITHDRAWN));
    assert!(!its_question_stays(&next));
}

/// A review of the user drops the request, and the PR leaves the search: the read takes it
/// as the verdict, and the item stays.
#[test]
fn a_request_gone_after_a_review_on_github_stays() {
    let (state, inbox) = reviews_batch();
    let unlisted = changed(&state, &inbox, left_the_rows(true)).state.unwrap();

    let patch = read_pr(&unlisted, &inbox, read_with_mine(Some("COMMENTED"), HEAD)).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(REVIEW)].class, Class::InReview);
    let verdict = review_of(&next).verdict.clone().unwrap();
    assert_eq!(verdict.event, ReviewEvent::Comment);
    assert!(verdict.on_github);
}

/// A request to the user's team, listed by the search, is no withdrawal: the PR's own
/// requests name the team, not the user, and the item stays.
#[test]
fn a_team_request_listed_by_the_search_stays() {
    let (state, inbox) = reviews_batch();

    let patch = read_pr(&state, &inbox, read_of_case("a team requested"));

    let next = patch.and_then(|patch| patch.state).unwrap_or(state);
    assert_eq!(next.items[&item_id(REVIEW)].class, Class::InReview);
    assert!(its_question_stays(&next));
}

/// The user's verdict sent through Jarvis dropped the request: the PR leaving the search
/// after it is no withdrawal.
#[test]
fn a_request_after_your_verdict_is_not_withdrawn() {
    let (mut state, inbox) = reviews_batch();
    review_mut(&mut state).verdict = Some(SentVerdict {
        event: ReviewEvent::RequestChanges,
        commit: OLDER.to_owned(),
        at: now(),
        on_github: false,
    });
    let unlisted = changed(&state, &inbox, left_the_rows(true)).state.unwrap();

    let patch = read_pr(&unlisted, &inbox, read_with_mine(None, HEAD));

    let next = patch.and_then(|patch| patch.state).unwrap_or(unlisted);
    assert_eq!(next.items[&item_id(REVIEW)].class, Class::InReview);
}

/// A review the user sent on GitHub becomes the verdict, its line written; an approval of the
/// head this read saw is the approved head.
#[test]
fn a_review_sent_on_github_is_taken_as_the_verdict() {
    let (state, inbox) = reviews_batch();

    let patch = read_pr(&state, &inbox, read_with_mine(Some("APPROVED"), HEAD)).unwrap();

    let next = patch.state.unwrap();
    let review = review_of(&next);
    assert_eq!(
        review.verdict,
        Some(SentVerdict {
            event: ReviewEvent::Approve,
            commit: HEAD.to_owned(),
            at: at(SUBMITTED),
            on_github: true,
        })
    );
    assert_eq!(review.approved_head.as_deref(), Some(HEAD));
    assert_eq!(lines_of(&next, REVIEW, REVIEWED_ON_GITHUB), 1);

    // The same review read again is the same verdict: no second line.
    let again = read_pr(&next, &inbox, read_with_mine(Some("APPROVED"), HEAD));
    let again = again.and_then(|patch| patch.state).unwrap_or(next);
    assert_eq!(lines_of(&again, REVIEW, REVIEWED_ON_GITHUB), 1);

    // A newer review on another commit replaces it.
    let mut newer = again.clone();
    review_mut(&mut newer).verdict.as_mut().unwrap().commit = OLDER.to_owned();
    let later = read_with_mine_at(Some("CHANGES_REQUESTED"), HEAD, NOW);
    let patch = read_pr(&newer, &inbox, later).unwrap();
    let review = review_of(patch.state.as_ref().unwrap()).clone();
    assert_eq!(
        review
            .verdict
            .map(|verdict| (verdict.event, verdict.commit)),
        Some((ReviewEvent::RequestChanges, HEAD.to_owned()))
    );
    assert_eq!(review.approved_head, None);
}

/// A review the user has not submitted yet is no verdict and approves nothing.
#[test]
fn a_pending_review_of_yours_is_no_verdict() {
    let (state, inbox) = reviews_batch();

    let patch = read_pr(&state, &inbox, read_with_mine(Some("PENDING"), HEAD));

    let next = patch.and_then(|patch| patch.state).unwrap_or(state);
    assert_eq!(review_of(&next).verdict, None);
    assert_eq!(review_of(&next).approved_head, None);
    assert_eq!(lines_of(&next, REVIEW, REVIEWED_ON_GITHUB), 0);
}

/// `approved_head` holds only while the newest read shows the user's approval of the head: a
/// dismissed approval clears it, and so does an approval of an older commit.
#[test]
fn a_dismissed_approval_clears_the_approved_head() {
    let (mut state, inbox) = reviews_batch();
    review_mut(&mut state).approved_head = Some(HEAD.to_owned());

    let patch = read_pr(&state, &inbox, read_with_mine(Some("DISMISSED"), HEAD)).unwrap();

    let dismissed = patch.state.unwrap();
    assert_eq!(review_of(&dismissed).approved_head, None);
    assert_eq!(
        review_of(&dismissed).verdict,
        None,
        "a dismissal is no verdict"
    );

    let patch = read_pr(&state, &inbox, read_with_mine(Some("APPROVED"), OLDER)).unwrap();
    assert_eq!(review_of(patch.state.as_ref().unwrap()).approved_head, None);
}

/// The resumed batch's first read (an engine restart) keeps a review item its rows lack, as
/// it was: no end, no unlisting, no read.
#[test]
fn a_resumed_first_read_keeps_review_items() {
    let (state, inbox) = reviews_batch();

    let patch = apply_at(&state, &inbox, &resumed(Vec::new(), &[])).unwrap();

    let next = patch.state.as_ref().unwrap();
    let item = &next.items[&item_id(REVIEW)];
    assert_eq!(item.class, Class::InReview);
    assert!(!review_of(next).unlisted);
    assert!(its_question_stays(next));
    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::CleanUp { .. } | Work::Stop { .. } | Work::Rate { .. }
        )),
        "{:?}",
        patch.work
    );
}

/// No token before Start: a review item is never rated, nor shown rating.
#[test]
fn a_review_item_is_never_rated() {
    let (state, _) = reviews_batch();

    assert_eq!(
        crate::domain::carry::to_rate(&state, &BTreeSet::new()),
        Vec::<Work>::new()
    );
    assert!(!crate::domain::carry::rating_in_flight(
        &state,
        &BTreeSet::new(),
        &[],
        &item_id(REVIEW)
    ));
}

/// Fix round 1: a newer review on the same commit with another event is the verdict too: the
/// user commented, then approved on GitHub.
#[test]
fn a_later_approval_on_the_same_commit_replaces_a_comment() {
    let (mut state, inbox) = reviews_batch();
    review_mut(&mut state).verdict = Some(SentVerdict {
        event: ReviewEvent::Comment,
        commit: HEAD.to_owned(),
        at: at(SUBMITTED),
        on_github: true,
    });

    let read = read_with_mine_at(Some("APPROVED"), HEAD, NOW);
    let patch = read_pr(&state, &inbox, read).unwrap();

    let verdict = review_of(patch.state.as_ref().unwrap())
        .verdict
        .clone()
        .unwrap();
    assert_eq!(
        (verdict.event, verdict.commit),
        (ReviewEvent::Approve, HEAD.to_owned())
    );
}

/// Fix round 1: a review older than the verdict (a lagging read) never replaces it, and writes
/// no "reviewed on GitHub" line.
#[test]
fn an_older_review_than_the_verdict_keeps_it() {
    let (mut state, inbox) = reviews_batch();
    let sent = SentVerdict {
        event: ReviewEvent::RequestChanges,
        commit: HEAD.to_owned(),
        at: now(),
        on_github: false,
    };
    review_mut(&mut state).verdict = Some(sent.clone());

    let patch = read_pr(&state, &inbox, read_with_mine(Some("COMMENTED"), OLDER));

    let next = patch.and_then(|patch| patch.state).unwrap_or(state);
    assert_eq!(review_of(&next).verdict, Some(sent));
    assert_eq!(lines_of(&next, REVIEW, REVIEWED_ON_GITHUB), 0);
}

/// Fix round 1: a read with no login cannot tell the user's review: an unlisted item is not
/// withdrawn on it (fail closed).
#[test]
fn with_no_login_an_unlisted_item_is_not_withdrawn() {
    let (state, inbox) = reviews_batch();
    let unlisted = changed(&state, &inbox, left_the_rows(true)).state.unwrap();
    let PrRead::Open(mut facts) = read_with_mine(None, HEAD) else {
        panic!("an open read");
    };
    facts.me = None;

    let patch = read_pr(&unlisted, &inbox, PrRead::Open(facts));

    let next = patch.and_then(|patch| patch.state).unwrap_or(unlisted);
    assert_eq!(next.items[&item_id(REVIEW)].class, Class::InReview);
}
