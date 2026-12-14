//! The review write of a review item (the Review desk): the one enum for the three review
//! events, a review's line thread, and the send in flight. Every review send takes one path:
//! the answer (or Automatic) stores a [`PendingSend`] ([`ask_send`]), a PR read checks the head
//! ([`at_read`]), and only then the review goes out, once ([`sent`] takes what came of it).
//! At that send each thread outside the diff lines a deep review read of that commit goes into
//! the text (`deep_review::fit_threads`): one such thread makes GitHub post nothing.
//!
//! `addPullRequestReview` is not safe to repeat, so a send is never tried twice: an answer lost
//! after the request left, and an engine restart while the send was in flight ([`lost_at_restart`]),
//! make the send `Lost`, and a complete PR read decides from the user's own review on GitHub:
//! one GitHub took after the send left is the verdict; none, in a read fetched
//! [`LOST_SETTLE_MS`] after it left, is "not sent". A send that is not sent (or that the write
//! guard held) keeps its text in `RequestedReview.unsent`, and nothing sends it by itself: the
//! Review card is asked again with it (`review_card::due`). While the send is `Sending` its
//! outcome is still to come, so a read decides nothing of it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::deep_review::fit_threads;
use super::pr_facts::{PrFacts, ReviewState};
use super::review_items::SentVerdict;
use super::rules::Work;
use super::{Item, ItemId, PrNodeId, Timestamp};

/// The line of an Approve that was not sent because the PR's head moved after the read: an
/// approval only ever names the head the user read.
pub(crate) const HEAD_MOVED: &str = "head moved after the read: not approved";

/// The line of a Comment or a Request changes that was not sent because the PR's head moved
/// after the read.
pub(crate) const HEAD_MOVED_NOT_SENT: &str = "head moved after the read: not sent";

/// The line of a send whose answer did not come back after the request left.
pub(crate) const SEND_LOST: &str = "the answer of GitHub was lost: the next read decides";

/// The line of a lost send that a settled read found no review of.
pub(crate) const LOST_NOT_FOUND: &str = "GitHub holds no review of the lost send: it was not sent";

/// The line of a confirmed send whose write guard is not the one it was confirmed under: a
/// confirm under the guard was a "would", and one without it never becomes a "would".
pub(crate) const GUARD_CHANGED: &str = "the write guard changed since the confirm: not sent";

/// How far GitHub's clock may run behind the engine's: a review GitHub stamps up to this long
/// before the send left is still taken as that send's. Wider than any sane skew, and still far
/// shorter than the time a user takes to read a PR and review it by hand.
pub(crate) const CLOCK_TOLERANCE_MS: i64 = 2 * 60 * 1000;

/// How long after a lost send left a read must be fetched before its "no review" is believed:
/// GitHub's reads can lag a write it took, so an earlier read decides nothing.
pub(crate) const LOST_SETTLE_MS: i64 = 60 * 1000;

/// What a review says. The quick read's proposal, the sent verdict, the deep review's draft and
/// the Review card's answers all use it, so one word means one thing on every path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReviewEvent {
    /// Approve the PR at the reviewed commit.
    Approve,
    /// Ask for changes before a merge.
    RequestChanges,
    /// Comment without a verdict.
    Comment,
}

/// The side of the diff a thread is on. Only the new side: a review comments on the code the
/// PR brings, and a thread on a removed line has no head line to stay on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DiffSide {
    /// The PR's head.
    Right,
}

/// One comment of a review on a line of the PR's diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewThread {
    /// The file, from the repository's root.
    pub path: String,
    /// The line in that file at the head.
    pub line: u32,
    /// The side of the diff.
    pub side: DiffSide,
    /// What the comment says.
    pub body: String,
}

/// Where a send in flight stands: an engine restart in `Sending` cannot know whether GitHub
/// took the review, so one PR read decides instead of a second try.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendPhase {
    /// The user (or Automatic) said send; the head is not read yet.
    Confirmed,
    /// The one try went out, and its outcome is still to come.
    Sending,
    /// The try went out and its outcome will not come (its answer was lost, or the engine
    /// restarted while it went): the next complete PR read decides.
    Lost,
}

/// Engine-only: a review the user confirmed and the engine has not sent yet. It holds the
/// user's text, so it never reaches the HUD or a paired device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of the send read on its own path: the lane re-check, \
              Automatic's re-check at Resume, a draft's commit, the guard at the confirm"
)]
pub struct PendingSend {
    /// The full oid of the commit the review is for.
    pub head: String,
    /// What the review says.
    pub event: ReviewEvent,
    /// The review's text.
    pub body: String,
    /// Its line comments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<ReviewThread>,
    /// Where the send stands.
    pub phase: SendPhase,
    /// The fast lane's batch approval sent it, so the lane is checked again at the read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lane: bool,
    /// Automatic sent this lane approval, with no press: it goes only while the repository's
    /// Send review step is still Automatic, so a switch back to Ask me during the pause stops
    /// it at Resume (`lane_approval::at_resume`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    /// A deep review's draft: its Comment or Request changes still goes at the commit that was
    /// reviewed after the head moved (the draft is tied to that commit), an Approve does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    /// The write guard was on at the confirm. A send confirmed under the guard was only ever a
    /// "would", so an engine without the guard never sends it by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guarded: bool,
    /// When the send moved to `Sending`: the earliest its request can have left. Only an engine
    /// restart's `Lost` send, whose outcome never came, is bounded by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sending_at: Option<Timestamp>,
    /// When its request left, as the work layer stamped it right before sending (after the
    /// pause, the account and the rate-limit waits): a lost answer's send is decided only from
    /// a review GitHub took after it, and only from a read fetched well after it
    /// ([`LOST_SETTLE_MS`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_at: Option<Timestamp>,
    /// When the send became `Lost`: an engine restart's lost send has no time it left, and its
    /// request left before this, so a read waits [`LOST_SETTLE_MS`] after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_at: Option<Timestamp>,
}

/// What a review send came to on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// GitHub took the review: the commit it put it on and when, as its answer says.
    Sent {
        /// The full oid GitHub put the review on.
        commit: String,
        /// GitHub's `submittedAt`; none when the answer did not carry it.
        at: Option<Timestamp>,
        /// The engine's clock as the request left.
        left_at: Timestamp,
    },
    /// The write guard logged it and sent nothing.
    Guarded,
}

/// Why a review was not sent, or may not have been.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// The head moved between the rules' read and the send: an Approve is never sent.
    HeadMoved,
    /// GitHub refused the review (or its head read failed for good): its words.
    Refused(String),
    /// The request left and its answer did not come back: GitHub may hold the review.
    Lost {
        /// Why.
        reason: String,
        /// The engine's clock as the request left, after every wait: what bounds the user's
        /// review that can be this send's, and when a read may say it is not there.
        left_at: Timestamp,
    },
}

/// The tense of a review's history line.
#[derive(Debug, Clone, Copy)]
enum Tense {
    Sending,
    Sent,
    Would,
}

/// The history line of a review `event` on PR #`number` at `commit`, in `tense`.
fn review_line(tense: Tense, event: ReviewEvent, number: u32, commit: &str) -> String {
    let verb = match (tense, event) {
        (Tense::Sending, ReviewEvent::Approve) => "approving",
        (Tense::Sending, ReviewEvent::RequestChanges) => "asking for changes on",
        (Tense::Sending, ReviewEvent::Comment) => "commenting on",
        (Tense::Sent, ReviewEvent::Approve) => "approved",
        (Tense::Sent, ReviewEvent::RequestChanges) => "asked for changes on",
        (Tense::Sent, ReviewEvent::Comment) => "commented on",
        (Tense::Would, ReviewEvent::Approve) => "would approve",
        (Tense::Would, ReviewEvent::RequestChanges) => "would ask for changes on",
        (Tense::Would, ReviewEvent::Comment) => "would comment on",
    };
    format!("{verb} PR #{number} at {}", head12(commit))
}

/// The line of an approval GitHub put on `commit`, not on the head the user approved.
#[must_use]
pub(crate) fn approval_elsewhere(commit: &str) -> String {
    format!(
        "GitHub put the approval on {}: nothing merges",
        head12(commit)
    )
}

/// The line of a review GitHub refused, with its first error.
#[must_use]
pub(crate) fn not_sent(reason: &str) -> String {
    format!("could not send the review: {reason}")
}

fn head12(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

/// The review verdict GitHub's review `state` says; none for a pending or dismissed one.
#[must_use]
pub(crate) fn event_of(state: ReviewState) -> Option<ReviewEvent> {
    match state {
        ReviewState::Approved => Some(ReviewEvent::Approve),
        ReviewState::ChangesRequested => Some(ReviewEvent::RequestChanges),
        ReviewState::Commented => Some(ReviewEvent::Comment),
        ReviewState::Pending | ReviewState::Dismissed => None,
    }
}

/// Stores `send` as review item `id`'s (`item`) pending send, confirmed under the write guard
/// when `guarded`, and asks for a read of its PR: the node id and the head the review goes at
/// come from that read, never from the answer. Nothing when the item has no PR, or while a send
/// of it is `Sending` or `Lost` (that send stays).
pub(crate) fn ask_send(
    id: &ItemId,
    item: &mut Item,
    mut send: PendingSend,
    guarded: bool,
) -> Vec<Work> {
    let Some(key) = item.pr_key(id) else {
        return Vec::new();
    };
    let Some(review) = item.requested_review.as_mut() else {
        return Vec::new();
    };
    // A send that left is decided by its outcome or a read; a second confirm now could send
    // the review twice.
    if review
        .pending_send
        .as_ref()
        .is_some_and(|was| was.phase != SendPhase::Confirmed)
    {
        return Vec::new();
    }
    send.phase = SendPhase::Confirmed;
    send.guarded = guarded;
    send.sending_at = None;
    send.left_at = None;
    send.lost_at = None;
    review.pending_send = Some(send);
    review.unsent = None;
    vec![Work::ReadPr {
        item: id.clone(),
        key,
    }]
}

/// What review item `id`'s (`item`) pending send does at a complete read `facts` of its PR, in
/// an engine whose write guard is `guarded`.
///
/// - `Confirmed`: confirmed under another write guard, it is not sent; at the read head (or,
///   for a deep review's Comment or Request changes, at the commit it reviewed) it becomes
///   [`Work::SubmitReview`] with the read's node id, its phase `Sending`, `sending_at` now and its
///   line; a moved head is not sent. A send not sent keeps its text in `unsent`.
/// - `Sending`: its outcome is still to come; the read decides nothing.
/// - `Lost` (an answer lost, or an engine restart while it went): unless the read has no
///   login, [`lost_read`] decides. Nothing is sent either way; a read too early to say "not
///   found" wakes the engine for a later read ([`Work::WakeAt`]).
pub(crate) fn at_read(
    id: &ItemId,
    item: &mut Item,
    facts: &PrFacts,
    now: &Timestamp,
    guarded: bool,
) -> Option<Work> {
    let key = item.pr_key(id)?;
    let review = item.requested_review.as_mut()?;
    let send = review.pending_send.as_mut()?;
    let line = match send.phase {
        SendPhase::Confirmed if send.guarded != guarded => {
            review.unsent = review.pending_send.take();
            GUARD_CHANGED.to_owned()
        }
        SendPhase::Confirmed => {
            let at_head = send.head == facts.head_oid;
            let drafted = send.draft && send.event != ReviewEvent::Approve;
            if at_head || drafted {
                send.phase = SendPhase::Sending;
                send.sending_at = Some(now.clone());
                // A deep review's lines are of the commit it read: at any other commit they
                // say nothing, and a thread outside the diff fails the whole review.
                let lines = review
                    .deep
                    .as_ref()
                    .filter(|deep| deep.head == send.head)
                    .and_then(|deep| deep.diff_lines.as_ref());
                let (body, threads) = fit_threads(&send.body, &send.threads, lines);
                let work = Work::SubmitReview {
                    item: id.clone(),
                    key: key.clone(),
                    pr: PrNodeId::new(facts.id.clone()),
                    commit: send.head.clone(),
                    event: send.event,
                    body,
                    threads,
                    draft: send.draft,
                };
                let line = review_line(Tense::Sending, send.event, key.number, &send.head);
                item.add_line(now, line);
                return Some(work);
            }
            let line = moved_line(send.event);
            review.unsent = review.pending_send.take();
            line.to_owned()
        }
        SendPhase::Sending => return None,
        SendPhase::Lost if facts.me.is_none() => return None,
        SendPhase::Lost => match lost_read(send, facts) {
            LostRead::Found { commit, at } => {
                let line = review_line(Tense::Sent, send.event, key.number, &commit);
                review.verdict = Some(SentVerdict {
                    event: send.event,
                    commit,
                    at: Some(at),
                    on_github: false,
                });
                review.pending_send = None;
                line
            }
            LostRead::NotFound => {
                review.unsent = review.pending_send.take();
                LOST_NOT_FOUND.to_owned()
            }
            LostRead::TooEarly { until } => return Some(Work::WakeAt { at: until }),
        },
    };
    item.add_line(now, line);
    None
}

/// The moved head's line for a review saying `event`.
fn moved_line(event: ReviewEvent) -> &'static str {
    if event == ReviewEvent::Approve {
        HEAD_MOVED
    } else {
        HEAD_MOVED_NOT_SENT
    }
}

/// What a read says of a lost send.
#[derive(Debug, PartialEq, Eq)]
enum LostRead {
    /// The user's review that is the send's: at its commit, saying its event, submitted at
    /// `at`.
    Found { commit: String, at: Timestamp },
    /// No review of the send, in a read fetched long enough after it left.
    NotFound,
    /// No review yet, and the read is too early to believe that: read again at `until`.
    TooEarly { until: Timestamp },
}

/// What `facts` say of the lost `send`. Its review is the user's latest at the send's commit,
/// saying its event, that GitHub submitted no earlier than the request left (`left_at`, else
/// for a restart's send the earliest it can have: `sending_at`) less [`CLOCK_TOLERANCE_MS`]: an
/// older review of the same head and event is the user's own, not this send's. "Not found"
/// needs a read fetched [`LOST_SETTLE_MS`] after the request left (else after it became
/// `Lost`, the latest it can have left). A send with neither time (stored before it had one)
/// has nothing to wait for, and no review is ever taken as its.
fn lost_read(send: &PendingSend, facts: &PrFacts) -> LostRead {
    let left = send
        .left_at
        .as_ref()
        .or(send.sending_at.as_ref())
        .map(Timestamp::epoch_millis);
    let found = facts.my_review.as_ref().filter(|mine| {
        mine.commit == send.head
            && event_of(mine.state) == Some(send.event)
            && mine
                .submitted_at
                .as_ref()
                .zip(left)
                .is_some_and(|(at, left)| at.epoch_millis() >= left - CLOCK_TOLERANCE_MS)
    });
    if let Some((mine, at)) = found.and_then(|mine| Some((mine, mine.submitted_at.clone()?))) {
        return LostRead::Found {
            commit: mine.commit.clone(),
            at,
        };
    }
    let Some(settled) = settles_at(send) else {
        return LostRead::NotFound;
    };
    if facts
        .fetched_at
        .as_ref()
        .is_some_and(|fetched| fetched.epoch_millis() >= settled)
    {
        LostRead::NotFound
    } else {
        LostRead::TooEarly {
            until: Timestamp::from_epoch_millis(settled),
        }
    }
}

/// When review item `item`'s lost send can next be decided: none while it is not `Lost`, or
/// has no time it left (any read decides it).
#[must_use]
pub(crate) fn lost_settles_at(item: &Item) -> Option<i64> {
    let send = item.requested_review.as_ref()?.pending_send.as_ref()?;
    (send.phase == SendPhase::Lost)
        .then(|| settles_at(send))
        .flatten()
}

/// When a read may say lost `send` is not there: [`LOST_SETTLE_MS`] after the latest its
/// request can have left.
fn settles_at(send: &PendingSend) -> Option<i64> {
    send.left_at
        .as_ref()
        .or(send.lost_at.as_ref())
        .map(|left| left.epoch_millis() + LOST_SETTLE_MS)
}

/// Review item `item`'s sends dropped at the item's end: a text that was not sent asks no card
/// any more, and a confirmed send whose read has not come is never sent. A later batch that
/// lists the PR again would otherwise send it with no new confirm, and a held send left
/// `Sending` would refuse every new answer. A send already on its way still writes its line
/// (`sent` takes an outcome with no pending send).
pub(crate) fn forget_sends(item: &mut Item) {
    if let Some(review) = item.requested_review.as_mut() {
        review.pending_send = None;
        review.unsent = None;
    }
}

/// Marks review item `item`'s send in flight `Lost` at an engine restart: its outcome died with
/// the engine, so the resumed read decides. A send the pause holds (`held`) has not left, and
/// stays `Sending` until Resume hands it out. `now` is the latest its request can have left.
pub(crate) fn lost_at_restart(item: &mut Item, held: bool, now: &Timestamp) {
    let send = item
        .requested_review
        .as_mut()
        .and_then(|review| review.pending_send.as_mut());
    if let Some(send) = send.filter(|send| send.phase == SendPhase::Sending && !held) {
        send.phase = SendPhase::Lost;
        send.lost_at = Some(now.clone());
    }
}

/// What review item `id`'s (`item`) send of `event` at `commit` came to (`result`), taken only
/// when its pending send is that send in flight: the verdict and its line when GitHub took it,
/// its "would" line once per head and event under the write guard (the text kept in `unsent`,
/// so the card is asked again and nothing goes by itself), the moved head's or GitHub's words
/// otherwise (the text kept in `unsent` too), each with no verdict and the pending send cleared. A lost answer makes the send `Lost` and reads the PR again: a read decides
/// ([`at_read`]), so the review is never sent twice. An outcome no pending send matches (a
/// send the item no longer holds) writes its one line and nothing else.
pub(crate) fn sent(
    id: &ItemId,
    item: &mut Item,
    (commit, event): (&str, ReviewEvent),
    result: &Result<SendOutcome, SendError>,
    now: &Timestamp,
) -> Vec<Work> {
    let Some(key) = item.pr_key(id) else {
        return Vec::new();
    };
    let Some(review) = item.requested_review.as_mut() else {
        return Vec::new();
    };
    let matched = review.pending_send.as_ref().is_some_and(|send| {
        send.head == commit && send.event == event && send.phase != SendPhase::Confirmed
    });
    let line = match result {
        Ok(SendOutcome::Sent { .. }) => review_line(Tense::Sent, event, key.number, commit),
        Ok(SendOutcome::Guarded) => {
            // The guard's "would" is no send: the text waits on the card asked again (F15).
            if matched {
                review.unsent = review.pending_send.take();
            }
            let line = review_line(Tense::Would, event, key.number, commit);
            item.add_once(now, line, None);
            return Vec::new();
        }
        Err(SendError::HeadMoved) => moved_line(event).to_owned(),
        Err(SendError::Refused(reason)) => not_sent(reason),
        Err(SendError::Lost { .. }) => SEND_LOST.to_owned(),
    };
    if !matched {
        item.add_line(now, line);
        return Vec::new();
    }
    let mut lines = vec![line];
    let mut work = Vec::new();
    match result {
        Ok(SendOutcome::Sent {
            commit: put_on, at, ..
        }) => {
            review.pending_send = None;
            review.unsent = None;
            review.verdict = Some(SentVerdict {
                event,
                commit: put_on.clone(),
                at: at.clone(),
                on_github: false,
            });
            match event {
                ReviewEvent::Approve if put_on == commit => {
                    review.approved_head = Some(put_on.clone());
                }
                ReviewEvent::Approve => {
                    review.approved_head = None;
                    lines.push(approval_elsewhere(put_on));
                }
                ReviewEvent::RequestChanges => review.approved_head = None,
                ReviewEvent::Comment => {}
            }
        }
        Ok(SendOutcome::Guarded) => {}
        Err(SendError::HeadMoved | SendError::Refused(_)) => {
            review.unsent = review.pending_send.take();
        }
        Err(SendError::Lost { left_at, .. }) => {
            if let Some(send) = review.pending_send.as_mut() {
                send.phase = SendPhase::Lost;
                send.left_at = Some(left_at.clone());
                send.lost_at = Some(now.clone());
            }
            work.push(Work::ReadPr {
                item: id.clone(),
                key,
            });
        }
    }
    for line in lines {
        item.add_line(now, line);
    }
    work
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::deep_review::diff_lines;
    use crate::domain::pr_facts::PrRead;
    use crate::domain::pr_facts::examples::read_of_edited_case;
    use crate::domain::review_items::{DeepReview, DeepState};

    /// The head of the shared case "ready to merge", the facts below.
    const HEAD: &str = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";
    const MOVED: &str = "4444444444444444444444444444444444444444";

    fn now() -> Timestamp {
        Timestamp::new("2026-12-10T10:00:00.000Z").unwrap()
    }

    fn id() -> ItemId {
        ItemId::new("acme-api-482").unwrap()
    }

    fn review_item() -> Item {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap()
    }

    /// The case's read with the user's (`dev-a`) own review `state` at `commit`, if any.
    fn facts(mine: Option<(&str, &str)>) -> PrFacts {
        let read = read_of_edited_case("ready to merge", |pr| {
            if let Some((state, commit)) = mine {
                pr["latestReviews"]["nodes"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({
                        "state": state, "submittedAt": "2026-12-10T09:59:00.000Z",
                        "author": {"login": "dev-a", "__typename": "User", "id": "U_dev_a"},
                        "commit": {"oid": commit},
                    }));
            }
        });
        let PrRead::Open(facts) = read else {
            panic!("an open read")
        };
        *facts
    }

    fn send(event: ReviewEvent, phase: SendPhase) -> PendingSend {
        PendingSend {
            head: HEAD.to_owned(),
            event,
            body: "Looks right.".to_owned(),
            threads: Vec::new(),
            phase,
            lane: false,
            automatic: false,
            draft: false,
            guarded: false,
            sending_at: (phase != SendPhase::Confirmed).then(left),
            left_at: (phase == SendPhase::Lost).then(left),
            lost_at: (phase == SendPhase::Lost).then(left),
        }
    }

    /// When the sends below left: a minute before [`now`].
    fn left() -> Timestamp {
        Timestamp::new("2026-12-10T09:59:00.000Z").unwrap()
    }

    /// The read `facts` fetched at `at`.
    fn fetched(mut facts: PrFacts, at: &str) -> PrFacts {
        facts.fetched_at = Some(Timestamp::new(at).unwrap());
        facts
    }

    /// A read fetched well after [`LOST_SETTLE_MS`], with the user's review `mine`.
    fn settled(mine: Option<(&str, &str)>) -> PrFacts {
        fetched(facts(mine), "2026-12-10T10:05:00.000Z")
    }

    fn with_send(send: PendingSend) -> Item {
        let mut item = review_item();
        item.requested_review.as_mut().unwrap().pending_send = Some(send);
        item
    }

    fn pending(item: &Item) -> Option<&PendingSend> {
        item.requested_review
            .as_ref()
            .unwrap()
            .pending_send
            .as_ref()
    }

    /// The user's send reads the PR first: no review goes out from the answer itself.
    #[test]
    fn a_send_reads_the_pr_before_it_goes() {
        let mut item = review_item();

        let work = ask_send(
            &id(),
            &mut item,
            send(ReviewEvent::Comment, SendPhase::Sending),
            false,
        );

        assert!(matches!(work.as_slice(), [Work::ReadPr { key, .. }] if key.number == 482));
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Confirmed);
    }

    /// A confirmed send at the read head goes out once, at that head, with the read's node id.
    #[test]
    fn a_confirmed_send_at_the_read_head_is_submitted_once() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Confirmed));

        let work = at_read(&id(), &mut item, &facts(None), &now(), false);

        let Some(Work::SubmitReview {
            commit, event, pr, ..
        }) = work
        else {
            panic!("{work:?}")
        };
        assert_eq!((commit.as_str(), event), (HEAD, ReviewEvent::Approve));
        assert_eq!(pr.as_str(), facts(None).id);
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Sending);
        assert!(item.newest_line_is("approving PR #482 at a1b2c3d4e5f6"));
        assert_eq!(
            at_read(&id(), &mut item, &facts(None), &now(), false),
            None,
            "a second read sends nothing"
        );
    }

    /// The write guard held the send: its outcome clears the send, so no later read (the guard
    /// lifted) sends it by itself.
    #[test]
    fn a_review_the_guard_held_is_not_sent_when_the_guard_lifts() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Confirmed));
        at_read(&id(), &mut item, &facts(None), &now(), false).unwrap();

        sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Approve),
            &Ok(SendOutcome::Guarded),
            &now(),
        );
        let later = at_read(&id(), &mut item, &facts(None), &now(), false);

        assert_eq!(later, None);
        assert_eq!(pending(&item), None);
        assert!(item.newest_line_is("would approve PR #482 at a1b2c3d4e5f6"));
        assert_eq!(item.requested_review.as_ref().unwrap().verdict, None);
    }

    /// An engine restart while the send went: the send is lost, and whatever the read says,
    /// it sends nothing again.
    #[test]
    fn a_send_in_flight_at_a_restart_is_not_sent_again() {
        for mine in [None, Some(("COMMENTED", HEAD)), Some(("APPROVED", MOVED))] {
            let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));
            lost_at_restart(&mut item, false, &now());
            assert_eq!(pending(&item).unwrap().phase, SendPhase::Lost);

            let work = at_read(&id(), &mut item, &settled(mine), &now(), false);

            assert_eq!(work, None, "{mine:?}");
            assert_eq!(pending(&item), None, "the read decided: {mine:?}");
        }
    }

    /// While the send's outcome is still to come, a read (the poll's, a second `ReadPr`)
    /// decides nothing of it: GitHub may not show the review yet.
    #[test]
    fn a_read_while_the_send_goes_decides_nothing() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));

        let work = at_read(&id(), &mut item, &facts(None), &now(), false);

        assert_eq!(work, None);
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Sending);
        assert_eq!(item.requested_review.as_ref().unwrap().unsent, None);
    }

    /// Sent, guarded, the head moved, refused: each clears the pending send. A lost answer
    /// keeps it in flight for the next read, which clears it as it decides.
    #[test]
    fn every_outcome_clears_the_pending_send() {
        let outcomes = [
            Ok(SendOutcome::Sent {
                commit: HEAD.to_owned(),
                at: None,
                left_at: now(),
            }),
            Ok(SendOutcome::Guarded),
            Err(SendError::HeadMoved),
            Err(SendError::Refused(
                "Review Can not approve your own pull request".to_owned(),
            )),
        ];
        for outcome in outcomes {
            let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));
            sent(
                &id(),
                &mut item,
                (HEAD, ReviewEvent::Approve),
                &outcome,
                &now(),
            );
            assert_eq!(pending(&item), None, "{outcome:?}");
        }

        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));
        let lost = Err(SendError::Lost {
            reason: "GitHub is unreachable".to_owned(),
            left_at: left(),
        });
        let reads = sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Approve),
            &lost,
            &now(),
        );
        assert!(
            matches!(reads.as_slice(), [Work::ReadPr { .. }]),
            "{reads:?}"
        );
        assert!(item.newest_line_is(SEND_LOST));
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Lost);

        at_read(&id(), &mut item, &settled(None), &now(), false);
        assert_eq!(pending(&item), None);
    }

    /// A moved head: an Approve is not sent, and nor is a Comment of the head the user read.
    #[test]
    fn a_moved_head_clears_the_send_with_no_verdict() {
        for (event, line) in [
            (ReviewEvent::Approve, HEAD_MOVED),
            (ReviewEvent::Comment, HEAD_MOVED_NOT_SENT),
        ] {
            let mut confirmed = send(event, SendPhase::Confirmed);
            confirmed.head = MOVED.to_owned();
            let mut item = with_send(confirmed);

            let work = at_read(&id(), &mut item, &facts(None), &now(), false);

            assert_eq!(work, None);
            assert_eq!(pending(&item), None);
            assert!(item.newest_line_is(line));
            assert_eq!(item.requested_review.as_ref().unwrap().verdict, None);
        }
    }

    /// A deep review's draft is tied to the commit it reviewed: its Comment still goes there
    /// after a push, its Approve does not.
    #[test]
    fn a_drafts_comment_goes_at_the_reviewed_commit_after_a_push() {
        let mut drafted = send(ReviewEvent::Comment, SendPhase::Confirmed);
        drafted.head = MOVED.to_owned();
        drafted.draft = true;
        let mut item = with_send(drafted);

        let work = at_read(&id(), &mut item, &facts(None), &now(), false);

        assert!(matches!(work, Some(Work::SubmitReview { commit, .. }) if commit == MOVED));
    }

    /// The diff lines a deep review read are of its own commit: a send at another head (a
    /// stale Approve's text asked again on a newer card) sends no thread, each goes into its
    /// text.
    #[test]
    fn a_send_at_another_head_than_the_deep_reviews_sends_no_thread() {
        let mut other = send(ReviewEvent::Comment, SendPhase::Confirmed);
        other.threads = vec![ReviewThread {
            path: "src/lib.rs".to_owned(),
            line: 12,
            side: DiffSide::Right,
            body: "Important: The error is dropped.".to_owned(),
        }];
        let mut item = with_send(other);
        item.requested_review.as_mut().unwrap().deep = Some(DeepReview {
            head: MOVED.to_owned(),
            state: DeepState::Ready,
            draft: None,
            qa: None,
            worktree: "gh-482-deep".to_owned(),
            machine: None,
            diff_lines: Some(diff_lines(
                "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n\
                 @@ -1,30 +1,30 @@\n",
            )),
        });

        let work = at_read(&id(), &mut item, &facts(None), &now(), false);

        let Some(Work::SubmitReview { body, threads, .. }) = work else {
            panic!("a send: {work:?}")
        };
        assert_eq!(threads, []);
        assert_eq!(
            body,
            "Looks right.\n\nsrc/lib.rs:12: Important: The error is dropped."
        );
    }

    /// A send the pause holds has not left: a restart does not make it lost.
    #[test]
    fn a_held_send_is_not_lost_at_a_restart() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));

        lost_at_restart(&mut item, true, &now());

        assert_eq!(pending(&item).unwrap().phase, SendPhase::Sending);
    }

    fn unsent(item: &Item) -> Option<&PendingSend> {
        item.requested_review.as_ref().unwrap().unsent.as_ref()
    }

    /// A send confirmed under the write guard was a "would": an engine without the guard does
    /// not send it, nor does a guarded engine send one confirmed without it. Its text stays.
    #[test]
    fn a_send_confirmed_under_another_guard_is_not_sent() {
        for (confirmed_guarded, now_guarded) in [(true, false), (false, true)] {
            let mut confirmed = send(ReviewEvent::Approve, SendPhase::Confirmed);
            confirmed.guarded = confirmed_guarded;
            let mut item = with_send(confirmed);

            let work = at_read(&id(), &mut item, &facts(None), &now(), now_guarded);

            assert_eq!(work, None);
            assert_eq!(pending(&item), None);
            assert_eq!(unsent(&item).unwrap().body, "Looks right.");
            assert!(item.newest_line_is(GUARD_CHANGED));
        }
    }

    /// The guard a send is confirmed under is stored with it.
    #[test]
    fn a_confirm_stores_its_write_guard() {
        let mut item = review_item();

        ask_send(
            &id(),
            &mut item,
            send(ReviewEvent::Comment, SendPhase::Confirmed),
            true,
        );

        assert!(pending(&item).unwrap().guarded);
    }

    /// A second confirm while a send went (or was lost) sends nothing and leaves that send.
    #[test]
    fn a_confirm_while_a_send_is_in_flight_is_refused() {
        for phase in [SendPhase::Sending, SendPhase::Lost] {
            let mut item = with_send(send(ReviewEvent::Approve, phase));
            let mut again = send(ReviewEvent::Comment, SendPhase::Confirmed);
            again.body = "Another text.".to_owned();

            let work = ask_send(&id(), &mut item, again, false);

            assert_eq!(work, Vec::new(), "{phase:?}");
            let kept = pending(&item).unwrap();
            assert_eq!((kept.event, kept.phase), (ReviewEvent::Approve, phase));
        }
    }

    /// A lost answer's send keeps the moment its request left, as the work layer stamped it,
    /// not the read that moved it to `Sending`.
    #[test]
    fn a_lost_send_keeps_the_moment_its_request_left() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Confirmed));
        at_read(&id(), &mut item, &facts(None), &now(), false);
        assert_eq!(pending(&item).unwrap().left_at, None, "not left yet");
        let request_left = Timestamp::new("2026-12-10T13:00:00.000Z").unwrap();

        sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Approve),
            &Err(SendError::Lost {
                reason: "a 502".to_owned(),
                left_at: request_left.clone(),
            }),
            &now(),
        );

        assert_eq!(pending(&item).unwrap().left_at, Some(request_left));
    }

    /// A send the pause held longer than [`LOST_SETTLE_MS`], then its answer lost: the first
    /// read that finds nothing is early for the moment the request left, so it decides
    /// nothing, and a review the user made by hand during the hold is not the send's.
    #[test]
    fn a_long_held_send_whose_answer_was_lost_is_not_decided_by_the_first_read() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Confirmed));
        at_read(&id(), &mut item, &facts(None), &now(), false);
        let request_left = Timestamp::new("2026-12-10T13:00:00.000Z").unwrap();
        sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Approve),
            &Err(SendError::Lost {
                reason: "a 502".to_owned(),
                left_at: request_left,
            }),
            &now(),
        );
        let first = fetched(facts(None), "2026-12-10T13:00:20.000Z");

        let work = at_read(&id(), &mut item, &first, &now(), false);

        assert!(matches!(work, Some(Work::WakeAt { .. })), "{work:?}");
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Lost);
        // The user's own approval of this head, made at 09:59 during the hold.
        let by_hand = fetched(facts(Some(("APPROVED", HEAD))), "2026-12-10T13:02:00.000Z");
        at_read(&id(), &mut item, &by_hand, &now(), false);
        assert_eq!(item.requested_review.as_ref().unwrap().verdict, None);
        assert!(item.newest_line_is(LOST_NOT_FOUND));
    }

    /// An engine restart's lost send waits for a read [`LOST_SETTLE_MS`] after the restart.
    #[test]
    fn a_restarts_lost_send_settles_after_the_restart() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));
        let restart = Timestamp::new("2026-12-10T12:00:00.000Z").unwrap();
        lost_at_restart(&mut item, false, &restart);

        let early = fetched(facts(None), "2026-12-10T12:00:30.000Z");
        let work = at_read(&id(), &mut item, &early, &now(), false);

        assert!(matches!(work, Some(Work::WakeAt { .. })), "{work:?}");
    }

    /// A read fetched soon after the lost send left may not show the review yet: it decides
    /// nothing, and the engine wakes to read again once it can.
    #[test]
    fn an_early_read_that_finds_nothing_does_not_decide() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Lost));
        let early = fetched(facts(None), "2026-12-10T09:59:30.000Z");

        let work = at_read(&id(), &mut item, &early, &now(), false);

        let settles = Timestamp::from_epoch_millis(left().epoch_millis() + LOST_SETTLE_MS);
        assert_eq!(
            work,
            Some(Work::WakeAt {
                at: settles.clone()
            })
        );
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Lost);
        assert_eq!(unsent(&item), None);
        assert_eq!(lost_settles_at(&item), Some(settles.epoch_millis()));
    }

    /// A read fetched after [`LOST_SETTLE_MS`] that finds no review decides: not sent, the text
    /// kept, and nothing sent.
    #[test]
    fn a_read_after_the_settle_decides_not_found() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Lost));
        let late = fetched(facts(None), "2026-12-10T10:00:00.000Z");

        let work = at_read(&id(), &mut item, &late, &now(), false);

        assert_eq!(work, None);
        assert_eq!(pending(&item), None);
        assert_eq!(unsent(&item).unwrap().event, ReviewEvent::Approve);
        assert!(item.newest_line_is(LOST_NOT_FOUND));
    }

    /// The lost send's review, taken by GitHub after it left, is the verdict at GitHub's time,
    /// even from an early read.
    #[test]
    fn a_lost_sends_review_is_its_verdict_at_githubs_time() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Lost));
        let early = fetched(facts(Some(("APPROVED", HEAD))), "2026-12-10T09:59:30.000Z");

        at_read(&id(), &mut item, &early, &now(), false);

        let verdict = item
            .requested_review
            .as_ref()
            .unwrap()
            .verdict
            .clone()
            .unwrap();
        assert_eq!(
            verdict.at,
            Some(Timestamp::new("2026-12-10T09:59:00.000Z").unwrap())
        );
        assert_eq!(pending(&item), None);
    }

    /// GitHub's answer did not say when: the verdict has no time, never the engine's.
    #[test]
    fn a_sent_review_with_no_submitted_at_has_no_time() {
        let mut item = with_send(send(ReviewEvent::Comment, SendPhase::Sending));

        sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Comment),
            &Ok(SendOutcome::Sent {
                commit: HEAD.to_owned(),
                at: None,
                left_at: now(),
            }),
            &now(),
        );

        let verdict = item
            .requested_review
            .as_ref()
            .unwrap()
            .verdict
            .clone()
            .unwrap();
        assert_eq!(verdict.at, None);
    }

    /// A refused send and a moved head keep the user's text.
    #[test]
    fn a_send_not_sent_keeps_its_text() {
        for outcome in [
            Err(SendError::HeadMoved),
            Err(SendError::Refused("Line could not be resolved".to_owned())),
        ] {
            let mut item = with_send(send(ReviewEvent::Comment, SendPhase::Sending));

            sent(
                &id(),
                &mut item,
                (HEAD, ReviewEvent::Comment),
                &outcome,
                &now(),
            );

            assert_eq!(unsent(&item).unwrap().body, "Looks right.", "{outcome:?}");
        }
        let mut moved = send(ReviewEvent::Comment, SendPhase::Confirmed);
        moved.head = MOVED.to_owned();
        let mut item = with_send(moved);
        at_read(&id(), &mut item, &facts(None), &now(), false);
        assert_eq!(unsent(&item).unwrap().head, MOVED);
    }

    /// An outcome the item holds no such send for (the send was decided, or the item holds
    /// another): one line, and no verdict or approval from it.
    #[test]
    fn an_outcome_with_no_matching_send_records_no_verdict() {
        for pending_send in [None, Some(send(ReviewEvent::Comment, SendPhase::Sending))] {
            let mut item = review_item();
            item.requested_review.as_mut().unwrap().pending_send = pending_send.clone();
            let before = item.clone();

            let work = sent(
                &id(),
                &mut item,
                (HEAD, ReviewEvent::Approve),
                &Ok(SendOutcome::Sent {
                    commit: HEAD.to_owned(),
                    at: None,
                    left_at: now(),
                }),
                &now(),
            );

            assert_eq!(work, Vec::new());
            let review = item.requested_review.as_ref().unwrap();
            assert_eq!(review.verdict, None, "{pending_send:?}");
            assert_eq!(
                review.approved_head,
                before.requested_review.unwrap().approved_head
            );
            assert_eq!(pending(&item), pending_send.as_ref());
            assert!(item.newest_line_is("approved PR #482 at a1b2c3d4e5f6"));
        }
    }

    /// A Comment's moved head is told as not sent, not as not approved.
    #[test]
    fn a_comments_moved_head_says_not_sent() {
        let mut item = with_send(send(ReviewEvent::Comment, SendPhase::Sending));

        sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Comment),
            &Err(SendError::HeadMoved),
            &now(),
        );

        assert!(item.newest_line_is(HEAD_MOVED_NOT_SENT));
    }
}
