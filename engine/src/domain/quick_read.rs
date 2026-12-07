//! The quick read of a review item (the Review desk): one model read of a PR at its head, or a
//! read by rule that costs no token. Its rules come with the quick read's tasks; this module
//! holds the read's shape, which the HUD draws.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::Timestamp;
use super::review_write::ReviewEvent;

/// How much a PR could break, as the quick read judged it. Only a read can take a row out of
/// the fast lane, never put one in, so a high word is never weighed against the facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReadRisk {
    /// Little could break.
    Low,
    /// Something could break.
    Medium,
    /// Much could break.
    High,
}

/// One quick read of a review item's PR at one head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QuickRead {
    /// The full oid of the head it read: a read of an older head is no read of this one.
    pub head: String,
    /// What the PR does, in a few sentences.
    pub summary: String,
    /// How much it could break.
    pub risk: ReadRisk,
    /// The answer it proposes; none when it proposes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub proposed: Option<ReviewEvent>,
    /// The review text it proposes; none for an approval with nothing to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub draft: Option<String>,
    /// The engine read it by rule from the change facts, with no model call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub by_rule: bool,
    /// The diff was over the size cap and was cut: such a row is never in the fast lane.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub over_cap: bool,
    /// Why the read failed; a failed read admits nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// When it was read.
    pub at: Timestamp,
}
