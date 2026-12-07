//! The quick read of a review item (the Review desk): one model read of a PR at its head, or a
//! read by rule that costs no token. This module holds the read's shape, which the HUD draws,
//! and the two rules the Reviews start card counts with ([`kept`], [`by_rule`]); the model
//! read itself comes with the quick read's tasks.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::change_facts::ChangeKind;
use super::review_items::is_trusted_bot;
use super::review_write::ReviewEvent;
use super::{Item, Timestamp};

/// How much a PR could break, as the quick read judged it. Only a read can take a row out of
/// the fast lane, never put one in, so a high word is never weighed against the facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReadRisk {
    /// Little could break.
    Low,
    /// Something could break.
    Medium,
    /// Much could break.
    High,
}

/// One quick read of a review item's PR at one head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QuickRead {
    /// The full oid of the head it read: a read of an older head is no read of this one.
    pub head: String,
    /// What the PR does, in a few sentences.
    pub summary: String,
    /// How much it could break.
    pub risk: ReadRisk,
    /// The answer it proposes; none when it proposes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub proposed: Option<ReviewEvent>,
    /// The review text it proposes; none for an approval with nothing to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub draft: Option<String>,
    /// The engine read it by rule from the change facts, with no model call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub by_rule: bool,
    /// The diff was over the size cap and was cut: such a row is never in the fast lane.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub over_cap: bool,
    /// Why the read failed; a failed read admits nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// When it was read.
    pub at: Timestamp,
}

/// Whether `item` holds a quick read of its current head that did not fail: no new read is
/// needed. False for an Item that is no review item.
#[must_use]
pub(crate) fn kept(item: &Item) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review
            .read
            .as_ref()
            .is_some_and(|read| read.head == review.head && read.error.is_none())
    })
}

/// The read by rule of review item `item` at `now`, with no model call: only a trusted bot's PR
/// (every commit signed for the bot, read at the head) whose change facts, read at its head,
/// say a bump of lock and manifest files, every file read, no major version and positively no
/// security fix. A major or security bump, an unread fact and any other PR get a model read
/// (none). The summary is the title, which only labels the read: nothing here trusts it.
#[must_use]
pub(crate) fn by_rule(item: &Item, now: &Timestamp) -> Option<QuickRead> {
    let review = item.requested_review.as_ref()?;
    let changes = review.changes.as_ref()?;
    let admits = is_trusted_bot(review, &review.head)
        && changes.kind == ChangeKind::Bump
        && changes.files_complete
        && changes.major == Some(false)
        && changes.security == Some(false);
    admits.then(|| QuickRead {
        head: review.head.clone(),
        summary: item.title.clone(),
        risk: ReadRisk::Low,
        proposed: Some(ReviewEvent::Approve),
        draft: None,
        by_rule: true,
        over_cap: false,
        error: None,
        at: now.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Item;
    use crate::domain::change_facts::ChangeKind;

    const SAMPLE: &str = include_str!("../../../fixtures/samples/item-review-request.json");

    /// The sample: Dependabot's patch bump of serde, every commit signed for the bot, every
    /// file read, a version update with no security marker. Its stored read is taken away, so
    /// only the rule speaks.
    fn bump() -> Item {
        let mut item: Item = serde_json::from_str(SAMPLE).unwrap();
        item.requested_review.as_mut().unwrap().read = None;
        item
    }

    fn changed(
        item: &mut Item,
        change: impl FnOnce(&mut crate::domain::change_facts::ChangeFacts),
    ) {
        change(
            item.requested_review
                .as_mut()
                .unwrap()
                .changes
                .as_mut()
                .unwrap(),
        );
    }

    fn now() -> Timestamp {
        Timestamp::new("2026-12-07T10:00:00.000Z").unwrap()
    }

    #[test]
    fn a_dependabot_lock_bump_is_read_by_rule() {
        let item = bump();
        let read = by_rule(&item, &now()).unwrap();
        assert!(read.by_rule);
        assert_eq!(read.head, item.requested_review.as_ref().unwrap().head);
        assert_eq!(read.summary, item.title);
        assert_eq!(read.risk, ReadRisk::Low);
        assert_eq!(read.proposed, Some(ReviewEvent::Approve));
        assert_eq!(read.error, None);
    }

    /// One commit a person pushed makes it a person's PR, whatever its author says.
    #[test]
    fn a_dependabot_pr_with_a_persons_commit_is_not_read_by_rule() {
        let mut item = bump();
        changed(&mut item, |facts| facts.bot_commits_only = false);
        assert_eq!(by_rule(&item, &now()), None);
    }

    #[test]
    fn a_teammates_lock_bump_is_not_read_by_rule() {
        let mut item = bump();
        let review = item.requested_review.as_mut().unwrap();
        review.author = "teammate-a".to_owned();
        review.author_is_bot = false;
        assert_eq!(by_rule(&item, &now()), None);
    }

    #[test]
    fn a_bump_that_touches_source_is_not_read_by_rule() {
        let mut item = bump();
        changed(&mut item, |facts| facts.kind = ChangeKind::Other);
        assert_eq!(by_rule(&item, &now()), None);
    }

    /// A bump whose `update-type:` line could not be read is not known to be minor.
    #[test]
    fn a_bump_with_an_unread_kind_is_not_read_by_rule() {
        let mut item = bump();
        changed(&mut item, |facts| facts.major = None);
        assert_eq!(by_rule(&item, &now()), None);
    }

    #[test]
    fn a_major_bump_gets_a_model_read() {
        let mut item = bump();
        changed(&mut item, |facts| facts.major = Some(true));
        assert_eq!(by_rule(&item, &now()), None);
    }

    /// A security fix, and a bump with no positive evidence that it is none, get a model read.
    #[test]
    fn a_security_bump_gets_a_model_read() {
        for security in [Some(true), None] {
            let mut item = bump();
            changed(&mut item, |facts| facts.security = security);
            assert_eq!(by_rule(&item, &now()), None, "{security:?}");
        }
    }

    #[test]
    fn an_incomplete_file_list_is_not_read_by_rule() {
        let mut item = bump();
        changed(&mut item, |facts| facts.files_complete = false);
        assert_eq!(by_rule(&item, &now()), None);
    }

    #[test]
    fn another_bots_pr_gets_a_model_read() {
        let mut item = bump();
        item.requested_review.as_mut().unwrap().author = "renovate[bot]".to_owned();
        assert_eq!(by_rule(&item, &now()), None);
    }

    /// Change facts of an older head prove nothing of the new one.
    #[test]
    fn change_facts_of_an_older_head_are_no_read_by_rule() {
        let mut item = bump();
        item.requested_review.as_mut().unwrap().head = "4".repeat(40);
        assert_eq!(by_rule(&item, &now()), None);
    }

    #[test]
    fn a_read_is_kept_only_at_the_head_and_with_no_error() {
        let mut item: Item = serde_json::from_str(SAMPLE).unwrap();
        assert!(kept(&item));
        let review = item.requested_review.as_mut().unwrap();
        review.read.as_mut().unwrap().error = Some("timed out".to_owned());
        assert!(!kept(&item));
        let review = item.requested_review.as_mut().unwrap();
        review.read.as_mut().unwrap().error = None;
        review.head = "4".repeat(40);
        assert!(!kept(&item));
        assert!(!kept(&bump()));
    }
}
