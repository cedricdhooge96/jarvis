//! The QA author's call (spec §4, Manual QA; Plan 2B Task 7): for a Worker's `QA: <url> @
//! <sha>` line, one `claude -p` on Sonnet in the Worker's worktree on its host, with the
//! issue read again from GitHub (Ruling 2B-P9), the change's diff stat and files (the
//! engine's two fixed `git` reads), the round and the earlier round the actor read from the
//! store, and after an earlier round the diff since its commit (two more fixed reads, issue #95),
//! all on stdin. The prompt, schema, argv and the parse are `domain::qa`'s; this
//! module makes the calls and sends what they came to, as one [`WorkOutcome::Qa`].
//!
//! A refused answer (a call that failed, an object `parse_qa` refuses) runs once more with
//! the reason appended to the prompt, as the rater's retry does; the second refusal is
//! `QaOutcome::Failed`. A helper that goes during a call is no try: the same try runs again
//! once the host is back, at most [`HOST_LOSSES`] times.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use super::queue::Rater;
use super::rate::{PrintCall, PrintFailure, duration_words, fence_id, git_read, run_print};
use crate::domain::cli_agent::seen_after;
use crate::domain::flow::StepSettings;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::qa::{
    EarlierRound, QA_COST_CAP_STOP, QA_TIMEOUT, QaAnswer, QaInput, QaOutcome, diffstat_argv,
    files_argv, parse_qa, qa_call, qa_prompt, since_diffstat_argv, since_files_argv,
    since_patch_argv, since_patch_of,
};
use crate::domain::qa_port::QaFor;
use crate::domain::routing::Bounds;
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{
    AgentResult, CallKind, HostName, IssueKey, ItemId, RepoName, WorkOutcome, rating_fields,
};
use crate::github::read_rating_facts;
use crate::host::RatingHost;

/// How many tries the author has: the first, and one with the first one's reason.
const TRIES: usize = 2;

/// How often the host may go during one try before it counts as failed.
const HOST_LOSSES: usize = 3;

/// What a `git` read the prompt names is when it did not read.
const NOT_READ: &str = "(not read)";

/// One QA author's call, as the actor builds it from the store ([`Work::Qa`] with the
/// Item's round and its earlier round).
///
/// [`Work::Qa`]: crate::domain::Work::Qa
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaOrder {
    /// The Item.
    pub item: ItemId,
    /// Its batch, whose board's project fields the issue's read takes; none for loose work.
    pub batch: Option<crate::domain::BatchId>,
    /// Its repository: the host of its clone runs the call.
    pub repo: RepoName,
    /// Its Worker's name: the worktree the change is built in.
    pub name: WorkerName,
    /// The issue's number, or a request Item's `req-<k>`.
    pub n: String,
    /// The issue to read again; none for a request-born Item.
    pub issue: Option<IssueKey>,
    /// A request-born Item's text, its facts.
    pub request: Option<String>,
    /// The `QA:` line's URL, or `n/a`.
    pub url: String,
    /// The `QA:` line's commit.
    pub sha: String,
    /// The round (`qa::round_of`).
    pub round: u32,
    /// The Item's newest earlier QA round, its plan with each verdict and note
    /// (`qa::earlier_of`, issue #95); none in round 1.
    pub earlier: Option<EarlierRound>,
    /// The user's note on Approve of the Item's approved work plan (issue #87).
    pub note: Option<String>,
    /// The Worker's report on its change, its PR text with the limits it found (issue #81).
    pub report: Option<String>,
    /// Step 10's settings: its full prompt and "Your instructions" (D15).
    pub step: StepSettings,
    /// The repository's floor and ceiling (`repo_settings::bounds_of`): the call runs within
    /// them (issue #108).
    pub bounds: Bounds,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
    /// The QA server's environment values with its port (issue #83, `qa_port::filled`).
    pub server_env: Vec<String>,
    /// What the author reads about the Setup's production preview (issue #85,
    /// `qa_preview::author_sentence`).
    pub preview: String,
    /// Whose QA it plans (Task 17d): the outcome carries it back to the rules that take it.
    pub target: QaFor,
}

/// Runs the QA author for `order` (see the module's doc): one [`WorkOutcome::Qa`], and the
/// `workspace.usage` its last call's stream carried ([`WorkOutcome::Agent`], none when no call's
/// did).
pub(super) async fn author(
    rater: Arc<Rater>,
    order: QaOrder,
) -> (WorkOutcome, Option<WorkOutcome>) {
    let (outcome, agent) = match facts_of(&rater, &order).await {
        Ok(facts) => ask(&rater, &order, &facts).await,
        Err(reason) => (QaOutcome::Failed(reason), None),
    };
    if let QaOutcome::Failed(reason) = &outcome {
        tracing::info!(item = %order.item, reason, "the QA author failed");
    }
    let outcome = WorkOutcome::Qa {
        item: order.item,
        url: order.url,
        sha: order.sha,
        round: order.round,
        target: order.target,
        outcome,
    };
    (outcome, agent)
}

/// The issue as the author reads it: the rating's facts read again under the GraphQL budget
/// (one JSON line), or a request-born Item's text.
async fn facts_of(rater: &Rater, order: &QaOrder) -> Result<String, String> {
    let Some(key) = &order.issue else {
        // One JSON string, as the issue's facts are one JSON line (Task 8 fix round 2, I6b).
        let words = order.request.clone().unwrap_or_default();
        return Ok(serde_json::Value::String(words).to_string());
    };
    let project = rater.project_of(order.batch.as_ref());
    let fields = rating_fields(
        &rater.setup_of(&key.repo),
        &rater.flow(&key.repo, &order.item),
    );
    let facts = super::patiently(&rater.github, None, || {
        read_rating_facts(
            &rater.github,
            key,
            &fields,
            project.as_deref(),
            CallKind::UserRead,
        )
    })
    .await?;
    // Bounded as every prompt that reads the issue holds it (issue #33).
    Ok(crate::domain::issue_facts::prompt_facts(&facts))
}

/// The author's tries on the host of the Item's clone, waited for while it is down; beside
/// what they came to, the `workspace.usage` of the last call whose stream carried the windows.
#[expect(clippy::too_many_lines, reason = "the try loop reads as one piece")]
async fn ask(rater: &Rater, order: &QaOrder, facts: &str) -> (QaOutcome, Option<WorkOutcome>) {
    let mut refused: Option<String> = None;
    let mut seen = None;
    let mut hosts = rater.hosts.clone();
    for _ in 0..TRIES {
        let mut losses = 0;
        let reason = loop {
            let (clone, client, tools) =
                match hosts.rating_host_on(&order.repo, order.host.as_ref()) {
                    RatingHost::Ready {
                        clone,
                        client,
                        tools,
                        ..
                    } => (clone, client, tools),
                    RatingHost::Down { .. } => {
                        if hosts.changed().await {
                            continue;
                        }
                        return (QaOutcome::Failed("the hosts stopped".to_owned()), seen);
                    }
                    RatingHost::Unfit { reason, .. } => return (QaOutcome::Failed(reason), seen),
                    RatingHost::NoClone => {
                        let reason = crate::host::no_clone_reason(order.host.as_ref());
                        return (QaOutcome::Failed(reason), seen);
                    }
                };
            let worktree = worktree_of(&clone, &order.name);
            let diff = diff_of(&client, &worktree, order).await;
            // The facts and a second try's refusal are fenced data: a fence id new per try.
            let fence = match fence_id() {
                Ok(fence) => fence,
                Err(reason) => return (QaOutcome::Failed(reason), seen),
            };
            let prompt = match qa_prompt(&QaInput {
                n: &order.n,
                repo: order.repo.as_str(),
                worktree: &worktree,
                url: &order.url,
                sha: &order.sha,
                round: order.round,
                earlier: order.earlier.as_ref(),
                since_diffstat: &diff.since_diffstat,
                since_files: &diff.since_files,
                since_patch: &diff.since_patch,
                facts,
                note: order.note.as_deref(),
                report: order.report.as_deref(),
                diffstat: &diff.diffstat,
                files: &diff.files,
                refused: refused.as_deref(),
                fence: &fence,
                step: &order.step,
                server_env: &order.server_env,
                preview: &order.preview,
            }) {
                Ok(prompt) => prompt,
                Err(error) => return (QaOutcome::Failed(error.to_string()), seen),
            };
            let call = PrintCall {
                cwd: worktree,
                call: qa_call(&order.bounds),
                tools: *tools,
                prompt,
                timeout: QA_TIMEOUT,
                lock: None,
                spent_on: Some((order.item.clone(), BuiltInStep::Qa)),
            };
            let (read, agent) = run_print(&client, &call).await;
            // Every arm: a stream cut short keeps the windows that arrived.
            seen = seen_after(agent, seen);
            match read {
                // Paid, so never tried again, as a rating's stop.
                Ok(result) if result.stopped_at_cost_cap() => {
                    tracing::info!(item = %order.item, cost_usd = result.cost_usd, "the QA author stopped at its cost cap");
                    return (QaOutcome::Failed(QA_COST_CAP_STOP.to_owned()), seen);
                }
                Ok(result) => match answer_of(&order.item, result, order.earlier.as_ref()) {
                    Ok(answer) => return (answer.into(), seen),
                    Err(reason) => break reason,
                },
                Err(PrintFailure::Refused(reason)) => break reason,
                Err(PrintFailure::TimedOut) => {
                    break format!(
                        "the QA author ran past its {} timeout",
                        duration_words(QA_TIMEOUT)
                    );
                }
                Err(PrintFailure::HostLost) => {
                    losses += 1;
                    if losses == HOST_LOSSES {
                        break format!(
                            "the host was lost {HOST_LOSSES} times during the QA author"
                        );
                    }
                    tracing::info!(item = %order.item, losses, "the host went during the QA author: it runs again");
                }
            }
        };
        tracing::info!(item = %order.item, reason, "a QA author try failed");
        refused = Some(reason);
    }
    (QaOutcome::Failed(refused.unwrap_or_default()), seen)
}

/// The author's answer in `result`, logged with its cost as a rating's is; or why there is
/// none: `is_error`, no `structured_output`, or the object `parse_qa` refuses.
fn answer_of(
    item: &ItemId,
    result: AgentResult,
    earlier: Option<&EarlierRound>,
) -> Result<QaAnswer, String> {
    // Outside the macro: `tracing` has a `Value` of its own.
    let usage = result.usage.clone().unwrap_or(Value::Null);
    tracing::info!(
        %item,
        cost_usd = result.cost_usd,
        %usage,
        is_error = result.is_error,
        "a QA author call ended"
    );
    if result.is_error {
        return Err(format!(
            "claude reported an error: {}",
            result.text.unwrap_or_default()
        ));
    }
    let object = result
        .structured
        .ok_or_else(|| "the result has no structured_output".to_owned())?;
    parse_qa(&object, earlier).map_err(|refusal| refusal.to_string())
}

/// The engine's fixed `git` reads of the change for one try: its size and files against the
/// default branch, and after an earlier round its size and files since that round's commit
/// (issue #95); each [`NOT_READ`] when it did not read.
struct Diff {
    diffstat: String,
    files: String,
    since_diffstat: String,
    since_files: String,
    since_patch: String,
}

/// The [`Diff`] of `order`'s commit, read in `worktree`.
async fn diff_of(client: &crate::host::HostClient, worktree: &Path, order: &QaOrder) -> Diff {
    let (since_diffstat, since_files, since_patch) = match &order.earlier {
        Some(earlier) => (
            summary_of(
                client,
                worktree,
                since_diffstat_argv(&earlier.sha, &order.sha),
            )
            .await,
            files_of(client, worktree, since_files_argv(&earlier.sha, &order.sha)).await,
            patch_of(client, worktree, since_patch_argv(&earlier.sha, &order.sha)).await,
        ),
        None => (
            NOT_READ.to_owned(),
            NOT_READ.to_owned(),
            NOT_READ.to_owned(),
        ),
    };
    Diff {
        diffstat: summary_of(client, worktree, diffstat_argv(&order.sha)).await,
        files: files_of(client, worktree, files_argv(&order.sha)).await,
        since_diffstat,
        since_files,
        since_patch,
    }
}

/// The hunks a `git diff --patch` prints, cut at `MAX_SINCE_PATCH` characters
/// (`qa::since_patch_of`), or [`NOT_READ`]; none for `argv` is not read, and an empty diff
/// reads as such.
async fn patch_of(
    client: &crate::host::HostClient,
    worktree: &Path,
    argv: Option<Vec<String>>,
) -> String {
    let Some(argv) = argv else {
        return NOT_READ.to_owned();
    };
    git_read(client, worktree, argv).await.map_or_else(
        || NOT_READ.to_owned(),
        |out| match out.trim() {
            "" => "(no change)".to_owned(),
            patch => since_patch_of(patch),
        },
    )
}

/// A `git diff --stat`'s summary line (the change's size, or the size since the earlier
/// round), or [`NOT_READ`]; none for `argv` is not read.
async fn summary_of(
    client: &crate::host::HostClient,
    worktree: &Path,
    argv: Option<Vec<String>>,
) -> String {
    let Some(argv) = argv else {
        return NOT_READ.to_owned();
    };
    git_read(client, worktree, argv)
        .await
        .and_then(|out| {
            out.lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| NOT_READ.to_owned())
}

/// The files a `git diff --name-only` lists (the changed files, or those changed since the
/// earlier round) joined by ", ", or [`NOT_READ`]; none for `argv` is not read.
async fn files_of(
    client: &crate::host::HostClient,
    worktree: &Path,
    argv: Option<Vec<String>>,
) -> String {
    let Some(argv) = argv else {
        return NOT_READ.to_owned();
    };
    git_read(client, worktree, argv)
        .await
        .map(|out| {
            out.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|files| !files.is_empty())
        .unwrap_or_else(|| NOT_READ.to_owned())
}
