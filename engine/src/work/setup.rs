//! A repository's Setup read ([`Work::ReadSetup`], user-flow spec §5.3): on the first host that
//! holds its clone, its tracked paths (`git ls-files -z`, the engine's fixed `git` read), the
//! text of each file `setup_detect::files_to_read` names (the helper's `read`, at most 256 KiB
//! each: a larger or absent file is not read), `setup_detect::detect`, then, when `gaps` is not
//! empty, one `claude -p` call (`domain::setup_call`: read-only, on the repository's rater's
//! model and effort as the Run's usage reading lowers it, `routing::call_for_window`) whose
//! `structured_output` fills the gap rows. The rules are the domain's; this module does the I/O
//! and sends one [`WorkOutcome::SetupRead`], beside the `workspace.usage` the call's stream carried.
//!
//! The call is made once, with no retry: a call that fails (a refusal, a timeout, its cost cap,
//! an error result) or a value the rules refuse leaves its rows empty, and the proposal still
//! lands. While the host is down the read waits for it, and says so (`read_setup`'s `says`: the
//! Run shows the host awaited, as for a rating); a host that goes during the read is
//! waited for again and the read starts over (the call too), at most [`HOST_LOSSES`] times;
//! after the last loss the read gives the last detection that finished, its gaps empty, and
//! fails only when none did. A host that cannot run the call (no `claude`, no home folder) is
//! still read: the detection lands with its gaps empty, and the log says why. The read fails,
//! with its reason, when no host holds the clone, the hosts stop, or the paths do not list.
//!
//! [`Work::ReadSetup`]: crate::domain::Work::ReadSetup

use crate::domain::repo_setup::MachineTie;
use std::collections::BTreeMap;

use serde_json::Value;

use super::rate::{Git, PrintCall, PrintFailure, duration_words, fence_id, git, run_print, said};
use crate::domain::HostName;
use crate::domain::flow::RaterSettings;
use crate::domain::repo_setup::SetupProposal;
use crate::domain::routing::{self, BIG_REPO_ARGV, UsageReading};
use crate::domain::setup_call::{SETUP_TIMEOUT, fill_gaps, setup_call, setup_prompt};
use crate::domain::setup_detect::{FileFacts, Gap, detect, files_to_read, gaps};
use crate::domain::{AgentResult, HostTools, RepoName, WorkOutcome, rating_object};
use crate::host::{HostClient, HostError, HostTokens, RatingHost};

/// How many times the host may go during one read before it fails.
const HOST_LOSSES: usize = 3;

/// The most of a file the read takes (the helper's `read` cap).
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// The most of `git ls-files -z` the read takes: far more names than any clone the engine
/// works in; past it the read fails rather than detect on a cut list.
const MAX_PATHS_BYTES: usize = 16 * 1024 * 1024;

/// Why a read fails when no host holds the clone.
const NO_CLONE: &str = "no host holds a clone";

/// One setup read, as the Run builds it from what its ratings read of the store.
#[derive(Debug, Clone)]
pub struct SetupOrder {
    /// The repository.
    pub repo: RepoName,
    /// Its settings: the call runs on its rater's model class and effort.
    pub settings: RaterSettings,
    /// The Run's newest usage reading: a `c4` call runs on `c3` from 60 % of the week.
    pub reading: Option<UsageReading>,
    /// The repository's Tie (user-flow P5, review I3): the read runs on an `Order`'s first
    /// ticked machine that holds the clone, never the first in host order.
    pub tie: MachineTie,
}

/// Reads the Setup of `order.repo` (see the module's doc): one [`WorkOutcome::SetupRead`], and
/// the `workspace.usage` the call's stream carried ([`WorkOutcome::Agent`], none when no call ran or
/// its stream carried no windows). `says` hears the host the read waits for while it is down
/// (`Some`), and `None` once it is up, as a rating's wait says it: the Run then shows the host
/// awaited.
pub async fn read_setup(
    hosts: HostTokens,
    order: SetupOrder,
    says: impl Fn(Option<HostName>) + Send + Sync,
) -> (WorkOutcome, Option<WorkOutcome>) {
    let (outcome, agent) = read(hosts, &order, &says).await;
    if let Err(reason) = &outcome {
        tracing::info!(repo = %order.repo, reason, "the setup read failed");
    }
    let outcome = WorkOutcome::SetupRead {
        repo: order.repo,
        outcome,
    };
    (outcome, agent)
}

/// The host a read runs on, once it is up.
pub(super) struct Ready {
    pub(super) clone: std::path::PathBuf,
    pub(super) client: HostClient,
    /// Its tools for the call, or why it cannot run one (`RatingHost::Unfit`).
    pub(super) tools: Result<HostTools, String>,
}

/// The host went during a step of the read.
struct Lost;

/// The read's steps, again from the host's wait after each loss.
async fn read(
    mut hosts: HostTokens,
    order: &SetupOrder,
    says: &(impl Fn(Option<HostName>) + Sync),
) -> (Result<SetupProposal, String>, Option<WorkOutcome>) {
    let mut seen = None;
    // The last detection that finished: a host lost during every call still gives it.
    let mut last = None;
    for _ in 0..HOST_LOSSES {
        let ready = match ready(&mut hosts, (&order.repo, &order.tie), says).await {
            Ok(ready) => ready,
            Err(reason) => return (Err(reason), seen),
        };
        let proposal = match detected(&ready).await {
            Ok(Ok(proposal)) => proposal,
            Ok(Err(reason)) => return (Err(reason), seen),
            Err(Lost) => {
                tracing::info!(repo = %order.repo, "the host went during the setup read: it reads again");
                continue;
            }
        };
        last = Some(proposal.clone());
        let gaps = gaps(&proposal);
        let Some(call) = setup_call(&order.settings, &gaps) else {
            return (Ok(proposal), seen);
        };
        let tools = match &ready.tools {
            Ok(tools) => tools.clone(),
            Err(reason) => return (Ok(unfilled(proposal, &order.repo, reason)), seen),
        };
        let (call, lowered) = routing::call_for_window(call, order.reading.as_ref());
        if let Some((from, to)) = lowered {
            tracing::info!(repo = %order.repo, %from, %to, "the setup call runs a class lower: the week is high");
        }
        let fence = match fence_id() {
            Ok(fence) => fence,
            Err(reason) => return (Ok(unfilled(proposal, &order.repo, &reason)), seen),
        };
        let prompt = match setup_prompt(&order.repo, &proposal, &gaps, &fence) {
            Ok(prompt) => prompt,
            Err(error) => {
                return (
                    Ok(unfilled(proposal, &order.repo, &error.to_string())),
                    seen,
                );
            }
        };
        let print = PrintCall {
            cwd: ready.clone.clone(),
            call,
            tools,
            prompt,
            timeout: SETUP_TIMEOUT,
            lock: None,
            spent_on: None,
        };
        let (asked, agent) = run_print(&ready.client, &print).await;
        seen = agent.or(seen);
        let reason = match asked {
            Ok(result) => match answer_of(&order.repo, result) {
                Ok(answer) => return (Ok(filled(proposal, &gaps, &answer, &order.repo)), seen),
                Err(reason) => reason,
            },
            Err(PrintFailure::Refused(reason)) => reason,
            Err(PrintFailure::TimedOut) => format!(
                "the setup call ran past its {} timeout",
                duration_words(SETUP_TIMEOUT)
            ),
            Err(PrintFailure::HostLost) => {
                tracing::info!(repo = %order.repo, "the host went during the setup call: it reads again");
                continue;
            }
        };
        return (Ok(unfilled(proposal, &order.repo, &reason)), seen);
    }
    let reason = format!("the host was lost {HOST_LOSSES} times during the setup read");
    match last {
        Some(proposal) => (Ok(unfilled(proposal, &order.repo, &reason)), seen),
        None => (Err(reason), seen),
    }
}

/// The host of `repo`'s clone once it is up with a live client, waiting while it is down (one
/// that cannot run the call too, with why; `says` hears the host it waits for, then `None`);
/// why not when no host holds the clone or the hosts stopped.
pub(super) async fn ready(
    hosts: &mut HostTokens,
    (repo, tie): (&RepoName, &MachineTie),
    says: &impl Fn(Option<HostName>),
) -> Result<Ready, String> {
    let mut waiting = false;
    let ready = waited(hosts, (repo, tie), says, &mut waiting).await;
    if waiting {
        says(None);
    }
    ready
}

/// [`ready`]'s wait; `waiting` is set once it said a host.
async fn waited(
    hosts: &mut HostTokens,
    (repo, tie): (&RepoName, &MachineTie),
    says: &impl Fn(Option<HostName>),
    waiting: &mut bool,
) -> Result<Ready, String> {
    loop {
        match hosts.rating_host_tied(repo, tie) {
            RatingHost::Ready {
                clone,
                client,
                tools,
                ..
            } => {
                return Ok(Ready {
                    clone,
                    client,
                    tools: Ok(*tools),
                });
            }
            RatingHost::Down { host } => {
                tracing::info!(%repo, %host, "the setup read waits for its host");
                if !*waiting {
                    *waiting = true;
                    says(Some(host));
                }
                if !hosts.changed().await {
                    return Err("the hosts stopped".to_owned());
                }
            }
            RatingHost::Unfit {
                reason,
                clone,
                client,
            } => {
                return Ok(Ready {
                    clone,
                    client,
                    tools: Err(reason),
                });
            }
            RatingHost::NoClone => return Err(NO_CLONE.to_owned()),
        }
    }
}

/// The detection's proposal for the clone on `ready`: its paths, the files it reads, then
/// `detect`. `Ok(Err)` when the paths did not list; [`Lost`] when the host went.
async fn detected(ready: &Ready) -> Result<Result<SetupProposal, String>, Lost> {
    let paths = match tracked_paths(ready).await? {
        Ok(paths) => paths,
        Err(reason) => return Ok(Err(reason)),
    };
    let mut texts = BTreeMap::new();
    for path in files_to_read(&paths) {
        match ready
            .client
            .read(&crate::domain::path_on(&ready.clone, &path), MAX_FILE_BYTES)
            .await
        {
            Ok(Some(file)) => {
                texts.insert(path, String::from_utf8_lossy(&file.bytes).into_owned());
            }
            Ok(None) => {
                tracing::info!(clone = %ready.clone.display(), path, "a setup file is absent or over 256 KiB: not read");
            }
            Err(HostError::Gone { .. }) => return Err(Lost),
            Err(error) => {
                tracing::warn!(clone = %ready.clone.display(), path, %error, "a setup file did not read");
            }
        }
    }
    Ok(Ok(detect(&FileFacts { paths, texts })))
}

/// The clone's tracked paths, relative to its root with `/`; why not when the list did not
/// read; [`Lost`] when the host went.
async fn tracked_paths(ready: &Ready) -> Result<Result<Vec<String>, String>, Lost> {
    let argv = BIG_REPO_ARGV.map(str::to_owned).to_vec();
    let listed = match git(&ready.client, &ready.clone, argv, MAX_PATHS_BYTES).await {
        Git::Out(stdout) => Ok(stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect()),
        Git::Lost => return Err(Lost),
        Git::TooLong => Err("the clone's tracked paths are over 16 MiB".to_owned()),
        Git::TimedOut => Err("git ls-files ran past its timeout".to_owned()),
        Git::Failed { ended, stderr } => Err(format!("git ls-files {ended}{}", said(&stderr))),
        Git::Refused(error) => Err(format!("git ls-files failed: {error}")),
    };
    Ok(listed)
}

/// The call's answer in `result`, logged with its cost as a rating's is; or why there is none:
/// its cost cap, `is_error`, no `structured_output`.
fn answer_of(repo: &RepoName, result: AgentResult) -> Result<Value, String> {
    // Outside the macro: `tracing` has a `Value` of its own.
    let usage = result.usage.clone().unwrap_or(Value::Null);
    tracing::info!(%repo, cost_usd = result.cost_usd, %usage, is_error = result.is_error, "a setup call ended");
    if result.stopped_at_cost_cap() {
        return Err("the setup call stopped at its cost cap".to_owned());
    }
    rating_object(result)
}

/// `proposal` with its `gaps` filled from `answer`; each value the rules refused is logged.
fn filled(proposal: SetupProposal, gaps: &[Gap], answer: &Value, repo: &RepoName) -> SetupProposal {
    let (proposal, refused) = fill_gaps(proposal, gaps, answer);
    for reason in refused {
        tracing::info!(%repo, reason, "a value of the setup call was refused: its row stays empty");
    }
    proposal
}

/// `proposal` as the detection left it, after a setup call that gave nothing, logged with why.
fn unfilled(proposal: SetupProposal, repo: &RepoName, reason: &str) -> SetupProposal {
    tracing::info!(%repo, reason, "the setup call gave nothing: its gaps stay empty");
    proposal
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::answer_of;
    use crate::domain::{AgentResult, CliAgent, RepoName};

    /// The result object of a stream whose `result` line holds `fields`.
    fn result(fields: &serde_json::Value) -> AgentResult {
        let mut line = fields.clone();
        line["type"] = json!("result");
        CliAgent::Claude
            .read_output(&format!("{line}\n"))
            .result
            .unwrap()
    }

    fn repo() -> RepoName {
        RepoName::new("acme/demo").unwrap()
    }

    #[test]
    fn a_setup_answer_is_the_structured_output() {
        let answer = json!({"devServer": null});
        let read = answer_of(
            &repo(),
            result(&json!({"is_error": false, "structured_output": answer})),
        );
        assert_eq!(read, Ok(answer));
    }

    #[test]
    fn a_setup_call_with_no_answer_says_why() {
        let none = answer_of(
            &repo(),
            result(&json!({"is_error": false, "result": "done"})),
        );
        assert_eq!(none, Err("the result has no structured_output".to_owned()));
        let error = answer_of(&repo(), result(&json!({"is_error": true, "result": "no"})));
        assert_eq!(error, Err("claude reported an error: no".to_owned()));
        let capped = answer_of(
            &repo(),
            result(&json!({"subtype": "error_max_budget_usd", "is_error": true})),
        );
        assert_eq!(
            capped,
            Err("the setup call stopped at its cost cap".to_owned())
        );
    }
}
