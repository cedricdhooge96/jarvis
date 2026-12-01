//! Issue #37: an Item another person's open issue blocks is read for the user's part, a part
//! found asks the split card once, and its Yes makes the sub-issue (the parent then reads as an
//! umbrella).

use super::*;
use crate::domain::github::{Opened, WriteOutcome};
use crate::domain::rules::in_context_guarded;
use crate::domain::split::{self, SplitOrder, SplitStep, SplitWrites, YourPart};

const BLOCKED_BY: &str = "blocked by acme/api#3 (reviewer-a)";

/// The board's row of acme/demo#12, blocked by acme/api#3 that reviewer-a has.
fn blocked_row() -> Row {
    let mut row = row("acme/demo", 12);
    row.class = Class::Blocked;
    row.why = Some(BLOCKED_BY.to_owned());
    row.unblocks = Some("waits for acme/api#3 to close".to_owned());
    row
}

/// A Run on the board of acme/demo#15 (`todo`) and acme/demo#12 (blocked by another person).
fn blocked() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    on_board(vec![row("acme/demo", 15), blocked_row()])
}

fn read_part() -> Work {
    Work::ReadYourPart {
        item: item_id("acme-demo-12"),
        key: issue_key("acme/demo", 12),
    }
}

fn reads(patch: &Patch) -> Vec<&Work> {
    patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::ReadYourPart { .. }))
        .collect()
}

fn part() -> YourPart {
    YourPart {
        lines: vec!["use a read-only key for the frame".to_owned()],
        quote: "- use a read-only key for the frame - acme-demo".to_owned(),
        source: "a comment by @bob".to_owned(),
    }
}

fn part_read(part: Result<Option<YourPart>, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::YourPartRead {
            item: item_id("acme-demo-12"),
            part,
        },
    )
}

const CARD: &str = "split-acme-demo-12-1";

/// The Run with the split card of acme-demo-12 asked.
fn asked() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = blocked();
    let patch = apply_at(&state, &inbox, &part_read(Ok(Some(part())))).unwrap();
    (patch.state.unwrap(), inbox)
}

fn lines(state: &HudState, item: &str) -> Vec<String> {
    state.items[&item_id(item)]
        .history
        .values()
        .cloned()
        .collect()
}

#[test]
fn the_board_commit_reads_the_part_of_an_item_another_persons_issue_blocks() {
    let (state, inbox) = begin(&HudState::default(), START);

    let patch = apply_at(
        &state,
        &inbox,
        &result(START, board(vec![row("acme/demo", 15), blocked_row()])),
    )
    .unwrap();

    assert_eq!(reads(&patch), [&read_part()]);
}

#[test]
fn a_change_of_the_blocked_item_reads_its_part_again_and_another_change_does_not() {
    let (state, inbox) = blocked();
    let mut named = change(vec![row("acme/demo", 15), blocked_row()]);
    named.changed = BTreeSet::from([item_id("acme-demo-12")]);
    let mut other = change(vec![row("acme/demo", 15), blocked_row()]);
    other.changed = BTreeSet::from([item_id("acme-demo-15")]);

    assert_eq!(reads(&changed(&state, &inbox, named)), [&read_part()]);
    assert_eq!(reads(&changed(&state, &inbox, other)), Vec::<&Work>::new());
}

#[test]
fn a_part_found_asks_the_split_card_and_the_item_stays_blocked() {
    let (state, inbox) = blocked();
    let before = state.items[&item_id("acme-demo-12")].next.clone();

    let patch = apply_at(&state, &inbox, &part_read(Ok(Some(part())))).unwrap();

    assert_eq!(patch.asked, [qid(CARD)]);
    let next = patch.state.unwrap();
    let asked = &next.questions[&qid(CARD)];
    assert!(split::is_card(&qid(CARD), asked));
    assert_eq!(
        split::proposal_of(asked).unwrap().title,
        "Use a read-only key for the frame"
    );
    let item = &next.items[&item_id("acme-demo-12")];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next, before, "the block's why and what ends it stay");
    assert_eq!(
        lines(&next, "acme-demo-12").last().map(String::as_str),
        Some("asked to split your part into a sub-issue: Use a read-only key for the frame")
    );
}

#[test]
fn no_part_or_a_failed_read_asks_nothing() {
    let (state, inbox) = blocked();

    assert_eq!(apply_at(&state, &inbox, &part_read(Ok(None))), None);
    assert_eq!(
        apply_at(&state, &inbox, &part_read(Err("rate limited".to_owned()))),
        None
    );
}

#[test]
fn the_card_is_asked_once_and_its_item_is_not_read_again() {
    let (state, inbox) = asked();

    assert_eq!(apply_at(&state, &inbox, &part_read(Ok(Some(part())))), None);
    let mut named = change(vec![row("acme/demo", 15), blocked_row()]);
    named.changed = BTreeSet::from([item_id("acme-demo-12")]);
    assert_eq!(reads(&changed(&state, &inbox, named)), Vec::<&Work>::new());
}

#[test]
fn a_part_of_an_item_no_longer_blocked_asks_nothing() {
    let (state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 12)]);

    assert_eq!(apply_at(&state, &inbox, &part_read(Ok(Some(part())))), None);
}

fn order(title: &str, body: &str) -> Work {
    Work::Split(SplitOrder {
        item: item_id("acme-demo-12"),
        parent: issue_key("acme/demo", 12),
        title: title.to_owned(),
        body: body.to_owned(),
    })
}

#[test]
fn the_yes_sends_the_split_with_the_proposed_title_and_body() {
    let (state, inbox) = asked();
    let proposal = split::proposal_of(&state.questions[&qid(CARD)]).unwrap();
    let (doc_id, doc) = answer_to(&state, &qid(CARD), split::YES);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, [order(&proposal.title, &proposal.body)]);
    assert_eq!(
        lines(&patch.state.unwrap(), "acme-demo-12")
            .last()
            .map(String::as_str),
        Some("splits your part into a sub-issue: Use a read-only key for the frame")
    );
}

#[test]
fn the_yes_under_the_write_guard_sends_the_split_whose_writes_the_client_holds() {
    let (state, inbox) = asked();
    let (doc_id, doc) = answer_to(&state, &qid(CARD), split::YES);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());

    let taking = in_context_guarded(&now(), &[], true, |ctx| {
        take(&state, &inbox, &doc_id, &doc, ctx, BoardCommit::Landed)
    });

    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert!(matches!(patch.work.as_slice(), [Work::Split(_)]));
}

#[test]
fn the_users_own_text_is_the_sub_issues_title() {
    let (state, inbox) = asked();
    let proposal = split::proposal_of(&state.questions[&qid(CARD)]).unwrap();
    let (doc_id, doc) = answer_to(&state, &qid(CARD), "Read-only key for the frame");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(
        patch.work,
        [order("Read-only key for the frame", &proposal.body)]
    );
}

#[test]
fn the_no_leaves_the_item_waiting_for_its_blocker() {
    let (state, inbox) = asked();
    let (doc_id, doc) = answer_to(&state, &qid(CARD), split::NO);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id("acme-demo-12")].class, Class::Blocked);
    assert_eq!(
        lines(&next, "acme-demo-12").last().map(String::as_str),
        Some("your part stays in #12: it waits for the blocker")
    );
}

fn split_landed(steps: Vec<SplitStep>) -> WorkResult {
    result(
        START,
        WorkOutcome::Split {
            order: SplitOrder {
                item: item_id("acme-demo-12"),
                parent: issue_key("acme/demo", 12),
                title: "Read-only key".to_owned(),
                body: "Part of #12".to_owned(),
            },
            writes: SplitWrites { steps },
        },
    )
}

#[test]
fn a_split_that_landed_writes_its_lines_and_reads_the_parent_again() {
    let (state, inbox) = asked();

    let patch = apply_at(
        &state,
        &inbox,
        &split_landed(vec![
            SplitStep::Opened(Ok(Opened::Sent {
                id: "I_13".to_owned(),
                number: 13,
            })),
            SplitStep::Linked(Ok(WriteOutcome::Sent)),
            SplitStep::NotSent(split::NO_CARD.to_owned()),
        ]),
    )
    .unwrap();

    assert_eq!(
        patch.work,
        [Work::ClassifyAgain {
            item: item_id("acme-demo-12"),
            key: issue_key("acme/demo", 12),
        }]
    );
    let next = patch.state.unwrap();
    let lines = lines(&next, "acme-demo-12");
    assert_eq!(
        lines[lines.len() - 3..],
        [
            "opened #13 for your part, assigned to you: Read-only key".to_owned(),
            "linked #13 as a sub-issue of #12".to_owned(),
            split::NO_CARD.to_owned(),
        ]
    );
}

#[test]
fn a_split_the_write_guard_held_writes_would_lines_and_reads_nothing() {
    let (state, inbox) = asked();

    let patch = apply_at(
        &state,
        &inbox,
        &split_landed(vec![
            SplitStep::Opened(Ok(Opened::Guarded)),
            SplitStep::Linked(Ok(WriteOutcome::Guarded)),
        ]),
    )
    .unwrap();

    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    let lines = lines(&next, "acme-demo-12");
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "would open your part as a sub-issue of #12, assigned to you: Read-only key".to_owned(),
            "would link the sub-issue to #12".to_owned(),
        ]
    );
}
