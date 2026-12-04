//! A PR branch with new commits on GitHub (issue #128): the push of a fix round onto the PR's
//! head branch that git refused because the branch holds commits the clone lacks (a person
//! pushed a merge of main meanwhile). The engine fetches that branch into the clone's
//! `origin/<branch>` (the base fetch's I/O, `Work::FetchBase`) and asks the Worker once to merge
//! it into its fix; the Worker's `FIXED:` runs the Checks, and the push goes again with no lease
//! (a merge is a fast-forward of the remote head). A second refusal blocks the Item with git's
//! reason, and so does a fetch that failed: `retry` publishes again, and may ask once more.
//!
//! Once: per fix round and per `retry`. The history since the newest "fix sent" line or the
//! newest `retry` of the publish holds at most one [`merge_sent`] line of the branch.
//!
//! Pure: the words, and the reading of the history.

use super::follow::FIX_SENT;
use super::item::Item;
use super::publish::{PUBLISH_AGAIN, other_commits, push_refused};

/// The Item's `next` while the engine fetches the PR branch's new commits (in
/// `fixtures/hud-lines.json`: the HUD reads it as Jarvis at work on the fix).
pub(crate) const FETCHES_THE_PR_BRANCH: &str = "fetches the PR branch's new commits";

/// The lead of the line [`merge_sent`].
const MERGE_SENT: &str = "merge sent: origin/";

/// Whether git's refusal `reason` of a push onto a PR's branch says the branch has commits the
/// pushed commit lacks: the merge of [`merge_text`] can settle it.
#[must_use]
pub(crate) fn has_new_commits(reason: &str) -> bool {
    other_commits(reason)
}

/// The line of a refusal the engine acts on: "the PR branch <b> has new commits on GitHub:
/// <git's reason>".
#[must_use]
pub(crate) fn new_commits_line(branch: &str, reason: &str) -> String {
    format!("the PR branch {branch} has new commits on GitHub: {reason}")
}

/// The line of the merge sent to the Worker: "merge sent: origin/<b>".
#[must_use]
pub(crate) fn merge_sent(branch: &str) -> String {
    format!("{MERGE_SENT}{branch}")
}

/// What the Worker is sent once the branch is fetched: merge `origin/<b>` into its branch,
/// commit, and end on `FIXED:`. The engine pushes; the Worker never does.
#[must_use]
pub(crate) fn merge_text(branch: &str) -> String {
    format!(
        "fix: the PR branch {branch} has new commits on GitHub, so the push of your fix was \
         refused. Jarvis fetched them into `origin/{branch}` for you. Merge `origin/{branch}` \
         into your branch (never rebase), fix any conflict so both sides survive, keep your fix, \
         and commit. Jarvis pushes it. End on `FIXED: <sha>`."
    )
}

/// Whether `item` was sent the merge of `branch` already in this fix round or since the newest
/// `retry` of its publish ([`merge_sent`] after the newest "fix sent" line or
/// [`PUBLISH_AGAIN`]).
#[must_use]
pub(crate) fn merged_once(item: &Item, branch: &str) -> bool {
    let sent = merge_sent(branch);
    item.lines_since(None)
        .rev()
        .take_while(|line| *line != PUBLISH_AGAIN && !line.starts_with(FIX_SENT))
        .any(|line| line == sent)
}

/// The block of a push refused again after the merge: "push refused: the PR branch <b> has new
/// commits again: <git's reason>".
#[must_use]
pub(crate) fn refused_again(branch: &str, reason: &str) -> String {
    push_refused(&format!(
        "the PR branch {branch} has new commits again: {reason}"
    ))
}

/// The block of a fetch of the PR branch that failed: "push refused: the PR branch <b> has new
/// commits, and Jarvis could not fetch them: <reason>".
#[must_use]
pub(crate) fn not_fetched(branch: &str, reason: &str) -> String {
    push_refused(&format!(
        "the PR branch {branch} has new commits, and Jarvis could not fetch them: {reason}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_with(lines: &[&str]) -> Item {
        let mut item = crate::domain::carry::examples::item("acme/demo", 15, "in-review");
        for (k, line) in lines.iter().enumerate() {
            item.add_line(
                &crate::domain::Timestamp::from_epoch_millis(1_000 + i64::try_from(k).unwrap()),
                (*line).to_owned(),
            );
        }
        item
    }

    #[test]
    fn a_refusal_for_other_commits_has_new_commits_and_another_has_not() {
        assert!(has_new_commits("[rejected] (non-fast-forward)"));
        assert!(has_new_commits("[rejected] (fetch first)"));
        assert!(!has_new_commits(
            "[remote rejected] (protected branch hook declined)"
        ));
    }

    #[test]
    fn the_merge_is_sent_once_per_round_and_per_retry() {
        let branch = "gh-12";
        assert!(!merged_once(
            &item_with(&["fix sent: review @ 0123456789ab"]),
            branch
        ));
        assert!(merged_once(
            &item_with(&["fix sent: review @ 0123456789ab", &merge_sent(branch)]),
            branch
        ));
        assert!(
            !merged_once(&item_with(&[&merge_sent(branch), PUBLISH_AGAIN]), branch),
            "a retry may ask once more"
        );
        assert!(
            !merged_once(
                &item_with(&[&merge_sent(branch), "fix sent: conflict @ 0123456789ab"]),
                branch
            ),
            "a new round may ask once more"
        );
        assert!(!merged_once(&item_with(&[&merge_sent("other")]), branch));
    }

    /// The HUD reads the fetch as Jarvis at work on the fix, by the words
    /// `fixtures/hud-lines.json` shares.
    #[test]
    fn the_fetch_line_is_the_huds() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(
            lines["fetchesThePrBranch"],
            serde_json::json!(FETCHES_THE_PR_BRANCH)
        );
    }

    #[test]
    fn the_blocks_are_publish_blocks_with_the_reason() {
        let again = refused_again("gh-12", "[rejected] (non-fast-forward)");
        assert_eq!(
            again,
            "push refused: the PR branch gh-12 has new commits again: [rejected] (non-fast-forward)"
        );
        assert!(crate::domain::publish::is_publish_block(&again));
        assert!(crate::domain::publish::is_publish_block(&not_fetched(
            "gh-12", "no route"
        )));
    }
}
