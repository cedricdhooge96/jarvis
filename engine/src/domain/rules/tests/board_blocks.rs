//! Issue #30: a block the board makes says what ends it, and a `retry` of it reads the board
//! again for that Item and says what the read found.

use super::*;
use crate::domain::rules::in_context_guarded;

const IN_REVIEW: &str = "In Review without an open PR that closes it";
const ENDS: &str = "waits for a PR that closes #12, a close of #12, or a move to In Progress";

/// The board's row of acme/demo#12, In Review with no open PR that closes it.
fn in_review_row() -> Row {
    let mut row = row("acme/demo", 12);
    row.class = Class::Blocked;
    row.why = Some(IN_REVIEW.to_owned());
    row.unblocks = Some(ENDS.to_owned());
    row
}

/// A Run on the board of acme/demo#15 (`todo`) and acme/demo#12 (In Review, no closing PR).
fn in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    on_board(vec![row("acme/demo", 15), in_review_row()])
}

/// The patch a `retry` of acme-demo-12 is taken with.
fn retried(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    guarded: bool,
) -> (InboxId, Patch) {
    let (doc_id, retry) = command("retry", Some("acme-demo-12"));
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), retry.clone());
    let taking = in_context_guarded(&now(), &[], guarded, |ctx| {
        take(state, &inbox, &doc_id, &retry, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => (doc_id, patch),
        other => panic!("{other:?}"),
    }
}

fn read_again() -> Work {
    Work::ClassifyAgain {
        item: item_id("acme-demo-12"),
        key: issue_key("acme/demo", 12),
    }
}

/// The block's `next` says what ends it, after the why.
#[test]
fn the_board_block_says_what_ends_it() {
    let (state, _) = in_review();

    let next = state.items[&item_id("acme-demo-12")].next.clone().unwrap();

    assert!(next.starts_with(&format!("{IN_REVIEW} · {ENDS}")), "{next}");
}

/// `retry` reads the Item's issue again, with no note, and says so.
#[test]
fn retry_of_a_board_block_reads_the_board_again() {
    let (state, inbox) = in_review();

    let (doc_id, patch) = retried(&state, &inbox, false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, vec![read_again()]);
    let item = &patch.state.unwrap().items[&item_id("acme-demo-12")];
    assert_eq!(
        item.history.values().next_back().map(String::as_str),
        Some("retried from the HUD: reads the board again")
    );
}

/// The read is a read: under the write guard it goes as without it.
#[test]
fn retry_of_a_board_block_reads_under_the_write_guard_too() {
    let (state, inbox) = in_review();

    let (_, patch) = retried(&state, &inbox, true);

    assert_eq!(patch.work, vec![read_again()]);
}

/// The read that comes back still blocked says so, with why.
#[test]
fn the_read_again_says_the_item_is_still_blocked() {
    let (state, inbox) = in_review();
    let (_, patch) = retried(&state, &inbox, false);
    let state = patch.state.unwrap();

    let next = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 15), in_review_row()]),
    )
    .state
    .unwrap();

    let item = &next.items[&item_id("acme-demo-12")];
    assert_eq!(
        item.history.values().next_back().map(String::as_str),
        Some("the board read again: still blocked: In Review without an open PR that closes it")
    );
}

/// The read that comes back `todo` (its card moved to In Progress) says so, once.
#[test]
fn the_read_again_says_what_the_item_is_now() {
    let (state, inbox) = in_review();
    let (_, patch) = retried(&state, &inbox, false);
    let state = patch.state.unwrap();

    let once = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 15), row("acme/demo", 12)]),
    )
    .state
    .unwrap();
    let twice = changed(
        &once,
        &inbox,
        change(vec![row("acme/demo", 15), row("acme/demo", 12)]),
    )
    .state
    .unwrap();

    let lines: Vec<&str> = twice.items[&item_id("acme-demo-12")]
        .history
        .values()
        .map(String::as_str)
        .filter(|line| line.starts_with("the board read again"))
        .collect();
    assert_eq!(lines, ["the board read again: todo now"]);
}
