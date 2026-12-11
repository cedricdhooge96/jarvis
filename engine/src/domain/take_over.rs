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

use super::Item;
use super::deep_review::runs_code;
use super::flow::ModelChoice;
use super::follow::{LOG_LINES, with_data};
use super::pr_facts::PrFacts;
use super::review_items::{TakeOver, is_trusted_bot};
use super::routing::{self, Bounds, Effort, ModelClass, Tier};
use super::rules::Work;
use super::worker::StartKind;
use super::{ItemId, Timestamp};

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

/// The cell the Implement step runs on when it names none: the fresh agent's default, so a
/// take over with no rating runs as an own step's fresh agent would.
const IMPLEMENT_DEFAULT: Tier = Tier::new(ModelClass::C2, Effort::Medium);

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
/// change facts were read at, its Worker waiting for the read of the PR this returns, and the
/// item's line. It claims nothing: a review item has no issue to assign or card to move.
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
        issue: None,
        worker_waits: true,
    });
    let line = format!(
        "Took over PR #{}, {}: it now runs Workspace on the bot's branch.",
        key.number, item.title
    );
    item.add_line(now, line);
    Ok(vec![Work::ReadPr {
        item: id.clone(),
        key,
    }])
}

/// The Worker's start a take over of `item` waits for, at the read `facts` of its PR at `now`:
/// on the bot's branch, pinned to the head taken over, with [`worker_text`]. None when no
/// Worker waits; none too, with the take over dropped and [`HEAD_MOVED`] written, when the
/// read's head is another, or that head is no longer a trusted bot's in the repository itself.
pub(crate) fn at_read(item: &mut Item, facts: &PrFacts, now: &Timestamp) -> Option<StartKind> {
    let review = item.requested_review.as_ref()?;
    let taken = review
        .taken_over
        .as_ref()
        .filter(|taken| taken.worker_waits)?;
    let head = taken.head.clone();
    let holds = facts.head_oid == head
        && is_trusted_bot(review, &head)
        && !facts.is_cross_repository
        && runs_code(item);
    if !holds {
        if let Some(review) = item.requested_review.as_mut() {
            review.taken_over = None;
        }
        item.add_line(now, HEAD_MOVED.to_owned());
        return None;
    }
    if let Some(taken) = item
        .requested_review
        .as_mut()
        .and_then(|review| review.taken_over.as_mut())
    {
        taken.worker_waits = false;
    }
    Some(StartKind::Branch {
        branch: facts.head_ref_name.clone(),
        text: worker_text(facts),
        doc: None,
        fork: None,
        head: Some(head),
    })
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

/// The cell a take over's Worker runs on: the Implement step's `model` clamped to `bounds`,
/// else [`IMPLEMENT_DEFAULT`] within them; the rule of an own step's fresh agent
/// (`own_step::fresh_tier`), as a review item has no rating to route from.
#[must_use]
pub(crate) fn implement_cell(model: Option<&ModelChoice>, bounds: &Bounds) -> Tier {
    match model {
        Some(ModelChoice::Cell { step }) => routing::clamp(step.tier(), bounds).0,
        _ => routing::limit(IMPLEMENT_DEFAULT, bounds),
    }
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
