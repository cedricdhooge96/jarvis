//! The automated QA run's call (issue #67): for a `qa` card's Run automated QA, one `claude -p`
//! on the Item's machine, in its Worker's worktree, that drives a headless browser with
//! Playwright through the card's tests. Its work folder is made first in the helper's stage folder
//! (`qa_run::run_folder`, as the design copies folder is), and each screenshot the answer names is
//! read back from there (at most [`MAX_SHOT_BYTES`]) for the actor to store as an asset; then the
//! folder is deleted (`unstage`, helper 10), whatever the run came to. The
//! prompt, schema, call and parse are `domain::qa_run`'s; this module makes the call and sends what
//! it came to, as one [`WorkOutcome::QaRan`].
//!
//! One try: a run takes minutes in a browser and is paid, so a refused answer fails the run, and
//! the user presses Run automated QA again. A helper that goes during the call is no try: the call
//! runs again once the host is back, at most [`HOST_LOSSES`] times.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use super::queue::Rater;
use super::rate::{PrintCall, PrintFailure, duration_words, fence_id, run_print};
use crate::domain::cli_agent::SessionLock;
use crate::domain::cli_agent::seen_after;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::qa_run::{
    FOLDER_NOTE, FOLDER_NOTE_TEXT, MAX_SHOT_BYTES, QA_RUN_COST_CAP_STOP, QA_RUN_TIMEOUT, RanTest,
    RunAnswer, RunInput, ShotBytes, parse_run, run_call, run_folder, run_prompt, shot_asset,
};

use crate::domain::routing::Bounds;
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{
    AgentResult, HostName, ItemId, QaTest, QuestionId, RepoName, Timestamp, WorkOutcome,
};
use crate::host::{HostClient, RatingHost};

/// How often the host may go during the call before the run counts as failed.
const HOST_LOSSES: usize = 3;

/// One automated QA run, as the actor builds it from the store ([`Work::RunQa`] with the card's
/// facts).
///
/// [`Work::RunQa`]: crate::domain::Work::RunQa
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaRunOrder {
    /// The Item.
    pub item: ItemId,
    /// Its `qa` Question.
    pub question: QuestionId,
    /// When the run was asked: its key.
    pub at: Timestamp,
    /// The Item's repository: the host of its clone runs the call.
    pub repo: RepoName,
    /// Its Worker's name: the worktree the call runs in.
    pub name: WorkerName,
    /// The issue's number, or a request Item's `req-<k>`.
    pub n: String,
    /// The card's address.
    pub url: String,
    /// The commit under test.
    pub sha: String,
    /// The card's login; `""` for none.
    pub login: String,
    /// The card's tests.
    pub tests: Vec<QaTest>,
    /// The repository's floor and ceiling (`repo_settings::bounds_of`): the call runs within
    /// them (issue #108).
    pub bounds: Bounds,
    /// The machine the Item's work runs on; none: the first machine that holds the clone.
    pub host: Option<HostName>,
}

/// Runs the automated QA of `order` (see the module's doc): one [`WorkOutcome::QaRan`], and the
/// `workspace.usage` its call's stream carried ([`WorkOutcome::Agent`], none when it carried
/// none).
pub(super) async fn run(
    rater: Arc<Rater>,
    order: QaRunOrder,
) -> (WorkOutcome, Option<WorkOutcome>) {
    let (outcome, agent) = ask(&rater, &order).await;
    if let Err(reason) = &outcome {
        tracing::info!(item = %order.item, reason, "the automated QA run failed");
    }
    let outcome = WorkOutcome::QaRan {
        item: order.item,
        question: order.question,
        at: order.at,
        outcome,
    };
    (outcome, agent)
}

/// The call on the host of the Item's clone, waited for while it is down; beside what it came to,
/// the `workspace.usage` of its stream.
async fn ask(
    rater: &Rater,
    order: &QaRunOrder,
) -> (Result<Vec<RanTest>, String>, Option<WorkOutcome>) {
    let mut seen = None;
    let mut hosts = rater.hosts.clone();
    let mut losses = 0;
    loop {
        let (clone, client, tools) = match hosts.rating_host_on(&order.repo, order.host.as_ref()) {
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
                return (Err("the hosts stopped".to_owned()), seen);
            }
            RatingHost::Unfit { reason, .. } => return (Err(reason), seen),
            RatingHost::NoClone => {
                return (Err(crate::host::no_clone_reason(order.host.as_ref())), seen);
            }
        };
        let folder = match folder_on(&client, order).await {
            Ok(folder) => folder,
            Err(reason) => return (Err(reason), seen),
        };
        let folder_text = folder.to_string_lossy().into_owned();
        let fence = match fence_id() {
            Ok(fence) => fence,
            Err(reason) => return (Err(reason), seen),
        };
        let prompt = match run_prompt(&RunInput {
            n: &order.n,
            repo: order.repo.as_str(),
            url: &order.url,
            sha: &order.sha,
            login: &order.login,
            folder: &folder_text,
            tests: &order.tests,
            fence: &fence,
        }) {
            Ok(prompt) => prompt,
            Err(error) => return (Err(error.to_string()), seen),
        };
        let call = PrintCall {
            cwd: worktree_of(&clone, &order.name),
            call: run_call(&folder_text, &order.bounds),
            lock: Some(SessionLock::on_host(&tools.home)),
            tools: *tools,
            prompt,
            timeout: QA_RUN_TIMEOUT,
            spent_on: Some((order.item.clone(), BuiltInStep::Qa)),
        };
        let (read, agent) = run_print(&client, &call).await;
        seen = seen_after(agent, seen);
        let answers = match read {
            Ok(result) if result.stopped_at_cost_cap() => {
                tracing::info!(item = %order.item, cost_usd = result.cost_usd, "the automated QA run stopped at its cost cap");
                unstage(&client, order).await;
                return (Err(QA_RUN_COST_CAP_STOP.to_owned()), seen);
            }
            Ok(result) => answers_of(order, result),
            Err(PrintFailure::Refused(reason)) => Err(reason),
            Err(PrintFailure::TimedOut) => Err(format!(
                "the run took longer than its {}",
                duration_words(QA_RUN_TIMEOUT)
            )),
            Err(PrintFailure::HostLost) => {
                losses += 1;
                if losses == HOST_LOSSES {
                    return (
                        Err(format!(
                            "the host was lost {HOST_LOSSES} times during the run"
                        )),
                        seen,
                    );
                }
                tracing::info!(item = %order.item, losses, "the host went during the automated QA run: it runs again");
                continue;
            }
        };
        let ran = match answers {
            Ok(answers) => Ok(with_shots(&client, order, &folder, answers).await),
            Err(reason) => Err(reason),
        };
        unstage(&client, order).await;
        return (ran, seen);
    }
}

/// The run's work folder on `client`'s host (`qa_run::run_folder`, in its stage folder), made by
/// staging its note there.
async fn folder_on(client: &HostClient, order: &QaRunOrder) -> Result<PathBuf, String> {
    let paths = client
        .stage(
            &run_folder(&order.item, &order.at),
            &[(FOLDER_NOTE, FOLDER_NOTE_TEXT.as_bytes())],
        )
        .await
        .map_err(|error| format!("the work folder could not be made: {error}"))?;
    paths
        .first()
        .and_then(|note| note.parent())
        .map(Path::to_path_buf)
        .ok_or_else(|| "the stage call named no path".to_owned())
}

/// Deletes the run's work folder on `client`'s host once its screenshots are read (bounded
/// resources, Task 6): the screenshots are assets by now. A delete that fails is logged only:
/// the run's result stands.
async fn unstage(client: &HostClient, order: &QaRunOrder) {
    if let Err(error) = client.unstage(&run_folder(&order.item, &order.at)).await {
        tracing::info!(item = %order.item, %error, "the automated QA run's folder was not deleted");
    }
}

/// The run's answers in `result`, logged with its cost as a rating's is; or why there are none:
/// `is_error`, no `structured_output`, or the object `parse_run` refuses.
fn answers_of(order: &QaRunOrder, result: AgentResult) -> Result<Vec<RunAnswer>, String> {
    // Outside the macro: `tracing` has a `Value` of its own.
    let usage = result.usage.clone().unwrap_or(Value::Null);
    tracing::info!(
        item = %order.item,
        cost_usd = result.cost_usd,
        %usage,
        is_error = result.is_error,
        "an automated QA run ended"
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
    let ids: Vec<&str> = order.tests.iter().map(|test| test.id.as_str()).collect();
    parse_run(&object, &ids).map_err(|refusal| refusal.to_string())
}

/// Each answer with its screenshot read back from `folder` (none when the run named none, or the
/// file is missing, larger than [`MAX_SHOT_BYTES`] or unreadable: the verdict stays).
async fn with_shots(
    client: &HostClient,
    order: &QaRunOrder,
    folder: &Path,
    answers: Vec<RunAnswer>,
) -> Vec<RanTest> {
    let mut ran = Vec::with_capacity(answers.len());
    for answer in answers {
        let shot = match &answer.screenshot {
            Some(file) => shot_of(client, order, folder, &answer.id, file).await,
            None => None,
        };
        ran.push(RanTest {
            id: answer.id,
            verdict: answer.verdict,
            evidence: answer.evidence,
            shot,
        });
    }
    ran
}

/// Test `test`'s screenshot `file` in `folder`, as its asset and bytes.
async fn shot_of(
    client: &HostClient,
    order: &QaRunOrder,
    folder: &Path,
    test: &str,
    file: &str,
) -> Option<(crate::domain::Attachment, ShotBytes)> {
    let path = crate::domain::path_on(folder, file);
    match client.read(&path, MAX_SHOT_BYTES).await {
        Ok(Some(found)) => {
            let size = u64::try_from(found.bytes.len()).ok()?;
            let asset = shot_asset(&order.question, &order.at, test, file, size)?;
            Some((asset, ShotBytes(found.bytes)))
        }
        Ok(None) => {
            tracing::info!(item = %order.item, test, file, "a screenshot is missing or too large");
            None
        }
        Err(error) => {
            tracing::info!(item = %order.item, test, file, %error, "a screenshot could not be read");
            None
        }
    }
}
