//! The card catch-up (issue #44): the board move an Item missed, made at a later board read.
//!
//! The claim moves an Item's card to the in-progress word and the PR's open moves it to the
//! review word, each only when the Setup has Board words at that moment. An Item claimed before
//! the Setup had them, or whose move did not land, had its card left behind. At each board read
//! (the Board commit and each poll's change, and a read the Board words' change asks,
//! [`words_changed`]) the rules compare each such Item's Jarvis state with its row's Status
//! ([`missed`]) and hand out the move it missed (`Work::CatchUpCard`), whose outcome writes one
//! line ([`line`]): "card moved to In Progress: missed at the claim".
//!
//! The rule and its bounds, so it never fights a person who moved the card by hand:
//! - only an Item Jarvis claimed (a claim line that is not the claim card's ask: another person's
//!   issue whose claim card the user did not answer Yes moves nothing) and works on (a Worker or
//!   a PR; an Item a new batch has not started is claimed again at its start), that is not ended,
//!   chained, an umbrella (its own moves, issue #42) or a cherry-pick, with its claim not in
//!   flight, and whose row names no open blocker (the On Hold step's);
//! - only a row whose Status the read gave (a list reads none), never off the hold word or from
//!   the done word;
//! - only forward, Todo (any other word) → in progress → in review: the review word while the
//!   Item follows a PR, the in-progress word while its issue leaves work unfinished (issue #42:
//!   its PR is only `Part of` it) or it has no PR;
//! - once per Item per Status: not after a move to that word landed (the claim's, the PR's or
//!   an earlier catch-up's; a card a person moved back stays where they put it), nor after an
//!   earlier catch-up to it was tried (moved, held by the write guard while it is on, or not
//!   moved). New Board words are a new Status, so their move is tried once again.
//!
//! Under the write guard the move is held and its line is a "would …" line; once the guard
//! lifts, a held move is due again. The claim that cannot move a card says why
//! ([`NO_BOARD_WORDS`], or the move's own refusal line).

use serde::{Deserialize, Serialize};

use super::board::{Row, StatusWords};
use super::claim;
use super::flow_step::FlowStep;
use super::guard;
use super::hold::HoldOutcome;
use super::item::{Class, Item};
use super::pr_merge;
use super::repo_setup::ResolvedSetup;

/// The line of a claim whose Setup has no Board words: no card moves.
pub(crate) const NO_BOARD_WORDS: &str = "card not moved: the Setup has no Board words";

/// The move an Item missed: the claim's (to the in-progress word) or the PR's (to the review
/// word).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Missed {
    /// The claim's move to the in-progress word.
    Claim,
    /// The PR's move to the review word.
    Pr,
}

impl Missed {
    /// The Status word this move goes to under `words`.
    #[must_use]
    pub(crate) fn status(self, words: &StatusWords) -> &str {
        match self {
            Self::Claim => &words.in_progress,
            Self::Pr => &words.in_review,
        }
    }

    /// Where the move was missed, as its line says it.
    fn at(self) -> &'static str {
        match self {
            Self::Claim => "the claim",
            Self::Pr => "the PR",
        }
    }

    /// How far along Todo → in progress → in review this move takes a card.
    fn rank(self) -> u8 {
        match self {
            Self::Claim => 1,
            Self::Pr => 2,
        }
    }
}

/// The line of a catch-up that landed: "card moved to <status>: missed at the claim".
#[must_use]
pub(crate) fn moved(status: &str, missed: Missed) -> String {
    format!("card moved to {status}: missed at {}", missed.at())
}

/// The line of a catch-up the write guard held: "would move card to <status>: missed at …".
#[must_use]
pub(crate) fn would_move(status: &str, missed: Missed) -> String {
    format!("would move card to {status}: missed at {}", missed.at())
}

/// The line of a catch-up that did not move the card: "card not moved to <status>: <why>
/// (missed at …)".
#[must_use]
pub(crate) fn not_moved(status: &str, missed: Missed, why: &str) -> String {
    format!(
        "card not moved to {status}: {why} (missed at {})",
        missed.at()
    )
}

/// The line a catch-up to `status` that came to `outcome` writes.
#[must_use]
pub(crate) fn line(status: &str, missed: Missed, outcome: &HoldOutcome) -> String {
    match outcome {
        HoldOutcome::Moved => moved(status, missed),
        HoldOutcome::Guarded => would_move(status, missed),
        HoldOutcome::NoSuchStatus => not_moved(status, missed, "the board has no such Status"),
        HoldOutcome::NotLinked => not_moved(status, missed, "the card is not linked"),
        HoldOutcome::Paused => not_moved(status, missed, "the workspace is paused"),
        HoldOutcome::Refused(reason) => not_moved(status, missed, reason),
    }
}

/// Whether `line` is a catch-up's line to `status`, whatever came of it.
fn is_catch_up_to(line: &str, status: &str) -> bool {
    [Missed::Claim, Missed::Pr].into_iter().any(|missed| {
        line == moved(status, missed)
            || line == would_move(status, missed)
            || line.starts_with(&format!("card not moved to {status}: "))
    })
}

/// Whether a catch-up of `item` to `status` was tried already, or a move to it landed (the
/// claim's, the PR's): once per Item per Status. A "would …" line counts only while the guard
/// is on (`guarded`).
fn tried(item: &Item, status: &str, guarded: bool) -> bool {
    pr_merge::move_landed(item, status, None, guarded)
        || item
            .lines_since(None)
            .any(|line| is_catch_up_to(line, status) && guard::holds(line, guarded))
}

/// Whether `item` is one whose card a catch-up may move, whatever its row says: an issue Item
/// Jarvis claimed and works on (a Worker or a PR: an Item a new batch has not started yet is
/// claimed again at its first start), not ended, chained, an umbrella or a cherry-pick, with no
/// claim in flight.
#[must_use]
pub(crate) fn may_catch_up(item: &Item) -> bool {
    item.issue_key().is_some()
        && (item.worker.is_some() || item.pr.is_some())
        && !matches!(
            item.class,
            Class::Done | Class::Skipped | Class::Chained | Class::Umbrella | Class::CherryPick
        )
        && item.cherry_pick_of.is_none()
        && item.step != Some(FlowStep::Claim)
        && claim::ran_to_the_move(item)
}

/// The move `item` missed, as its board `row` reads under the Setup's `words` (see the module
/// head); none when its card is where Jarvis would have put it, or the rule leaves it.
#[must_use]
pub(crate) fn missed(item: &Item, row: &Row, words: &StatusWords, guarded: bool) -> Option<Missed> {
    if !may_catch_up(item) || !row.blockers.is_empty() {
        return None;
    }
    let status = row.fields.status.as_deref()?;
    if status == words.hold || status == words.done {
        return None;
    }
    let wanted = if item.pr.is_some() && item.unfinished.is_none() {
        Missed::Pr
    } else {
        Missed::Claim
    };
    let at = [Missed::Pr, Missed::Claim]
        .into_iter()
        .find(|missed| missed.status(words) == status)
        .map_or(0, Missed::rank);
    let to = wanted.status(words);
    (at < wanted.rank() && !tried(item, to, guarded)).then_some(wanted)
}

/// Whether a Setup's change from `before` to `after` gives its cards a new place to catch up
/// to: Board words where there were none, or a new in-progress or review word.
#[must_use]
pub(crate) fn words_changed(before: &ResolvedSetup, after: &ResolvedSetup) -> bool {
    if !after.moves_cards() {
        return false;
    }
    if !before.moves_cards() {
        return true;
    }
    let (was, now) = (before.status_words(), after.status_words());
    was.in_progress != now.in_progress || was.in_review != now.in_review
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::board::BoardFields;
    use crate::domain::carry::examples::item;
    use crate::domain::examples::{agents_rows, at, setup_with};
    use crate::domain::{IssueKey, ItemId, RepoName};

    fn row(status: Option<&str>) -> Row {
        let repo = RepoName::new("acme/demo").unwrap();
        Row {
            id: ItemId::of_issue(&repo, 16),
            key: Some(IssueKey { repo, number: 16 }),
            n: 16,
            class: Class::Todo,
            why: None,
            unblocks: None,
            fields: BoardFields {
                status: status.map(str::to_owned),
                ..BoardFields::default()
            },
            pr: None,
            prs: Vec::new(),
            title: "Issue 16".to_owned(),
            updated_at: None,
            brief: String::new(),
            assignees: Vec::new(),
            others: Vec::new(),
            parent: None,
            blockers: Vec::new(),
            labels: Vec::new(),
            unfinished: None,
            review: None,
        }
    }

    /// acme/demo#16, claimed with no Board words, its Worker on it.
    fn claimed_item() -> Item {
        let mut item = item("acme/demo", 16, "todo");
        item.worker = Some(
            serde_json::from_value(serde_json::json!({"state": "working", "port": null})).unwrap(),
        );
        item.add_line(
            &at("2026-11-01T11:48:00.000Z"),
            claim::assigned("acme-demo"),
        );
        item.add_line(&at("2026-11-01T11:48:00.000Z"), NO_BOARD_WORDS.to_owned());
        item
    }

    fn words() -> StatusWords {
        setup_with(agents_rows()).status_words()
    }

    #[test]
    fn a_claimed_item_at_todo_missed_the_claims_move() {
        assert_eq!(
            missed(&claimed_item(), &row(Some("Todo")), &words(), false),
            Some(Missed::Claim)
        );
        assert_eq!(
            missed(&claimed_item(), &row(Some("In Progress")), &words(), false),
            None
        );
    }

    #[test]
    fn an_item_with_a_pr_goes_to_review_not_to_progress() {
        let mut item = claimed_item();
        item.pr = Some(crate::domain::item::Pr::opened(40));
        for status in ["Todo", "In Progress"] {
            assert_eq!(
                missed(&item, &row(Some(status)), &words(), false),
                Some(Missed::Pr),
                "{status}"
            );
        }
        // Issue #42: unfinished work keeps it at In Progress, never back from In Review.
        item.unfinished = Some(crate::domain::epic::Unfinished {
            open_sub_issues: 1,
            sub_issues: 2,
            open_tasks: 0,
            open_blockers: 0,
        });
        assert_eq!(
            missed(&item, &row(Some("Todo")), &words(), false),
            Some(Missed::Claim)
        );
        assert_eq!(
            missed(&item, &row(Some("In Progress")), &words(), false),
            None
        );
        assert_eq!(
            missed(&item, &row(Some("In Review")), &words(), false),
            None
        );
    }

    #[test]
    fn never_off_the_hold_word_from_done_or_with_no_status() {
        for status in [Some("On Hold"), Some("Done"), None] {
            assert_eq!(
                missed(&claimed_item(), &row(status), &words(), false),
                None,
                "{status:?}"
            );
        }
    }

    #[test]
    fn an_item_not_claimed_asked_first_or_not_at_work_moves_nothing() {
        let mut unclaimed = claimed_item();
        unclaimed.history = item("acme/demo", 16, "todo").history;
        assert_eq!(
            missed(&unclaimed, &row(Some("Todo")), &words(), false),
            None
        );
        let mut idle = claimed_item();
        idle.worker = None;
        assert_eq!(missed(&idle, &row(Some("Todo")), &words(), false), None);
        let mut asked = unclaimed;
        asked.add_line(
            &at("2026-11-01T11:48:00.000Z"),
            claim::asks_first("acme-demo", &["ann".to_owned()]),
        );
        assert_eq!(missed(&asked, &row(Some("Todo")), &words(), false), None);
    }

    /// Once per Item per Status: a move a person undid, and a catch-up tried, stay.
    #[test]
    fn once_per_item_per_status() {
        let now = at("2026-11-01T12:09:00.000Z");
        let mut moved_back = claimed_item();
        moved_back.add_line(&now, pr_merge::moved_to("In Progress"));
        assert_eq!(
            missed(&moved_back, &row(Some("Todo")), &words(), false),
            None
        );

        let mut tried_once = claimed_item();
        tried_once.add_line(
            &now,
            line(
                "In Progress",
                Missed::Claim,
                &HoldOutcome::Refused("no card for #16".to_owned()),
            ),
        );
        assert_eq!(
            missed(&tried_once, &row(Some("Todo")), &words(), false),
            None
        );

        // A held move is due again once the guard lifts.
        let mut held = claimed_item();
        held.add_line(
            &now,
            line("In Progress", Missed::Claim, &HoldOutcome::Guarded),
        );
        assert_eq!(missed(&held, &row(Some("Todo")), &words(), true), None);
        assert_eq!(
            missed(&held, &row(Some("Todo")), &words(), false),
            Some(Missed::Claim)
        );
    }

    #[test]
    fn the_lines_name_the_catch_up() {
        assert_eq!(
            line("In Progress", Missed::Claim, &HoldOutcome::Moved),
            "card moved to In Progress: missed at the claim"
        );
        assert_eq!(
            line("In Review", Missed::Pr, &HoldOutcome::Guarded),
            "would move card to In Review: missed at the PR"
        );
        assert_eq!(
            line("In Progress", Missed::Claim, &HoldOutcome::NoSuchStatus),
            "card not moved to In Progress: the board has no such Status (missed at the claim)"
        );
    }

    #[test]
    fn new_board_words_are_a_change_to_catch_up_to() {
        let none = setup_with(serde_json::json!({}));
        let board = setup_with(agents_rows());
        assert!(words_changed(&none, &board));
        assert!(!words_changed(&board, &board));
        assert!(!words_changed(&board, &none));
        let renamed = setup_with(serde_json::json!({
            "board": {"words": {"done": "Done", "progress": "Doing", "review": "In Review",
                "hold": "On Hold"}, "fields": []}
        }));
        assert!(words_changed(&board, &renamed));
    }
}
