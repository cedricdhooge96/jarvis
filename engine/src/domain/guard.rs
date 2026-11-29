//! The write guard's history lines (U18, Ruling 3B-P3): under `--write-guard` a write the
//! client held is written as one "would …" line, and every once-guard that reads a landed
//! line counts such a line as landed only while the guard is on. A later Run (or the same
//! Run resumed) without the guard sends what the guard held. A landed line ("moved to",
//! "closed umbrella", "linked", "commented on") holds in any mode.

use super::ids::Timestamp;
use super::item::Item;
use super::worker::WorkerName;

/// What leads every line of a write the guard held.
pub(crate) const WOULD: &str = "would ";

/// The note of a doc taken under the guard that would have gone to a Worker (a message, an
/// answer to its Question, a QA result, an approval): no Worker runs under the guard (Ruling
/// 3B-P7), so nothing is sent and nothing is queued.
pub(crate) const NOTHING_SENT: &str = "the write guard is on: nothing is sent";

/// The QA author held by the guard: a `QA:` line's `next`, and the note of a `retry` of the
/// author. The author's dev server ([`super::rules::Work::Serve`]) and the author's call
/// ([`super::rules::Work::Qa`]) are the Worker side's, which no rule hands out under the
/// guard (Ruling 3B-P7); a `retry` once the guard lifts asks it.
pub(crate) const QA_HELD: &str = "the write guard is on: the QA author is not asked";

/// The lead of the "fix sent" line a fix the guard held is written under.
const WOULD_SEND_FIX: &str = "would send fix: ";

/// The lead of a Worker start the guard held.
pub(crate) const WOULD_START: &str = "would start ";

/// The line of a Worker start the guard held: "would start <name>".
#[must_use]
pub(crate) fn would_start(name: &WorkerName) -> String {
    format!("{WOULD_START}{name}")
}

/// The line of a fix the guard held: the "fix sent" line `fix_sent_line` (Ruling 3A-P5)
/// with its "fix sent: " lead read as "would send fix: ", so "would send fix: review @
/// <head12> <time>". Any other line is returned as it is.
#[must_use]
pub(crate) fn would_send(fix_sent_line: &str) -> String {
    fix_sent_line
        .strip_prefix(super::follow::FIX_SENT)
        .map_or_else(
            || fix_sent_line.to_owned(),
            |rest| format!("{WOULD_SEND_FIX}{rest}"),
        )
}

/// The "fix sent" line a [`would_send`] line stands for; none for any other line.
#[must_use]
pub(crate) fn held_fix_line(line: &str) -> Option<String> {
    line.strip_prefix(WOULD_SEND_FIX)
        .map(|rest| format!("{}{rest}", super::follow::FIX_SENT))
}

/// `item` held by the guard on its step `line` (a "would …" line of a Worker's step: a
/// start, a fix): its `next` is the line, and its history holds it once since `began_at`
/// (the Run's `beganAt`), so a step read many times writes one line (Review Focus 2).
pub(crate) fn hold(item: &mut Item, line: String, began_at: Option<u64>, now: &Timestamp) {
    item.add_once(now, line.clone(), began_at);
    item.next = Some(line);
}

/// The lead of a trust entry the guard held.
pub(crate) const WOULD_TRUST: &str = "would trust ";

/// The line of a doc the guard held for Worker `name`: "would message <name>".
#[must_use]
pub(crate) fn would_message(name: &WorkerName) -> String {
    format!("{WOULD}message {name}")
}

/// The line of a trust entry the guard held for `clone`: "would trust <clone>".
#[must_use]
pub(crate) fn would_trust(clone: &str) -> String {
    format!("{WOULD_TRUST}{clone}")
}

/// Whether the history `line` holds its step: any line not led by [`WOULD`], and a "would …"
/// line only while the guard is on (`guarded`).
#[must_use]
pub(crate) fn holds(line: &str, guarded: bool) -> bool {
    guarded || !line.starts_with(WOULD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_reads_a_would_line_only_under_the_guard() {
        assert!(holds("would move to Done", true));
        assert!(!holds("would move to Done", false));
        assert!(holds("moved to Done", false));
        assert!(holds("moved to Done", true));
        assert!(holds("closed umbrella #23", false));
        // Only the lead counts: a line that names "would" later is a landed line.
        assert!(holds("commented on #15: would be fine", false));
    }

    #[test]
    fn the_held_worker_lines_name_the_worker_and_the_fix() {
        let name = WorkerName::new("gh-21").unwrap();
        assert_eq!(would_start(&name), "would start gh-21");
        assert_eq!(would_message(&name), "would message gh-21");
        let sent = "fix sent: review @ a1b2c3d4e5f6 2026-11-02T10:00:00Z";
        let held = would_send(sent);
        assert_eq!(
            held,
            "would send fix: review @ a1b2c3d4e5f6 2026-11-02T10:00:00Z"
        );
        assert_eq!(held_fix_line(&held).as_deref(), Some(sent));
        assert_eq!(held_fix_line(sent), None);
        assert!(
            !holds(&held, false),
            "a held fix holds only under the guard"
        );
    }
}
