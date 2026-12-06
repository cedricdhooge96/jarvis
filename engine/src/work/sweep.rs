//! The sweep's reads (bounded resources, Task 13): what really exists on each machine that is
//! up, for `domain::sweep::compare`. Reads only: nothing is removed and no history line is
//! written.
//!
//! On each connected machine whose clones were scanned ([`HostTokens::room_targets`]) it reads
//! `claude agents --json --all` (the agents poll's own read, `workers::agents`), `git worktree
//! list --porcelain` in each clone of a repository with a setup, the helper's `stages`, the
//! `sizes` of the Jarvis-looking worktrees (`.claude/worktrees/gh-*`), the `procs` whose
//! folder is in one of them, the `ports` of the setups (each dev server's port, its Worker
//! ports and the fixed QA port) and, through the helper's `command` (whose `PATH` is the
//! user's), `docker ps -a --format json`. The worktrees are listed in each clone of a
//! repository with a setup or with a record whose clean up has not landed; the repositories
//! read are kept (`Reality::repos_read`), so a record of another one has its worktree unknown.
//! The machines are read at the same time, each within [`READ_LIMIT`]: a machine that is down,
//! one of whose reads fails, or one that does not answer in time (a half-open link) is
//! [`Seen::Unknown`], and the next sweep can run. Two reads are not the machine's answer and do
//! not make it unknown: `docker` not on its path (no containers: [`Docker::Absent`]) or its
//! list failing (a daemon that does not run: [`Docker::Unread`]), and a helper that cannot read
//! processes' folders on its system (`procs` unsupported, Windows: `Reality::procs_read`
//! false). A machine with no clone has no row read (`Reality::rows_read` false: Jarvis's
//! sessions run in its clones) and no Docker list asked ([`Docker::NoClone`]).
//!
//! The helper's `stages`, `sizes` and `procs` run on its blocking pool, which no `cancel`
//! stops: the client sends no second of a kind while the first has not answered (final review
//! I4, `HostClient`'s `HostError::Busy`), so a sweep after one that a machine left unanswered
//! finds it unknown at once and adds no stuck thread there.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use super::rate::git_read;
use super::workers;
use crate::domain::sweep::{
    ContainerSeen, Docker, Reality, Seen, containers_of, is_jarvis_looking, worktrees_of,
};
use crate::domain::{HostName, RepoName};
use crate::host::protocol::{CommandCall, OutputKeep};
use crate::host::{HostClient, HostTokens};

/// `git worktree list --porcelain`: each worktree of a clone, its branch and its folder.
const WORKTREES_ARGV: [&str; 4] = ["git", "worktree", "list", "--porcelain"];

/// `docker ps -a --format json`: every container, one JSON object per line.
const DOCKER_ARGV: [&str; 5] = ["docker", "ps", "-a", "--format", "json"];

/// How long `docker ps` may take.
const DOCKER_TIMEOUT: Duration = Duration::from_secs(20);

/// How long one machine's reads may take in all: past it the machine is unknown this sweep.
/// Well under `domain::sweep::SWEEP_EVERY`, so a machine that hangs never holds the next sweep.
pub(crate) const READ_LIMIT: Duration = Duration::from_mins(2);

/// What the sweep reads besides the machines: the repositories with a setup, each with the
/// ports its setup names (the dev servers' ports, their Worker ports and the fixed QA port),
/// and the repositories a record names whose clean up has not landed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SweepTargets {
    /// Each repository with a setup, and its setup's ports.
    pub ports: BTreeMap<RepoName, BTreeSet<u16>>,
    /// Each repository a record names whose clean up has not landed.
    pub recorded: BTreeSet<RepoName>,
    /// The setups' fixed QA ports, among `ports`: a listening one is the QA server's.
    pub qa_ports: BTreeSet<u16>,
}

impl SweepTargets {
    /// Whether the worktrees of a clone of `repo` are listed.
    fn lists(&self, repo: &RepoName) -> bool {
        self.ports.contains_key(repo) || self.recorded.contains(repo)
    }
}

/// Reads each machine that is up now, all at the same time: what it holds, or
/// [`Seen::Unknown`] (a read failed, or the machine did not answer within [`READ_LIMIT`]). A
/// machine left out is down (or not scanned yet): unknown too.
pub(crate) async fn read(
    hosts: &HostTokens,
    targets: &SweepTargets,
) -> BTreeMap<Option<HostName>, Seen> {
    let mut reads = tokio::task::JoinSet::new();
    for (host, client, _) in hosts.room_targets() {
        let clones: Vec<(RepoName, PathBuf)> = hosts
            .every_clone_on(&host)
            .into_iter()
            .filter(|(repo, _)| targets.lists(repo))
            .collect();
        let any_clone = hosts.host_with_clone(&host, &[]).map(|(_, clone)| clone);
        let targets = targets.clone();
        reads.spawn(async move {
            let read =
                tokio::time::timeout(READ_LIMIT, reality(&client, &clones, any_clone, &targets))
                    .await;
            let seen = match read {
                Ok(Ok(reality)) => Seen::Known(reality),
                Ok(Err(why)) => {
                    tracing::warn!(%host, why, "the sweep could not read the machine: unknown");
                    Seen::Unknown
                }
                Err(_) => {
                    tracing::warn!(%host, "the machine did not answer the sweep in time: unknown");
                    Seen::Unknown
                }
            };
            (host, seen)
        });
    }
    let mut seen = BTreeMap::new();
    while let Some(done) = reads.join_next().await {
        // A read that panicked leaves its machine out: unknown, as a machine down.
        if let Ok((host, read)) = done {
            seen.insert(Some(host), read);
        }
    }
    seen
}

/// What `client`'s machine holds: the worktrees of `clones` (each a clone of a repository
/// with a setup), the rows and Docker read in `any_clone`; why not, when a read failed.
async fn reality(
    client: &HostClient,
    clones: &[(RepoName, PathBuf)],
    any_clone: Option<PathBuf>,
    targets: &SweepTargets,
) -> Result<Reality, String> {
    let mut reality = Reality::default();
    for (repo, clone) in clones {
        let argv = WORKTREES_ARGV.iter().map(|arg| (*arg).to_owned()).collect();
        let text = git_read(client, clone, argv)
            .await
            .ok_or_else(|| format!("git worktree list did not read in {}", clone.display()))?;
        reality.worktrees.extend(worktrees_of(repo, &text));
        reality.repos_read.insert(repo.clone());
    }
    let measured: Vec<usize> = (0..reality.worktrees.len())
        .filter(|at| is_jarvis_looking(&reality.worktrees[*at]))
        .collect();
    let roots: Vec<PathBuf> = measured
        .iter()
        .map(|at| reality.worktrees[*at].path.clone())
        .collect();
    if roots.is_empty() {
        reality.procs_read = true;
    } else {
        let sizes = client
            .sizes(&roots)
            .await
            .map_err(|error| error.to_string())?;
        for (at, bytes) in measured.iter().zip(sizes) {
            reality.worktrees[*at].bytes = bytes;
        }
        let (procs, supported) = client
            .procs(&roots)
            .await
            .map_err(|error| error.to_string())?;
        reality.procs = procs;
        reality.procs_read = supported;
    }
    reality.stages = client.stages().await.map_err(|error| error.to_string())?;
    let ports: Vec<u16> = clones
        .iter()
        .filter_map(|(repo, _)| targets.ports.get(repo))
        .flatten()
        .copied()
        .collect::<BTreeSet<u16>>()
        .into_iter()
        .collect();
    reality.qa_ports = targets.qa_ports.clone();
    if !ports.is_empty() {
        reality.listening = client
            .ports(&ports)
            .await
            .map_err(|error| error.to_string())?;
    }
    reality.docker = Docker::NoClone;
    if let Some(clone) = any_clone {
        reality.rows_read = true;
        reality.rows = workers::agents(client, &clone)
            .await
            .map_err(|ran| match ran {
                workers::Ran::Lost => "the machine went".to_owned(),
                workers::Ran::Failed(why) => why,
            })?;
        let (docker, containers) = docker(client, clone).await?;
        reality.docker = docker;
        reality.containers = containers;
    }
    Ok(reality)
}

/// `docker ps -a --format json` in `clone` through the helper's `command`: absent when no
/// `docker` is on the machine's path, unread when it did not answer well; an error only when
/// the machine did not answer.
async fn docker(
    client: &HostClient,
    clone: PathBuf,
) -> Result<(Docker, Vec<ContainerSeen>), String> {
    let call = CommandCall {
        argv: DOCKER_ARGV.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: clone,
        timeout_ms: u64::try_from(DOCKER_TIMEOUT.as_millis()).unwrap_or(u64::MAX),
        env: BTreeMap::new(),
        env_remove: Vec::new(),
        stdin: None,
        output: OutputKeep::Whole {
            max_bytes: OutputKeep::MAX_WHOLE_BYTES,
        },
    };
    let exit = client
        .command(call)
        .await
        .map_err(|error| error.to_string())?;
    if exit.not_run.is_some() {
        return Ok((Docker::Absent, Vec::new()));
    }
    if exit.code != Some(0) || exit.timed_out || exit.truncated {
        return Ok((Docker::Unread, Vec::new()));
    }
    let text = exit.stdout.unwrap_or_default();
    Ok((Docker::Read, containers_of(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Final review I4: a machine whose `stages` never answers is unknown to the sweep, and the
    /// next sweep sends it no second `stages`: it is unknown at once.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_second_sweep_sends_no_second_stages_to_a_machine_that_never_answered() {
        use crate::host::client::quiet_helper;

        let dir = tempfile::tempdir().unwrap();
        let client = quiet_helper::connect(dir.path(), None).await;
        let targets = SweepTargets::default();
        let short = Duration::from_millis(300);

        let first = tokio::time::timeout(short, reality(&client, &[], None, &targets)).await;
        assert!(
            first.is_err(),
            "the first sweep's read did not answer: unknown"
        );
        for _ in 0..2 {
            let again = tokio::time::timeout(short, reality(&client, &[], None, &targets))
                .await
                .expect("a later sweep does not wait on it");
            assert!(again.is_err(), "unknown again, never absent");
        }

        tokio::time::sleep(short).await;
        assert_eq!(quiet_helper::sent(dir.path()), ["stages"]);
    }
}
