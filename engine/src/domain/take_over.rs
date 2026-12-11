//! Take over (the Review desk, design §5.8): the user takes a trusted bot's PR over, so a Worker
//! may push to its branch. [`refusal`] is the one rule of which PR may be taken over: the Review
//! card's answer (`review_card::answer_refusal`) and the take itself ([`take`]) both read it, so
//! the rule lives here once.
//!
//! The take is in two commits, as a review send is: the answer stores [`TakeOver`] at the head
//! its change facts were read at and reads the PR ([`take`]); that read's outcome starts the
//! Worker on the bot's own branch, pinned to that head ([`at_read`], `rules::take_over`). The
//! read is what gives the Worker the failing checks and the PR's description, which no stored
//! fact holds. A head that moved in between, or that is no longer a trusted bot's, starts
//! nothing and the take over is dropped: the user took over the commits they saw.
//!
//! Its Worker's commits, and each fix round's, are pushed onto the bot's branch only (Task
//! 18b): no PR text, reviewer, reply or screenshot write, and every push leases on
//! [`pinned_head`]. Jarvis's own push moves that head with it ([`pushed`]), so its later starts
//! and pushes go on from its own commit; a push the lease refused ([`lease_refused`]) drops the
//! take over as a moved head does.
//!
//! Before its Worker starts, the take over's Issue step runs once by its creation option (Task
//! 18c, `issue_draft::take_over_step`): its issue's number lands in [`TakeOver`]'s `issue`, and
//! no Item is made.

use super::Item;
use super::deep_review::runs_code;
use super::flow::{ModelChoice, taken_over};
use super::flow_step::BuiltInStep;
use super::follow::{LOG_LINES, with_data};
use super::pr_facts::PrFacts;
use super::review_items::{IssueStep, TakeOver, is_trusted_bot};
use super::routing::{Bounds, Tier};
use super::rules::Work;
use super::worker::StartKind;
use super::{Class, ItemId, Timestamp};

/// Why a take over of a PR that is not a trusted bot's is refused: a teammate's PR, or a bot's
/// with a commit that is not the bot's, gets no push of Jarvis's.
pub(crate) const TAKE_OVER_REFUSED: &str =
    "take over is only for a trusted bot's PR: Jarvis never pushes to a teammate's PR";

/// Why a take over of a PR whose head is in a fork, or whose fork state was not read, is
/// refused: the Worker would run the fork's code with the user's rights.
pub(crate) const HEAD_IN_A_FORK: &str = "the PR's head is in a fork: Jarvis does not run its code";

/// The line of a take over whose head moved before its Worker started: nothing starts, in the
/// domain at the read and in the work layer before `--bg`.
pub(crate) const HEAD_MOVED: &str = "head moved after the take over: not started";

/// The line of a take over whose push the lease refused: the bot's branch moved after the head
/// Jarvis last knew, so nothing was pushed over it.
pub(crate) const HEAD_MOVED_NOT_PUSHED: &str = "head moved after the take over: not pushed";

/// The line of a take over a read found at a head that is neither Jarvis's last push nor the
/// head taken over: someone else pushed, so Jarvis follows the branch no more.
pub(crate) const HEAD_MOVED_LEFT: &str = "head moved after the take over: Jarvis left the branch";

/// What a taken-over item waits for between the press (or a `retry`) and its Worker's start.
pub(crate) const READS_THE_PR: &str = "reads the PR before its Worker starts";

/// What the item panel warns of a taken-over PR: the bot's own recreate force-pushes its
/// branch, which drops the Worker's commits.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the item panel shows it from a later task of the Review desk"
    )
)]
pub(crate) const RECREATE_WARNING: &str = "`@dependabot recreate` would overwrite the fix";

/// The Worker's task, first in its text. It names no bot: the task is the same for any trusted
/// bot's PR, and the PR's own words come after it as data.
pub(crate) const WORKER_TASK: &str = "Make the checks of this PR pass. Keep the change the PR \
     makes. Change only what that change needs.";

/// The most of the PR's description the Worker's text carries: a fix round's comment cap.
const BODY_CAP: usize = super::fix_round::MAX_BODY;

/// Why review item `item` may not be taken over now; none when it may. A PR is a trusted bot's
/// only at the head its change facts were read at (`is_trusted_bot`), and its code runs only
/// from a head in the repository itself (`runs_code`).
#[must_use]
pub(crate) fn refusal(item: &Item) -> Option<&'static str> {
    let trusted = item
        .requested_review
        .as_ref()
        .is_some_and(|review| is_trusted_bot(review, &review.head));
    if !trusted {
        Some(TAKE_OVER_REFUSED)
    } else if !runs_code(item) {
        Some(HEAD_IN_A_FORK)
    } else {
        None
    }
}

/// The user's take over of review item `id` (`item`) at `now`: [`TakeOver`] at the head its
/// change facts were read at, its Worker waiting for the read of the PR this returns
/// ([`READS_THE_PR`]), and the item's line. It claims nothing: a review item has no issue to
/// assign or card to move.
///
/// # Errors
///
/// [`refusal`]'s reason; nothing changes then.
pub(crate) fn take(id: &ItemId, item: &mut Item, now: &Timestamp) -> Result<Vec<Work>, String> {
    if let Some(why) = refusal(item) {
        return Err(why.to_owned());
    }
    let key = item
        .pr_key(id)
        .ok_or_else(|| TAKE_OVER_REFUSED.to_owned())?;
    let review = item
        .requested_review
        .as_mut()
        .ok_or_else(|| TAKE_OVER_REFUSED.to_owned())?;
    review.taken_over = Some(TakeOver {
        at: now.clone(),
        head: review.head.clone(),
        pushed: false,
        before_push: None,
        issue_step: IssueStep::NotRun,
        issue: None,
        worker_waits: true,
    });
    let line = format!(
        "Took over PR #{}, {}: it now runs Workspace on the bot's branch.",
        key.number, item.title
    );
    item.add_line(now, line);
    item.next = Some(READS_THE_PR.to_owned());
    Ok(vec![Work::ReadPr {
        item: id.clone(),
        key,
    }])
}

/// The Worker's start a take over of `item` waits for, at the read `facts` of its PR at `now`:
/// on the bot's branch, pinned to the head taken over, with [`worker_text`]. It still waits
/// until [`started`] says the start was written, so a start held for room is made again at a
/// later read, at the same head. None when no Worker waits; none too, the take over
/// [`dropped`], when the read's head is another, or that head is no longer a trusted bot's in
/// the repository itself.
pub(crate) fn at_read(item: &mut Item, facts: &PrFacts, now: &Timestamp) -> Option<StartKind> {
    let review = item.requested_review.as_ref()?;
    let taken = review
        .taken_over
        .as_ref()
        .filter(|taken| taken.worker_waits)?;
    let head = taken.head.clone();
    if taken.before_push.as_deref() == Some(facts.head_oid.as_str()) {
        return None;
    }
    // Jarvis's own push is no bot's commit; the bot's below it were trusted at the press.
    let holds = facts.head_oid == head
        && (taken.pushed || is_trusted_bot(review, &head))
        && !facts.is_cross_repository
        && runs_code(item);
    if !holds {
        dropped(item, HEAD_MOVED, now);
        return None;
    }
    // A start an earlier read held blocked the item; this one goes on its PR again.
    item.class = Class::InReview;
    Some(StartKind::Branch {
        branch: facts.head_ref_name.clone(),
        text: worker_text(facts),
        doc: None,
        fork: None,
        head: Some(head),
        take_over: true,
    })
}

/// The head every push of taken-over `item` leases on, and every new session of it is pinned
/// to (Task 18b): the head Jarvis last knew on the bot's branch, the one taken over or its own
/// push. A bot's rebase or a person's push in between fails the push rather than being
/// overwritten. None for any other item.
#[must_use]
pub(crate) fn pinned_head(item: &Item) -> Option<String> {
    item.requested_review
        .as_ref()?
        .taken_over
        .as_ref()
        .map(|taken| taken.head.clone())
}

/// Jarvis's push of `head` (a full oid) onto taken-over `item`'s branch landed: the take over
/// follows it, so a later read, retry or escalation goes on from Jarvis's own commit instead of
/// reading it as a head that moved. Each push is its own write on the bot's branch: the Run it
/// of the Checks and of Publish that let this one through do not cover the next.
pub(crate) fn pushed(item: &mut Item, head: &str) {
    let Some(taken) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.taken_over.as_mut())
    else {
        return;
    };
    let before = std::mem::replace(&mut taken.head, head.to_owned());
    taken.before_push = Some(before);
    taken.pushed = true;
    item.granted_steps
        .retain(|step| !matches!(step, BuiltInStep::Checks | BuiltInStep::Publish));
}

/// Whether git refused a push of taken-over `item` for its lease (`reason`, git's words): the
/// bot's branch moved after the head Jarvis last knew. Such a push is never merged onto the
/// new head: the user took over the commits they saw.
#[must_use]
pub(crate) fn lease_refused(item: &Item, reason: &str) -> bool {
    taken_over(item) && super::publish::other_commits(reason)
}

/// What a read of taken-over `item`'s PR at `head` (a full oid) says of the take over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadHead {
    /// Not taken over, or the read is at the head Jarvis last knew.
    Holds,
    /// The read left before Jarvis's own push landed (it shows the head that push replaced),
    /// or it shows the commit whose push is in flight: it says nothing of the branch now.
    Stale,
    /// Someone else pushed: the read is at another head.
    Moved,
}

/// [`ReadHead`] of a read of `item`'s PR at `head`. A read at the pushed head ends the window
/// in which the head before the push reads as stale. A start that waits for its read judges
/// the head itself ([`at_read`]).
pub(crate) fn read_head(item: &mut Item, head: &str) -> ReadHead {
    let pushing = item.next.as_deref() == Some(super::publish::PUSHES);
    let in_flight = pushing
        .then(|| super::checks::result_sha_of(item))
        .flatten();
    let Some(taken) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.taken_over.as_mut())
    else {
        return ReadHead::Holds;
    };
    if taken.head == head {
        taken.before_push = None;
        ReadHead::Holds
    } else if taken.before_push.as_deref() == Some(head)
        // The push landed on GitHub before its outcome reached the rules.
        || in_flight.is_some_and(|sha| !sha.is_empty() && head.starts_with(&sha))
    {
        ReadHead::Stale
    } else if taken.worker_waits {
        ReadHead::Holds
    } else {
        ReadHead::Moved
    }
}

/// `item`'s take over no longer waits for its Worker: its start is written.
pub(crate) fn started(item: &mut Item) {
    if let Some(taken) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.taken_over.as_mut())
    {
        taken.worker_waits = false;
    }
}

/// `item`'s take over dropped at `now` because the head moved: the user took over commits that
/// are no longer the PR's, so the item goes back to the review, with `line` (which says what
/// the move stopped). A Worker with no session goes with it; nothing then keeps the Reviews
/// batch from its close. What the take over's steps left goes too: a Run it of a step it
/// granted, an Ask me card it waits on and its open fix round, so the plain review item it is
/// again holds no grant to push and no round to answer.
pub(crate) fn dropped(item: &mut Item, line: &str, now: &Timestamp) {
    if let Some(review) = item.requested_review.as_mut() {
        review.taken_over = None;
    }
    item.granted_steps.clear();
    item.step_ask = None;
    if let Some(pr) = item.pr.as_mut() {
        pr.open_round = None;
    }
    super::step_strip::enter_step(item, None, now);
    // A review item that is not taken over has no Worker. A live one with no session is the
    // start the head check failed before its `--bg`. A live one with a session is never here:
    // every caller stops a live Worker before it drops the take over (`again`, the refused
    // lease, a read at a moved head).
    if item
        .worker
        .as_ref()
        .is_some_and(|worker| !worker.state.is_live() || worker.session_id.is_none())
    {
        item.worker = None;
    }
    item.class = Class::InReview;
    item.next = None;
    item.add_line(now, line.to_owned());
}

/// What a start of taken-over `item` that failed for `reason` at `now` does to its take over: a
/// moved head drops it ([`dropped`]), and whether it did. Any other failure leaves it to the
/// caller, which keeps the failed Worker; the user's `retry` then reads the PR again
/// ([`again`]). No read restarts it by itself: a start that keeps failing would be paid for
/// at every read.
pub(crate) fn start_failed(item: &mut Item, reason: &str, now: &Timestamp) -> bool {
    if !taken_over(item) || reason != HEAD_MOVED {
        return false;
    }
    dropped(item, HEAD_MOVED, now);
    true
}

/// A new Worker of taken-over review item `id` (`item`), whose Worker does not run: the read
/// its start needs ([`at_read`]), the item waiting for it. Every new start of a take over goes
/// so, a `retry` and an escalation too: an escalation's own start would be on the bot's branch
/// at whatever head it has then, with a fix round's text. None for any other item.
pub(crate) fn again(id: &ItemId, item: &mut Item) -> Option<Vec<Work>> {
    if !taken_over(item)
        || item
            .worker
            .as_ref()
            .is_some_and(|worker| worker.state.is_live())
    {
        return None;
    }
    let key = item.pr_key(id)?;
    let taken = item.requested_review.as_mut()?.taken_over.as_mut()?;
    taken.worker_waits = true;
    item.class = Class::InReview;
    item.next = Some(READS_THE_PR.to_owned());
    Some(vec![Work::ReadPr {
        item: id.clone(),
        key,
    }])
}

/// What the Worker of a take over is told: [`WORKER_TASK`], then, fenced as data (the PR's
/// words and its checks' logs are the bot's and the CI's, never instructions), each failing
/// check with its log's tail where the read holds it, else its link, and the PR's description.
/// No log is read for it: a read outside a checks round holds none, and the Worker can run the
/// checks itself.
#[must_use]
pub(crate) fn worker_text(facts: &PrFacts) -> String {
    let mut lines = Vec::new();
    if facts.failing_checks.is_empty() {
        lines.push("Failing checks: none at the read.".to_owned());
    } else {
        lines.push("Failing checks:".to_owned());
    }
    for check in &facts.failing_checks {
        let what = format!("{}: {}", check.name, check.conclusion);
        lines.push(match (&check.log, &check.link) {
            (Some(Ok(log)), _) => {
                let all: Vec<&str> = log.lines().collect();
                let tail = all[all.len().saturating_sub(LOG_LINES)..].join("\n");
                format!("{what}. The last {LOG_LINES} lines of its log:\n{tail}")
            }
            (_, Some(link)) => format!("{what}, {link}"),
            (_, None) => what,
        });
    }
    lines.push("The PR's description:".to_owned());
    lines.push(super::fix_round::cut(facts.body.trim(), BODY_CAP));
    with_data(WORKER_TASK.to_owned(), &lines)
}

/// The cell a take over's Worker runs on: the Implement step's `model` by the fresh-agent rule
/// (`own_step::step_cell`), as a review item has no rating to route from.
#[must_use]
pub(crate) fn implement_cell(model: Option<&ModelChoice>, bounds: &Bounds) -> Tier {
    super::own_step::step_cell(model, None, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot_item() -> Item {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/item-review-request.json"
        ))
        .unwrap()
    }

    #[test]
    fn a_teammates_pr_is_never_taken_over() {
        let mut item = bot_item();
        let review = item.requested_review.as_mut().unwrap();
        review.author = "teammate-a".to_owned();
        review.author_is_bot = false;

        assert_eq!(refusal(&item), Some(TAKE_OVER_REFUSED));
    }

    #[test]
    fn a_trusted_bots_pr_in_the_repository_may_be_taken_over() {
        assert_eq!(refusal(&bot_item()), None);
    }

    #[test]
    fn a_head_whose_fork_state_was_not_read_is_not_taken_over() {
        let mut item = bot_item();
        item.requested_review.as_mut().unwrap().head_in_fork = None;

        assert_eq!(refusal(&item), Some(HEAD_IN_A_FORK));
    }

    #[test]
    fn the_recreate_warning_names_the_command_that_would_overwrite_the_fix() {
        assert_eq!(
            RECREATE_WARNING,
            "`@dependabot recreate` would overwrite the fix"
        );
    }
}
