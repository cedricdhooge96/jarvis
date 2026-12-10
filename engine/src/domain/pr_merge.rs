//! The merge (Plan 3A Task 12, spec "The merge", U3, U13; user-flow spec §5.6): when a
//! followed PR is ready on its head ([`readiness`]), MERGE? on every ready head
//! ([`confirm_choice`], carrying its facts [`merge_facts`], "You are the only check." with no reviewer, "No checks ran." with no
//! checks, asked only when the read before found the same head with none,
//! [`no_checks_read_before`], or, where the head's workflows run on a PR push, the CI card
//! [`ci_card`] in its place, issue #152, which also asks an approved PR that waited on CI for over
//! an hour, [`CiCause`]; an open card whose words changed is asked again,
//! [`open_confirm_evidence`]; one whose words hold takes a later read's facts in place,
//! [`refresh_open_confirm`], which refreshes any open merge `choice` of the head), the
//! missing-approvals and no-review `choice`s bound to a head, each carrying the same facts so the
//! HUD shows it in the MERGE? card (issue #134) (Rulings 3A-P4, 3A-P10), and, with the same
//! facts, the question about a red check GitHub does not require ([`check_held_choice`]: "Merge #n
//! with <check> red?", `UNSTABLE`; a `BLOCKED` PR asks nothing, the engine cannot tell a missing
//! required check from a merge queue or another branch rule) and MERGE? worded "after the
//! conflict fix" ([`MergeAsk::AfterConflictFix`]: the Setup's merge ask off does not merge a head
//! Jarvis's own conflict fix made, unwatched), the merge method ([`method_of`]), the order the
//! poll's merge job runs
//! ([`MergeOrder`], [`recheck`]) and its lines.
//!
//! The engine merges nothing the user did not allow on that head (spec, Anti-goals; §5.6):
//! every merge carries `expectedHeadOid`, and only a "Merge now" (or the cherry-pick
//! `confirm`'s Yes) makes a head ready, binding the head it was asked on through its
//! Question's id, `merge-<item id>-<head12>`; a moved head asks again. The follow-up after
//! a merge (the card, "Part of", the cherry-pick) is driven off the PR read `MERGED`
//! (Task 13), never off a stored "merging" step.
//!
//! Task 13 (U17, 3A-U1): the follow-up's lines, each half idempotent off its own landed
//! line (the card's move, [`move_landed`]) or Question (the "Part of" `choice`,
//! [`part_of_asked`]); the cherry-pick Worker's start ([`cherry_pick_start`], its prompt
//! [`cherry_pick_prompt`]: it commits only and ends `READY:` with the PR text, P1) and its PR's
//! merge under `cherryPickMerge` (the `confirm`
//! [`cherry_pick_confirm`], bound to its head as a merge `choice`).
//!
//! P2 Task 9: after the merge of a PR the engine opened from its own branch `worktree-<name>`
//! in the repository itself (never a branch a person made, Ruling R44), its head branch is
//! deleted ([`head_to_delete`], [`BranchDeletion`]): a line, never a block;
//! "would delete the branch <b>" under the write guard; nothing when the repository's own
//! "Automatically delete head branches" does it; kept when an open PR is based on it (Ruling
//! R39), when it moved past the merged head, or when it is the default branch.

use std::collections::BTreeMap;

use super::HudState;
use super::checks;
use super::flow::FollowSettings;
use super::guard;
use super::hold::answered;
use super::ids::{InboxId, ItemId, PrNodeId, QuestionId, Timestamp};
use super::inbox::InboxDoc;
use super::item::{GateWord, Gates, Item, Pr};
use super::pr_facts::{
    MergeMethod, MergeMethods, MergeStateStatus, Mergeable, PrFacts, ReviewDecision,
};
use super::question::{MergeFacts, QaFacts, Question, YES, YesNo};
use super::repo_asks::taken_answer_doc;
use super::repo_settings::MissingApprovals;
use super::template::{TemplateError, fill};
use super::worker::{CODE_OWNERS_OF_ITS_FILES, PrReviewers, StartKind};

/// What a merge sent to GitHub came to (`github::pr::merge_pull_request`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// GitHub merged it.
    Merged,
    /// The write guard held it; nothing was sent.
    Guarded,
    /// GitHub refused it (another head, a PR that cannot merge, a rule): its first error;
    /// or the merge job refused it without a call ([`HEAD_MOVED`]).
    Refused(String),
    /// The merge job's own read of the PR failed for good: not tried, with why. Nothing
    /// holds the head: the next read tries again ([`merge_not_tried`]).
    Unread(String),
}

/// Whether a followed PR merges now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Readiness {
    /// Merge it at its head.
    Ready,
    /// Ask the user first, once per head.
    Ask(MergeAsk),
    /// Nothing yet.
    Wait,
}

/// What the user is asked before a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MergeAsk {
    /// Only these reviewers' approvals hold G3 (`waitsOnlyFor`, `missingApprovals: ask`).
    MissingApprovals(Vec<String>),
    /// GitHub asks no review (`review: null`) and a person approved the head (Ruling
    /// 3A-P10): a `choice`, never a merge on its own.
    NoReview,
    /// A cherry-pick PR ready under `cherryPickMerge: ask` (3A-U1): the `confirm`
    /// [`cherry_pick_confirm`].
    CherryPick,
    /// Red checks hold the merge although the reviews pass and GitHub does not require them
    /// (`UNSTABLE`, issue #134): the `choice` [`check_held_choice`].
    CheckHeld(Vec<String>),
    /// The head is a conflict fix's own result, so a merge ask that is off still asks (issue
    /// #134): MERGE? worded [`AFTER_CONFLICT_FIX`], with the flags of [`MergeAsk::Confirm`] all
    /// off but "Nothing tested this change.".
    AfterConflictFix {
        /// As [`MergeAsk::Confirm`]'s.
        nothing_tested: bool,
    },
    /// MERGE? (spec §5.6): every head the rules read ready asks [`confirm_choice`] first.
    Confirm {
        /// No review decision, no approval on the head, nobody awaited: "You are the only
        /// check."
        only_check: bool,
        /// The head's check rollup is complete with zero checks: "No checks ran."
        no_checks: bool,
        /// The Setup has no Check and no dev server (spec §5.3, `checks::nothing_tested`):
        /// "Nothing tested this change." `readiness` reads it as false; the follow sets it.
        nothing_tested: bool,
    },
}

/// What the poll's merge job runs ([`recheck`] on its own read, then the merge).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeOrder {
    /// The PR's node id.
    pub pr: PrNodeId,
    /// The head it merges (the full oid), sent as `expectedHeadOid`.
    pub head: String,
    /// The merge method.
    pub method: MergeMethod,
    /// The repository's settings the step read.
    pub settings: FollowSettings,
    /// The head a "Merge now" bound (12 characters), when one did.
    pub bound: Option<String>,
    /// The Setup's merge ask: off, a reviewed head with checks that MERGE? would ask on merges
    /// without the card (`follow`'s merge step), so the job's own read takes that ask as ready
    /// too; never "You are the only check." nor "No checks ran.".
    pub merge_ask: bool,
    /// The user chose "Merge without a reviewer" on this head (issue #141): the job's own read
    /// waives the review as the step did.
    #[serde(default)]
    pub without_reviewer: bool,
}

/// What the merge job's own read says of its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recheck {
    /// Same head, still ready: merge.
    Merge,
    /// Another head: refused without a call ([`HEAD_MOVED`]).
    Moved,
    /// Same head, no longer ready: no call; the rules read the PR again.
    NotReady,
}

/// The reason of a merge the job refused because the head moved since the step.
pub(crate) const HEAD_MOVED: &str = "the head moved";

/// The line of a `retry` of a refused merge or of a blocked method: the merge is tried again
/// on the head a refusal named.
pub(crate) const RETRY_MERGE: &str = "retry: merge";

/// The lead of every [`merge_refused`] line.
const MERGE_REFUSED: &str = "merge refused @ ";

/// The lead of the [`no_method`] line (`next` of a `blocked` Item).
pub(crate) const NO_MERGE_METHOD: &str = "no merge method: ";

/// The lead of a merge `choice`'s id.
const ASK_LEAD: &str = "merge-";

/// The option of a `choice` that merges at its head.
const MERGE_NOW: &str = "Merge now";

/// The option of a `choice` that waits.
const WAIT: &str = "Wait";

/// The line of a merge GitHub (or the job) refused on `head12`: "merge refused @ <head12>:
/// <reason>". No merge is tried again on that head but by `retry` ([`refused_head`]).
#[must_use]
pub(crate) fn merge_refused(head12: &str, reason: &str) -> String {
    format!("{MERGE_REFUSED}{head12}: {reason}")
}

/// The line of a merge not tried because the merge job's read of PR #`number` failed:
/// "merge not tried: could not read PR #<number>: <reason>", once per reason. It holds no
/// head ([`refused_head`] reads only [`merge_refused`]'s).
#[must_use]
pub(crate) fn merge_not_tried(number: u32, reason: &str) -> String {
    format!("merge not tried: could not read PR #{number}: {reason}")
}

/// The lead of a [`without_reviewer_line`].
const WITHOUT_REVIEWER: &str = "merge without a reviewer @ ";

/// The line of the user's "Merge without a reviewer" on the end card, on head `head12` (issue
/// #141): the review is waived for that head, so its read asks MERGE?
/// ([`readiness_with`]). A moved head waives nothing.
#[must_use]
pub(crate) fn without_reviewer_line(head12: &str) -> String {
    format!("{WITHOUT_REVIEWER}{head12}")
}

/// Whether `line` is a [`without_reviewer_line`]: a choice of the user's, no move of the Item
/// the end card's "asked since its last line" counts.
#[must_use]
pub(crate) fn is_without_reviewer_line(line: &str) -> bool {
    line.starts_with(WITHOUT_REVIEWER)
}

/// Whether the user chose to merge `item` without a reviewer on `head12`.
#[must_use]
pub(crate) fn waived_review(item: &Item, head12: &str) -> bool {
    item.has_line_since(&without_reviewer_line(head12), None)
}

/// Whether the user's newest "Merge without a reviewer" on `head12` of Item `id` (`item`) is
/// newer than every merge card asked on that head (issue #141): a card asked before it (answered
/// Wait, say) does not answer it, so its read asks MERGE? again. Each answer writes its own
/// [`without_reviewer_line`] and the card it makes is asked after that line, so one answer asks
/// one card and a later read asks none. No card on the head: false (the head is not asked yet).
#[must_use]
pub(crate) fn waived_after_the_ask(
    state: &HudState,
    id: &ItemId,
    item: &Item,
    head12: &str,
) -> bool {
    let line = without_reviewer_line(head12);
    let Some(waived) = item
        .history
        .iter()
        .rev()
        .find_map(|(at, written)| (*written == line).then_some(*at))
    else {
        return false;
    };
    let base = ask_prefix(id, head12);
    state
        .questions
        .iter()
        .filter(|(qid, question)| {
            is_merge_ask(qid, question) && ask_base(qid, id).as_deref() == Some(base.as_str())
        })
        .map(|(_, question)| u64::try_from(question.asked_at().epoch_millis()).unwrap_or_default())
        .max()
        .is_some_and(|asked| waived > asked)
}

/// The line of a merge the write guard held.
#[must_use]
pub(crate) fn would_merge(number: u32, head12: &str) -> String {
    format!("would merge #{number} @ {head12}")
}

/// The head (12 characters) the newest refused merge of `item` named, unless a
/// [`RETRY_MERGE`] line came after it.
#[must_use]
pub(crate) fn refused_head(item: &Item) -> Option<String> {
    let newest = item
        .history
        .values()
        .rev()
        .find(|line| line.as_str() == RETRY_MERGE || line.starts_with(MERGE_REFUSED))?;
    let rest = newest.strip_prefix(MERGE_REFUSED)?;
    Some(
        rest.split_once(':')
            .map_or(rest, |(head, _)| head)
            .to_owned(),
    )
}

/// Whether the PR itself lets a merge through, whoever approved it: not a draft, `MERGEABLE`,
/// not `DIRTY`, its checks green. The stale re-request (`follow::rerequest_step`) reads this,
/// and [`readiness`] the same with a head of zero checks taken as green ([`ran_no_checks`]), so
/// a reviewer is asked only of a PR the merge would take. Not `facts.gates[0]`: that also reads `BLOCKED`, GitHub's word for the missing
/// review a re-request comes to clear.
#[must_use]
pub(crate) fn clean_and_green(facts: &PrFacts) -> bool {
    !facts.draft
        && facts.mergeable == Mergeable::Mergeable
        && facts.merge_state != MergeStateStatus::Dirty
        && facts.gates[1]
}

/// Whether the head's check rollup is complete with zero checks (spec §5.6, "No checks
/// ran."): G2 never passes on it, so [`readiness`] reads it as its own case.
#[must_use]
pub(crate) fn ran_no_checks(facts: &PrFacts) -> bool {
    let counts = facts.checks;
    !facts.checks_truncated
        && counts.pass + counts.fail + counts.pending + counts.skipping + counts.cancel == 0
}

/// Whether the PR of `facts` merges now (spec "The merge", §5.6). The rules read it ready
/// when G1, G2 and G3 pass with a review decision and G4 (`design`, its word on this head)
/// is `ok` or `na`; when only some reviewers' approvals are missing (`waitsOnlyFor`) under
/// `missingApprovals: githubRules` and GitHub reads `CLEAN`; when no review is asked
/// (`review: null`), no one approved the head, no one is awaited and G1 passes ("You are the
/// only check."). A head with zero checks reads as G2 ("No checks ran."). Ready is never a
/// merge on its own: it asks MERGE? ([`MergeAsk::Confirm`]) until a "Merge now" bound this
/// head (`bound`, 12 characters), and only then is [`Readiness::Ready`]. Under
/// `missingApprovals: ask` only some approvals missing ask their own `choice`; with no review
/// decision and an approval of the head the user is asked too (Ruling 3A-P10); the same bound
/// head makes either ready. `mergeable: UNKNOWN` is never ready, nor a draft, a check in
/// flight or red, or a design check that runs or differs.
#[must_use]
pub(crate) fn readiness(
    facts: &PrFacts,
    design: GateWord,
    settings: FollowSettings,
    bound: Option<&str>,
) -> Readiness {
    readiness_with(facts, design, settings, bound, false)
}

/// [`readiness`], with `without_reviewer` the user's "Merge without a reviewer" on this head
/// (issue #141, [`without_reviewer_line`]): it waives the review GitHub asks, or the reviewers
/// nobody answered for, and nothing else. The PR must still be mergeable and green, with no open
/// thread and no requested changes; the head still asks MERGE? ("You are the only check."), and
/// only a "Merge now" on it is [`Readiness::Ready`]. A PR GitHub reads approved, or one a person
/// approved, is the merge rule's own, as without the waiver.
#[must_use]
pub(crate) fn readiness_with(
    facts: &PrFacts,
    design: GateWord,
    settings: FollowSettings,
    bound: Option<&str>,
    without_reviewer: bool,
) -> Readiness {
    let no_checks = ran_no_checks(facts);
    let green = facts.gates[1] || no_checks;
    if let Some(held) = check_held(facts, design) {
        return if bound == Some(facts.head.as_str()) {
            Readiness::Ready
        } else {
            Readiness::Ask(MergeAsk::CheckHeld(held))
        };
    }
    if facts.draft
        || facts.mergeable != Mergeable::Mergeable
        || facts.merge_state == MergeStateStatus::Dirty
        || !green
        || !matches!(design, GateWord::Ok | GateWord::Na)
    {
        return Readiness::Wait;
    }
    let bound_here = bound == Some(facts.head.as_str());
    let confirm = |only_check: bool| {
        if bound_here {
            Readiness::Ready
        } else {
            Readiness::Ask(MergeAsk::Confirm {
                only_check,
                no_checks,
                nothing_tested: false,
            })
        }
    };
    if facts.gates[0] && facts.gates[2] && facts.review.is_some() {
        return confirm(false);
    }
    let settled = threads_settled(facts);
    if without_reviewer
        && matches!(facts.review, None | Some(ReviewDecision::ReviewRequired))
        && settled
        && facts.approved_on_head.is_empty()
    {
        return if bound_here {
            Readiness::Ready
        } else {
            confirm(true)
        };
    }
    if let Some(who) = &facts.waits_only_for {
        if bound_here {
            return Readiness::Ready;
        }
        return match settings.missing_approvals {
            MissingApprovals::Ask => Readiness::Ask(MergeAsk::MissingApprovals(who.clone())),
            MissingApprovals::GithubRules if facts.merge_state == MergeStateStatus::Clean => {
                confirm(false)
            }
            MissingApprovals::Wait | MissingApprovals::GithubRules => Readiness::Wait,
        };
    }
    // A reviewer still awaited holds it, however many others approved.
    if facts.review.is_none() && facts.awaiting.is_empty() && settled {
        if facts.approved_on_head.is_empty() {
            // No one reviews here: GitHub's own rules (G1) still have to let it through.
            return if facts.gates[0] {
                confirm(true)
            } else {
                Readiness::Wait
            };
        }
        return if bound_here {
            Readiness::Ready
        } else {
            Readiness::Ask(MergeAsk::NoReview)
        };
    }
    Readiness::Wait
}

/// Whether no thread and no requested change is left on the PR of `facts`.
fn threads_settled(facts: &PrFacts) -> bool {
    facts.unresolved.is_empty()
        && facts.answered.is_empty()
        && facts.resolvable.is_empty()
        && !facts.threads_truncated
        && facts.changes_requested.is_empty()
}

/// The red checks that hold a merge GitHub itself would take (issue #134): their names, for a PR
/// that is `UNSTABLE` (the red checks are not required), not a draft, `MERGEABLE`, with no check
/// running and its reviews settled (an approved head, or a repository that asks no review and
/// awaits nobody). The user decides on it: [`MergeAsk::CheckHeld`]. None for any other PR, a
/// `BLOCKED` one too: the engine cannot tell a missing required check from a merge queue or
/// another branch rule, and GitHub refuses a merge there.
fn check_held(facts: &PrFacts, design: GateWord) -> Option<Vec<String>> {
    let reviewed = (facts.gates[2] && facts.review.is_some())
        || (facts.review.is_none() && facts.awaiting.is_empty() && threads_settled(facts));
    if facts.draft
        || facts.mergeable != Mergeable::Mergeable
        || facts.checks.pending > 0
        || facts.checks_truncated
        || !matches!(design, GateWord::Ok | GateWord::Na)
        || !reviewed
    {
        return None;
    }
    (facts.merge_state == MergeStateStatus::Unstable && !facts.failing.is_empty())
        .then(|| facts.failing.clone())
}

/// `method`'s word, as the Setup writes it and the [`no_method`] line names it.
#[must_use]
pub(crate) fn method_word(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Squash => "squash",
        MergeMethod::Merge => "merge",
        MergeMethod::Rebase => "rebase",
    }
}

/// The merge method: the Setup's `wanted` (its merge method row) when the repository allows
/// it, else the one method it allows.
///
/// # Errors
///
/// The [`no_method`] line when the Setup's method is not allowed and the repository leaves a
/// choice (or allows none).
pub(crate) fn method_of(wanted: MergeMethod, allowed: MergeMethods) -> Result<MergeMethod, String> {
    let methods = [
        (MergeMethod::Squash, allowed.squash),
        (MergeMethod::Merge, allowed.merge),
        (MergeMethod::Rebase, allowed.rebase),
    ];
    if methods
        .iter()
        .any(|(method, allows)| *method == wanted && *allows)
    {
        return Ok(wanted);
    }
    let open: Vec<MergeMethod> = methods
        .iter()
        .filter(|(_, allows)| *allows)
        .map(|(method, _)| *method)
        .collect();
    match open.as_slice() {
        [only] => Ok(*only),
        _ => Err(no_method(
            method_word(wanted),
            &open
                .iter()
                .map(|method| method_word(*method))
                .collect::<Vec<_>>(),
        )),
    }
}

/// The line of a PR with no single merge method: "no merge method: <method> is not allowed
/// here and <allowed> leave a choice".
#[must_use]
pub(crate) fn no_method(wanted: &str, allowed: &[&str]) -> String {
    if allowed.is_empty() {
        format!("{NO_MERGE_METHOD}{wanted} is not allowed here and no method is allowed")
    } else {
        format!(
            "{NO_MERGE_METHOD}{wanted} is not allowed here and {} leave a choice",
            listed(allowed)
        )
    }
}

/// The id of the merge `choice` of Item `item` at `head12`: `merge-<item id>-<head12>`
/// (Ruling 3A-P4).
#[must_use]
pub(crate) fn ask_prefix(item: &ItemId, head12: &str) -> String {
    format!("{ASK_LEAD}{}-{head12}", item.as_str())
}

/// The note of an answer to a merge `choice` that names neither option: it is asked again
/// under a new id.
pub(crate) const NOT_AN_OPTION: &str = "answer one of the options";

/// The head-bound lead of a merge `choice`'s id `id`, `merge-<item id>-<head12>` (without a
/// re-ask's `-<k>`): the prefix a re-ask numbers under, so it stays bound to the head.
#[must_use]
pub(crate) fn ask_base(id: &QuestionId, item: &ItemId) -> Option<String> {
    let lead = format!("{ASK_LEAD}{}-", item.as_str());
    let head: String = id
        .as_str()
        .strip_prefix(lead.as_str())?
        .chars()
        .take(12)
        .collect();
    (head.len() == 12).then(|| format!("{lead}{head}"))
}

/// Whether `question` (id `id`) is a merge `choice`, or the cherry-pick PR's merge
/// `confirm` (3A-U1).
#[must_use]
pub(crate) fn is_merge_ask(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Choice { .. } | Question::Confirm { .. })
        && id.as_str().starts_with(ASK_LEAD)
}

/// Takes Item `item`'s merge asks no answer was taken for out of `questions` (final review I6):
/// a new head's ask replaces them, and a PR that ended leaves nothing to answer. An answered one
/// stays: [`bound_head`] and [`asked_on`] read it.
pub(crate) fn drop_open_asks(
    questions: &mut BTreeMap<QuestionId, Question>,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) {
    questions.retain(|id, question| {
        !(is_merge_ask(id, question)
            && question.item() == Some(item)
            && !answered(id, question, inbox))
    });
}

/// At most this many red checks are named in [`check_held_choice`]'s question; more read
/// "<n> checks".
const MAX_NAMED_RED: usize = 3;

/// The words after "Merge #<p> " of a MERGE? card on a conflict fix's own result (issue #134).
pub(crate) const AFTER_CONFLICT_FIX: &str = "after the conflict fix";

/// The "Merge #<p> without the approval of <who>?" `choice` of Item `item` (spec "The merge"):
/// wait or merge now, recommended wait; the evidence names who approved the head. It carries
/// the MERGE? card's facts (`merge`, issue #134), so the HUD shows it inside that card.
#[must_use]
pub(crate) fn missing_approvals_choice(
    item: &ItemId,
    who: &[String],
    merge: MergeFacts,
    now: &Timestamp,
) -> Question {
    let who: Vec<&str> = who.iter().map(String::as_str).collect();
    let names: Vec<&str> = merge.approved_by.iter().map(String::as_str).collect();
    let evidence = format!("{} approved {}", listed(&names), merge.head);
    merge_choice(
        item,
        format!(
            "Merge #{} without the approval of {}?",
            merge.pr,
            listed(&who)
        ),
        evidence,
        ["Wait for their approval", "Merge now without them"],
        merge,
        now,
    )
}

/// The "#<p> needs no review here. Merge it with <approvers>' approval?" `choice` (Ruling
/// 3A-P10), bound to the head as the missing-approvals one and carrying the MERGE? card's
/// facts as it does.
#[must_use]
pub(crate) fn no_review_choice(item: &ItemId, merge: MergeFacts, now: &Timestamp) -> Question {
    let names: Vec<&str> = merge.approved_by.iter().map(String::as_str).collect();
    let evidence = format!("{} approved {}", listed(&names), merge.head);
    merge_choice(
        item,
        format!(
            "#{} needs no review here. Merge it with {}' approval?",
            merge.pr,
            listed(&names)
        ),
        evidence,
        ["Wait for a review", "Merge now"],
        merge,
        now,
    )
}

/// The "Merge #<p> with <checks> red?" `choice` of Item `item` (issue #134): wait (recommended)
/// or merge now; the evidence says what GitHub reports. It carries the MERGE? card's facts, as
/// the asks about an approval do.
#[must_use]
pub(crate) fn check_held_choice(
    item: &ItemId,
    red: &[String],
    merge: MergeFacts,
    now: &Timestamp,
) -> Question {
    let names: Vec<&str> = red.iter().map(String::as_str).collect();
    let said = if names.len() > MAX_NAMED_RED {
        format!("{} checks", names.len())
    } else {
        listed(&names)
    };
    let question = format!("Merge #{} with {said} red?", merge.pr);
    let evidence = format!(
        "{} red on {}; GitHub does not require {}.",
        listed(&names),
        merge.head,
        if names.len() == 1 { "it" } else { "them" }
    );
    merge_choice(item, question, evidence, [WAIT, MERGE_NOW], merge, now)
}

/// A merge `choice` whose first option is the recommended one.
fn merge_choice(
    item: &ItemId,
    question: String,
    evidence: String,
    options: [&str; 2],
    merge: MergeFacts,
    now: &Timestamp,
) -> Question {
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question,
        recommended: Some(options[0].to_owned()),
        why: None,
        evidence,
        options: options.map(str::to_owned).to_vec(),
        notes: None,
        draft: None,
        merge: Some(merge),
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// The MERGE? `choice` "Merge #<p>?" (spec §5.6) of Item `item` on PR `pr` at the head of
/// `facts`, asked under [`ask_prefix`] so its "Merge now" binds that head: options `Merge now`
/// (recommended) and `Wait`; the evidence "All checks pass on <head12>. Method: <method>."
/// (with no checks "No conflict on <head12>. …"), then "You are the only check." and "No
/// checks ran." when `ask` says so. `ask` is a [`MergeAsk::Confirm`]; another reads as neither
/// flag. It carries the card's facts ([`merge_facts`]), `qa` where the Item's manual QA stands
/// (`qa::facts_of`).
#[must_use]
pub(crate) fn confirm_choice(
    item: &ItemId,
    pr: u32,
    facts: &PrFacts,
    method: MergeMethod,
    ask: &MergeAsk,
    qa: Option<QaFacts>,
    now: &Timestamp,
) -> Question {
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question: match ask {
            MergeAsk::AfterConflictFix { .. } => format!("Merge #{pr} {AFTER_CONFLICT_FIX}?"),
            _ => format!("Merge #{pr}?"),
        },
        recommended: Some(MERGE_NOW.to_owned()),
        why: None,
        evidence: confirm_evidence(&facts.head, method, ask),
        options: vec![MERGE_NOW.to_owned(), WAIT.to_owned()],
        notes: None,
        draft: None,
        merge: Some(merge_facts(pr, facts, method, ask, qa)),
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// What the MERGE? card on PR `pr` shows of `facts` (board 6.1): the head, the method, the
/// size of the change, the head's passed checks, who approved it, `ask`'s only-check flag (a
/// [`MergeAsk::Confirm`]; another reads as none) and `qa`.
#[must_use]
pub(crate) fn merge_facts(
    pr: u32,
    facts: &PrFacts,
    method: MergeMethod,
    ask: &MergeAsk,
    qa: Option<QaFacts>,
) -> MergeFacts {
    MergeFacts {
        pr,
        url: facts.url.clone(),
        head: facts.head.clone(),
        method,
        files: facts.changed_files,
        additions: facts.additions,
        deletions: facts.deletions,
        checks: facts.checks.pass,
        approved_by: facts.approved_on_head.clone(),
        only_check: matches!(
            ask,
            MergeAsk::Confirm {
                only_check: true,
                ..
            }
        ),
        qa,
    }
}

/// The evidence of [`confirm_choice`] at `head12`, by `method`, for `ask`: what a MERGE? card
/// says, so an open card whose words no longer hold is asked again ([`open_confirm_evidence`]).
#[must_use]
pub(crate) fn confirm_evidence(head12: &str, method: MergeMethod, ask: &MergeAsk) -> String {
    let (only_check, no_checks, nothing_tested) = match ask {
        MergeAsk::Confirm {
            only_check,
            no_checks,
            nothing_tested,
        } => (*only_check, *no_checks, *nothing_tested),
        MergeAsk::AfterConflictFix { nothing_tested } => (false, false, *nothing_tested),
        MergeAsk::MissingApprovals(_)
        | MergeAsk::NoReview
        | MergeAsk::CherryPick
        | MergeAsk::CheckHeld(_) => (false, false, false),
    };
    let lead = if no_checks {
        "No conflict on"
    } else {
        "All checks pass on"
    };
    let mut evidence = format!("{lead} {head12}. Method: {}.", method_text(method));
    if only_check {
        evidence.push_str(" You are the only check.");
    }
    if no_checks {
        evidence.push_str(" No checks ran.");
    }
    if nothing_tested {
        evidence.push(' ');
        evidence.push_str(checks::NOTHING_TESTED);
    }
    evidence
}

/// The evidence of Item `item`'s MERGE? card on `head12` that no answer was taken for (final
/// review 2): a [`confirm_choice`] asked under that head's id; none when there is none open.
#[must_use]
pub(crate) fn open_confirm_evidence<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    head12: &str,
) -> Option<&'a str> {
    open_confirm(state, inbox, item, head12).map(|(_, evidence)| evidence)
}

/// The id and the evidence of Item `item`'s MERGE? card on `head12` that no answer was taken
/// for; none when there is none open.
fn open_confirm<'a>(
    state: &'a HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    head12: &str,
) -> Option<(&'a QuestionId, &'a str)> {
    let base = ask_prefix(item, head12);
    state
        .questions
        .iter()
        .find_map(|(id, question)| match question {
            Question::Choice {
                evidence, options, ..
            } if is_merge_ask(id, question)
                && ask_base(id, item).as_deref() == Some(base.as_str())
                && options.iter().map(String::as_str).eq([MERGE_NOW, WAIT])
                && !answered(id, question, inbox) =>
            {
                Some((id, evidence.as_str()))
            }
            _ => None,
        })
}

/// The id of Item `item`'s open merge `choice` on `head12` that carries the card's facts and no
/// answer was taken for: MERGE?, or a question about an approval, a check or a conflict fix
/// (issue #134).
fn open_merge_choice(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    head12: &str,
) -> Option<QuestionId> {
    let base = ask_prefix(item, head12);
    state.questions.iter().find_map(|(id, question)| {
        (matches!(question, Question::Choice { merge: Some(_), .. })
            && is_merge_ask(id, question)
            && ask_base(id, item).as_deref() == Some(base.as_str())
            && !answered(id, question, inbox))
        .then(|| id.clone())
    })
}

/// Final review 1, issue #134: the open merge card of Item `item` on `head12` (MERGE?, the one
/// [`open_confirm_evidence`] reads, or a question about an approval, a check or a conflict fix)
/// takes the facts a later read of the same head brings in
/// place: the size of the change, the passed checks, who approved, and `qa`, where the Item's
/// manual QA stands now. Its id, its words and its method stay, so nothing is asked again and
/// no notify goes out; the card's evidence still decides a re-ask ([`confirm_evidence`]).
/// Whether the card changed.
pub(crate) fn refresh_open_confirm(
    state: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    facts: &PrFacts,
    qa: Option<QaFacts>,
) -> bool {
    let Some(id) = open_merge_choice(state, inbox, item, &facts.head) else {
        return false;
    };
    let Some(Question::Choice {
        merge: Some(shown), ..
    }) = state.questions.get_mut(&id)
    else {
        return false;
    };
    let fresh = MergeFacts {
        files: facts.changed_files,
        additions: facts.additions,
        deletions: facts.deletions,
        checks: facts.checks.pass,
        approved_by: facts.approved_on_head.clone(),
        qa,
        ..shown.clone()
    };
    if *shown == fresh {
        return false;
    }
    *shown = fresh;
    true
}

/// Whether the read before this one (`was`, the Item's PR as the store held it) found this
/// same head (`facts.head_oid`) with zero checks (G2 `na`, [`super::pr_facts::hud_of`]): a
/// zero-checks MERGE? is asked only then (final review 2), since a read just after a push may
/// see none while CI has not registered yet.
#[must_use]
pub(crate) fn no_checks_read_before(was: Option<&Pr>, facts: &PrFacts) -> bool {
    was.is_some_and(|pr| {
        pr.head.as_deref() == Some(facts.head_oid.as_str())
            && matches!(&pr.gates, Gates::Words(words) if words[1] == GateWord::Na)
    })
}

/// The line of a head that two reads found with zero checks ([`no_checks_read_before`] and
/// [`ran_no_checks`]): the repository runs no CI on it, so G2 `na` is no longer CI's move
/// (Ruling R47's bound). Written once per head.
#[must_use]
pub(crate) fn no_checks_line(head12: &str) -> String {
    format!("no checks ran on {head12}")
}

/// The line of a head that two reads found with zero checks while its `workflows` run on a
/// push to a PR (issue #152, `PrFacts::ci_workflows`): CI did not start, so G2 `na` is not a
/// repository with no CI. Written once per head, with the CI card ([`ci_card`]).
#[must_use]
pub(crate) fn ci_did_not_start_line(head12: &str, workflows: &[String]) -> String {
    format!(
        "CI did not start on {head12}: {} run on a push to a PR",
        workflows.join(", ")
    )
}

/// The lead of the CI card's id (issue #152): `ci-<item id>-<head12>`.
const CI_CARD_LEAD: &str = "ci-";

/// The CI card's option the user picks once they started CI themselves.
const STARTED_IT: &str = "I started it";

/// The CI card's option that leaves the PR to the user.
const LEAVE_IT_TO_ME: &str = "Leave it to me";

/// The CI card's option of an approved PR whose checks run past the hour: Jarvis waits on.
const WAIT_FOR_CI: &str = "Wait for CI";

/// Why the CI card asks (issue #152, `ci_start`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CiCause<'a> {
    /// CI did not start on a head whose workflows (these) run on a push to a PR, and Jarvis's
    /// own start (a close and reopen) did not start it, or could not run.
    DidNotStart(&'a [String]),
    /// An approved PR waited on CI for over an hour (`ci_start::APPROVED_WAIT`) and no check
    /// started.
    NoCheckForAnHour,
    /// An approved PR waited on CI for over an hour, its checks still running.
    RunForAnHour,
}

/// The CI card of Item `item` on PR #`number` at `head12` (issue #152), with its id, for its
/// `cause`: CI did not start on an open PR, or an approved PR waited on CI for over an hour, so
/// a person looks (closing and reopening the PR keeps its approvals). Asked once per head
/// ([`ci_card_asked`]), whatever its cause, so the PR never waits on CI unseen (none for an id
/// the rules refuse). Either answer is taken as is: the next read with checks goes on as any
/// read.
#[must_use]
pub(crate) fn ci_card(
    item: &ItemId,
    (number, head12): (u32, &str),
    cause: CiCause<'_>,
    now: &Timestamp,
) -> Option<(QuestionId, Question)> {
    let id = QuestionId::new(format!("{CI_CARD_LEAD}{}-{head12}", item.as_str())).ok()?;
    let start_it = format!("CI did not start on PR #{number}. Start it on GitHub?");
    let restart = "Close and reopen the PR (its approvals stay) or run the workflow again; \
                   Jarvis follows the checks once they start.";
    let (question, evidence, first) = match cause {
        CiCause::DidNotStart(workflows) => (
            start_it,
            format!(
                "No check started on {head12}, though {} run on a push to a PR. {restart}",
                workflows.join(", ")
            ),
            STARTED_IT,
        ),
        CiCause::NoCheckForAnHour => (
            start_it,
            format!(
                "PR #{number} is approved, and no check started on {head12} in over an hour. \
                 {restart}"
            ),
            STARTED_IT,
        ),
        CiCause::RunForAnHour => (
            format!(
                "PR #{number} is approved and its checks have run for over an hour. Look at \
                 them on GitHub?"
            ),
            format!(
                "The checks on {head12} started over an hour ago and have not ended. Jarvis \
                 follows them and goes on once they end."
            ),
            WAIT_FOR_CI,
        ),
    };
    let question = Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question,
        recommended: None,
        why: None,
        evidence,
        options: vec![first.to_owned(), LEAVE_IT_TO_ME.to_owned()],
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
    };
    Some((id, question))
}

/// Whether Item `item` was asked the CI card at `head12` (in the state or named by an answer
/// doc): it is asked once per head.
#[must_use]
pub(crate) fn ci_card_asked(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    head12: &str,
) -> bool {
    let id = format!("{CI_CARD_LEAD}{}-{head12}", item.as_str());
    let named = |question: &QuestionId| question.as_str() == id;
    state.questions.keys().any(named) || inbox.values().filter_map(InboxDoc::question).any(named)
}

/// A merge method in the Setup's words (`mergeMethod`).
fn method_text(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Squash => "squash",
        MergeMethod::Merge => "merge",
        MergeMethod::Rebase => "rebase",
    }
}

/// Whether Item `item` was asked a merge `choice` at `head12` (in the state or named by an
/// answer doc): it is asked once per head.
#[must_use]
pub(crate) fn asked_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    head12: &str,
) -> bool {
    let prefix = ask_prefix(item, head12);
    let named = |id: &QuestionId| {
        id.as_str()
            .strip_prefix(prefix.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    };
    state.questions.keys().any(named) || inbox.values().filter_map(InboxDoc::question).any(named)
}

/// The head (12 characters) the newest "Merge now" answer taken for Item `item` bound
/// (Ruling 3A-P4): read from its Question's id, so nothing else is stored.
#[must_use]
pub(crate) fn bound_head(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
) -> Option<String> {
    let lead = format!("{ASK_LEAD}{}-", item.as_str());
    state
        .questions
        .iter()
        .filter(|(id, question)| is_merge_ask(id, question))
        .filter_map(|(id, question)| {
            let head = ask_base(id, item)?.split_off(lead.len());
            let (doc_id, doc) = taken_answer_doc(id, question, inbox)?;
            let InboxDoc::Answer { answer, .. } = doc else {
                return None;
            };
            (merge_answer(answer, question) == MergeAnswer::MergeNow).then_some((doc_id, head))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, head)| head)
}

/// Whether the user answered a merge ask of Item `item` on `head12` with anything but "Merge
/// now" (a Wait, a cherry-pick `confirm`'s No): nothing asks again on that head, so the next move
/// is the user's (Ruling R47).
#[must_use]
pub(crate) fn waited_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    head12: &str,
) -> bool {
    let base = ask_prefix(item, head12);
    state
        .questions
        .iter()
        .filter(|(id, question)| {
            is_merge_ask(id, question) && ask_base(id, item).as_deref() == Some(base.as_str())
        })
        .any(|(id, question)| {
            matches!(
                taken_answer_doc(id, question, inbox),
                Some((_, InboxDoc::Answer { answer, .. }))
                    if merge_answer(answer, question) != MergeAnswer::MergeNow
            )
        })
}

/// What an answer to a merge `choice` asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MergeAnswer {
    /// "Merge now…" (a `confirm`'s Yes): the PR is read again, and the read merges at the
    /// bound head.
    MergeNow,
    /// "Wait…": nothing.
    Wait,
    /// A `confirm`'s No (the cherry-pick PR's, 3A-U1): the merge is left to the user.
    No,
    /// Neither: asked again under a new id.
    Other,
}

/// What `answer` to the merge Question `asked` asks: a `choice` by its options' leads, a
/// `confirm` by Yes or No.
#[must_use]
pub(crate) fn merge_answer(answer: &str, asked: &Question) -> MergeAnswer {
    let answer = answer.trim();
    if matches!(asked, Question::Confirm { .. }) {
        return match YesNo::read(answer) {
            Some(YesNo::Yes) => MergeAnswer::MergeNow,
            Some(YesNo::No) => MergeAnswer::No,
            None => MergeAnswer::Other,
        };
    }
    let leads = |lead: &str| {
        answer
            .get(..lead.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(lead))
    };
    if leads(MERGE_NOW) {
        MergeAnswer::MergeNow
    } else if leads(WAIT) {
        MergeAnswer::Wait
    } else {
        MergeAnswer::Other
    }
}

/// What the merge job's own read (`facts`, read just before the call) says of `order`.
#[must_use]
pub(crate) fn recheck(facts: &PrFacts, order: &MergeOrder) -> Recheck {
    if facts.head_oid != order.head {
        return Recheck::Moved;
    }
    // The step merged only past G4 on this head: the same head keeps it.
    let ready = readiness_with(
        facts,
        GateWord::Ok,
        order.settings,
        order.bound.as_deref(),
        order.without_reviewer,
    );
    match ready {
        Readiness::Ready => Recheck::Merge,
        Readiness::Ask(MergeAsk::Confirm {
            only_check: false,
            no_checks: false,
            ..
        }) if !order.merge_ask => Recheck::Merge,
        Readiness::Ask(_) | Readiness::Wait => Recheck::NotReady,
    }
}

// Task 13: after the merge (U17, 3A-U1).

/// The cherry-pick Worker's prompt (Ruling 3A-P8), names `merged branch reviewers`.
const CHERRY_PICK_PROMPT: &str = include_str!("../../prompts/cherry-pick.md");

/// The line of a cherry-pick PR that merged: the Item is `done`.
pub(crate) const CHERRY_PICK_MERGED: &str = "cherry-pick merged";

/// The lead of a "Part of" `choice`'s id.
const PART_OF_LEAD: &str = "part-of-";

/// The "Part of" `choice`'s option that closes the issue.
const CLOSE_IT: &str = "Close it";

/// The "Part of" `choice`'s option that leaves the issue open (recommended).
const LEAVE_IT_OPEN: &str = "Leave it open";

/// [`CHERRY_PICK_PROMPT`] filled: the merged PR's URL, the branch, the reviewers
/// (`worker::reviewers_text`; "none" when it leaves no one, the code owners GitHub requests
/// under CODEOWNERS, issue #8), the open cherry-pick PR's branch when there is one, and
/// `pr_template`, the worker prompt's PR text sentence. Like the worker prompt (P1 Task 8): the
/// agent commits only, and ends `READY: <sha>` with the PR text above; Jarvis pushes and opens
/// the PR (Task 10).
///
/// # Errors
///
/// [`TemplateError::Missing`] when the template holds a name with no value.
pub(crate) fn cherry_pick_prompt(
    merged: &str,
    branch: &str,
    reviewers: &PrReviewers,
    open: Option<&str>,
    pr_template: &str,
) -> Result<String, TemplateError> {
    let reviewers = match reviewers {
        PrReviewers::CodeOwners => CODE_OWNERS_OF_ITS_FILES,
        PrReviewers::Logins(logins) if logins.trim().is_empty() => "none",
        PrReviewers::Logins(logins) => logins,
    };
    let values: BTreeMap<&str, String> = [
        ("merged", merged.to_owned()),
        ("branch", branch.to_owned()),
        ("reviewers", reviewers.to_owned()),
        (
            "resume",
            open.map_or_else(|| "none".to_owned(), cherry_pick_resume),
        ),
        ("pr_template", pr_template.to_owned()),
    ]
    .into_iter()
    .collect();
    fill(CHERRY_PICK_PROMPT, &values)
}

/// The URL of PR #`number` of `repo` (`owner/name`).
#[must_use]
fn pr_url(repo: &str, number: u32) -> String {
    format!("https://github.com/{repo}/pull/{number}")
}

/// The branch `item`'s rating cherry-picks onto (the engine's checked `cherryPick`); none
/// when it names none.
#[must_use]
pub(crate) fn cherry_pick_branch_of(item: &Item) -> Option<&str> {
    item.rating
        .as_ref()
        .map(|rating| rating.cherry_pick.trim())
        .filter(|branch| !branch.is_empty())
}

/// The start of `item`'s cherry-pick Worker (Ruling 3A-P8): the PR `item.cherryPickOf`
/// names, onto its rating's branch. Derived from those two alone, so a `retry` or an
/// escalation starts the same Worker. None without both.
#[must_use]
pub(crate) fn cherry_pick_start(item: &Item) -> Option<StartKind> {
    let merged = item.cherry_pick_of?;
    Some(StartKind::CherryPick {
        merged: pr_url(&item.repo, merged),
        branch: cherry_pick_branch_of(item)?.to_owned(),
        open: item.pr.as_ref().and_then(|pr| pr.head_ref.clone()),
    })
}

/// The cherry-pick prompt's `{resume}` of a cherry-pick PR open on `branch` (3B-U3).
fn cherry_pick_resume(branch: &str) -> String {
    format!(
        "Your cherry-pick PR is open from the branch {branch}: commit on that branch; Jarvis \
         pushes it to the same PR."
    )
}

/// The line written when `item`'s cherry-pick of PR #`merged` onto `branch` starts, which
/// the HUD's panel reads for the branch: "cherry-pick of PR #<p> onto <branch>".
#[must_use]
pub(crate) fn cherry_pick_line(merged: u32, branch: &str) -> String {
    format!("cherry-pick of PR #{merged} onto {branch}")
}

/// The line of a cherry-pick PR whose merge is the user's (`cherryPickMerge: never`, or a
/// No under `ask`): "cherry-pick PR #<q> left to you". The Item is `done`.
#[must_use]
pub(crate) fn left_to_you(number: u32) -> String {
    format!("cherry-pick PR #{number} left to you")
}

/// Whether `line` is a [`left_to_you`] line, of any cherry-pick PR.
#[must_use]
pub(crate) fn is_left_to_you(line: &str) -> bool {
    line.strip_prefix("cherry-pick PR #")
        .and_then(|rest| rest.strip_suffix(" left to you"))
        .is_some_and(|number| number.parse::<u32>().is_ok())
}

/// The `confirm` "Merge the cherry-pick PR #<q> onto <branch>?" (3A-U1, `cherryPickMerge:
/// ask`), asked once its PR is ready, under the head-bound id [`ask_prefix`]: its Yes
/// merges at that head, its No leaves it to the user.
#[must_use]
pub(crate) fn cherry_pick_confirm(
    item: &ItemId,
    number: u32,
    branch: &str,
    head12: &str,
    now: &Timestamp,
) -> Question {
    Question::Confirm {
        item: Some(item.clone()),
        repo: None,
        question: format!("Merge the cherry-pick PR #{number} onto {branch}?"),
        recommended: Some(YES.to_owned()),
        why: None,
        evidence: format!("its gates pass on {head12}"),
        options: YesNo::options(),
        draft: None,
        items: None,
        window: None,
        asked_at: now.clone(),
    }
}

/// The line of the card moved to the done Status `done`: "moved to <done>".
#[must_use]
pub(crate) fn moved_to(done: &str) -> String {
    format!("moved to {done}")
}

/// The line of the card move to `done` the write guard held: "would move to <done>".
#[must_use]
pub(crate) fn would_move_to(done: &str) -> String {
    format!("would move to {done}")
}

/// The line of a card move to `done` that failed: "could not move to <done>: <reason>";
/// `retry` sends it again.
#[must_use]
pub(crate) fn could_not_move_to(done: &str, reason: &str) -> String {
    format!("could not move to {done}: {reason}")
}

/// Whether `item`'s card move to `done` landed since `since` (the Run's `beganAt`; none
/// reads every line): its [`moved_to`] line, or its [`would_move_to`] line while the guard is
/// on (`guarded`, Ruling 3B-P3: without it the held move is sent).
#[must_use]
pub(crate) fn move_landed(item: &Item, done: &str, since: Option<u64>, guarded: bool) -> bool {
    let moved = moved_to(done);
    let would = would_move_to(done);
    item.lines_since(since)
        .any(|line| (line == moved || line == would) && guard::holds(line, guarded))
}

/// Whether `item`'s newest card move to `done` since `since` failed: a
/// [`could_not_move_to`] line with no landed line after it (`retry` sends it again); a
/// [`would_move_to`] line is landed only while the guard is on (`guarded`).
#[must_use]
pub(crate) fn move_failed(item: &Item, done: &str, since: Option<u64>, guarded: bool) -> bool {
    let failed = format!("could not move to {done}: ");
    let moved = moved_to(done);
    let would = would_move_to(done);
    item.lines_since(since)
        .rev()
        .filter(|line| guard::holds(line, guarded))
        .find(|line| line.starts_with(&failed) || *line == moved || *line == would)
        .is_some_and(|line| line.starts_with(&failed))
}

/// What the delete of a merged PR's head branch came to (P2 Task 9, `work::publish`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchDeletion {
    /// GitHub deleted it.
    Deleted,
    /// The write guard held it; nothing was sent.
    Guarded,
    /// The repository deletes head branches on merge itself (`deleteBranchOnMerge`): no write.
    DeletesOnMerge,
    /// The branch is gone already: no write.
    Gone,
    /// An open PR is based on the branch (Ruling R39: a delete would close it): kept.
    BasedOn {
        /// That PR's number.
        pr: u32,
    },
    /// The branch's head is not the merged PR's head any more: kept, with what came after.
    Moved,
    /// It is the repository's default branch: kept.
    IsDefault,
}

/// The head branch of Item `item`'s merged PR the engine deletes (P2 Task 9), with the merged
/// head (full oid) it must still be at: a PR the engine opened (its "PR #<p> opened: " line, in
/// any Run), from a branch of the repository itself (no fork), whose branch is the Item's own
/// engine-made branch ([`super::publish::own_branch`], as the replace card's Ruling R40) and
/// whose branch and head the facts read; none for any other, so a branch a person made (a
/// resumed Item's taken PR, Ruling R44) is never deleted.
#[must_use]
pub(crate) fn head_to_delete(item: &Item) -> Option<(&str, &str)> {
    let pr = item.pr.as_ref().filter(|pr| !pr.fork)?;
    if !super::follow::is_own(item, None) {
        return None;
    }
    let branch = pr.head_ref.as_deref().filter(|branch| !branch.is_empty())?;
    if super::publish::own_branch(item).as_deref() != Some(branch) {
        return None;
    }
    let head = pr.head.as_deref().filter(|head| !head.is_empty())?;
    Some((branch, head))
}

/// The line of what the delete of the branch `branch` came to: "deleted the branch <b>",
/// "would delete the branch <b>" under the write guard, "the repository deletes the branch <b>
/// on merge", "the branch <b> is gone already", "kept the branch <b>: PR #<n> is based on it",
/// "kept the branch <b>: it moved after the merge", "kept the branch <b>: it is the default
/// branch", or "could not delete the branch <b>: <reason>".
#[must_use]
pub(crate) fn deletion_line(branch: &str, outcome: &Result<BranchDeletion, String>) -> String {
    match outcome {
        Ok(BranchDeletion::Deleted) => format!("deleted the branch {branch}"),
        Ok(BranchDeletion::Guarded) => would_delete(branch),
        Ok(BranchDeletion::DeletesOnMerge) => {
            format!("the repository deletes the branch {branch} on merge")
        }
        Ok(BranchDeletion::Gone) => format!("the branch {branch} is gone already"),
        Ok(BranchDeletion::BasedOn { pr }) => {
            format!("{}PR #{pr} is based on it", kept(branch))
        }
        Ok(BranchDeletion::Moved) => format!("{}it moved after the merge", kept(branch)),
        Ok(BranchDeletion::IsDefault) => format!("{}it is the default branch", kept(branch)),
        Err(reason) => format!("{}{reason}", could_not_delete(branch)),
    }
}

/// The lead of a kept branch's line: "kept the branch <b>: ".
fn kept(branch: &str) -> String {
    format!("kept the branch {branch}: ")
}

/// "would delete the branch <b>".
fn would_delete(branch: &str) -> String {
    format!("would delete the branch {branch}")
}

/// The lead of a failed delete's line: "could not delete the branch <b>: ".
fn could_not_delete(branch: &str) -> String {
    format!("could not delete the branch {branch}: ")
}

/// The fixed lines of a delete of `branch` that landed (a kept one is known by its lead).
fn landed_lines(branch: &str) -> [String; 4] {
    [
        BranchDeletion::Deleted,
        BranchDeletion::Guarded,
        BranchDeletion::DeletesOnMerge,
        BranchDeletion::Gone,
    ]
    .map(|outcome| deletion_line(branch, &Ok(outcome)))
}

/// Whether `line` is a landed line of the delete of `branch`: one of `landed`, or a kept one.
fn is_landed(landed: &[String], branch: &str, line: &str) -> bool {
    landed.iter().any(|known| known == line) || line.starts_with(&kept(branch))
}

/// Whether the delete of `branch` on `item` landed in any Run: a line of
/// [`deletion_line`] but a failure's, its "would delete" one only while the guard is on
/// (`guarded`).
#[must_use]
pub(crate) fn delete_landed(item: &Item, branch: &str, guarded: bool) -> bool {
    let landed = landed_lines(branch);
    item.lines_since(None)
        .any(|line| is_landed(&landed, branch, line) && guard::holds(line, guarded))
}

/// Whether the newest delete of `branch` on `item` failed: a "could not delete" line with no
/// landed line after it (`retry` sends it again).
#[must_use]
pub(crate) fn delete_failed(item: &Item, branch: &str, guarded: bool) -> bool {
    let failed = could_not_delete(branch);
    let landed = landed_lines(branch);
    item.lines_since(None)
        .rev()
        .filter(|line| guard::holds(line, guarded))
        .find(|line| line.starts_with(&failed) || is_landed(&landed, branch, line))
        .is_some_and(|line| line.starts_with(&failed))
}

/// The id of Item `item`'s "Part of" `choice` for PR #`number`: `part-of-<item id>-<p>`.
#[must_use]
pub(crate) fn part_of_prefix(item: &ItemId, number: u32) -> String {
    format!("{PART_OF_LEAD}{}-{number}", item.as_str())
}

/// Whether Item `item` was asked the "Part of" `choice` for PR #`number` (in the state or
/// named by an answer doc): it is asked once per PR.
#[must_use]
pub(crate) fn part_of_asked(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    item: &ItemId,
    number: u32,
) -> bool {
    let prefix = part_of_prefix(item, number);
    let named = |id: &QuestionId| {
        id.as_str()
            .strip_prefix(prefix.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    };
    state.questions.keys().any(named) || inbox.values().filter_map(InboxDoc::question).any(named)
}

/// Whether `question` (id `id`) is a "Part of" `choice`.
#[must_use]
pub(crate) fn is_part_of(id: &QuestionId, question: &Question) -> bool {
    matches!(question, Question::Choice { .. }) && id.as_str().starts_with(PART_OF_LEAD)
}

/// The "Part of" `choice` (spec "The merge"): PR #`number` merged but does not close the
/// Item's issue #`n`; the app never closes it alone.
#[must_use]
pub(crate) fn part_of_choice(item: &ItemId, number: u32, n: u32, now: &Timestamp) -> Question {
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question: format!("PR #{number} merged, but #{n} stays open (Part of). Close #{n}?"),
        recommended: Some(LEAVE_IT_OPEN.to_owned()),
        why: None,
        evidence: format!("PR #{number} does not close #{n}"),
        options: vec![LEAVE_IT_OPEN.to_owned(), CLOSE_IT.to_owned()],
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

/// What an answer to a "Part of" `choice` asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartOfAnswer {
    /// "Close it": the issue is closed.
    Close,
    /// "Leave it open": nothing.
    Leave,
    /// Neither: asked again under a new id.
    Other,
}

/// What `answer` to a "Part of" `choice` asks.
#[must_use]
pub(crate) fn part_of_answer(answer: &str) -> PartOfAnswer {
    let answer = answer.trim();
    if answer.eq_ignore_ascii_case(CLOSE_IT) {
        PartOfAnswer::Close
    } else if answer.eq_ignore_ascii_case(LEAVE_IT_OPEN) {
        PartOfAnswer::Leave
    } else {
        PartOfAnswer::Other
    }
}

/// The line of an issue the app closed: "closed #<n>".
#[must_use]
pub(crate) fn closed_issue(n: u32) -> String {
    format!("closed #{n}")
}

/// The line of an issue close the write guard held: "would close #<n>".
#[must_use]
pub(crate) fn would_close(n: u32) -> String {
    format!("would close #{n}")
}

/// The line of an issue close that failed: "could not close #<n>: <reason>"; `retry`
/// sends it again.
#[must_use]
pub(crate) fn could_not_close(n: u32, reason: &str) -> String {
    format!("could not close #{n}: {reason}")
}

/// Whether `item`'s newest close of #`n` failed: a [`could_not_close`] line with no
/// [`closed_issue`] line after it, nor a [`would_close`] line while the guard is on
/// (`guarded`).
#[must_use]
pub(crate) fn close_failed(item: &Item, n: u32, guarded: bool) -> bool {
    let failed = format!("could not close #{n}: ");
    let closed = closed_issue(n);
    let would = would_close(n);
    item.history
        .values()
        .rev()
        .filter(|line| guard::holds(line, guarded))
        .find(|line| line.starts_with(&failed) || **line == closed || **line == would)
        .is_some_and(|line| line.starts_with(&failed))
}

/// Whether a close of `item`'s issue #`n` landed: its [`closed_issue`] line, or its
/// [`would_close`] line while the guard is on (`guarded`, Ruling 3B-P3).
#[must_use]
pub(crate) fn close_landed(item: &Item, n: u32, guarded: bool) -> bool {
    let closed = closed_issue(n);
    let would = would_close(n);
    item.history
        .values()
        .any(|line| (*line == closed || *line == would) && guard::holds(line, guarded))
}

/// `a`, `a and b`, `a, b and c`.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::flow::FollowSettings;
    use crate::domain::item::History;
    use crate::domain::pr_facts::examples::read_of_case;
    use crate::domain::pr_facts::{CheckCounts, PrRead};
    use crate::domain::question::QaState;

    fn open(name: &str) -> PrFacts {
        match read_of_case(name) {
            PrRead::Open(facts) => *facts,
            other => panic!("{other:?}"),
        }
    }

    fn defaults() -> FollowSettings {
        FollowSettings::defaults()
    }

    fn under(missing: MissingApprovals) -> FollowSettings {
        FollowSettings {
            missing_approvals: missing,
            ..FollowSettings::defaults()
        }
    }

    fn confirm(only_check: bool, no_checks: bool) -> Readiness {
        Readiness::Ask(MergeAsk::Confirm {
            only_check,
            no_checks,
            nothing_tested: false,
        })
    }

    /// Issue #141: GitHub requires a review and nobody is asked for one. Its rule holds the
    /// merge: not Jarvis's rules, not a bound head. Only the user's "Merge without a reviewer"
    /// on that head asks MERGE? ("You are the only check."), and its "Merge now" merges, GitHub
    /// then deciding by its own rule.
    #[test]
    fn a_required_review_nobody_is_asked_waits_until_the_user_merges_without_a_reviewer() {
        let facts = open("no review and no request");
        assert_eq!(facts.review, Some(ReviewDecision::ReviewRequired));
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), None),
            Readiness::Wait
        );
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Wait,
            "a bound head does not lift GitHub's rule by itself"
        );

        let without =
            |bound: Option<&str>| readiness_with(&facts, GateWord::Na, defaults(), bound, true);
        assert_eq!(without(None), confirm(true, false));
        assert_eq!(
            without(Some("aaaaaaaaaaaa")),
            confirm(true, false),
            "a Merge now on another head binds nothing here"
        );
        assert_eq!(without(Some(&facts.head)), Readiness::Ready);
    }

    /// Issue #141: "Merge without a reviewer" waives the review and nothing else: an open
    /// thread, requested changes, a conflict or a draft still hold the merge, and an approval
    /// of the head is the merge rule's own.
    #[test]
    fn merging_without_a_reviewer_waives_only_the_review() {
        let without = |facts: &PrFacts| {
            readiness_with(facts, GateWord::Na, defaults(), Some(&facts.head), true)
        };
        let base = open("no review and no request");
        assert_eq!(without(&base), Readiness::Ready);

        let mut thread = base.clone();
        thread.unresolved = vec!["reviewer-a".to_owned()];
        assert_eq!(without(&thread), Readiness::Wait);
        let mut changes = base.clone();
        changes.changes_requested = vec!["reviewer-a".to_owned()];
        assert_eq!(without(&changes), Readiness::Wait);
        let mut draft = base.clone();
        draft.draft = true;
        assert_eq!(without(&draft), Readiness::Wait);
        let mut conflict = base.clone();
        conflict.mergeable = Mergeable::Conflicting;
        assert_eq!(without(&conflict), Readiness::Wait);
        let mut red = base;
        red.gates[1] = false;
        red.checks.fail = 1;
        assert_eq!(without(&red), Readiness::Wait);
    }

    /// Issue #141: the merge job's own read honours the same waiver (`MergeOrder`).
    #[test]
    fn the_jobs_read_merges_a_waived_review_only_when_its_order_says_so() {
        let facts = open("no review and no request");
        let bound = order(&facts, Some(&facts.head));
        assert_eq!(recheck(&facts, &bound), Recheck::NotReady);
        let waived = MergeOrder {
            without_reviewer: true,
            ..bound
        };
        assert_eq!(recheck(&facts, &waived), Recheck::Merge);
    }

    /// Spec §5.6: MERGE? is asked on every ready head; nothing merges unasked.
    #[test]
    fn a_ready_pr_asks_before_it_merges() {
        let facts = open("ready to merge");
        for design in [GateWord::Na, GateWord::Ok] {
            assert_eq!(
                readiness(&facts, design, defaults(), None),
                confirm(false, false),
                "{design:?}"
            );
        }
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some("aaaaaaaaaaaa")),
            confirm(false, false),
            "a Merge now on another head binds nothing here"
        );
    }

    #[test]
    fn a_bound_head_is_ready() {
        let facts = open("ready to merge");
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Ready
        );
    }

    /// No review decision, no approval on the head, nobody awaited: the user is the only
    /// check (spec §5.6), never a merge without the bound head.
    #[test]
    fn a_pr_with_no_reviewers_asks_and_says_you_are_the_only_check() {
        let mut facts = open("review null with an approval");
        facts.approved_on_head.clear();
        facts.human_reviews = 0;
        for missing in [
            MissingApprovals::Ask,
            MissingApprovals::Wait,
            MissingApprovals::GithubRules,
        ] {
            assert_eq!(
                readiness(&facts, GateWord::Na, under(missing), None),
                confirm(true, false),
                "{missing:?}"
            );
        }
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Ready
        );
        let mut awaited = facts.clone();
        awaited.awaiting = vec!["reviewer-b".to_owned()];
        assert_eq!(
            readiness(&awaited, GateWord::Na, defaults(), None),
            Readiness::Wait,
            "a reviewer still awaited"
        );
        let mut blocked = facts;
        blocked.merge_state = MergeStateStatus::Blocked;
        blocked.gates[0] = false;
        assert_eq!(
            readiness(&blocked, GateWord::Na, defaults(), None),
            Readiness::Wait,
            "GitHub's rules block it"
        );
    }

    /// A complete rollup with zero checks (spec §5.6): asked with "No checks ran.", never
    /// a merge without the bound head.
    #[test]
    fn a_pr_with_no_checks_asks_and_says_no_checks_ran() {
        let facts = open("no checks yet");
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), None),
            confirm(false, true)
        );
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Ready
        );
        let mut alone = facts;
        alone.review = None;
        alone.approved_on_head.clear();
        alone.gates[2] = false;
        assert_eq!(
            readiness(&alone, GateWord::Na, defaults(), None),
            confirm(true, true),
            "no reviewer and no checks"
        );
    }

    #[test]
    fn a_running_or_red_check_asks_nothing() {
        for case in ["red and pending checks", "101 checks (truncated)"] {
            let facts = open(case);
            assert_eq!(
                readiness(&facts, GateWord::Na, defaults(), None),
                Readiness::Wait,
                "{case}"
            );
            assert_eq!(
                readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
                Readiness::Wait,
                "{case}: bound"
            );
        }
    }

    fn ask(only_check: bool, no_checks: bool) -> MergeAsk {
        MergeAsk::Confirm {
            only_check,
            no_checks,
            nothing_tested: false,
        }
    }

    /// "ready to merge" as PR #120 with 12 green checks and a change of 5 files, +182 −12.
    fn pr_120() -> PrFacts {
        let mut facts = open("ready to merge");
        facts.url = "https://github.com/acme/demo/pull/120".to_owned();
        facts.checks.pass = 12;
        facts.changed_files = 5;
        facts.additions = 182;
        facts.deletions = 12;
        facts
    }

    /// Task 12, board 6.1: the card carries the four lines' facts and the change's size.
    #[test]
    fn the_merge_card_carries_its_facts() {
        let item = ItemId::new("acme-demo-206").unwrap();
        let now = Timestamp::from_epoch_millis(1_000);
        let card = confirm_choice(
            &item,
            120,
            &pr_120(),
            MergeMethod::Squash,
            &ask(false, false),
            Some(QaFacts {
                state: QaState::Passed,
                round: 2,
            }),
            &now,
        );
        let Question::Choice { merge, .. } = &card else {
            panic!("{card:?}");
        };
        assert_eq!(
            merge.as_ref(),
            Some(&MergeFacts {
                pr: 120,
                url: "https://github.com/acme/demo/pull/120".to_owned(),
                head: "a1b2c3d4e5f6".to_owned(),
                method: MergeMethod::Squash,
                files: 5,
                additions: 182,
                deletions: 12,
                checks: 12,
                approved_by: vec!["reviewer-a".to_owned()],
                only_check: false,
                qa: Some(QaFacts {
                    state: QaState::Passed,
                    round: 2,
                }),
            })
        );
    }

    /// The HUD's history reads these leads (`historyWords.ts`, Ruling 2-R6) from the shared
    /// `fixtures/hud-lines.json`, as the Run report reads `merged`.
    #[test]
    fn the_history_leads_are_the_engines() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["movedTo"], moved_to(""));
        assert_eq!(
            format!("{}108", lines["closedIssue"].as_str().unwrap()),
            closed_issue(108)
        );
        assert!(could_not_move_to("Done", "x").starts_with(lines["couldNot"].as_str().unwrap()));
        assert!(could_not_close(108, "x").starts_with(lines["couldNot"].as_str().unwrap()));
    }

    /// Board 6.1's variant: a repository with no reviewer and a head with no checks.
    #[test]
    fn with_no_reviewer_and_no_checks_the_facts_say_so() {
        let item = ItemId::new("acme-demo-31").unwrap();
        let now = Timestamp::from_epoch_millis(1_000);
        let mut alone = open("no checks yet");
        alone.review = None;
        alone.approved_on_head.clear();
        let card = confirm_choice(
            &item,
            58,
            &alone,
            MergeMethod::Rebase,
            &ask(true, true),
            None,
            &now,
        );
        let Question::Choice {
            merge: Some(facts), ..
        } = &card
        else {
            panic!("{card:?}");
        };
        assert!(facts.only_check);
        assert_eq!(facts.checks, 0);
        assert_eq!(facts.approved_by, Vec::<String>::new());
        assert_eq!(facts.method, MergeMethod::Rebase);
        assert_eq!(facts.qa, None);
    }

    /// Task 12: the facts change none of the card's words, so the re-ask rule
    /// (`open_confirm_evidence`) reads the same evidence as before.
    #[test]
    fn the_cards_words_are_unchanged() {
        let item = ItemId::new("acme-demo-12").unwrap();
        let now = Timestamp::from_epoch_millis(1_000);
        let facts = open("ready to merge");
        let card = confirm_choice(
            &item,
            12,
            &facts,
            MergeMethod::Squash,
            &ask(false, false),
            None,
            &now,
        );
        let Question::Choice {
            item: asked_item,
            repo,
            question,
            recommended,
            evidence,
            options,
            draft,
            clean_up,
            asked_at,
            ..
        } = &card
        else {
            panic!("{card:?}");
        };
        assert_eq!(asked_item.as_ref(), Some(&item));
        assert_eq!(repo, &None);
        assert_eq!(question, "Merge #12?");
        assert_eq!(recommended.as_deref(), Some("Merge now"));
        assert_eq!(evidence, "All checks pass on a1b2c3d4e5f6. Method: squash.");
        assert_eq!(options, &["Merge now", "Wait"]);
        assert_eq!(draft, &None);
        assert_eq!(clean_up, &None);
        assert_eq!(asked_at, &now);
        let evidence = |method, only_check, no_checks| {
            let Question::Choice { evidence, .. } = confirm_choice(
                &item,
                12,
                &facts,
                method,
                &ask(only_check, no_checks),
                Some(QaFacts {
                    state: QaState::Open,
                    round: 3,
                }),
                &now,
            ) else {
                panic!()
            };
            evidence
        };
        assert_eq!(
            evidence(MergeMethod::Rebase, true, false),
            "All checks pass on a1b2c3d4e5f6. Method: rebase. You are the only check."
        );
        assert_eq!(
            evidence(MergeMethod::Merge, false, true),
            "No conflict on a1b2c3d4e5f6. Method: merge. No checks ran."
        );
        assert_eq!(
            evidence(MergeMethod::Squash, true, true),
            "No conflict on a1b2c3d4e5f6. Method: squash. You are the only check. No checks ran."
        );
        assert_eq!(merge_answer("Merge now", &card), MergeAnswer::MergeNow);
        assert_eq!(merge_answer("Wait", &card), MergeAnswer::Wait);
    }

    #[test]
    fn a_design_check_that_runs_or_differs_holds_the_merge() {
        let facts = open("ready to merge");
        for word in [GateWord::Run, GateWord::Differs] {
            assert_eq!(
                readiness(&facts, word, defaults(), None),
                Readiness::Wait,
                "{word:?}"
            );
        }
    }

    #[test]
    fn a_check_in_flight_or_red_holds_the_merge() {
        for case in ["red and pending checks", "101 checks (truncated)"] {
            assert_eq!(
                readiness(&open(case), GateWord::Na, defaults(), None),
                Readiness::Wait,
                "{case}"
            );
        }
    }

    /// `facts` as GitHub reads a PR whose red check `lint` is not required.
    fn unstable(facts: &mut PrFacts) {
        facts.merge_state = MergeStateStatus::Unstable;
        facts.failing = vec!["lint".to_owned()];
        facts.checks.fail = 1;
        facts.gates[1] = false;
    }

    /// Issue #134: a red check GitHub does not require asks the user; a "Merge now" bound to the
    /// head merges; nothing asks while a check runs, on a draft or a PR with no review yet.
    #[test]
    fn a_red_check_github_does_not_require_asks_and_a_bound_head_merges() {
        let mut facts = open("ready to merge");
        unstable(&mut facts);
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), None),
            Readiness::Ask(MergeAsk::CheckHeld(vec!["lint".to_owned()]))
        );
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some("aaaaaaaaaaaa")),
            Readiness::Ask(MergeAsk::CheckHeld(vec!["lint".to_owned()])),
            "another head's answer binds nothing"
        );
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Ready
        );
        let mut running = facts.clone();
        running.checks.pending = 1;
        let mut draft = facts.clone();
        draft.draft = true;
        let mut unreviewed = facts.clone();
        unreviewed.gates[2] = false;
        let mut conflicting = facts;
        conflicting.mergeable = Mergeable::Conflicting;
        for (why, facts) in [
            ("a check runs", running),
            ("a draft", draft),
            ("no approval", unreviewed),
            ("a conflict", conflicting),
        ] {
            assert_eq!(
                readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
                Readiness::Wait,
                "{why}"
            );
        }
    }

    /// `BLOCKED` waits, with the reviews done or not, a check red or not: the engine cannot tell a
    /// required check that never reported from a merge queue or another branch rule, and GitHub
    /// refuses a merge there, so no question offers one (issue #134, narrowed).
    #[test]
    fn a_blocked_pr_waits_and_asks_nothing() {
        let mut facts = open("ready to merge");
        facts.merge_state = MergeStateStatus::Blocked;
        facts.gates[0] = false;
        let mut red = facts.clone();
        red.failing = vec!["lint".to_owned()];
        red.gates[1] = false;
        let mut none_ran = facts.clone();
        none_ran.checks = CheckCounts::default();
        for (why, facts) in [
            ("reviews done", facts),
            ("a check red", red),
            ("no checks", none_ran),
        ] {
            for bound in [None, Some(facts.head.as_str())] {
                assert_eq!(
                    readiness(&facts, GateWord::Na, defaults(), bound),
                    Readiness::Wait,
                    "{why} {bound:?}"
                );
            }
        }
    }

    #[test]
    fn the_check_choices_name_the_check_and_carry_the_cards_facts() {
        let item = ItemId::new("acme-demo-15").unwrap();
        let now = Timestamp::from_epoch_millis(0);
        let ask = |red: &[&str]| {
            let red: Vec<String> = red.iter().map(|name| (*name).to_owned()).collect();
            check_held_choice(&item, &red, approved_facts(31, "313131313131"), &now)
        };
        let Question::Choice {
            question,
            options,
            recommended,
            evidence,
            merge,
            ..
        } = ask(&["lint"])
        else {
            panic!()
        };
        assert_eq!(question, "Merge #31 with lint red?");
        assert_eq!(options, ["Wait", "Merge now"]);
        assert_eq!(recommended.as_deref(), Some("Wait"));
        assert_eq!(
            evidence,
            "lint red on 313131313131; GitHub does not require it."
        );
        assert_eq!(merge.map(|facts| facts.pr), Some(31));
        let question = |red: &[&str]| match ask(red) {
            Question::Choice { question, .. } => question,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            question(&["lint", "build"]),
            "Merge #31 with lint and build red?"
        );
        assert_eq!(
            question(&["a", "b", "c", "d"]),
            "Merge #31 with 4 checks red?"
        );
    }

    #[test]
    fn a_stale_approval_waits_and_never_merges() {
        let facts = open("an approval on an older head (stale)");
        for missing in [
            MissingApprovals::Ask,
            MissingApprovals::Wait,
            MissingApprovals::GithubRules,
        ] {
            assert_eq!(
                readiness(&facts, GateWord::Na, under(missing), Some(&facts.head)),
                Readiness::Wait,
                "{missing:?}"
            );
        }
    }

    #[test]
    fn missing_approvals_ask_names_who() {
        let facts = open("waits only for two reviewers");
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), None),
            Readiness::Ask(MergeAsk::MissingApprovals(vec![
                "reviewer-b".to_owned(),
                "reviewer-c".to_owned()
            ]))
        );
    }

    /// Issue #128: an approved, `CLEAN` PR whose one approval is of an older head no longer
    /// waits forever: it asks "Merge without the approval of reviewer-a?", and a Merge now
    /// bound to its head merges it.
    #[test]
    fn an_approved_clean_pr_with_a_stale_approval_asks_about_the_missing_approval() {
        let PrRead::Open(stale) = crate::domain::pr_facts::examples::read_of_edited_case(
            "an approval on an older head (stale)",
            |pr| pr["reviewDecision"] = json!("APPROVED"),
        ) else {
            panic!("not open");
        };

        assert_eq!(
            readiness(&stale, GateWord::Na, defaults(), None),
            Readiness::Ask(MergeAsk::MissingApprovals(vec!["reviewer-a".to_owned()]))
        );
        assert_eq!(
            readiness(&stale, GateWord::Na, defaults(), Some(&stale.head)),
            Readiness::Ready
        );
    }

    #[test]
    fn a_merge_now_bound_to_the_head_is_ready_and_to_another_head_asks() {
        let facts = open("waits only for one requested reviewer");
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Ready
        );
        assert!(matches!(
            readiness(&facts, GateWord::Na, defaults(), Some("aaaaaaaaaaaa")),
            Readiness::Ask(_)
        ));
    }

    #[test]
    fn missing_approvals_wait_never_asks() {
        let facts = open("waits only for one requested reviewer");
        assert_eq!(
            readiness(&facts, GateWord::Na, under(MissingApprovals::Wait), None),
            Readiness::Wait
        );
    }

    #[test]
    fn github_rules_asks_on_clean_with_one_approval_and_never_without_one() {
        let rules = under(MissingApprovals::GithubRules);
        let mut facts = open("waits only for one requested reviewer");
        assert_eq!(
            readiness(&facts, GateWord::Na, rules, None),
            confirm(false, false)
        );
        assert_eq!(
            readiness(&facts, GateWord::Na, rules, Some(&facts.head)),
            Readiness::Ready
        );
        facts.merge_state = MergeStateStatus::Blocked;
        assert_eq!(
            readiness(&facts, GateWord::Na, rules, None),
            Readiness::Wait,
            "not CLEAN"
        );
        for none in ["no review and no request", "a team requested"] {
            assert_eq!(
                readiness(&open(none), GateWord::Na, rules, None),
                Readiness::Wait,
                "{none}"
            );
        }
    }

    #[test]
    fn review_null_with_an_approval_asks_never_merges() {
        let facts = open("review null with an approval");
        for missing in [
            MissingApprovals::Ask,
            MissingApprovals::Wait,
            MissingApprovals::GithubRules,
        ] {
            assert_eq!(
                readiness(&facts, GateWord::Na, under(missing), None),
                Readiness::Ask(MergeAsk::NoReview),
                "{missing:?}"
            );
        }
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Ready,
            "bound to the head"
        );
    }

    #[test]
    fn review_null_with_another_reviewer_awaited_waits() {
        // A reviewer in `awaiting` holds it, however many others approved.
        let mut facts = open("review null with an approval");
        facts.awaiting = vec!["reviewer-b".to_owned()];
        for missing in [
            MissingApprovals::Ask,
            MissingApprovals::Wait,
            MissingApprovals::GithubRules,
        ] {
            assert_eq!(
                readiness(&facts, GateWord::Na, under(missing), None),
                Readiness::Wait,
                "{missing:?}"
            );
        }
    }

    #[test]
    fn unknown_mergeable_never_merges() {
        let facts = open("mergeable UNKNOWN just after a push");
        assert_eq!(
            readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
            Readiness::Wait
        );
        let mut waits = open("waits only for one requested reviewer");
        waits.mergeable = Mergeable::Unknown;
        assert_eq!(
            readiness(
                &waits,
                GateWord::Na,
                under(MissingApprovals::GithubRules),
                Some(&waits.head)
            ),
            Readiness::Wait
        );
    }

    #[test]
    fn a_draft_or_a_conflict_never_merges() {
        for case in ["a draft", "a conflict (DIRTY)"] {
            let facts = open(case);
            assert_eq!(
                readiness(&facts, GateWord::Na, defaults(), Some(&facts.head)),
                Readiness::Wait,
                "{case}"
            );
        }
    }

    /// The merge method of a flow whose step 13 the old rows `rows` say, as the repository
    /// allows it.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the tests pass a `json!` literal, which reads best by value"
    )]
    fn method(rows: serde_json::Value, allowed: MergeMethods) -> Result<MergeMethod, String> {
        let flow = crate::domain::flow::moved::flow_of_rows(&rows);
        method_of(flow.merge_method(), allowed)
    }

    fn allows(squash: bool, merge: bool, rebase: bool) -> MergeMethods {
        MergeMethods {
            squash,
            merge,
            rebase,
        }
    }

    /// The Setup's merge method row, when the repository allows it, else the one allowed.
    #[test]
    fn the_merge_method_comes_from_the_setup() {
        assert_eq!(
            method(json!({}), allows(true, true, true)),
            Ok(MergeMethod::Squash),
            "the default Setup's squash"
        );
        assert_eq!(
            method(json!({"mergeMethod": "rebase"}), allows(true, true, true)),
            Ok(MergeMethod::Rebase)
        );
        assert_eq!(
            method(json!({"mergeMethod": "squash"}), allows(false, true, false)),
            Ok(MergeMethod::Merge),
            "the one allowed"
        );
        assert_eq!(
            method(json!({"mergeMethod": "squash"}), allows(false, true, true)),
            Err(
                "no merge method: squash is not allowed here and merge and rebase leave a choice"
                    .to_owned()
            )
        );
        assert_eq!(
            method(json!({"mergeMethod": "merge"}), allows(false, false, false)),
            Err("no merge method: merge is not allowed here and no method is allowed".to_owned())
        );
    }

    #[test]
    fn the_refused_head_is_the_newest_refusals_until_a_retry() {
        let mut item: Item =
            serde_json::from_str(include_str!("../../../fixtures/samples/item.json")).unwrap();
        item.history = History::default();
        let at = |ms: i64| Timestamp::from_epoch_millis(ms);
        assert_eq!(refused_head(&item), None);
        item.add_line(&at(1_000), merge_refused("313131313131", HEAD_MOVED));
        assert_eq!(refused_head(&item).as_deref(), Some("313131313131"));
        item.add_line(&at(2_000), RETRY_MERGE.to_owned());
        assert_eq!(refused_head(&item), None);
        item.add_line(&at(3_000), merge_refused("323232323232", "a rule"));
        item.add_line(
            &at(4_000),
            "re-requested reviewer-a @ 323232323232".to_owned(),
        );
        assert_eq!(refused_head(&item).as_deref(), Some("323232323232"));
    }

    fn order(facts: &PrFacts, bound: Option<&str>) -> MergeOrder {
        MergeOrder {
            pr: PrNodeId::new(facts.id.clone()),
            head: facts.head_oid.clone(),
            method: MergeMethod::Squash,
            settings: FollowSettings::defaults(),
            bound: bound.map(str::to_owned),
            merge_ask: true,
            without_reviewer: false,
        }
    }

    /// With the Setup's merge ask off the job's own read merges the head MERGE? would ask on,
    /// and still nothing else (a reviewer awaited, red checks).
    #[test]
    fn the_jobs_read_merges_a_ready_head_when_the_merge_asks_nothing() {
        let no_ask = |facts: &PrFacts| MergeOrder {
            merge_ask: false,
            ..order(facts, None)
        };
        let ready = open("ready to merge");
        assert_eq!(recheck(&ready, &no_ask(&ready)), Recheck::Merge);
        let none_ran = open("no checks yet");
        assert_eq!(
            recheck(&none_ran, &no_ask(&none_ran)),
            Recheck::NotReady,
            "no checks ran: only a Merge now merges"
        );
        let mut alone = open("no checks yet");
        alone.review = None;
        alone.approved_on_head.clear();
        alone.gates[2] = false;
        alone.checks = open("ready to merge").checks;
        alone.gates[1] = true;
        assert_eq!(
            recheck(&alone, &no_ask(&alone)),
            Recheck::NotReady,
            "nobody reviewed: only a Merge now merges"
        );
        let waits = open("waits only for one requested reviewer");
        assert_eq!(recheck(&waits, &no_ask(&waits)), Recheck::NotReady);
        let red = open("red and pending checks");
        assert_eq!(recheck(&red, &no_ask(&red)), Recheck::NotReady);
    }

    #[test]
    fn the_jobs_read_merges_the_same_ready_head_only() {
        let facts = open("ready to merge");
        assert_eq!(
            recheck(&facts, &order(&facts, Some(&facts.head))),
            Recheck::Merge
        );
        assert_eq!(
            recheck(&facts, &order(&facts, None)),
            Recheck::NotReady,
            "no Merge now: no merge"
        );
        let mut moved = facts.clone();
        moved.head_oid = "4".repeat(40);
        moved.head = "4".repeat(12);
        assert_eq!(recheck(&moved, &order(&facts, None)), Recheck::Moved);
        let red = open("red and pending checks");
        assert_eq!(recheck(&red, &order(&red, None)), Recheck::NotReady);
        let waits = open("waits only for one requested reviewer");
        assert_eq!(recheck(&waits, &order(&waits, None)), Recheck::NotReady);
        assert_eq!(
            recheck(&waits, &order(&waits, Some(&waits.head))),
            Recheck::Merge,
            "the bound head"
        );
    }

    #[test]
    fn merge_answers_read_their_lead() {
        let item = ItemId::new("acme-demo-12").unwrap();
        let now = Timestamp::from_epoch_millis(1_000);
        let choice = no_review_choice(&item, approved_facts(12, "abc"), &now);
        assert_eq!(
            merge_answer("Merge now without them", &choice),
            MergeAnswer::MergeNow
        );
        assert_eq!(merge_answer(" merge now", &choice), MergeAnswer::MergeNow);
        assert_eq!(
            merge_answer("Wait for a review", &choice),
            MergeAnswer::Wait
        );
        assert_eq!(merge_answer("maybe later", &choice), MergeAnswer::Other);
        assert_eq!(
            merge_answer("Yes", &choice),
            MergeAnswer::Other,
            "a choice has no Yes"
        );
        // The cherry-pick PR's `confirm` (3A-U1): Yes merges at its head, No leaves it.
        let confirm = cherry_pick_confirm(&item, 38, "release/12", "abc", &now);
        assert_eq!(merge_answer(" yes", &confirm), MergeAnswer::MergeNow);
        assert_eq!(merge_answer("No", &confirm), MergeAnswer::No);
        assert_eq!(merge_answer("Merge now", &confirm), MergeAnswer::Other);
    }

    // Task 13: after the merge.

    #[test]
    fn the_cherry_pick_prompts_names_are_its_fills_values() {
        assert_eq!(
            crate::domain::template::names(CHERRY_PICK_PROMPT),
            ["branch", "merged", "pr_template", "resume", "reviewers"]
                .into_iter()
                .map(str::to_owned)
                .collect()
        );
        let prompt = cherry_pick_prompt(
            "https://github.com/acme/demo/pull/31",
            "release/12",
            &logins("`@reviewer-a`"),
            None,
            "Follow the PR template at `.github/pull_request_template.md` in your worktree for \
             the body.",
        )
        .unwrap();
        assert!(prompt.starts_with(
            "Cherry-pick the merged PR https://github.com/acme/demo/pull/31 onto release/12"
        ));
        assert!(prompt.contains("with the reviewers `@reviewer-a`. Never merge it."));
        assert!(
            prompt.contains("Follow the PR template at `.github/pull_request_template.md`"),
            "{prompt}"
        );
        assert!(
            prompt.contains("An earlier cherry-pick PR: none"),
            "{prompt}"
        );
        let open =
            cherry_pick_prompt("u", "b", &logins("r"), Some("gh-27-cherry-pick"), "t").unwrap();
        assert!(
            open.contains(
                "Your cherry-pick PR is open from the branch gh-27-cherry-pick: commit on that \
                 branch; Jarvis pushes it to the same PR."
            ),
            "{open}"
        );
        let none = cherry_pick_prompt("u", "b", &logins(""), None, "t").unwrap();
        assert!(none.contains("with the reviewers none."));
        // Issue #8: under CODEOWNERS GitHub requests the code owners; Jarvis names none.
        let owners = cherry_pick_prompt("u", "b", &PrReviewers::CodeOwners, None, "t").unwrap();
        assert!(
            owners.contains(
                "with the reviewers the code owners of the files it changes, whom GitHub \
                 requests. Never merge it."
            ),
            "{owners}"
        );
    }

    fn logins(text: &str) -> PrReviewers {
        PrReviewers::Logins(text.to_owned())
    }

    /// P1 Task 8: the cherry-pick Worker commits only and ends `READY:` with the PR text;
    /// Jarvis pushes and opens the PR.
    #[test]
    fn the_cherry_pick_prompt_says_no_push_and_ends_ready() {
        let prompt = cherry_pick_prompt("u", "release/12", &logins("r"), None, "t").unwrap();
        assert!(
            prompt.contains("Never push, never open a pull request, and never write to GitHub."),
            "{prompt}"
        );
        assert!(
            prompt.contains("Your last line is 'READY: <short commit SHA>'"),
            "{prompt}"
        );
        assert!(prompt.contains("its first line 'Title: <the PR title>'"));
        assert!(!prompt.contains("'PR: <url>'"), "{prompt}");
    }

    #[test]
    fn the_cherry_pick_start_is_derived_from_cherry_pick_of_and_the_rating() {
        let mut item = crate::domain::carry::examples::item("acme/demo", 27, "in-review");
        assert_eq!(cherry_pick_start(&item), None);
        item.rating = Some(crate::domain::carry::examples::rating(
            27,
            "sonnet/high",
            "standard",
            "none",
        ));
        item.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
        assert_eq!(cherry_pick_start(&item), None, "no merged PR yet");
        item.cherry_pick_of = Some(31);
        assert_eq!(
            cherry_pick_start(&item),
            Some(StartKind::CherryPick {
                merged: "https://github.com/acme/demo/pull/31".to_owned(),
                branch: "release/12".to_owned(),
                open: None,
            })
        );
    }

    #[test]
    fn a_move_or_close_reads_its_newest_line() {
        let mut item = crate::domain::carry::examples::item("acme/demo", 27, "done");
        let at = |ms| Timestamp::from_epoch_millis(ms);
        item.add_line(&at(2_000), could_not_move_to("Done", "no card"));
        assert!(move_failed(&item, "Done", Some(1_000), true));
        assert!(!move_landed(&item, "Done", Some(1_000), true));
        item.add_line(&at(3_000), moved_to("Done"));
        assert!(!move_failed(&item, "Done", Some(1_000), true));
        assert!(move_landed(&item, "Done", Some(1_000), true));
        assert!(
            !move_landed(&item, "Done", Some(4_000), true),
            "an earlier Run's line"
        );
        item.add_line(&at(5_000), could_not_close(27, "refused"));
        assert!(close_failed(&item, 27, true));
        item.add_line(&at(6_000), closed_issue(27));
        assert!(!close_failed(&item, 27, true));
        assert!(close_landed(&item, 27, true));
    }

    #[test]
    fn a_would_move_line_holds_the_move_only_under_the_guard() {
        let mut item = crate::domain::carry::examples::item("acme/demo", 27, "done");
        let at = |ms| Timestamp::from_epoch_millis(ms);
        item.add_line(&at(2_000), could_not_move_to("Done", "no card"));
        item.add_line(&at(3_000), would_move_to("Done"));
        assert!(move_landed(&item, "Done", Some(1_000), true));
        assert!(!move_failed(&item, "Done", Some(1_000), true));
        assert!(
            !move_landed(&item, "Done", Some(1_000), false),
            "without the guard the held move is sent"
        );
        assert!(
            move_failed(&item, "Done", Some(1_000), false),
            "the failure before the held move is the newest that holds"
        );
    }

    #[test]
    fn a_would_close_line_holds_only_under_the_guard() {
        let mut item = crate::domain::carry::examples::item("acme/demo", 27, "done");
        let at = |ms| Timestamp::from_epoch_millis(ms);
        item.add_line(&at(2_000), would_close(27));
        assert!(close_landed(&item, 27, true));
        assert!(!close_landed(&item, 27, false));
        assert!(!close_failed(&item, 27, false));
        item.add_line(&at(3_000), closed_issue(27));
        assert!(
            close_landed(&item, 27, false),
            "a landed line holds in any mode"
        );
    }

    #[test]
    fn the_part_of_choice_is_asked_once_per_pr() {
        let item = ItemId::new("acme-demo-27").unwrap();
        let now = Timestamp::from_epoch_millis(1_000);
        let question = part_of_choice(&item, 31, 27, &now);
        let Question::Choice {
            question: text,
            options,
            recommended,
            ..
        } = &question
        else {
            panic!("{question:?}");
        };
        assert_eq!(
            text,
            "PR #31 merged, but #27 stays open (Part of). Close #27?"
        );
        assert_eq!(options, &["Leave it open", "Close it"]);
        assert_eq!(recommended.as_deref(), Some("Leave it open"));
        let mut state = HudState::default();
        let inbox = BTreeMap::new();
        assert!(!part_of_asked(&state, &inbox, &item, 31));
        let id = QuestionId::new(part_of_prefix(&item, 31)).unwrap();
        assert!(is_part_of(&id, &question));
        state.questions.insert(id, question);
        assert!(part_of_asked(&state, &inbox, &item, 31));
        assert!(!part_of_asked(&state, &inbox, &item, 3), "#3 is another PR");
        assert_eq!(part_of_answer(" close it"), PartOfAnswer::Close);
        assert_eq!(part_of_answer("Leave it open"), PartOfAnswer::Leave);
        assert_eq!(part_of_answer("sure"), PartOfAnswer::Other);
    }

    /// The card facts of PR `pr` at `head` that reviewer-a approved.
    fn approved_facts(pr: u32, head: &str) -> MergeFacts {
        MergeFacts {
            approved_by: vec!["reviewer-a".to_owned()],
            head: head.to_owned(),
            ..merge_facts(
                pr,
                &pr_120(),
                MergeMethod::Squash,
                &MergeAsk::NoReview,
                None,
            )
        }
    }

    #[test]
    fn the_choices_name_who_and_the_head() {
        let item = ItemId::new("acme-demo-15").unwrap();
        let now = Timestamp::from_epoch_millis(0);
        let Question::Choice {
            question,
            options,
            recommended,
            evidence,
            ..
        } = missing_approvals_choice(
            &item,
            &["reviewer-b".to_owned()],
            approved_facts(31, "313131313131"),
            &now,
        )
        else {
            panic!()
        };
        assert_eq!(question, "Merge #31 without the approval of reviewer-b?");
        assert_eq!(
            options,
            ["Wait for their approval", "Merge now without them"]
        );
        assert_eq!(recommended.as_deref(), Some("Wait for their approval"));
        assert_eq!(evidence, "reviewer-a approved 313131313131");
        let Question::Choice {
            question, options, ..
        } = no_review_choice(&item, approved_facts(31, "313131313131"), &now)
        else {
            panic!()
        };
        assert_eq!(
            question,
            "#31 needs no review here. Merge it with reviewer-a' approval?"
        );
        assert_eq!(options, ["Wait for a review", "Merge now"]);
        assert_eq!(
            ask_prefix(&item, "313131313131"),
            "merge-acme-demo-15-313131313131"
        );
    }

    /// P2 Task 9: a kept branch (Ruling R39, a move after the merge) counts as landed, so the
    /// delete is not sent again; a failure does not, and `retry` sends it.
    #[test]
    fn a_kept_branch_counts_as_landed() {
        let now = Timestamp::new("2026-11-19T10:00:00Z").unwrap();
        for outcome in [BranchDeletion::BasedOn { pr: 41 }, BranchDeletion::Moved] {
            let mut item = crate::domain::carry::examples::item("acme/demo", 15, "done");
            item.add_line(&now, deletion_line("gh-15", &Ok(outcome)));

            assert!(delete_landed(&item, "gh-15", false));
            assert!(!delete_failed(&item, "gh-15", false));
        }
        let mut failed = crate::domain::carry::examples::item("acme/demo", 15, "done");
        failed.add_line(&now, deletion_line("gh-15", &Err("no".to_owned())));
        assert!(!delete_landed(&failed, "gh-15", false));
        assert!(delete_failed(&failed, "gh-15", false));
    }
}
