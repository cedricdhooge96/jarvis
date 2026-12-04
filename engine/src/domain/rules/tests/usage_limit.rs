//! Issue #78: a Worker that reports the usage limit (`BLOCKED: usage limit`, the worker
//! prompt's rule) waits for the reset and is resumed after it: no On Hold proposal, no
//! escalation, no card.

use super::*;
use crate::domain::rules::usage_hold::{LIMIT_RESET_TEXT, READS_THE_USAGE};
use crate::domain::workspace::UsageWindow;

const ITEM: &str = "acme-demo-15";

fn limit_reported() -> WorkResult {
    polled(
        ended_row(),
        "The account reached its usage limit.\nBLOCKED: usage limit",
        None,
    )
}

/// The text of the resume in `work` (bare, or after its stop); none for other work.
fn resume_text(work: &Work) -> Option<&str> {
    match work {
        Work::Resume { text, .. } => Some(text),
        Work::Stop {
            then: Some(then), ..
        } => resume_text(then),
        _ => None,
    }
}

fn no_proposal_nor_escalation(patch: &Patch) {
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert!(
        !patch.work.iter().any(|work| matches!(
            work,
            Work::ReadBlocker { .. } | Work::Dispatch { .. }
        ) || matches!(work, Work::Stop { then: Some(then), .. }
            if matches!(then.as_ref(), Work::Dispatch { .. }))),
        "{:?}",
        patch.work
    );
}

/// The probe's outcome: the five hours at `percent`, resetting at [`RESETS`].
fn probe_read(percent: u64) -> WorkResult {
    result(
        START,
        WorkOutcome::WindowsRead {
            agent: Some(Box::new(WorkOutcome::Agent {
                model: "haiku".to_owned(),
                model_id: "claude-haiku-5-5".to_owned(),
                effort: Some("low".to_owned()),
                five_hour: Some(UsageWindow {
                    used_percentage: percent.into(),
                    resets_at: at(RESETS),
                }),
                seven_day: None,
                spent: None,
            })),
            failed: None,
        },
    )
}

/// With the reading at the limit: the resume waits in the usage hold until the reset, and
/// goes then.
#[test]
fn a_worker_at_the_known_limit_is_resumed_after_the_reset() {
    let (state, inbox) = running();
    let state = with_reading(state, Some(100), Some(40), NOW);

    let patch = apply_at(&state, &inbox, &limit_reported()).unwrap();

    no_proposal_nor_escalation(&patch);
    assert_eq!(patch.work, vec![Work::WakeAt { at: at(RESETS) }]);
    let waiting = patch.state.unwrap();
    let held = &waiting.workspace.usage_held.held;
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(resume_text(&held[0]), Some(LIMIT_RESET_TEXT));
    assert_eq!(
        waiting.items[&item_id(ITEM)].next.as_deref(),
        Some("usage above 95 %: continues the work when usage drops")
    );
    assert_eq!(
        waiting.items[&item_id(ITEM)].tier,
        state.items[&item_id(ITEM)].tier,
        "no escalation"
    );

    let freed = crate::domain::rules::held_out(&waiting, &inbox, &at(RESETS), Patch::default());
    assert_eq!(freed.work.len(), 1, "{:?}", freed.work);
    assert_eq!(resume_text(&freed.work[0]), Some(LIMIT_RESET_TEXT));
}

/// With a reading that does not show the limit: the usage probe reads the windows first. At
/// the limit the resume waits for the reset; below it, the Worker is resumed at once.
#[test]
fn a_worker_that_reports_the_limit_the_reading_does_not_show_reads_the_usage() {
    let (state, inbox) = running();
    let state = with_reading(state, Some(40), Some(40), NOW);

    let patch = apply_at(&state, &inbox, &limit_reported()).unwrap();

    no_proposal_nor_escalation(&patch);
    assert_eq!(
        patch.work,
        vec![Work::ReadWindows {
            repo: RepoName::new("acme/demo").unwrap()
        }]
    );
    let reading = patch.state.unwrap();
    assert_eq!(
        reading.items[&item_id(ITEM)].next.as_deref(),
        Some(READS_THE_USAGE)
    );

    // The probe finds the limit: the resume waits for the reset.
    let at_limit = apply_at(&reading, &inbox, &probe_read(100)).unwrap();
    assert_eq!(at_limit.work, vec![Work::WakeAt { at: at(RESETS) }]);
    let held = &at_limit.state.as_ref().unwrap().workspace.usage_held.held;
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(resume_text(&held[0]), Some(LIMIT_RESET_TEXT));

    // The probe finds room: the Worker is resumed now.
    let room = apply_at(&reading, &inbox, &probe_read(40)).unwrap();
    assert_eq!(room.work.len(), 1, "{:?}", room.work);
    assert_eq!(resume_text(&room.work[0]), Some(LIMIT_RESET_TEXT));
    let resumed = room.state.unwrap();
    assert!(resumed.workspace.usage_held.is_empty());
    assert_ne!(
        resumed.items[&item_id(ITEM)].next.as_deref(),
        Some(READS_THE_USAGE)
    );
}
