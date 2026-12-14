//! Review desk Task 19a: the review round (design §5.13, §8 item 2). A round runs from a start
//! card's Start until no review item of that Start waits on the user; the Reviews batch's report
//! counts the newest round only, with the review outcomes, and an ended review item moves to the
//! archive alone while its batch stays open.

use super::*;

use crate::domain::Item;
use crate::domain::archive;
use crate::domain::batch_report::{self, ReportOutcome};
use crate::domain::review_items::{IssueStep, ReviewStart, SentVerdict, TakeOver};
use crate::domain::review_round::{review_round_of, waits_on_you};
use crate::domain::review_write::ReviewEvent;

const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";
/// The first Start.
const FIRST: &str = "2026-11-01T11:00:00.000Z";
/// A later Start.
const SECOND: &str = "2026-11-01T11:30:00.000Z";

/// An open Reviews batch `b1` with no Item.
fn reviews() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state.items.clear();
    state.questions.clear();
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.source = crate::domain::Source::Reviews {};
    batch.state = BatchState::Open;
    (state, inbox)
}

/// A teammate's PR #`n` of acme/api, read at [`HEAD`], started by card `card` at `at`.
fn review(n: u32, card: &str, at: &str) -> Item {
    let mut item: Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.n = crate::domain::item::ItemNumber::Int(n);
    item.batch = Some(first_batch());
    item.pr.as_mut().unwrap().number = n;
    let review = item.requested_review.as_mut().unwrap();
    review.author = "teammate-a".to_owned();
    review.author_is_bot = false;
    review.changes.as_mut().unwrap().bot_commits_only = false;
    review.read.as_mut().unwrap().by_rule = false;
    review.started = Some(ReviewStart {
        head: HEAD.to_owned(),
        request: 0,
        card: qid(card),
        at: Timestamp::new(at).unwrap(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    item
}

fn key(n: u32) -> ItemId {
    item_id(&format!("acme-api-{n}"))
}

/// `item` answered with `event` at [`HEAD`].
fn answered_with(mut item: Item, event: ReviewEvent) -> Item {
    let review = item.requested_review.as_mut().unwrap();
    review.verdict = Some(SentVerdict {
        event,
        commit: HEAD.to_owned(),
        at: None,
        on_github: false,
    });
    review.started.as_mut().unwrap().answered = true;
    item
}

fn taken_over(mut item: Item) -> Item {
    item.requested_review.as_mut().unwrap().taken_over = Some(TakeOver {
        at: Timestamp::new(FIRST).unwrap(),
        head: HEAD.to_owned(),
        pushed: false,
        before_push: None,
        issue_step: IssueStep::NotRun,
        issue: None,
        worker_waits: false,
    });
    item
}

fn with(items: Vec<(u32, Item)>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = reviews();
    for (n, item) in items {
        state.items.insert(key(n), item);
    }
    (state, inbox)
}

fn round_report(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> batch_report::BatchReport {
    batch_report::reports(state, inbox)
        .remove(&first_batch())
        .expect("the round ended, so the batch has its report")
}

#[test]
fn a_review_round_ends_when_nothing_waits_on_you() {
    let (mut state, inbox) = with(vec![
        (
            1,
            answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve),
        ),
        (2, review(2, "b1-1", FIRST)),
    ]);
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert!(!round.ended, "#2's verdict is still the user's");
    assert!(batch_report::reports(&state, &inbox).is_empty());

    state.items.insert(
        key(2),
        answered_with(review(2, "b1-1", FIRST), ReviewEvent::Comment),
    );
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert!(round.ended);
    assert_eq!(round.items, [key(1), key(2)]);
    assert!(batch_report::reports(&state, &inbox).contains_key(&first_batch()));
}

#[test]
fn an_open_question_of_an_item_holds_the_round() {
    let (mut state, inbox) = with(vec![(
        1,
        taken_over(answered_with(
            review(1, "b1-1", FIRST),
            ReviewEvent::Approve,
        )),
    )]);
    state.questions.insert(
        qid("acme-api-1-merge-1"),
        serde_json::from_value(json!({
            "kind": "choice", "item": "acme-api-1", "question": "MERGE?", "evidence": "",
            "options": ["Merge now", "Wait"], "draft": null, "askedAt": NOW
        }))
        .unwrap(),
    );
    assert!(waits_on_you(&state, &inbox, &key(1), &state.items[&key(1)]));
    assert!(
        !review_round_of(&state, &inbox, &first_batch())
            .unwrap()
            .ended
    );
}

#[test]
fn an_item_waiting_on_its_author_does_not_hold_the_round() {
    let mut draft = review(2, "b1-1", FIRST);
    draft.requested_review.as_mut().unwrap().draft = true;
    let (state, inbox) = with(vec![
        (
            1,
            answered_with(review(1, "b1-1", FIRST), ReviewEvent::RequestChanges),
        ),
        (2, draft),
        // A taken-over PR's Worker runs: it waits on Jarvis, not on the user.
        (3, taken_over(review(3, "b1-1", FIRST))),
    ]);
    for n in [1, 2, 3] {
        assert!(
            !waits_on_you(&state, &inbox, &key(n), &state.items[&key(n)]),
            "#{n}"
        );
    }
    assert!(
        review_round_of(&state, &inbox, &first_batch())
            .unwrap()
            .ended
    );
}

#[test]
fn the_round_counts_only_its_start() {
    let (state, inbox) = with(vec![
        (1, review(1, "b1-1", FIRST)),
        (
            2,
            answered_with(review(2, "b1-2", SECOND), ReviewEvent::Approve),
        ),
        (
            3,
            answered_with(review(3, "b1-2", SECOND), ReviewEvent::Approve),
        ),
    ]);
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert_eq!(round.card, qid("b1-2"));
    assert_eq!(round.started_at, Timestamp::new(SECOND).unwrap());
    assert_eq!(round.items, [key(2), key(3)]);
    assert!(
        round.ended,
        "#1 of the first Start does not hold the newest round"
    );
    let report = round_report(&state, &inbox);
    assert_eq!(report.items.len(), 2);
    assert_eq!(report.round.unwrap().approved, 2);
}

#[test]
fn the_report_counts_the_new_outcomes() {
    let (state, inbox) = with(vec![
        (
            1,
            answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve),
        ),
        (
            2,
            answered_with(review(2, "b1-1", FIRST), ReviewEvent::RequestChanges),
        ),
        (
            3,
            answered_with(review(3, "b1-1", FIRST), ReviewEvent::Comment),
        ),
    ]);
    let report = round_report(&state, &inbox);
    let outcomes: Vec<ReportOutcome> = report.items.iter().map(|row| row.outcome).collect();
    assert_eq!(
        outcomes,
        [
            ReportOutcome::Approved,
            ReportOutcome::ChangesAsked,
            ReportOutcome::Commented
        ]
    );
    let round = report.round.unwrap();
    assert_eq!(
        (round.approved, round.changes_asked, round.commented),
        (1, 1, 1)
    );
    assert_eq!(round.line, "1 approved, 1 changes asked, 1 commented");
}

#[test]
fn the_report_counts_it_taken_over() {
    let mut merged = taken_over(review(1, "b1-1", FIRST));
    merged.class = Class::Done;
    let (state, inbox) = with(vec![(1, merged), (2, taken_over(review(2, "b1-1", FIRST)))]);
    let report = round_report(&state, &inbox);
    let rows: Vec<(ReportOutcome, Option<&str>)> = report
        .items
        .iter()
        .map(|row| (row.outcome, row.reason.as_deref()))
        .collect();
    assert_eq!(
        rows,
        [
            (ReportOutcome::TakenOver, Some("merged")),
            (ReportOutcome::TakenOver, None)
        ]
    );
    let round = report.round.unwrap();
    assert_eq!((round.taken_over, round.approved), (2, 0));
    assert_eq!(round.line, "2 taken over");
}

#[test]
fn the_report_counts_kept_and_by_rule_reads() {
    let mut kept = answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve);
    kept.requested_review
        .as_mut()
        .unwrap()
        .started
        .as_mut()
        .unwrap()
        .kept = true;
    let mut by_rule = answered_with(review(2, "b1-1", FIRST), ReviewEvent::Approve);
    by_rule
        .requested_review
        .as_mut()
        .unwrap()
        .started
        .as_mut()
        .unwrap()
        .by_rule = true;
    let (state, inbox) = with(vec![
        (1, kept),
        (2, by_rule),
        (
            3,
            answered_with(review(3, "b1-1", FIRST), ReviewEvent::Approve),
        ),
    ]);
    let round = round_report(&state, &inbox).round.unwrap();
    assert_eq!((round.kept, round.by_rule), (1, 1));
}

#[test]
fn the_report_counts_bot_prs_merged_by_the_merge_step() {
    let bot = |n: u32, by_the_step: bool| {
        let mut item = answered_with(review(n, "b1-1", FIRST), ReviewEvent::Approve);
        item.class = Class::Done;
        let review = item.requested_review.as_mut().unwrap();
        review.author = "dependabot[bot]".to_owned();
        review.author_is_bot = true;
        review.merged_by_merge_step = by_the_step;
        item
    };
    let mut teammate = answered_with(review(3, "b1-1", FIRST), ReviewEvent::Approve);
    teammate.class = Class::Done;
    teammate
        .requested_review
        .as_mut()
        .unwrap()
        .merged_by_merge_step = true;
    let (state, inbox) = with(vec![(1, bot(1, true)), (2, bot(2, false)), (3, teammate)]);
    let round = round_report(&state, &inbox).round.unwrap();
    assert_eq!(round.bot_merged, 1);
    assert_eq!(
        round.line,
        "3 approved, 1 bot PR merged by its repository's Merge step"
    );
}

#[test]
fn a_merge_by_the_merge_step_is_kept_on_the_review_item() {
    let mut item = answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve);
    item.pr.as_mut().unwrap().head = Some(HEAD[..12].to_owned());
    let (state, inbox) = with(vec![(1, item)]);
    let tried = WorkOutcome::MergeTried {
        item: key(1),
        number: 1,
        head: HEAD.to_owned(),
        outcome: Some(crate::domain::pr_merge::MergeOutcome::Merged),
    };
    let patch = apply_at(&state, &inbox, &result(START, tried)).unwrap();
    let next = patch.state.unwrap();
    assert!(
        next.items[&key(1)]
            .requested_review
            .as_ref()
            .unwrap()
            .merged_by_merge_step
    );
}

#[test]
fn an_item_belongs_to_the_round_of_its_start() {
    let (mut state, inbox) = with(vec![
        (
            1,
            answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve),
        ),
        (2, review(2, "b1-2", SECOND)),
    ]);
    // #1 had no new card since its first Start: it stays in that round.
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert_eq!(round.items, [key(2)]);
    // A new Start of #1 moves it to that Start's round.
    state.items.insert(key(1), review(1, "b1-2", SECOND));
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert_eq!(round.items, [key(1), key(2)]);
}

#[test]
fn a_row_that_leaves_the_lane_after_approve_n_stays_in_its_round() {
    // Approved through APPROVE n, then a push took the row out of the lane: the round it was
    // started in still counts it, and its later card holds that round.
    let mut item = answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve);
    let review_of = item.requested_review.as_mut().unwrap();
    review_of.head = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706".to_owned();
    let (state, inbox) = with(vec![(1, item), (2, review(2, "b1-1", FIRST))]);
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert_eq!(round.card, qid("b1-1"));
    assert_eq!(round.items, [key(1), key(2)]);
}

/// A merged item of the batch's newest round: the round's report is derived from the items in
/// the state, so its counts would shrink, or the round fall back to an older one, if the
/// archive took it before a newer Start.
fn merged_in(card: &str, at: &str) -> Item {
    let mut ended = answered_with(review(1, card, at), ReviewEvent::Approve);
    ended.class = Class::Done;
    ended.requested_review.as_mut().unwrap().pr_ended = true;
    ended
}

#[test]
fn the_newest_rounds_items_stay_until_a_newer_start() {
    let (state, inbox) = with(vec![(1, merged_in("b1-1", FIRST))]);
    let late = Timestamp::new("2027-06-01T00:00:00.000Z").unwrap();
    assert!(archive::due(&state, &inbox, &late).is_empty());

    let (state, inbox) = with(vec![
        (1, merged_in("b1-1", FIRST)),
        (2, review(2, "b1-2", SECOND)),
    ]);
    assert_eq!(archive::due(&state, &inbox, &late).items, [key(1)]);
}

#[test]
fn an_ended_review_item_is_archived_after_30_days() {
    // #2's newer Start ends #1's round, so #1 may go.
    let (state, inbox) = with(vec![
        (1, merged_in("b1-1", FIRST)),
        (2, review(2, "b1-2", SECOND)),
    ]);
    let newest = *state.items[&key(1)].history.keys().next_back().unwrap();
    let at = |days: u64| {
        Timestamp::from_epoch_millis(i64::try_from(newest + days * 24 * 60 * 60 * 1000).unwrap())
    };
    assert!(archive::due(&state, &inbox, &at(29)).is_empty());
    let due = archive::due(&state, &inbox, &at(30));
    assert_eq!(due.items, [key(1)]);
    assert!(due.batches.is_empty(), "the Reviews batch stays open");

    let entries = archive::entries(&state, &inbox, &due);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].batch.is_none(), "it moves alone");
    let mut next = state.clone();
    let _ = archive::take_out(&mut next, &inbox, &due);
    assert!(!next.items.contains_key(&key(1)));
    assert!(next.items.contains_key(&key(2)));
    assert_eq!(
        next.workspace.batches[&first_batch()].state,
        BatchState::Open
    );
}

#[test]
fn an_open_review_item_is_never_archived() {
    let (state, inbox) = with(vec![(
        1,
        answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve),
    )]);
    let late = Timestamp::new("2027-06-01T00:00:00.000Z").unwrap();
    assert!(archive::due(&state, &inbox, &late).is_empty());
}

/// Design §8 item 2: the cost of the round's counts on 1 000 review items. A measure, not a
/// gate: it prints the time.
#[test]
fn the_round_counts_on_a_thousand_review_items() {
    let (mut state, inbox) = reviews();
    for n in 1..=1000 {
        let item = if n % 3 == 0 {
            review(n, "b1-1", FIRST)
        } else {
            answered_with(review(n, "b1-1", FIRST), ReviewEvent::Approve)
        };
        state.items.insert(key(n), item);
    }
    let at = std::time::Instant::now();
    let facts = crate::store::BatchFacts::of(&state, &inbox);
    eprintln!(
        "a snapshot's batch facts with an open round of 1 000 review items: {:?}",
        at.elapsed()
    );
    assert_eq!(facts.rounds[&first_batch()].items.len(), 1000);

    // Ended, so the report is built too.
    for item in state.items.values_mut() {
        let review = item.requested_review.as_mut().unwrap();
        if !review.started.as_ref().unwrap().answered {
            *item = answered_with(item.clone(), ReviewEvent::Comment);
        }
    }
    let at = std::time::Instant::now();
    let facts = crate::store::BatchFacts::of(&state, &inbox);
    eprintln!(
        "a snapshot's batch facts with an ended round of 1 000 review items: {:?} ({} rows)",
        at.elapsed(),
        facts.reports[&first_batch()].items.len()
    );
}

/// Fix round 1: a skip (or "Leave it blocked") ends the item while its PR still asks for the
/// review. Archived, the next search would make the PR a new item and ask again.
#[test]
fn a_skipped_review_item_whose_pr_is_open_is_never_archived() {
    let mut skipped = review(1, "b1-1", FIRST);
    skipped.class = Class::Skipped;
    let (state, inbox) = with(vec![(1, skipped)]);
    let late = Timestamp::new("2027-06-01T00:00:00.000Z").unwrap();
    assert!(archive::due(&state, &inbox, &late).is_empty());
}

/// What one read `read` of PR #`n` commits.
fn read_pr(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    n: u32,
    read: crate::domain::pr_facts::PrRead,
) -> Option<Patch> {
    let outcome = WorkOutcome::PrRead {
        item: key(n),
        number: n,
        read: Ok(read),
    };
    apply_at(state, inbox, &result(START, outcome))
}

/// Fix round 1: the read that ends a review item keeps that its PR ended.
#[test]
fn a_read_that_ends_a_review_item_keeps_that_its_pr_ended() {
    let (state, inbox) = with(vec![(1, review(1, "b1-1", FIRST))]);
    let next = read_pr(&state, &inbox, 1, crate::domain::pr_facts::PrRead::Closed)
        .unwrap()
        .state
        .unwrap();
    let ended = &next.items[&key(1)];
    assert_eq!(ended.class, Class::Skipped);
    assert!(ended.requested_review.as_ref().unwrap().pr_ended);
}

/// Fix round 2: a PR closed and opened again is not ended: an open read clears the fact.
#[test]
fn an_open_read_clears_that_the_pr_ended() {
    let mut reopened = review(482, "b1-1", FIRST);
    reopened.requested_review.as_mut().unwrap().pr_ended = true;
    let (state, inbox) = with(vec![(482, reopened)]);
    let open = crate::domain::pr_facts::fetched_at(
        crate::domain::pr_facts::examples::read_of_edited_case("ready to merge", |pr| {
            pr["headRefOid"] = json!(HEAD);
        }),
        now(),
    );
    let next = read_pr(&state, &inbox, 482, open).unwrap().state.unwrap();
    assert!(
        !next.items[&key(482)]
            .requested_review
            .as_ref()
            .unwrap()
            .pr_ended
    );
}

/// Fix round 2, fail-safe: no read follows a skipped item's PR, so its merge later leaves no
/// fact and the item stays. Only an ending read's fact moves it.
#[test]
fn a_skipped_item_whose_pr_merges_later_waits_for_a_read_of_the_end() {
    let mut skipped = review(1, "b1-1", FIRST);
    skipped.class = Class::Skipped;
    // A newer Start: the archive keeps the newest round's items.
    let (mut state, inbox) = with(vec![(1, skipped), (2, review(2, "b1-2", SECOND))]);
    let late = Timestamp::new("2027-06-01T00:00:00.000Z").unwrap();
    let merged = crate::domain::pr_facts::PrRead::Merged {
        merged_at: None,
        closes: Vec::new(),
    };
    assert!(
        read_pr(&state, &inbox, 1, merged).is_none(),
        "no read reaches a skipped item"
    );
    assert!(archive::due(&state, &inbox, &late).is_empty());
    state
        .items
        .get_mut(&key(1))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
        .pr_ended = true;
    assert_eq!(archive::due(&state, &inbox, &late).items, [key(1)]);
}

/// Fix round 1: the author pushed before the user's verdict. Start no longer covers the head,
/// so the user cannot act on that row until a new start card lists it: it does not hold the
/// round.
#[test]
fn a_push_before_the_verdict_does_not_hold_the_round() {
    let mut pushed = review(1, "b1-1", FIRST);
    pushed.requested_review.as_mut().unwrap().head =
        "9e8d7c6b5a49382716059f8e7d6c5b4a39281706".to_owned();
    let (state, inbox) = with(vec![(1, pushed)]);
    assert!(!waits_on_you(
        &state,
        &inbox,
        &key(1),
        &state.items[&key(1)]
    ));
    assert!(
        review_round_of(&state, &inbox, &first_batch())
            .unwrap()
            .ended
    );
}

/// Fix round 1: a row the search no longer lists does not hold the round by its verdict to
/// come: its PR may never be read again.
#[test]
fn an_unlisted_row_does_not_hold_the_round() {
    let mut unlisted = review(1, "b1-1", FIRST);
    let review_of = unlisted.requested_review.as_mut().unwrap();
    review_of.unlisted = true;
    review_of.read = None;
    let (state, inbox) = with(vec![(1, unlisted)]);
    assert!(
        review_round_of(&state, &inbox, &first_batch())
            .unwrap()
            .ended
    );
}

/// Fix round 1: a send in flight waits on GitHub, so the round ends; a send that failed asks
/// the Review card again with the user's text, so the round is open again.
#[test]
fn a_send_in_flight_ends_the_round_and_a_failed_one_opens_it_again() {
    let mut sending = review(1, "b1-1", FIRST);
    let review_of = sending.requested_review.as_mut().unwrap();
    review_of.started.as_mut().unwrap().answered = true;
    review_of.pending_send = Some(
        serde_json::from_value(
            json!({"head": HEAD, "event": "approve", "body": "", "phase": "sending"}),
        )
        .unwrap(),
    );
    let (mut state, inbox) = with(vec![(1, sending)]);
    assert!(
        review_round_of(&state, &inbox, &first_batch())
            .unwrap()
            .ended
    );

    let review_of = state
        .items
        .get_mut(&key(1))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap();
    review_of.unsent = review_of.pending_send.take();
    assert!(
        !review_round_of(&state, &inbox, &first_batch())
            .unwrap()
            .ended
    );
}

/// Fix round 1: the round counts its ended items beside its items, so the HUD can draw "x/y"
/// (design §5.13).
#[test]
fn the_round_counts_its_ended_items() {
    let (state, inbox) = with(vec![
        (
            1,
            answered_with(review(1, "b1-1", FIRST), ReviewEvent::Approve),
        ),
        (2, review(2, "b1-1", FIRST)),
        (3, taken_over(review(3, "b1-1", FIRST))),
    ]);
    let round = review_round_of(&state, &inbox, &first_batch()).unwrap();
    assert_eq!((round.items.len(), round.ended_items), (3, 2));
}
