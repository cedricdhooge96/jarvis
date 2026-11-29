//! The Make issues write (user-flow P4, Rulings R23, R24, R25): one issue per entry a card's
//! answer names (a REPORT card's ticked next steps, `domain::research`; a DESIGN card's parts,
//! `domain::brainstorm`), made once only. Each flow keeps its own state and card; this module
//! owns the write's record and how its results land, so both flows share one recovery.
//!
//! - **The record** ([`IssuesWrite`]): the entries whose result has not landed, when the user
//!   answered (a restart reads the issues made since), and how many the write guard held. The
//!   flow stores it on the Item in the commit that closes its card ([`Work::CreateIssues`]).
//! - **Each result as it lands** ([`land`], Ruling R24): made, the entry's number is kept;
//!   held by the guard, counted; refused, a line. The entry leaves the record.
//! - **After a restart** ([`found`]): the repository's issues the engine's login made since the
//!   answer ([`Work::FindIssues`]) are matched by each entry's key line (the last line of its
//!   body); a found one fills its number, only the rest are made again. A read that failed makes
//!   nothing on a guess ([`lost_line`]).
//! - **The pause** ([`held_by_the_pause`]): a write the stored pause holds is not lost.

use serde::{Deserialize, Serialize};

use super::HudState;
use super::github::{FoundIssue, Opened};
use super::ids::{ItemId, Timestamp};
use super::rules::Work;

/// What one entry of a flow's write is called in its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    /// One entry: "next step", "part".
    pub one: &'static str,
    /// Several: "next steps", "parts".
    pub many: &'static str,
}

/// A Make issues write in flight, recorded on the Item in the commit that closes its card, so a
/// restart knows what was sent (Ruling R23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuesWrite {
    /// The entries whose result has not landed yet (each leaves as it lands, R24).
    pub ticked: Vec<usize>,
    /// When the user answered: a restart reads the issues made since (R24).
    pub since: Timestamp,
    /// How many of them the write guard held so far.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub held: usize,
}

/// Whether `count` is zero (serde's `skip_serializing_if`).
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

impl IssuesWrite {
    /// The write of `ticked`, answered at `since`.
    #[must_use]
    pub(crate) fn new(ticked: Vec<usize>, since: &Timestamp) -> Self {
        Self {
            ticked,
            since: since.clone(),
            held: 0,
        }
    }
}

/// What one entry's result did to the write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Landed {
    /// The Item's history line: the issue made, or why it was not.
    pub line: Option<String>,
    /// No entry is left (or the loop said it was its last): the write is no longer pending.
    pub done: bool,
    /// How many entries the write guard held so far.
    pub held: usize,
}

/// The result `outcome` of entry `index` lands on `write` and `made` (parallel to the entries:
/// the number of the issue made from each), the loop's `last` or not (Ruling R24). None when
/// the write does not wait on that entry (a stale result).
pub(crate) fn land(
    write: &mut IssuesWrite,
    made: &mut [Option<u64>],
    index: usize,
    outcome: &Result<Opened, String>,
    last: bool,
    entry: Entry,
) -> Option<Landed> {
    if !write.ticked.contains(&index) {
        return None;
    }
    write.ticked.retain(|left| *left != index);
    let line = match outcome {
        Ok(Opened::Sent { number, .. }) => {
            if let Some(made) = made.get_mut(index) {
                *made = Some(u64::from(*number));
            }
            Some(format!(
                "made issue #{number} from {} {}",
                entry.one,
                index + 1
            ))
        }
        Ok(Opened::Guarded) => {
            write.held += 1;
            None
        }
        Err(reason) => Some(format!(
            "could not make the issue of {} {}: {reason}",
            entry.one,
            index + 1
        )),
    };
    Some(Landed {
        line,
        done: last || write.ticked.is_empty(),
        held: write.held,
    })
}

/// What the read of the issues made since the answer found for `ticked`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// The Item's history lines: each issue found, or why the read did not check.
    pub lines: Vec<String>,
    /// The entries no found issue holds: they are made again.
    pub left: Vec<usize>,
}

/// The issues `found` (the repository's issues the engine's login made since the answer, R24)
/// matched to each of `ticked` by its key line (`key(index)`, a line of the body): a found one
/// fills `made`; the rest are `left`. A read that failed leaves none: nothing is made on a guess.
pub(crate) fn found(
    ticked: &[usize],
    made: &mut [Option<u64>],
    found: &Result<Vec<FoundIssue>, String>,
    key: impl Fn(usize) -> String,
    entry: Entry,
) -> Found {
    let mut lines = Vec::new();
    let mut left = Vec::new();
    match found {
        Ok(issues) => {
            for index in ticked {
                let key = key(*index);
                let hit = issues
                    .iter()
                    .find(|issue| issue.body.lines().any(|line| line.trim() == key));
                match hit {
                    Some(issue) => {
                        if let Some(made) = made.get_mut(*index) {
                            *made = Some(u64::from(issue.number));
                        }
                        lines.push(format!(
                            "found issue #{} of {} {}",
                            issue.number,
                            entry.one,
                            index + 1
                        ));
                    }
                    None => left.push(*index),
                }
            }
        }
        Err(reason) => lines.push(format!("{}: {reason}", lost_line(ticked, entry))),
    }
    Found { lines, left }
}

/// The history line of the issues the write guard held.
#[must_use]
pub(crate) fn would_create(count: usize) -> String {
    match count {
        1 => "would create 1 issue".to_owned(),
        count => format!("would create {count} issues"),
    }
}

/// The `next` of an Item of `flow` ("research", "brainstorm") while its `count` issues are made.
#[must_use]
pub(crate) fn making(flow: &str, count: usize) -> String {
    match count {
        1 => format!("{flow}: making 1 issue"),
        count => format!("{flow}: making {count} issues"),
    }
}

/// The line of a write whose issues a restart could not check (the read of the issues made
/// failed): its creates are not sent again on a guess.
#[must_use]
fn lost_line(ticked: &[usize], entry: Entry) -> String {
    let steps: Vec<String> = ticked.iter().map(|index| (index + 1).to_string()).collect();
    format!(
        "could not check the issues of {} {}: look on GitHub before you make them again",
        entry.many,
        steps.join(", ")
    )
}

/// Whether the pause in `state` holds a GitHub write of Item `id`'s card (its issues, a
/// report's comment): that write is not lost at a restart, as the pause is stored; Resume
/// sends it.
#[must_use]
pub(crate) fn held_by_the_pause(state: &HudState, id: &ItemId) -> bool {
    state.workspace.paused.as_ref().is_some_and(|paused| {
        paused.held.iter().any(|work| {
            matches!(work, Work::CreateIssues { item, .. } | Work::Comment { item, .. } if item == id)
        })
    })
}
