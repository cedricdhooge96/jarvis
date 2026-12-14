//! The Run's GitHub writes (Plan 2C, spec §7 and §8): a Research report's comment and issues
//! (P4 Task 7: [`comment`], [`open_issue`]) and the On Hold
//! proposal's writes, which the poll's task runs ([`super::poll::PollWork`]) so its own writes
//! never wake it. Each runs through `GithubClient::mutate`, so under the write guard nothing
//! is sent and it answers [`WriteOutcome::Guarded`] (or [`Opened::Guarded`]); the node-id
//! reads run under the guard too. It decides nothing: what an outcome commits is
//! `rules`'. Plan 3A Task 10: the follow's thread resolves, the AI reviewer asked again
//! and the stale re-request. Spec §9.1: the claim's assign ([`assign`]). User-flow P1 Task 11: a
//! fix round's reply on a review thread ([`reply`]). Issue #152: CI that did not start started
//! by a close and reopen of the PR ([`start_ci`]). The Review desk, Task 10: a review item's
//! review, sent once ([`submit_review`]).

use std::collections::BTreeMap;

use super::{patiently, wait_out};
use crate::domain::IssueNodeId;
use crate::domain::ai_reviewer::AiReviewer;
use crate::domain::follow::{AskAgain, NO_BOT_ID};
use crate::domain::hold::NewIssue;
use crate::domain::pr_merge::{MergeOrder, MergeOutcome};
use crate::domain::review_write::{ReviewEvent, ReviewThread, SendError, SendOutcome};
use crate::domain::umbrella;
use crate::domain::{
    CallKind, IssueKey, Opened, PrKey, PrNodeId, ReviewerId, ThreadId, WriteOutcome,
};
use crate::github::pr::{
    ReviewNotSent, add_pull_request_review, close_issue, close_pull_request, merge_pull_request,
    probe_pulls, reopen_pull_request, reply_to_thread, request_reviews, resolve_thread,
};
use crate::github::{
    GithubClient, IssueNode, add_assignees, add_comment, by_repo, create_issue, issue_comments,
    issue_ids, link_blocker, repo_check,
};

/// Comments `body` on the issue `key`: its node id read (`IssueIds`, a read: under the guard
/// too), then `AddComment`, each sat out while GitHub holds it back.
///
/// # Errors
///
/// Why not, with GitHub's words: the issue does not resolve (none, or one the token cannot
/// see), or GitHub refused the read or the comment.
pub(super) async fn comment(
    github: &GithubClient,
    key: &IssueKey,
    body: &str,
) -> Result<WriteOutcome, String> {
    let nodes = nodes_of(github, std::slice::from_ref(key)).await;
    let node = node_of(&nodes, key)?;
    comment_on(github, &node.id, body).await
}

/// The node id and state of each of `keys` (`IssueIds`, one read per repository, sat out
/// while GitHub holds it back): a key that does not resolve is absent, and each key of a
/// repository whose read failed maps to why.
pub(super) async fn nodes_of(
    github: &GithubClient,
    keys: &[IssueKey],
) -> BTreeMap<IssueKey, Result<IssueNode, String>> {
    let mut nodes = BTreeMap::new();
    for (repo, numbers) in by_repo(keys) {
        let read = patiently(github, None, || {
            issue_ids(github, &repo, &numbers, CallKind::UserRead)
        })
        .await;
        for number in numbers {
            let key = IssueKey {
                repo: repo.clone(),
                number,
            };
            match &read {
                Ok(found) => {
                    if let Some(node) = found.get(&number) {
                        nodes.insert(key, Ok(node.clone()));
                    }
                }
                Err(reason) => {
                    nodes.insert(key, Err(reason.clone()));
                }
            }
        }
    }
    nodes
}

/// The node of `key` among `nodes`, or why there is none.
///
/// # Errors
///
/// Its repository's read failed, or it is not an issue this token can read.
pub(super) fn node_of<'a>(
    nodes: &'a BTreeMap<IssueKey, Result<IssueNode, String>>,
    key: &IssueKey,
) -> Result<&'a IssueNode, String> {
    match nodes.get(key) {
        Some(Ok(node)) => Ok(node),
        Some(Err(reason)) => Err(reason.clone()),
        None => Err(format!(
            "{}#{} is not an issue this token can read",
            key.repo, key.number
        )),
    }
}

/// Comments `body` on the issue node `subject_id` (`AddComment`).
///
/// # Errors
///
/// GitHub's words when it refused the comment.
pub(super) async fn comment_on(
    github: &GithubClient,
    subject_id: &str,
    body: &str,
) -> Result<WriteOutcome, String> {
    patiently(github, None, || add_comment(github, subject_id, body)).await
}

/// Adds the user `user_id` (a node id) to the assignees of the issue `key` (spec §9.1, the
/// claim): its node id read (`IssueIds`, a read: under the guard too), then `AddAssignees`,
/// each sat out while GitHub holds it back. It removes nobody.
///
/// # Errors
///
/// Why not, with GitHub's words: the issue does not resolve, or GitHub refused the read or the
/// assign.
pub(super) async fn assign(
    github: &GithubClient,
    key: &IssueKey,
    user_id: &str,
) -> Result<WriteOutcome, String> {
    let nodes = nodes_of(github, std::slice::from_ref(key)).await;
    let node = node_of(&nodes, key)?;
    let users = [user_id];
    patiently(github, None, || add_assignees(github, &node.id, &users)).await
}

/// Links the issue node `blocker_id` as a blocker of the issue node `issue_id` (`LinkBlocker`,
/// `addBlockedBy`).
///
/// # Errors
///
/// GitHub's words when it refused the link.
pub(super) async fn link(
    github: &GithubClient,
    issue_id: &str,
    blocker_id: &str,
) -> Result<WriteOutcome, String> {
    patiently(github, None, || link_blocker(github, issue_id, blocker_id)).await
}

/// Opens the blocking issue `new` (2C-U12): its repository read first (`RepoCheck`, a read:
/// under the guard too), which must have issues on and a permission for the token, then
/// `CreateIssue`.
///
/// # Errors
///
/// The repository does not resolve, has issues off or gives the token no permission, or
/// GitHub refused the read or the write, with its words.
pub(super) async fn open_issue(github: &GithubClient, new: &NewIssue) -> Result<Opened, String> {
    let repo = patiently(github, None, || {
        repo_check(github, &new.repo, CallKind::UserRead)
    })
    .await?
    .filter(|repo| repo.readable && repo.issues)
    .ok_or_else(|| format!("{} cannot open an issue for this token", new.repo))?;
    patiently(github, None, || {
        create_issue(github, &repo.id, &new.title, &new.body)
    })
    .await
}

/// What [`resolve`] did: each thread's outcome, and the AI reviewer's.
pub(super) type Resolution = (
    Vec<(ThreadId, Result<WriteOutcome, String>)>,
    Option<(AiReviewer, Result<WriteOutcome, String>)>,
);

/// Resolves each of `threads` (`ResolveReviewThread`, Task 10), then, when one did not fail
/// (resolved, or held by the write guard), asks the AI reviewer of `ask_again` to review PR
/// `pr` again (`RequestReviews` with its bot's id, 3A-U5); each sat out while GitHub holds it
/// back. With no bot id read nothing is sent and its outcome says why.
pub(super) async fn resolve(
    github: &GithubClient,
    pr: &PrNodeId,
    threads: &[ThreadId],
    ask_again: Option<&AskAgain>,
) -> Resolution {
    let mut outcomes = Vec::with_capacity(threads.len());
    for thread in threads {
        let outcome = patiently(github, None, || resolve_thread(github, thread)).await;
        outcomes.push((thread.clone(), outcome));
    }
    let any = outcomes.iter().any(|(_, outcome)| outcome.is_ok());
    let asked = match ask_again {
        Some(ask) if any => {
            let outcome = match &ask.id {
                Some(id) => {
                    let bots = std::slice::from_ref(id);
                    patiently(github, None, || request_reviews(github, pr, &[], bots)).await
                }
                None => Err(NO_BOT_ID.to_owned()),
            };
            Some((ask.reviewer, outcome))
        }
        _ => None,
    };
    (outcomes, asked)
}

/// Merges the PR of `order` at its head (`MergePullRequest` with `expectedHeadOid`, Plan 3A
/// Task 12), sat out while GitHub holds it back: never tried again on a refusal (a moved
/// head, a rule), which is the outcome, with GitHub's words; a call that failed is refused
/// with its reason.
pub(super) async fn merge(github: &GithubClient, order: &MergeOrder) -> MergeOutcome {
    patiently(github, None, || {
        merge_pull_request(github, &order.pr, &order.head, order.method)
    })
    .await
    .unwrap_or_else(MergeOutcome::Refused)
}

/// Asks the people `reviewers` to review PR `pr` again (`RequestReviews`, Task 10's stale
/// re-request), sat out while GitHub holds it back.
///
/// # Errors
///
/// GitHub's words when it refused the request.
pub(super) async fn re_request(
    github: &GithubClient,
    pr: &PrNodeId,
    reviewers: &[ReviewerId],
) -> Result<WriteOutcome, String> {
    patiently(github, None, || request_reviews(github, pr, reviewers, &[])).await
}

/// Posts the Worker's reply `body` on the review thread `thread` (`AddPullRequestReviewThreadReply`,
/// user-flow P1 Task 11), sat out while GitHub holds it back.
///
/// # Errors
///
/// GitHub's words when it refused the reply.
pub(super) async fn reply(
    github: &GithubClient,
    thread: &ThreadId,
    body: &str,
) -> Result<WriteOutcome, String> {
    patiently(github, None, || reply_to_thread(github, thread, body)).await
}

/// Closes the issue `key` (`CloseIssue`, `COMPLETED`; Plan 3A Task 13), its node id read
/// first (a read: under the guard too), `comment` posted on it before when given (Task 14's
/// umbrella) and not among its comments yet (`umbrella::posted`: a close sent again, or one
/// the engine died in, posts it once), each sat out while GitHub holds it back.
///
/// # Errors
///
/// Why not, with GitHub's words: the issue does not resolve, or GitHub refused a read, the
/// comment or the close.
pub(super) async fn close(
    github: &GithubClient,
    key: &IssueKey,
    comment: Option<&str>,
) -> Result<WriteOutcome, String> {
    let nodes = nodes_of(github, std::slice::from_ref(key)).await;
    let node = node_of(&nodes, key)?;
    if let Some(body) = comment {
        let comments = patiently(github, None, || {
            issue_comments(github, &key.repo, key.number, CallKind::UserRead)
        })
        .await?;
        if !umbrella::posted(&comments, body) {
            comment_on(github, &node.id, body).await?;
        }
    }
    // Two reads of an umbrella in flight can each send its close: the second finds it closed.
    if !node.open {
        return Ok(WriteOutcome::Sent);
    }
    let id = IssueNodeId::new(node.id.clone());
    patiently(github, None, || close_issue(github, &id)).await
}

/// Starts CI that did not start on the PR `pr` (issue #152): `ClosePullRequest`, then
/// `ReopenPullRequest`, each sat out while GitHub holds it back; the PR keeps its approvals.
/// Under the write guard nothing is sent ([`WriteOutcome::Guarded`]).
///
/// # Errors
///
/// GitHub's words when the close fails, or when the reopen fails after it: then the PR stays
/// closed and the words say so.
pub(super) async fn start_ci(github: &GithubClient, pr: &PrNodeId) -> Result<WriteOutcome, String> {
    let closed = patiently(github, None, || close_pull_request(github, pr)).await?;
    if closed == WriteOutcome::Guarded {
        return Ok(WriteOutcome::Guarded);
    }
    patiently(github, None, || reopen_pull_request(github, pr))
        .await
        .map_err(|reason| {
            format!("the PR is closed and did not reopen: {reason}; reopen it on GitHub")
        })
}

/// Sends a review item's review of PR `key` (node id `pr`) saying `event` with `body` and its
/// `threads` at `commit`: the PR's head read first (`ProbePulls`, a read: under the guard too,
/// sat out while GitHub holds it back), then `AddPullRequestReview` tried once. A wait before
/// that request left (a rate limit) is sat out and the head read again; a refusal is GitHub's
/// words; an answer lost after the request left is [`SendError::Lost`] and nothing more is
/// sent: the next PR read decides.
///
/// A review whose `commit` is not the head this read finds is never sent
/// ([`SendError::HeadMoved`]), as `review_write::at_read` rules: only a deep review's `draft`
/// Comment or Request changes goes at the commit it reviewed. Task 2 Step 1 measured that
/// GitHub accepts a review with an older `commitOID` and stores it at that older commit;
/// whether such a stale approval counts for the newer head was not measured, so the send fails
/// closed rather than leave an approval of code the user did not read.
///
/// # Errors
/// As [`SendError`] says.
pub async fn submit_review(
    github: &GithubClient,
    key: &PrKey,
    pr: &PrNodeId,
    (commit, event, draft): (&str, ReviewEvent, bool),
    (body, threads): (&str, &[ReviewThread]),
) -> Result<SendOutcome, SendError> {
    let numbers = [key.number];
    loop {
        let lines = patiently(github, None, || {
            probe_pulls(github, &key.repo, &numbers, CallKind::UserRead)
        })
        .await
        .map_err(SendError::Refused)?;
        let head = lines.get(&key.number).map(|line| line.head_oid.as_str());
        let Some(head) = head else {
            return Err(SendError::Refused(format!(
                "{}#{} does not read",
                key.repo, key.number
            )));
        };
        let drafted = draft && event != ReviewEvent::Approve;
        if head != commit && !drafted {
            return Err(SendError::HeadMoved);
        }
        match add_pull_request_review(github, pr, commit, event, (body, threads)).await {
            Ok(outcome) => return Ok(outcome),
            Err(ReviewNotSent::Wait(state)) => wait_out(github, &state).await,
            Err(ReviewNotSent::Refused(reason)) => return Err(SendError::Refused(reason)),
            Err(ReviewNotSent::Lost { reason, left_at }) => {
                return Err(SendError::Lost { reason, left_at });
            }
        }
    }
}
