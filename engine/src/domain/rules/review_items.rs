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
//! - A take over (Task 18a) waits for an open read: `take_over::at_read` starts its Worker on
//!   the bot's branch at the head taken over, or drops it on a moved head.
//! - The review send (Task 10): an open read first decides a pending send
//!   (`review_write::at_read`: the head checked, then [`Work::SubmitReview`], or a lost send
//!   decided from the user's review; a lane send is judged by the lane again,
//!   `lane_approval::after_read`), before the user's review is taken; an end clears it,
//!   a taken-over PR's merge too. [`review_sent`] takes what the send came to;
//!   [`sends_lost_at_restart`] marks the sends an engine restart cut off, at the resumed Board
//!   commit; [`lost_wakes`] reads a lost send's PR again once a read can decide it.

use std::collections::{BTreeMap, BTreeSet};

use super::super::fast_lane::HeadChecks;
use super::super::follow;
use super::super::ids::{InboxId, ItemId, QuestionId};
use super::super::inbox::InboxDoc;
use super::super::item::Item;
use super::super::lane_approval;
use super::super::pr_facts::PrRead;
use super::super::probe::GONE_CLOSED;
use super::super::review_card;
use super::super::review_items::{ReviewEnd, WITHDRAWN, is_review_item, review_end, unlist};
use super::super::review_write::{self, ReviewEvent, SendError, SendOutcome};
use super::super::take_over::{HEAD_MOVED_LEFT, ReadHead, dropped, read_head};
use super::super::{Class, HudState, Timestamp};
use super::{Patch, Work, WorkContext, merged_line_only, skip_clean_up};

/// What [`read`] made of a PR read.
pub(super) enum ReviewRead {
    /// Not a review item, or the read changed nothing of its review: the follow reads it.
    Goes,
    /// The user's review was taken, a pending send moved on, or the Review card was asked, and
    /// the item stays: the follow reads it on this state, and the work (a review send) and the
    /// card asked go beside the follow's.
    Took(HudState, Vec<Work>, Vec<QuestionId>),
    /// The item ended.
    Ends(Patch),
    /// A read of a taken-over PR that left before Jarvis's own push landed: it shows a head
    /// that is no longer the branch's, so neither the review nor the follow reads it.
    Stale,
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
    let mut sends = Vec::new();
    let mut on_github = false;
    if let PrRead::Open(facts) = read {
        // Task 18b: a push by someone else on a running take over is found at the read that
        // shows it, before the follow could send a fix round onto their commit.
        match read_head(item, &facts.head_oid) {
            ReadHead::Holds => {}
            ReadHead::Stale => return ReviewRead::Stale,
            ReadHead::Moved => {
                sends.extend(super::super::commands::stop_live(id, item));
                dropped(item, HEAD_MOVED_LEFT, now);
            }
        }
        // Before the card's ask: the lane reads these checks, and a lane row gets no card.
        // A PR closed and opened again has not ended: the archive must not take its item.
        if let Some(review) = item.requested_review.as_mut() {
            review.checks = Some(HeadChecks::of(facts));
            review.pr_ended = false;
        }
        // A lane send is judged by the lane again after the head check (`lane_approval`); a
        // row it drops asks its card below, as any held row.
        sends.extend(lane_approval::after_read(
            id,
            item,
            facts,
            now,
            ctx.write_guard,
        ));
        on_github = review_card::take_review_on_github(item, facts, now);
    }
    let taken_over = item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.taken_over.is_some());
    let ends = review_end(item, read);
    if ends.is_some()
        && let Some(review) = item.requested_review.as_mut()
    {
        review.pending_send = None;
        review.unsent = None;
        review.pr_ended = true;
    }
    let kept = |next: HudState, sends: Vec<Work>, asked: Vec<QuestionId>| {
        if next == *state && sends.is_empty() {
            ReviewRead::Goes
        } else {
            ReviewRead::Took(next, sends, asked)
        }
    };
    let work = match ends {
        None => {
            if on_github {
                super::review_card::close_answered_on_github(&mut next, inbox, id);
            }
            let asked = match read {
                PrRead::Open(facts) => {
                    super::review_card::ask_at_read(&mut next, inbox, id, facts, now)
                }
                PrRead::Merged { .. } | PrRead::Closed => None,
            };
            let mut asked: Vec<QuestionId> = asked.into_iter().collect();
            if let PrRead::Open(facts) = read {
                let (started, work, draft) = super::take_over::at_read(next, inbox, id, facts, ctx);
                next = started;
                sends.extend(work);
                asked.extend(draft);
            }
            return kept(next, sends, asked);
        }
        // A taken-over PR is Jarvis's work on the bot's branch: its merge's follow-up is the
        // follow's (Task 18), on the state that cleared its pending send.
        Some(ReviewEnd::Merged) if taken_over => {
            // The follow ends the item; a draft card left open would ask for an issue on a
            // merged PR, and its answer start a Worker there.
            next.questions.remove(&QuestionId::of_take_over_draft(id));
            return kept(next, sends, Vec::new());
        }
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

/// Each review item's send in flight in `next`, the resumed Board commit's state, made `Lost`
/// (`review_write::lost_at_restart`): its outcome died with the engine, so the resumed read of
/// its PR decides. One the pause of `state` holds has not left and stays. `now` is the commit's.
pub(super) fn sends_lost_at_restart(state: &HudState, next: &mut HudState, now: &Timestamp) {
    for (id, item) in &mut next.items {
        review_write::lost_at_restart(item, send_held(state, id), now);
    }
}

/// At a wake at `now`: a read of each review item's PR whose lost send a read can now decide
/// (`review_write::lost_settles_at`), and a wake at the next such time.
pub(crate) fn lost_wakes(state: &HudState, now: &Timestamp) -> Vec<Work> {
    let mut work = Vec::new();
    let mut next_wake: Option<i64> = None;
    for (id, item) in &state.items {
        let Some(at) = review_write::lost_settles_at(item) else {
            continue;
        };
        if at > now.epoch_millis() {
            next_wake = Some(next_wake.map_or(at, |was| was.min(at)));
        } else if let Some(key) = item.pr_key(id) {
            work.push(Work::ReadPr {
                item: id.clone(),
                key,
            });
        }
    }
    work.extend(next_wake.map(|at| Work::WakeAt {
        at: Timestamp::from_epoch_millis(at),
    }));
    work
}

/// Whether the pause holds a review send of item `id`: it has not left yet.
fn send_held(state: &HudState, id: &ItemId) -> bool {
    state.workspace.paused.as_ref().is_some_and(|paused| {
        paused
            .held
            .iter()
            .any(|work| matches!(work, Work::SubmitReview { item, .. } if item == id))
    })
}

/// What the send of review item `id`'s review (`event` at `commit`) came to (`result`), as
/// `review_write::sent` says (through `lane_approval::sent`, which settles a lane send);
/// nothing for an Item that is gone or no review item.
pub(super) fn review_sent(
    state: &HudState,
    id: &ItemId,
    (commit, event): (&str, ReviewEvent),
    result: &Result<SendOutcome, SendError>,
    now: &Timestamp,
) -> Option<super::Patch> {
    if !state.items.get(id).is_some_and(is_review_item) {
        return None;
    }
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let work = lane_approval::sent(id, item, (commit, event), result, now);
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}
