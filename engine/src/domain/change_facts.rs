//! The change facts of a review item (the Review desk): what GitHub says a PR changes, read
//! with no token. Its rules come with the quick read's tasks; this module holds the shape.
//! Every fact that was not read stays unknown (`None` or `false`), and an unknown fact never
//! admits a row to the read by rule or to the fast lane.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What kind of change a PR is, from its files and its bot's signed commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChangeKind {
    /// A dependency bump: lock and manifest files only.
    Bump,
    /// Documentation only.
    Docs,
    /// Tests only.
    Tests,
    /// Any other change.
    Other,
}

/// What one head of a PR changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChangeFacts {
    /// The full oid of the head they were read at: facts of an older head admit nothing.
    pub head: String,
    /// What kind of change it is.
    pub kind: ChangeKind,
    /// The changed lines, additions plus deletions.
    pub lines: u32,
    /// Every changed file was read (the list is as long as the PR's `changedFiles`).
    pub files_complete: bool,
    /// Every commit of the PR is the bot's, as GitHub signed it, and the whole list was read.
    pub bot_commits_only: bool,
    /// A bump's major version change; none when not a bump or not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub major: Option<bool>,
    /// A bump's security fix; none when not a bump or not read. "No security fix" needs positive
    /// evidence (the maintainer's point 9(a), from Dependabot's real PRs): every commit is
    /// GitHub-signed for Dependabot and its message has an `update-type:
    /// version-update:semver-*` line, the body lacks the security footer "You can disable
    /// automated security fix PRs for this repo from the Security Alerts page.", and the PR has
    /// no security label. Anything else is a security fix, or unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub security: Option<bool>,
}
