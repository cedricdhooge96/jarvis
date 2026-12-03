//! A review dispute's rules (issue #31, `dispute`): the Worker's `FIXED:` with `Dispute R<k>:`
//! blocks asks the dispute cards at once, and their answers end the dispute.
//!
//! - [`disputed`] reads an end's dispute blocks against the review's last round (its record at
//!   [`ReviewStatus::Blocking`], whose blocking findings the round's `[R<k>]` keys name): each
//!   key that names a finding is a dispute; another key is a line, nothing else. An end with a
//!   dispute is no fix round: no Checks, no Review, and no round counted.
//! - [`ask_disputes`] asks one card per dispute (`dispute-<item>-<k>`; an earlier end's cards
//!   that still wait go), the Worker `blocked` at its turn's end, the Item waiting on the cards.
//! - [`answered`] takes one card's ruling. Once each card of the end has one
//!   (`Disputes::settle`), drops alone send the end's commit on (its Checks and its Review: at
//!   the same commit the known findings come back, less the dropped ones, so the review passes
//!   with no new round); an apply or an own answer resumes the Worker's session with the
//!   rulings' `fix: review at` message, which is no review round either.
//! - The Review step reads the waivers where it runs (`review_ran`'s [`read_waivers`]) and the
//!   own answers (an unread one makes the next run a fresh one: `review_work`); every run reads
//!   both as the user's decisions (issue #80, `review_decisions`).

use std::collections::BTreeMap;

use super::super::dispatch::WAITS_FOR_ANSWER;
use super::super::dispute::{self, Dispute, DisputedEnd, Ruling, Settled};
use super::super::flow;
use super::super::flow_step::FlowStep;
use super::super::hold;
use super::super::ids::{InboxId, ItemId, QuestionId, Timestamp};
use super::super::inbox::InboxDoc;
use super::super::item::{Item, WorkerState};
use super::super::review::{Finding, ReviewStatus};
use super::super::step_strip::enter_step;
use super::super::worker::{ThreadKey, sha12};
use super::super::{HudState, asked::ask};
use super::{Patch, WorkContext, resume_for_checks, set_worker_state, step_block, to_checks_at};

/// The disputes of an end found in the review's last round: each its key, the finding and the
/// Worker's reason; with the commit the findings were found at.
pub(super) struct Found {
    /// The commit the review found the findings at.
    pub reviewed: String,
    /// Each dispute: its key, its finding, the Worker's reason.
    pub disputes: Vec<(String, Finding, String)>,
}

/// The disputes of `item`'s end (its `Dispute <key>:` blocks `blocks`) that name a blocking
/// finding of the review's last round, each key that names none a line on `item`; none when no
/// block names one (the end goes on as any `FIXED:`).
pub(super) fn disputed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &mut Item,
    blocks: &[(ThreadKey, String)],
    now: &Timestamp,
) -> Option<Found> {
    if blocks.is_empty() {
        return None;
    }
    let record = item
        .review
        .as_ref()
        .filter(|record| record.status == ReviewStatus::Blocking);
    let blocking = record
        .map(|record| record.blocking(&flow::of_item(state, inbox, item).review()))
        .unwrap_or_default();
    let reviewed = record.map(|record| record.sha.clone());
    let mut disputes = Vec::new();
    let mut unknown = Vec::new();
    for (key, reason) in blocks {
        match dispute::finding_of(key, &blocking) {
            Some(finding) => disputes.push((key.to_string(), finding.clone(), reason.clone())),
            None => unknown.push(dispute::unknown_line(&key.to_string())),
        }
    }
    for line in unknown {
        item.add_line(now, line);
    }
    let reviewed = reviewed.filter(|_| !disputes.is_empty())?;
    Some(Found { reviewed, disputes })
}

/// The dispute cards of Item `id`'s end at `sha` (`found`), asked in `next` (`state` the state
/// before): an earlier end's cards that still wait go, one card per dispute, each a line
/// "the worker disputes R<k>: <finding>", the Item's `next` [`WAITS_FOR_ANSWER`] and its Worker
/// `blocked` (its turn ended: the session is kept for the rulings).
pub(super) fn ask_disputes(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, next): (&ItemId, &mut HudState),
    (sha, found): (&str, Found),
    now: &Timestamp,
) -> Option<Vec<QuestionId>> {
    next.questions.retain(|qid, asked| {
        !(dispute::is_card(qid, asked)
            && asked.item() == Some(id)
            && !hold::answered(qid, asked, inbox))
    });
    let mut asked = Vec::new();
    let mut disputes = Vec::new();
    for (key, finding, reason) in found.disputes {
        let question = dispute::card(id, &finding, &reason, &found.reviewed, now);
        let qid = ask(
            next,
            &state.questions,
            inbox,
            &dispute::card_prefix(id),
            question,
        )?;
        disputes.push(Dispute {
            key,
            finding,
            reason,
            question: qid.clone(),
            ruling: None,
        });
        asked.push(qid);
    }
    let item = next.items.get_mut(id)?;
    for dispute in &disputes {
        item.add_line(now, dispute::disputed_line(&dispute.key, &dispute.finding));
    }
    item.disputes.end = Some(DisputedEnd {
        sha: sha12(sha).to_owned(),
        reviewed: found.reviewed,
        disputes,
    });
    set_worker_state(item, WorkerState::Blocked);
    item.next = Some(WAITS_FOR_ANSWER.to_owned());
    Some(asked)
}

/// The user's `ruling` on Item `id`'s dispute card `question`; none when the card no longer
/// waits (an answer before it, a newer end's cards, a skip).
///
/// While another card of the end waits: the ruling is kept, its line written, nothing else.
/// Once every card has one ([`Disputes::settle`](dispute::Disputes::settle)): drops alone send
/// the end's commit to its Checks and its Review ([`to_checks_at`]); else the Worker's session
/// resumes with the rulings ([`resume_for_checks`], at [`FlowStep::FixRound`]: no review round
/// counted), or, with no session to resume, the Item blocks with the first finding sent back.
pub(crate) fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, question): (&ItemId, &QuestionId),
    ruling: Ruling,
    ctx: &WorkContext<'_>,
) -> Option<Patch> {
    let now = ctx.wake.now;
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    let waiting = item.disputes.waiting(question)?;
    let line = dispute::ruled_line(&waiting.key, &ruling);
    waiting.ruling = Some(ruling);
    item.add_line(now, line);
    let work = match item.disputes.settle() {
        None => Vec::new(),
        Some(Settled::GoesOn { sha }) => {
            to_checks_at(state, inbox, (id, item), &sha, (ctx.write_guard, now))
        }
        Some(Settled::ToTheWorker { text }) => {
            if let Some(work) = resume_for_checks(id, item, text, now) {
                enter_step(item, Some(FlowStep::FixRound), now);
                work
            } else {
                step_block(item, dispute::NO_SESSION, now);
                Vec::new()
            }
        }
    };
    Some(Patch {
        state: Some(next),
        work,
        ..Patch::default()
    })
}

/// The waivers in force on `item` at the reviewed commit `sha`, after a run that read them
/// (`read`; none: a known result or a run that read none), each newly changed one a line; and
/// the user's own answers marked read once reviewers ran (`ran`): they stay, as decisions.
pub(super) fn read_waivers(
    item: &mut Item,
    sha: &str,
    (read, ran): (Option<Vec<dispute::Waiver>>, bool),
    now: &Timestamp,
) -> Vec<dispute::Waiver> {
    let (in_force, changed) = item.disputes.read_at(sha, read);
    for finding in &changed {
        item.add_line(now, dispute::changed_line(finding));
    }
    if ran {
        for note in &mut item.disputes.answers {
            note.read = true;
        }
    }
    in_force
}
