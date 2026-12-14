//! The usage hold rule for one-shot calls (final review I2; spec §5.4: "ratings obey the usage
//! rules", §10 rule 9: one-shot calls "obey the usage rules"): above `holdAbove` of either usage
//! window a rating, the plan reviewer, the QA author, the review, the design check, the setup
//! call, an issue draft, a review item's quick read, its deep review and the deep review's
//! automated QA run wait, as starts do (`dispatch::window_room`, [`Held::Usage`]).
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
//! - The usage limit (issue #78): a window at 100 % ([`limit_resets`]; `cli_agent` reads the
//!   window of a `rejected` `rate_limit_event` there, and a call's `WorkOutcome::Agent` commits
//!   before its result) holds the calls whatever the rule says ([`call_hold`]). The reviewer,
//!   the plan reviewer and the QA author's call that failed while it shows ask no card: the
//!   rules send the same call again, which this router keeps until the reset. A Worker that
//!   reports the limit (`BLOCKED: usage limit`, [`reports_the_limit`]) is resumed after the
//!   reset ([`held_until_reset`]), with no On Hold proposal and no escalation.
//! - The token budget (issue #96, `domain::token_budget`): a call that opens a step (a rating,
//!   the QA author, the review, the quick read: [`opens_step`]) is also held while the
//!   five-hour window is above `100 - cost`, `cost` being the step's typical cost in percent of
//!   the window ([`budget_hold`]), in the same words at that threshold. It holds one call, not
//!   all: each held call is judged by itself and goes out once no hold applies to it, at the
//!   latest at the window's reset.
//!   Starts of Workers and Agents are held by the dispatch's window rule the same way
//!   (`dispatch::start_step`).
//! - The write guard does not change the rule: the calls it lets run (the ratings, the design
//!   check) cost usage all the same.
//!
//! [`Held::Usage`]: super::super::dispatch::Held::Usage

use std::collections::{BTreeMap, BTreeSet};

use super::super::HudState;
use super::super::flow_step::BuiltInStep;
use super::super::ids::{InboxId, ItemId, Timestamp};
use super::super::inbox::{InboxDoc, UsageRules};
use super::super::routing::USAGE_HOLDS_LEAD;
use super::super::token_budget;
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
        | Work::RunDeepQa { .. }
        | Work::RunReview { .. }
        | Work::AskFreshAgent { .. }
        | Work::RunOwnReview { .. }
        | Work::DesignCheck { .. }
        | Work::ReadSetup { .. }
        | Work::DraftIssue { .. }
        | Work::QuickRead { .. }
        | Work::DeepReview { .. } => true,
        Work::Dispatch { .. }
        | Work::ServeQa { .. }
        | Work::StopQa { .. }
        | Work::CheckQaReady { .. }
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
        | Work::ReadChanges { .. }
        | Work::PurgeLog { .. }
        | Work::Push { .. }
        | Work::OpenPr { .. }
        | Work::EditPr { .. }
        | Work::StartCi { .. }
        | Work::SubmitReview { .. }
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
        | Work::CreateTakeOverIssue { .. }
        | Work::Trust { .. }
        | Work::CloneRepo { .. }
        | Work::TrustAtConnect { .. }
        | Work::ReadAccess { .. }
        | Work::CleanUp { .. }
        | Work::FetchBase { .. }
        | Work::PushShots { .. }
        | Work::DropPrRef { .. } => false,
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

/// The used percentage of a window at its limit: `cli_agent` reads the window a `rejected`
/// `rate_limit_event` names at 100 %, so a call that failed on the usage limit leaves its
/// window there in `workspace.usage` (its `WorkOutcome::Agent` commits before its result).
const AT_THE_LIMIT: f64 = 100.0;

/// The threshold the hold's words name when only the limit holds (issue #78: the rule is off
/// or set to 100): the usage is at 100 %, above 99.
const LIMIT_WORDS_THRESHOLD: u8 = 99;

/// The earliest reset after `now` of a window of `state`'s `workspace.usage` whose used
/// percentage `holds`; none when no such window is known.
fn earliest_reset(
    state: &HudState,
    now: &Timestamp,
    holds: impl Fn(f64) -> bool,
) -> Option<Timestamp> {
    let usage = state.workspace.usage.as_ref()?;
    [usage.five_hour.as_ref(), usage.seven_day.as_ref()]
        .into_iter()
        .flatten()
        .filter(|window| window.resets_at.epoch_millis() > now.epoch_millis())
        .filter(|window| window.used_percentage.as_f64().is_some_and(&holds))
        .map(|window| window.resets_at.clone())
        .min_by_key(Timestamp::epoch_millis)
}

/// When the account's usage limit resets (issue #78): the earliest reset after `now` of a
/// window of `state`'s reading at its limit ([`AT_THE_LIMIT`]); none while no window is at it.
/// A one-shot call or a Worker that failed while this is some failed on the limit: it waits
/// for the reset and runs again, and asks no card.
#[must_use]
pub(crate) fn limit_resets(state: &HudState, now: &Timestamp) -> Option<Timestamp> {
    earliest_reset(state, now, |percent| percent >= AT_THE_LIMIT)
}

/// Whether the usage hold holds a one-shot call in `state` at `now`: the threshold its words
/// name and the earliest reset of a window that holds it. A window holds it while it resets
/// after `now` and is strictly above `rules`' `holdAbove` (Ruling R44), or is at its limit
/// whatever the rule says (issue #78: a call at the limit only fails; the words then name the
/// rule's threshold, at most [`LIMIT_WORDS_THRESHOLD`]). None while no window holds it.
#[must_use]
pub(crate) fn call_hold(
    state: &HudState,
    rules: UsageRules,
    now: &Timestamp,
) -> Option<(u8, Timestamp)> {
    let by_rule = rules.hold_above.and_then(|threshold| {
        earliest_reset(state, now, |percent| percent > f64::from(threshold))
            .map(|reset| (threshold, reset))
    });
    by_rule.or_else(|| {
        let threshold = rules.hold_above.map_or(LIMIT_WORDS_THRESHOLD, |threshold| {
            threshold.min(LIMIT_WORDS_THRESHOLD)
        });
        limit_resets(state, now).map(|reset| (threshold, reset))
    })
}

/// `work` of an Item whose Worker reported the usage limit (issue #78: its resume after the
/// reset), held in `next`'s usage hold as a held one-shot call is, its Item's `next` in the
/// hold's words, with a wake at the reset; the work to send now. None when no window of
/// `next`'s reading holds ([`call_hold`]): the caller decides.
pub(super) fn held_until_reset(
    next: &mut HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    now: &Timestamp,
    work: Vec<Work>,
) -> Option<Vec<Work>> {
    let (threshold, reset) = call_hold(next, UsageRules::of_inbox(inbox), now)?;
    let words = words(threshold);
    let HudState {
        workspace, items, ..
    } = next;
    let UsageHeld { held, before } = &mut workspace.usage_held;
    for work in work {
        hold_in((held, before), items, work, &words);
    }
    Some(vec![Work::WakeAt { at: reset }])
}

/// What a Worker's `BLOCKED:` reason starts with when it reports the usage limit (issue #78,
/// the rule of `engine/prompts/worker.frame.md`: "BLOCKED: usage limit").
pub(crate) const LIMIT_REPORT: &str = "usage limit";

/// Whether a Worker's `BLOCKED:` `reason` reports the usage limit ([`LIMIT_REPORT`], any case):
/// no blocker of the Item, so no On Hold proposal and no escalation.
#[must_use]
pub(crate) fn reports_the_limit(reason: &str) -> bool {
    reason
        .trim()
        .get(..LIMIT_REPORT.len())
        .is_some_and(|lead| lead.eq_ignore_ascii_case(LIMIT_REPORT))
}

/// Whether a turn's last `text` is the agent tool's own message for a turn it cut at the
/// usage limit (issue #128: "You've hit your 5-hour limit · resets 3pm"; an older tool says
/// "… usage limit reached …"), not the Worker's words: one short line that names a limit it
/// hit or reached. The Worker never wrote its `BLOCKED: usage limit`, so the engine reads it so.
#[must_use]
pub(crate) fn cut_at_the_limit(text: &str) -> bool {
    let text = text.trim();
    if text.contains('\n') || text.len() > 200 {
        return false;
    }
    let lower = text.to_lowercase();
    lower.contains("limit") && (lower.contains("hit your") || lower.contains("limit reached"))
}

/// The text a Worker that reported the usage limit is resumed with after the reset.
pub(crate) const LIMIT_RESET_TEXT: &str = "usage limit reset: the account's usage limit is \
     reset. Continue your work where you stopped, and end with your last line as before.";

/// The `next` of an Item whose Worker reported the usage limit while the reading did not show
/// it: the usage probe reads the windows, and its result holds the resume until the reset or
/// sends it ([`super::worker_limit`]).
pub(crate) const READS_THE_USAGE: &str = "usage limit reported: reads the usage";

/// The history line of a one-shot call that failed on the usage limit (issue #78), which runs
/// again after the reset: "<what> hit the usage limit: it runs again after the reset".
#[must_use]
pub(crate) fn hit_the_limit(what: &str) -> String {
    format!("{what}{HIT_THE_LIMIT}")
}

/// The end of [`hit_the_limit`]'s line.
pub(crate) const HIT_THE_LIMIT: &str = " hit the usage limit: it runs again after the reset";

/// The step a one-shot `work` opens, for the token budget's rule (issue #96): a rating (step
/// 2), the QA author (10), the review (9) and a review item's quick read (V1). A call that goes
/// on inside a step that began (the plan reviewer, the automated QA run, the design check)
/// opens none, and neither does a call of no step (the setup call, an issue draft, an Own
/// step's).
#[must_use]
fn opens_step(work: &Work) -> Option<BuiltInStep> {
    match work {
        Work::Rate { .. } => Some(BuiltInStep::Rate),
        Work::Qa { .. } => Some(BuiltInStep::Qa),
        Work::RunReview { .. } => Some(BuiltInStep::Review),
        Work::QuickRead { .. } => Some(BuiltInStep::QuickRead),
        _ => None,
    }
}

/// The five-hour window's reset when the token budget holds `work` in `state` at `now` (issue
/// #96): its step's typical cost would pass the limit ([`token_budget::hold_threshold`]), so
/// the window may be used up to the threshold only, strictly above it held, as the hold rule
/// reads it; the threshold the words name and the reset. None with the usage rules off, with no
/// estimate or typical cost, and with room enough.
fn budget_hold(
    state: &HudState,
    rules: UsageRules,
    work: &Work,
    now: &Timestamp,
) -> Option<(u8, Timestamp)> {
    step_budget_hold(state, rules, opens_step(work)?, now)
}

/// [`budget_hold`] of a call that opens `step`.
fn step_budget_hold(
    state: &HudState,
    rules: UsageRules,
    step: BuiltInStep,
    now: &Timestamp,
) -> Option<(u8, Timestamp)> {
    if rules.off() {
        return None;
    }
    let threshold = token_budget::hold_threshold(state, step)?;
    let window = state.workspace.usage.as_ref()?.five_hour.as_ref()?;
    (window.resets_at.epoch_millis() > now.epoch_millis()
        && window
            .used_percentage
            .as_f64()
            .is_some_and(|percent| percent > f64::from(threshold)))
    .then(|| (threshold, window.resets_at.clone()))
}

/// Whether a hold applies now to a one-shot call that opens `step` in `state` at `now`, its
/// rules `inbox`'s: the rule's or the limit's ([`call_hold`]), or the token budget's
/// ([`budget_hold`]). The executor reads it so a call that waited for its place runs only while
/// [`held_for_usage`] would still send it.
#[must_use]
pub(crate) fn holds_step(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    step: BuiltInStep,
    now: &Timestamp,
) -> bool {
    let rules = UsageRules::of_inbox(inbox);
    call_hold(state, rules, now).is_some() || step_budget_hold(state, rules, step, now).is_some()
}

/// `patch`, a commit on `state` whose inbox is `inbox` (the patch's own docs over it, so a
/// `settings` doc taken in it counts), with the usage hold applied at `now` (see the module
/// head): each one-shot call held while a hold applies to it, each held call handed out once
/// none does. A hold applies to a call when the rule holds every call ([`call_hold`]) or the
/// token budget holds the step the call opens ([`budget_hold`]). Unchanged when there is
/// nothing to hold or to hand out.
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
    let rule_hold = call_hold(after, rules, now);
    let hold_of = |work: &Work| {
        rule_hold
            .clone()
            .or_else(|| budget_hold(after, rules, work, now))
    };
    let mut next = after.clone();
    // The calls held before: each stays while a hold applies to it, else it goes out.
    let UsageHeld { held, mut before } = std::mem::take(&mut next.workspace.usage_held);
    let (kept, released): (Vec<Work>, Vec<Work>) =
        held.into_iter().partition(|work| hold_of(work).is_some());
    let waiting: BTreeSet<ItemId> = kept
        .iter()
        .filter_map(|work| work.item().cloned())
        .collect();
    for id in before.keys().cloned().collect::<Vec<_>>() {
        if waiting.contains(&id) {
            continue;
        }
        let was = before.remove(&id).flatten();
        if let Some(item) = next
            .items
            .get_mut(&id)
            .filter(|item| item.next.as_deref().is_some_and(is_call_hold_line))
        {
            item.next = was;
        }
    }
    next.workspace.usage_held = UsageHeld { held: kept, before };
    // The calls of this commit: each held while a hold applies to it.
    let mut wake: Option<Timestamp> = None;
    let mut passing = Vec::new();
    for work in std::mem::take(&mut patch.work) {
        match one_shot_call(&work).then(|| hold_of(&work)).flatten() {
            Some((threshold, reset)) => {
                let HudState {
                    workspace, items, ..
                } = &mut next;
                let UsageHeld { held, before } = &mut workspace.usage_held;
                hold_in((held, before), items, work, &words(threshold));
                if wake
                    .as_ref()
                    .is_none_or(|soonest| reset.epoch_millis() < soonest.epoch_millis())
                {
                    wake = Some(reset);
                }
            }
            None => passing.push(work),
        }
    }
    passing.extend(wake.map(|at| Work::WakeAt { at }));
    patch.work = passing;
    let (released, unwanted): (Vec<Work>, Vec<Work>) = released
        .into_iter()
        .partition(|work| still_wanted(&next, work));
    for work in &unwanted {
        crate::domain::deep_review::not_run(&mut next, work, now);
    }
    patch.work.splice(0..0, released);
    if next != *state {
        patch.state = Some(next);
    }
    patch
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{cut_at_the_limit, held_for_usage, one_shot_call};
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

    /// Issue #78: a window at its limit holds the calls whatever the rule says (off, or 100),
    /// and only a window at 100 % is at the limit.
    #[test]
    fn the_limit_holds_the_calls_with_the_rule_off_or_at_100() {
        use super::{call_hold, limit_resets, reports_the_limit};
        use crate::domain::inbox::UsageRules;

        let at_limit = at_usage(100, NOW);
        assert_eq!(
            limit_resets(&at_limit, &at(NOW)),
            Some(Timestamp::new(RESET).unwrap())
        );
        assert_eq!(limit_resets(&at_usage(99, NOW), &at(NOW)), None);
        assert_eq!(
            limit_resets(&at_limit, &at(RESET)),
            None,
            "the reset passed"
        );
        for hold in [None, Some(100)] {
            let rules = UsageRules {
                hold_above: hold,
                ..UsageRules::default()
            };
            assert_eq!(
                call_hold(&at_limit, rules, &at(NOW)),
                Some((99, Timestamp::new(RESET).unwrap()))
            );
            let held = held_for_usage(&at_limit, &rules_doc(hold), &at(NOW), with(vec![rate()]));
            assert_eq!(
                held.work,
                vec![Work::WakeAt {
                    at: Timestamp::new(RESET).unwrap()
                }]
            );
            assert_eq!(
                next_of(&held.state.unwrap()),
                Some("usage above 99 %: rates when usage drops")
            );
        }
        assert!(reports_the_limit("usage limit"));
        assert!(reports_the_limit(" Usage limit reached, resets 3pm"));
        assert!(!reports_the_limit("the usage of the API is limited"));
    }

    /// Issue #128: the agent tool's own message for a turn cut at the limit, never a Worker's
    /// reply that mentions a limit.
    #[test]
    fn a_turn_cut_at_the_limit_is_the_tools_one_line() {
        assert!(cut_at_the_limit("You've hit your 5-hour limit"));
        assert!(cut_at_the_limit(" You've hit your limit · resets 3pm\n"));
        assert!(cut_at_the_limit("Claude AI usage limit reached|1764770400"));
        assert!(!cut_at_the_limit("Raised the rate limit of the export."));
        assert!(!cut_at_the_limit(
            "Fixed the test.\nYou've hit your 5-hour limit in the fixture text."
        ));
    }

    /// A `settings` doc taken at `NOW` with the hold rule at `hold`, its ask rule off.
    fn rules_doc(hold: Option<u8>) -> BTreeMap<InboxId, InboxDoc> {
        let doc: InboxDoc = serde_json::from_value(json!({"kind": "settings",
            "usageRules": {"askAbove": null, "holdAbove": hold},
            "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap();
        BTreeMap::from([(InboxId::new("1793353500000-settings-a").unwrap(), doc)])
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

    /// `state` whose token budget is 100k tokens per percent, `items` Items having used 2M tokens
    /// each on `step`: `step` costs a fifth of the five hours (issue #96).
    fn costing_a_fifth(
        mut state: HudState,
        step: crate::domain::flow_step::BuiltInStep,
        items: u32,
    ) -> HudState {
        let mut budget: crate::domain::token_budget::TokenBudget =
            serde_json::from_value(json!({"tokens": 2_000_000, "tenths": 200})).unwrap();
        for n in 30..30 + items {
            budget.count(&item_id(&format!("acme-demo-{n}")), step, 2_000_000);
        }
        state.workspace.token_budget = budget;
        state
    }

    /// Issue #96, the budget rule on a one-shot call that opens a step: a rating (step 2) whose
    /// typical cost, a fifth of the five hours, would pass the limit waits above 80 %, in the
    /// hold rule's words at that threshold and with a wake at the reset, while the hold rule
    /// (95 %) holds nothing; a call that opens no step (an issue draft) goes. At 80 % itself the
    /// rating goes.
    #[test]
    fn a_rating_whose_step_would_pass_the_limit_waits_for_the_reset() {
        use crate::domain::flow_step::BuiltInStep;
        let state = costing_a_fifth(at_usage(85, NOW), BuiltInStep::Rate, 3);

        let patch = held_for_usage(
            &state,
            &BTreeMap::new(),
            &at(NOW),
            with(vec![rate(), draft()]),
        );

        assert_eq!(
            patch.work,
            vec![
                draft(),
                Work::WakeAt {
                    at: Timestamp::new(RESET).unwrap()
                }
            ]
        );
        let after = patch.state.unwrap();
        assert_eq!(after.workspace.usage_held.held, vec![rate()]);
        assert_eq!(
            next_of(&after),
            Some("usage above 80 %: rates when usage drops")
        );

        let fits = costing_a_fifth(at_usage(80, NOW), BuiltInStep::Rate, 3);
        let patch = held_for_usage(&fits, &BTreeMap::new(), &at(NOW), with(vec![rate()]));
        assert_eq!(patch.work, vec![rate()]);
        assert_eq!(patch.state, None);
    }

    /// Issue #96: the budget holds only a step with an estimate and a typical cost: with too few
    /// readings (no tokens per percent) or too few Items that counted the step, a rating goes
    /// whatever the reading, and the usage rules off turn the rule off.
    #[test]
    fn with_too_few_readings_the_budget_holds_no_call() {
        use crate::domain::flow_step::BuiltInStep;
        let costly = costing_a_fifth(at_usage(90, NOW), BuiltInStep::Rate, 3);

        let mut no_estimate = costly.clone();
        no_estimate.workspace.token_budget = crate::domain::token_budget::TokenBudget::default();
        let patch = held_for_usage(&no_estimate, &BTreeMap::new(), &at(NOW), with(vec![rate()]));
        assert_eq!(patch.work, vec![rate()]);

        let two_items = costing_a_fifth(at_usage(90, NOW), BuiltInStep::Rate, 2);
        let patch = held_for_usage(&two_items, &BTreeMap::new(), &at(NOW), with(vec![rate()]));
        assert_eq!(patch.work, vec![rate()]);

        let off: InboxDoc = serde_json::from_value(json!({"kind": "settings",
            "usageRules": {"askAbove": null, "holdAbove": null, "holdNewAbove": null},
            "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap();
        let off = BTreeMap::from([(InboxId::new("1793353500000-settings-a").unwrap(), off)]);
        let patch = held_for_usage(&costly, &off, &at(NOW), with(vec![rate()]));
        assert_eq!(patch.work, vec![rate()]);
    }

    /// Issue #96: a call the budget held goes out, once, when the usage drops to the threshold
    /// (not only at the reset), and the Item's `next` is put back.
    #[test]
    fn a_call_the_budget_held_goes_when_the_usage_drops_to_the_threshold() {
        use crate::domain::flow_step::BuiltInStep;
        let held = held_for_usage(
            &costing_a_fifth(at_usage(85, NOW), BuiltInStep::Rate, 3),
            &BTreeMap::new(),
            &at(NOW),
            with(vec![rate()]),
        )
        .state
        .unwrap();
        let mut dropped = held.clone();
        dropped.workspace.usage = costing_a_fifth(at_usage(80, NOW), BuiltInStep::Rate, 3)
            .workspace
            .usage;

        let patch = held_for_usage(&dropped, &BTreeMap::new(), &at(NOW), Patch::default());

        assert_eq!(patch.work, vec![rate()]);
        let after = patch.state.unwrap();
        assert!(after.workspace.usage_held.is_empty());
        assert_eq!(next_of(&after), Some("was"));
    }
}
