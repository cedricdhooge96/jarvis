//! A batch's end and its report (spec §5.6 "A batch is done", board 6.3; user-flow P3 Task 6).
//!
//! - **The end rule** ([`end_pass`], run on the whole merged state after every commit by
//!   `rules::views`): an Item has ended for its batch ([`outcome_of`]) when it merged (`done` with a
//!   PR), was closed by someone else (`done` with no PR: `closed`, Ruling R41),
//!   was skipped (or left out by a start card before it started), or was left blocked (the user
//!   answered "Leave it blocked" on its end card, `Item.leftBlocked`). A batch whose source
//!   ends by itself ([`ends_by_itself`]: a hand-picked list, an epic) becomes `done` with its
//!   `doneAt` once its Board commit landed and every Item ended with nothing of it in flight
//!   ([`settled`]: no live Worker, no pending work, no plan review in flight, no clean up running
//!   or waiting for its card, no open Question, no work the pause holds). "The reader settled"
//!   is never read as "no work in flight". A growing source's batch (an iteration, a label, a
//!   view) stays open and its view says `allDone` ("all done for now").
//! - **The end card** ([`end_card`], `end-<item id>-<k>`, Ruling R40): once every other Item of
//!   a batch past its first Start ended, each Item that has not ended (blocked, chained, resume;
//!   not a `todo` one whose own Worker never started, which is queued: an Agent such as its
//!   planner is no start) with nothing in flight and no later start card to wait for is asked
//!   "Leave it blocked" or "Retry". An Item whose open PR the batch follows (`in-review`, a `cherry-pick` with its PR) is in flight while the PR waits on
//!   CI (also before it reports, until two reads of the head found zero checks), a reviewer,
//!   Jarvis or an open MERGE? (spec §8), and is asked the card "its PR waits on you" once the
//!   next move is the user's: Wait answered on the head, a draft, BLOCKED with every gate `ok`
//!   or with no CI, an adopted PR nothing of Jarvis's waits on (Ruling R47,
//!   [`pr_waits_on_others`]). One card per Item at a time: none while one is open, and again
//!   only after a newer line of it than the answered card; an open card whose Item moved on
//!   goes. A PR GitHub holds for a review (`REVIEW_REQUIRED`, the PR waits on the user, G3 `wait` or
//!   `na`) has a third option, "Merge without a reviewer" (issue #141): it writes the line
//!   `pr_merge::without_reviewer_line` on the head and reads the PR again, whose read asks the merge
//!   card's question (MERGE? "You are the only check."); the line is no move of the Item, so the end
//!   card is not asked again before it. Its answer is `answers::take_end_card`. A review item is
//!   never asked it (Review desk Task 5): its Retry and "Merge without a reviewer" would act on a
//!   teammate's PR. The epic's own Item is the source, not work
//!   (Ruling R41): it is left out of the counts and the rows, and holds the batch open only while
//!   the app's close of it is due (every child merged or closed, no answer of the user on it). A batch whose Board commit landed ends while booting too (one whose Items had all
//!   ended at its board read asks no start card).
//! - **The report** ([`reports`], derived on each snapshot with the whole inbox, never stored):
//!   for each done batch and each growing batch that is all done for now, how long it ran, the
//!   three counts, the user's decisions on its Items (start cards, plan cards, QA plans, MERGE?
//!   cards) and their median wait, the agents' sessions (the session logs' record) and
//!   escalations (each route's count), the usage (the five-hour window's peak and the week's
//!   rise while it ran, [`UsageMarks`]), the tokens of its Items' agent sessions (issue #96,
//!   `token_use`), one row per Item that ended (its tokens and each step's, its PR, a blocked
//!   one's reason, an Item done without a PR's why and writes, issue #90; the cell its Worker
//!   last ran on and whether it is above the ceiling, counted as the batch's check, issue #107),
//!   and each worktree left
//!   behind (a clean-up card's Keep, or a clean up that could
//!   not run), and each step a person did by hand while it ran (issue #154, `by_hand`: a message,
//!   a Retry, a Skip, a free answer, a commit or a merge of someone else on an Item's own PR).
//! - **The counts** ([`counts`]) each batch's chip reads (Ruling R15): its Items, those that
//!   ended, those left blocked, and whether all ended.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::answers::replied;
use super::asked::ask;
use super::batch_view::{Focus, view, was_started};
use super::by_hand::{self, ByHand};
use super::clean_up;
use super::dispatch::who;
use super::flow_step::FlowStep;
use super::follow;
use super::hold::answered;
use super::ids::{BatchId, InboxId, ItemId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{Class, GateWord, Gates, Item, WaitOwner, has_live_worker};
use super::plan_files;
use super::plan_review::review_in_flight;
use super::pr_merge;
use super::question::Question;
use super::repo_settings::bounds_of;
use super::review_round::{self, ReviewRound, RoundReport};
use super::routing::{Route, Tier, above_ceiling};
use super::start_card::{self, Admission};
use super::token_use::{StepTokens, per_step};
use super::worker::WorkerName;
use super::workspace::{Batch, BatchState, Source, Usage};

/// What one Item of a batch came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ReportOutcome {
    /// Its PR merged.
    Merged,
    /// The user skipped it.
    Skipped,
    /// It was left blocked.
    Blocked,
    /// Someone else closed its issue, with no PR of it (Ruling R41): not a merge.
    Closed,
    /// It ended done without a PR (issue #90): its Worker reported a result that is not code
    /// (issues filed, task boxes ticked) and its branch had no commit.
    #[serde(rename = "noPr")]
    NoPr,
    /// A review item the user approved in its round (the Review desk, `review_round`).
    Approved,
    /// A review item the user asked changes of in its round.
    #[serde(rename = "changesAsked")]
    ChangesAsked,
    /// A review item the user commented on in its round.
    Commented,
    /// A review item the user took over, whatever its PR did after.
    #[serde(rename = "takenOver")]
    TakenOver,
}

/// How often the batch waited on the user, and how long.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Decisions {
    /// The Items that started (Ruling R42: board 6.3's "9 starts" for 9 Items).
    pub starts: u32,
    /// Plan cards answered.
    pub plans: u32,
    /// QA plans answered.
    pub qa: u32,
    /// MERGE? cards answered.
    pub merges: u32,
    /// The median time a decision waited, in seconds; `null` with none.
    #[ts(type = "number | null")]
    pub median_wait_secs: Option<u64>,
}

/// The usage while the batch ran, in whole percent (board 6.3: "5h window peak 71 %, week
/// +18 %").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UsagePeak {
    /// The five-hour window's highest use; `null` when none was read.
    pub five_hour: Option<u8>,
    /// How far the seven-day window rose, from the first reading to the last; `null` when none
    /// was read.
    pub week_rise: Option<u8>,
}

/// An Item's PR on its report row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReportPr {
    /// Its number.
    pub number: u32,
    /// Its page.
    pub url: String,
}

/// One Item's line of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReportRow {
    /// The Item.
    pub item: ItemId,
    /// Its title.
    pub title: String,
    /// Its PR; `null` without one.
    pub pr: Option<ReportPr>,
    /// What it came to.
    pub outcome: ReportOutcome,
    /// Why a blocked Item is blocked (its `next`), or why one done without a PR needed no code;
    /// `null` for the others.
    pub reason: Option<String>,
    /// Each write the Worker of an Item done without a PR reported (issue #90: an issue it
    /// filed, by its URL), in its order; empty for the others.
    pub writes: Vec<String>,
    /// The cell its own Worker's last session ran on (issue #107, `Route::ran_on`); `null` for
    /// an Item that never started.
    pub ran_on: Option<Tier>,
    /// Whether `ranOn` is above its repository's ceiling as it stands now
    /// (`routing::above_ceiling`).
    pub above_limit: bool,
    /// The tokens its agent sessions used (issue #96, `token_use`); 0 when none was read.
    #[ts(type = "number")]
    pub tokens: u64,
    /// Those tokens per step, in the flow's order, each step with some.
    pub steps: Vec<StepTokens>,
}

/// What a done batch came to (board 6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BatchReport {
    /// The batch.
    pub batch: BatchId,
    /// How long it ran, in seconds.
    #[ts(type = "number")]
    pub took_secs: u64,
    /// Its Items merged.
    pub merged: u32,
    /// Its Items skipped.
    pub skipped: u32,
    /// Its Items left blocked.
    pub blocked: u32,
    /// Its Items whose issue someone else closed, with no PR (Ruling R41).
    pub closed: u32,
    /// Its Items done without a PR (issue #90).
    pub no_pr: u32,
    /// The user's decisions.
    pub decisions: Decisions,
    /// The agent sessions it ran.
    pub sessions: u32,
    /// The escalations it took.
    pub escalations: u32,
    /// Its rows whose Worker's last session ran above the ceiling (issue #107: the batch's
    /// check, `ReportRow.aboveLimit`).
    pub above_limit: u32,
    /// The usage while it ran; `null` when none was read.
    pub usage: Option<UsagePeak>,
    /// The tokens of its rows' Items (issue #96).
    #[ts(type = "number")]
    pub tokens: u64,
    /// One line per Item that ended.
    pub items: Vec<ReportRow>,
    /// What it left behind: each worktree kept, by its folder.
    pub left_behind: Vec<String>,
    /// What a person did by hand while it ran, oldest first (issue #154: the "Done by hand"
    /// section, one row per step to give a root cause).
    pub by_hand: Vec<ByHand>,
    /// The Reviews batch's round this report is of (the Review desk, design §5.13); absent for
    /// any other batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub round: Option<RoundReport>,
}

/// Engine-only: the usage readings a batch saw while it was open (`Batch.usageMarks`), for its
/// report's [`UsagePeak`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMarks {
    /// The five-hour window's highest use read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub five_hour_peak: Option<u8>,
    /// The seven-day window's first use read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week_first: Option<u8>,
    /// The seven-day window's last use read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week_last: Option<u8>,
}

impl UsageMarks {
    /// The marks with `usage` read.
    #[must_use]
    pub fn read(self, usage: &Usage) -> Self {
        let percent = |window: Option<&super::workspace::UsageWindow>| {
            window
                .and_then(|window| window.used_percentage.as_f64())
                .map(|used| {
                    // A percent is 0 to 100; whatever the status line wrote is clamped.
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "clamped to 0..=100 first"
                    )]
                    let whole = used.round().clamp(0.0, 100.0) as u8;
                    whole
                })
        };
        let five = percent(usage.five_hour.as_ref());
        let week = percent(usage.seven_day.as_ref());
        Self {
            five_hour_peak: match (self.five_hour_peak, five) {
                (Some(peak), Some(now)) => Some(peak.max(now)),
                (peak, now) => peak.or(now),
            },
            week_first: self.week_first.or(week),
            week_last: week.or(self.week_last),
        }
    }

    /// The report's usage: none when no window was read.
    #[must_use]
    pub fn peak(self) -> Option<UsagePeak> {
        let week_rise = match (self.week_first, self.week_last) {
            (Some(first), Some(last)) => Some(last.saturating_sub(first)),
            _ => None,
        };
        (self.five_hour_peak.is_some() || week_rise.is_some()).then_some(UsagePeak {
            five_hour: self.five_hour_peak,
            week_rise,
        })
    }
}

/// Whether a batch of `source` ends by itself (spec §5.6): a hand-picked list and an epic do;
/// an iteration, a label, a view and the Reviews batch can still grow, and say "all done for
/// now" instead.
#[must_use]
pub fn ends_by_itself(source: &Source) -> bool {
    match source {
        Source::List { .. } | Source::Epic { .. } => true,
        Source::Iteration { .. }
        | Source::Label { .. }
        | Source::View { .. }
        | Source::Reviews {} => false,
    }
}

/// Whether `item` was left blocked: the user's "Leave it blocked" on its end card stands (an
/// Item that has not ended, with no live Worker and not queued again; Ruling R40). The end pass
/// clears the mark of an Item that moved on.
#[must_use]
pub(crate) fn is_left_blocked(item: &Item) -> bool {
    // A queued `todo` Item starts again (its blocker closed): it moved on.
    item.left_blocked
        && !matches!(item.class, Class::Done | Class::Skipped)
        && !has_live_worker(item)
        && !queued_to_start(item)
}

/// Whether `item` is a `todo` Item whose own Worker never started: it is queued (a rating, a
/// free place, a setup, a trust write, a port, or its plan stage), not stuck, and the dispatch
/// starts it. An Agent that ran for it (the planner, whose plan waits for its review, its Plan
/// card or its start) is no start of the Item: its `worker` holds the Agent, not its own Worker
/// (the real P2 try of 2026-11-22 asked "it has not started" end cards in the plan stage).
///
/// An Item whose plan waits for another Item's PR (issue #94, `plan_files::is_wait_line`) is not
/// queued: it waits on that Item, so it is asked the end card with it, and "Leave it blocked" on
/// the other one lets it start.
fn queued_to_start(item: &Item) -> bool {
    item.class == Class::Todo
        && item
            .worker
            .as_ref()
            .is_none_or(|worker| worker.role.is_some())
        && !item.next.as_deref().is_some_and(plan_files::is_wait_line)
}

/// What Item `item` came to for its batch; none while it has not ended. `left_out`: a start
/// card's answer left it out of its batch (`start_card::Admission::LeftOut`), which ends an Item
/// that never started as a skip.
#[must_use]
pub(crate) fn outcome_of(item: &Item, left_out: bool) -> Option<ReportOutcome> {
    match item.class {
        // A PR of it merged (a cherry-pick's too); else someone else closed its issue (R41).
        Class::Done if item.pr.is_some() || item.cherry_pick_of.is_some() => {
            Some(ReportOutcome::Merged)
        }
        // Its Worker reported a result that is not code (issue #90).
        Class::Done if item.no_code.is_some() => Some(ReportOutcome::NoPr),
        Class::Done => Some(ReportOutcome::Closed),
        Class::Skipped => Some(ReportOutcome::Skipped),
        _ if is_left_blocked(item) => Some(ReportOutcome::Blocked),
        Class::Todo if left_out && !was_started(item) && item.pr.is_none() => {
            Some(ReportOutcome::Skipped)
        }
        Class::Todo
        | Class::InReview
        | Class::Blocked
        | Class::Chained
        | Class::Umbrella
        | Class::Resume
        | Class::CherryPick => None,
    }
}

/// Whether nothing of Item `id` (`item`) of `state` is in flight: no live Worker, no work
/// pending on its Worker, no plan review in flight, no clean up running or waiting for its card, no Question of it the
/// user has not replied to (an answer, an approval, a dismiss),
/// and no work of it the pause holds.
#[must_use]
pub(crate) fn settled(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> bool {
    settled_asking(state, inbox, id, item, false)
}

/// [`settled`]; with `but_its_end_card`, an open end card of the Item does not count (it waits
/// on the user's answer, and the Item is still the card's).
fn settled_asking(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
    but_its_end_card: bool,
) -> bool {
    let pending = item
        .worker
        .as_ref()
        .is_some_and(|worker| worker.pending.is_some());
    // A Question the user replied to waits on the user no more: an answer, a Plan card's
    // answer, a permission card's approval, a dismiss (`answers::replied`).
    let asking = state.questions.iter().any(|(qid, question)| {
        question.item() == Some(id)
            && !(but_its_end_card && is_end_card(qid, question))
            && !replied(qid, question, inbox)
    });
    let held = state
        .workspace
        .paused
        .as_ref()
        .is_some_and(|paused| paused.held.iter().any(|work| work.item() == Some(id)));
    !has_live_worker(item)
        && !pending
        && review_in_flight(item).is_none()
        && !cleaning_up(item)
        && !asking
        && !held
}

/// Whether Item `item`'s clean up runs or waits for its card: its step is the clean up's, unless
/// the write guard held it (its newest clean-up line is a "would clean up" line: nothing was
/// sent, and nothing will land).
fn cleaning_up(item: &Item) -> bool {
    item.step == Some(FlowStep::CleanUp)
        && !item
            .history
            .values()
            .rev()
            .find(|line| clean_up::is_clean_up_line(line))
            .is_some_and(|line| clean_up::is_would_clean_up(line))
}

/// What a batch's chip and its end read (Ruling R15).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchCounts {
    /// Its Items, the epic's own left out (Ruling R41).
    pub items: u32,
    /// Those that ended: merged, closed, skipped or left blocked.
    pub ended: u32,
    /// Those left blocked.
    pub left_blocked: u32,
    /// Whether it holds Items and each ended with nothing of it in flight.
    pub all_ended: bool,
}

/// Whether `item` is the epic its batch's source names (`source`): the source, not work
/// (Ruling R41: board 6.3 shows no row of it, and its chip counts the children).
fn is_the_source(source: Option<&Source>, item: &Item) -> bool {
    match source {
        Some(Source::Epic { reference }) => item
            .issue_key()
            .is_some_and(|key| key.to_string() == *reference),
        _ => false,
    }
}

/// The epic's own Item of batch `batch`, when it is one (see [`is_the_source`]).
fn the_source<'a>(state: &'a HudState, batch: &BatchId) -> Option<(&'a ItemId, &'a Item)> {
    let source = state
        .workspace
        .batches
        .get(batch)
        .map(|batch| &batch.source);
    state
        .items
        .iter()
        .find(|(_, item)| item.batch.as_ref() == Some(batch) && is_the_source(source, item))
}

/// Each Item of batch `batch` in `state` but the epic's own (the source, Ruling R41), with what
/// it came to (none while it has not ended).
fn outcomes<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) -> Vec<(&'a ItemId, &'a Item, Option<ReportOutcome>)> {
    let source = state
        .workspace
        .batches
        .get(batch)
        .map(|batch| &batch.source);
    let own = view(state, &Focus::Batch(batch.clone()));
    // Before a Start, a card's Not now leaves its rows out until the user asks it again (Ruling
    // R31): the batch waits, nothing of it ended.
    let passed = start_card::passed(&own, inbox);
    state
        .items
        .iter()
        .filter(|(_, item)| item.batch.as_ref() == Some(batch) && !is_the_source(source, item))
        .map(|(id, item)| {
            let left_out = passed && start_card::admission(&own, inbox, id) == Admission::LeftOut;
            (id, item, outcome_of(item, left_out))
        })
        .collect()
}

/// The counts of batch `batch` in `state` (see [`BatchCounts`]).
#[must_use]
pub fn counts(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
) -> BatchCounts {
    let each = outcomes(state, inbox, batch);
    let ended = each
        .iter()
        .filter(|(.., outcome)| outcome.is_some())
        .count();
    let left_blocked = each
        .iter()
        .filter(|(.., outcome)| *outcome == Some(ReportOutcome::Blocked))
        .count();
    let all_ended = !each.is_empty()
        && each
            .iter()
            .all(|(id, item, outcome)| outcome.is_some() && settled(state, inbox, id, item));
    BatchCounts {
        items: count(each.len()),
        ended: count(ended),
        left_blocked: count(left_blocked),
        all_ended,
    }
}

/// `n` as a `u32`, saturating.
fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Whether an open batch's view says "all done for now": a growing source whose Items all
/// ended (a batch that ends by itself becomes `done` instead). The Reviews batch says it per
/// `round`, its newest: its Items never all end, as it never closes by itself.
#[must_use]
pub fn all_done_for_now(batch: &Batch, counts: BatchCounts, round: Option<&ReviewRound>) -> bool {
    let ended = match batch.source {
        Source::Reviews {} => round.is_some_and(|round| round.ended),
        _ => counts.all_ended,
    };
    batch.state == BatchState::Open && !ends_by_itself(&batch.source) && ended
}

/// The answer that counts an Item as ended, left blocked.
pub const LEAVE_IT_BLOCKED: &str = "Leave it blocked";

/// The answer that tries the Item again, as its `retry`.
pub const RETRY: &str = "Retry";

/// The answer of an end card whose PR GitHub holds for a review (issue #141) that goes on to the
/// merge card's question: MERGE? on the PR's head, which a "Merge now" bound to the head
/// answers. GitHub's own rules still decide the merge (`pr_merge::readiness_with`).
pub const MERGE_WITHOUT_A_REVIEWER: &str = "Merge without a reviewer";

/// The lead of an end card's id: `end-<item id>-<k>`.
const END_LEAD: &str = "end-";

/// The end card's evidence: what each answer does.
pub const END_EVIDENCE: &str =
    "Leave it blocked counts it as ended, and the batch can end; Retry tries it again.";

/// The review decision GitHub gives a PR whose branch rule asks a review nobody gave.
const REVIEW_REQUIRED: &str = "REVIEW_REQUIRED";

/// The history line of the end card's "Leave it blocked".
pub const LEFT_BLOCKED_LINE: &str = "left blocked by you";

/// The prefix the end card of Item `item` is asked under (`end-<item id>`; the asking adds
/// `-<k>`).
#[must_use]
pub fn end_prefix(item: &ItemId) -> String {
    format!("{END_LEAD}{}", item.as_str())
}

/// Whether `question` (id `id`) is an end card: a `choice` whose id is exactly
/// `end-<its item id>-<k>`.
#[must_use]
pub fn is_end_card(id: &QuestionId, question: &Question) -> bool {
    let Some(item) = question
        .item()
        .filter(|_| matches!(question, Question::Choice { .. }))
    else {
        return false;
    };
    id.as_str()
        .strip_prefix(&format!("{}-", end_prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
}

/// Why the end card of an Item on its open PR is asked (Ruling R47): the next move is the user's.
pub const PR_WAITS_ON_YOU: &str = "its PR waits on you";

/// The end card of Item `id` (`item`) of batch `name`, asked at `now` (spec §5.6, "Blocked for
/// good"): "<who> did not end: <its next>. Every other Item of <name> ended.", Leave it blocked
/// or Retry, none recommended.
#[must_use]
pub fn end_card(id: &ItemId, item: &Item, name: &str, now: &Timestamp) -> Question {
    // Ruling R47: an Item asked this card on its open PR waits on the user's move there.
    // It names the PR's own words of the user's move, so the card says what to do (issue #141).
    let on_its_pr =
        follows_its_pr(item).then(|| match item.pr.as_ref().and_then(|pr| pr.wait.as_ref()) {
            Some(wait) if wait.owner == WaitOwner::You && !wait.text.is_empty() => {
                format!("{PR_WAITS_ON_YOU} ({})", wait.text)
            }
            _ => PR_WAITS_ON_YOU.to_owned(),
        });
    let why = on_its_pr
        .as_deref()
        .or_else(|| item.next.as_deref().filter(|next| !next.is_empty()))
        .unwrap_or(match item.class {
            Class::Chained => "it waits for another Item",
            Class::Resume => "it waits to resume",
            Class::InReview | Class::CherryPick => "its PR is open",
            Class::Todo => "it has not started",
            Class::Blocked | Class::Umbrella | Class::Done | Class::Skipped => "it is blocked",
        });
    Question::Choice {
        item: Some(id.clone()),
        repo: None,
        question: format!(
            "{} did not end: {why}. Every other Item of {name} ended.",
            who(item)
        ),
        recommended: None,
        why: None,
        evidence: END_EVIDENCE.to_owned(),
        options: end_options(item),
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// The options of the end card of `item`: Leave it blocked and Retry, and with its PR held
/// for a review the way forward, "Merge without a reviewer" (issue #141). The PR waits on the
/// user, GitHub reads its review as required, and no fix, thread or check is the move: G3 is
/// `wait` (a reviewer nobody named) or `na` (the Setup's Reviewers is None, so Jarvis asks
/// nobody and GitHub's own rule holds the merge).
fn end_options(item: &Item) -> Vec<String> {
    let mut options = vec![LEAVE_IT_BLOCKED.to_owned(), RETRY.to_owned()];
    let held_for_a_review = follows_its_pr(item)
        && item.pr.as_ref().is_some_and(|pr| {
            pr.review.as_deref() == Some(REVIEW_REQUIRED)
                && pr
                    .wait
                    .as_ref()
                    .is_some_and(|wait| wait.owner == WaitOwner::You)
                && matches!(&pr.gates, Gates::Words(words) if matches!(words[2], GateWord::Wait | GateWord::Na))
        });
    if held_for_a_review {
        options.push(MERGE_WITHOUT_A_REVIEWER.to_owned());
    }
    options
}

/// Whether Item `id`'s end card was asked since its newest history line: a card stays the one
/// answer until the Item moves again (its Retry's line, a new block). The user's own "Merge
/// without a reviewer" line is no move: the read it sends comes next.
fn asked_since_its_last_line(state: &HudState, id: &ItemId, item: &Item) -> bool {
    let last = item
        .history
        .iter()
        .rev()
        .find(|(_, line)| !pr_merge::is_without_reviewer_line(line))
        .map_or(0, |(at, _)| *at);
    state.questions.iter().any(|(qid, question)| {
        question.item() == Some(id)
            && is_end_card(qid, question)
            && u64::try_from(question.asked_at().epoch_millis()).unwrap_or_default() >= last
    })
}

/// Whether an end card of Item `id` waits on the user's answer: one card per Item at a time, so
/// a new line of the Item while it is open asks no second one.
fn has_an_open_end_card(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
) -> bool {
    state.questions.iter().any(|(qid, question)| {
        question.item() == Some(id) && is_end_card(qid, question) && !replied(qid, question, inbox)
    })
}

/// Whether `item` follows its open PR (`in-review`, or a `cherry-pick` with its PR): it ends
/// when the PR merges (or turns `blocked`).
fn follows_its_pr(item: &Item) -> bool {
    item.class.follows_a_pr() && item.pr.is_some()
}

/// Whether Item `id` (`item`) of batch view `own` follows an open PR that waits on someone else
/// (Ruling R47): it is in flight, so no end card. In flight: a Merge now bound to the PR's head
/// (Jarvis merges), a PR not read yet, and, on the batch's own PR, a move of Jarvis, a
/// reviewer or CI (CI too while it has not reported: G2 `run`, or `na` until two reads of the
/// head found zero checks, `pr_merge::no_checks_line`). The next move is the user's: a Wait (or
/// a No) answered on the head, a draft, the user's own move with CI reported or with no CI
/// (GitHub holding the PR BLOCKED with every gate `ok`, a reviewer to name), and an adopted PR
/// that nothing of Jarvis's waits on. An open MERGE? card holds the Item through
/// [`settled_asking`].
fn pr_waits_on_others(
    own: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &ItemId,
    item: &Item,
) -> bool {
    let Some(pr) = item.pr.as_ref().filter(|_| item.class.follows_a_pr()) else {
        return false;
    };
    if let Some(head12) = pr.head.as_deref().and_then(|head| head.get(..12)) {
        if pr_merge::bound_head(own, inbox, id).as_deref() == Some(head12) {
            return true;
        }
        if pr_merge::waited_on(own, inbox, id, head12) {
            return false;
        }
    }
    if item.next.as_deref() == Some(follow::PR_IS_A_DRAFT) {
        return false;
    }
    let Some(wait) = pr.wait.as_ref() else {
        return true;
    };
    if !follow::is_own(item, own.workspace.began_at()) {
        return wait.owner == WaitOwner::Jarvis;
    }
    // G2 `na` is CI that has not reported, until two reads of the head found zero checks
    // (`pr_merge::no_checks_line`): then the repository runs no CI on it.
    let no_ci = pr
        .head
        .as_deref()
        .and_then(|head| head.get(..12))
        .is_some_and(|head12| item.has_line_since(&pr_merge::no_checks_line(head12), None));
    let ci_moves = match &pr.gates {
        Gates::Words(words) => words[1] == GateWord::Run || (words[1] == GateWord::Na && !no_ci),
        Gates::Legacy(_) => true,
    };
    match wait.owner {
        WaitOwner::Jarvis | WaitOwner::Reviewer => true,
        WaitOwner::Ci | WaitOwner::You => ci_moves,
    }
}

/// Whether Item `id` (`item`) of batch view `own` in `state` would wait for its end card (Ruling
/// R40): it has not ended (`outcome`), nothing of it is in flight but its own end card, and no
/// later start card holds it; chained and resume ones too. A `todo` Item whose own Worker never
/// started is queued ([`queued_to_start`]), not stuck: the dispatch starts it. An
/// Item whose open PR waits on CI, a reviewer or Jarvis (spec §8: PR · CI, ON OTHERS) is in
/// flight, not blocked for good ([`pr_waits_on_others`], Ruling R47).
fn waits_for_its_card(
    state: &HudState,
    own: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &Item),
    outcome: Option<ReportOutcome>,
) -> bool {
    let admission = start_card::admission(own, inbox, id);
    outcome.is_none()
        && !queued_to_start(item)
        && admission != Admission::WaitsForAGate
        && !(admission == Admission::Admitted && pr_waits_on_others(own, inbox, id, item))
        && settled_asking(state, inbox, id, item, true)
}

/// The end pass over `next`, the whole state a commit leaves (`inbox`, the docs with the
/// commit's), at `now` (see the module head): a stale "Leave it blocked" is cleared, each open
/// batch reads a new usage reading (`before`'s differs), the end cards are asked, and each
/// batch that ends by itself and ended becomes `done`. The ids of the cards asked.
pub(crate) fn end_pass(
    before: &HudState,
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
) -> Vec<QuestionId> {
    for item in next.items.values_mut() {
        if item.left_blocked && !is_left_blocked(item) {
            item.left_blocked = false;
        }
    }
    if next.workspace.usage != before.workspace.usage
        && let Some(usage) = next.workspace.usage.clone()
    {
        for batch in next.workspace.batches.values_mut() {
            if batch.is_live() {
                batch.usage_marks = Some(batch.usage_marks.unwrap_or_default().read(&usage));
            }
        }
    }
    let open: Vec<(BatchId, String, bool, bool)> = next
        .workspace
        .batches
        .values()
        // A booting batch whose Board commit landed ends too: one whose Items had all ended at its
        // board read asks no start card (none is empty) and would never open.
        .filter(|batch| batch.is_live() && batch.boarded && !batch.board_awaited)
        .map(|batch| {
            (
                batch.id.clone(),
                batch.name.clone(),
                ends_by_itself(&batch.source),
                batch.board_error.is_none(),
            )
        })
        .collect();
    let mut asked = Vec::new();
    for (batch, name, ends, read) in open {
        let each = outcomes(next, inbox, &batch);
        let open_items: Vec<&(&ItemId, &Item, Option<ReportOutcome>)> = each
            .iter()
            .filter(|(id, item, outcome)| outcome.is_none() || !settled(next, inbox, id, item))
            .collect();
        let own = view(next, &Focus::Batch(batch.clone()));
        // Before its first Start the start card decides the batch's Items: no end card.
        let started = start_card::passed(&own, inbox);
        // Ruling R40: the end card once every other Item ended (only such Items are left).
        let all_wait = started
            && open_items.iter().all(|(id, item, outcome)| {
                waits_for_its_card(next, &own, inbox, (id, item), *outcome)
            });
        let qualify: BTreeSet<ItemId> = open_items
            .iter()
            .filter(|_| all_wait)
            .map(|(id, ..)| (*id).clone())
            .collect();
        let cards: Vec<(ItemId, Question)> = open_items
            .iter()
            .filter(|(id, item, _)| {
                // A review item's PR is a teammate's: Retry or Merge without a reviewer would
                // act on it, and the review's own cards ask what the user may do.
                qualify.contains(*id)
                    && !super::review_items::is_review_item(item)
                    && !has_an_open_end_card(next, inbox, id)
                    && !asked_since_its_last_line(next, id, item)
            })
            .map(|(id, item, _)| ((*id).clone(), end_card(id, item, &name, now)))
            .collect();
        // An open end card whose Item moved on (it runs again, it ended, another Item came) goes.
        let stale: Vec<QuestionId> = next
            .questions
            .iter()
            .filter(|(qid, question)| {
                is_end_card(qid, question)
                    && !answered(qid, question, inbox)
                    && question.item().is_some_and(|item| {
                        next.items
                            .get(item)
                            .is_some_and(|it| it.batch.as_ref() == Some(&batch))
                            && !qualify.contains(item)
                    })
            })
            .map(|(qid, _)| qid.clone())
            .collect();
        // The epic's own Item holds the batch open only while its close by the app is due: every
        // child merged or closed, and no answer of the user on it yet (an umbrella's close confirm).
        // Otherwise it is the source, not work (Ruling R40).
        let close_due = the_source(next, &batch).is_some_and(|(id, item)| {
            item.class == Class::Umbrella
                && each.iter().all(|(.., outcome)| {
                    matches!(outcome, Some(ReportOutcome::Merged | ReportOutcome::Closed))
                })
                && !next.questions.iter().any(|(qid, question)| {
                    question.item() == Some(id) && answered(qid, question, inbox)
                })
        });
        // A list or an epic with no Item of its own (every ref in another batch, an epic with no
        // sub-issue) has nothing to do: it ends at once, its report empty (final review M5), but
        // not on a read that failed, which reads again.
        let ended = (read || !each.is_empty()) && open_items.is_empty() && !close_due;
        for qid in &stale {
            next.questions.remove(qid);
        }
        let live = next.questions.clone();
        for (id, card) in cards {
            asked.extend(ask(next, &live, inbox, &end_prefix(&id), card));
        }
        if ended
            && ends
            && let Some(done) = next.workspace.batches.get_mut(&batch)
        {
            done.state = BatchState::Done;
            done.done_at = Some(now.clone());
            done.board_error = None;
        }
    }
    asked
}

/// The report of each done batch of `state` and each growing batch that is all done for now
/// (see the module head), the decisions read from `inbox` (the whole inbox).
#[must_use]
pub fn reports(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> BTreeMap<BatchId, BatchReport> {
    let counts = state
        .workspace
        .batches
        .keys()
        .map(|id| (id.clone(), counts(state, inbox, id)))
        .collect();
    reports_with(
        state,
        inbox,
        &counts,
        &review_round::rounds_of(state, inbox),
    )
}

/// [`reports`] over each batch's `counts` and Reviews `rounds` the caller derived already: a
/// round reads every Question of its items, so a snapshot derives it once (design §8 item 2).
#[must_use]
pub fn reports_with(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    counts: &BTreeMap<BatchId, BatchCounts>,
    rounds: &BTreeMap<BatchId, ReviewRound>,
) -> BTreeMap<BatchId, BatchReport> {
    state
        .workspace
        .batches
        .values()
        .filter(|batch| {
            batch.state == BatchState::Done
                || all_done_for_now(
                    batch,
                    counts.get(&batch.id).copied().unwrap_or_default(),
                    rounds.get(&batch.id),
                )
        })
        .map(|batch| {
            let round = rounds.get(&batch.id);
            (batch.id.clone(), report(state, inbox, batch, round))
        })
        .collect()
}

/// Whether Item `id` started (Ruling R42): it has a Worker, or a session of it landed.
fn started(state: &HudState, id: &ItemId, item: &Item) -> bool {
    item.worker.is_some() || state.session_logs.iter().any(|record| record.item == *id)
}

/// The report of `batch` (see [`reports`]); of its `round` when it is the Reviews batch.
pub(crate) fn report(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &Batch,
    round: Option<&ReviewRound>,
) -> BatchReport {
    let (each, began_at) = match round {
        Some(round) => (
            review_round::outcomes(state, round),
            u64::try_from(round.started_at.epoch_millis()).unwrap_or(batch.began_at),
        ),
        None => (outcomes(state, inbox, &batch.id), batch.began_at),
    };
    let rows: Vec<ReportRow> = each
        .iter()
        .filter_map(|(id, item, outcome)| Some(row(state, inbox, (id, item), (*outcome)?)))
        .collect();
    let tally =
        |outcome: ReportOutcome| count(rows.iter().filter(|row| row.outcome == outcome).count());
    let own: BTreeSet<&ItemId> = each.iter().map(|(id, ..)| *id).collect();
    // A batch all done for now ran until its newest line.
    let end = batch.done_at.as_ref().map_or_else(
        || {
            each.iter()
                .filter_map(|(_, item, _)| item.history.keys().next_back().copied())
                .max()
                .unwrap_or(began_at)
        },
        |at| u64::try_from(at.epoch_millis()).unwrap_or_default(),
    );
    BatchReport {
        batch: batch.id.clone(),
        took_secs: end.saturating_sub(began_at) / 1000,
        merged: tally(ReportOutcome::Merged),
        skipped: tally(ReportOutcome::Skipped),
        blocked: tally(ReportOutcome::Blocked),
        closed: tally(ReportOutcome::Closed),
        no_pr: tally(ReportOutcome::NoPr),
        decisions: Decisions {
            // Ruling R42: the Items that started (a Worker of it, or a session of it landed).
            starts: count(
                each.iter()
                    .filter(|(id, item, _)| started(state, id, item))
                    .count(),
            ),
            ..decisions(state, inbox, &batch.id, &own)
        },
        sessions: count(
            state
                .session_logs
                .iter()
                .filter(|record| own.contains(&record.item))
                .map(|record| record.sessions.len())
                .sum(),
        ),
        escalations: each
            .iter()
            .filter_map(|(_, item, _)| item.route.as_ref())
            .map(|route| u32::from(route.escalations()))
            .sum(),
        above_limit: count(rows.iter().filter(|row| row.above_limit).count()),
        usage: batch.usage_marks.and_then(UsageMarks::peak),
        tokens: rows
            .iter()
            .map(|row| row.tokens)
            .fold(0, u64::saturating_add),
        items: rows,
        left_behind: left_behind(state, &each),
        by_hand: by_hand::steps(
            state,
            inbox,
            &own,
            (
                began_at,
                batch
                    .done_at
                    .as_ref()
                    .and_then(|at| u64::try_from(at.epoch_millis()).ok()),
            ),
        ),
        round: round.map(|round| review_round::report(round, &each)),
    }
}

/// The report row of Item `id` (`item`) of `state`, which came to `outcome`.
fn row(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, item): (&ItemId, &Item),
    outcome: ReportOutcome,
) -> ReportRow {
    let ran_on = item
        .route
        .as_ref()
        .filter(|_| started(state, id, item))
        .map(Route::ran_on);
    ReportRow {
        item: id.clone(),
        title: item.title.clone(),
        pr: item.pr.as_ref().map(|pr| ReportPr {
            number: pr.number,
            url: format!("https://github.com/{}/pull/{}", item.repo, pr.number),
        }),
        outcome,
        reason: match outcome {
            ReportOutcome::Blocked => item.next.clone().filter(|next| !next.is_empty()),
            ReportOutcome::NoPr => item.no_code.as_ref().map(|report| report.why.clone()),
            ReportOutcome::TakenOver => review_round::reason(item, outcome),
            _ => None,
        },
        writes: item
            .no_code
            .as_ref()
            .map(|report| report.writes.clone())
            .unwrap_or_default(),
        ran_on,
        above_limit: ran_on.is_some_and(|tier| above_ceiling(tier, &bounds_of(inbox, &item.repo))),
        tokens: item.tokens.total(),
        steps: per_step(&item.tokens),
    }
}

/// What kind of decision a Question is, for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decided {
    Start,
    Plan,
    Qa,
    Merge,
}

/// The user's decisions on batch `batch`'s cards and on its Items' (`own`): each answer Jarvis
/// took with no note (a superseded or refused one is no decision) to a plan card, a QA plan or a
/// MERGE? card, and the median of their waits and the start cards' (the answer's `at` less its
/// Question's `askedAt`). The starts are counted by `report` (Ruling R42).
fn decisions(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    batch: &BatchId,
    own: &BTreeSet<&ItemId>,
) -> Decisions {
    let mut decided = Decisions::default();
    let mut waits = Vec::new();
    for doc in inbox.values() {
        let (InboxDoc::Answer {
            question,
            question_asked_at: asked_at,
            at,
            note,
            done_at: Some(_),
            ..
        }
        | InboxDoc::PlanAnswer {
            question,
            question_asked_at: asked_at,
            at,
            note,
            done_at: Some(_),
            ..
        }) = doc
        else {
            continue;
        };
        if note.is_some() {
            continue;
        }
        let kind = decided_kind(state, doc, question, batch, own);
        let Some(kind) = kind else {
            continue;
        };
        match kind {
            // R42: a start card's answer counts in the waits; the starts are the Items started.
            Decided::Start => {}
            Decided::Plan => decided.plans += 1,
            Decided::Qa => decided.qa += 1,
            Decided::Merge => decided.merges += 1,
        }
        let wait = at.epoch_millis().saturating_sub(asked_at.epoch_millis());
        waits.push(u64::try_from(wait).unwrap_or_default() / 1000);
    }
    waits.sort_unstable();
    let middle = waits.len() / 2;
    decided.median_wait_secs = match (waits.get(middle.wrapping_sub(1)), waits.get(middle)) {
        (Some(low), Some(high)) if waits.len() % 2 == 0 => Some(low.midpoint(*high)),
        (_, middle) => middle.copied(),
    };
    decided
}

/// What kind of decision the answer `doc` to `question` is for batch `batch` (its Items `own`),
/// read from the doc and the id first, as the cards go once their Items ended: the batch's
/// start card `<batch>-<k>` (not its rate card) or an Item's `<item>-start-<k>`, a `planAnswer`
/// to `<item>-plan-<k>`, a MERGE? card `merge-<item>-<head12>`; a QA plan only while the state
/// still holds it (its id is an Item's plain `<item>-<k>`).
fn decided_kind(
    state: &HudState,
    doc: &InboxDoc,
    question: &QuestionId,
    batch: &BatchId,
    own: &BTreeSet<&ItemId>,
) -> Option<Decided> {
    let id = question.as_str();
    let numbered = |rest: &str| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    let of_own = |lead: &str| {
        own.iter().any(|item| {
            id.strip_prefix(item.as_str())
                .and_then(|rest| rest.strip_prefix(lead))
                .is_some_and(numbered)
        })
    };
    if matches!(doc, InboxDoc::PlanAnswer { .. }) {
        return of_own("-plan-").then_some(Decided::Plan);
    }
    let batch_card = id
        .strip_prefix(batch.as_str())
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(numbered);
    if batch_card || of_own("-start-") {
        return Some(Decided::Start);
    }
    if own
        .iter()
        .any(|item| id.starts_with(&format!("merge-{}-", item.as_str())))
    {
        return Some(Decided::Merge);
    }
    match state.questions.get(question) {
        Some(Question::Qa {
            item: Some(item), ..
        }) if own.contains(item) => Some(Decided::Qa),
        _ => None,
    }
}

/// Each worktree a batch's Items left behind (`each`), by its folder: each Worker or Agent of
/// theirs the session logs' record names whose clean up did not land (`cleanedAt` none: never
/// sent, as a left-blocked Item's, a guarded one's, or one kept or failed), and each worktree a
/// clean-up line names whose newest line is the card's Keep or a clean up that could not run.
/// Its folder is the clean-up card's when the state still holds the card, else its name.
fn left_behind(state: &HudState, each: &[(&ItemId, &Item, Option<ReportOutcome>)]) -> Vec<String> {
    let mut left = Vec::new();
    for (id, item, _) in each {
        let mut names: Vec<WorkerName> = state
            .session_logs
            .iter()
            .filter(|record| record.item == **id && record.cleaned_at.is_none())
            .filter_map(|record| WorkerName::new(record.name.as_str()))
            .collect();
        for line in item.history.values() {
            if let Some(name) = clean_up::left_in(line)
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        names.dedup();
        for name in names {
            let last = item
                .history
                .values()
                .rev()
                .find(|line| clean_up::is_clean_up_line_of(line, &name));
            if last.is_some_and(|line| *line == clean_up::cleaned_up(&name)) {
                continue;
            }
            let folder = state
                .questions
                .iter()
                .filter(|(qid, question)| {
                    question.item() == Some(*id) && clean_up::is_clean_up(qid, question)
                })
                .filter_map(|(_, question)| match question {
                    Question::Choice {
                        clean_up: Some(facts),
                        ..
                    } if facts.worker == name.as_str() && !facts.worktree.is_empty() => {
                        Some(facts.worktree.clone())
                    }
                    _ => None,
                })
                .next_back()
                .unwrap_or_else(|| name.as_str().to_owned());
            if !left.contains(&folder) {
                left.push(folder);
            }
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::{
        BatchReport, LEFT_BLOCKED_LINE, ReportOutcome, UsageMarks, UsagePeak, ends_by_itself,
        reports,
    };
    use crate::domain::by_hand::HandStep;
    use crate::domain::examples::item_id;
    use crate::domain::{BatchId, HudState, InboxDoc, InboxId, Source};

    const BEGAN: u64 = 1_793_179_800_000;

    /// A done list batch `b1` begun at [`BEGAN`], done an hour on, with `items` (`id` → item).
    fn done_state(items: &Value, extra: &Value) -> HudState {
        let mut batch: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/batch.json")).unwrap();
        batch["source"] = json!({"type": "list", "refs": ["acme/demo#1", "acme/demo#2"]});
        batch["state"] = json!("done");
        batch["beganAt"] = json!(BEGAN);
        batch["doneAt"] = json!("2026-10-28T11:30:00.000Z");
        let mut state = json!({
            "workspace": {"batches": {"b1": batch}},
            "items": items,
            "questions": {},
        });
        for (key, value) in extra.as_object().unwrap() {
            state[key] = value.clone();
        }
        serde_json::from_value(state).unwrap()
    }

    fn item(n: u32, class: &str, extra: &Value) -> Value {
        let mut item = json!({
            "n": n, "repo": "acme/demo", "title": format!("Issue {n}"), "source": "board",
            "class": class, "batch": "b1", "worker": null, "pr": null, "history": {}
        });
        for (key, value) in extra.as_object().unwrap() {
            item[key] = value.clone();
        }
        item
    }

    fn report_of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> BatchReport {
        reports(state, inbox)
            .remove(&BatchId::new("b1").unwrap())
            .unwrap()
    }

    fn answer(question: &str, asked: &str, at: &str, note: Option<&str>) -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "answer", "question": question, "questionAskedAt": asked, "answer": "Start",
            "attachments": [], "at": at, "doneAt": at, "note": note
        }))
        .unwrap()
    }

    fn plan_answer(question: &str, asked: &str, at: &str) -> InboxDoc {
        serde_json::from_value(json!({
            "kind": "planAnswer", "question": question, "questionAskedAt": asked,
            "verdict": "approve", "text": null, "picks": [], "at": at, "doneAt": at, "note": null
        }))
        .unwrap()
    }

    /// A clean up the write guard held ("would clean up") is not in flight: nothing will land.
    #[test]
    fn a_guarded_clean_up_is_not_in_flight() {
        let mut state = done_state(
            &json!({"acme-demo-1": item(1, "skipped", &json!({"step": "cleanUp",
                "history": {"1793180000000": "owner skip from HUD", "1793180000001": "would clean up gh-1"}}))}),
            &json!({}),
        );
        let id = item_id("acme-demo-1");
        let item = state.items[&id].clone();
        assert!(super::settled(&state, &BTreeMap::new(), &id, &item));
        let sent = state.items.get_mut(&id).unwrap();
        sent.history.clear();
        let item = state.items[&id].clone();
        assert!(!super::settled(&state, &BTreeMap::new(), &id, &item));
    }

    #[test]
    fn a_list_and_an_epic_end_by_themselves_a_growing_source_does_not() {
        let source = |wire: Value| serde_json::from_value::<Source>(wire).unwrap();
        assert!(ends_by_itself(&source(json!({"type": "list", "refs": []}))));
        assert!(ends_by_itself(&source(
            json!({"type": "epic", "ref": "acme/demo#1"})
        )));
        assert!(!ends_by_itself(&source(
            json!({"type": "iteration", "project": "acme/6"})
        )));
        assert!(!ends_by_itself(&source(
            json!({"type": "label", "repo": "acme/demo"})
        )));
        assert!(!ends_by_itself(&source(
            json!({"type": "view", "project": "acme/6", "view": 2})
        )));
    }

    /// Board 6.3's "You" line: each answer Jarvis took with no note to the batch's start card and
    /// its Items' plan, QA and MERGE? cards, and the median of their waits; a noted answer (a
    /// superseded one) is no decision.
    #[test]
    fn the_report_counts_decisions_and_waits() {
        let merged =
            json!({"pr": {"number": 120, "review": null, "gates": ["ok", "ok", "ok", "na"]}});
        let state = done_state(
            &json!({"acme-demo-1": item(1, "done", &merged), "acme-demo-2": item(2, "skipped", &json!({}))}),
            // The answered start card went once its Items ended (gate.rs): the ids name the cards.
            &json!({
                "sessionLogs": [
                    {"item": "acme-demo-1", "repo": "acme/demo", "name": "gh-1", "sessions": ["s1", "s2"], "cleanedAt": 1_793_180_000_000_u64},
                    {"item": "acme-demo-1", "repo": "acme/demo", "name": "gh-1-plan", "sessions": ["s3"], "cleanedAt": 1_793_180_000_000_u64},
                ],
            }),
        );
        let inbox: BTreeMap<InboxId, InboxDoc> = [
            // The start card, answered after 2 min.
            (
                "1-a",
                answer(
                    "b1-1",
                    "2026-10-28T08:00:00.000Z",
                    "2026-10-28T08:02:00.000Z",
                    None,
                ),
            ),
            // A MERGE? card the merge deleted, answered after 10 min.
            (
                "2-a",
                answer(
                    "merge-acme-demo-1-313131313131",
                    "2026-10-28T09:00:00.000Z",
                    "2026-10-28T09:10:00.000Z",
                    None,
                ),
            ),
            // A plan card of #1, answered after 6 min.
            (
                "2-b",
                plan_answer(
                    "acme-demo-1-plan-1",
                    "2026-10-28T08:10:00.000Z",
                    "2026-10-28T08:16:00.000Z",
                ),
            ),
            // The batch's rate card: no decision of the report's four.
            (
                "2-c",
                answer(
                    "b1-rate-1",
                    "2026-10-28T08:00:00.000Z",
                    "2026-10-28T08:01:00.000Z",
                    None,
                ),
            ),
            // A superseded answer: no decision.
            (
                "3-a",
                answer(
                    "b1-1",
                    "2026-10-28T08:00:00.000Z",
                    "2026-10-28T08:30:00.000Z",
                    Some("superseded"),
                ),
            ),
            // Another batch's card: not this one's.
            (
                "4-a",
                answer(
                    "merge-acme-demo-9-313131313131",
                    "2026-10-28T09:00:00.000Z",
                    "2026-10-28T09:01:00.000Z",
                    None,
                ),
            ),
        ]
        .into_iter()
        .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
        .collect();
        let report = report_of(&state, &inbox);
        assert_eq!(report.took_secs, 2 * 3600);
        // R42: the starts are the Items that started (#1 had sessions; #2 never started).
        assert_eq!((report.decisions.starts, report.decisions.merges), (1, 1));
        assert_eq!((report.decisions.plans, report.decisions.qa), (1, 0));
        // The median of 120 s, 360 s and 600 s.
        assert_eq!(report.decisions.median_wait_secs, Some(360));
        assert_eq!(report.sessions, 3);
        assert_eq!((report.merged, report.skipped, report.blocked), (1, 1, 0));
        assert_eq!(report.items[0].pr.as_ref().map(|pr| pr.number), Some(120));
        assert_eq!(report.items[1].outcome, ReportOutcome::Skipped);
        assert_eq!(report.left_behind, Vec::<String>::new());
    }

    /// Issue #107: each row names the cell its Item's Worker last ran on, marked when it is above
    /// the repository's ceiling; an Item that never started names none.
    #[test]
    fn each_row_names_the_cell_its_worker_ran_on_and_marks_one_above_the_ceiling() {
        let ran =
            |cell: &str| json!({"route": {"rated": "c2/medium", "current": cell, "ranOn": cell}});
        let state = done_state(
            &json!({
                "acme-demo-1": item(1, "done", &ran("c3/high")),
                "acme-demo-2": item(2, "done", &ran("c2/medium")),
                "acme-demo-3": item(3, "skipped", &json!({})),
            }),
            &json!({
                "sessionLogs": [
                    {"item": "acme-demo-1", "repo": "acme/demo", "name": "gh-1", "sessions": ["s1"], "cleanedAt": 1_793_180_000_000_u64},
                    {"item": "acme-demo-2", "repo": "acme/demo", "name": "gh-2", "sessions": ["s2"], "cleanedAt": 1_793_180_000_000_u64},
                ],
            }),
        );
        let inbox: BTreeMap<InboxId, InboxDoc> = [(
            InboxId::new("1793534400901-settings-c").unwrap(),
            serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
                "workerFloor": "c1/medium", "workerCeiling": "c3/medium",
                "at": "2026-11-01T12:30:00.000Z", "doneAt": "2026-11-01T12:30:00.000Z", "note": null}))
            .unwrap(),
        )]
        .into_iter()
        .collect();

        let report = report_of(&state, &inbox);

        let cells: Vec<_> = report
            .items
            .iter()
            .map(|row| (row.ran_on.map(|tier| tier.to_string()), row.above_limit))
            .collect();
        assert_eq!(
            cells,
            [
                (Some("c3/high".to_owned()), true),
                (Some("c2/medium".to_owned()), false),
                (None, false),
            ]
        );
        assert_eq!(report.above_limit, 1);
    }

    /// "Left behind": a worktree the clean-up card's Keep kept, by the card's folder; one cleaned
    /// up after a Keep (a later Remove) is not.
    #[test]
    fn left_behind_names_a_kept_worktree() {
        let kept = json!({"history": {"1793180000000": "owner skip from HUD", "1793180001000": "kept the worktree of gh-2"}});
        let removed = json!({"history": {"1793180000000": "kept the worktree of gh-1", "1793180002000": "cleaned up gh-1"}});
        let state = done_state(
            &json!({"acme-demo-1": item(1, "done", &removed), "acme-demo-2": item(2, "skipped", &kept)}),
            &json!({"questions": {"clean-up-acme-demo-2": {
                "kind": "choice", "item": "acme-demo-2", "question": "Keep or remove?",
                "recommended": "Keep", "evidence": "", "options": ["Keep", "Remove"], "draft": null,
                "cleanUp": {"worker": "gh-2", "worktree": "~/worktrees/gh-2", "files": [], "more": 0, "commits": 1},
                "askedAt": "2026-10-28T09:00:00.000Z"
            }}}),
        );
        assert_eq!(
            report_of(&state, &BTreeMap::new()).left_behind,
            ["~/worktrees/gh-2"]
        );
    }

    /// R41: an Item whose issue someone else closed, with no PR, is `closed`, not merged.
    #[test]
    fn an_item_closed_with_no_pr_is_closed_not_merged() {
        let state = done_state(
            &json!({"acme-demo-1": item(1, "done", &json!({}))}),
            &json!({}),
        );
        let report = report_of(&state, &BTreeMap::new());
        assert_eq!((report.merged, report.closed), (0, 1));
        assert_eq!(report.items[0].outcome, ReportOutcome::Closed);
        assert_eq!(report.items[0].pr, None);
    }

    /// Issue #90: an Item done without a PR is `noPr`, not closed: its row gives why it needed
    /// no code and lists each write its Worker reported.
    #[test]
    fn an_item_done_without_a_pr_lists_its_writes() {
        let no_code = json!({"noCode": {
            "why": "the epic asked only for its sub-issues.",
            "writes": ["https://github.com/acme/demo/issues/41", "https://github.com/acme/demo/issues/42"],
            "ticked": ["File the sub-issues"]
        }});
        let state = done_state(
            &json!({"acme-demo-1": item(1, "done", &no_code)}),
            &json!({}),
        );
        let report = report_of(&state, &BTreeMap::new());
        assert_eq!((report.closed, report.no_pr), (0, 1));
        let row = &report.items[0];
        assert_eq!(row.outcome, ReportOutcome::NoPr);
        assert_eq!(
            row.reason.as_deref(),
            Some("the epic asked only for its sub-issues.")
        );
        assert_eq!(
            row.writes,
            [
                "https://github.com/acme/demo/issues/41",
                "https://github.com/acme/demo/issues/42"
            ]
        );
        assert_eq!(serde_json::to_value(row.outcome).unwrap(), "noPr");
    }

    /// I2: a left-blocked Item's Worker worktree was never cleaned up: it is left behind, by the
    /// session logs' record (no `cleanedAt`).
    #[test]
    fn a_left_blocked_items_worktree_is_left_behind() {
        let blocked = json!({"leftBlocked": true, "next": "stuck"});
        let state = done_state(
            &json!({"acme-demo-1": item(1, "blocked", &blocked)}),
            &json!({"sessionLogs": [
                {"item": "acme-demo-1", "repo": "acme/demo", "name": "gh-1", "sessions": ["s1"]}
            ]}),
        );
        assert_eq!(report_of(&state, &BTreeMap::new()).left_behind, ["gh-1"]);
    }

    /// Board 6.3's usage: the five-hour window's peak and how far the week rose while it ran.
    #[test]
    fn usage_marks_keep_the_peak_and_the_weeks_rise() {
        let reading = |five: u8, week: u8| {
            serde_json::from_value(json!({
                "model": "Opus", "modelId": "claude-opus", "effort": null,
                "fiveHour": {"usedPercentage": five, "resetsAt": "2026-10-28T12:00:00.000Z"},
                "sevenDay": {"usedPercentage": week, "resetsAt": "2026-11-01T12:00:00.000Z"},
                "at": "2026-10-28T09:00:00.000Z"
            }))
            .unwrap()
        };
        let marks = UsageMarks::default()
            .read(&reading(40, 22))
            .read(&reading(71, 30))
            .read(&reading(12, 40));
        assert_eq!(
            marks.peak(),
            Some(UsagePeak {
                five_hour: Some(71),
                week_rise: Some(18)
            })
        );
        assert_eq!(UsageMarks::default().peak(), None);
    }

    #[test]
    fn a_left_blocked_item_reads_as_blocked_with_its_reason() {
        let blocked = json!({"leftBlocked": true, "next": "the migration conflicts with #29",
            "history": {"1793180000000": LEFT_BLOCKED_LINE}});
        let state = done_state(
            &json!({"acme-demo-1": item(1, "blocked", &blocked)}),
            &json!({}),
        );
        let report = report_of(&state, &BTreeMap::new());
        assert_eq!(report.blocked, 1);
        assert_eq!(
            report.items[0].reason.as_deref(),
            Some("the migration conflicts with #29")
        );
        assert!(state.items[&item_id("acme-demo-1")].left_blocked);
    }

    // Issue #154: the report's "Done by hand" section. The batch ran from 09:30 to 11:30.

    fn hand_inbox(docs: &[Value]) -> BTreeMap<InboxId, InboxDoc> {
        docs.iter()
            .enumerate()
            .map(|(k, wire)| {
                (
                    InboxId::new(format!("d{k}")).unwrap(),
                    serde_json::from_value(wire.clone()).unwrap(),
                )
            })
            .collect()
    }

    fn hand_message(item: &str, text: &str, at: &str) -> Value {
        json!({"kind": "message", "item": item, "text": text, "attachments": [],
            "at": at, "doneAt": null, "note": null})
    }

    fn hand_command(kind: &str, item: &str, at: &str) -> Value {
        json!({"kind": "command", "type": kind, "item": item, "at": at, "doneAt": at,
            "note": null})
    }

    fn hand_answer(question: &str, asked: &str, answer: &str, clarify: bool) -> Value {
        json!({"kind": "answer", "question": question, "questionAskedAt": asked,
            "answer": answer, "clarify": clarify, "attachments": [],
            "at": "2026-10-28T10:40:00.000Z", "doneAt": null, "note": null})
    }

    fn steps_of(state: &HudState, docs: &[Value]) -> Vec<(HandStep, String, String)> {
        report_of(state, &hand_inbox(docs))
            .by_hand
            .into_iter()
            .map(|step| {
                (
                    step.step,
                    step.item.to_string(),
                    step.at.as_str().to_owned(),
                )
            })
            .collect()
    }

    /// A message to the agent, a Retry and a Skip of the user are steps done by hand, oldest
    /// first, each with its Item and the time the HUD wrote it.
    #[test]
    fn a_message_a_retry_and_a_skip_are_steps_done_by_hand() {
        let state = done_state(
            &json!({"acme-demo-1": item(1, "skipped", &json!({}))}),
            &json!({}),
        );
        let docs = [
            hand_command("skip", "acme-demo-1", "2026-10-28T10:20:00.000Z"),
            hand_message("acme-demo-1", "continue", "2026-10-28T10:05:00.000Z"),
            hand_command("retry", "acme-demo-1", "2026-10-28T10:01:00.000Z"),
        ];
        let at = |time: &str| format!("2026-10-28T{time}:00.000Z");
        assert_eq!(
            steps_of(&state, &docs),
            [
                (HandStep::Retry, "acme-demo-1".to_owned(), at("10:01")),
                (HandStep::Message, "acme-demo-1".to_owned(), at("10:05")),
                (HandStep::Skip, "acme-demo-1".to_owned(), at("10:20")),
            ]
        );
        let report = report_of(&state, &hand_inbox(&docs));
        assert!(
            report.by_hand[1].what.contains("continue"),
            "{:?}",
            report.by_hand[1]
        );
    }

    /// Only the batch's own Items, and only while it ran: a doc before its start, after its end,
    /// to another batch's Item, or that is no hand step (a pause, a plan command) is no row.
    #[test]
    fn a_step_of_another_item_or_time_is_no_row() {
        let state = done_state(
            &json!({"acme-demo-1": item(1, "skipped", &json!({}))}),
            &json!({}),
        );
        let docs = [
            hand_message("acme-demo-9", "hello", "2026-10-28T10:05:00.000Z"),
            hand_message("acme-demo-1", "early", "2026-10-28T08:00:00.000Z"),
            hand_message("acme-demo-1", "late", "2026-10-28T12:00:00.000Z"),
            hand_command("readPr", "acme-demo-1", "2026-10-28T10:05:00.000Z"),
            hand_command("stopAgent", "acme-demo-1", "2026-10-28T10:06:00.000Z"),
        ];
        assert_eq!(steps_of(&state, &docs), []);
    }

    /// An answer in the user's own words to a Worker's `choice` that is none of its options is a
    /// step by hand; an option (in any case), a clarify, a Worker's `text` Question (free text is
    /// its way) and a card of Jarvis's own are not.
    #[test]
    fn a_free_answer_to_a_workers_choice_is_a_step_done_by_hand() {
        let choice = |evidence: &str| {
            json!({"kind": "choice", "item": "acme-demo-1", "question": "Keep the footer?",
                "evidence": evidence, "options": ["Yes", "No"], "draft": null,
                "askedAt": "2026-10-28T10:00:00.000Z"})
        };
        let state = done_state(
            &json!({"acme-demo-1": item(1, "skipped", &json!({}))}),
            &json!({"questions": {
                "acme-demo-1-q1": choice("asked by worker gh-1"),
                "acme-demo-1-q2": json!({"kind": "text", "item": "acme-demo-1",
                    "question": "Which name?", "evidence": "asked by worker gh-1",
                    "options": [], "draft": null, "askedAt": "2026-10-28T10:00:00.000Z"}),
                "end-acme-demo-1-1": choice("Leave it blocked counts it as ended."),
            }}),
        );
        let asked = "2026-10-28T10:00:00.000Z";
        let docs = [
            hand_answer("acme-demo-1-q1", asked, "Rewrite it without utils", false),
            hand_answer("acme-demo-1-q1", asked, " yes ", false),
            hand_answer("acme-demo-1-q1", asked, "Hmm, not sure", true),
            hand_answer("acme-demo-1-q2", asked, "runs.csv", false),
            hand_answer("end-acme-demo-1-1", asked, "Something else", false),
        ];
        let report = report_of(&state, &hand_inbox(&docs));
        assert_eq!(report.by_hand.len(), 1, "{:?}", report.by_hand);
        assert_eq!(report.by_hand[0].step, HandStep::Answer);
        assert!(
            report.by_hand[0].what.contains("Rewrite it without utils"),
            "{:?}",
            report.by_hand[0]
        );
    }

    fn pr_item(extra: &Value) -> Value {
        let mut pr = json!({"number": 120, "review": null, "gates": ["ok", "ok", "ok", "na"]});
        for (key, value) in extra.as_object().unwrap() {
            pr[key] = value.clone();
        }
        item(
            1,
            "done",
            &json!({"pr": pr, "history": {
                "1793180100000": "PR #120 opened: https://github.com/acme/demo/pull/120",
                "1793180200000": "pushed worktree-gh-1 at aaaaaaaaaaaa",
            }}),
        )
    }

    /// A head the reads found that no push of Jarvis made (no `pushed … at <head12>` line, no
    /// fix round's head) is a commit of someone else on its own PR.
    #[test]
    fn a_head_jarvis_did_not_push_is_a_commit_by_someone_else() {
        let seen = |head: &str, at: &str| json!({"head": head, "at": at});
        let state = done_state(
            &json!({"acme-demo-1": pr_item(&json!({
                "headsSeen": [
                    seen("aaaaaaaaaaaa", "2026-10-28T09:50:00.000Z"),
                    seen("cccccccccccc", "2026-10-28T10:10:00.000Z"),
                    seen("bbbbbbbbbbbb", "2026-10-28T10:30:00.000Z"),
                ],
                "rounds": [{"n": 1, "cause": "review", "by": null,
                    "head": "cccccccccccc0000000000000000000000000000",
                    "at": "2026-10-28T10:05:00.000Z"}],
            }))}),
            &json!({}),
        );
        let report = report_of(&state, &BTreeMap::new());
        assert_eq!(report.by_hand.len(), 1, "{:?}", report.by_hand);
        let step = &report.by_hand[0];
        assert_eq!(step.step, HandStep::Commit);
        assert_eq!(step.at.as_str(), "2026-10-28T10:30:00.000Z");
        assert!(step.what.contains("bbbbbbbbbbbb"), "{step:?}");
        assert!(step.what.contains("#120"), "{step:?}");
    }

    /// A PR a Worker of Jarvis did not open is not a "Jarvis PR": its heads and its merge are no
    /// step by hand.
    #[test]
    fn another_persons_pr_is_no_step_by_hand() {
        let mut item = pr_item(&json!({
            "headsSeen": [{"head": "bbbbbbbbbbbb", "at": "2026-10-28T10:30:00.000Z"}],
            "mergedByHandAt": "2026-10-28T11:00:00.000Z",
        }));
        item["history"] = json!({"1793180200000": "found PR #120 open"});
        let state = done_state(&json!({"acme-demo-1": item}), &json!({}));
        assert_eq!(steps_of(&state, &[]), []);
    }

    /// A merge a read found that Jarvis sent none of is a merge of someone else.
    #[test]
    fn a_merge_jarvis_did_not_send_is_a_merge_by_someone_else() {
        let state = done_state(
            &json!({"acme-demo-1": pr_item(&json!({"mergedByHandAt": "2026-10-28T11:00:00.000Z"}))}),
            &json!({}),
        );
        let report = report_of(&state, &BTreeMap::new());
        assert_eq!(report.by_hand.len(), 1, "{:?}", report.by_hand);
        assert_eq!(report.by_hand[0].step, HandStep::Merge);
        assert!(report.by_hand[0].what.contains("#120"));
        assert_eq!(report.by_hand[0].at.as_str(), "2026-10-28T11:00:00.000Z");
    }
}
