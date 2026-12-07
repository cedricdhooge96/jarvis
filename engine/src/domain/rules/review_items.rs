//! The review item's life by its PR (the Review desk, Task 4; `domain::review_items`): what the
//! rules do with the search's rows and with each read of a review item's PR.
//!
//! - [`left_the_search`] runs in `end_gone` for a review item the rows lack: it stays as it is,
//!   its Questions too, with no clean up. Only the poller's second complete miss in a row
//!   (`BoardChange::unlisted`) marks it `unlisted` and reads its PR once: a draft PR has no row
//!   while the search still lists it, and a draft toggle after a verdict is no new request.
//! - [`read`] runs first in `pr_read`: the user's own review on GitHub is taken
//!   (`take_my_review`), then the PR's end, if any (`review_end`): merged is done on the line of
//!   a merge made on GitHub, closed is skipped "closed", a withdrawn request is skipped
//!   [`WITHDRAWN`], each cleaned up and its Questions gone. A taken-over PR's merge takes the
//!   follow's merged path.

use std::collections::{BTreeMap, BTreeSet};

use super::super::follow;
use super::super::ids::{InboxId, ItemId};
use super::super::inbox::InboxDoc;
use super::super::item::Item;
use super::super::pr_facts::PrRead;
use super::super::probe::GONE_CLOSED;
use super::super::review_items::{
    ReviewEnd, WITHDRAWN, is_review_item, review_end, take_my_review, unlist,
};
use super::super::{Class, HudState};
use super::{Patch, Work, WorkContext, merged_line_only, skip_clean_up};

/// What [`read`] made of a PR read.
pub(super) enum ReviewRead {
    /// Not a review item, or the read changed nothing of its review: the follow reads it.
    Goes,
    /// The user's review was taken and the item stays: the follow reads it on this state.
    Took(HudState),
    /// The item ended.
    Ends(Patch),
}

/// The one `Work::ReadPr` of review item `id` (`item`, the commit's) when the rows lack it and
/// the search stopped listing it (`unlisted`, the poller's second complete miss in a row);
/// nothing else changes.
pub(super) fn left_the_search(
    id: &ItemId,
    item: &mut Item,
    unlisted: &BTreeSet<ItemId>,
) -> Option<Work> {
    if !unlisted.contains(id) || !unlist(item) {
        return None;
    }
    Some(Work::ReadPr {
        item: id.clone(),
        key: item.pr_key(id)?,
    })
}

/// What one read of review item `id`'s PR does to its review (see the module head).
pub(super) fn read(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    read: &PrRead,
    ctx: &WorkContext<'_>,
) -> ReviewRead {
    let now = ctx.wake.now;
    if !state.items.get(id).is_some_and(is_review_item) {
        return ReviewRead::Goes;
    }
    let mut next = state.clone();
    let Some(item) = next.items.get_mut(id) else {
        return ReviewRead::Goes;
    };
    if let PrRead::Open(facts) = read {
        take_my_review(item, facts, now);
    }
    let taken_over = item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.taken_over.is_some());
    let work = match review_end(item, read) {
        None => {
            return if next == *state {
                ReviewRead::Goes
            } else {
                ReviewRead::Took(next)
            };
        }
        // A taken-over PR is Jarvis's work on the bot's branch: its merge's follow-up is the
        // follow's (Task 18).
        Some(ReviewEnd::Merged) if taken_over => return ReviewRead::Goes,
        // Never the follow-up: a teammate's PR gets no card move, close or branch delete.
        Some(ReviewEnd::Merged) => {
            merged_line_only((state, inbox), (id, item), follow::MERGED_ON_GITHUB, ctx)
        }
        Some(ReviewEnd::Closed) => skipped(state, (id, item), follow::PR_CLOSED, GONE_CLOSED, ctx),
        Some(ReviewEnd::Withdrawn) => skipped(state, (id, item), WITHDRAWN, WITHDRAWN, ctx),
    };
    next.questions
        .retain(|_, question| question.item() != Some(id));
    ReviewRead::Ends(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// Review item `id` (`item`, the commit's) skipped as `next`, its `line` written once, and
/// cleaned up.
fn skipped(
    state: &HudState,
    (id, item): (&ItemId, &mut Item),
    line: &str,
    next: &str,
    ctx: &WorkContext<'_>,
) -> Vec<Work> {
    item.add_once(ctx.wake.now, line.to_owned(), None);
    let work = skip_clean_up(state, id, item, ctx);
    item.class = Class::Skipped;
    item.next = Some(next.to_owned());
    work
}
