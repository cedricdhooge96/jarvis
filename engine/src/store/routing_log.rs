//! The routing log (spec §8.10): `routing.jsonl` in the data folder, beside `store.json`.
//!
//! One JSON object per line ([`RoutingLine`]): `at`, the instant the rule decided it (its `now`,
//! the one its history lines carry), then the event's own fields with its `kind`. The file is
//! append-only and outlives a Run; the engine never reads it back, never rotates it (the spec's
//! controller's call 31: rotation is a follow-up) and never sends it: no snapshot, frame or
//! gateway answer carries it. A line holds only what its event names (an Item, a repository,
//! cells, signals, times and words of the routing's own): no issue text, prompt, answer or token.
//!
//! The rules return their lines as data with a commit's [`Patch`](crate::domain::Patch); the
//! store appends them once that commit landed, all of one commit in one write, so a commit that
//! failed logs nothing. An append that fails is a `warn!` on stderr and changes nothing: the
//! commit stands, and the Run goes on.
//!
//! A crash can cut the last line short. The next append starts on a new line, so a cut line
//! never fuses with the next one: a reader skips a line that does not parse.
//!
//! The engine owns the file: the data folder's lock (`serve`'s `engine.lock`) keeps a second
//! engine off the folder, and the store's one owner (the actor) is the one writer, so there is
//! no lock of its own.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::domain::routing::RoutingLine;

/// The log's file name, in the data folder.
pub const ROUTING_LOG: &str = "routing.jsonl";

/// Appends `lines` to `routing.jsonl` in `dir`, one JSON object per line, in one write. No line
/// writes nothing: the file is not even made.
///
/// # Errors
/// Any I/O error opening, reading the last byte of, or writing the file; the caller logs it and
/// goes on.
pub fn append(dir: &Path, lines: &[RoutingLine]) -> io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(dir.join(ROUTING_LOG))?;
    let mut bytes = Vec::new();
    if !ends_a_line(&mut file)? {
        bytes.push(b'\n');
    }
    for line in lines {
        serde_json::to_writer(&mut bytes, line).map_err(io::Error::from)?;
        bytes.push(b'\n');
    }
    file.write_all(&bytes)
}

/// Whether `file` is empty or its last byte ends a line: else a crash cut its last line short.
fn ends_a_line(file: &mut File) -> io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0_u8];
    file.read_exact(&mut last)?;
    Ok(last[0] == b'\n')
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::Value;

    use super::*;
    use crate::domain::routing::{
        CardAnswer, CardKind, Clamped, HeldBy, PlanOutcome, RoutingEvent, Trigger, TryKind,
        TryResult,
    };
    use crate::domain::worker::Role;
    use crate::domain::{ItemId, RepoName, Timestamp};

    const AT: &str = "2026-11-13T09:00:00.000Z";

    fn at() -> Timestamp {
        Timestamp::new(AT).unwrap()
    }

    fn item() -> ItemId {
        ItemId::new("acme-demo-7").unwrap()
    }

    /// The keys an event's line holds besides `at` and `kind` (the fields spec §8.10 names, and
    /// nothing more), and the next kind's example: an exhaustive match, so a new kind does not
    /// compile until it is listed here, and the chain from [`first`] reaches every kind.
    fn listed(event: &RoutingEvent) -> (&'static [&'static str], Option<RoutingEvent>) {
        let tier = || "c2/high".parse().unwrap();
        match event {
            RoutingEvent::Rated { .. } => (
                &[
                    "repo",
                    "item",
                    "signals",
                    "bigRepo",
                    "rated",
                    "clamped",
                    "clampedBy",
                ],
                Some(RoutingEvent::Try {
                    item: item(),
                    tier: tier(),
                    try_kind: TryKind::Agent(Role::Cause),
                    trigger: Some(Trigger::Blocked),
                    started: at(),
                    ended: at(),
                    result: TryResult::Fail,
                }),
            ),
            RoutingEvent::Try { .. } => (
                &[
                    "item", "tier", "tryKind", "trigger", "started", "ended", "result",
                ],
                Some(RoutingEvent::Held {
                    item: item(),
                    tier: tier(),
                    held: HeldBy::Guard,
                }),
            ),
            RoutingEvent::Held { .. } => (
                &["item", "tier", "held"],
                Some(RoutingEvent::Window {
                    five_hour: Some(40),
                    seven_day: Some(85),
                }),
            ),
            RoutingEvent::Window { .. } => (
                &["fiveHour", "sevenDay"],
                Some(RoutingEvent::Card {
                    item: item(),
                    card: CardKind::Ceiling,
                    tier: tier(),
                    answer: Some(CardAnswer::Yes),
                }),
            ),
            RoutingEvent::Card { .. } => (
                &["item", "card", "tier", "answer"],
                Some(RoutingEvent::Plan {
                    item: item(),
                    round: 2,
                    outcome: PlanOutcome::Revised,
                }),
            ),
            RoutingEvent::Plan { .. } => (
                &["item", "round", "outcome"],
                Some(RoutingEvent::WindowLowered {
                    item: item(),
                    from: "c4/high".parse().unwrap(),
                    to: "c3/high".parse().unwrap(),
                }),
            ),
            RoutingEvent::WindowLowered { .. } => (&["item", "from", "to"], None),
        }
    }

    /// The chain's first kind, every optional field set.
    fn first() -> RoutingEvent {
        RoutingEvent::Rated {
            repo: RepoName::new("acme/demo").unwrap(),
            item: item(),
            signals: serde_json::from_value(serde_json::json!({
                "size": "one", "clarity": "exact", "novelty": "edit", "risk": "none",
                "tests": "present"
            }))
            .unwrap(),
            big_repo: true,
            rated: "c3/high".parse().unwrap(),
            clamped: "c2/high".parse().unwrap(),
            clamped_by: Some(Clamped::Ceiling),
        }
    }

    fn read(dir: &Path) -> String {
        std::fs::read_to_string(dir.join(ROUTING_LOG)).unwrap()
    }

    #[test]
    fn a_routing_line_holds_only_the_fields_its_event_names() {
        let mut cases = Vec::new();
        let mut next = Some(first());
        while let Some(event) = next {
            let (fields, after) = listed(&event);
            cases.push((event, fields));
            next = after;
        }
        let kinds: BTreeSet<String> = cases
            .iter()
            .map(|(event, _)| serde_json::to_value(event).unwrap()["kind"].to_string())
            .collect();
        assert_eq!(kinds.len(), cases.len(), "each kind once: {kinds:?}");

        let dir = tempfile::TempDir::new().unwrap();
        let lines: Vec<RoutingLine> = cases
            .iter()
            .map(|(event, _)| event.clone().at(&at()))
            .collect();
        append(dir.path(), &lines).unwrap();

        let text = read(dir.path());
        assert!(text.ends_with('\n'));
        let written: Vec<&str> = text.lines().collect();
        assert_eq!(written.len(), cases.len());
        for (line, (_, fields)) in written.iter().zip(&cases) {
            let value: Value = serde_json::from_str(line).unwrap();
            let keys: BTreeSet<&str> = value
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            let expected: BTreeSet<&str> = ["at", "kind"].iter().chain(*fields).copied().collect();
            assert_eq!(keys, expected, "{line}");
            assert_eq!(value["at"], AT, "{line}");
        }
    }

    #[test]
    fn no_line_makes_no_file() {
        let dir = tempfile::TempDir::new().unwrap();
        append(dir.path(), &[]).unwrap();
        assert!(!dir.path().join(ROUTING_LOG).exists());
    }

    #[test]
    fn a_line_a_crash_cut_short_never_fuses_with_the_next() {
        let dir = tempfile::TempDir::new().unwrap();
        let cut = r#"{"at":"2026-11-13T09:00:00.000Z","kind":"pr"#;
        std::fs::write(dir.path().join(ROUTING_LOG), cut).unwrap();
        let line = first().at(&at());

        append(dir.path(), std::slice::from_ref(&line)).unwrap();
        append(dir.path(), std::slice::from_ref(&line)).unwrap();

        let text = read(dir.path());
        let written: Vec<&str> = text.lines().collect();
        assert_eq!(written.len(), 3, "{text}");
        assert_eq!(written[0], cut, "the cut line stays as it was, alone");
        assert!(serde_json::from_str::<Value>(written[0]).is_err());
        for whole in &written[1..] {
            assert_eq!(
                serde_json::from_str::<Value>(whole).unwrap(),
                serde_json::to_value(&line).unwrap()
            );
        }
    }
}
