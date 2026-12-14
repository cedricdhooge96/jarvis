//! The engine's one GitHub client, over HTTPS to the REST and GraphQL APIs (spec §2).
//!
//! [`GithubClient`] reads the rate-limit headers of every answer into one budget per resource,
//! keeps the reserve, backs off after a limit or a failure, and publishes whether its calls go
//! through as a [`GithubState`](crate::domain::GithubState). The rules it follows are pure and
//! live in `domain::github`; this module is the HTTP around them.
//!
//! The token comes from a [`TokenSource`], in production [`HostTokens`] (`gh auth token` on the
//! first host that is logged in). It is kept in memory only, and never logged or put into an
//! error.

mod board;
mod client;
pub mod issue;
pub mod pick;
pub mod pr;
mod probe;
mod rating;
pub mod repos;
pub(crate) mod reviews;

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

pub(crate) use board::by_repo;
pub use board::{
    BoardIds, MoveOutcome, ReadError, ScopeItem, ScopeRead, issue_cards, move_status, read_issue,
    read_issues, read_issues_of, read_scope, read_scope_as,
};
pub(crate) use client::GraphqlError;
pub use client::{
    Attempt, GITHUB_API, GithubClient, GithubOptions, GraphqlData, Mutation, MutationError,
    RestReply,
};
pub(crate) use issue::{
    Carded, CreateRefusal, IssueNode, Viewer, WriteOutcome, add_assignees, add_comment,
    add_issue_to_project, add_sub_issue, card_iteration, create_assigned_issue, create_issue,
    create_issue_once, issue_comments, issue_ids, issues_made_since, link_blocker, repo_check,
    set_iteration, viewer_id,
};
pub(crate) use probe::probe_pulls_only;
pub use probe::{probe_scope, probe_with_pulls};
pub use rating::read_rating_facts;
pub use reqwest::Url;

use self::board::{failed, first_error};
use crate::domain::{RepoName, Resource, Timestamp};
use crate::host::HostTokens;

/// A mutation through [`GithubClient::mutate`]: GitHub's answer, or none under the guard.
async fn sent(
    client: &GithubClient,
    operation: &'static str,
    query: &'static str,
    variables: Value,
) -> Result<Option<GraphqlData<Value>>, ReadError> {
    match client
        .mutate::<_, Value>(operation, query, variables)
        .await
        .map_err(|error| failed(client, error))?
    {
        Mutation::Sent(answer) => Ok(Some(answer)),
        Mutation::Guarded => Ok(None),
    }
}

/// A mutation whose answer only says whether it applied: `applied` reads GitHub's `data`, and
/// one it does not read as applied fails as [`required`] says. Under the guard nothing is sent.
async fn write_outcome(
    client: &GithubClient,
    operation: &'static str,
    query: &'static str,
    variables: Value,
    applied: impl FnOnce(&Value) -> bool,
    otherwise: impl FnOnce() -> String,
) -> Result<WriteOutcome, ReadError> {
    let Some(answer) = sent(client, operation, query, variables).await? else {
        return Ok(WriteOutcome::Guarded);
    };
    required(
        answer,
        |data| applied(&data).then_some(WriteOutcome::Sent),
        otherwise,
    )
}

/// What `pick` reads of `answer`'s `data`; with nothing to read, [`ReadError::Permanent`] with
/// GitHub's first error, else `otherwise`.
fn required<D, T>(
    answer: GraphqlData<D>,
    pick: impl FnOnce(D) -> Option<T>,
    otherwise: impl FnOnce() -> String,
) -> Result<T, ReadError> {
    answer
        .data
        .and_then(pick)
        .ok_or_else(|| ReadError::Permanent(first_error(&answer.errors, otherwise)))
}

/// `repository { issue { .. } }`, what a read of one issue answers.
#[derive(Deserialize)]
struct IssueData<I> {
    repository: Option<IssueRepository<I>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueRepository<I> {
    /// The repository's default branch, for a read that asks it (the rating facts').
    #[serde(default)]
    default_branch_ref: Option<BranchName>,
    issue: Option<I>,
}

/// A branch by its name, as `defaultBranchRef { name }` answers it.
#[derive(Deserialize)]
struct BranchName {
    name: String,
}

/// The issue `repo#number` of `answer`; with none, [`ReadError::Permanent`] led by the number.
fn issue_of<I>(
    answer: GraphqlData<IssueData<I>>,
    repo: &RepoName,
    number: u32,
) -> Result<I, ReadError> {
    answer
        .data
        .and_then(|data| data.repository?.issue)
        .ok_or_else(|| {
            ReadError::Permanent(format!(
                "{repo}#{number}: {}",
                first_error(&answer.errors, || "not an issue this token can read"
                    .to_owned())
            ))
        })
}

/// A GitHub token. Its `Debug` never shows the value, and it has no `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// Wraps a token read from `gh auth token`.
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// The value, for the `Authorization` header only.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// What a [`TokenSource`] returns: a boxed future, so the client can hold any source behind
/// one `dyn`.
pub type TokenFuture<'a> = Pin<Box<dyn Future<Output = Result<Token, GithubError>> + Send + 'a>>;

/// Where the client gets its token. Asked on the first call and again after GitHub refused
/// the token (a `401`), so a `gh auth login` on a host whose token was refused recovers
/// without a restart. A host that was not logged in when it connected is not a source until
/// its logins are read again: the next start asks it to (`HostTokens::reread_logins`), as
/// does a Rescan.
pub trait TokenSource: Send + Sync {
    /// The token to send.
    ///
    /// # Errors
    /// [`GithubError::NoToken`] when there is none to be had.
    fn token(&self) -> TokenFuture<'_>;

    /// The account the token is of now (user-flow P5, P5-C7): a token kept for another account
    /// is dropped, so it never follows a machine's login switch. `Err` with the line that names
    /// the logins while the machines' accounts disagree. A fixed token: `Ok(None)`.
    ///
    /// # Errors
    /// The line, while the accounts disagree.
    fn account(&self) -> Result<Option<String>, String> {
        Ok(None)
    }

    /// Waits until the machines are on one account (P5-C7): a write waits on it before it is
    /// sent. At once for a fixed token.
    fn one_account(&self) -> AccountWait<'_> {
        Box::pin(std::future::ready(()))
    }
}

/// What [`TokenSource::one_account`] returns.
pub type AccountWait<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

impl TokenSource for HostTokens {
    /// `gh auth token` on the first ticked host in order whose `gh` is logged in and that is
    /// connected; none while the ticked hosts' logins disagree (P5-C7).
    fn token(&self) -> TokenFuture<'_> {
        Box::pin(async move {
            if let Some(line) = self.accounts_line() {
                return Err(GithubError::NoToken(line));
            }
            let Some((host, client)) = self.github_host() else {
                return Err(GithubError::NoToken(
                    "no connected host is logged in to GitHub (gh auth login)".to_owned(),
                ));
            };
            client
                .token()
                .await
                .map(Token::new)
                .map_err(|error| GithubError::NoToken(format!("host {host}: {error}")))
        })
    }

    fn account(&self) -> Result<Option<String>, String> {
        match self.accounts_line() {
            Some(line) => Err(line),
            None => Ok(self.github_login()),
        }
    }

    fn one_account(&self) -> AccountWait<'_> {
        Box::pin(self.until_one_account())
    }
}

/// Why a GitHub call did not answer what was asked. None of them carries the token.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GithubError {
    /// A rate limit holds this resource's calls back until then; nothing more was sent.
    #[error("GitHub rate-limited the {resource} calls until {}", .until.as_str())]
    Limited {
        /// The limited resource.
        resource: Resource,
        /// When it lifts.
        until: Timestamp,
    },
    /// A probe was not sent: the budget left is the reserve, kept until the reset.
    #[error("the {resource} budget left is the reserve, kept until {}", .until.as_str())]
    Reserved {
        /// The resource.
        resource: Resource,
        /// Its reset.
        until: Timestamp,
    },
    /// No usable answer: no connection, a server error, a body that does not read, or the
    /// token refused.
    #[error("GitHub is unreachable: {reason}")]
    Unreachable {
        /// Why.
        reason: String,
    },
    /// GitHub answered and refused this call (a `4xx` other than a limit or a `401`).
    #[error("GitHub refused the call ({status}): {message}")]
    Refused {
        /// The status.
        status: u16,
        /// GitHub's `message`, when the body has one.
        message: String,
    },
    /// The token source has no token.
    #[error("no GitHub token: {0}")]
    NoToken(String),
    /// The answer read, but not as the type asked for.
    #[error("GitHub's answer has another shape: {0}")]
    Shape(String),
}
