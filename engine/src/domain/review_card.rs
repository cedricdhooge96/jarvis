//! The Review card (the Review desk, Task 11; design §5.6): the `review` Question of one review
//! item at one head, answered by a `reviewAnswer` doc.
//!
//! - [`card`] builds it once, at its ask, from a read of the PR (its size and checks) and the
//!   item (the quick read and what it proposes, the text of a send that was not sent). A card
//!   is never rewritten in place: a newer fact asks a new card.
//! - [`due`] says when an item needs one: Start opened it at its head, a quick read of that head
//!   counts (a failed one too: the card proposes nothing then), nothing of it is in flight, the
//!   user has not answered the round, unless a send of it was not sent, and it is not in the
//!   fast lane (`fast_lane::lane`: APPROVE n approves a lane row, with no card). Then the text the
//!   user wrote comes back on the new card, so it is never lost.
//! - [`answer_refusal`] is the actor's check before a `reviewAnswer` doc is stored, and
//!   [`take`] what a taken answer does: a send goes through `review_write::ask_send`, so the
//!   head and the node id come from the read at the send, never from the answer; a take over
//!   goes through `take_over::take`, whose read starts the Worker on the bot's branch.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::answers::answers;
use super::clean_up::ended;
use super::fast_lane::in_lane;
use super::pr_facts::PrFacts;
use super::quick_read::read_of_head;
use super::review_items::{is_trusted_bot, take_my_review};
use super::review_start::opened;
use super::review_write::{self, PendingSend, ReviewEvent, ReviewThread, SendPhase};
use super::rules::Work;
use super::{HudState, InboxDoc, InboxId, Item, ItemId, Question, QuestionId, RepoName, Timestamp};

/// Why an answer to a Review card that is no longer open is refused.
pub(crate) const CARD_NOT_OPEN: &str = "this Review card is no longer open";

/// Why a second answer to a Review card is refused.
pub(crate) const ANSWERED_ALREADY: &str = "this Review card is answered already";

/// Why a Request changes or a Comment with no text is refused.
pub(crate) const NEEDS_TEXT: &str = "a change request or a comment needs its text";

/// Why an answer while a send of the item is pending is refused: a second send could put two
/// reviews on the PR.
pub(crate) const SEND_PENDING: &str = "a review of this PR is being sent";

/// Why an Approve on a card of an older head (one a deep review's draft kept after a push) is
/// refused: GitHub's approval is of the head, and the review write sends an Approve only at the
/// head it reads, so it would never go.
pub(crate) const APPROVE_AT_OLD_HEAD: &str =
    "an approval goes only at the PR's head: this card is of an older commit";

/// An answer of the Review card: one of the three review events, or take over. On the wire one
/// word ([`ReviewAnswerWord`]), so the HUD compares no nested shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ReviewAnswerWord", into = "ReviewAnswerWord")]
pub enum ReviewAnswer {
    /// Send a review saying this.
    Send(ReviewEvent),
    /// Take the PR over (a trusted bot's only).
    TakeOver,
}

/// [`ReviewAnswer`] as the wire writes it: `approve`, `requestChanges`, `comment`, `takeOver`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ReviewAnswer")]
pub enum ReviewAnswerWord {
    /// [`ReviewEvent::Approve`].
    Approve,
    /// [`ReviewEvent::RequestChanges`].
    RequestChanges,
    /// [`ReviewEvent::Comment`].
    Comment,
    /// [`ReviewAnswer::TakeOver`].
    TakeOver,
}

impl From<ReviewAnswerWord> for ReviewAnswer {
    fn from(word: ReviewAnswerWord) -> Self {
        match word {
            ReviewAnswerWord::Approve => Self::Send(ReviewEvent::Approve),
            ReviewAnswerWord::RequestChanges => Self::Send(ReviewEvent::RequestChanges),
            ReviewAnswerWord::Comment => Self::Send(ReviewEvent::Comment),
            ReviewAnswerWord::TakeOver => Self::TakeOver,
        }
    }
}

impl From<ReviewAnswer> for ReviewAnswerWord {
    fn from(answer: ReviewAnswer) -> Self {
        match answer {
            ReviewAnswer::Send(ReviewEvent::Approve) => Self::Approve,
            ReviewAnswer::Send(ReviewEvent::RequestChanges) => Self::RequestChanges,
            ReviewAnswer::Send(ReviewEvent::Comment) => Self::Comment,
            ReviewAnswer::TakeOver => Self::TakeOver,
        }
    }
}

/// How big a PR is, as GitHub counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PrSize {
    /// The files it changes.
    pub files: u32,
    /// The lines it adds.
    pub additions: u32,
    /// The lines it deletes.
    pub deletions: u32,
}

/// The text of a send that was not sent, which a new card starts from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct UnsentReview {
    /// What the review said.
    pub event: ReviewEvent,
    /// Its text.
    pub body: String,
    /// Its line comments.
    pub threads: Vec<ReviewThread>,
}

impl From<&PendingSend> for UnsentReview {
    fn from(send: &PendingSend) -> Self {
        Self {
            event: send.event,
            body: send.body.clone(),
            threads: send.threads.clone(),
        }
    }
}

/// The Review card of review item `id` (`item`) at the head of the PR read `facts`, asked at
/// `now`: the four answers (take over only on a trusted bot's PR at that head that may be taken
/// over, `take_over::refusal`), the quick read
/// of the head and its proposal (none for a failed read), and the text of a send that was not
/// sent. None for an Item that is no review item.
#[must_use]
pub(crate) fn card(id: &ItemId, item: &Item, facts: &PrFacts, now: &Timestamp) -> Option<Question> {
    let review = item.requested_review.as_ref()?;
    let repo = RepoName::new(item.repo.as_str()).ok()?;
    let mut offered: Vec<ReviewAnswer> = [
        ReviewEvent::Approve,
        ReviewEvent::RequestChanges,
        ReviewEvent::Comment,
    ]
    .into_iter()
    .map(ReviewAnswer::Send)
    .collect();
    // The card offers only a take over its answer could carry out.
    if is_trusted_bot(review, &facts.head_oid) && super::take_over::refusal(item).is_none() {
        offered.push(ReviewAnswer::TakeOver);
    }
    let read = read_of_head(review).cloned();
    let proposed = read
        .as_ref()
        .filter(|read| read.error.is_none())
        .and_then(|read| read.proposed)
        .map(ReviewAnswer::Send);
    Some(Question::Review {
        item: id.clone(),
        repo,
        head: facts.head_oid.clone(),
        author: review.author.clone(),
        size: PrSize {
            files: facts.changed_files,
            additions: facts.additions,
            deletions: facts.deletions,
        },
        checks: facts.checks,
        read,
        answers: offered,
        proposed,
        unsent: review.unsent.as_ref().map(UnsentReview::from),
        asked_at: now.clone(),
    })
}

/// The id of the card [`card`] makes for review item `id` at `head` (a full oid).
#[must_use]
pub(crate) fn card_id(id: &ItemId, head: &str) -> QuestionId {
    QuestionId::of_review(id, head.get(..12).unwrap_or(head))
}

/// Whether `question` (id `id`) is a Review card.
#[must_use]
pub(crate) fn is_card(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Review { .. }) && id.as_str().starts_with("review-")
}

/// Whether review item `item` needs a Review card (see the module head). Not taken over, no
/// draft PR and not in the fast lane (`fast_lane::lane`): those get no card.
#[must_use]
pub(crate) fn due(item: &Item) -> bool {
    let Some(review) = item.requested_review.as_ref() else {
        return false;
    };
    let answered = review.started.as_ref().is_some_and(|start| start.answered);
    opened(item)
        && !ended(item)
        && !review.draft
        && review.taken_over.is_none()
        && read_of_head(review).is_some()
        && review.pending_send.is_none()
        && (!answered || review.unsent.is_some())
        && !in_lane(item)
}

/// The Review card of item `id` in `state` that waits on the user: asked, and no taken answer
/// answers it as asked.
#[must_use]
pub(crate) fn open_card<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> Option<(&'a QuestionId, &'a Question)> {
    state.questions.iter().find(|(qid, question)| {
        is_card(qid, question)
            && question.item() == Some(id)
            && !super::hold::answered(qid, question, inbox)
    })
}

/// Whose move review item `item` waits on after the user asked for changes: the author's,
/// until the author asks for a review again (a new request round). None for any other item, and
/// while a card of the round is due.
///
/// The verdict records no round, so the round is the one Start opened and the user answered: a
/// change request of an earlier round says nothing once Start opened a new one.
#[must_use]
pub(crate) fn waits_for(item: &Item) -> Option<&str> {
    let review = item.requested_review.as_ref()?;
    let asked_for_changes = review
        .verdict
        .as_ref()
        .is_some_and(|verdict| verdict.event == ReviewEvent::RequestChanges);
    let answered_this_round = review
        .started
        .as_ref()
        .is_some_and(|start| start.request == review.request && start.answered);
    (asked_for_changes
        && answered_this_round
        && !ended(item)
        && review.pending_send.is_none()
        && !due(item))
    .then_some(review.author.as_str())
}

/// Whether a deep review's draft of review item `item` keeps its card of `head` open after a
/// push: the draft is of that very commit, and the PR's head is another. A draft of some other
/// older commit holds no card: what the card shows is not what the draft reviewed.
#[must_use]
pub(crate) fn draft_holds(item: &Item, head: &str) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review.head != head
            && review
                .deep
                .as_ref()
                .is_some_and(|deep| deep.draft.is_some() && deep.head == head)
    })
}

/// Marks the round of review item `item` answered when Start opened it at `head`: the user's
/// review of that commit counts for it. A review of an older commit (a stale draft's card
/// answered after a new Start) leaves the new round to its own card.
pub(crate) fn answered(item: &mut Item, head: &str) {
    if let Some(start) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.started.as_mut())
        .filter(|start| start.head == head)
    {
        start.answered = true;
    }
}

/// Takes the user's own review on GitHub from the read `facts` at `now` (`take_my_review`); a
/// new one on an item Start opened answers its round, so no card asks it again and the lane
/// does not approve over it. Whether it took a new one. The rules' read and the lane's
/// re-check of a send (`lane_approval`) both read a review through it, so they agree.
pub(crate) fn take_review_on_github(item: &mut Item, facts: &PrFacts, now: &Timestamp) -> bool {
    let before = item
        .requested_review
        .as_ref()
        .and_then(|review| review.verdict.clone());
    take_my_review(item, facts, now);
    let Some(review) = item.requested_review.as_ref() else {
        return false;
    };
    let new_on_github = opened(item)
        && review
            .verdict
            .as_ref()
            .is_some_and(|verdict| verdict.on_github && Some(verdict) != before.as_ref());
    if new_on_github {
        let head = review.head.clone();
        answered(item, &head);
    }
    new_on_github
}

/// Why the `reviewAnswer` doc `doc` (id `id`) is refused before it is stored, in `state` and
/// `inbox` (the actor's chain, `invalid`); none for another kind, a resend of a stored doc (the
/// store answers it), or an answer the engine takes:
/// - an answer to a card that is no longer open ([`CARD_NOT_OPEN`]), or answered already
///   ([`ANSWERED_ALREADY`]);
/// - a Request changes or a Comment with no text ([`NEEDS_TEXT`]);
/// - a take over the PR may not have (`take_over::refusal`): the card stays;
/// - any answer while a send of the item is pending ([`SEND_PENDING`]).
#[must_use]
pub(crate) fn answer_refusal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
) -> Option<String> {
    let InboxDoc::ReviewAnswer {
        question,
        answer,
        body,
        ..
    } = doc
    else {
        return None;
    };
    if inbox.contains_key(id) {
        return None;
    }
    let Some(asked) = state
        .questions
        .get(question)
        .filter(|asked| is_card(question, asked) && answers(doc, question, asked))
    else {
        return Some(CARD_NOT_OPEN.to_owned());
    };
    // An answer waiting to be taken counts too: a second one would send a second review.
    if inbox.values().any(|other| answers(other, question, asked)) {
        return Some(ANSWERED_ALREADY.to_owned());
    }
    let Some(item) = asked.item().and_then(|item| state.items.get(item)) else {
        return Some(CARD_NOT_OPEN.to_owned());
    };
    if ended(item) {
        return Some(CARD_NOT_OPEN.to_owned());
    }
    let Question::Review { head, .. } = asked else {
        return Some(CARD_NOT_OPEN.to_owned());
    };
    answer_fault(item, (head, *answer), body.as_deref()).map(str::to_owned)
}

/// What is wrong with `answer` (with `body`) to a Review card of `head` of review item `item`:
/// a Request changes or a Comment with no text, an Approve of an older head than the PR's, a
/// take over the PR may not have, or any answer while a send of the item is pending. None when
/// the answer may be taken.
#[must_use]
pub(crate) fn answer_fault(
    item: &Item,
    (head, answer): (&str, ReviewAnswer),
    body: Option<&str>,
) -> Option<&'static str> {
    let at_head = item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.head == head);
    let fault = match answer {
        ReviewAnswer::Send(ReviewEvent::Approve) if !at_head => Some(APPROVE_AT_OLD_HEAD),
        ReviewAnswer::Send(ReviewEvent::RequestChanges | ReviewEvent::Comment)
            if body.is_none_or(|body| body.trim().is_empty()) =>
        {
            Some(NEEDS_TEXT)
        }
        ReviewAnswer::TakeOver => super::take_over::refusal(item),
        ReviewAnswer::Send(_) => None,
    };
    let pending = item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.pending_send.is_some());
    fault.or_else(|| pending.then_some(SEND_PENDING))
}

/// What the taken `reviewAnswer` doc `doc` to the Review card `card` does to review item `id`
/// (`item`), in an engine whose write guard is `guarded`: the round is answered and the text of
/// an earlier send that was not sent is cleared (the user wrote anew). A send is stored at the
/// card's head and reads the PR first (`review_write::ask_send`); a deep review's draft of
/// that commit keeps its Comment or Request changes there after a push. A take over sends no
/// review: `take_over::take` stores it at `now` and reads the PR, whose read starts its Worker.
pub(crate) fn take(
    id: &ItemId,
    item: &mut Item,
    (card, doc): (&Question, &InboxDoc),
    (guarded, now): (bool, &Timestamp),
) -> Vec<Work> {
    let (
        Question::Review { head, .. },
        InboxDoc::ReviewAnswer {
            answer,
            body,
            threads,
            ..
        },
    ) = (card, doc)
    else {
        return Vec::new();
    };
    answered(item, head);
    let Some(review) = item.requested_review.as_mut() else {
        return Vec::new();
    };
    review.unsent = None;
    let event = match *answer {
        ReviewAnswer::Send(event) => event,
        // `answer_fault` read the same refusal before the answer was taken.
        ReviewAnswer::TakeOver => {
            return super::take_over::take(id, item, now).unwrap_or_default();
        }
    };
    let draft = review
        .deep
        .as_ref()
        .is_some_and(|deep| deep.draft.is_some() && deep.head == *head);
    let send = PendingSend {
        head: head.clone(),
        event,
        body: body.clone().unwrap_or_default(),
        threads: threads.clone(),
        phase: SendPhase::Confirmed,
        lane: false,
        automatic: false,
        draft,
        guarded,
        sending_at: None,
        left_at: None,
        lost_at: None,
    };
    review_write::ask_send(id, item, send, guarded)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::pr_facts::PrRead;
    use crate::domain::pr_facts::examples::read_of_edited_case;
    use crate::domain::quick_read::failed_read;

    /// The sample review item's head.
    const HEAD: &str = "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5";

    fn id() -> ItemId {
        ItemId::new("acme-api-482").unwrap()
    }

    fn asked_at() -> Timestamp {
        Timestamp::new("2026-12-07T09:31:00.000Z").unwrap()
    }

    /// The sample review item, a Dependabot bump read by rule, opened at its head.
    fn bot_item() -> Item {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap()
    }

    /// The same PR by a teammate: no commit is a bot's.
    fn teammates_item() -> Item {
        let mut item = bot_item();
        let review = item.requested_review.as_mut().unwrap();
        review.author = "teammate-a".to_owned();
        review.author_is_bot = false;
        review.changes.as_mut().unwrap().bot_commits_only = false;
        item
    }

    /// A read of the PR at the sample's head: two files, 7 lines added and 7 deleted, two
    /// checks passed.
    fn facts() -> PrFacts {
        let read = read_of_edited_case("ready to merge", |pr| {
            pr["headRefOid"] = json!(HEAD);
            pr["changedFiles"] = json!(2);
            pr["additions"] = json!(7);
            pr["deletions"] = json!(7);
        });
        let PrRead::Open(facts) = read else {
            panic!("an open read")
        };
        *facts
    }

    fn asked(item: &Item) -> Question {
        card(&id(), item, &facts(), &asked_at()).unwrap()
    }

    #[test]
    fn the_card_is_the_huds_sample() {
        let sample: Question = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-review.json"
        ))
        .unwrap();

        assert_eq!(asked(&bot_item()), sample);
        assert_eq!(
            card_id(&id(), HEAD).as_str(),
            "review-acme-api-482-3f1c9a526f1e"
        );
    }

    #[test]
    fn take_over_is_offered_only_on_dependabot() {
        let Question::Review { answers: bot, .. } = asked(&bot_item()) else {
            panic!("a review card")
        };
        let Question::Review {
            answers: teammate, ..
        } = asked(&teammates_item())
        else {
            panic!("a review card")
        };

        assert!(bot.contains(&ReviewAnswer::TakeOver));
        assert!(!teammate.contains(&ReviewAnswer::TakeOver));
        assert_eq!(teammate.len(), 3);
        for fork in [Some(true), None] {
            let mut item = bot_item();
            item.requested_review.as_mut().unwrap().head_in_fork = fork;
            let Question::Review { answers, .. } = asked(&item) else {
                panic!("a review card")
            };
            assert!(
                !answers.contains(&ReviewAnswer::TakeOver),
                "a head in a fork, or not read, runs no code: {fork:?}"
            );
        }
    }

    #[test]
    fn a_failed_read_proposes_nothing() {
        let mut item = teammates_item();
        item.requested_review.as_mut().unwrap().read =
            Some(failed_read(HEAD, "the call timed out", &asked_at()));

        let Question::Review { proposed, read, .. } = asked(&item) else {
            panic!("a review card")
        };

        assert_eq!(proposed, None);
        assert!(read.is_some_and(|read| read.error.is_some()));
    }

    #[test]
    fn a_non_blocking_read_proposes_comment() {
        let mut item = teammates_item();
        let read = item
            .requested_review
            .as_mut()
            .unwrap()
            .read
            .as_mut()
            .unwrap();
        read.by_rule = false;
        read.proposed = Some(ReviewEvent::Comment);
        read.draft = Some("A nit: the log line repeats the URL.".to_owned());

        let Question::Review { proposed, .. } = asked(&item) else {
            panic!("a review card")
        };

        assert_eq!(proposed, Some(ReviewAnswer::Send(ReviewEvent::Comment)));
    }

    /// The text of a send that was not sent comes back on the new card.
    #[test]
    fn a_card_after_a_send_not_sent_starts_from_its_text() {
        let mut item = teammates_item();
        item.requested_review.as_mut().unwrap().unsent = Some(PendingSend {
            head: HEAD.to_owned(),
            event: ReviewEvent::RequestChanges,
            body: "The export drops the last row.".to_owned(),
            threads: Vec::new(),
            phase: SendPhase::Confirmed,
            lane: false,
            automatic: false,
            draft: false,
            guarded: false,
            sending_at: None,
            left_at: None,
            lost_at: None,
        });

        let Question::Review { unsent, .. } = asked(&item) else {
            panic!("a review card")
        };

        assert_eq!(
            unsent,
            Some(UnsentReview {
                event: ReviewEvent::RequestChanges,
                body: "The export drops the last row.".to_owned(),
                threads: Vec::new(),
            })
        );
    }

    #[test]
    fn the_answer_words_are_the_wires() {
        for (answer, word) in [
            (ReviewAnswer::Send(ReviewEvent::Approve), "approve"),
            (
                ReviewAnswer::Send(ReviewEvent::RequestChanges),
                "requestChanges",
            ),
            (ReviewAnswer::Send(ReviewEvent::Comment), "comment"),
            (ReviewAnswer::TakeOver, "takeOver"),
        ] {
            assert_eq!(serde_json::to_value(answer).unwrap(), json!(word));
            assert_eq!(
                serde_json::from_value::<ReviewAnswer>(json!(word)).unwrap(),
                answer
            );
        }
    }
}
