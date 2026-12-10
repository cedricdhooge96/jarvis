//! The fast lane (the Review desk, Task 13; design §5.4): which review items the desk puts in
//! FAST LANE, where APPROVE n approves them, and which go to ONE AT A TIME with their reason.
//!
//! [`lane`] is the one decision: the Review card (`review_card::due`, no card for a lane row),
//! and the snapshot's `ItemView.review.lane` ask it, and the lane's send (Task 15) is to ask it
//! again. It reads only what the item stores, so a view and a card can never disagree: the change facts, the checks of the
//! newest PR read ([`HeadChecks`], stored at each open read), the quick read and the user's
//! choice.
//!
//! Facts put a row in; the quick read and the user only take one out (design §5.4, Review
//! Focus 7). Every fact that was not read holds the row (fail closed). The holds are checked in
//! this order, and the first that holds is the reason: an earlier verdict of the user (out with
//! no reason: its card is the reason); the change facts, its fork state and its size; its
//! checks; the user's take out; then the quick read.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::change_facts::ChangeKind;
use super::flow::{Decides, layers_of_repo, resolve};
use super::flow_step::BuiltInStep;
use super::pr_facts::{CheckCounts, PrFacts};
use super::quick_read::{ReadRisk, read_of_head};
use super::review_items::{RequestedReview, is_trusted_bot};
use super::review_start::opened;
use super::review_write::ReviewEvent;
use super::{FlowId, HudState, InboxDoc, InboxId, Item};

/// The most changed lines (additions plus deletions) of a docs-only or tests-only PR in the
/// lane: a fixed engine number, not a setting (design §7.6).
pub(crate) const LANE_SIZE_CAP: u32 = 300;

/// The most changed lines of a bump in the lane (the maintainer's ruling 8(a)): a lock file
/// grows with a bump, so its cap is far above the docs and tests cap, but a bump that rewrites
/// a whole lock file still goes to a person.
pub(crate) const BUMP_SIZE_CAP: u32 = 3_000;

/// Why a row a Start opened is not in the fast lane: the design's closed list (§5.4), with
/// "the read failed" (the maintainer's ruling 1(a)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LaneHold {
    /// Not a trusted bot's bump of lock and manifest files, nor docs or tests only; also any
    /// fact of those that was not read, and a head in a fork.
    NotABumpOrDocsOrTests,
    /// The checks did not all complete and pass, or none ran.
    ChecksNotGreen,
    /// A bump of a major version.
    MajorBump,
    /// A bump that fixes a security advisory.
    SecurityFix,
    /// More changed lines than the cap of its kind, or a diff the quick read saw cut.
    OverSizeCap,
    /// The quick read's risk is not low, or it proposes no approval.
    ReadSaysRisk,
    /// The quick read failed.
    ReadFailed,
    /// The user took the row out.
    TakenOutByYou,
}

impl LaneHold {
    /// The reason in the HUD's words.
    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Self::NotABumpOrDocsOrTests => "not a bump and not docs or tests only",
            Self::ChecksNotGreen => "checks not green",
            Self::MajorBump => "major-version bump",
            Self::SecurityFix => "security fix",
            Self::OverSizeCap => "over the size cap",
            Self::ReadSaysRisk => "the read says risk is not low",
            Self::ReadFailed => "the read failed",
            Self::TakenOutByYou => "taken out by you",
        }
    }
}

/// Where a row a Start opened stands with the lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    /// In the fast lane: no Review card, approved by APPROVE n.
    In,
    /// In ONE AT A TIME with its reason, and its card.
    Held(LaneHold),
    /// In ONE AT A TIME with no reason: its quick read is still to come, or the user's earlier
    /// change request or comment, whose card says it.
    Out,
}

/// The checks of the newest open read of a review item's PR, at the head that read found:
/// what [`lane`] reads, so the card and the view need no read of their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadChecks {
    /// The full oid of the head the read found.
    pub head: String,
    /// The head's checks per bucket.
    pub counts: CheckCounts,
    /// More than 100 checks: the list is cut, so the counts prove nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

impl HeadChecks {
    /// The checks the open read `facts` found.
    #[must_use]
    pub(crate) fn of(facts: &PrFacts) -> Self {
        Self {
            head: facts.head_oid.clone(),
            counts: facts.checks,
            truncated: facts.checks_truncated,
        }
    }

    /// Whether every check completed and passed: at least one passed, none failed, was
    /// cancelled or still runs, and the list was read whole. No check set and no check run are
    /// not green, as for a merge (core direction P5); a skipped check beside a passed one is,
    /// as GitHub counts a skipped required check.
    #[must_use]
    pub(crate) fn green(&self) -> bool {
        let CheckCounts {
            pass,
            fail,
            pending,
            cancel,
            ..
        } = self.counts;
        pass > 0 && fail == 0 && pending == 0 && cancel == 0 && !self.truncated
    }
}

/// Where review item `item` stands with the lane (see the module head); none for an Item that
/// is no review item, and for one no Start opened at its head: such a row is on no part of the
/// desk.
#[must_use]
pub(crate) fn lane(item: &Item) -> Option<Lane> {
    let review = item.requested_review.as_ref().filter(|_| opened(item))?;
    let asked_before = review.verdict.as_ref().is_some_and(|verdict| {
        matches!(
            verdict.event,
            ReviewEvent::RequestChanges | ReviewEvent::Comment
        )
    });
    if asked_before {
        return Some(Lane::Out);
    }
    let hold = facts_hold(review)
        .or_else(|| {
            let green = review
                .checks
                .as_ref()
                .is_some_and(|checks| checks.head == review.head && checks.green());
            (!green).then_some(LaneHold::ChecksNotGreen)
        })
        .or_else(|| review.lane_out_by_you.then_some(LaneHold::TakenOutByYou));
    if let Some(hold) = hold {
        return Some(Lane::Held(hold));
    }
    let Some(read) = read_of_head(review) else {
        return Some(Lane::Out);
    };
    let hold = if read.error.is_some() {
        Some(LaneHold::ReadFailed)
    } else if read.over_cap {
        Some(LaneHold::OverSizeCap)
    } else if read.risk != ReadRisk::Low || read.proposed != Some(ReviewEvent::Approve) {
        Some(LaneHold::ReadSaysRisk)
    } else {
        None
    };
    Some(hold.map_or(Lane::In, Lane::Held))
}

/// What the change facts of `review`'s head, its fork state and its size hold the row for;
/// none when they let it in. A fact that was not read holds it as no bump and no docs or tests
/// only.
fn facts_hold(review: &RequestedReview) -> Option<LaneHold> {
    let unread = Some(LaneHold::NotABumpOrDocsOrTests);
    // Decided point 6: a fork's head never enters the lane, and an unread fork state is one.
    if review.head_in_fork != Some(false) {
        return unread;
    }
    let Some(changes) = review
        .changes
        .as_ref()
        .filter(|changes| changes.head == review.head && changes.files_complete)
    else {
        return unread;
    };
    let cap = match changes.kind {
        ChangeKind::Bump => {
            if !is_trusted_bot(review, &review.head) {
                return unread;
            }
            match (changes.major, changes.security) {
                (Some(true), _) => return Some(LaneHold::MajorBump),
                (_, Some(true)) => return Some(LaneHold::SecurityFix),
                (Some(false), Some(false)) => BUMP_SIZE_CAP,
                _ => return unread,
            }
        }
        ChangeKind::Docs | ChangeKind::Tests => LANE_SIZE_CAP,
        ChangeKind::Other => return unread,
    };
    (changes.lines > cap).then_some(LaneHold::OverSizeCap)
}

/// Whether review item `item` is in the fast lane now.
#[must_use]
pub(crate) fn in_lane(item: &Item) -> bool {
    lane(item) == Some(Lane::In)
}

/// Why an `outOfLane` command on an Item that is no review item Start opened is noted.
pub(crate) const NOT_ON_THE_DESK: &str = "this PR is on no part of the Review desk";

/// The user's "Not in the lane" on review item `item`: it holds the row until the item ends
/// (no undo in version 1). [`NOT_ON_THE_DESK`] for an Item that is no review item Start opened.
pub(crate) fn take_out(item: &mut Item) -> Result<(), &'static str> {
    if !opened(item) {
        return Err(NOT_ON_THE_DESK);
    }
    let review = item.requested_review.as_mut().ok_or(NOT_ON_THE_DESK)?;
    review.lane_out_by_you = true;
    Ok(())
}

/// Whether APPROVE n approves review item `item` of `state` by itself, with no confirm card:
/// the Start that opened it said so (`ReviewStart.automatic`, so a later switch approves no row
/// of an earlier Start), and its repository's Send review step is on Automatic now (a switch
/// back to Ask me holds it). Task 15 reads it too.
#[must_use]
pub(crate) fn approves_by_itself(
    state: &HudState,
    inbox: &std::collections::BTreeMap<InboxId, InboxDoc>,
    item: &Item,
) -> bool {
    let started_automatic = item
        .requested_review
        .as_ref()
        .and_then(|review| review.started.as_ref())
        .is_some_and(|start| start.automatic);
    let Some(repo) = item.repo_name() else {
        return false;
    };
    started_automatic
        && resolve(
            &FlowId::review_request(),
            &layers_of_repo(state, inbox, &repo),
        )
        .and_then(|flow| {
            flow.settings(BuiltInStep::SendReview)
                .map(|step| step.decides)
        }) == Some(Decides::Automatic)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::change_facts::ChangeFacts;
    use crate::domain::quick_read::{QuickRead, failed_read};
    use crate::domain::review_items::{ReviewStart, SentVerdict};
    use crate::domain::{QuestionId, Timestamp};

    const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";

    fn at() -> Timestamp {
        Timestamp::new("2026-12-07T09:31:00.000Z").unwrap()
    }

    /// The sample: Dependabot's patch bump of serde, read by rule, Start opened at its head,
    /// two checks passed at the head.
    fn bump() -> Item {
        let mut item: Item = serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap();
        let review = item.requested_review.as_mut().unwrap();
        review.started = Some(ReviewStart {
            head: HEAD.to_owned(),
            request: 0,
            card: QuestionId::new("b3-1").unwrap(),
            at: Timestamp::new("2026-12-07T09:00:00.000Z").unwrap(),
            automatic: false,
            answered: false,
        });
        review.checks = Some(HeadChecks {
            head: HEAD.to_owned(),
            counts: CheckCounts {
                pass: 2,
                ..CheckCounts::default()
            },
            truncated: false,
        });
        item
    }

    fn review(item: &mut Item) -> &mut RequestedReview {
        item.requested_review.as_mut().unwrap()
    }

    fn changes(item: &mut Item) -> &mut ChangeFacts {
        review(item).changes.as_mut().unwrap()
    }

    /// A teammate's PR of `kind`, `lines` long, with a model read of low risk proposing an
    /// approval.
    fn teammates(kind: ChangeKind, lines: u32) -> Item {
        let mut item = bump();
        let review = review(&mut item);
        review.author = "teammate-a".to_owned();
        review.author_is_bot = false;
        let changes = review.changes.as_mut().unwrap();
        changes.kind = kind;
        changes.lines = lines;
        changes.bot_commits_only = false;
        changes.major = None;
        changes.security = None;
        review.read = Some(model_read(ReadRisk::Low, Some(ReviewEvent::Approve)));
        item
    }

    fn model_read(risk: ReadRisk, proposed: Option<ReviewEvent>) -> QuickRead {
        QuickRead {
            head: HEAD.to_owned(),
            summary: "It fixes a typo in the README.".to_owned(),
            risk,
            proposed,
            draft: None,
            by_rule: false,
            over_cap: false,
            error: None,
            at: at(),
        }
    }

    #[test]
    fn a_green_dependabot_lock_bump_enters_the_lane() {
        assert_eq!(lane(&bump()), Some(Lane::In));
        assert!(in_lane(&bump()));
    }

    #[test]
    fn a_docs_only_pr_under_the_cap_enters_the_lane() {
        let item = teammates(ChangeKind::Docs, LANE_SIZE_CAP);

        assert_eq!(lane(&item), Some(Lane::In));
    }

    #[test]
    fn a_tests_only_pr_over_300_lines_is_held() {
        let item = teammates(ChangeKind::Tests, 301);

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::OverSizeCap)));
    }

    #[test]
    fn a_bump_over_3000_lines_is_held() {
        let mut item = bump();
        changes(&mut item).lines = BUMP_SIZE_CAP + 1;

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::OverSizeCap)));

        changes(&mut item).lines = BUMP_SIZE_CAP;
        assert_eq!(lane(&item), Some(Lane::In));
    }

    #[test]
    fn an_incomplete_file_list_is_held() {
        let mut item = bump();
        changes(&mut item).files_complete = false;

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    #[test]
    fn a_dependabot_pr_with_a_persons_commit_is_held() {
        let mut item = bump();
        changes(&mut item).bot_commits_only = false;

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    #[test]
    fn no_checks_is_not_green() {
        let mut item = bump();
        review(&mut item).checks.as_mut().unwrap().counts = CheckCounts::default();
        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ChecksNotGreen)));

        // Every check skipped: none ran.
        review(&mut item).checks.as_mut().unwrap().counts.skipping = 3;
        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ChecksNotGreen)));

        // Checks never read: not green either.
        review(&mut item).checks = None;
        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ChecksNotGreen)));
    }

    #[test]
    fn running_checks_are_not_green() {
        let mut item = bump();
        review(&mut item).checks.as_mut().unwrap().counts.pending = 1;

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ChecksNotGreen)));
    }

    #[test]
    fn failed_cancelled_cut_or_older_checks_are_not_green() {
        for edit in [
            |checks: &mut HeadChecks| checks.counts.fail = 1,
            |checks: &mut HeadChecks| checks.counts.cancel = 1,
            |checks: &mut HeadChecks| checks.truncated = true,
            |checks: &mut HeadChecks| checks.head = "0f1e2d3c4b5a".repeat(3),
        ] {
            let mut item = bump();
            edit(review(&mut item).checks.as_mut().unwrap());

            assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ChecksNotGreen)));
        }
    }

    #[test]
    fn a_skipped_check_beside_a_passed_one_is_green() {
        let mut item = bump();
        review(&mut item).checks.as_mut().unwrap().counts.skipping = 1;

        assert_eq!(lane(&item), Some(Lane::In));
    }

    #[test]
    fn a_major_bump_is_held() {
        let mut item = bump();
        changes(&mut item).major = Some(true);

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::MajorBump)));
    }

    #[test]
    fn a_bump_with_an_unread_kind_is_held() {
        let mut item = bump();
        changes(&mut item).major = None;

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    #[test]
    fn a_security_fix_is_held() {
        let mut item = bump();
        changes(&mut item).security = Some(true);

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::SecurityFix)));
    }

    #[test]
    fn an_unread_security_state_is_held() {
        let mut item = bump();
        changes(&mut item).security = None;

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    #[test]
    fn change_facts_of_an_older_head_are_held() {
        let mut item = bump();
        changes(&mut item).head = "0f1e2d3c4b5a".repeat(3);

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    #[test]
    fn a_risky_read_takes_a_row_out() {
        let mut item = teammates(ChangeKind::Docs, 20);
        review(&mut item).read = Some(model_read(ReadRisk::Medium, Some(ReviewEvent::Approve)));

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ReadSaysRisk)));
    }

    #[test]
    fn a_row_with_no_read_at_its_head_is_not_in_the_lane() {
        let mut item = teammates(ChangeKind::Docs, 20);
        review(&mut item).read = None;
        assert_eq!(lane(&item), Some(Lane::Out));

        let mut older = model_read(ReadRisk::Low, Some(ReviewEvent::Approve));
        older.head = "0f1e2d3c4b5a".repeat(3);
        review(&mut item).read = Some(older);
        assert_eq!(lane(&item), Some(Lane::Out));
    }

    #[test]
    fn a_failed_read_takes_a_row_out() {
        let mut item = teammates(ChangeKind::Docs, 20);
        review(&mut item).read = Some(failed_read(HEAD, "the call timed out", &at()));

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ReadFailed)));
        assert_eq!(LaneHold::ReadFailed.words(), "the read failed");
    }

    #[test]
    fn a_read_that_proposes_changes_takes_a_row_out() {
        let mut item = teammates(ChangeKind::Tests, 20);
        review(&mut item).read = Some(model_read(ReadRisk::Low, Some(ReviewEvent::RequestChanges)));

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::ReadSaysRisk)));
    }

    #[test]
    fn an_unstarted_row_is_on_no_part_of_the_desk() {
        let mut item = bump();
        review(&mut item).started = None;
        assert_eq!(lane(&item), None);

        // Start listed an older head: the row waits for the next card.
        let mut item = bump();
        review(&mut item).head = "0f1e2d3c4b5a".repeat(3);
        assert_eq!(lane(&item), None);
    }

    #[test]
    fn a_pr_you_asked_changes_on_never_enters_the_lane() {
        for event in [ReviewEvent::RequestChanges, ReviewEvent::Comment] {
            let mut item = bump();
            review(&mut item).verdict = Some(SentVerdict {
                event,
                commit: "0f1e2d3c4b5a".repeat(3),
                at: None,
                on_github: false,
            });

            assert_eq!(lane(&item), Some(Lane::Out), "{event:?}");
        }
    }

    #[test]
    fn a_fork_head_never_enters_the_lane() {
        for fork in [Some(true), None] {
            let mut item = teammates(ChangeKind::Docs, 20);
            review(&mut item).head_in_fork = fork;

            assert_eq!(
                lane(&item),
                Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests)),
                "{fork:?}"
            );
        }
    }

    #[test]
    fn an_over_cap_read_holds_the_row() {
        let mut item = teammates(ChangeKind::Docs, 20);
        review(&mut item).read.as_mut().unwrap().over_cap = true;

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::OverSizeCap)));
    }

    /// Review Focus 7: the read only takes out; a source change stays out whatever it says.
    #[test]
    fn a_low_read_cannot_put_a_source_change_in() {
        let item = teammates(ChangeKind::Other, 4);

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    /// A bump of a person (or of a bot not trusted) is no trusted bot's bump.
    #[test]
    fn a_persons_bump_is_held() {
        let item = teammates(ChangeKind::Bump, 14);

        assert_eq!(
            lane(&item),
            Some(Lane::Held(LaneHold::NotABumpOrDocsOrTests))
        );
    }

    #[test]
    fn taken_out_by_you_holds_the_row() {
        let mut item = bump();
        review(&mut item).lane_out_by_you = true;

        assert_eq!(lane(&item), Some(Lane::Held(LaneHold::TakenOutByYou)));
    }

    #[test]
    fn the_hold_words_are_the_designs_closed_list() {
        let words: Vec<&str> = [
            LaneHold::NotABumpOrDocsOrTests,
            LaneHold::ChecksNotGreen,
            LaneHold::MajorBump,
            LaneHold::SecurityFix,
            LaneHold::OverSizeCap,
            LaneHold::ReadSaysRisk,
            LaneHold::ReadFailed,
            LaneHold::TakenOutByYou,
        ]
        .into_iter()
        .map(LaneHold::words)
        .collect();

        assert_eq!(
            words,
            [
                "not a bump and not docs or tests only",
                "checks not green",
                "major-version bump",
                "security fix",
                "over the size cap",
                "the read says risk is not low",
                "the read failed",
                "taken out by you",
            ]
        );
    }
}
