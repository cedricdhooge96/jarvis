//! The usage hold rule for one-shot calls (final review I2; spec §5.4: "ratings obey the usage
//! rules", §10 rule 9: one-shot calls "obey the usage rules"): above `holdAbove` of either usage
//! window a rating, the plan reviewer, the QA author, the review, the design check, the setup
//! call and an issue draft wait, as starts do (`dispatch::window_room`, [`Held::Usage`]).
//!
//! - [`one_shot_call`] is the table: an exhaustive `match`, so a new `Work` kind does not compile
//!   until it is ruled on. A start is not here (the dispatch's window rule holds it), nor a read
//!   or a write of the code host, nor the usage probe (`ReadWindows`), which reads the usage
//!   again.
//! - [`held_for_usage`] is the router: the pause's `held_out` runs it first on every commit's
//!   work. While a window of `workspace.usage` is strictly above the rule's threshold and its
//!   reset is ahead ([`call_hold`]; the reading's age does not matter: inside a window the usage
//!   only rises), it moves each one-shot call into `workspace.usageHeld` (stored, once, in
//!   order), writes the Item's `next` as `usage above <t> %: <the step> when usage drops`
//!   (keeping the `next` it had), and asks a wake at that window's reset ([`Work::WakeAt`]).
//!   Once the rule holds no more (the reset passed, a lower reading, the rule raised or off), the
//!   next commit puts each kept `next` back and hands the held calls out in order, once, without
//!   the call of an Item that ended meanwhile.
//! - The write guard does not change the rule: the calls it lets run (the ratings, the design
//!   check) cost usage all the same.
//!
//! [`Held::Usage`]: super::super::dispatch::Held::Usage

use std::collections::BTreeMap;

use super::super::HudState;
use super::super::ids::{InboxId, Timestamp};
use super::super::inbox::{InboxDoc, UsageRules};
use super::super::routing::USAGE_HOLDS_LEAD;
use super::super::workspace::UsageHeld;
use super::pause::{HoldWords, hold_in, still_wanted};
use super::{Patch, Work};

/// The end of the `next` of an Item whose one-shot call the usage hold holds:
/// `usage above <t> %: rates when usage drops`.
pub(crate) const WHEN_USAGE_DROPS: &str = " when usage drops";

/// Whether `work` is a one-shot paid call (a `claude -p`) the usage hold rule holds.
#[must_use]
pub(crate) fn one_shot_call(work: &Work) -> bool {
    match work {
        Work::Rate { .. }
        | Work::ReviewPlan { .. }
        | Work::Qa { .. }
        | Work::RunQa { .. }
        | Work::RunReview { .. }
        | Work::AskFreshAgent { .. }
        | Work::RunOwnReview { .. }
        | Work::DesignCheck { .. }
        | Work::ReadSetup { .. }
        | Work::DraftIssue { .. } => true,
        Work::Dispatch { .. }
        | Work::Stop { .. }
        | Work::Resume { .. }
        | Work::Relay { .. }
        | Work::Tail { .. }
        | Work::Serve { .. }
        | Work::RunChecks { .. }
        | Work::RunOwnCommand { .. }
        | Work::ClassifyAgain { .. }
        | Work::ReadRequest { .. }
        | Work::ReadReport { .. }
        | Work::FindIssues { .. }
        | Work::ReadDepends { .. }
        | Work::ReadBlocker { .. }
        | Work::CheckHold { .. }
        | Work::ReadPr { .. }
        | Work::ReadLogs { .. }
        | Work::ReadUmbrella { .. }
        | Work::ReadYourPart { .. }
        | Work::ReadBranch { .. }
        | Work::ReadWindows { .. }
        | Work::WakeAt { .. }
        | Work::ReadFlowFile { .. }
        | Work::PurgeLog { .. }
        | Work::Push { .. }
        | Work::OpenPr { .. }
        | Work::EditPr { .. }
        | Work::Merge { .. }
        | Work::Claim { .. }
        | Work::MoveDone { .. }
        | Work::MoveReview { .. }
        | Work::CatchUpCard { .. }
        | Work::CloseIssue { .. }
        | Work::Comment { .. }
        | Work::CreateIssues { .. }
        | Work::Hold(_)
        | Work::Split(_)
        | Work::Resolve { .. }
        | Work::RequestReviews { .. }
        | Work::Reply { .. }
        | Work::HoldCard { .. }
        | Work::DeleteBranch { .. }
        | Work::CreateIssue { .. }
        | Work::Trust { .. }
        | Work::CloneRepo { .. }
        | Work::TrustAtConnect { .. }
        | Work::ReadAccess { .. }
        | Work::CleanUp { .. }
        | Work::FetchBase { .. } => false,
    }
}

/// Whether `line` is the `next` the usage hold writes on an Item whose call it holds.
#[must_use]
pub(crate) fn is_call_hold_line(line: &str) -> bool {
    line.starts_with(USAGE_HOLDS_LEAD) && line.ends_with(WHEN_USAGE_DROPS)
}

/// The words of a call `step` the usage hold holds, its rule's `threshold` (none: the rule's
/// value is gone, read as its default): `usage above <t> %: <step> when usage drops`.
pub(super) fn held_call_words(threshold: Option<u8>, step: &str) -> String {
    let threshold = threshold.unwrap_or_else(|| UsageRules::default().hold_above.unwrap_or(95));
    let words = words(threshold);
    format!("{}{step}{}", words.lead, words.tail)
}

/// The usage hold's words for `threshold`.
fn words(threshold: u8) -> HoldWords {
    HoldWords {
        lead: format!("{USAGE_HOLDS_LEAD}{threshold} %: "),
        tail: WHEN_USAGE_DROPS,
        ours: is_call_hold_line,
    }
}

/// Whether the hold rule of `rules` holds a one-shot call in `state` at `now`: its threshold and
/// the earliest reset of a window above it, while a window of `workspace.usage` is strictly
/// above `holdAbove` (Ruling R44) and resets after `now`. None while the rule is off or no such
/// window is known.
#[must_use]
pub(crate) fn call_hold(
    state: &HudState,
    rules: UsageRules,
    now: &Timestamp,
) -> Option<(u8, Timestamp)> {
    let threshold = rules.hold_above?;
    let usage = state.workspace.usage.as_ref()?;
    [usage.five_hour.as_ref(), usage.seven_day.as_ref()]
        .into_iter()
        .flatten()
        .filter(|window| window.resets_at.epoch_millis() > now.epoch_millis())
        .filter(|window| {
            window
                .used_percentage
                .as_f64()
                .is_some_and(|percent| percent > f64::from(threshold))
        })
        .map(|window| window.resets_at.clone())
        .min_by_key(Timestamp::epoch_millis)
        .map(|reset| (threshold, reset))
}

/// `patch`, a commit on `state` whose inbox is `inbox` (the patch's own docs over it, so a
/// `settings` doc taken in it counts), with the usage hold applied at `now` (see the module
/// head): each one-shot call held while the rule holds, each held call handed out once it does
/// not. Unchanged when there is nothing to hold or to hand out.
#[must_use]
pub(crate) fn held_for_usage(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    mut patch: Patch,
) -> Patch {
    let after = patch.state.as_ref().unwrap_or(state);
    let holds_any = patch.work.iter().any(one_shot_call);
    let holding = !after.workspace.usage_held.is_empty();
    if !holds_any && !holding {
        return patch;
    }
    let rules = if patch.inbox.is_empty() {
        UsageRules::of_inbox(inbox)
    } else {
        let mut docs = inbox.clone();
        docs.extend(patch.inbox.clone());
        UsageRules::of_inbox(&docs)
    };
    let hold = call_hold(after, rules, now);
    match (&hold, holds_any, holding) {
        (None, _, false) | (Some(_), false, _) => return patch,
        _ => {}
    }
    let mut next = after.clone();
    if let Some((threshold, reset)) = hold {
        let words = words(threshold);
        let mut passing = Vec::new();
        for work in std::mem::take(&mut patch.work) {
            if one_shot_call(&work) {
                let HudState {
                    workspace, items, ..
                } = &mut next;
                let UsageHeld { held, before } = &mut workspace.usage_held;
                hold_in((held, before), items, work, &words);
            } else {
                passing.push(work);
            }
        }
        passing.push(Work::WakeAt { at: reset });
        patch.work = passing;
    } else {
        let UsageHeld { held, before } = std::mem::take(&mut next.workspace.usage_held);
        for (id, was) in before {
            if let Some(item) = next
                .items
                .get_mut(&id)
                .filter(|item| item.next.as_deref().is_some_and(is_call_hold_line))
            {
                item.next = was;
            }
        }
        let released: Vec<Work> = held
            .into_iter()
            .filter(|work| still_wanted(&next, work))
            .collect();
        patch.work.splice(0..0, released);
    }
    if next != *state {
        patch.state = Some(next);
    }
    patch
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{held_for_usage, one_shot_call};
    use crate::domain::board::IssueKey;
    use crate::domain::carry::examples::{item, state};
    use crate::domain::examples::{at, item_id};
    use crate::domain::ids::{InboxId, RepoName, Timestamp};
    use crate::domain::inbox::InboxDoc;
    use crate::domain::rules::{Patch, RatingSubject, Work};
    use crate::domain::{HudState, Usage};

    const NOW: &str = "2026-11-20T12:00:00.000Z";
    const RESET: &str = "2026-11-20T14:00:00.000Z";
    const ITEM: &str = "acme-demo-7";

    /// acme-demo-7, unrated, its `next` `next`, the five hours at `percent`, read `read_at`,
    /// resetting at [`RESET`].
    fn at_usage(percent: u32, read_at: &str) -> HudState {
        let mut todo = item("acme/demo", 7, "todo");
        todo.next = Some("was".to_owned());
        let mut state = state(vec![(ITEM, todo)], vec![]);
        let usage: Usage = serde_json::from_value(json!({
            "model": "Opus", "modelId": "opus", "effort": null,
            "fiveHour": {"usedPercentage": percent, "resetsAt": RESET},
            "sevenDay": {"usedPercentage": 40, "resetsAt": "2026-11-24T00:00:00.000Z"},
            "at": read_at}))
        .unwrap();
        state.workspace.usage = Some(usage);
        state
    }

    fn rate() -> Work {
        Work::Rate {
            item: item_id(ITEM),
            subject: RatingSubject::Issue(IssueKey {
                repo: RepoName::new("acme/demo").unwrap(),
                number: 7,
            }),
        }
    }

    fn draft() -> Work {
        Work::DraftIssue {
            request: InboxId::new("1793353560000-request-r1").unwrap(),
            repo: RepoName::new("acme/demo").unwrap(),
            text: "the api times out".to_owned(),
        }
    }

    fn with(work: Vec<Work>) -> Patch {
        Patch {
            work,
            ..Patch::default()
        }
    }

    fn next_of(state: &HudState) -> Option<&str> {
        state.items[&item_id(ITEM)].next.as_deref()
    }

    /// A `settings` doc taken at `NOW` with the hold rule at `hold`.
    fn rules(hold: Option<u8>) -> BTreeMap<InboxId, InboxDoc> {
        let doc: InboxDoc = serde_json::from_value(json!({"kind": "settings",
            "usageRules": {"askAbove": 80, "holdAbove": hold},
            "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap();
        BTreeMap::from([(InboxId::new("1793353500000-settings-a").unwrap(), doc)])
    }

    /// Spec §10 rule 9 (final review I2): above `holdAbove` of the five hours a rating and an
    /// issue draft wait, stored once with the Item's `next`; the rest of the commit's work goes,
    /// and a wake at the window's reset is asked. The reading's age does not matter: a stale one
    /// still holds until its window resets.
    #[test]
    fn a_rating_above_the_hold_rule_waits_for_the_reset() {
        for read_at in [NOW, "2026-11-20T09:00:00.000Z"] {
            let state = at_usage(97, read_at);
            let read = Work::ReadWindows {
                repo: RepoName::new("acme/demo").unwrap(),
            };
            let patch = held_for_usage(
                &state,
                &BTreeMap::new(),
                &at(NOW),
                with(vec![rate(), draft(), read.clone()]),
            );

            assert_eq!(
                patch.work,
                vec![
                    read,
                    Work::WakeAt {
                        at: Timestamp::new(RESET).unwrap()
                    }
                ]
            );
            let after = patch.state.unwrap();
            assert_eq!(after.workspace.usage_held.held, vec![rate(), draft()]);
            assert_eq!(
                next_of(&after),
                Some("usage above 95 %: rates when usage drops")
            );
            // The same call again is held once: nothing changes.
            let again = held_for_usage(&after, &BTreeMap::new(), &at(NOW), with(vec![rate()]));
            assert_eq!(again.state, None);
        }
    }

    /// Once the window resets, the next commit hands the held calls out in order, once, and
    /// puts the Item's `next` back; so does a rule raised above the reading, in the commit that
    /// takes its `settings` doc.
    #[test]
    fn the_held_calls_go_once_the_usage_drops_or_the_rule_changes() {
        let held = held_for_usage(
            &at_usage(97, NOW),
            &BTreeMap::new(),
            &at(NOW),
            with(vec![rate(), draft()]),
        )
        .state
        .unwrap();

        let reset = held_for_usage(&held, &BTreeMap::new(), &at(RESET), Patch::default());
        assert_eq!(reset.work, vec![rate(), draft()]);
        let after = reset.state.unwrap();
        assert!(after.workspace.usage_held.is_empty());
        assert_eq!(next_of(&after), Some("was"));

        let raised = Patch {
            inbox: rules(Some(98)),
            ..Patch::default()
        };
        let raised = held_for_usage(&held, &BTreeMap::new(), &at(NOW), raised);
        assert_eq!(raised.work, vec![rate(), draft()]);
        let off = held_for_usage(&held, &rules(None), &at(NOW), Patch::default());
        assert_eq!(off.work, vec![rate(), draft()]);
        // At or below the threshold nothing holds (Ruling R44: strictly above).
        let at_95 = held_for_usage(
            &at_usage(95, NOW),
            &BTreeMap::new(),
            &at(NOW),
            with(vec![rate()]),
        );
        assert_eq!(at_95.work, vec![rate()]);
        assert!(at_95.state.is_none());
    }

    /// A held call of an Item that was skipped meanwhile does not go.
    #[test]
    fn a_skipped_items_held_rating_does_not_go() {
        let mut held = held_for_usage(
            &at_usage(97, NOW),
            &BTreeMap::new(),
            &at(NOW),
            with(vec![rate(), draft()]),
        )
        .state
        .unwrap();
        held.items.get_mut(&item_id(ITEM)).unwrap().class = crate::domain::Class::Skipped;

        let reset = held_for_usage(&held, &BTreeMap::new(), &at(RESET), Patch::default());
        assert_eq!(reset.work, vec![draft()]);
    }

    /// While paused too: a call the usage frees waits for Resume (the pause's router runs after
    /// this one), and a call Resume hands out waits while the usage holds.
    #[test]
    fn the_pause_holds_a_call_the_usage_frees() {
        let mut held = held_for_usage(
            &at_usage(97, NOW),
            &BTreeMap::new(),
            &at(NOW),
            with(vec![rate()]),
        )
        .state
        .unwrap();
        held.workspace.paused = Some(crate::domain::Paused {
            at: at(NOW),
            held: Vec::new(),
            before: BTreeMap::new(),
        });

        let freed =
            crate::domain::rules::held_out(&held, &BTreeMap::new(), &at(RESET), Patch::default());
        assert_eq!(freed.work, Vec::<Work>::new());
        let after = freed.state.unwrap();
        assert!(after.workspace.usage_held.is_empty());
        assert_eq!(after.workspace.paused.unwrap().held, vec![rate()]);
    }

    /// The table: the one-shot calls, not a start, a probe nor a write.
    #[test]
    fn the_one_shot_calls_are_the_paid_p_calls() {
        assert!(one_shot_call(&rate()));
        assert!(one_shot_call(&draft()));
        assert!(!one_shot_call(&Work::ReadWindows {
            repo: RepoName::new("acme/demo").unwrap()
        }));
        assert!(!one_shot_call(&Work::WakeAt { at: at(NOW) }));
    }
}
