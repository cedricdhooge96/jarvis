//! Review desk Task 11: the Review card. An item Start opened at its head, with a quick read of
//! that head, asks one card at a read of its PR; an answer sends through the review write (a
//! read first, then the send at the head that read found); a moved head closes the card unless
//! a deep review's draft holds it; a change request waits for the author's new request; a send
//! that was not sent asks the card again with the user's text.

use super::*;

use crate::domain::item::Item;
use crate::domain::pr_facts::examples::read_of_edited_case;
use crate::domain::pr_facts::{PrRead, fetched_at};
use crate::domain::quick_read::{QuickRead, failed_read};
use crate::domain::review_card::{
    ANSWERED_ALREADY, APPROVE_AT_OLD_HEAD, UnsentReview, answer_refusal, card_id, open_card,
    waits_for,
};
use crate::domain::review_items::{
    DeepReview, DeepState, RequestedReview, ReviewDraft, ReviewStart, SentVerdict,
};
use crate::domain::review_write::{PendingSend, ReviewEvent, SendError, SendOutcome, SendPhase};

const REVIEW: &str = "acme-api-482";
/// The head of the shared case "ready to merge", which every read below is made of.
const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";
/// A later push.
const NEWER: &str = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706";
const BODY: &str = "The export drops the last row.";
/// A commit older than [`HEAD`].
const OLDER: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c";
/// Clocks after [`NOW`], so a card asked again is a new ask, as in a real engine.
const LATER: &str = "2026-11-01T12:05:00.000Z";
const LATEST: &str = "2026-11-01T12:06:00.000Z";

fn at(text: &str) -> Timestamp {
    Timestamp::new(text).unwrap()
}

fn card() -> QuestionId {
    card_id(&item_id(REVIEW), HEAD)
}

/// A quick read of `head` proposing `proposed`.
fn read_at(head: &str, proposed: ReviewEvent) -> QuickRead {
    QuickRead {
        head: head.to_owned(),
        summary: "It retries a failed upload.".to_owned(),
        risk: crate::domain::quick_read::ReadRisk::Low,
        proposed: Some(proposed),
        draft: Some("Looks right.".to_owned()),
        by_rule: false,
        over_cap: false,
        error: None,
        at: now(),
    }
}

/// An open Reviews batch `b1` holding a teammate's PR #482 at [`HEAD`], its change facts read
/// there; Start opened it there when `started`, and its quick read is `read`.
fn reviewed(started: bool, read: Option<QuickRead>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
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
    let review = item.requested_review.as_mut().unwrap();
    review.author = "teammate-a".to_owned();
    review.author_is_bot = false;
    review.head = HEAD.to_owned();
    let changes = review.changes.as_mut().unwrap();
    changes.head = HEAD.to_owned();
    changes.bot_commits_only = false;
    review.read = read;
    review.started = started.then(|| ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid("b1-1"),
        at: Timestamp::new("2026-11-01T11:00:00.000Z").unwrap(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    state.items.insert(item_id(REVIEW), item);
    (state, inbox)
}

/// [`reviewed`], started, with a low-risk read of [`HEAD`] proposing an approval.
fn read_and_opened() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    reviewed(true, Some(read_at(HEAD, ReviewEvent::Approve)))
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

/// A read of #482 at `head`, fetched now, with the user's own review `mine` (state, commit).
fn read_at_head(head: &str, mine: Option<(&str, &str)>) -> PrRead {
    read_fetched(head, mine, &now())
}

/// [`read_at_head`] fetched at `fetched`: the engine takes a read newer than the last one only.
fn read_fetched(head: &str, mine: Option<(&str, &str)>, fetched: &Timestamp) -> PrRead {
    let read = read_of_edited_case("ready to merge", |pr| {
        pr["headRefOid"] = json!(head);
        if let Some((state, commit)) = mine {
            pr["latestReviews"]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "state": state, "submittedAt": "2026-11-01T11:30:00.000Z",
                    "author": {"login": "dev-a", "__typename": "User", "id": "U_dev_a"},
                    "commit": {"oid": commit},
                }));
        }
    });
    fetched_at(read, fetched.clone())
}

/// What one read `read` of #482 commits; a read that changes nothing is an empty patch.
fn read_pr(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, read: PrRead) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap_or_default()
}

/// [`read_pr`] at the clock `at`.
fn read_pr_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    read: PrRead,
    at: &Timestamp,
) -> Patch {
    let outcome = WorkOutcome::PrRead {
        item: item_id(REVIEW),
        number: 482,
        read: Ok(read),
    };
    in_context(at, &[], |ctx| {
        apply(state, inbox, &result(START, outcome), ctx)
    })
    .unwrap_or_default()
}

/// The state with its card asked by a read at [`HEAD`].
fn carded() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    carded_from(read_and_opened())
}

/// `(state, inbox)` with its card asked by a read at [`HEAD`].
fn carded_from(
    (state, inbox): (HudState, BTreeMap<InboxId, InboxDoc>),
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let patch = read_pr(&state, &inbox, read_at_head(HEAD, None));
    assert_eq!(patch.asked, [card()]);
    (patch.state.unwrap(), inbox)
}

/// The doc `doc` (id `doc_id`) taken at the clock `at`.
fn taken_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (doc_id, doc): (&InboxId, &InboxDoc),
    at: &Timestamp,
) -> Patch {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    match in_context(at, &[], |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    }) {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

/// The `reviewAnswer` doc `answer` to the card `qid` of `state`, with `body`.
fn review_answer(
    state: &HudState,
    qid: &QuestionId,
    answer: &str,
    body: Option<&str>,
) -> (InboxId, InboxDoc) {
    let asked = &state.questions[qid];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "reviewAnswer", "question": qid.as_str(), "questionAskedAt": asked.asked_at(),
        "answer": answer, "body": body, "threads": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400300-reviewAnswer-n"), doc)
}

/// `answer` (with `body`) to the open card taken: its patch, and the inbox with it.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    answer: &str,
    body: Option<&str>,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = review_answer(state, &card(), answer, body);
    let patch = taken_patch(state, inbox, &doc_id, &doc);
    let mut after = inbox.clone();
    after.insert(doc_id, doc);
    after.extend(patch.inbox.clone());
    (patch, after)
}

fn review_sent(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    event: ReviewEvent,
    outcome: Result<SendOutcome, SendError>,
) -> Patch {
    let outcome = WorkOutcome::ReviewSent {
        item: item_id(REVIEW),
        commit: HEAD.to_owned(),
        event,
        result: outcome,
    };
    apply_at(state, inbox, &result(START, outcome)).unwrap()
}

fn submits(work: &[Work]) -> Vec<(String, ReviewEvent)> {
    work.iter()
        .filter_map(|work| match work {
            Work::SubmitReview { commit, event, .. } => Some((commit.clone(), *event)),
            _ => None,
        })
        .collect()
}

fn reads_its_pr(work: &[Work]) -> bool {
    work.iter()
        .any(|work| matches!(work, Work::ReadPr { item, .. } if item.as_str() == REVIEW))
}

fn review_cards(state: &HudState) -> Vec<&QuestionId> {
    state
        .questions
        .iter()
        .filter(|(id, question)| crate::domain::review_card::is_card(id, question))
        .map(|(id, _)| id)
        .collect()
}

/// Whether `work` writes on GitHub.
fn writes_on_github(work: &Work) -> bool {
    matches!(
        work,
        Work::SubmitReview { .. }
            | Work::Push { .. }
            | Work::OpenPr { .. }
            | Work::EditPr { .. }
            | Work::StartCi { .. }
            | Work::Reply { .. }
            | Work::DeleteBranch { .. }
            | Work::CreateIssue { .. }
            | Work::CreateTakeOverIssue { .. }
    )
}

/// `event` answered on the card (with [`BODY`]), read, and sent at [`HEAD`]: the state after.
fn sent(event: &str, sent: ReviewEvent) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    sent_from(carded(), event, sent)
}

/// [`sent`] from the carded `(state, inbox)`.
fn sent_from(
    (state, inbox): (HudState, BTreeMap<InboxId, InboxDoc>),
    event: &str,
    sent: ReviewEvent,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (patch, inbox) = answered(&state, &inbox, event, Some(BODY));
    let read = read_pr(&patch.state.unwrap(), &inbox, read_at_head(HEAD, None));
    assert_eq!(submits(&read.work), [(HEAD.to_owned(), sent)]);
    let done = review_sent(
        &read.state.unwrap(),
        &inbox,
        sent,
        Ok(SendOutcome::Sent {
            commit: HEAD.to_owned(),
            at: Some(Timestamp::new("2026-11-01T11:59:00.000Z").unwrap()),
            left_at: now(),
        }),
    );
    (done.state.unwrap(), inbox)
}

/// The item's head moved to [`NEWER`], as the search's refresh writes it.
fn pushed(state: &mut HudState) {
    review_mut(state).head = NEWER.to_owned();
}

/// Start opened the item again at its head, in its request round, with a read of that head.
fn started_again(state: &mut HudState) {
    let review = review_mut(state);
    let head = review.head.clone();
    review.started = Some(ReviewStart {
        head: head.clone(),
        request: review.request,
        card: qid("b1-2"),
        at: now(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    review.changes.as_mut().unwrap().head = head.clone();
    review.read = Some(read_at(&head, ReviewEvent::Comment));
}

/// An item Start opened, with a read of its head, asks one Review card at a read of its PR,
/// with the read and its proposal; a second read asks none.
#[test]
fn a_read_review_item_asks_one_review_card() {
    let (state, inbox) = read_and_opened();

    let patch = read_pr(&state, &inbox, read_at_head(HEAD, None));

    assert_eq!(patch.asked, [card()]);
    let next = patch.state.unwrap();
    let Question::Review { proposed, head, .. } = &next.questions[&card()] else {
        panic!("{:?}", next.questions[&card()]);
    };
    assert_eq!(head, HEAD);
    assert_eq!(
        *proposed,
        Some(crate::domain::review_card::ReviewAnswer::Send(
            ReviewEvent::Approve
        ))
    );
    let again = read_pr(&next, &inbox, read_at_head(HEAD, None));
    assert!(again.asked.is_empty(), "{:?}", again.asked);
}

/// The quick read that lands reads the PR, whose read asks the card.
#[test]
fn a_landed_quick_read_reads_the_pr_for_its_card() {
    let (state, inbox) = reviewed(true, None);
    let landed = WorkOutcome::QuickRead {
        item: item_id(REVIEW),
        head: HEAD.to_owned(),
        outcome: Ok(read_at(HEAD, ReviewEvent::Approve)),
    };

    let patch = apply_at(&state, &inbox, &result(START, landed)).unwrap();

    assert!(reads_its_pr(&patch.work), "{:?}", patch.work);
}

/// Before Start: no card, whatever the read.
#[test]
fn an_unstarted_item_asks_no_card() {
    let (state, inbox) = reviewed(false, Some(read_at(HEAD, ReviewEvent::Approve)));

    let patch = read_pr(&state, &inbox, read_at_head(HEAD, None));

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let left = patch.state.unwrap_or(state);
    assert!(review_cards(&left).is_empty(), "{:?}", review_cards(&left));
}

/// A failed quick read still asks the card, which proposes nothing.
#[test]
fn a_failed_read_still_asks_a_card() {
    let (state, inbox) = reviewed(true, Some(failed_read(HEAD, "the call timed out", &now())));

    let patch = read_pr(&state, &inbox, read_at_head(HEAD, None));

    assert_eq!(patch.asked, [card()]);
    let next = patch.state.unwrap();
    assert!(matches!(
        &next.questions[&card()],
        Question::Review { proposed: None, .. }
    ));
}

/// Approve sends nothing from the answer: it reads the PR, and the review goes at the head that
/// read found.
#[test]
fn approve_reads_the_pr_then_sends_at_the_read_head() {
    let (state, inbox) = carded();

    let (patch, inbox) = answered(&state, &inbox, "approve", None);

    assert!(submits(&patch.work).is_empty(), "{:?}", patch.work);
    assert!(reads_its_pr(&patch.work), "{:?}", patch.work);
    let read = read_pr(&patch.state.unwrap(), &inbox, read_at_head(HEAD, None));
    assert_eq!(
        submits(&read.work),
        [(HEAD.to_owned(), ReviewEvent::Approve)]
    );
}

/// A push closes the open card; the item waits for the next start card.
#[test]
fn a_moved_head_closes_the_open_card() {
    let (mut state, inbox) = carded();
    pushed(&mut state);

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    let next = patch.state.unwrap();
    assert!(review_cards(&next).is_empty(), "{:?}", review_cards(&next));
    assert!(
        crate::domain::review_start::rows(&next, &now())
            .iter()
            .any(|row| row.item.as_str() == REVIEW)
    );
}

/// A deep review whose draft is of `head`.
fn deep_at(head: &str) -> DeepReview {
    DeepReview {
        head: head.to_owned(),
        state: DeepState::Ready,
        draft: Some(ReviewDraft {
            summary: "One finding.".to_owned(),
            threads: Vec::new(),
            proposed: ReviewEvent::Comment,
            findings: None,
            reviewers: None,
            checks: None,
        }),
        qa: None,
        worktree: "gh-482-deep".to_owned(),
        diff_lines: None,
        machine: None,
    }
}

/// A deep review's draft keeps its card after a push: the draft is marked stale, and it can
/// still be sent.
#[test]
fn a_moved_head_keeps_the_card_of_an_item_with_a_draft() {
    let (mut state, inbox) = carded();
    review_mut(&mut state).deep = Some(deep_at(HEAD));
    pushed(&mut state);

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(review_cards(&next), [&card()]);
    assert!(crate::domain::deep_review::stale(
        &next.items[&item_id(REVIEW)]
    ));
    let (answer, inbox) = answered(&next, &inbox, "comment", Some(BODY));
    let read = read_pr(&answer.state.unwrap(), &inbox, read_at_head(NEWER, None));
    assert_eq!(
        submits(&read.work),
        [(HEAD.to_owned(), ReviewEvent::Comment)]
    );
}

/// After Request changes the item waits on its author, and no card comes at the next read.
#[test]
fn after_request_changes_the_item_waits_for_the_author() {
    let (state, inbox) = sent("requestChanges", ReviewEvent::RequestChanges);

    assert_eq!(
        waits_for(&state.items[&item_id(REVIEW)]),
        Some("teammate-a")
    );
    let read = read_pr(&state, &inbox, read_at_head(HEAD, None));
    assert!(read.asked.is_empty(), "{:?}", read.asked);
}

/// The author's new request after a change request: a new round, whose Start asks a new card at
/// the next read, and the item waits on the author no more.
#[test]
fn a_new_request_after_changes_asks_a_new_card_at_the_next_start() {
    let (mut state, inbox) = sent("requestChanges", ReviewEvent::RequestChanges);
    review_mut(&mut state).request = 1;
    assert!(
        crate::domain::review_start::rows(&state, &now())
            .iter()
            .any(|row| row.item.as_str() == REVIEW)
    );
    started_again(&mut state);

    let patch = read_pr(&state, &inbox, read_at_head(HEAD, None));

    assert_eq!(patch.asked, [card()]);
    assert_eq!(
        waits_for(&patch.state.unwrap().items[&item_id(REVIEW)]),
        None
    );
}

/// A push alone after a change request is no new request: no row, no card.
#[test]
fn a_new_head_alone_after_changes_asks_no_card() {
    let (mut state, inbox) = sent("requestChanges", ReviewEvent::RequestChanges);
    pushed(&mut state);

    let patch = read_pr(&state, &inbox, read_at_head(NEWER, None));

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert!(
        !crate::domain::review_start::rows(&state, &now())
            .iter()
            .any(|row| row.item.as_str() == REVIEW)
    );
}

/// After a Comment the item has no card at its head; a push is a row of the next start card,
/// whose Start and read ask a card at the new head.
#[test]
fn after_a_comment_a_new_head_asks_at_the_next_start() {
    let (state, inbox) = sent("comment", ReviewEvent::Comment);
    let same = read_pr(&state, &inbox, read_at_head(HEAD, None));
    assert!(same.asked.is_empty(), "{:?}", same.asked);
    let mut state = same.state.unwrap_or(state);
    pushed(&mut state);
    assert!(
        crate::domain::review_start::rows(&state, &now())
            .iter()
            .any(|row| row.item.as_str() == REVIEW)
    );
    started_again(&mut state);

    let patch = read_pr(&state, &inbox, read_at_head(NEWER, None));

    assert_eq!(patch.asked, [card_id(&item_id(REVIEW), NEWER)]);
}

/// Skip ends the item skipped, sends no review and writes nothing on GitHub.
#[test]
fn skip_ends_a_review_item_with_no_write() {
    let (mut state, inbox) = carded();
    review_mut(&mut state).unsent = Some(lost_send(SendPhase::Confirmed));
    let (doc_id, doc) = command("skip", Some(REVIEW));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(REVIEW)].class, Class::Skipped);
    assert!(submits(&patch.work).is_empty(), "{:?}", patch.work);
    assert!(!patch.work.iter().any(writes_on_github), "{:?}", patch.work);
    assert_eq!(review_of(&next).unsent, None, "the end clears the text");
}

/// A skipped item stays skipped while the search lists its PR: a new read of it asks nothing.
#[test]
fn a_skipped_review_item_stays_skipped_while_the_search_lists_it() {
    let (state, inbox) = carded();
    let (doc_id, doc) = command("skip", Some(REVIEW));
    let skipped = taken_patch(&state, &inbox, &doc_id, &doc).state.unwrap();
    let mut row = super::review_start::review_row("acme/api", 482);
    if let Some(hit) = row.review.as_mut() {
        hit.head = HEAD.to_owned();
    }

    let patch = changed(&skipped, &inbox, change(vec![row]));

    let next = patch.state.unwrap_or(skipped);
    assert_eq!(next.items[&item_id(REVIEW)].class, Class::Skipped);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert!(
        crate::domain::review_start::rows(&next, &now()).is_empty(),
        "no start row"
    );
}

/// A send of [`BODY`] in `phase`.
fn lost_send(phase: SendPhase) -> PendingSend {
    PendingSend {
        head: HEAD.to_owned(),
        event: ReviewEvent::RequestChanges,
        body: BODY.to_owned(),
        threads: Vec::new(),
        phase,
        lane: false,
        automatic: false,
        draft: false,
        guarded: false,
        sending_at: Some(Timestamp::new("2026-11-01T10:00:00.000Z").unwrap()),
        left_at: (phase == SendPhase::Lost)
            .then(|| Timestamp::new("2026-11-01T10:00:00.000Z").unwrap()),
        lost_at: (phase == SendPhase::Lost)
            .then(|| Timestamp::new("2026-11-01T10:00:00.000Z").unwrap()),
    }
}

/// The card's text, as a new card starts from it.
fn unsent_on(state: &HudState) -> Option<UnsentReview> {
    let Question::Review { unsent, .. } = &state.questions[&card()] else {
        panic!("{:?}", state.questions[&card()]);
    };
    unsent.clone()
}

fn the_text() -> UnsentReview {
    UnsentReview {
        event: ReviewEvent::RequestChanges,
        body: BODY.to_owned(),
        threads: Vec::new(),
    }
}

/// A card answered, its send in flight in `phase`.
fn answered_with(phase: SendPhase) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, "requestChanges", Some(BODY));
    let mut state = patch.state.unwrap();
    review_mut(&mut state).pending_send = Some(lost_send(phase));
    (state, inbox)
}

/// A lost send that GitHub holds no review of asks the card again, with the user's text.
#[test]
fn a_lost_send_not_found_asks_the_card_again_with_its_text() {
    let (state, inbox) = answered_with(SendPhase::Lost);

    let patch = read_pr(&state, &inbox, read_at_head(HEAD, None));

    assert_eq!(patch.asked, [card()]);
    assert_eq!(unsent_on(&patch.state.unwrap()), Some(the_text()));
}

/// A send GitHub refused reads the PR, and that read asks the card again with the text.
#[test]
fn a_refused_send_asks_the_card_again_with_its_text() {
    let (state, inbox) = answered_with(SendPhase::Sending);
    let refused = review_sent(
        &state,
        &inbox,
        ReviewEvent::RequestChanges,
        Err(SendError::Refused("Line could not be resolved".to_owned())),
    );
    assert!(reads_its_pr(&refused.work), "{:?}", refused.work);

    let patch = read_pr(&refused.state.unwrap(), &inbox, read_at_head(HEAD, None));

    assert_eq!(patch.asked, [card()]);
    assert_eq!(unsent_on(&patch.state.unwrap()), Some(the_text()));
}

/// A send the write guard held asks the card again (F15), with the text, and sends nothing.
#[test]
fn a_send_the_guard_held_asks_the_card_again() {
    let (state, inbox) = answered_with(SendPhase::Sending);
    let held = review_sent(
        &state,
        &inbox,
        ReviewEvent::RequestChanges,
        Ok(SendOutcome::Guarded),
    );
    assert!(reads_its_pr(&held.work), "{:?}", held.work);

    let patch = read_pr(&held.state.unwrap(), &inbox, read_at_head(HEAD, None));

    assert_eq!(patch.asked, [card()]);
    assert!(submits(&patch.work).is_empty(), "{:?}", patch.work);
    assert_eq!(unsent_on(&patch.state.unwrap()), Some(the_text()));
}

/// The card asked again later (the same id, a new `askedAt`) is open: a new answer to it, under
/// its own doc id, is no second answer. It is taken: the text that was not sent is cleared and a
/// new send is asked.
#[test]
fn a_card_asked_again_later_takes_a_new_answer() {
    let (state, inbox) = answered_with(SendPhase::Lost);
    let again = read_pr_at(&state, &inbox, read_at_head(HEAD, None), &at(LATER));
    assert_eq!(again.asked, [card()]);
    let again = again.state.unwrap();
    assert!(
        open_card(&again, &inbox, &item_id(REVIEW)).is_some(),
        "the card asked again is open"
    );
    let asked = &again.questions[&card()];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "reviewAnswer", "question": card().as_str(), "questionAskedAt": asked.asked_at(),
        "answer": "comment", "body": "Only a note now.", "threads": [], "at": LATEST,
        "doneAt": null, "note": null
    }))
    .unwrap();
    let doc_id = id("1793534400400-reviewAnswer-m");
    assert_eq!(answer_refusal(&again, &inbox, &doc_id, &doc), None);

    let patch = taken_at(&again, &inbox, (&doc_id, &doc), &at(LATEST));

    assert_eq!(
        serde_json::to_value(&patch.inbox[&doc_id]).unwrap()["note"],
        json!(null),
        "taken, not {ANSWERED_ALREADY:?}"
    );
    let next = patch.state.unwrap();
    assert_eq!(review_of(&next).unsent, None);
    assert_eq!(
        review_of(&next)
            .pending_send
            .as_ref()
            .map(|send| send.event),
        Some(ReviewEvent::Comment)
    );
    assert!(reads_its_pr(&patch.work), "{:?}", patch.work);
}

/// A failed read keeps an item a start-card row, but not once the user answered the round: a
/// Start of that row (on a start card asked before the answer) asks no second card of it.
#[test]
fn a_start_again_on_an_answered_round_asks_no_card() {
    let (state, inbox) = reviewed(true, Some(failed_read(HEAD, "the call timed out", &now())));
    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let state = settled.state.unwrap();
    let start_card = settled
        .asked
        .iter()
        .find(|qid| matches!(state.questions[*qid], Question::Start { .. }))
        .cloned()
        .expect("the failed read's row asks a start card");
    let (state, inbox) = sent_from(carded_from((state, inbox)), "comment", ReviewEvent::Comment);
    let (_, doc) = answer_to(&state, &start_card, "Start");
    let doc_id = id("1793534400500-answer-s");

    let started = taken_patch(&state, &inbox, &doc_id, &doc);
    let state = started.state.unwrap_or(state);
    let mut inbox = inbox;
    inbox.insert(doc_id, doc);
    inbox.extend(started.inbox);
    // A Start of a failed read retries the read: its landing is where a card would come.
    let landed = WorkOutcome::QuickRead {
        item: item_id(REVIEW),
        head: HEAD.to_owned(),
        outcome: Ok(read_at(HEAD, ReviewEvent::Approve)),
    };
    let state = apply_at(&state, &inbox, &result(START, landed))
        .and_then(|patch| patch.state)
        .unwrap_or(state);
    let read = read_pr_at(
        &state,
        &inbox,
        read_fetched(HEAD, None, &at(LATER)),
        &at(LATER),
    );

    assert!(read.asked.is_empty(), "{:?}", read.asked);
    assert!(
        !crate::domain::review_start::rows(&state, &now())
            .iter()
            .any(|row| row.item.as_str() == REVIEW),
        "an answered round is no row"
    );
}

/// The user's review on GitHub while the card is open answers the round: the card goes, so
/// answering it cannot send a second review.
#[test]
fn a_review_on_github_closes_the_open_card() {
    let (state, inbox) = carded();

    let patch = read_pr(
        &state,
        &inbox,
        read_at_head(HEAD, Some(("COMMENTED", HEAD))),
    );

    let next = patch.state.unwrap();
    assert!(review_cards(&next).is_empty(), "{:?}", review_cards(&next));
}

/// A send not sent because the head moved asks no card at once: no Start opened the new head.
/// The item is a row of the next start card, and its card after that Start starts from the
/// text.
#[test]
fn a_send_not_sent_for_a_moved_head_comes_back_on_the_next_starts_card() {
    let (state, inbox) = carded();
    let (patch, inbox) = answered(&state, &inbox, "requestChanges", Some(BODY));
    let mut state = patch.state.unwrap();
    pushed(&mut state);

    let moved = read_pr(&state, &inbox, read_at_head(NEWER, None));

    assert!(moved.asked.is_empty(), "{:?}", moved.asked);
    assert!(submits(&moved.work).is_empty(), "{:?}", moved.work);
    let mut state = moved.state.unwrap();
    assert_eq!(
        review_of(&state).unsent.as_ref().map(UnsentReview::from),
        Some(the_text())
    );
    assert!(
        crate::domain::review_start::rows(&state, &now())
            .iter()
            .any(|row| row.item.as_str() == REVIEW)
    );
    started_again(&mut state);
    let newer = card_id(&item_id(REVIEW), NEWER);
    let asked = read_pr(&state, &inbox, read_at_head(NEWER, None));
    assert_eq!(asked.asked, std::slice::from_ref(&newer));
    let Question::Review { unsent, .. } = &asked.state.unwrap().questions[&newer] else {
        panic!("a review card");
    };
    assert_eq!(unsent.clone(), Some(the_text()));
}

/// A stale draft's card answered after a new Start sends at its own commit, and leaves the new
/// round unanswered: that round's own card is still to come.
#[test]
fn a_stale_cards_answer_leaves_the_new_round_unanswered() {
    let (mut state, inbox) = carded();
    review_mut(&mut state).deep = Some(deep_at(HEAD));
    pushed(&mut state);
    started_again(&mut state);

    let (patch, _) = answered(&state, &inbox, "comment", Some(BODY));

    let next = patch.state.unwrap();
    let review = review_of(&next);
    assert!(!review.started.as_ref().unwrap().answered);
    assert_eq!(
        review.pending_send.as_ref().map(|send| send.head.as_str()),
        Some(HEAD)
    );
}

/// An Approve on a card of an older head is refused by name: the review write approves only at
/// the head it reads, so it would never go.
#[test]
fn an_approve_on_a_stale_card_is_refused() {
    let (mut state, inbox) = carded();
    review_mut(&mut state).deep = Some(deep_at(HEAD));
    pushed(&mut state);
    let (doc_id, doc) = review_answer(&state, &card(), "approve", None);

    assert_eq!(
        answer_refusal(&state, &inbox, &doc_id, &doc).as_deref(),
        Some(APPROVE_AT_OLD_HEAD)
    );
}

/// A draft of another older commit than the card's holds no card: a push closes it.
#[test]
fn a_draft_of_another_head_holds_no_card() {
    let (mut state, inbox) = carded();
    review_mut(&mut state).deep = Some(deep_at(OLDER));
    pushed(&mut state);

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

    let next = patch.state.unwrap();
    assert!(review_cards(&next).is_empty(), "{:?}", review_cards(&next));
}

/// A change request of an earlier round waits for no one once Start opened the new request's
/// round, also while that round's quick read runs.
#[test]
fn a_change_request_of_an_earlier_round_waits_for_no_one_after_a_new_start() {
    let (mut state, _) = sent("requestChanges", ReviewEvent::RequestChanges);
    review_mut(&mut state).request = 1;
    started_again(&mut state);
    review_mut(&mut state).read = None;

    assert_eq!(waits_for(&state.items[&item_id(REVIEW)]), None);
}

/// A review the user sent on GitHub itself answers the round: no card comes.
#[test]
fn a_review_on_github_answers_the_round() {
    let (state, inbox) = read_and_opened();

    let patch = read_pr(
        &state,
        &inbox,
        read_at_head(HEAD, Some(("COMMENTED", HEAD))),
    );

    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let verdict = review_of(&patch.state.unwrap()).verdict.clone();
    assert!(matches!(
        verdict,
        Some(SentVerdict {
            on_github: true,
            ..
        })
    ));
}
