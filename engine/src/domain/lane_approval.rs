//! The fast lane's approvals (the Review desk, Task 15; design §5.5 and §5.12): APPROVE n's
//! one confirm card, and the Send review step on Automatic.
//!
//! - [`ask`]: APPROVE n (a `batchSettings` doc's `approveLane`) asks one `choice`
//!   `<batch>-approve-<k>` that lists every lane row it approves, Back or Confirm n. Only the
//!   rows whose `fast_lane::approves_by_itself` is false: a row Automatic approves needs no
//!   press, and a row started on Ask me stays on the card after a switch to Automatic. The set
//!   is fixed at the ask, and no second card is asked while one is open.
//! - [`confirm`]: Confirm sends each row still in the lane through `review_write::ask_send`, an
//!   Approve with no text tied to the head the ask listed (`PendingSend.lane`). Back, a dismiss
//!   and a free answer approve nothing.
//! - [`automatic`]: a lane row whose Start said Automatic, in a repository whose Send review
//!   step is Automatic now, takes the same path with no card, once on its head: the try spends
//!   the Start's `automatic`, so a failed approval is never sent again by itself and waits for
//!   APPROVE n.
//! - [`after_read`]: at the read a send asked, `review_write::at_read` decides first (it owns
//!   the moved head, fail closed: an Approve goes only at the head just read). A lane send it
//!   would send is then judged by `fast_lane::lane` again: a row the read found out of the lane
//!   is not approved, and goes to its card with its reason.
//! - [`sent`]: a lane send's outcome. An approval answers the row's round, so it leaves the
//!   lane; a send that was not sent keeps no text (a lane approval has none), so the row stays
//!   in the lane for the next APPROVE n.
//! - [`settle`]: once every row of a confirmed card is decided, the card's `result` line.

use std::collections::BTreeMap;

use indexmap::IndexMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::answers::answers;
use super::fast_lane::{Lane, approves_by_itself, lane, step_is_automatic};
use super::flow_step::BuiltInStep;
use super::pr_facts::PrFacts;
use super::relay::relayed_nothing;
use super::review_card;
use super::review_items::is_trusted_bot;
use super::review_write::{
    self, HEAD_MOVED, PendingSend, ReviewEvent, SendError, SendOutcome, SendPhase,
};
use super::rules::Work;
use super::{
    BatchId, HudState, InboxDoc, InboxId, Item, ItemId, Question, QuestionId, RepoName, Timestamp,
};

/// The confirm card's option that approves nothing.
pub(crate) const BACK: &str = "Back";

/// The word that leads the confirm card's option that approves its rows.
const CONFIRM: &str = "Confirm";

/// The note of an APPROVE n while the batch's confirm card is open.
pub(crate) const OPEN_ALREADY: &str = "a confirm card of the fast lane is open: answer it first";

/// The note of an APPROVE n with no lane row to approve.
pub(crate) const NO_LANE_ROWS: &str = "no row of the fast lane waits for APPROVE n";

/// The note of an `approveLane` on a batch that is not the Reviews batch.
pub(crate) const NOT_THE_REVIEWS_BATCH: &str = "only the Reviews batch has a fast lane";

/// The note of an `approveLane` beside another change of the batch: it is one press.
pub(crate) const APPROVE_LANE_ALONE: &str =
    "approveLane goes alone: nothing changed; send it with no other change";

/// The line of a row the confirm or its read found out of the lane: not approved.
fn dropped_line(reason: &str) -> String {
    format!("not approved: {reason}")
}

/// Why a row in the set has left the lane with no reason of the closed list (its card or its
/// state says what it waits on).
const LEFT_THE_LANE: &str = "no longer in the fast lane";

/// One PR the confirm card approves, as the ask found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LaneRow {
    /// The review item.
    pub item: ItemId,
    /// Its repository, `owner/name`.
    pub repo: String,
    /// Its PR's number.
    pub n: u32,
    /// Its PR's title.
    pub title: String,
    /// The full oid of the head the ask listed: the only commit its approval may name.
    pub head: String,
}

/// The facts of the confirm card of APPROVE n (`<batch>-approve-<k>`, design §5.5): the rows,
/// fixed at the ask, and what a Confirm does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LaneFacts {
    /// Every PR it approves, none left out.
    pub rows: Vec<LaneRow>,
    /// What a Confirm sends, e.g. "7 approvals with no text go to GitHub, in 5 repositories,
    /// each for the commit Jarvis read."
    pub line: String,
    /// Once every row of a confirmed card is decided: how many were approved and how many
    /// failed, e.g. "5 approved, 2 failed". Absent before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub result: Option<String>,
}

/// A row of the set that the confirm or its read found out of the lane: it is not approved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneDrop {
    /// The review item.
    pub item: ItemId,
    /// Why, in the HUD's words.
    pub reason: String,
}

/// The prefix of batch `batch`'s confirm card ids.
#[must_use]
pub(crate) fn card_prefix(batch: &BatchId) -> String {
    format!("{batch}-approve")
}

/// Whether `question` (id `id`) is a confirm card of APPROVE n.
#[must_use]
pub(crate) fn is_card(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Choice { lane: Some(_), .. })
        && id
            .as_str()
            .rsplit_once('-')
            .is_some_and(|(prefix, _)| prefix.ends_with("-approve"))
}

/// The lane facts of a confirm card.
fn facts_of(question: &Question) -> Option<&LaneFacts> {
    match question {
        Question::Choice { lane, .. } => lane.as_ref(),
        _ => None,
    }
}

/// The taken answer that picked an option of the card `qid` (`question`): a clarify and a
/// refused free answer pick none.
fn picked<'a>(
    qid: &QuestionId,
    question: &Question,
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
) -> Option<&'a str> {
    inbox.values().find_map(|doc| match doc {
        InboxDoc::Answer {
            answer,
            clarify: false,
            note,
            done_at: Some(_),
            ..
        } if !relayed_nothing(note.as_deref()) && answers(doc, qid, question) => {
            Some(answer.as_str())
        }
        _ => None,
    })
}

/// What an answer's words pick on a card of `rows` rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Back: nothing is approved.
    Back,
    /// Confirm: the rows are approved.
    Confirm,
}

impl Pick {
    /// The option `words` name, word for word (case aside): `Back`, or `Confirm <rows>` (or
    /// `Confirm` alone). None for any other text, which the card refuses.
    #[must_use]
    pub(crate) fn of(words: &str, rows: usize) -> Option<Self> {
        let words = words.trim();
        if words.eq_ignore_ascii_case(BACK) {
            return Some(Self::Back);
        }
        let confirm = words.eq_ignore_ascii_case(CONFIRM)
            || words.eq_ignore_ascii_case(&confirm_option(rows));
        confirm.then_some(Self::Confirm)
    }
}

/// The confirm option of a card of `rows` rows.
fn confirm_option(rows: usize) -> String {
    format!("{CONFIRM} {rows}")
}

/// Batch `batch`'s confirm card in `state` that waits on the user: asked, and no taken answer
/// picked an option of it.
#[must_use]
pub(crate) fn open_card<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) -> Option<&'a QuestionId> {
    let prefix = card_prefix(batch);
    state.questions.iter().find_map(|(qid, question)| {
        (is_card(qid, question)
            && qid.number_of(&prefix).is_some()
            && picked(qid, question, inbox).is_none())
        .then_some(qid)
    })
}

/// Whether review item `item` of `state` waits for APPROVE n: in the lane, not approved by
/// itself, and no approval of it already on its way.
fn waits_for_approve_n(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, item: &Item) -> bool {
    lane(item) == Some(Lane::In)
        && !approves_by_itself(state, inbox, item)
        && item
            .requested_review
            .as_ref()
            .is_some_and(|review| review.pending_send.is_none())
}

/// The rows APPROVE n on batch `batch` of `state` would approve, in Item order.
#[must_use]
pub(crate) fn rows(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) -> Vec<LaneRow> {
    state
        .items
        .iter()
        .filter(|(_, item)| item.batch.as_ref() == Some(batch))
        .filter(|(_, item)| waits_for_approve_n(state, inbox, item))
        .filter_map(|(id, item)| {
            let review = item.requested_review.as_ref()?;
            Some(LaneRow {
                item: id.clone(),
                repo: item.repo.clone(),
                n: item.pr.as_ref()?.number,
                title: item.title.clone(),
                head: review.head.clone(),
            })
        })
        .collect()
}

/// `n` with the word `one` for one, else `many`.
fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// `names` in words: `a`, `a and b`, `a, b and c`.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The confirm card's line over `rows` (design §5.5): the approvals and their repositories,
/// then the trusted bots' PRs of the repositories whose Merge step is Automatic, which merge
/// after the approval.
fn line(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, rows: &[LaneRow]) -> String {
    let mut repos: Vec<&str> = rows.iter().map(|row| row.repo.as_str()).collect();
    repos.sort_unstable();
    repos.dedup();
    let approvals = if rows.len() == 1 {
        "1 approval with no text goes to GitHub, in 1 repository, for the commit Jarvis read."
            .to_owned()
    } else {
        format!(
            "{} with no text go to GitHub, in {}, each for the commit Jarvis read.",
            counted(rows.len(), "approval", "approvals"),
            counted(repos.len(), "repository", "repositories"),
        )
    };
    let bot_row = |row: &LaneRow| {
        state
            .items
            .get(&row.item)
            .and_then(|item| item.requested_review.as_ref())
            .is_some_and(|review| is_trusted_bot(review, &row.head))
    };
    let merging: Vec<&str> = repos
        .iter()
        .copied()
        .filter(|repo| {
            RepoName::new(*repo)
                .is_ok_and(|name| step_is_automatic(state, inbox, &name, BuiltInStep::Merge))
        })
        .filter(|repo| rows.iter().any(|row| row.repo == *repo && bot_row(row)))
        .collect();
    let bots = rows
        .iter()
        .filter(|row| merging.contains(&row.repo.as_str()) && bot_row(row))
        .count();
    match bots {
        0 => approvals,
        1 => format!(
            "{approvals} Then the bot PR in {} merges by its Merge step.",
            listed(&merging)
        ),
        _ => format!(
            "{approvals} Then the {bots} bot PRs in {} merge by their Merge step.",
            listed(&merging)
        ),
    }
}

/// The confirm card APPROVE n asks on the Reviews batch `batch` of `state` at `now`, over its
/// rows ([`rows`]); its note instead while a card of the batch is open ([`OPEN_ALREADY`]) or
/// no row waits ([`NO_LANE_ROWS`]).
pub(crate) fn ask(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
    now: &Timestamp,
) -> Result<Question, &'static str> {
    if open_card(state, inbox, batch).is_some() {
        return Err(OPEN_ALREADY);
    }
    let rows = rows(state, inbox, batch);
    if rows.is_empty() {
        return Err(NO_LANE_ROWS);
    }
    let evidence = rows
        .iter()
        .map(|row| format!("{} #{} {}", row.repo, row.n, row.title))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Question::Choice {
        item: None,
        repo: None,
        question: format!(
            "Approve {} in the fast lane?",
            counted(rows.len(), "PR", "PRs")
        ),
        recommended: None,
        evidence,
        why: None,
        options: vec![BACK.to_owned(), confirm_option(rows.len())],
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: Some(LaneFacts {
            line: line(state, inbox, &rows),
            rows,
            result: None,
        }),
        asked_at: now.clone(),
    })
}

/// Why `item` may not be approved by a lane send of `head` now; none while it is in the lane
/// at that head.
fn out_of_the_lane(item: &Item, head: &str) -> Option<String> {
    let at_head = item
        .requested_review
        .as_ref()
        .is_some_and(|review| review.head == head);
    if !at_head {
        return Some(HEAD_MOVED.to_owned());
    }
    match lane(item) {
        Some(Lane::In) => None,
        Some(Lane::Held(hold)) => Some(dropped_line(hold.words())),
        Some(Lane::Out) | None => Some(dropped_line(LEFT_THE_LANE)),
    }
}

/// A lane approval of `head`: an Approve with no text.
fn lane_send(head: &str) -> PendingSend {
    PendingSend {
        head: head.to_owned(),
        event: ReviewEvent::Approve,
        body: String::new(),
        threads: Vec::new(),
        phase: SendPhase::Confirmed,
        lane: true,
        draft: false,
        guarded: false,
        sending_at: None,
        left_at: None,
        lost_at: None,
    }
}

/// What the Confirm of the card with `facts` does to `items` at `now`, in an engine whose write
/// guard is `guarded`: each row still in the lane at the head the ask listed asks its send
/// (`review_write::ask_send`, which reads the PR first); each other row is not approved, with
/// its line.
pub(crate) fn confirm(
    facts: &LaneFacts,
    items: &mut IndexMap<ItemId, Item>,
    now: &Timestamp,
    guarded: bool,
) -> Vec<Work> {
    let mut work = Vec::new();
    for row in &facts.rows {
        let Some(item) = items.get_mut(&row.item) else {
            continue;
        };
        if let Some(line) = out_of_the_lane(item, &row.head) {
            item.add_line(now, line);
            continue;
        }
        work.extend(review_write::ask_send(
            &row.item,
            item,
            lane_send(&row.head),
            guarded,
        ));
    }
    work
}

/// Each lane row of `state` that its Send review step approves by itself
/// (`fast_lane::approves_by_itself`) and that no send of it is on its way for: its approval
/// asked as a Confirm asks it, in an engine whose write guard is `guarded`. The try spends the
/// Start's `automatic`: a failed approval is never sent again by itself on that head, and the
/// row then waits for APPROVE n.
pub(crate) fn automatic(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    guarded: bool,
) -> Vec<Work> {
    let due: Vec<ItemId> = state
        .items
        .iter()
        .filter(|(_, item)| {
            lane(item) == Some(Lane::In)
                && approves_by_itself(state, inbox, item)
                && item
                    .requested_review
                    .as_ref()
                    .is_some_and(|review| review.pending_send.is_none())
        })
        .map(|(id, _)| id.clone())
        .collect();
    let mut work = Vec::new();
    for id in due {
        let Some(item) = state.items.get_mut(&id) else {
            continue;
        };
        let Some(review) = item.requested_review.as_mut() else {
            continue;
        };
        let head = review.head.clone();
        if let Some(start) = review.started.as_mut() {
            start.automatic = false;
        }
        work.extend(review_write::ask_send(&id, item, lane_send(&head), guarded));
    }
    work
}

/// The head of review item `item`'s lane send, if one is pending.
fn lane_send_head(item: &Item) -> Option<String> {
    item.requested_review
        .as_ref()
        .and_then(|review| review.pending_send.as_ref())
        .filter(|send| send.lane)
        .map(|send| send.head.clone())
}

/// After a step of review item `item`'s lane send of `head`: a send that was not sent keeps no
/// text (a lane approval has none, and its row stays in the lane for the next APPROVE n), and
/// an approval GitHub took answers the row's round, so the row leaves the lane.
fn after_lane_step(item: &mut Item, head: &str) {
    let Some(review) = item.requested_review.as_mut() else {
        return;
    };
    if review.unsent.as_ref().is_some_and(|unsent| unsent.lane) {
        review.unsent = None;
    }
    let approved = review.pending_send.is_none()
        && review
            .verdict
            .as_ref()
            .is_some_and(|verdict| verdict.event == ReviewEvent::Approve);
    if approved {
        review_card::answered(item, head);
    }
}

/// What review item `id`'s (`item`) pending send does at the complete read `facts` of its PR
/// at `now`, in an engine whose write guard is `guarded`. `review_write::at_read` decides first,
/// and alone for a send that is not the lane's. A lane send it would send is sent only while
/// `fast_lane::lane` still holds the row in the lane on this read's facts; else it is not sent,
/// with its line, and the [`LaneDrop`] says why.
///
/// # Errors
///
/// The [`LaneDrop`] of a lane send the read found out of the lane.
pub(crate) fn after_read(
    id: &ItemId,
    item: &mut Item,
    facts: &PrFacts,
    now: &Timestamp,
    guarded: bool,
) -> Result<Option<Work>, LaneDrop> {
    let Some(head) = lane_send_head(item) else {
        return Ok(review_write::at_read(id, item, facts, now, guarded));
    };
    let mut read = item.clone();
    let work = review_write::at_read(id, &mut read, facts, now, guarded);
    if matches!(work, Some(Work::SubmitReview { .. }))
        && let Some(reason) = out_of_the_lane(item, &head)
    {
        if let Some(review) = item.requested_review.as_mut() {
            review.pending_send = None;
        }
        item.add_line(now, reason.clone());
        return Err(LaneDrop {
            item: id.clone(),
            reason,
        });
    }
    *item = read;
    after_lane_step(item, &head);
    Ok(work)
}

/// What review item `id`'s (`item`) send of `event` at `commit` came to (`result`) at `now`, as
/// `review_write::sent` takes it; for a lane send, then [`after_lane_step`].
pub(crate) fn sent(
    id: &ItemId,
    item: &mut Item,
    (commit, event): (&str, ReviewEvent),
    result: &Result<SendOutcome, SendError>,
    now: &Timestamp,
) -> Vec<Work> {
    let head = lane_send_head(item);
    let work = review_write::sent(id, item, (commit, event), result, now);
    if let Some(head) = head {
        after_lane_step(item, &head);
    }
    work
}

/// Where a row of a confirmed card stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowState {
    Sending,
    Approved,
    Failed,
}

fn row_state(items: &IndexMap<ItemId, Item>, row: &LaneRow) -> RowState {
    let Some(review) = items
        .get(&row.item)
        .and_then(|item| item.requested_review.as_ref())
    else {
        return RowState::Failed;
    };
    if review
        .pending_send
        .as_ref()
        .is_some_and(|send| send.lane && send.head == row.head)
    {
        return RowState::Sending;
    }
    let approved = review
        .verdict
        .as_ref()
        .is_some_and(|verdict| verdict.event == ReviewEvent::Approve && verdict.commit == row.head);
    if approved {
        RowState::Approved
    } else {
        RowState::Failed
    }
}

/// The result line of a card whose rows are all decided: "5 approved, 2 failed", or "5
/// approved" when none failed; none while a row's send is on its way.
fn result_line(items: &IndexMap<ItemId, Item>, facts: &LaneFacts) -> Option<String> {
    let states: Vec<RowState> = facts.rows.iter().map(|row| row_state(items, row)).collect();
    if states.contains(&RowState::Sending) {
        return None;
    }
    let approved = states.iter().filter(|s| **s == RowState::Approved).count();
    let failed = states.len() - approved;
    Some(if failed == 0 {
        format!("{approved} approved")
    } else {
        format!("{approved} approved, {failed} failed")
    })
}

/// `state` with the result line of each confirmed card of APPROVE n whose rows are all decided
/// and that has none yet ([`result_line`]).
pub(crate) fn settle(state: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    let settled: Vec<(QuestionId, String)> = state
        .questions
        .iter()
        .filter(|(qid, question)| is_card(qid, question))
        .filter_map(|(qid, question)| {
            let facts = facts_of(question).filter(|facts| facts.result.is_none())?;
            let words = picked(qid, question, inbox)?;
            (Pick::of(words, facts.rows.len()) == Some(Pick::Confirm)).then_some(())?;
            Some((qid.clone(), result_line(&state.items, facts)?))
        })
        .collect();
    for (qid, line) in settled {
        if let Some(Question::Choice {
            lane: Some(facts), ..
        }) = state.questions.get_mut(&qid)
        {
            facts.result = Some(line);
        }
    }
}

/// `state` without batch `batch`'s confirm cards an option was picked on: a new card replaces
/// them, as the Reviews batch never ends to drop them.
pub(crate) fn drop_answered_cards(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) {
    let prefix = card_prefix(batch);
    let answered: Vec<QuestionId> = state
        .questions
        .iter()
        .filter(|(qid, question)| {
            is_card(qid, question)
                && qid.number_of(&prefix).is_some()
                && picked(qid, question, inbox).is_some()
        })
        .map(|(qid, _)| qid.clone())
        .collect();
    for qid in answered {
        state.questions.remove(&qid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_the_huds_sample() {
        let sample: Question = serde_json::from_str(include_str!(
            "../../../fixtures/samples/question-choice-lane.json"
        ))
        .unwrap();
        let qid = QuestionId::new("b3-approve-1").unwrap();

        assert!(is_card(&qid, &sample));
        let facts = facts_of(&sample).unwrap();
        assert_eq!(facts.rows.len(), 2);
        let Question::Choice { options, .. } = &sample else {
            panic!("a choice")
        };
        assert_eq!(options, &["Back", "Confirm 2"]);
    }

    #[test]
    fn only_its_own_options_are_picked() {
        assert_eq!(Pick::of("Back", 3), Some(Pick::Back));
        assert_eq!(Pick::of(" confirm 3 ", 3), Some(Pick::Confirm));
        assert_eq!(Pick::of("Confirm", 3), Some(Pick::Confirm));
        assert_eq!(Pick::of("Confirm 2", 3), None);
        assert_eq!(Pick::of("yes, approve them", 3), None);
    }

    #[test]
    fn the_merge_sentence_lists_names_in_words() {
        assert_eq!(listed(&["acme/api"]), "acme/api");
        assert_eq!(listed(&["a", "b"]), "a and b");
        assert_eq!(listed(&["a", "b", "c"]), "a, b and c");
    }
}
