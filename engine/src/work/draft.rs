//! The issue draft's I/O (D12, board 4.2): the draft call ([`Work::DraftIssue`]) and the
//! issue's create ([`Work::CreateIssue`], and a taken-over review item's,
//! [`Work::CreateTakeOverIssue`], Task 18c). The rules are `domain::issue_draft`'s; this module
//! makes the calls and sends one [`WorkOutcome::Drafted`], [`WorkOutcome::IssueCreated`] or
//! [`WorkOutcome::TakeOverIssueCreated`].
//!
//! The draft call runs on the host of the repository's clone (waited for while it is down, and
//! said: the host is awaited and the request's note names it, P4 Task 6), in
//! the clone, read-only, on the rater's model and effort as the usage reading lowers it
//! (`routing::call_for_window`), once: a host lost during it is waited for again and the call
//! made again, at most [`HOST_LOSSES`] times. A call that fails is the outcome's reason; the
//! rules then make the words a request Item. The create reads the repository first (`RepoCheck`:
//! issues on, a permission for the token), then sends `createIssue` through the client, whose
//! write guard holds it, at most once: only a create that never left the engine is sent again
//! (fix round 1, I5).
//!
//! [`Work::DraftIssue`]: crate::domain::Work::DraftIssue
//! [`Work::CreateIssue`]: crate::domain::Work::CreateIssue
//! [`Work::CreateTakeOverIssue`]: crate::domain::Work::CreateTakeOverIssue

use super::rate::{PrintCall, PrintFailure, duration_words, fence_id, run_print};
use super::setup::ready;
use super::{patiently, wait_out};
use crate::domain::flow::RaterSettings;
use crate::domain::hold::NewIssue;
use crate::domain::issue_draft::{DRAFT_TIMEOUT, DraftText, draft_call, draft_of, draft_prompt};
use crate::domain::repo_setup::MachineTie;
use crate::domain::routing::{self, UsageReading};
use crate::domain::{
    AgentResult, HostName, InboxId, ItemId, RepoName, Timestamp, Work, WorkOutcome, rating_object,
};
use crate::domain::{CallKind, Opened};
use crate::github::{CreateRefusal, GithubClient, ReadError, create_issue_once, repo_check};
use crate::host::HostTokens;

/// How many times the host may go during one draft call before it fails.
const HOST_LOSSES: usize = 3;

/// One draft call, as the executor builds it from what it holds of the store.
#[derive(Debug, Clone)]
pub(super) struct DraftOrder {
    /// The `request` doc.
    pub(super) request: InboxId,
    /// The repository.
    pub(super) repo: RepoName,
    /// The request's words.
    pub(super) text: String,
    /// The repository's settings: the call runs on its rater's model class and effort.
    pub(super) settings: RaterSettings,
    /// The newest usage reading: a `c4` call runs on `c3` from 60 % of the week.
    pub(super) reading: Option<UsageReading>,
    /// The repository's Tie (P5-C14): the draft's call runs on its machines.
    pub(super) tie: MachineTie,
}

/// Whose issue a create opens: its outcome goes back to that one's rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CreateFor {
    /// A request's draft.
    Request {
        /// The `request` doc.
        request: InboxId,
        /// The `issueDraft` doc that asked it.
        draft: InboxId,
    },
    /// A taken-over review item's Issue step, for the take over taken at `taken_at`.
    TakeOver {
        /// The review item.
        item: ItemId,
        /// When its take over was taken.
        taken_at: Timestamp,
    },
}

impl CreateFor {
    /// Whether a create for `self` is the same create as one in flight for `running`: a
    /// request makes one issue whichever of its `issueDraft` docs asked it; a later take over
    /// of the same PR is a new create, which the earlier one's in flight must not swallow.
    fn same_create(&self, running: &Self) -> bool {
        match (self, running) {
            (Self::Request { request, .. }, Self::Request { request: other, .. }) => {
                request == other
            }
            (self_, running) => self_ == running,
        }
    }
}

/// The create `work` asks, unless it is the same create as one of `running` (in flight), or
/// `work` asks none.
pub(super) fn order_of<'a>(
    work: &Work,
    running: impl IntoIterator<Item = &'a CreateOrder>,
) -> Option<CreateOrder> {
    let (target, repo, title, body) = match work {
        Work::CreateIssue {
            request,
            draft,
            repo,
            title,
            body,
        } => (
            CreateFor::Request {
                request: request.clone(),
                draft: draft.clone(),
            },
            repo,
            title,
            body,
        ),
        Work::CreateTakeOverIssue {
            item,
            taken_at,
            repo,
            title,
            body,
        } => (
            CreateFor::TakeOver {
                item: item.clone(),
                taken_at: taken_at.clone(),
            },
            repo,
            title,
            body,
        ),
        _ => return None,
    };
    if running
        .into_iter()
        .any(|order| target.same_create(&order.target))
    {
        return None;
    }
    Some(CreateOrder {
        target,
        issue: NewIssue {
            repo: repo.clone(),
            title: title.clone(),
            body: body.clone(),
        },
    })
}

/// One create, as the rules asked it.
#[derive(Debug, Clone)]
pub(super) struct CreateOrder {
    /// Whose issue it is.
    pub(super) target: CreateFor,
    /// The issue to open.
    pub(super) issue: NewIssue,
}

/// Drafts the issue of `order` (see the module's doc): one [`WorkOutcome::Drafted`], and the
/// `workspace.usage` the call's stream carried ([`WorkOutcome::Agent`], none when no call ran).
pub(super) async fn draft(
    hosts: HostTokens,
    order: DraftOrder,
    says: impl Fn(Option<HostName>),
) -> (WorkOutcome, Option<WorkOutcome>) {
    let (outcome, agent) = drafted(hosts, &order, &says).await;
    if let Err(reason) = &outcome {
        tracing::info!(request = %order.request, reason, "the issue draft's call failed");
    }
    let outcome = WorkOutcome::Drafted {
        request: order.request,
        repo: order.repo,
        outcome,
    };
    (outcome, agent)
}

/// The draft call's steps, again from the host's wait after each loss.
async fn drafted(
    mut hosts: HostTokens,
    order: &DraftOrder,
    says: &impl Fn(Option<HostName>),
) -> (Result<DraftText, String>, Option<WorkOutcome>) {
    let mut seen = None;
    for _ in 0..HOST_LOSSES {
        // A machine that is down is waited for, and said (P4 Task 6, P3's M6).
        let ready = match ready(&mut hosts, (&order.repo, &order.tie), says).await {
            Ok(ready) => ready,
            Err(reason) => return (Err(reason), seen),
        };
        let tools = match ready.tools {
            Ok(tools) => tools,
            Err(reason) => return (Err(reason), seen),
        };
        let (call, _) =
            routing::call_for_window(draft_call(&order.settings), order.reading.as_ref());
        let fence = match fence_id() {
            Ok(fence) => fence,
            Err(reason) => return (Err(reason), seen),
        };
        let prompt = match draft_prompt(&order.repo, &order.text, &fence) {
            Ok(prompt) => prompt,
            Err(error) => return (Err(error.to_string()), seen),
        };
        let print = PrintCall {
            cwd: ready.clone,
            call,
            tools,
            prompt,
            timeout: DRAFT_TIMEOUT,
            lock: None,
            spent_on: None,
        };
        let (asked, agent) = run_print(&ready.client, &print).await;
        seen = agent.or(seen);
        let outcome = match asked {
            Ok(result) => answer_of(&order.repo, result).and_then(|answer| draft_of(&answer)),
            Err(PrintFailure::Refused(reason)) => Err(reason),
            Err(PrintFailure::TimedOut) => Err(format!(
                "the draft call ran past its {} timeout",
                duration_words(DRAFT_TIMEOUT)
            )),
            Err(PrintFailure::HostLost) => {
                tracing::info!(repo = %order.repo, "the host went during the draft call: it runs again");
                continue;
            }
        };
        return (outcome, seen);
    }
    (
        Err(format!(
            "the host was lost {HOST_LOSSES} times during the draft call"
        )),
        seen,
    )
}

/// The call's answer in `result`, logged with its cost as a rating's is; or why there is none.
fn answer_of(repo: &RepoName, result: AgentResult) -> Result<serde_json::Value, String> {
    let usage = result.usage.clone().unwrap_or(serde_json::Value::Null);
    tracing::info!(%repo, cost_usd = result.cost_usd, %usage, is_error = result.is_error, "an issue draft's call ended");
    if result.stopped_at_cost_cap() {
        return Err("the draft call stopped at its cost cap".to_owned());
    }
    rating_object(result)
}

/// Why a create got no answer (fix round 1, I5): it is never sent again by itself, and the
/// draft is asked again with these words.
pub(crate) const UNANSWERED: &str =
    "GitHub did not answer the create: look on GitHub before you create the issue again";

/// Opens `issue` at most once (fix round 1, I5): the repository read first (`RepoCheck`, a
/// read: sat out while GitHub holds it back), then the create, sent again only while it never
/// left the engine (a limit, the reserve, no token); a create that went out and got no answer
/// is [`UNANSWERED`], GitHub's refusal its words.
async fn open_once(github: &GithubClient, issue: &NewIssue) -> Result<Opened, String> {
    let repo = patiently(github, None, || {
        repo_check(github, &issue.repo, CallKind::UserRead)
    })
    .await?
    .filter(|repo| repo.readable && repo.issues)
    .ok_or_else(|| format!("{} cannot open an issue for this token", issue.repo))?;
    loop {
        match create_issue_once(github, &repo.id, &issue.title, &issue.body).await {
            Ok(opened) => return Ok(opened),
            Err(CreateRefusal::NotSent(ReadError::Wait(state))) => wait_out(github, &state).await,
            Err(
                CreateRefusal::NotSent(ReadError::Permanent(reason))
                | CreateRefusal::Refused(reason),
            ) => {
                return Err(reason);
            }
            Err(CreateRefusal::Unanswered(why)) => {
                tracing::warn!(repo = %issue.repo, why, "the draft's create got no answer: not sent again");
                return Err(UNANSWERED.to_owned());
            }
        }
    }
}

/// Creates the issue of `order` (see the module's doc): one [`WorkOutcome::IssueCreated`], or
/// [`WorkOutcome::TakeOverIssueCreated`] for a take over's.
pub(super) async fn create(github: GithubClient, order: CreateOrder) -> WorkOutcome {
    let outcome = open_once(&github, &order.issue).await;
    if let Err(reason) = &outcome {
        tracing::info!(target = ?order.target, reason, "the draft's issue was not created");
    }
    outcome_of(order, outcome)
}

/// What a create that stopped before it answered (a panic) came to: GitHub may have opened the
/// issue, so it is never sent again, and [`LOST_CREATE`](crate::domain::issue_draft::LOST_CREATE)'s
/// words say to look on GitHub first (fix round 1, M2).
pub(super) fn lost_create(order: CreateOrder) -> WorkOutcome {
    outcome_of(
        order,
        Err(crate::domain::issue_draft::LOST_CREATE.to_owned()),
    )
}

fn outcome_of(order: CreateOrder, outcome: Result<Opened, String>) -> WorkOutcome {
    let NewIssue { repo, title, body } = order.issue;
    match order.target {
        CreateFor::Request { request, draft } => WorkOutcome::IssueCreated {
            request,
            draft,
            repo,
            title,
            body,
            outcome,
        },
        CreateFor::TakeOver { item, taken_at } => WorkOutcome::TakeOverIssueCreated {
            item,
            taken_at,
            repo,
            title,
            outcome,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{CreateFor, CreateOrder, order_of, outcome_of};
    use crate::domain::{InboxId, ItemId, RepoName, Timestamp, Work, WorkOutcome};

    fn take_over_create(at: &str) -> Work {
        Work::CreateTakeOverIssue {
            item: ItemId::new("acme-api-482").unwrap(),
            taken_at: Timestamp::new(at).unwrap(),
            repo: RepoName::new("acme/api").unwrap(),
            title: "Bump serde".to_owned(),
            body: "Make the checks of PR #482 pass.".to_owned(),
        }
    }

    const FIRST: &str = "2026-11-01T12:00:00.000Z";

    #[test]
    fn a_take_overs_create_is_ordered_for_its_take_over() {
        let order = order_of(&take_over_create(FIRST), &[]).unwrap();

        assert_eq!(
            order.target,
            CreateFor::TakeOver {
                item: ItemId::new("acme-api-482").unwrap(),
                taken_at: Timestamp::new(FIRST).unwrap(),
            }
        );
        assert_eq!(order.issue.title, "Bump serde");
    }

    #[test]
    fn the_same_create_in_flight_is_not_sent_twice() {
        let running: Vec<CreateOrder> = vec![order_of(&take_over_create(FIRST), &[]).unwrap()];

        assert!(order_of(&take_over_create(FIRST), &running).is_none());
    }

    #[test]
    fn a_new_take_overs_create_is_not_swallowed_by_an_earlier_one() {
        let running: Vec<CreateOrder> = vec![order_of(&take_over_create(FIRST), &[]).unwrap()];

        assert!(order_of(&take_over_create("2026-11-01T12:30:00.000Z"), &running).is_some());
    }

    #[test]
    fn a_requests_second_create_in_flight_is_the_same_create() {
        let create = |draft: &str| Work::CreateIssue {
            request: InboxId::new("1-request-r").unwrap(),
            draft: InboxId::new(draft).unwrap(),
            repo: RepoName::new("acme/api").unwrap(),
            title: "t".to_owned(),
            body: "b".to_owned(),
        };
        let running: Vec<CreateOrder> = vec![order_of(&create("2-issueDraft-a"), &[]).unwrap()];

        assert!(order_of(&create("3-issueDraft-b"), &running).is_none());
    }

    #[test]
    fn a_take_overs_outcome_goes_to_its_take_over() {
        let order = order_of(&take_over_create(FIRST), &[]).unwrap();

        let outcome = outcome_of(order, Err("refused".to_owned()));

        assert!(
            matches!(&outcome, WorkOutcome::TakeOverIssueCreated { item, taken_at, .. }
                if item.as_str() == "acme-api-482" && *taken_at == Timestamp::new(FIRST).unwrap()),
            "{outcome:?}"
        );
    }

    #[test]
    fn other_work_orders_no_create() {
        let read = Work::ReadSetup {
            repo: RepoName::new("acme/api").unwrap(),
        };

        assert!(order_of(&read, &[]).is_none());
    }
}
