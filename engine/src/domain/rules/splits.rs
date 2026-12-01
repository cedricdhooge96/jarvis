//! The split rules (issue #37, `split`): an Item another person's open issue blocks is read for
//! the user's part, a part found asks the split card once, and its answer sends the split or
//! leaves the Item waiting for its blocker.
//!
//! - [`reads`] hands out a [`Work::ReadYourPart`] for each Item `blocked` by another person's
//!   issue (`board::blocked_by_another`) with no split card asked yet: at the Board commit, and
//!   at a change that names the Item (a new comment moves its issue).
//! - [`part_read`] asks the card (`split-<item>-<k>`) when the read found a part and the Item is
//!   still so blocked; the Item stays `blocked`, its `next` (the block's why and what ends it)
//!   as it was: the card is an offer, not a wait.
//! - [`answered`] takes the card's answer: Yes (or the user's own text) sends [`Work::Split`],
//!   No writes a line. The writes and the "would …" lines are the poll's and [`landed`]'s.
//! - [`landed`] writes one line per write; a sub-issue opened and linked reads the parent again
//!   ([`Work::ClassifyAgain`]), so it shows as an umbrella once its sub-issue is in the scope.

use std::collections::BTreeMap;

use super::super::board::blocked_by_another;
use super::super::ids::{InboxId, ItemId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::split::{self, Proposal, Said, SplitOrder, SplitWrites, YourPart};
use super::super::{HudState, asked::ask};
use super::{Patch, Work};

/// Whether a split card was asked for Item `id` in `state` (open or answered): it is asked once.
fn asked_before(state: &HudState, id: &ItemId) -> bool {
    state
        .questions
        .iter()
        .any(|(qid, question)| question.item() == Some(id) && split::is_card(qid, question))
}

/// A read of the user's part of each Item of `state` that `only` admits, `blocked` by another
/// person's open issue, with no split card asked yet.
pub(crate) fn reads(state: &HudState, only: impl Fn(&ItemId) -> bool) -> Vec<Work> {
    state
        .items
        .iter()
        .filter(|(id, item)| {
            only(id) && blocked_by_another(item).is_some() && !asked_before(state, id)
        })
        .filter_map(|(id, item)| {
            Some(Work::ReadYourPart {
                item: id.clone(),
                key: item.issue_key()?,
            })
        })
        .collect()
}

/// What the read of Item `id`'s part (`part`) commits at `now`: the split card, when a part
/// was found, the Item is still blocked by another person's issue and no card was asked
/// before; none else (a failed read is the poll's log line, and the next change reads again).
pub(crate) fn part_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    part: Result<&Option<YourPart>, &String>,
    now: &Timestamp,
) -> Option<Patch> {
    let part = part.ok()?.as_ref()?;
    let item = state.items.get(id)?;
    let blocker = blocked_by_another(item)?.to_owned();
    if asked_before(state, id) {
        return None;
    }
    let n = item.n.int()?;
    let proposal = Proposal::of_part(n, &blocker, part);
    let question = split::card((id, n), &blocker, part, &proposal, now);
    let mut next = state.clone();
    let qid = ask(
        &mut next,
        &state.questions,
        inbox,
        &split::card_prefix(id),
        question,
    )?;
    next.items
        .get_mut(id)?
        .add_line(now, split::asked_line(&proposal));
    Some(Patch {
        state: Some(next),
        asked: vec![qid],
        ..Patch::default()
    })
}

/// The answer `said` to Item `id`'s split card, whose proposal is `proposal`, at `now`: Yes or
/// the user's own text sends the split ([`Work::Split`], under the write guard too: the client
/// holds each write and the outcome says "would …"); No leaves the Item waiting for its
/// blocker. None when the Item is gone or has no issue.
pub(crate) fn answered(
    state: &HudState,
    id: &ItemId,
    proposal: &Proposal,
    said: Said,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let parent = item.issue_key()?;
    let proposal = match said {
        Said::No => {
            item.add_line(now, split::kept_line(parent.number));
            return Some(Patch {
                state: Some(next),
                ..Patch::default()
            });
        }
        Said::Yes => proposal.clone(),
        Said::Own(text) => proposal.with_answer(parent.number, &text),
    };
    item.add_line(now, split::splits_line(&proposal.title));
    Some(Patch {
        state: Some(next),
        work: vec![Work::Split(SplitOrder {
            item: id.clone(),
            parent,
            title: proposal.title,
            body: proposal.body,
        })],
        ..Patch::default()
    })
}

/// What a split's `writes` came to for `order`, at `now`: one line per write on the parent
/// Item; a sub-issue opened and linked reads the parent again, so the board shows it as an
/// umbrella once its sub-issue is in the scope.
pub(crate) fn landed(
    state: &HudState,
    order: &SplitOrder,
    writes: &SplitWrites,
    now: &Timestamp,
) -> Option<Patch> {
    let mut next = state.clone();
    let item = next.items.get_mut(&order.item)?;
    for line in writes.lines(order.parent.number, &order.title) {
        item.add_line(now, line);
    }
    let work = if writes.linked() {
        vec![Work::ClassifyAgain {
            item: order.item.clone(),
            key: order.parent.clone(),
        }]
    } else {
        Vec::new()
    };
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}
