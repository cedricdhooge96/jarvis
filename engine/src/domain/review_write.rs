//! The review write of a review item (the Review desk): the one enum for the three review
//! events, a review's line thread, and the send in flight. Every review send takes one path:
//! the answer (or Automatic) stores a [`PendingSend`], a PR read checks the head, and only then
//! the review goes out, once.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What a review says. The quick read's proposal, the sent verdict, the deep review's draft and
/// the Review card's answers all use it, so one word means one thing on every path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReviewEvent {
    /// Approve the PR at the reviewed commit.
    Approve,
    /// Ask for changes before a merge.
    RequestChanges,
    /// Comment without a verdict.
    Comment,
}

/// The side of the diff a thread is on. Only the new side: a review comments on the code the
/// PR brings, and a thread on a removed line has no head line to stay on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DiffSide {
    /// The PR's head.
    Right,
}

/// One comment of a review on a line of the PR's diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewThread {
    /// The file, from the repository's root.
    pub path: String,
    /// The line in that file at the head.
    pub line: u32,
    /// The side of the diff.
    pub side: DiffSide,
    /// What the comment says.
    pub body: String,
}

/// Where a send in flight stands: an engine restart in `Sending` cannot know whether GitHub
/// took the review, so one PR read decides instead of a second try.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendPhase {
    /// The user (or Automatic) said send; the head is not read yet.
    Confirmed,
    /// The one try went out.
    Sending,
}

/// Engine-only: a review the user confirmed and the engine has not sent yet. It holds the
/// user's text, so it never reaches the HUD or a paired device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSend {
    /// The full oid of the commit the review is for.
    pub head: String,
    /// What the review says.
    pub event: ReviewEvent,
    /// The review's text.
    pub body: String,
    /// Its line comments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<ReviewThread>,
    /// Where the send stands.
    pub phase: SendPhase,
    /// The fast lane's batch approval sent it, so the lane is checked again at the read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lane: bool,
    /// A deep review's draft: its Comment or Request changes still goes at the commit that was
    /// reviewed after the head moved (the draft is tied to that commit), an Approve does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
}
