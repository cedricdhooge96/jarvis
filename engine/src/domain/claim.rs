//! The claim (spec §9.1, §10 rule 3): before an Item's first start Jarvis adds the user to its
//! issue's assignees and moves its card to the Setup's in-progress word, so the Worker's
//! prompt can say "Jarvis already assigned the issue to the administrator and moved its card".
//!
//! Pure: [`due`] says whether an Item still needs its claim in this Run, and the four claim
//! lines ([`assigned`], [`already_assigned`], [`would_assign`], [`could_not_assign`]) are the
//! claim's record in the Item's history. The dispatch hands a `Work::Claim` out beside a first
//! start; the poll's task assigns and moves (`work/poll.rs`), and `rules` writes what
//! [`Assigned`] and the move came to. The claim never removes an assignee, and no outcome of it
//! blocks or delays the start. The card's lines are `pr_merge`'s move lines.

use super::item::Item;

/// The lead of [`assigned`].
const ASSIGNED: &str = "assigned ";
/// The lead of [`already_assigned`].
const ALREADY_ASSIGNED: &str = "already assigned to ";
/// The lead of [`would_assign`].
const WOULD_ASSIGN: &str = "would assign ";
/// The lead of [`could_not_assign`].
const COULD_NOT_ASSIGN: &str = "could not assign ";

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
}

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
    }
}

/// Whether `line` is a claim line: one of the four, its login one word (a GitHub login has no
/// space), so the board's "assigned to <logins> · updated …" hint is none.
#[must_use]
pub(crate) fn is_claim_line(line: &str) -> bool {
    let one_word = |rest: &str| !rest.is_empty() && !rest.contains(char::is_whitespace);
    line.strip_prefix(ALREADY_ASSIGNED).is_some_and(one_word)
        || line.strip_prefix(ASSIGNED).is_some_and(one_word)
        || line.strip_prefix(WOULD_ASSIGN).is_some_and(one_word)
        || line
            .strip_prefix(COULD_NOT_ASSIGN)
            .and_then(|rest| rest.split_once(": "))
            .is_some_and(|(login, _)| one_word(login))
}

/// Whether `item`'s history holds a claim line written at or after `since` (the Run's
/// `beganAt`; none reads every line).
#[must_use]
pub(crate) fn claimed_since(item: &Item, since: Option<u64>) -> bool {
    item.lines_since(since).any(is_claim_line)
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
