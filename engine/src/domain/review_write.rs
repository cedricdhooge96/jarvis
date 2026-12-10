//! The review write of a review item (the Review desk): the one enum for the three review
//! events, a review's line thread, and the send in flight. Every review send takes one path:
//! the answer (or Automatic) stores a [`PendingSend`] ([`ask_send`]), a PR read checks the head
//! ([`at_read`]), and only then the review goes out, once ([`sent`] takes what came of it).
//!
//! `addPullRequestReview` is not safe to repeat, so a send is never tried twice: an answer lost
//! after the request left, and an engine restart while the send was in flight ([`lost_at_restart`]),
//! make the send `Lost`, and one complete PR read decides from the user's own review on GitHub.
//! A send that read finds no review of keeps its text in `RequestedReview.unsent`, for the card
//! that asks again. While the send is `Sending` its outcome is still to come, so a read
//! decides nothing of it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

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

/// The line of a lost send that the next complete read found no review of.
pub(crate) const LOST_NOT_FOUND: &str =
    "GitHub holds no review of the lost send: it is asked again";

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
    /// A deep review's draft: its Comment or Request changes still goes at the commit that was
    /// reviewed after the head moved (the draft is tied to that commit), an Approve does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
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
    Lost(String),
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

/// Stores `send` as review item `id`'s (`item`) pending send, confirmed, and asks for a read of
/// its PR: the node id and the head the review goes at come from that read, never from the
/// answer. Nothing when the item has no PR.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the Review card's answer sends through it (Task 11)"
    )
)]
pub(crate) fn ask_send(id: &ItemId, item: &mut Item, mut send: PendingSend) -> Vec<Work> {
    let Some(key) = item.pr_key(id) else {
        return Vec::new();
    };
    let Some(review) = item.requested_review.as_mut() else {
        return Vec::new();
    };
    send.phase = SendPhase::Confirmed;
    review.pending_send = Some(send);
    review.unsent = None;
    vec![Work::ReadPr {
        item: id.clone(),
        key,
    }]
}

/// What review item `id`'s (`item`) pending send does at a complete read `facts` of its PR.
///
/// - `Confirmed`: at the read head (or, for a deep review's Comment or Request changes, at the
///   commit it reviewed) it becomes [`Work::SubmitReview`] with the read's node id, its phase
///   `Sending` and its line; a moved head clears it with the moved line and no verdict.
/// - `Sending`: its outcome is still to come; the read decides nothing.
/// - `Lost` (an answer lost, or an engine restart while it went): the read decides once, unless
///   it has no login: a review of the user at that commit with its event is the verdict; none
///   keeps its text in `unsent` for the card that asks again. Nothing is sent either way.
pub(crate) fn at_read(
    id: &ItemId,
    item: &mut Item,
    facts: &PrFacts,
    now: &Timestamp,
) -> Option<Work> {
    let key = item.pr_key(id)?;
    let review = item.requested_review.as_mut()?;
    let send = review.pending_send.as_mut()?;
    let line = match send.phase {
        SendPhase::Confirmed => {
            let at_head = send.head == facts.head_oid;
            let drafted = send.draft && send.event != ReviewEvent::Approve;
            if !at_head && !drafted {
                let line = if send.event == ReviewEvent::Approve {
                    HEAD_MOVED
                } else {
                    HEAD_MOVED_NOT_SENT
                };
                review.pending_send = None;
                item.add_line(now, line.to_owned());
                return None;
            }
            send.phase = SendPhase::Sending;
            let work = Work::SubmitReview {
                item: id.clone(),
                key: key.clone(),
                pr: PrNodeId::new(facts.id.clone()),
                commit: send.head.clone(),
                event: send.event,
                body: send.body.clone(),
                threads: send.threads.clone(),
            };
            let line = review_line(Tense::Sending, send.event, key.number, &send.head);
            item.add_line(now, line);
            return Some(work);
        }
        SendPhase::Sending => return None,
        SendPhase::Lost if facts.me.is_none() => return None,
        SendPhase::Lost => {
            let found = facts.my_review.as_ref().filter(|mine| {
                mine.commit == send.head
                    && event_of(mine.state) == Some(send.event)
                    && mine.submitted_at.is_some()
            });
            if let Some(mine) = found {
                let line = review_line(Tense::Sent, send.event, key.number, &mine.commit);
                review.verdict = Some(SentVerdict {
                    event: send.event,
                    commit: mine.commit.clone(),
                    at: mine.submitted_at.clone().unwrap_or_else(|| now.clone()),
                    on_github: false,
                });
                review.pending_send = None;
                line
            } else {
                review.unsent = review.pending_send.take();
                LOST_NOT_FOUND.to_owned()
            }
        }
    };
    item.add_line(now, line);
    None
}

/// Marks review item `item`'s send in flight `Lost` at an engine restart: its outcome died with
/// the engine, so the resumed read decides. A send the pause holds (`held`) has not left, and
/// stays `Sending` until Resume hands it out.
pub(crate) fn lost_at_restart(item: &mut Item, held: bool) {
    let send = item
        .requested_review
        .as_mut()
        .and_then(|review| review.pending_send.as_mut());
    if let Some(send) = send.filter(|send| send.phase == SendPhase::Sending && !held) {
        send.phase = SendPhase::Lost;
    }
}

/// What review item `id`'s (`item`) send of `event` at `commit` came to (`result`): the
/// verdict and its line when GitHub took it, its "would" line once per head and event under the
/// write guard, the moved head's or GitHub's words otherwise, each with no verdict and the
/// pending send cleared. A lost answer makes the send `Lost` and reads the PR again: that
/// read decides ([`at_read`]), so the review is never sent twice.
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
    let mut lines = Vec::new();
    match result {
        Ok(SendOutcome::Sent { commit: put_on, at }) => {
            review.pending_send = None;
            review.unsent = None;
            review.verdict = Some(SentVerdict {
                event,
                commit: put_on.clone(),
                at: at.clone().unwrap_or_else(|| now.clone()),
                on_github: false,
            });
            lines.push(review_line(Tense::Sent, event, key.number, commit));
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
        Ok(SendOutcome::Guarded) => {
            review.pending_send = None;
            let line = review_line(Tense::Would, event, key.number, commit);
            item.add_once(now, line, None);
            return Vec::new();
        }
        Err(SendError::HeadMoved) => {
            review.pending_send = None;
            lines.push(HEAD_MOVED.to_owned());
        }
        Err(SendError::Refused(reason)) => {
            review.pending_send = None;
            lines.push(not_sent(reason));
        }
        Err(SendError::Lost(_)) => {
            if let Some(send) = review.pending_send.as_mut() {
                send.phase = SendPhase::Lost;
            }
            item.add_line(now, SEND_LOST.to_owned());
            return vec![Work::ReadPr {
                item: id.clone(),
                key,
            }];
        }
    }
    for line in lines {
        item.add_line(now, line);
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::pr_facts::PrRead;
    use crate::domain::pr_facts::examples::read_of_edited_case;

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
            draft: false,
        }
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
        );

        assert!(matches!(work.as_slice(), [Work::ReadPr { key, .. }] if key.number == 482));
        assert_eq!(pending(&item).unwrap().phase, SendPhase::Confirmed);
    }

    /// A confirmed send at the read head goes out once, at that head, with the read's node id.
    #[test]
    fn a_confirmed_send_at_the_read_head_is_submitted_once() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Confirmed));

        let work = at_read(&id(), &mut item, &facts(None), &now());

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
            at_read(&id(), &mut item, &facts(None), &now()),
            None,
            "a second read sends nothing"
        );
    }

    /// The write guard held the send: its outcome clears the send, so no later read (the guard
    /// lifted) sends it by itself; the card asks again.
    #[test]
    fn a_review_the_guard_held_is_not_sent_when_the_guard_lifts() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Confirmed));
        at_read(&id(), &mut item, &facts(None), &now()).unwrap();

        sent(
            &id(),
            &mut item,
            (HEAD, ReviewEvent::Approve),
            &Ok(SendOutcome::Guarded),
            &now(),
        );
        let later = at_read(&id(), &mut item, &facts(None), &now());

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
            lost_at_restart(&mut item, false);
            assert_eq!(pending(&item).unwrap().phase, SendPhase::Lost);

            let work = at_read(&id(), &mut item, &facts(mine), &now());

            assert_eq!(work, None, "{mine:?}");
            assert_eq!(pending(&item), None, "the read decided: {mine:?}");
        }
    }

    /// While the send's outcome is still to come, a read (the poll's, a second `ReadPr`)
    /// decides nothing of it: GitHub may not show the review yet.
    #[test]
    fn a_read_while_the_send_goes_decides_nothing() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));

        let work = at_read(&id(), &mut item, &facts(None), &now());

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
        let lost = Err(SendError::Lost("GitHub is unreachable".to_owned()));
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

        at_read(&id(), &mut item, &facts(None), &now());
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

            let work = at_read(&id(), &mut item, &facts(None), &now());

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

        let work = at_read(&id(), &mut item, &facts(None), &now());

        assert!(matches!(work, Some(Work::SubmitReview { commit, .. }) if commit == MOVED));
    }

    /// A send the pause holds has not left: a restart does not make it lost.
    #[test]
    fn a_held_send_is_not_lost_at_a_restart() {
        let mut item = with_send(send(ReviewEvent::Approve, SendPhase::Sending));

        lost_at_restart(&mut item, true);

        assert_eq!(pending(&item).unwrap().phase, SendPhase::Sending);
    }
}
