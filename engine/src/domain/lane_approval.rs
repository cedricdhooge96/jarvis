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
//!   the head check, fail closed: an Approve goes only at the head just read). A lane send it
//!   would send is then judged by `fast_lane::lane` again, on the item with this read applied
//!   (the user's own review on GitHub, a draft): a row out of the lane is not approved, and
//!   goes to its card with its reason.
//! - [`at_resume`]: an approval the pause held is judged again before Resume hands it out.
//! - [`sent`]: a lane send's outcome, read from GitHub's answer itself. An approval answers the
//!   row's round, so it leaves the lane; a send that was not sent keeps no text (a lane
//!   approval has none), so the row stays in the lane for the next APPROVE n. Each end is kept
//!   (`RequestedReview.laneOutcome`) for the card's result.
//! - [`settle`]: once every row of a confirmed card is decided, the card's `result` line.

use std::collections::BTreeMap;

use indexmap::IndexMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::answers::answers;
use super::fast_lane::{Lane, approves_by_itself, lane, step_is_automatic};
use super::flow_step::BuiltInStep;
use super::pr_facts::PrFacts;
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

/// How a lane approval of a row ended, for the confirm card's result line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaneEnd {
    /// GitHub took the approval at the head.
    Approved,
    /// The approval went, or was to go, and GitHub did not take it at the head: refused, lost
    /// with no review found, held by the write guard, or put on another commit.
    Failed,
    /// It never went: the row was out of the lane or its head moved, at the Confirm, at the
    /// read or at Resume.
    NotApproved,
}

/// Engine-only: how review item's newest lane approval ended, and at which head
/// (`RequestedReview.laneOutcome`). The item's state after the end cannot tell a refused send
/// from a dropped one, and the card's result counts them apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneOutcome {
    /// The full oid the approval was for.
    pub head: String,
    /// How it ended.
    pub end: LaneEnd,
    /// Why a `failed` one failed, in the words of its history line (GitHub's refusal, the
    /// commit GitHub put it on, the lost answer): the desk draws it under the row that stays
    /// in the lane (board R.7). None for the other ends, and in a store from before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Why a lane approval the write guard held failed: the guard writes only a "would" line.
const GUARDED: &str = "the write guard held the approval: nothing was sent";

/// Why `item`'s newest lane approval failed, while it is of the item's head: what the desk
/// draws under a row that stays in the lane (board R.7). None after any other end, after a
/// push, or before a lane approval.
#[must_use]
pub(crate) fn failure(item: &Item) -> Option<&str> {
    let review = item.requested_review.as_ref()?;
    review
        .lane_outcome
        .as_ref()
        .filter(|outcome| outcome.end == LaneEnd::Failed && outcome.head == review.head)?
        .reason
        .as_deref()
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

/// The taken answer that picked an option of the card `qid` (`question`): one taken with no
/// note. A clarify, a refused free answer and a second device's answer (noted superseded)
/// pick none.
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
        } if note.is_none() && answers(doc, qid, question) => Some(answer.as_str()),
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
    /// The option `words` name, word for word (case and outer spaces aside): `Back`, or
    /// `Confirm <rows>`. None for any other text, which the card refuses: a bare "Confirm"
    /// names no count, so it cannot say the user saw how many go.
    #[must_use]
    pub(crate) fn of(words: &str, rows: usize) -> Option<Self> {
        let words = words.trim();
        if words.eq_ignore_ascii_case(BACK) {
            Some(Self::Back)
        } else if words.eq_ignore_ascii_case(&confirm_option(rows)) {
            Some(Self::Confirm)
        } else {
            None
        }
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

/// Why lane row `item` may not be approved now, as its line; none while `fast_lane::lane` holds
/// it in the lane. It reads the lane alone: each caller owns its check of the head.
fn lane_reason(item: &Item) -> Option<String> {
    match lane(item) {
        Some(Lane::In) => None,
        Some(Lane::Held(hold)) => Some(dropped_line(hold.words())),
        Some(Lane::Out) | None => Some(dropped_line(LEFT_THE_LANE)),
    }
}

/// The line of an approval Automatic sent that Resume found on Ask me.
const ASK_ME_NOW: &str = "Send review is on Ask me now";

/// `item`'s newest lane approval, of `head`, ended as `end`. An approval GitHub took answers
/// the row's round, so the row leaves the lane and nothing approves it twice; a lane approval
/// has no text to keep, so one that did not go leaves no `unsent`, and the row stays in the
/// lane for the next APPROVE n.
fn ended(item: &mut Item, head: &str, end: LaneEnd) {
    ended_with(item, head, end, None);
}

/// `item`'s newest lane approval, of `head`, failed for `reason`.
fn failed(item: &mut Item, head: &str, reason: String) {
    ended_with(item, head, LaneEnd::Failed, Some(reason));
}

fn ended_with(item: &mut Item, head: &str, end: LaneEnd, reason: Option<String>) {
    let Some(review) = item.requested_review.as_mut() else {
        return;
    };
    if review.unsent.as_ref().is_some_and(|unsent| unsent.lane) {
        review.unsent = None;
    }
    review.lane_outcome = Some(LaneOutcome {
        head: head.to_owned(),
        end,
        reason,
    });
    if end == LaneEnd::Approved {
        review_card::answered(item, head);
    }
}

/// `item` with no outcome of an earlier lane approval: a new round can list the same head, and
/// an approval that ends with no outcome (the item ended while it went) must read as not
/// approved, never as the earlier round's end.
fn forget_outcome(item: &mut Item) {
    if let Some(review) = item.requested_review.as_mut() {
        review.lane_outcome = None;
    }
}

/// `item`'s lane approval of `head` not sent, with its `line`.
fn not_approved(item: &mut Item, head: &str, line: String, now: &Timestamp) {
    if let Some(review) = item.requested_review.as_mut() {
        review.pending_send = None;
    }
    item.add_line(now, line);
    ended(item, head, LaneEnd::NotApproved);
}

/// A lane approval of `head`: an Approve with no text, sent by Automatic when `automatic`.
fn lane_send(head: &str, automatic: bool) -> PendingSend {
    PendingSend {
        head: head.to_owned(),
        event: ReviewEvent::Approve,
        body: String::new(),
        threads: Vec::new(),
        phase: SendPhase::Confirmed,
        lane: true,
        automatic,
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
        // The card listed this head; an approval of any other would be one nobody looked at.
        let moved = item
            .requested_review
            .as_ref()
            .is_none_or(|review| review.head != row.head);
        let reason = if moved {
            Some(HEAD_MOVED.to_owned())
        } else {
            lane_reason(item)
        };
        if let Some(line) = reason {
            item.add_line(now, line);
            ended(item, &row.head, LaneEnd::NotApproved);
            continue;
        }
        forget_outcome(item);
        work.extend(review_write::ask_send(
            &row.item,
            item,
            lane_send(&row.head, false),
            guarded,
        ));
    }
    work
}

/// Each lane row of `state` that its Send review step approves by itself
/// (`fast_lane::approves_by_itself`) and that no send of it is on its way for: its approval
/// asked as a Confirm asks it, in an engine whose write guard is `guarded`.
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
        // The global constraint: a failed Automatic approval is never sent again by itself on
        // that head. Spending the Start's word at the try makes the row an Ask me row, which
        // APPROVE n then lists, rather than one nothing would ever approve again.
        if let Some(start) = review.started.as_mut() {
            start.automatic = false;
        }
        forget_outcome(item);
        work.extend(review_write::ask_send(
            &id,
            item,
            lane_send(&head, true),
            guarded,
        ));
    }
    work
}

/// Review item `item`'s pending lane approval, if any.
fn lane_send_of(item: &Item) -> Option<&PendingSend> {
    item.requested_review
        .as_ref()
        .and_then(|review| review.pending_send.as_ref())
        .filter(|send| send.lane)
}

/// `item` as the read `facts` at `now` leave it for the lane: the user's own review on GitHub
/// taken (a review that answers the round answers it) and the draft state read. The rules take
/// that review only after the send's decision (Task 10's order for the user's own sends), so
/// the lane is judged on this copy.
fn with_this_read(item: &Item, facts: &PrFacts, now: &Timestamp) -> Item {
    let mut read = item.clone();
    review_card::take_review_on_github(&mut read, facts, now);
    if let Some(review) = read.requested_review.as_mut() {
        review.draft = facts.draft;
    }
    read
}

/// What review item `id`'s (`item`) pending send does at the complete read `facts` of its PR
/// at `now`, in an engine whose write guard is `guarded`. `review_write::at_read` decides first,
/// and alone for a send that is not the lane's: it owns the head check. A lane send it would
/// send goes only while `fast_lane::lane` still holds the row in the lane with this read
/// applied ([`with_this_read`]); else it is not sent, with its line.
pub(crate) fn after_read(
    id: &ItemId,
    item: &mut Item,
    facts: &PrFacts,
    now: &Timestamp,
    guarded: bool,
) -> Option<Work> {
    let Some(send) = lane_send_of(item).cloned() else {
        return review_write::at_read(id, item, facts, now, guarded);
    };
    let before = item
        .requested_review
        .as_ref()
        .and_then(|review| review.verdict.clone());
    let mut read = item.clone();
    let work = review_write::at_read(id, &mut read, facts, now, guarded);
    if matches!(work, Some(Work::SubmitReview { .. })) {
        if let Some(line) = lane_reason(&with_this_read(item, facts, now)) {
            not_approved(item, &send.head, line, now);
            return None;
        }
        *item = read;
        return work;
    }
    *item = read;
    let decided = item
        .requested_review
        .as_ref()
        .filter(|review| review.pending_send.is_none());
    if let Some(review) = decided {
        let found = review
            .verdict
            .as_ref()
            .filter(|verdict| Some(*verdict) != before.as_ref())
            .is_some_and(|verdict| {
                verdict.event == ReviewEvent::Approve && verdict.commit == send.head
            });
        let moved = send.phase == SendPhase::Confirmed && send.guarded == guarded;
        // A `Lost` send with no time it left was cut off before its request: a restart while
        // the pause held it. It never went, so it was not refused.
        let never_left = send.phase == SendPhase::Lost && send.left_at.is_none();
        if found {
            ended(item, &send.head, LaneEnd::Approved);
        } else if moved || never_left {
            ended(item, &send.head, LaneEnd::NotApproved);
        } else {
            failed(item, &send.head, review_write::LOST_NOT_FOUND.to_owned());
        }
    }
    work
}

/// What review item `id`'s (`item`) send of `event` at `commit` came to (`result`) at `now`, as
/// `review_write::sent` takes it; a lane send's end is then read from `result` itself, never
/// from a verdict an earlier round left.
pub(crate) fn sent(
    id: &ItemId,
    item: &mut Item,
    (commit, event): (&str, ReviewEvent),
    result: &Result<SendOutcome, SendError>,
    now: &Timestamp,
) -> Vec<Work> {
    let lane = lane_send_of(item).is_some_and(|send| {
        send.head == commit && send.event == event && send.phase != SendPhase::Confirmed
    });
    let work = review_write::sent(id, item, (commit, event), result, now);
    if lane {
        match result {
            Ok(SendOutcome::Sent { commit: put_on, .. })
                if put_on == commit && event == ReviewEvent::Approve =>
            {
                ended(item, commit, LaneEnd::Approved);
            }
            Ok(SendOutcome::Sent { commit: put_on, .. }) => {
                failed(item, commit, review_write::approval_elsewhere(put_on));
            }
            Ok(SendOutcome::Guarded) => failed(item, commit, GUARDED.to_owned()),
            Err(SendError::Refused(reason)) => {
                failed(item, commit, review_write::not_sent(reason));
            }
            Err(SendError::HeadMoved) => ended(item, commit, LaneEnd::NotApproved),
            // Still `Lost`: the next read decides it (`after_read`).
            Err(SendError::Lost { .. }) => {}
        }
    }
    work
}

/// `state` at a Resume at `now`, before the pause hands out `held`: each lane approval it held
/// is judged again, as the pause may have lasted long: a row no longer in the lane, or an
/// approval Automatic sent in a repository whose Send review step is back on Ask me, is not
/// approved, with its line, and its send cleared, so `rules::pause::still_wanted` drops it.
pub(crate) fn at_resume(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    held: &[Work],
    now: &Timestamp,
) {
    let dropped: Vec<(ItemId, String, String)> = held
        .iter()
        .filter_map(|work| {
            let Work::SubmitReview {
                item: id, commit, ..
            } = work
            else {
                return None;
            };
            let item = state.items.get(id)?;
            let send = lane_send_of(item).filter(|send| send.head == *commit)?;
            let ask_me_now = send.automatic
                && !item.repo_name().is_some_and(|repo| {
                    step_is_automatic(state, inbox, &repo, BuiltInStep::SendReview)
                });
            let line =
                lane_reason(item).or_else(|| ask_me_now.then(|| dropped_line(ASK_ME_NOW)))?;
            Some((id.clone(), send.head.clone(), line))
        })
        .collect();
    for (id, head, line) in dropped {
        if let Some(item) = state.items.get_mut(&id) {
            not_approved(item, &head, line, now);
        }
    }
}

/// How a row of a confirmed card stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowState {
    Sending,
    Ended(LaneEnd),
}

fn row_state(items: &IndexMap<ItemId, Item>, row: &LaneRow) -> RowState {
    let Some(review) = items
        .get(&row.item)
        .and_then(|item| item.requested_review.as_ref())
    else {
        return RowState::Ended(LaneEnd::NotApproved);
    };
    if review
        .pending_send
        .as_ref()
        .is_some_and(|send| send.lane && send.head == row.head)
    {
        return RowState::Sending;
    }
    // An item that ended while its approval went has no outcome: it was not approved.
    RowState::Ended(
        review
            .lane_outcome
            .as_ref()
            .filter(|outcome| outcome.head == row.head)
            .map_or(LaneEnd::NotApproved, |outcome| outcome.end),
    )
}

/// The result line of a card whose rows are all decided: "5 approved, 1 failed, 1 not
/// approved", each part left out when it is zero; none while a row's send is on its way.
fn result_line(items: &IndexMap<ItemId, Item>, facts: &LaneFacts) -> Option<String> {
    let states: Vec<RowState> = facts.rows.iter().map(|row| row_state(items, row)).collect();
    if states.contains(&RowState::Sending) {
        return None;
    }
    let count = |end: LaneEnd| {
        states
            .iter()
            .filter(|s| **s == RowState::Ended(end))
            .count()
    };
    let parts: Vec<String> = [
        (LaneEnd::Approved, "approved"),
        (LaneEnd::Failed, "failed"),
        (LaneEnd::NotApproved, "not approved"),
    ]
    .into_iter()
    .filter_map(|(end, words)| {
        let n = count(end);
        (n > 0).then(|| format!("{n} {words}"))
    })
    .collect();
    Some(parts.join(", "))
}

/// Whether the card `qid` (`question`) was answered Confirm.
fn confirmed(qid: &QuestionId, question: &Question, inbox: &BTreeMap<InboxId, InboxDoc>) -> bool {
    let rows = facts_of(question).map_or(0, |facts| facts.rows.len());
    picked(qid, question, inbox).and_then(|words| Pick::of(words, rows)) == Some(Pick::Confirm)
}

/// `state` with the result line of each confirmed card of APPROVE n whose rows are all decided
/// and that has none yet ([`result_line`]).
pub(crate) fn settle(state: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    let settled: Vec<(QuestionId, String)> = state
        .questions
        .iter()
        .filter(|(qid, question)| is_card(qid, question) && confirmed(qid, question, inbox))
        .filter_map(|(qid, question)| {
            let facts = facts_of(question).filter(|facts| facts.result.is_none())?;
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
/// them, as the Reviews batch never ends to drop them. A confirmed card whose result is still
/// to come stays, so that line is still written.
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
            let in_flight = confirmed(qid, question, inbox)
                && facts_of(question).is_some_and(|facts| facts.result.is_none());
            is_card(qid, question)
                && qid.number_of(&prefix).is_some()
                && picked(qid, question, inbox).is_some()
                && !in_flight
        })
        .map(|(qid, _)| qid.clone())
        .collect();
    for qid in answered {
        state.questions.remove(&qid);
    }
}

/// `state` without batch `batch`'s confirm cards: a closed Reviews batch approves nothing more.
pub(crate) fn drop_cards_of(state: &mut HudState, batch: &BatchId) {
    let prefix = card_prefix(batch);
    state
        .questions
        .retain(|qid, question| !(is_card(qid, question) && qid.number_of(&prefix).is_some()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_options_are_picked() {
        assert_eq!(Pick::of("Back", 3), Some(Pick::Back));
        assert_eq!(Pick::of(" confirm 3 ", 3), Some(Pick::Confirm));
        assert_eq!(Pick::of("Confirm", 3), None);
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
