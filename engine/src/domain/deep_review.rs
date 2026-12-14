//! The deep review (the Review desk, Task 17a; design §5.7): a review of a review item the user
//! starts on demand, never by itself. It is a work order on the item, not a flow step.
//!
//! - [`take`] is the `deepReview` command: on a review item Start opened (or one whose draft a
//!   push made [`stale`]: "Deep review again"), with no deep review running, it stores
//!   `RequestedReview.deep` as running at the head and sends one [`Work::DeepReview`]. The
//!   reviewers are decided here, once ([`reviewers`]): the repository's Feature flow's step 9,
//!   never a PR bot, and on a head that [`runs_code`] false only the Claude reviewer. The work
//!   layer runs exactly what the order names. Under the write guard it is a [`WOULD_RUN`] line.
//! - [`landed`] takes what the run came to: its findings become the draft ([`draft_of`]) with
//!   its proposal ([`proposed`]) and the checks' line, never a fix round, a Worker or a push;
//!   the draft waits for the user's press on the Review card, Automatic or not.
//! - The draft's send (Task 17c) is the Review card's, at the commit the deep review read
//!   (`review_write::at_read`: a stale draft's Comment or Request changes still goes there, an
//!   Approve only at the head). The run reads which lines each file of the diff adds
//!   ([`diff_lines`], kept engine-only on `DeepReview`), and at the send [`fit_threads`] moves
//!   each other thread into the summary: GitHub refuses a whole review over one thread outside
//!   its diff (Task 2, measured), and a context line's place in GitHub's hunks is not measured.
//!   Lines not read admit no thread.
//! - Its worktree (`gh-<n>-deep`, [`worktree`]) is in the record (`log_purge`) in the commit
//!   that sends the work, and the item's end cleans it up (`clean_up::others_of`). While the
//!   deep review runs, the end leaves it out: the worktree may not exist yet, and a clean up
//!   that ran before the run made it would leave it behind. The run's outcome on an ended item
//!   sends that clean up instead.
//! - A deep review whose outcome will never come fails, so a later press runs and the clean up
//!   takes its worktree again: one whose held work a hold dropped because its item ended
//!   ([`not_run`]), and one an engine restart cut off ([`lost`], once at the engine's start).
//!   A running deep review or its draft or failure at the head keeps the row out of the fast
//!   lane (`fast_lane`): the user asked for a closer look.
//! - QA on its worktree (Task 17d, [`qa`]): the `deepReviewQa` command on a ready draft at the
//!   head serves the head, asks the QA author and runs the automated QA there; the verdicts land
//!   in the draft's QA, with no QA card. A head that may run no code is refused
//!   ([`qa_refusal`]).

pub mod qa;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::clean_up::{self, ended};
use super::flow;
use super::review::{Finding, ReviewSetup, ReviewerSpec, Severity};
use super::review_items::{DeepReview, DeepState, DraftChecks, DraftThread, ReviewDraft};
use super::review_start::opened;
use super::review_write::{DiffSide, ReviewEvent, ReviewThread};
use super::rules::Work;
use super::worker::{WorkerName, sha12};
use super::{FlowId, HudState, InboxDoc, InboxId, Item, ItemId, Timestamp};

/// Why a press on an Item that is no review item Start opened is noted.
pub(crate) const NOT_ON_THE_DESK: &str = super::fast_lane::NOT_ON_THE_DESK;

/// Why a press on a taken-over PR is noted (Task 18a): its Worker changes the bot's branch, so
/// a review or a QA of the bot's head would judge a change that is not the one going in.
pub(crate) const TAKEN_OVER: &str = "the PR is taken over: its Worker works on it";

/// Why a press while one runs is noted: a second run would share its worktree.
pub(crate) const RUNS_ALREADY: &str = "a deep review of this PR runs already";

/// Why a press while the deep review's QA waits or runs is noted: a new run would reset the
/// worktree under the QA server and drop the QA.
pub(crate) const QA_RUNS: &str = "QA runs on this deep review: wait for it to end";

/// Why a press before the repository is cloned and set up is noted.
pub(crate) const NOT_CONNECTED: &str = "its repository is not set up yet";

/// Why a press is noted when no reviewer of step 9 may run on the head.
pub(crate) const NO_REVIEWER: &str =
    "the Feature flow's step 9 has no reviewer that may run on this head";

/// The line of a press under the write guard.
pub(crate) const WOULD_RUN: &str = "would run a deep review";

/// The draft's summary line of a head in a fork: what did not run on it.
pub(crate) const FORK_LINE: &str = "Head in a fork: no install, no checks, no QA ran.";

/// The draft's summary line of a head whose fork state was not read: it ran no code either.
pub(crate) const UNREAD_FORK_LINE: &str =
    "Head's fork state not read: no install, no checks, no QA ran.";

/// The lead of the line of a deep review that failed.
pub(crate) const FAILED: &str = "deep review failed: ";

/// The line of a deep review whose engine restarted while it ran: its outcome died with it.
pub(crate) const RESTARTED: &str = "deep review failed: the engine restarted";

/// The line of a held deep review dropped because its item ended before it ran.
pub(crate) const NOT_RUN_ENDED: &str = "deep review failed: the PR ended before it ran";

/// The line of a deep review whose outcome came after its item ended.
pub(crate) const ENDED_FIRST: &str = "deep review ended after the PR ended: nothing drafted";

/// What the checks of a deep review came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepChecks {
    /// The head is in a fork: no install and no check ran.
    HeadInFork,
    /// The install and every check passed.
    Passed,
    /// The install or a check failed: why.
    Failed(String),
}

/// What a deep review's run found ([`Work::DeepReview`]'s outcome).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepRun {
    /// The reviewers' findings, merged.
    pub findings: Vec<Finding>,
    /// The checks' result.
    pub checks: DeepChecks,
    /// The lines of the PR's diff a thread may name; none when the diff's read failed.
    pub lines: Option<DiffLines>,
    /// The machine it ran on, where its worktree is.
    pub machine: Option<super::HostName>,
    /// How many reviewers ran: each of the order's, as one that did not run fails the run.
    pub reviewers: u32,
}

/// The lines of each file of a PR's diff that a review thread may name: the lines it adds, as
/// inclusive ranges by path. GitHub refuses a whole review when one thread names a line outside
/// its diff (Task 2, measured), so only a line in one of these ranges is sent as a thread
/// ([`fit_threads`]).
///
/// GitHub would take a context line too, but a context line is where its hunk edge may fall
/// elsewhere than git's here (another algorithm, another slider, another merge of hunks), and
/// that parity was never measured. An added line is in GitHub's diff whatever its edges. The
/// trade-off: a finding on a context line loses its inline place and goes into the summary as
/// `path:line: text`, but it can never fail the send.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DiffLines(BTreeMap<String, Vec<(u32, u32)>>);

impl DiffLines {
    /// Whether a thread at `line` of `path` lies in the diff.
    #[must_use]
    pub fn holds(&self, path: &str, line: u32) -> bool {
        self.0.get(path).is_some_and(|ranges| {
            ranges
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&line))
        })
    }
}

/// The [`DiffLines`] of `diff`, a `git diff` with `a/` and `b/` prefixes. Each hunk's body is
/// counted off its header, so an added line that reads like a file header (`+++ b/x`) is never
/// taken for one. A path git quotes (a tab, a quote, a newline in it) is left out, and a cut
/// header names nothing: either leaves its threads to the summary, never a wrong line.
#[must_use]
pub fn diff_lines(diff: &str) -> DiffLines {
    let mut lines: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    let mut path: Option<String> = None;
    let (mut old_left, mut new_left) = (0_u32, 0_u32);
    let mut at = 0_u32;
    for line in diff.lines() {
        if old_left > 0 || new_left > 0 {
            match line.as_bytes().first() {
                Some(b'+') => {
                    new_left = new_left.saturating_sub(1);
                    if let Some(path) = &path {
                        add(lines.entry(path.clone()).or_default(), at);
                    }
                    at = at.saturating_add(1);
                }
                Some(b'-') => old_left = old_left.saturating_sub(1),
                Some(b'\\') => {}
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                    at = at.saturating_add(1);
                }
            }
            continue;
        }
        if line.starts_with("diff --git ") {
            path = None;
        } else if let Some(new) = line.strip_prefix("+++ ") {
            // Git ends the line with a tab when the path holds a space.
            let new = new.strip_suffix('\t').unwrap_or(new);
            path = new.strip_prefix("b/").map(str::to_owned);
        } else if let Some((old, new)) = hunk_counts(line) {
            (old_left, new_left) = (old.1, new.1);
            at = new.0;
        }
    }
    DiffLines(lines)
}

/// `line` added to `ranges`, read in ascending order: it extends the last range when it follows
/// it.
fn add(ranges: &mut Vec<(u32, u32)>, line: u32) {
    match ranges.last_mut() {
        Some((_, to)) if to.checked_add(1) == Some(line) => *to = line,
        _ => ranges.push((line, line)),
    }
}

/// The old and new `(start, count)` of the hunk header `line` (`@@ -a,b +c,d @@`, a count
/// left out being 1); none for any other line or a header cut before its closing `@@`.
fn hunk_counts(line: &str) -> Option<((u32, u32), (u32, u32))> {
    let (ranges, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |text: &str| -> Option<(u32, u32)> {
        match text.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((text.parse().ok()?, 1)),
        }
    };
    Some((range(old)?, range(new)?))
}

/// A review's text `body` and `threads` as GitHub takes them: each thread whose line is not in
/// `lines` goes into the text as a line `<path>:<line>: <its text>`, after a blank line, and
/// the others stay threads. With no `lines` read every thread goes into the text: one thread
/// outside the diff makes GitHub refuse the whole review and post nothing.
#[must_use]
pub(crate) fn fit_threads(
    body: &str,
    threads: &[ReviewThread],
    lines: Option<&DiffLines>,
) -> (String, Vec<ReviewThread>) {
    let (kept, moved): (Vec<&ReviewThread>, Vec<&ReviewThread>) = threads
        .iter()
        .partition(|thread| lines.is_some_and(|lines| lines.holds(&thread.path, thread.line)));
    let mut body = body.to_owned();
    if !moved.is_empty() {
        let moved: Vec<String> = moved
            .iter()
            .map(|thread| format!("{}:{}: {}", thread.path, thread.line, thread.body))
            .collect();
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(&moved.join("\n"));
    }
    (body, kept.into_iter().cloned().collect())
}

/// The worktree of `item`'s deep review: `gh-<n>-deep`. Its branch is `worktree-gh-<n>-deep`,
/// which the clean up derives from the name.
#[must_use]
pub(crate) fn worktree(item: &Item) -> Option<WorkerName> {
    WorkerName::new(format!("{}-deep", WorkerName::of_item_as(item, None)?))
}

/// Whether review item `item`'s head may run code (an install, the checks, QA, a command
/// reviewer): only a head the read found in the repository itself. A fork's code, or code whose
/// fork state was not read, comes from an author Jarvis does not know, and the session lock
/// stops GitHub writes only, not other effects on the machine.
#[must_use]
pub(crate) fn runs_code(item: &Item) -> bool {
    item.requested_review
        .as_ref()
        .is_some_and(|review| review.head_in_fork == Some(false))
}

/// Whether review item `item` holds a deep review's draft of an older head than the PR's now.
/// Derived on each read, never stored.
#[must_use]
pub(crate) fn stale(item: &Item) -> bool {
    item.requested_review.as_ref().is_some_and(|review| {
        review
            .deep
            .as_ref()
            .is_some_and(|deep| deep.draft.is_some() && deep.head != review.head)
    })
}

/// Whether `item`'s deep review runs now.
#[must_use]
pub(crate) fn runs(item: &Item) -> bool {
    running(item).is_some()
}

/// The review items and heads whose deep review the run may still pay a call for: each running
/// at its head on an item that has not ended. The executor reads it before each paid call, so a
/// press whose item ended, or whose deep review already failed, calls no model.
#[must_use]
pub(crate) fn wanted(state: &HudState) -> BTreeSet<(ItemId, String)> {
    state
        .items
        .iter()
        .filter(|(_, item)| !ended(item))
        .filter_map(|(id, item)| running(item).map(|deep| (id.clone(), deep.head.clone())))
        .collect()
}

/// Whether `item`'s deep review of `head` runs now.
#[must_use]
pub(crate) fn runs_at(item: &Item, head: &str) -> bool {
    running(item).is_some_and(|deep| deep.head == head)
}

fn running(item: &Item) -> Option<&DeepReview> {
    item.requested_review
        .as_ref()
        .and_then(|review| review.deep.as_ref())
        .filter(|deep| deep.state == DeepState::Running)
}

/// `state` with the deep review of the held `work` failed, with its line, when that run still
/// waits on its item: the hold dropped it because the item ended, and a deep review left
/// running with no outcome to come would refuse every later press and keep its worktree from
/// the clean up. Any other work changes nothing.
pub(crate) fn not_run(state: &mut HudState, work: &Work, now: &Timestamp) {
    qa::not_run(state, work, now);
    let Work::DeepReview { item, head, .. } = work else {
        return;
    };
    if let Some(item) = state.items.get_mut(item).filter(|item| runs_at(item, head)) {
        fail(item, NOT_RUN_ENDED, now);
    }
}

/// What the engine's start commits for each deep review a restart cut off: its outcome died
/// with the engine, so a running one whose work the pause or the usage hold does not still hold
/// fails with [`RESTARTED`], and an ended item's worktree, which the end left to that outcome,
/// is cleaned up now. It runs once, at the start, over every item: a closed batch is never
/// resumed, so no Board commit would reach its items. An item at the clean up step of a live
/// batch is left to that batch's resumed Board commit, which sends its clean ups again. The
/// pause holds the clean ups, as every commit's work.
#[must_use]
pub(crate) fn lost(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ctx: &super::rules::WorkContext<'_>,
) -> super::rules::Patch {
    let now = ctx.wake.now;
    let mut next = state.clone();
    let mut work = Vec::new();
    for (id, item) in &mut next.items {
        if !held(state, id) {
            qa::lost(item, now);
        }
        if held(state, id) || !runs(item) {
            continue;
        }
        fail(item, RESTARTED, now);
        let resent_by_its_board = item.step == Some(super::flow_step::FlowStep::CleanUp)
            && item
                .batch
                .as_ref()
                .and_then(|batch| state.workspace.batches.get(batch))
                .is_some_and(super::Batch::is_live);
        if ended(item) && !ctx.write_guard && !resent_by_its_board {
            work.extend(worktree(item).map(|name| clean_up::other_work(id, item, name, false)));
        }
    }
    let patch = super::rules::Patch {
        state: (next != *state).then_some(next),
        work,
        ..super::rules::Patch::default()
    };
    super::rules::held_out(state, inbox, now, patch)
}

/// Whether the pause or the usage hold holds a deep review of item `id`: it has not left yet.
fn held(state: &HudState, id: &ItemId) -> bool {
    let paused = state
        .workspace
        .paused
        .as_ref()
        .map(|paused| paused.held.as_slice())
        .unwrap_or_default();
    paused
        .iter()
        .chain(&state.workspace.usage_held.held)
        .any(|work| is_deep(work) && work.item() == Some(id))
}

/// Whether `work` is a deep review's: its run, or its QA's serve, author or run. No step of an
/// agent: Stop the agent keeps it held, only the item's end drops it.
#[must_use]
pub(crate) fn is_deep(work: &Work) -> bool {
    matches!(work, Work::DeepReview { .. }) || qa::head_of(work).is_some()
}

/// Why a `deepReviewQa` doc is refused before it is stored: its item's head may run no code (a
/// fork, or a fork state not read), so no QA server, author or run may touch it. A resend of a
/// taken doc is the store's to answer.
#[must_use]
pub(crate) fn qa_refusal(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: &InboxId,
    doc: &InboxDoc,
) -> Option<String> {
    let InboxDoc::Command {
        command: super::inbox::CommandType::DeepReviewQa,
        item: Some(item),
        ..
    } = doc
    else {
        return None;
    };
    if inbox.contains_key(id) {
        return None;
    }
    let item = state.items.get(item)?;
    (item.requested_review.is_some() && !runs_code(item)).then(|| qa::FORK.to_owned())
}

/// `item`'s deep review failed at `now`, with `line`.
fn fail(item: &mut Item, line: &str, now: &Timestamp) {
    if let Some(deep) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.deep.as_mut())
    {
        deep.state = DeepState::Failed;
    }
    item.add_line(now, line.to_owned());
}

/// The worktree of `item`'s deep review while it runs; none otherwise.
#[must_use]
pub(crate) fn running_worktree(item: &Item) -> Option<WorkerName> {
    runs(item).then(|| worktree(item)).flatten()
}

/// The reviewers a deep review runs, of step 9's `setup`: never a PR bot, which acts on GitHub
/// by itself; on a head that runs no code (`runs_code` false) only the Claude reviewer, as a
/// command reviewer runs a program in the worktree.
#[must_use]
pub fn reviewers(setup: &ReviewSetup, runs_code: bool) -> Vec<ReviewerSpec> {
    setup
        .reviewers
        .iter()
        .filter(|reviewer| match reviewer {
            ReviewerSpec::Claude { .. } => true,
            ReviewerSpec::Command { .. } => runs_code,
            ReviewerSpec::PrBot { .. } => false,
        })
        .cloned()
        .collect()
}

/// The answer `findings` propose: Request changes when one is of a severity in `blocks`, else
/// Comment when there is any, else Approve.
#[must_use]
pub(crate) fn proposed(findings: &[Finding], blocks: &[Severity]) -> ReviewEvent {
    if findings
        .iter()
        .any(|finding| blocks.contains(&finding.severity))
    {
        ReviewEvent::RequestChanges
    } else if findings.is_empty() {
        ReviewEvent::Approve
    } else {
        ReviewEvent::Comment
    }
}

/// The review `findings` draft: a summary and one line comment per finding at its path and line
/// on the head's side. A finding that names no line goes into the summary: a line comment needs
/// a line of the diff.
#[must_use]
pub(crate) fn draft_of(findings: &[Finding], blocks: &[Severity]) -> ReviewDraft {
    let blocking = findings
        .iter()
        .filter(|finding| blocks.contains(&finding.severity))
        .count();
    let head = match (findings.len(), blocking) {
        (0, _) => "No findings.".to_owned(),
        (count, 0) => format!("{}.", findings_words(count)),
        (count, blocking) => format!("{}, {blocking} of them blocking.", findings_words(count)),
    };
    let (threads, lineless): (Vec<&Finding>, Vec<&Finding>) =
        findings.iter().partition(|finding| finding.line > 0);
    let summary = std::iter::once(head)
        .chain(lineless.into_iter().map(|finding| {
            format!(
                "- {} in {}: {}",
                finding.severity.word(),
                finding.path,
                finding.text
            )
        }))
        .collect::<Vec<_>>()
        .join("\n");
    ReviewDraft {
        summary,
        threads: threads
            .into_iter()
            .map(|finding| DraftThread {
                thread: ReviewThread {
                    path: finding.path.clone(),
                    line: finding.line,
                    side: DiffSide::Right,
                    body: format!("{}: {}", finding.severity.word(), finding.text),
                },
                blocks: blocks.contains(&finding.severity),
            })
            .collect(),
        proposed: proposed(findings, blocks),
        findings: Some(u32::try_from(findings.len()).unwrap_or(u32::MAX)),
        reviewers: None,
        checks: None,
    }
}

/// "no findings", "1 finding", "<n> findings".
fn findings_words(count: usize) -> String {
    match count {
        0 => "no findings".to_owned(),
        1 => "1 finding".to_owned(),
        n => format!("{n} findings"),
    }
}

/// The feed line of a deep review of PR #`number` that found `count` findings; none with no
/// number, which would name no PR.
#[must_use]
pub(crate) fn feed_line(number: Option<u32>, count: usize) -> Option<String> {
    let number = number?;
    Some(format!(
        "Deep review of PR #{number}: {}. The draft waits on the Review card.",
        findings_words(count)
    ))
}

/// The `deepReview` command on review item `id` of `state` (see the module head), into `next`
/// at `now`; `guarded` is the write guard. The note when it does nothing.
pub(crate) fn take(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    next: &mut HudState,
    now: &Timestamp,
    guarded: bool,
) -> Result<Vec<Work>, &'static str> {
    let item = state.items.get(id).ok_or(NOT_ON_THE_DESK)?;
    let review = item.requested_review.as_ref().ok_or(NOT_ON_THE_DESK)?;
    if !(opened(item) || stale(item)) || ended(item) {
        return Err(NOT_ON_THE_DESK);
    }
    if review.taken_over.is_some() {
        return Err(TAKEN_OVER);
    }
    if review.connect.is_some() {
        return Err(NOT_CONNECTED);
    }
    if runs(item) {
        return Err(RUNS_ALREADY);
    }
    if qa::in_flight(item) {
        return Err(QA_RUNS);
    }
    let runs_code = runs_code(item);
    // The Review request flow has no step 9: the deep review reads the Feature flow's.
    let setup = flow::flow_of(state, inbox, &item.repo, &FlowId::feature()).review();
    let reviewers = reviewers(&setup, runs_code);
    if reviewers.is_empty() {
        return Err(NO_REVIEWER);
    }
    let worker = worktree(item).ok_or(NOT_ON_THE_DESK)?;
    let head = review.head.clone();
    let item = next.items.get_mut(id).ok_or(NOT_ON_THE_DESK)?;
    if guarded {
        item.add_line(now, WOULD_RUN.to_owned());
        return Ok(Vec::new());
    }
    if let Some(review) = item.requested_review.as_mut() {
        review.deep = Some(DeepReview {
            head: head.clone(),
            state: DeepState::Running,
            draft: None,
            qa: None,
            worktree: worker.to_string(),
            diff_lines: None,
            machine: None,
        });
    }
    item.add_line(now, format!("deep review of {} asked", sha12(&head)));
    Ok(vec![Work::DeepReview {
        item: id.clone(),
        head,
        worker,
        reviewers,
        runs_code,
    }])
}

/// What the deep review of review item `id` at `head` came to (`outcome`), at `now`: the next
/// state and its work; none when that run no longer runs (a newer press, a late outcome). On an
/// item that ended meanwhile it drafts nothing and sends its worktree's clean up, which the end
/// left to it. `blocks` is read from the Feature flow's step 9 now, as the reviewers were.
#[must_use]
pub(crate) fn landed(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    id: &ItemId,
    head: &str,
    outcome: &Result<DeepRun, String>,
    now: &Timestamp,
) -> Option<(HudState, Vec<Work>)> {
    let item = state.items.get(id)?;
    let deep = item.requested_review.as_ref()?.deep.as_ref()?;
    if deep.state != DeepState::Running || deep.head != head {
        return None;
    }
    let blocks = flow::flow_of(state, inbox, &item.repo, &FlowId::feature())
        .review()
        .blocks_on;
    let number = item.n.int();
    // The domain's fork rule, not the outcome's word: what ran is what the order allowed.
    let fork = item
        .requested_review
        .as_ref()
        .map(|review| review.head_in_fork);
    let mut next = state.clone();
    let item = next.items.get_mut(id)?;
    if ended(item) {
        fail(item, ENDED_FIRST, now);
        let item = next.items.get(id)?;
        let work = worktree(item)
            .map(|name| clean_up::other_work(id, item, name, false))
            .into_iter()
            .collect();
        return Some((next, work));
    }
    let deep = item.requested_review.as_mut()?.deep.as_mut()?;
    let line = match outcome {
        Ok(run) => {
            let mut draft = draft_of(&run.findings, &blocks);
            draft.summary.push('\n');
            draft
                .summary
                .push_str(&checks_line(&run.checks, fork.flatten()));
            draft.reviewers = Some(run.reviewers);
            draft.checks = Some(match (fork.flatten(), &run.checks) {
                (None | Some(true), _) | (_, DeepChecks::HeadInFork) => DraftChecks::NotRun,
                (Some(false), DeepChecks::Passed) => DraftChecks::Passed,
                (Some(false), DeepChecks::Failed(_)) => DraftChecks::Failed,
            });
            deep.draft = Some(draft);
            deep.diff_lines.clone_from(&run.lines);
            deep.machine.clone_from(&run.machine);
            deep.state = DeepState::Ready;
            feed_line(number, run.findings.len())
        }
        Err(reason) => {
            deep.state = DeepState::Failed;
            Some(format!("{FAILED}{reason}"))
        }
    };
    if let Some(line) = line {
        item.add_line(now, line);
    }
    Some((next, Vec::new()))
}

/// The draft's summary line of the checks' result on a head whose fork state is `fork`.
fn checks_line(checks: &DeepChecks, fork: Option<bool>) -> String {
    match (fork, checks) {
        (None, _) => UNREAD_FORK_LINE.to_owned(),
        (Some(true), _) | (_, DeepChecks::HeadInFork) => FORK_LINE.to_owned(),
        (Some(false), DeepChecks::Passed) => "The install and the checks passed.".to_owned(),
        (Some(false), DeepChecks::Failed(reason)) => format!("The checks failed: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCKS: [Severity; 2] = [Severity::Critical, Severity::Important];

    fn review_item() -> Item {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap()
    }

    #[test]
    fn a_blocking_finding_proposes_request_changes() {
        let findings = [
            Finding::new(Severity::Minor, "a.rs", 1, "small"),
            Finding::new(Severity::Important, "b.rs", 2, "big"),
        ];
        assert_eq!(proposed(&findings, &BLOCKS), ReviewEvent::RequestChanges);
    }

    #[test]
    fn a_non_blocking_finding_proposes_comment() {
        let findings = [Finding::new(Severity::Minor, "a.rs", 1, "small")];
        assert_eq!(proposed(&findings, &BLOCKS), ReviewEvent::Comment);
    }

    #[test]
    fn no_finding_proposes_approve() {
        assert_eq!(proposed(&[], &BLOCKS), ReviewEvent::Approve);
    }

    /// One thread per finding with a line; a finding with none is a line of the summary.
    #[test]
    fn a_finding_with_no_line_goes_into_the_summary() {
        let findings = [
            Finding::new(
                Severity::Important,
                "src/lib.rs",
                12,
                "The error is dropped.",
            ),
            Finding::new(Severity::Minor, "README.md", 0, "No usage example."),
        ];

        let draft = draft_of(&findings, &BLOCKS);

        assert_eq!(
            draft.threads,
            [DraftThread {
                thread: ReviewThread {
                    path: "src/lib.rs".to_owned(),
                    line: 12,
                    side: DiffSide::Right,
                    body: "Important: The error is dropped.".to_owned(),
                },
                blocks: true,
            }]
        );
        assert_eq!(draft.findings, Some(2));
        assert_eq!(
            draft.summary,
            "2 findings, 1 of them blocking.\n- Minor in README.md: No usage example."
        );
    }

    /// A draft stored before Task 19b, plain threads and no counts, still reads: its threads
    /// block nothing and its counts are none, never a wrong number.
    #[test]
    fn a_draft_stored_before_its_judgment_still_reads() {
        let stored = serde_json::json!({
            "summary": "1 finding.",
            "threads": [{"path": "a.rs", "line": 3, "side": "right", "body": "Minor: small"}],
            "proposed": "comment"
        });

        let draft: ReviewDraft = serde_json::from_value(stored).unwrap();

        assert_eq!(draft.threads[0].thread.path, "a.rs");
        assert!(!draft.threads[0].blocks);
        assert_eq!(
            (draft.findings, draft.reviewers, draft.checks),
            (None, None, None)
        );
    }

    /// A PR number that was not read names no PR: no "#0" in the feed.
    #[test]
    fn the_feed_line_needs_the_prs_number() {
        assert_eq!(feed_line(None, 3), None);
        assert_eq!(
            feed_line(Some(482), 1).as_deref(),
            Some("Deep review of PR #482: 1 finding. The draft waits on the Review card.")
        );
    }

    /// A diff of two files: a hunk with context in `src/lib.rs`, a new file, a deleted file
    /// and an added line that looks like a file header.
    const DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -10,6 +10,7 @@ fn main() {
 one
 two
 three
++++ b/not/a/file.rs
 four
 five
 six
@@ -40,3 +41,0 @@ fn end() {
-gone
-gone
-gone
diff --git a/docs/new.md b/docs/new.md
new file mode 100644
--- /dev/null
+++ b/docs/new.md
@@ -0,0 +1 @@
+hello
diff --git a/old.txt b/old.txt
deleted file mode 100644
--- a/old.txt
+++ /dev/null
@@ -1,2 +0,0 @@
-a
-b
";

    fn thread(path: &str, line: u32, body: &str) -> ReviewThread {
        ReviewThread {
            path: path.to_owned(),
            line,
            side: DiffSide::Right,
            body: body.to_owned(),
        }
    }

    /// Each hunk's added lines are lines of its file a thread may name; a deleted file and a
    /// hunk that only deletes give none, and an added line is never read as a file's header.
    #[test]
    fn the_lines_a_thread_may_name_are_each_hunks_added_lines() {
        let lines = diff_lines(DIFF);

        assert!(lines.holds("src/lib.rs", 13));
        assert!(!lines.holds("src/lib.rs", 17));
        assert!(!lines.holds("src/lib.rs", 41));
        assert!(lines.holds("docs/new.md", 1));
        assert!(!lines.holds("docs/new.md", 2));
        assert!(!lines.holds("old.txt", 1));
        assert!(!lines.holds("not/a/file.rs", 1));
    }

    /// A diff cut in a hunk's header keeps only the hunks read whole: a cut header names no
    /// range.
    #[test]
    fn a_cut_hunk_header_names_no_lines() {
        let lines = diff_lines("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,9");

        assert!(!lines.holds("a.rs", 1));
    }

    /// A context line is where GitHub's own hunk edge may fall elsewhere (another algorithm,
    /// another slider, another merge of hunks): a thread there goes into the summary, and one
    /// on the added line between them stays.
    #[test]
    fn a_context_line_admits_no_thread() {
        let lines = diff_lines(DIFF);
        let threads = [
            thread("src/lib.rs", 12, "Minor: Context."),
            thread("src/lib.rs", 13, "Minor: Added."),
        ];

        let (body, kept) = fit_threads("2 findings.", &threads, Some(&lines));

        assert!(!lines.holds("src/lib.rs", 10));
        assert!(!lines.holds("src/lib.rs", 16));
        assert_eq!(kept, threads[1..]);
        assert_eq!(body, "2 findings.\n\nsrc/lib.rs:12: Minor: Context.");
    }

    /// Git ends a `+++` line with a tab when its path holds a space: the path is read without
    /// it.
    #[test]
    fn a_path_with_a_space_is_read_whole() {
        let lines = diff_lines(
            "diff --git a/x y.txt b/x y.txt\n--- a/x y.txt\t\n+++ b/x y.txt\t\n@@ -0,0 +1 @@\n+hi\n",
        );

        assert!(lines.holds("x y.txt", 1));
    }

    /// GitHub refuses a whole review when one thread names a line outside the diff (Task 2,
    /// measured): such a thread goes into the summary with its path and line, and the others
    /// stay threads.
    #[test]
    fn a_thread_outside_the_diff_becomes_a_summary_line() {
        let lines = diff_lines(DIFF);
        let threads = [
            thread("src/lib.rs", 13, "Important: The error is dropped."),
            thread("src/lib.rs", 50, "Minor: A long line."),
            thread("README.md", 3, "Minor: A typo."),
        ];

        let (body, kept) = fit_threads("1 finding.", &threads, Some(&lines));

        assert_eq!(kept, threads[..1]);
        assert_eq!(
            body,
            "1 finding.\n\nsrc/lib.rs:50: Minor: A long line.\nREADME.md:3: Minor: A typo."
        );
    }

    /// Lines that were not read (an old store, a read that failed) admit no thread: every one
    /// goes into the summary.
    #[test]
    fn with_no_lines_read_every_thread_goes_into_the_summary() {
        let threads = [thread("src/lib.rs", 12, "Important: The error is dropped.")];

        let (body, kept) = fit_threads("Look here.", &threads, None);

        assert_eq!(kept, []);
        assert_eq!(
            body,
            "Look here.\n\nsrc/lib.rs:12: Important: The error is dropped."
        );
    }

    /// A send with no thread outside the diff keeps its text as it is.
    #[test]
    fn threads_inside_the_diff_leave_the_summary_as_it_is() {
        let threads = [thread("docs/new.md", 1, "Minor: Say hello to whom.")];

        let (body, kept) = fit_threads("1 finding.", &threads, Some(&diff_lines(DIFF)));

        assert_eq!(body, "1 finding.");
        assert_eq!(kept, threads);
    }

    #[test]
    fn the_deep_worktree_is_named_after_the_pr() {
        assert_eq!(
            worktree(&review_item()).map(|name| name.to_string()),
            Some("gh-482-deep".to_owned())
        );
    }
}
