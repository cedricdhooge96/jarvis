//! The PR Item's two actions in the HUD (issue #128): "Read the PR again" (the `readPr` command)
//! and "Merge" (the `mergePr` command). Both are actions, taken at once; neither is a card.
//!
//! - [`take_read`]: one [`Work::ReadPr`] of the Item's PR now, with the line [`read_asked`]. The
//!   read lands as the poll's own does (`rules::pr_read`), so its facts, its follow step and a
//!   failed read's line are the same.
//! - [`take_merge`]: only on a PR GitHub reads approved whose conflict and CI gates pass (the
//!   app's merge rule: all checks passed, no auto-merge), and only while the flow's Merge step is
//!   on. A review item's PR, and a PR a review item holds, also need the user's own approval of
//!   the head (`review_items::merge_lacks_your_approval`): another reviewer's makes GitHub read
//!   APPROVED. It writes the line [`merge_asked`] at the PR's last read head and reads the PR
//!   again; that read's merge step takes the line as a "Merge now" bound to that head
//!   ([`merge_bound`], beside the MERGE? card's own answer), so the merge goes out at that head
//!   only, by the same rule as the card's "Merge now" (`pr_merge::readiness`). A new head since
//!   the press merges nothing: the MERGE? card asks on it. The write guard, the pause and the
//!   usage hold hold the merge as they hold any.
//!
//! Pure: the rules of the two commands, and the reading of the history.

use std::collections::BTreeMap;

use super::HudState;
use super::flow;
use super::flow_step::BuiltInStep;
use super::ids::{InboxId, ItemId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, GateWord, Gates, Item};
use super::review_items;
use super::rules::Work;

/// The note of a `readPr` or `mergePr` on an Item with no PR.
pub(crate) const NO_PR: &str = "nothing to do: the Item has no PR";

/// The note of a `mergePr` on a PR that is not approved with its conflict and CI gates passed.
pub(crate) const NOT_READY: &str =
    "not merged: the PR is not approved with no conflict and its checks passed";

/// The note of a `mergePr` while the flow's Merge step is switched off.
pub(crate) const MERGE_IS_OFF: &str = "not merged: the flow's Merge step is switched off";

/// The note of a `mergePr` before Jarvis read the PR's head.
pub(crate) const HEAD_NOT_READ: &str =
    "not merged: the PR's head is not read yet: read the PR again";

/// The lead of the line [`merge_asked`].
const MERGE_ASKED: &str = "merge asked from the HUD @ ";

/// The line of a `readPr`: "read PR #<n> again: asked from the HUD".
#[must_use]
pub(crate) fn read_asked(number: u32) -> String {
    format!("read PR #{number} again: asked from the HUD")
}

/// The line of a `mergePr` at the PR's head `head12`: "merge asked from the HUD @ <head12>".
#[must_use]
pub(crate) fn merge_asked(head12: &str) -> String {
    format!("{MERGE_ASKED}{head12}")
}

/// The head (12 characters) the newest `mergePr` of `item` bound, while its PR is open: the
/// merge step reads it as a "Merge now" on that head.
#[must_use]
pub(crate) fn merge_bound(item: &Item) -> Option<String> {
    item.pr.as_ref()?;
    item.lines_since(None)
        .rev()
        .find_map(|line| line.strip_prefix(MERGE_ASKED))
        .map(str::to_owned)
}

/// Whether `item`'s PR reads approved with its conflict (G1) and CI (G2) gates passed, and, for
/// a review item or a PR a review item holds, the user's own approval holds at its head
/// (`whole`, the whole workspace, shows the review items): the HUD offers Merge then, and the
/// engine takes it only then.
#[must_use]
pub(crate) fn may_merge(whole: &HudState, item: &Item) -> bool {
    let Some(pr) = item.pr.as_ref() else {
        return false;
    };
    let gates_pass = match &pr.gates {
        Gates::Words(words) => words[0] == GateWord::Ok && words[1] == GateWord::Ok,
        Gates::Legacy(_) => false,
    };
    let yours = pr
        .head
        .as_deref()
        // A head not read yet is `take_merge`'s own refusal, which says so.
        .is_none_or(|head| !review_items::merge_lacks_your_approval(whole, item, head));
    pr.review.as_deref() == Some("APPROVED") && gates_pass && yours
}

/// A `readPr` on Item `id`: one read of its PR now, its line written on `next`.
///
/// # Errors
///
/// [`NO_PR`] when the Item has no PR or no repository.
pub(crate) fn take_read(
    state: &HudState,
    id: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
) -> Result<Vec<Work>, &'static str> {
    let item = state.items.get(id).ok_or(NO_PR)?;
    let number = item.pr.as_ref().ok_or(NO_PR)?.number;
    let repo = item.repo_name().ok_or(NO_PR)?;
    if let Some(item) = next.items.get_mut(id) {
        item.add_line(now, read_asked(number));
    }
    Ok(vec![Work::read_pr(id, repo, number)])
}

/// A `mergePr` on Item `id`: the line [`merge_asked`] at its PR's last read head, and one read
/// of its PR, whose merge step merges at that head (see the module's doc). `whole` is the whole
/// workspace: a review item of another batch may hold the PR.
///
/// # Errors
///
/// [`NO_PR`], [`MERGE_IS_OFF`], [`NOT_READY`] (not `in-review`, not approved, a conflict or
/// CI not passed) or [`HEAD_NOT_READ`].
pub(crate) fn take_merge(
    (state, whole): (&HudState, &HudState),
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
) -> Result<Vec<Work>, &'static str> {
    let item = state.items.get(id).ok_or(NO_PR)?;
    let pr = item.pr.as_ref().ok_or(NO_PR)?;
    let repo = item.repo_name().ok_or(NO_PR)?;
    let off = flow::step_verdict(state, inbox, (Some(id), item), BuiltInStep::Merge, None)
        .skipped()
        .is_some();
    if off {
        return Err(MERGE_IS_OFF);
    }
    if !matches!(item.class, Class::InReview | Class::CherryPick) || !may_merge(whole, item) {
        return Err(NOT_READY);
    }
    let head12: String = pr
        .head
        .as_deref()
        .ok_or(HEAD_NOT_READ)?
        .chars()
        .take(12)
        .collect();
    let number = pr.number;
    if let Some(item) = next.items.get_mut(id) {
        item.add_line(now, merge_asked(&head12));
    }
    Ok(vec![Work::read_pr(id, repo, number)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::item::Pr;

    fn approved() -> Item {
        let mut item = crate::domain::carry::examples::item("acme/demo", 15, "in-review");
        let mut pr = Pr::opened(31);
        pr.review = Some("APPROVED".to_owned());
        pr.gates = Gates::Words([GateWord::Ok, GateWord::Ok, GateWord::Ok, GateWord::Na]);
        pr.head = Some("0123456789abcdef0123456789abcdef01234567".to_owned());
        item.pr = Some(pr);
        item
    }

    #[test]
    fn an_approved_pr_with_no_conflict_and_green_checks_may_merge() {
        assert!(may_merge(&HudState::default(), &approved()));
    }

    #[test]
    fn a_pr_waiting_for_a_review_or_a_red_check_may_not_merge() {
        let mut waiting = approved();
        waiting.pr.as_mut().unwrap().review = Some("REVIEW_REQUIRED".to_owned());
        assert!(!may_merge(&HudState::default(), &waiting));
        let mut red = approved();
        red.pr.as_mut().unwrap().gates =
            Gates::Words([GateWord::Ok, GateWord::Red, GateWord::Ok, GateWord::Na]);
        assert!(!may_merge(&HudState::default(), &red));
        let mut conflict = approved();
        conflict.pr.as_mut().unwrap().gates =
            Gates::Words([GateWord::Conflict, GateWord::Ok, GateWord::Ok, GateWord::Na]);
        assert!(!may_merge(&HudState::default(), &conflict));
    }

    #[test]
    fn the_newest_merge_ask_binds_its_head() {
        let mut item = approved();
        item.add_line(
            &Timestamp::from_epoch_millis(1_000),
            merge_asked("aaaaaaaaaaaa"),
        );
        item.add_line(
            &Timestamp::from_epoch_millis(2_000),
            merge_asked("0123456789ab"),
        );
        assert_eq!(merge_bound(&item).as_deref(), Some("0123456789ab"));
        item.pr = None;
        assert_eq!(merge_bound(&item), None, "no PR, no bound head");
    }
}
