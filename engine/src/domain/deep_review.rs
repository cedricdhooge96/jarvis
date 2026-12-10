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
//!   the draft waits for the user's press on the Review card.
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

use std::collections::{BTreeMap, BTreeSet};

use super::clean_up::{self, ended};
use super::flow;
use super::review::{Finding, ReviewSetup, ReviewerSpec, Severity};
use super::review_items::{DeepReview, DeepState, ReviewDraft};
use super::review_start::opened;
use super::review_write::{DiffSide, ReviewEvent, ReviewThread};
use super::rules::Work;
use super::worker::{WorkerName, sha12};
use super::{FlowId, HudState, InboxDoc, InboxId, Item, ItemId, Timestamp};

/// Why a press on an Item that is no review item Start opened is noted.
pub(crate) const NOT_ON_THE_DESK: &str = super::fast_lane::NOT_ON_THE_DESK;

/// Why a press while one runs is noted: a second run would share its worktree.
pub(crate) const RUNS_ALREADY: &str = "a deep review of this PR runs already";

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
        .any(|work| matches!(work, Work::DeepReview { item, .. } if item == id))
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
            .map(|finding| ReviewThread {
                path: finding.path.clone(),
                line: finding.line,
                side: DiffSide::Right,
                body: format!("{}: {}", finding.severity.word(), finding.text),
            })
            .collect(),
        proposed: proposed(findings, blocks),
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
    if review.connect.is_some() {
        return Err(NOT_CONNECTED);
    }
    if runs(item) {
        return Err(RUNS_ALREADY);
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
            deep.draft = Some(draft);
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
            [ReviewThread {
                path: "src/lib.rs".to_owned(),
                line: 12,
                side: DiffSide::Right,
                body: "Important: The error is dropped.".to_owned(),
            }]
        );
        assert_eq!(
            draft.summary,
            "2 findings, 1 of them blocking.\n- Minor in README.md: No usage example."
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

    #[test]
    fn the_deep_worktree_is_named_after_the_pr() {
        assert_eq!(
            worktree(&review_item()).map(|name| name.to_string()),
            Some("gh-482-deep".to_owned())
        );
    }
}
