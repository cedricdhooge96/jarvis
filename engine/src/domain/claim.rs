//! The claim (spec §9.1, §10 rule 3): before an Item's first start Jarvis adds the user to its
//! issue's assignees and moves its card to the Setup's in-progress word, so the Worker's
//! prompt can say "Jarvis already assigned the issue to the administrator and moved its card".
//!
//! Pure: [`due`] says whether an Item still needs its claim in this Run, and the five claim
//! lines ([`assigned`], [`already_assigned`], [`would_assign`], [`could_not_assign`],
//! [`asks_first`]) are the claim's record in the Item's history. The dispatch hands a
//! `Work::Claim` out beside a first start; the poll's task assigns and moves (`work/poll.rs`,
//! [`assign_step`]), and `rules` writes what [`Assigned`] and the move came to. The claim never
//! removes an assignee, and no outcome of it blocks or delays the start. The card's lines are
//! `pr_merge`'s move lines; a Setup with no Board words moves none, and says so
//! (`card_catch_up::NO_BOARD_WORDS`). A move the claim missed catches up at a later board read
//! (issue #44, `card_catch_up`), for an Item whose claim [`ran_to_the_move`].
//!
//! Another person's issue (issue #12: its assignees do not hold the user) is neither assigned
//! nor moved: the claim asks first, the claim card ([`claim_card`], a `confirm`
//! `claim-<item>-<k>`). Its Yes sends the claim again with [`BesideOthers::Allowed`], which adds
//! the user beside them and moves the card; its No leaves the issue as it is
//! ([`left_as_they_are`]).

use serde::{Deserialize, Serialize};

use super::ids::{ItemId, QuestionId, Timestamp};
use super::item::Item;
use super::question::{Question, YesNo};

/// Whether a claim may add the user beside the people who have the issue (issue #12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BesideOthers {
    /// The dispatch's claim: another person's issue asks the claim card first.
    #[default]
    Ask,
    /// The user's Yes on the claim card: the user is added beside them.
    Allowed,
}

impl BesideOthers {
    /// Whether this is the dispatch's own claim (not written on the wire of a stored `Work`).
    #[must_use]
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes the field by reference"
    )]
    pub fn is_ask(&self) -> bool {
        *self == Self::Ask
    }
}

/// What the assign half of a claim does (issue #12, [`assign_step`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssignStep {
    /// The user has the issue already: nothing is sent.
    Already,
    /// Other people have it: nothing is sent, and the claim card asks first.
    AskFirst(Vec<String>),
    /// The user is added to its assignees.
    Add,
}

/// What the assign of `login` does on an issue `assignees` hold (issue #12): nothing when
/// `login` is among them; ask first when other people hold it and the user did not say Yes
/// on the claim card (`beside`); else add `login`. Never a removal.
#[must_use]
pub(crate) fn assign_step(assignees: &[String], login: &str, beside: BesideOthers) -> AssignStep {
    if assignees
        .iter()
        .any(|assignee| assignee.eq_ignore_ascii_case(login))
    {
        return AssignStep::Already;
    }
    if assignees.is_empty() || beside == BesideOthers::Allowed {
        AssignStep::Add
    } else {
        AssignStep::AskFirst(assignees.to_vec())
    }
}

/// The lead of [`assigned`].
const ASSIGNED: &str = "assigned ";
/// The lead of [`already_assigned`].
const ALREADY_ASSIGNED: &str = "already assigned to ";
/// The lead of [`would_assign`].
const WOULD_ASSIGN: &str = "would assign ";
/// The lead of [`could_not_assign`].
const COULD_NOT_ASSIGN: &str = "could not assign ";
/// The lead of [`asks_first`].
const ASKS_FIRST: &str = "asks before assigning ";

/// What the assign half of a claim came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Assigned {
    /// GitHub added the user to the issue's assignees.
    Done,
    /// The user was among the issue's assignees already: nothing was sent.
    Already,
    /// The write guard held the assign; nothing was sent.
    Guarded,
    /// The assign did not go through, for this reason (GitHub's words).
    Failed(String),
    /// Other people have the issue (these logins): nothing was sent, no card moved, and the
    /// claim card asks first (issue #12).
    AsksFirst(Vec<String>),
}

/// The people a claim card names (its question, [`claim_card`]); none for another card.
#[must_use]
pub(crate) fn card_others(card: &Question) -> Vec<String> {
    card.text()
        .split_once(" is assigned to ")
        .and_then(|(_, rest)| rest.rsplit_once(". Add "))
        .map(|(others, _)| others.split(", ").map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The line of a claim that asks first: "asks before assigning <login>: assigned to <logins>".
#[must_use]
pub(crate) fn asks_first(login: &str, others: &[String]) -> String {
    format!("{ASKS_FIRST}{login}: assigned to {}", others.join(", "))
}

/// The line of the claim card's No: "left the assignees of #<n> as they are: <logins>".
#[must_use]
pub(crate) fn left_as_they_are(n: u32, others: &[String]) -> String {
    format!(
        "left the assignees of #{n} as they are: {}",
        others.join(", ")
    )
}

/// The id prefix of Item `item`'s claim card: `claim-<item>`.
#[must_use]
pub(crate) fn claim_card_prefix(item: &ItemId) -> String {
    format!("claim-{}", item.as_str())
}

/// Whether `question` (id `id`) is a claim card: a `confirm` of an Item whose id is exactly
/// `claim-<its item id>-<k>`.
#[must_use]
pub(crate) fn is_claim_card(id: &QuestionId, question: &Question) -> bool {
    let Some(item) = question
        .item()
        .filter(|_| matches!(question, Question::Confirm { .. }))
    else {
        return false;
    };
    id.as_str()
        .strip_prefix(&format!("{}-", claim_card_prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The claim card of Item `item` (issue `#n`) for `login`, whom `others` have (issue #12): "#<n>
/// is assigned to <logins>. Add <login> too?", Yes or No; its evidence says what each does, the
/// card's move to `in_progress` with the Yes when the Setup moves cards, and that Jarvis never
/// removes an assignee and the work starts either way (the claim holds no start).
#[must_use]
pub(crate) fn claim_card(
    item: &ItemId,
    n: u32,
    login: &str,
    others: &[String],
    in_progress: Option<&str>,
    now: &Timestamp,
) -> Question {
    let others = others.join(", ");
    let (moves, left) = match in_progress {
        Some(status) => (
            format!(" and moves its card to {status}"),
            "the issue and its card as they are",
        ),
        None => (String::new(), "the issue as it is"),
    };
    Question::yes_no(
        item,
        format!("#{n} is assigned to {others}. Add {login} too?"),
        format!(
            "Yes adds {login} beside {others}{moves}. No leaves {left}. Jarvis never removes an \
             assignee; the work starts either way."
        ),
        None,
        YesNo::No.because(CLAIM_WHY),
        now,
    )
}

/// Why the claim of another person's issue recommends No (issue #25): the issue has an
/// owner, and the work starts either way.
const CLAIM_WHY: &str =
    "Someone else already owns this issue, and Jarvis starts the work either way.";

/// The line of an assign that landed: "assigned <login>".
#[must_use]
pub(crate) fn assigned(login: &str) -> String {
    format!("{ASSIGNED}{login}")
}

/// The line of a user who was assigned already: "already assigned to <login>".
#[must_use]
pub(crate) fn already_assigned(login: &str) -> String {
    format!("{ALREADY_ASSIGNED}{login}")
}

/// The line of an assign the write guard held: "would assign <login>".
#[must_use]
pub(crate) fn would_assign(login: &str) -> String {
    format!("{WOULD_ASSIGN}{login}")
}

/// The line of an assign that failed: "could not assign <login>: <reason>".
#[must_use]
pub(crate) fn could_not_assign(login: &str, reason: &str) -> String {
    format!("{COULD_NOT_ASSIGN}{login}: {reason}")
}

/// The line `assigned` writes for `login`.
#[must_use]
pub(crate) fn line_of(login: &str, assigned: &Assigned) -> String {
    match assigned {
        Assigned::Done => self::assigned(login),
        Assigned::Already => already_assigned(login),
        Assigned::Guarded => would_assign(login),
        Assigned::Failed(reason) => could_not_assign(login, reason),
        Assigned::AsksFirst(others) => asks_first(login, others),
    }
}

/// Whether `line` is a claim line: one of the five, its login one word (a GitHub login has no
/// space), so the board's "assigned to <logins> · updated …" hint is none.
#[must_use]
pub(crate) fn is_claim_line(line: &str) -> bool {
    let one_word = |rest: &str| !rest.is_empty() && !rest.contains(char::is_whitespace);
    line.strip_prefix(ALREADY_ASSIGNED).is_some_and(one_word)
        || line.strip_prefix(ASSIGNED).is_some_and(one_word)
        || line.strip_prefix(WOULD_ASSIGN).is_some_and(one_word)
        || [COULD_NOT_ASSIGN, ASKS_FIRST].into_iter().any(|lead| {
            line.strip_prefix(lead)
                .and_then(|rest| rest.split_once(": "))
                .is_some_and(|(login, _)| one_word(login))
        })
}

/// Whether `item`'s history holds a claim line written at or after `since` (the Run's
/// `beganAt`; none reads every line).
#[must_use]
pub(crate) fn claimed_since(item: &Item, since: Option<u64>) -> bool {
    item.lines_since(since).any(is_claim_line)
}

/// Whether the claim of `item` ran to its card's move (issue #44): a claim line that is not
/// the claim card's ask (issue #12: another person's issue is moved only on the user's Yes,
/// whose claim writes its own line).
#[must_use]
pub(crate) fn ran_to_the_move(item: &Item) -> bool {
    item.lines_since(None)
        .any(|line| is_claim_line(line) && !line.starts_with(ASKS_FIRST))
}

/// Whether `item` still needs its claim in the Run that began at `since`: it has an issue (a
/// request's Item has none) and no claim line since then.
#[must_use]
pub(crate) fn due(item: &Item, since: Option<u64>) -> bool {
    item.issue_key().is_some() && !claimed_since(item, since)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::carry::examples::{item, request};
    use crate::domain::examples::at;
    use crate::domain::{ItemId, QuestionId};

    #[test]
    fn the_four_lines_are_claim_lines() {
        for line in [
            assigned("acme-demo"),
            already_assigned("acme-demo"),
            would_assign("acme-demo"),
            could_not_assign("acme-demo", "Resource not accessible"),
        ] {
            assert!(is_claim_line(&line), "{line}");
        }
    }

    /// Issue #12: the line of a claim that asks first is a claim line too, so a later start
    /// claims nothing again.
    #[test]
    fn the_ask_first_line_is_a_claim_line() {
        let line = asks_first("acme-demo", &["ann".to_owned(), "bob".to_owned()]);
        assert_eq!(
            line,
            "asks before assigning acme-demo: assigned to ann, bob"
        );
        assert!(is_claim_line(&line), "{line}");
    }

    /// Issue #12: the assign adds the user to an issue nobody has; to one the user has already,
    /// nothing; to another person's issue only on the user's Yes on the claim card, else it asks
    /// first. It never removes anyone.
    #[test]
    fn the_assign_asks_first_on_another_persons_issue() {
        let logins = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(
            assign_step(&[], "acme-demo", BesideOthers::Ask),
            AssignStep::Add
        );
        assert_eq!(
            assign_step(
                &logins(&["ann", "Acme-Demo"]),
                "acme-demo",
                BesideOthers::Ask
            ),
            AssignStep::Already
        );
        assert_eq!(
            assign_step(&logins(&["ann", "bob"]), "acme-demo", BesideOthers::Ask),
            AssignStep::AskFirst(logins(&["ann", "bob"]))
        );
        assert_eq!(
            assign_step(&logins(&["ann"]), "acme-demo", BesideOthers::Allowed),
            AssignStep::Add
        );
    }

    /// Issue #12: the claim card is a `confirm` `claim-<item>-<k>` of its Item, Yes or No.
    #[test]
    fn the_claim_card_names_who_has_the_issue_and_reads_back() {
        let id = ItemId::new("acme-demo-17").unwrap();
        let card = claim_card(
            &id,
            17,
            "acme-demo",
            &["ann".to_owned()],
            Some("In Progress"),
            &at("2026-11-01T12:00:00.000Z"),
        );
        assert_eq!(card.text(), "#17 is assigned to ann. Add acme-demo too?");
        assert_eq!(card.options(), ["Yes", "No"]);
        let Question::Confirm { evidence, .. } = &card else {
            panic!("{card:?}");
        };
        assert_eq!(
            evidence,
            "Yes adds acme-demo beside ann and moves its card to In Progress. No leaves the issue \
             and its card as they are. Jarvis never removes an assignee; the work starts either way."
        );
        assert!(is_claim_card(
            &QuestionId::new("claim-acme-demo-17-1").unwrap(),
            &card
        ));
        assert_eq!(card_others(&card), ["ann"]);
        assert!(!is_claim_card(
            &QuestionId::new("claim-acme-demo-17-x").unwrap(),
            &card
        ));
        assert!(!is_claim_card(
            &QuestionId::new("branch-acme-demo-17-1").unwrap(),
            &card
        ));
        let Question::Confirm { evidence, .. } = claim_card(
            &id,
            17,
            "acme-demo",
            &["ann".to_owned(), "bob".to_owned()],
            None,
            &at("2026-11-01T12:00:00.000Z"),
        ) else {
            panic!("no confirm");
        };
        assert_eq!(
            evidence,
            "Yes adds acme-demo beside ann, bob. No leaves the issue as it is. Jarvis never \
             removes an assignee; the work starts either way."
        );
    }

    #[test]
    fn the_boards_assignee_hint_is_no_claim_line() {
        assert!(!is_claim_line("assigned to acme-demo · updated 2026-10-28"));
        assert!(!is_claim_line("assigned "));
        assert!(!is_claim_line("moved to In Progress"));
    }

    #[test]
    fn an_issue_with_no_claim_line_since_the_run_began_is_due() {
        let mut issue = item("acme/demo", 17, "todo");
        assert!(due(&issue, Some(1_000)));
        issue.add_line(&at("2026-11-01T12:00:00.000Z"), assigned("acme-demo"));
        assert!(!due(&issue, None));
        let after = u64::try_from(at("2026-11-02T12:00:00.000Z").epoch_millis()).unwrap();
        assert!(due(&issue, Some(after)), "a claim of an earlier Run");
    }

    #[test]
    fn a_request_item_is_never_due() {
        assert!(!due(&request("acme/demo", 1, "Add a CSV export"), None));
    }
}
