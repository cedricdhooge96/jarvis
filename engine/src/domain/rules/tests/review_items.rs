//! Review desk Task 4: a review item lives by its PR, not by the search. The rows lacking it
//! end nothing; a second complete miss of the search reads its PR once, and each read of its PR
//! decides: merged, closed, the request withdrawn, or a review the user sent on GitHub.
//! Task 5: what the follow may do on a review PR is an allow list.

use super::*;

use crate::domain::item::{GateWord, Gates, Item};
use crate::domain::pr_facts::examples::{read_of_case, read_of_edited_case};
use crate::domain::pr_facts::{PrFacts, PrRead};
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
        at: Some(now()),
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
        at: Some(now()),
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
            at: Some(at(SUBMITTED)),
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
        at: Some(at(SUBMITTED)),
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
        at: Some(now()),
        on_github: false,
    };
    review_mut(&mut state).verdict = Some(sent.clone());

    let patch = read_pr(&state, &inbox, read_with_mine(Some("COMMENTED"), OLDER));

    let next = patch.and_then(|patch| patch.state).unwrap_or(state);
    assert_eq!(review_of(&next).verdict, Some(sent));
    assert_eq!(lines_of(&next, REVIEW, REVIEWED_ON_GITHUB), 0);
}

/// Task 10 fix round 2: a verdict GitHub gave no time cannot be ordered against a review of
/// another thing, so it stays: no "reviewed on GitHub" line either.
#[test]
fn a_verdict_with_no_time_is_kept_when_the_order_cannot_be_told() {
    let (mut state, inbox) = reviews_batch();
    let sent = SentVerdict {
        event: ReviewEvent::RequestChanges,
        commit: HEAD.to_owned(),
        at: None,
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

// Review desk Task 5: what the follow may do on a review PR, an allow list.

const DEMO: &str = "acme-demo-15";

/// `pr_reads`' acme-demo-15, admitted and followed on PR #31, made a review item of a trusted
/// bot at the head of the shared cases. Its flow copy keeps `otherPRs: follow`, so each test
/// shows the cap holds whatever the flow says.
fn followed_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = super::pr_reads::in_review();
    let sample: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    let mut review = sample.requested_review.unwrap();
    review.head = HEAD.to_owned();
    review.changes.as_mut().unwrap().head = HEAD.to_owned();
    let item = state.items.get_mut(&item_id(DEMO)).unwrap();
    item.requested_review = Some(review);
    item.worker = None;
    (state, inbox)
}

fn approve(state: &mut HudState) {
    let item = state.items.get_mut(&item_id(DEMO)).unwrap();
    item.requested_review.as_mut().unwrap().approved_head = Some(HEAD.to_owned());
}

/// "no checks yet" with the head's `pr.yml` run on a PR push and on a reopen: today's rules
/// close and reopen such a PR to start CI.
fn ci_did_not_start() -> PrFacts {
    let mut facts = super::pr_reads::open_case("no checks yet");
    facts.ci_workflows = vec!["pr.yml".to_owned()];
    facts.ci_on_reopen = vec!["pr.yml".to_owned()];
    facts
}

/// A GitHub write, or a Worker started or told, on a teammate's PR.
fn writes_or_works(work: &Work) -> bool {
    matches!(
        work,
        Work::StartCi { .. }
            | Work::Resolve { .. }
            | Work::RequestReviews { .. }
            | Work::EditPr { .. }
            | Work::Push { .. }
            | Work::OpenPr { .. }
            | Work::Dispatch { .. }
            | Work::Resume { .. }
            | Work::Stop { then: Some(_), .. }
            | Work::Relay { .. }
            | Work::Claim { .. }
            | Work::MoveDone { .. }
            | Work::MoveReview { .. }
            | Work::CloseIssue { .. }
            | Work::DeleteBranch { .. }
            | Work::Reply { .. }
    )
}

/// Each read of `facts` in turn on `state`: the state after the last, and every read's work
/// and asked cards.
fn read_each(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    reads: &[PrFacts],
) -> (HudState, Vec<Work>, Vec<QuestionId>) {
    let mut state = state.clone();
    let (mut work, mut asked) = (Vec::new(), Vec::new());
    for facts in reads {
        if let Some(patch) = apply_at(&state, inbox, &super::pr_reads::open(facts.clone())) {
            work.extend(patch.work);
            asked.extend(patch.asked);
            if let Some(next) = patch.state {
                state = next;
            }
        }
    }
    (state, work, asked)
}

/// Review Focus 5: a review item has no issue to claim, and its merge closes none, moves no
/// card and deletes no branch.
#[test]
fn a_review_item_never_claims_or_closes_an_issue() {
    let (mut state, inbox) = reviews_batch();
    review_mut(&mut state).approved_head = Some(HEAD.to_owned());
    assert!(!crate::domain::claim::due(
        &state.items[&item_id(REVIEW)],
        None
    ));

    let patch = read_pr(&state, &inbox, read_of_case("merged")).unwrap();

    assert!(!patch.work.iter().any(writes_or_works), "{:?}", patch.work);
}

/// The close and reopen that starts CI is a write on a teammate's PR (and may make Dependabot
/// drop its PR): no review item gets it, before or after the user's approval.
#[test]
fn a_pr_read_of_a_review_item_sends_no_start_ci() {
    let (state, inbox) = followed_review();
    let facts = ci_did_not_start();

    let (_, work, _) = read_each(&state, &inbox, &[facts.clone(), facts.clone()]);
    assert!(!work.iter().any(writes_or_works), "{work:?}");

    // Each open read takes the user's own review again: the approval is in the facts.
    let mine = with_your_approval(&facts);
    let (next, work, asked) = read_each(&state, &inbox, &[mine.clone(), mine]);
    assert_eq!(
        next.items[&item_id(DEMO)]
            .requested_review
            .as_ref()
            .unwrap()
            .approved_head
            .as_deref(),
        Some(HEAD)
    );
    assert!(!work.iter().any(writes_or_works), "{work:?}");
    assert!(
        !asked.iter().any(|id| id.as_str().starts_with("ci-")),
        "{asked:?}"
    );
    // No CI card says it: MERGE? does, "No checks ran.".
    let merge = asked
        .iter()
        .find(|id| id.as_str().starts_with("merge-"))
        .expect("MERGE? asked");
    let words = serde_json::to_string(&next.questions[merge]).unwrap();
    assert!(words.contains("No checks ran"), "{words}");
}

/// `facts` with the user's (`dev-a`, the cases' login) approval at their head.
fn with_your_approval(facts: &PrFacts) -> PrFacts {
    let mut facts = facts.clone();
    facts.my_review = Some(crate::domain::pr_facts::MyReview {
        state: crate::domain::pr_facts::ReviewState::Approved,
        commit: facts.head_oid.clone(),
        submitted_at: Some(at(SUBMITTED)),
    });
    facts
}

/// The only card a review item gets from the follow is MERGE?: no CI card when CI did not
/// start, and no end card when it is all that is left of its batch.
#[test]
fn a_review_item_gets_no_ci_card_and_no_end_card() {
    let (state, inbox) = followed_review();
    // No reopen runs a workflow: today's rules ask the CI card at the second read.
    let mut facts = ci_did_not_start();
    facts.ci_on_reopen.clear();
    let (next, _, asked) = read_each(&state, &inbox, &[facts.clone(), facts]);
    assert!(
        !asked.iter().any(|id| id.as_str().starts_with("ci-")),
        "{asked:?}"
    );
    assert!(
        !next
            .questions
            .keys()
            .any(|id| id.as_str().starts_with("ci-")),
        "{:?}",
        next.questions.keys().collect::<Vec<_>>()
    );

    let (blocked, inbox) = blocked_last_of_its_batch(true);
    let patch = any_commit(&blocked, &inbox);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());

    // The same Item with no review is asked its end card: the case reaches the end pass.
    let (blocked, inbox) = blocked_last_of_its_batch(false);
    assert_eq!(any_commit(&blocked, &inbox).asked.len(), 1);
}

/// acme-demo-15 blocked, the last Item of its batch that has not ended (#16 merged), a review
/// item or not.
fn blocked_last_of_its_batch(review: bool) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    let merged = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    merged.class = Class::Done;
    merged.worker = None;
    merged.pr = Some(crate::domain::item::Pr::opened(116));
    merged.next = Some(String::new());
    let it = state.items.get_mut(&item_id(DEMO)).unwrap();
    it.class = Class::Blocked;
    it.worker = None;
    it.next = Some("blocked for a test".to_owned());
    it.add_line(&at("2026-11-01T11:00:00.000Z"), "Worker blocked".to_owned());
    if review {
        let sample: Item = serde_json::from_str(include_str!(
            "../../../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        it.requested_review = sample.requested_review;
    }
    (state, inbox)
}

/// What any commit on `state` makes of it: the end pass runs on every commit.
fn any_commit(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "settings", "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    taken_patch(state, inbox, &id("1793534400900-settings-a"), &doc)
}

fn message_to(item: &str) -> (InboxId, InboxDoc) {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": item, "text": "Rebase it on main.", "attachments": [],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400500-message-m"), doc)
}

fn note_of_message(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::Message { note, .. } | InboxDoc::Command { note, .. } => note.as_deref(),
        _ => Some("another kind"),
    }
}

#[test]
fn a_message_to_a_review_item_starts_no_worker() {
    let (mut state, inbox) = followed_review();
    state
        .items
        .get_mut(&item_id(DEMO))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .resume_branch = "fix/audit-15".to_owned();
    let (message_id, message) = message_to(DEMO);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(
        note_of_message(&patch.inbox[&message_id]),
        Some("no Worker on another's PR under mergeOnly")
    );
    assert!(!patch.work.iter().any(writes_or_works), "{:?}", patch.work);
}

/// A review item blocked as an escalation that waits for its branch: a `retry` would start a
/// Worker on the PR's branch for any Item that may push there.
fn waits_to_escalate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = followed_review();
    let item = state.items.get_mut(&item_id(DEMO)).unwrap();
    let line = crate::domain::follow::no_branch_read(31);
    item.class = Class::Blocked;
    item.next = Some(line.clone());
    item.add_line(&now(), line);
    item.pr.as_mut().unwrap().head_ref = Some("gh-15".to_owned());
    (state, inbox)
}

#[test]
fn a_retry_on_a_review_item_starts_no_worker() {
    let (state, inbox) = waits_to_escalate();
    let (doc_id, retry) = command("retry", Some(DEMO));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert!(!patch.work.iter().any(writes_or_works), "{:?}", patch.work);

    let mut issue = state.clone();
    issue
        .items
        .get_mut(&item_id(DEMO))
        .unwrap()
        .requested_review = None;
    let patch = taken_patch(&issue, &inbox, &doc_id, &retry);
    assert!(
        patch.work.iter().any(writes_or_works),
        "the same Item with no review starts: {:?}",
        patch.work
    );
}

#[test]
fn an_escalation_on_a_review_item_starts_no_worker() {
    let (state, inbox) = waits_to_escalate();

    assert!(!crate::domain::commands::may_escalate(
        &state,
        &inbox,
        &state.items[&item_id(DEMO)]
    ));
}

/// The HUD's Merge on a review item binds a head only where the user's own approval holds:
/// another reviewer's approval makes GitHub read the PR approved too.
#[test]
fn merge_now_on_a_review_item_needs_your_approval() {
    let (mut state, inbox) = followed_review();
    let pr = state
        .items
        .get_mut(&item_id(DEMO))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.review = Some("APPROVED".to_owned());
    pr.gates = Gates::Words([GateWord::Ok, GateWord::Ok, GateWord::Ok, GateWord::Na]);
    pr.head = Some(HEAD.to_owned());
    let (doc_id, merge) = command("mergePr", Some(DEMO));

    let patch = taken_patch(&state, &inbox, &doc_id, &merge);
    assert_eq!(
        note_of_message(&patch.inbox[&doc_id]),
        Some(crate::domain::pr_actions::NOT_READY)
    );
    assert_eq!(patch.work, Vec::<Work>::new());

    approve(&mut state);
    let patch = taken_patch(&state, &inbox, &doc_id, &merge);
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        patch.work
    );
}

/// While a review item holds PR #31, an issue Item that follows the same PR is capped at
/// `mergeOnly`: a person's open thread sends it no fix.
#[test]
fn an_issue_item_that_follows_a_review_items_pr_sends_no_fix() {
    let (mut state, inbox) = super::pr_reads::in_review();
    let open = super::pr_reads::open_case("a person's open thread");
    let (_, work, _) = read_each(&state, &inbox, std::slice::from_ref(&open));
    assert!(
        work.iter().any(writes_or_works),
        "with no review item the fix goes: {work:?}"
    );

    hold_pr_31(&mut state);

    let (next, work, _) = read_each(&state, &inbox, &[open]);
    assert!(!work.iter().any(writes_or_works), "{work:?}");
    assert!(
        !next.items[&item_id(DEMO)]
            .history
            .values()
            .any(|line| line.starts_with("fix sent: ")),
    );

    // A teammate's push after an approval, and a bot thread replied: no stale reviewer asked
    // again, no thread resolved on a teammate's PR.
    let PrRead::Open(stale_read) = crate::domain::pr_facts::examples::stale_beside_an_approval()
    else {
        panic!("an open read");
    };
    let replied = super::pr_reads::open_case("a bot thread replied (resolvable)");
    let (_, work, _) = read_each(&state, &inbox, &[*stale_read, replied]);
    assert!(!work.iter().any(writes_or_works), "{work:?}");
}

/// A review item of PR #31 of acme/demo added to `state` in an open Reviews batch `b2`:
/// another view than the issue Item's batch, so only the whole workspace shows it.
pub(super) fn hold_pr_31(state: &mut HudState) {
    let reviews = crate::domain::BatchId::new("b2").unwrap();
    let mut batch = state.workspace.batches[&first_batch()].clone();
    batch.id = reviews.clone();
    batch.name = "Reviews".to_owned();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    state.workspace.batches.insert(reviews.clone(), batch);
    let mut holder: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    holder.repo = "acme/demo".to_owned();
    holder.n = crate::domain::item::ItemNumber::Int(31);
    holder.pr.as_mut().unwrap().number = 31;
    holder.batch = Some(reviews);
    state.items.insert(item_id("acme-demo-31"), holder);
}

/// acme-demo-15 on PR #31 with the Merge step on Automatic (merge ask off).
fn merge_ask_off() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = super::pr_reads::in_review();
    crate::domain::examples::set_flows(&mut inbox, "acme/demo", json!({"mergeAsk": false}));
    state.items.get_mut(&item_id(DEMO)).unwrap().flow_run = None;
    (state, inbox)
}

fn merges(work: &[Work]) -> bool {
    work.iter().any(|work| matches!(work, Work::Merge { .. }))
}

/// While a review item holds PR #31, an issue Item on it neither merges on Automatic nor asks
/// a MERGE? of its own: the one MERGE? of the PR is the review item's, after the user's
/// approval of the head.
#[test]
fn an_issue_item_on_a_held_pr_asks_no_merge_of_its_own() {
    let (mut state, inbox) = merge_ask_off();
    let ready = super::pr_reads::open_case("ready to merge");
    let (_, work, _) = read_each(&state, &inbox, std::slice::from_ref(&ready));
    assert!(merges(&work), "with no review item it merges: {work:?}");

    hold_pr_31(&mut state);
    for approved in [false, true] {
        if approved {
            holder_approves(&mut state);
        }
        let (_, work, asked) = read_each(&state, &inbox, std::slice::from_ref(&ready));

        assert!(!merges(&work), "{approved}: {work:?}");
        assert!(
            !asked.iter().any(|id| id.as_str().starts_with("merge-")),
            "{approved}: {asked:?}"
        );
    }
}

/// The review item of PR #31 approves its head.
fn holder_approves(state: &mut HudState) {
    state
        .items
        .get_mut(&item_id("acme-demo-31"))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
        .approved_head = Some(HEAD.to_owned());
}

/// While a review item holds PR #31, an issue Item on it gets no close and reopen of the PR.
#[test]
fn an_issue_item_on_a_held_pr_starts_no_ci() {
    let (mut state, inbox) = super::pr_reads::in_review();
    let facts = ci_did_not_start();
    let (_, work, _) = read_each(&state, &inbox, &[facts.clone(), facts.clone()]);
    assert!(
        work.iter().any(|work| matches!(work, Work::StartCi { .. })),
        "with no review item CI is started: {work:?}"
    );

    hold_pr_31(&mut state);
    let (_, work, _) = read_each(&state, &inbox, &[facts.clone(), facts]);

    assert!(!work.iter().any(writes_or_works), "{work:?}");
}

/// The HUD's Merge on an issue Item whose PR a review item holds needs the user's approval of
/// the head, as on the review item itself.
#[test]
fn merge_now_on_a_held_pr_needs_your_approval() {
    let (mut state, inbox) = super::pr_reads::in_review();
    let pr = state
        .items
        .get_mut(&item_id(DEMO))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.review = Some("APPROVED".to_owned());
    pr.gates = Gates::Words([GateWord::Ok, GateWord::Ok, GateWord::Ok, GateWord::Na]);
    pr.head = Some(HEAD.to_owned());
    hold_pr_31(&mut state);
    let (doc_id, merge) = command("mergePr", Some(DEMO));

    let patch = taken_patch(&state, &inbox, &doc_id, &merge);
    assert_eq!(
        note_of_message(&patch.inbox[&doc_id]),
        Some(crate::domain::pr_actions::NOT_READY)
    );

    state
        .items
        .get_mut(&item_id("acme-demo-31"))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
        .approved_head = Some(HEAD.to_owned());
    let patch = taken_patch(&state, &inbox, &doc_id, &merge);
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        patch.work
    );
}

/// Two zero-check reads of a PR a review item holds: no close and reopen, no CI card, and the
/// issue Item asks no MERGE? of its own; its line says CI did not start.
#[test]
fn a_held_pr_with_no_checks_starts_no_ci_and_asks_nothing_of_its_own() {
    let (mut state, inbox) = super::pr_reads::in_review();
    hold_pr_31(&mut state);
    let facts = ci_did_not_start();

    let (next, work, asked) = read_each(&state, &inbox, &[facts.clone(), facts]);

    assert!(!work.iter().any(writes_or_works), "{work:?}");
    assert_eq!(asked, Vec::<QuestionId>::new());
    assert!(
        next.items[&item_id(DEMO)]
            .history
            .values()
            .any(|line| line.starts_with("CI did not start on ")),
    );
}

/// The Item's own PR is never held: a review request on it (a team's, say) leaves its CI start.
#[test]
fn an_items_own_pr_is_not_held() {
    let (mut state, inbox) = super::pr_reads::in_review();
    state.items.get_mut(&item_id(DEMO)).unwrap().add_line(
        &now(),
        "PR #31 opened: https://github.com/acme/demo/pull/31".to_owned(),
    );
    hold_pr_31(&mut state);
    let facts = ci_did_not_start();

    let (_, work, _) = read_each(&state, &inbox, &[facts.clone(), facts]);

    assert!(
        work.iter().any(|work| matches!(work, Work::StartCi { .. })),
        "{work:?}"
    );
}

/// acme-demo-15 in a fix round on PR #31 whose Worker said `BLOCKED: tests are red`, its
/// blocker being read.
fn blocked_in_a_fix_round() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = super::pr_reads::in_review();
    let item = state.items.get_mut(&item_id(DEMO)).unwrap();
    item.pr.as_mut().unwrap().head_ref = Some("gh-15".to_owned());
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Blocked;
    worker.id = Some("fake-acme-demo-15".to_owned());
    item.next = Some(crate::domain::hold::checking_blocker("tests are red"));
    (state, inbox)
}

/// The blocker read failed: the `BLOCKED:` goes as a No would, to the escalation.
fn blocker_unread() -> WorkResult {
    result(
        START,
        WorkOutcome::Blockers {
            item: item_id(DEMO),
            source: crate::domain::hold::BlockerSource::DependsOn,
            open: Err("GitHub did not answer".to_owned()),
            open_in: None,
            unreadable: None,
        },
    )
}

/// A review item of another batch holds PR #31: the issue Item's escalation in its fix round
/// starts no Worker on the teammate's PR, though its batch's view lacks the review item.
#[test]
fn a_blocked_fix_round_on_a_pr_held_in_another_batch_escalates_nothing() {
    let (mut state, inbox) = blocked_in_a_fix_round();
    let patch = apply_at(&state, &inbox, &blocker_unread()).unwrap();
    assert!(
        patch.work.iter().any(writes_or_works),
        "with no review item it escalates: {:?}",
        patch.work
    );

    hold_pr_31(&mut state);
    let patch = apply_at(&state, &inbox, &blocker_unread()).unwrap();

    assert!(!patch.work.iter().any(writes_or_works), "{:?}", patch.work);
}

/// A review request on PR #31 stops the live fix-round Worker of another Item on it: nothing
/// of Jarvis's pushes to a teammate's PR once the user is asked to review it.
#[test]
fn a_review_request_stops_the_fix_round_worker_on_its_pr() {
    let (mut state, inbox) = super::pr_reads::in_review();
    let worker = state
        .items
        .get_mut(&item_id(DEMO))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Working;
    worker.id = Some("fake-acme-demo-15".to_owned());
    hold_pr_31(&mut state);

    let (next, work, _) = read_each(
        &state,
        &inbox,
        &[super::pr_reads::open_case("ready to merge")],
    );

    assert!(
        work.iter()
            .any(|work| matches!(work, Work::Stop { then: None, .. })),
        "{work:?}"
    );
    assert!(
        next.items[&item_id(DEMO)]
            .history
            .values()
            .any(|line| line.contains("requests your review")),
    );
}

/// The Review request flow's Merge step runs on the user's approval of the head only
/// (`StepFacts.approved`, `review_items::approved_at_head`).
#[test]
fn the_merge_step_of_a_review_item_runs_only_on_your_approval_of_the_head() {
    use crate::domain::flow::{self, SkipWhy};
    use crate::domain::flow_step::BuiltInStep;
    let (mut state, inbox) = reviews_batch();
    let id = item_id(REVIEW);
    state.items.get_mut(&id).unwrap().pr.as_mut().unwrap().head = Some(HEAD.to_owned());
    let skipped = |state: &HudState| {
        let item = &state.items[&id];
        flow::step_verdict(state, &inbox, (Some(&id), item), BuiltInStep::Merge, None)
            .skipped()
            .cloned()
    };
    let why = Some(SkipWhy::RunsWhen(
        "you approved the head or took the PR over".to_owned(),
    ));

    assert_eq!(skipped(&state), why, "no approval");
    review_mut(&mut state).approved_head = Some(HEAD.to_owned());
    assert_eq!(skipped(&state), None, "approved at the head");
    review_mut(&mut state).approved_head = Some(OLDER.to_owned());
    assert_eq!(skipped(&state), why, "approved at an older head");
}

fn started(state: &mut HudState) {
    let review = review_mut(state);
    review.started = Some(crate::domain::review_items::ReviewStart {
        head: review.head.clone(),
        request: 0,
        card: qid("reviews-b1-1"),
        at: now(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
}

fn drop_ref() -> Work {
    Work::DropPrRef {
        item: item_id(REVIEW),
        repo: RepoName::new("acme/api").unwrap(),
        n: 482,
    }
}

/// Review desk Task 9: the end of a started review item (closed, merged, with or without
/// "Keep worktrees after merge") deletes its PR head ref, which pins the PR's objects from
/// git's gc; an item Start never opened fetched no ref and deletes none.
#[test]
fn an_ended_review_item_drops_its_pr_ref() {
    let (mut state, inbox) = reviews_batch();
    let closed = read_pr(&state, &inbox, read_of_case("closed without a merge")).unwrap();
    assert!(!closed.work.contains(&drop_ref()), "{:?}", closed.work);

    started(&mut state);
    for case in ["closed without a merge", "merged"] {
        let patch = read_pr(&state, &inbox, read_of_case(case)).unwrap();
        assert!(patch.work.contains(&drop_ref()), "{case}: {:?}", patch.work);
    }
    let mut keeping = inbox.clone();
    keeping.insert(
        id("1793534400600-settings-keep"),
        serde_json::from_value(json!({
            "kind": "settings", "keepWorktrees": true, "at": NOW, "doneAt": NOW, "note": null
        }))
        .unwrap(),
    );
    let patch = read_pr(&state, &keeping, read_of_case("merged")).unwrap();
    assert!(patch.work.contains(&drop_ref()), "kept: {:?}", patch.work);
}

/// Task 9 fix round 1: a taken-over item's merge goes through the merge's follow-up (Task 18),
/// not the review item's end: its clean up deletes the PR ref too, with "Keep worktrees after
/// merge" on or off.
#[test]
fn a_taken_over_items_merge_clean_up_drops_its_pr_ref() {
    let (mut state, inbox) = reviews_batch();
    started(&mut state);
    review_mut(&mut state).taken_over = Some(crate::domain::review_items::TakeOver {
        at: now(),
        head: HEAD.to_owned(),
        pushed: false,
        before_push: None,
        issue_step: crate::domain::review_items::IssueStep::NotRun,
        issue: None,
        worker_waits: false,
    });
    let mut keeping = inbox.clone();
    keeping.insert(
        id("1793534400600-settings-keep"),
        serde_json::from_value(json!({
            "kind": "settings", "keepWorktrees": true, "at": NOW, "doneAt": NOW, "note": null
        }))
        .unwrap(),
    );
    let at = now();
    let ctx = WorkContext {
        wake: Wake { now: &at },
        clones: &[],
        write_guard: false,
        ports: &crate::domain::dispatch::PortFacts::default(),
        windows: None,
        workspace: None,
        machines: &[],
        failed_clones: &[],
        idle_sessions: &[],
    };
    for docs in [&inbox, &keeping] {
        let mut item = state.items[&item_id(REVIEW)].clone();
        let work = super::super::after_merge_clean_up(
            (&state, docs),
            &item_id(REVIEW),
            &mut item,
            None,
            &ctx,
        );
        assert!(work.contains(&drop_ref()), "{work:?}");
    }
}
