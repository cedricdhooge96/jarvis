//! Pick from GitHub and the push right at a connect (user-flow P5, C10, D13): the two reads of
//! the code host the Repositories screen needs, which the actor runs beside itself (a
//! `Lookup`). Neither is a write, so the two-account rule holds neither back, but while two
//! ticked machines are signed in to GitHub as two accounts no token is given (P5-C7): each
//! read then sends nothing and fails with the line that names the logins, so the HUD shows
//! why, and GitHub's state is not marked unreachable for it.

use crate::domain::CallKind;
use crate::domain::RepoName;
use crate::domain::repo_setup::{RepoAccess, RepoChoice, choices};
use crate::github::issue::repo_check;
use crate::github::repos::viewer_repositories;
use crate::github::{GithubClient, ReadError};
use crate::host::HostTokens;

/// The one-account line while the ticked machines' logins disagree (P5-C7), as a read's
/// refusal.
fn one_account(hosts: &HostTokens) -> Result<(), ReadError> {
    hosts
        .accounts_line()
        .map_or(Ok(()), |line| Err(ReadError::Permanent(line)))
}

/// `github.repos` (C10): the viewer's repositories Pick from GitHub lists, newest push first,
/// each archived one left out, kept by `query` (`repo_setup::choices`).
///
/// # Errors
/// The one-account line (P5-C7) as [`ReadError::Permanent`]; else the read's error.
pub async fn list(
    hosts: &HostTokens,
    github: &GithubClient,
    query: Option<&str>,
) -> Result<Vec<RepoChoice>, ReadError> {
    one_account(hosts)?;
    Ok(choices(viewer_repositories(github).await?, query))
}

/// `repo`'s push right (D13, `Work::ReadAccess`): `RepoCheck`'s `viewerPermission`, once a
/// machine is signed in to GitHub.
///
/// # Errors
/// [`ReadError::Permanent`] with the one-account line (P5-C7), with no machine signed in, or
/// for a repository GitHub does not resolve for the token (review I2: unknown, not read
/// only); else the read's error.
pub async fn read_access(
    hosts: &HostTokens,
    github: &GithubClient,
    repo: &RepoName,
) -> Result<RepoAccess, ReadError> {
    one_account(hosts)?;
    // No token before a machine is signed in: the read waits for the logins, and with none it
    // sends nothing (GitHub's state is not marked unreachable for it).
    if !hosts.logged_in().await {
        return Err(ReadError::Permanent(NO_SIGN_IN.to_owned()));
    }
    let Some(node) = repo_check(github, repo, CallKind::UserRead).await? else {
        // Review I2: GitHub answers `repository: null` for one the token cannot see, or an
        // organisation's whose SAML sign-in it lacks: the right is unknown, never "read only".
        return Err(ReadError::Permanent(format!(
            "{repo} is not visible to this token"
        )));
    };
    Ok(RepoAccess::of(node.permission.as_deref()))
}

/// Why no push right is read: no machine is signed in to GitHub.
const NO_SIGN_IN: &str = "no machine is signed in to GitHub";
