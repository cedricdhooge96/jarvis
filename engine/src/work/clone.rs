//! A repository's clone onto a machine it is tied to that has none ([`Work::CloneRepo`],
//! user-flow P5 D11, P5-R12, P5-R15), and the trust entry at a connect the user made
//! ([`Work::TrustAtConnect`], D12, P5-R14). The actor runs both on tasks of their own, so they
//! need no batch: the first launch connects a repository before any batch exists.
//!
//! The clone goes into the machine's first clone folder that is not the home folder itself
//! (P5-R23), else `~/Repositories`
//! (`host::clone_root`), through the helper's own recipe (`helper::clone`: the address built
//! from the checked owner and name, the publish's hardening, the GitHub CLI's credentials on the
//! command only). Only a ticked machine that is up clones (`HostTokens::clone_place`). A clone
//! git refused is the reason git gave ([`why_failed`]). With `trust` (the repository's connect
//! was the user's), the new clone's trust entry is written there after a scan that finds it (the
//! helper trusts only a scanned clone); a write that fails leaves the first start's write.
//!
//! [`Work::CloneRepo`]: crate::domain::Work::CloneRepo
//! [`Work::TrustAtConnect`]: crate::domain::Work::TrustAtConnect

use std::path::{Path, PathBuf};

use crate::domain::{HostName, RepoName};
use crate::host::HostTokens;
use crate::host::client::{CommandExit, HostClient};

/// One clone to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneOrder {
    /// The repository.
    pub repo: RepoName,
    /// The machine it goes onto.
    pub host: HostName,
    /// Whether the new clone's trust entry is written too: the repository's connect was the
    /// user's `repoSetup` doc (D12).
    pub trust: bool,
}

/// Why a clone git ran did not end `0`: its last `fatal:` line, else its last line with words,
/// else its code.
#[must_use]
pub fn why_failed(exit: &CommandExit) -> String {
    if exit.timed_out {
        return "the clone took over 30 minutes and was stopped".to_owned();
    }
    if let Some(not_run) = &exit.not_run {
        return not_run.clone();
    }
    let lines = || {
        exit.tail
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
    };
    lines()
        .rfind(|line| line.starts_with("fatal:"))
        .or_else(|| lines().next_back())
        .map_or_else(
            || match exit.code {
                Some(code) => format!("git clone ended with code {code}"),
                None => "git clone was stopped".to_owned(),
            },
            str::to_owned,
        )
}

/// Clones `order.repo` onto `order.host`: the new clone's folder, or why not.
///
/// # Errors
/// Why the clone was not made, in words: the machine is unknown, unticked or down, the helper
/// refused it (a folder that exists), or git failed.
pub async fn clone_repo(hosts: HostTokens, order: CloneOrder) -> Result<PathBuf, String> {
    let (client, root, roots) = hosts.clone_place(&order.host)?;
    let (owner, name) = order
        .repo
        .as_str()
        .split_once('/')
        .ok_or_else(|| format!("{} is no owner/name", order.repo))?;
    let (exit, path) = client
        .clone_repo((owner, name), &root)
        .await
        .map_err(|error| error.to_string())?;
    let (Some(0), Some(path)) = (exit.code, path) else {
        return Err(why_failed(&exit));
    };
    tracing::info!(repo = %order.repo, host = %order.host, path = %path.display(), "cloned");
    if order.trust {
        trust_new_clone(&client, &roots, &path).await;
    }
    Ok(path)
}

/// The trust entry of the new clone at `path` written through `client`, after a scan of
/// `roots` that finds it (the helper trusts only a clone of its last scan); a failure is
/// logged: the first start still writes a missing entry.
async fn trust_new_clone(client: &HostClient, roots: &[PathBuf], path: &Path) {
    let trusted = match client.clones(roots).await {
        Ok(_) => client
            .trust(path, true)
            .await
            .map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    match trusted {
        Ok(true) => tracing::info!(path = %path.display(), "trusted at connect"),
        Ok(false) => tracing::warn!("the trust entry was not in the file after the write"),
        Err(reason) => tracing::warn!(reason, "the trust entry was not written"),
    }
}

/// Writes the trust entry of `repo`'s clone on the ticked machine `host` (D12): the clone its
/// last scan found there.
///
/// # Errors
/// Why it was not written: the machine is unknown, unticked or down, holds no clone of the
/// repository, or the helper's write failed.
pub async fn trust_at_connect(
    hosts: HostTokens,
    repo: RepoName,
    host: HostName,
) -> Result<PathBuf, String> {
    let (client, _, _) = hosts.clone_place(&host)?;
    let clone = hosts
        .clones_on(&host)
        .remove(&repo)
        .ok_or_else(|| format!("{host} holds no clone of {repo}"))?;
    match client.trust(&clone, true).await {
        Ok(true) => Ok(clone),
        Ok(false) => Err("the entry was not in the file after the write".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::why_failed;
    use crate::host::client::CommandExit;

    fn exit(code: Option<i32>, tail: &str) -> CommandExit {
        CommandExit {
            code,
            signal: None,
            timed_out: false,
            not_run: None,
            tail: tail.to_owned(),
            stdout: None,
            truncated: false,
        }
    }

    /// D11: a failed clone says why, in git's own words.
    #[test]
    fn a_failed_clone_says_why_in_gits_words() {
        let tail = "Cloning into 'demo'...\nremote: Repository not found.\nfatal: repository 'https://github.com/acme/demo.git/' not found\n";
        assert_eq!(
            why_failed(&exit(Some(128), tail)),
            "fatal: repository 'https://github.com/acme/demo.git/' not found"
        );
        assert_eq!(
            why_failed(&exit(Some(1), "")),
            "git clone ended with code 1"
        );
        assert_eq!(
            why_failed(&exit(Some(1), "Cloning into 'demo'...\nbad\n")),
            "bad"
        );
    }
}
