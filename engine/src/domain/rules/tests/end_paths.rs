//! Bounded resources Task 3 (gaps 4 and 5): every end of an Item cleans up what the record
//! names, through the clean up the merge and the skip already send, so the write guard, the
//! unpushed-work rule and the Keep or Remove card stay as they are; once each clean up landed
//! the record names no leftover.

use super::pr_reads::merged_of;
use super::*;
use crate::domain::batch_remove;
use crate::domain::batch_report::LEAVE_IT_BLOCKED;
use crate::domain::clean_up::{self, CleanUp, leftovers};
use crate::domain::flow_step::FlowStep;
use crate::domain::follow::{BOARD_READS_DONE, MERGED_ON_GITHUB, MERGED_SHOWN};
use crate::domain::item::Pr;
use crate::domain::log_purge::SessionLogs;
use crate::domain::pr_facts::PrRead;
use crate::domain::worker::Role;

const ITEM: &str = "acme-demo-15";
const JOB: &str = "fake-acme-demo-15";
const HEAD: &str = "5151515151515151515151515151515151515151";
const CHERRY_HEAD: &str = "3838383838383838383838383838383838383838";

fn named(text: &str) -> WorkerName {
    WorkerName::new(text).unwrap()
}

/// `state` with a record of acme-demo-15's worktree `name` (made, nothing landed in it), unless
/// one is there.
fn recorded(state: &mut HudState, name: &str) {
    if state
        .session_logs
        .iter()
        .any(|record| record.item == item_id(ITEM) && record.name == name)
    {
        return;
    }
    state.session_logs.push(record_of(ITEM, name));
}

/// A record of Item `item`'s worktree `name`, made at [`NOW`], nothing landed in it.
fn record_of(item: &str, name: &str) -> SessionLogs {
    serde_json::from_value(json!({
        "item": item, "repo": "acme/demo", "name": name, "sessions": [],
        "madeAt": millis()
    }))
    .unwrap()
}

/// That `state`'s record names no leftover.
fn no_leftovers(state: &HudState) {
    assert_eq!(
        leftovers(state),
        Vec::<(ItemId, WorkerName)>::new(),
        "{:?}",
        state.session_logs
    );
}

/// Every clean up in `patch`'s work, a stop's `then` too.
fn clean_ups(patch: &Patch) -> Vec<&Work> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Stop { then, .. } => then.as_deref(),
            other => Some(other),
        })
        .filter(|work| matches!(work, Work::CleanUp { .. }))
        .collect()
}

/// The names of `patch`'s clean ups.
fn cleaned_names(patch: &Patch) -> Vec<&str> {
    clean_ups(patch)
        .into_iter()
        .filter_map(|work| match work {
            Work::CleanUp { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// `state` once the clean up of each of `names` removed it all.
fn removed(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, names: &[&str]) -> HudState {
    names.iter().fold(state.clone(), |state, name| {
        apply_at(
            &state,
            inbox,
            &result(
                START,
                WorkOutcome::CleanedUp {
                    item: item_id(ITEM),
                    name: named(name),
                    outcome: Ok(CleanUp::Removed),
                    refused: Vec::new(),
                },
            ),
        )
        .and_then(|patch| patch.state)
        .unwrap_or(state)
    })
}

/// [`running`]'s acme-demo-15 in review on PR #31 at [`HEAD`], its Worker still live, its
/// worktree recorded.
fn in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    let mut pr = Pr::opened(31);
    pr.head = Some(HEAD.to_owned());
    it.pr = Some(pr);
    recorded(&mut state, "gh-15");
    (state, inbox)
}

/// `result` applied, the write guard `guarded`.
fn applied(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
    guarded: bool,
) -> Patch {
    in_agents_context_guarded(guarded, |ctx| apply(state, inbox, result, ctx)).unwrap()
}

/// A `Closed` read of acme-demo-15's PR #31.
fn closed_read() -> WorkResult {
    result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Ok(PrRead::Closed),
        },
    )
}

/// [`in_review`] whose issue the board read done: its PR's close ends it.
fn closed_while_done() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), BOARD_READS_DONE.to_owned());
    (state, inbox)
}

#[test]
fn a_pr_closed_while_the_issue_is_done_cleans_up() {
    let (state, inbox) = closed_while_done();

    let patch = applied(&state, &inbox, &closed_read(), false);

    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    assert_eq!(done.items[&item_id(ITEM)].class, Class::Done);
    assert_eq!(leftovers(&done), [(item_id(ITEM), named("gh-15"))]);
    no_leftovers(&removed(&done, &inbox, &["gh-15"]));
}

/// [`in_review`] under `showOnly`: another's PR, whose merge Jarvis only shows.
fn shown_only() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = in_review();
    crate::domain::examples::set_flows(&mut inbox, "acme/demo", json!({"otherPRs": "showOnly"}));
    (flows_set_before_the_start(&state, &inbox), inbox)
}

#[test]
fn a_merge_shown_only_cleans_up() {
    let (state, inbox) = shown_only();

    let patch = applied(&state, &inbox, &merged_of(31, &[15]), false);

    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    let it = &done.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Done);
    assert!(it.history.values().any(|line| line == MERGED_SHOWN));
    no_leftovers(&removed(&done, &inbox, &["gh-15"]));
}

/// With "Keep worktrees after merge" on (issue #114), a merge only shown keeps the worktree as
/// the merge's follow-up does: the Worker stopped, nothing cleaned up, the kept line, and its
/// record no leftover.
#[test]
fn a_merge_shown_only_with_keep_worktrees_keeps_it() {
    let (state, mut inbox) = shown_only();
    inbox.insert(
        id("1793353500000-settings-k"),
        serde_json::from_value(json!({
            "kind": "settings", "keepWorktrees": true, "at": NOW, "doneAt": NOW, "note": null
        }))
        .unwrap(),
    );

    let patch = applied(&state, &inbox, &merged_of(31, &[15]), false);

    assert_eq!(stop_of(&patch), (JOB, None), "{:?}", patch.work);
    assert!(clean_ups(&patch).is_empty(), "{:?}", patch.work);
    let done = patch.state.unwrap();
    let it = &done.items[&item_id(ITEM)];
    assert_eq!((it.class, it.step), (Class::Done, None));
    assert!(
        it.history
            .values()
            .any(|line| line == "kept the worktree of gh-15"),
        "{:?}",
        it.history
    );
}

/// [`in_review`] blocked by the batch before any gate's Yes: no answer in the inbox.
fn before_the_yes() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = in_review();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::Blocked;
    it.next = Some("tests are red".to_owned());
    it.worker.as_mut().unwrap().state = WorkerState::Failed;
    inbox.retain(|_, doc| !matches!(doc, InboxDoc::Answer { .. }));
    (state, inbox)
}

#[test]
fn a_merge_on_github_before_the_yes_cleans_up() {
    let (state, inbox) = before_the_yes();

    let patch = applied(&state, &inbox, &merged_of(31, &[15]), false);

    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    let it = &done.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Done);
    assert!(it.history.values().any(|line| line == MERGED_ON_GITHUB));
    no_leftovers(&removed(&done, &inbox, &["gh-15"]));
}

/// [`shown_only`]'s acme-demo-15 on its cherry-pick PR #38 (picked from #31), its cherry-pick
/// Worker live: the record names it and the first Worker's worktree.
fn cherry_picking() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = shown_only();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.cherry_pick_of = Some(31);
    it.merged_head = Some(HEAD.to_owned());
    it.class = Class::CherryPick;
    let mut pr = Pr::opened(38);
    pr.head = Some(CHERRY_HEAD.to_owned());
    it.pr = Some(pr);
    recorded(&mut state, "gh-15-cherry-pick");
    (state, inbox)
}

#[test]
fn a_cherry_pick_merge_outside_the_follow_up_cleans_up() {
    let (state, inbox) = cherry_picking();

    let patch = applied(&state, &inbox, &merged_of(38, &[15]), false);

    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    let mut names = cleaned_names(&patch);
    names.sort_unstable();
    assert_eq!(names, ["gh-15", "gh-15-cherry-pick"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    assert_eq!(done.items[&item_id(ITEM)].class, Class::Done);
    let both = removed(&done, &inbox, &["gh-15-cherry-pick", "gh-15"]);
    no_leftovers(&both);
}

/// A batch whose acme-demo-16 merged and whose acme-demo-15 is blocked, its Worker failed and
/// its worktree recorded: the end card asks about acme-demo-15.
fn one_blocked() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    it.class = Class::Done;
    it.worker = None;
    it.pr = Some(Pr::opened(116));
    it.next = Some(String::new());
    state
        .session_logs
        .retain(|record| record.item != item_id("acme-demo-16"));
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::Blocked;
    it.worker.as_mut().unwrap().state = WorkerState::Failed;
    it.next = Some("the migration conflicts with #29".to_owned());
    recorded(&mut state, "gh-15");
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "settings", "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let asked = taken_patch(&state, &inbox, &id("1793534400900-settings-a"), &doc);
    let card = qid("end-acme-demo-15-1");
    assert_eq!(asked.asked, vec![card.clone()]);
    (asked.state.unwrap_or(state), inbox, card)
}

#[test]
fn leave_it_blocked_cleans_up() {
    let (state, inbox, card) = one_blocked();
    let (doc_id, doc) = answer_to(&state, &card, LEAVE_IT_BLOCKED);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let left = patch.state.unwrap();
    assert!(left.items[&item_id(ITEM)].left_blocked);
    assert_eq!(leftovers(&left), [(item_id(ITEM), named("gh-15"))]);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    no_leftovers(&removed(&left, &inbox, &["gh-15"]));
}

/// acme-demo-15's start of `role` (none: its Worker) handed out and in flight: the record names
/// its worktree, nothing landed in it.
fn starting(role: Option<Role>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = dispatched_state();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    let worker = it.worker.as_mut().unwrap();
    assert!(worker.state.is_live() && worker.id.is_none(), "{worker:?}");
    worker.role = role;
    let name = WorkerName::of_item_as(it, role).unwrap();
    recorded(&mut state, name.as_str());
    (state, inbox)
}

/// The skip of acme-demo-15, the write guard `guarded`.
fn skipped(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, guarded: bool) -> Patch {
    let (doc_id, doc) = command("skip", Some(ITEM));
    if guarded {
        taken_guarded(state, inbox, &doc_id, &doc)
    } else {
        taken_patch(state, inbox, &doc_id, &doc)
    }
}

/// `state` with acme-demo-15 alone in its batch: no other Item keeps a worktree.
fn alone(mut state: HudState) -> HudState {
    state.items.shift_remove(&item_id("acme-demo-16"));
    state
        .session_logs
        .retain(|record| record.item == item_id(ITEM));
    state
}

/// Ruling R6, narrowed by R7: after a start `claude` refused as not trusted (no session can run
/// in its worktree), the Item's end cleans up its own record, and the batch may be removed.
#[test]
fn an_untrusted_start_cleans_up_its_record() {
    let (state, inbox) = starting(None);
    let untrusted = applied(
        &alone(state),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Untrusted {
                repo: RepoName::new("acme/demo").unwrap(),
                host: local(),
                clone: PathBuf::from("/home/user/code/demo"),
            },
        ),
        false,
    )
    .state
    .unwrap();
    assert!(untrusted.items[&item_id(ITEM)].worker.is_none());
    let batch = untrusted.items[&item_id(ITEM)].batch.clone().unwrap();

    let patch = skipped(&untrusted, &inbox, false);

    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let cleaned = removed(&patch.state.unwrap(), &inbox, &["gh-15"]);
    no_leftovers(&cleaned);
    assert_eq!(batch_remove::refusal(&cleaned, &batch), None);
}

/// Ruling R7: a taken-back start's `--bg` may have run, so its end sends no clean up of its own
/// worktree (the sweep reads the real rows); its record stays a leftover, and the batch's
/// Remove is not refused for it (no session landed in it).
#[test]
fn a_taken_back_start_sends_no_clean_up() {
    let (state, inbox) = starting(None);
    let mut taken_back = alone(state);
    super::super::take_back_start(taken_back.items.get_mut(&item_id(ITEM)).unwrap());
    let batch = taken_back.items[&item_id(ITEM)].batch.clone().unwrap();

    let patch = skipped(&taken_back, &inbox, false);

    assert!(clean_ups(&patch).is_empty(), "{:?}", patch.work);
    let skipped = patch.state.unwrap();
    assert_eq!(leftovers(&skipped), [(item_id(ITEM), named("gh-15"))]);
    assert_eq!(batch_remove::refusal(&skipped, &batch), None);
}

/// The failed start of acme-demo-15's Worker or Agent.
fn start_failed() -> WorkResult {
    worker_result(
        ITEM,
        WorkerEvent::StartFailed {
            reason: "the session's row did not show within 10 s".to_owned(),
        },
    )
}

/// Ruling R7: a failed start's `--bg` may have run (its row showed late, and the `retry`
/// adopts it), so it sends no clean up, for the planner's pinned worktree as for the Worker's:
/// the Item stays blocked with its line, its record stays, and a blocked Item has no
/// leftover. Its later skip sends none either.
#[test]
fn a_failed_start_sends_no_clean_up_and_keeps_its_record() {
    for (role, name) in [(Some(Role::Plan), "gh-15-plan"), (None, "gh-15")] {
        let (state, inbox) = starting(role);

        let patch = applied(&state, &inbox, &start_failed(), false);

        assert!(clean_ups(&patch).is_empty(), "{name}: {:?}", patch.work);
        let blocked = patch.state.unwrap();
        let it = &blocked.items[&item_id(ITEM)];
        assert_eq!(it.class, Class::Blocked, "{name}");
        assert_eq!(
            it.next.as_deref(),
            Some("worker could not start: the session's row did not show within 10 s"),
            "{name}"
        );
        assert!(
            blocked
                .session_logs
                .iter()
                .any(|record| record.item == item_id(ITEM)
                    && record.name == name
                    && record.cleaned_at.is_none()),
            "{name}: {:?}",
            blocked.session_logs
        );
        no_leftovers(&alone(blocked.clone()));
        if role.is_none() {
            let skip = skipped(&blocked, &inbox, false);
            assert!(!cleaned_names(&skip).contains(&"gh-15"), "{:?}", skip.work);
        }
    }
}

/// Ruling R6: a clean up closes its record by itself, so a record whose Item left the state (a
/// leftover) is closed by its clean up too.
#[test]
fn a_clean_up_of_a_record_whose_item_left_closes_the_record() {
    let (mut state, inbox) = running();
    state.session_logs.push(record_of("acme-demo-99", "gh-99"));
    let gone = (item_id("acme-demo-99"), named("gh-99"));
    assert!(leftovers(&state).contains(&gone));

    let patch = apply_at(
        &state,
        &inbox,
        &result(
            START,
            WorkOutcome::CleanedUp {
                item: item_id("acme-demo-99"),
                name: named("gh-99"),
                outcome: Ok(CleanUp::Removed),
                refused: Vec::new(),
            },
        ),
    )
    .unwrap();

    let closed = patch.state.unwrap();
    let record = closed
        .session_logs
        .iter()
        .find(|record| record.item == item_id("acme-demo-99"))
        .unwrap();
    assert_eq!(record.cleaned_at, Some(millis()));
    assert!(!leftovers(&closed).contains(&gone));
}

/// Under the write guard each end path writes `would clean up <name>` for each worktree and
/// hands out no clean up.
#[test]
fn under_the_write_guard_each_end_path_writes_would_clean_up_only() {
    let would = |state: &HudState, name: &str| {
        state.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| *line == clean_up::would_clean_up(&named(name)))
    };
    let (state, inbox) = closed_while_done();
    let closed = applied(&state, &inbox, &closed_read(), true);
    let (state, inbox) = shown_only();
    let shown = applied(&state, &inbox, &merged_of(31, &[15]), true);
    let (state, inbox) = before_the_yes();
    let on_github = applied(&state, &inbox, &merged_of(31, &[15]), true);
    let (state, inbox, card) = one_blocked();
    let (doc_id, doc) = answer_to(&state, &card, LEAVE_IT_BLOCKED);
    let left = taken_guarded(&state, &inbox, &doc_id, &doc);
    for (path, patch) in [
        ("closed", &closed),
        ("shown only", &shown),
        ("on GitHub", &on_github),
        ("left blocked", &left),
    ] {
        assert!(clean_ups(patch).is_empty(), "{path}: {:?}", patch.work);
        assert!(
            would(patch.state.as_ref().unwrap(), "gh-15"),
            "{path}: {:?}",
            patch.state.as_ref().unwrap().items[&item_id(ITEM)].history
        );
    }
    let (state, inbox) = cherry_picking();
    let picked = applied(&state, &inbox, &merged_of(38, &[15]), true);
    assert!(clean_ups(&picked).is_empty(), "{:?}", picked.work);
    let picked = picked.state.unwrap();
    assert!(would(&picked, "gh-15") && would(&picked, "gh-15-cherry-pick"));
}

/// The landing of the clean up of acme-demo-15's worktree `name` with `outcome`.
fn landed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    name: &str,
    outcome: Result<CleanUp, String>,
) -> HudState {
    let cleaned = WorkOutcome::CleanedUp {
        item: item_id(ITEM),
        name: named(name),
        outcome,
        refused: Vec::new(),
    };
    apply_at(state, inbox, &result(START, cleaned))
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| state.clone())
}

/// Work left in the worktree: the clean up's Keep or Remove card.
fn not_pushed() -> CleanUp {
    CleanUp::NotPushed {
        files: vec![" M src/lib.rs".to_owned()],
        commits: 1,
        numstat: None,
        worktree: String::new(),
    }
}

/// The user's `retry` of acme-demo-15.
fn retried(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, doc) = command("retry", Some(ITEM));
    taken_patch(state, inbox, &doc_id, &doc)
}

/// That `patch` is a `retry` refused while the Item's clean up runs or waits for its card.
fn waits_for_its_clean_up(patch: &Patch, at: &str) {
    assert_eq!(patch.work, Vec::new(), "{at}");
    let notes: Vec<Option<&str>> = patch.inbox.values().map(note_of_any).collect();
    assert_eq!(
        notes,
        [Some(crate::domain::commands::CLEAN_UP_RUNS)],
        "{at}"
    );
}

/// That `patch` is a `retry` that starts acme-demo-15's Worker afresh (no resume of the
/// session whose worktree went).
fn starts_afresh(patch: &Patch, at: &str) {
    let starts: Vec<&Work> = patch
        .work
        .iter()
        .map(|work| match work {
            Work::Stop {
                then: Some(then), ..
            } => then,
            other => other,
        })
        .collect();
    assert!(
        matches!(starts.as_slice(), [Work::Dispatch { .. }]),
        "{at}: {:?}",
        patch.work
    );
}

/// "Leave it blocked" then `retry`: the retry waits for the clean up, then starts afresh.
#[test]
fn a_left_blocked_item_is_retried_only_once_its_clean_up_ended() {
    let (state, inbox, card) = one_blocked();
    let (doc_id, doc) = answer_to(&state, &card, LEAVE_IT_BLOCKED);
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let left = patch.state.unwrap();

    waits_for_its_clean_up(&retried(&left, &inbox), "in flight");
    let card = landed(&left, &inbox, "gh-15", Ok(not_pushed()));
    waits_for_its_clean_up(&retried(&card, &inbox), "its card open");

    starts_afresh(
        &retried(&removed(&left, &inbox, &["gh-15"]), &inbox),
        "removed",
    );
}

/// A clean up that failed (a host lost) is what the next `retry` sends again (D7), before any
/// start, and that retry takes back "Leave it blocked": a second `retry` starts the Worker once
/// the worktree is gone.
#[test]
fn a_retry_after_a_failed_clean_up_sends_the_clean_up_first() {
    let (state, inbox, card) = one_blocked();
    let (doc_id, doc) = answer_to(&state, &card, LEAVE_IT_BLOCKED);
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let lost = landed(
        &patch.state.unwrap(),
        &inbox,
        "gh-15",
        Err("the host is lost".to_owned()),
    );

    let again = retried(&lost, &inbox);

    assert_eq!(cleaned_names(&again), ["gh-15"], "{:?}", again.work);
    let sent = again.state.unwrap();
    assert!(!sent.items[&item_id(ITEM)].left_blocked);
    let gone = landed(&sent, &inbox, "gh-15", Ok(CleanUp::Removed));
    starts_afresh(&retried(&gone, &inbox), "removed");
}

/// A failed read of acme-demo-15's PR #31.
fn failed_read() -> WorkResult {
    result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 31,
            read: Err("HTTP 502".to_owned()),
        },
    )
}

/// A failed PR read of an Item whose issue the board read done ends it, and cleans it up.
#[test]
fn a_failed_pr_read_that_ends_the_item_cleans_up() {
    let (state, inbox) = closed_while_done();

    let patch = applied(&state, &inbox, &failed_read(), false);

    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    assert_eq!(done.items[&item_id(ITEM)].class, Class::Done);
    no_leftovers(&removed(&done, &inbox, &["gh-15"]));
}

/// The issue closed by hand, its PR left open (`pr_stays_open`): the Item is done, and cleaned
/// up.
#[test]
fn an_open_pr_whose_issue_is_done_cleans_up() {
    let (state, inbox) = closed_while_done();
    let read = super::pr_reads::open(super::pr_reads::open_case("a person's open thread"));

    let patch = applied(&state, &inbox, &read, false);

    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    let it = &done.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Done);
    assert!(
        it.history
            .values()
            .any(|line| *line == crate::domain::follow::pr_stays_open(31))
    );
    no_leftovers(&removed(&done, &inbox, &["gh-15"]));
}

/// A cherry-pick PR left to the user (`cherryPickMerge: never`, or a No): the Item is done, and
/// both its worktrees are cleaned up as after the merge that started it.
#[test]
fn a_cherry_pick_left_to_you_cleans_up() {
    let (state, inbox) = cherry_picking();
    let mut next = state.clone();

    let work = in_agents_context(|ctx| {
        let it = next.items.get_mut(&item_id(ITEM)).unwrap();
        super::super::left_to_you((&state, &inbox), (&item_id(ITEM), it), 38, ctx)
    });

    let patch = Patch {
        work,
        ..Patch::default()
    };
    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    let mut names = cleaned_names(&patch);
    names.sort_unstable();
    assert_eq!(names, ["gh-15", "gh-15-cherry-pick"], "{:?}", patch.work);
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Done);
    no_leftovers(&removed(&next, &inbox, &["gh-15-cherry-pick", "gh-15"]));
}

/// An umbrella's close that landed ends it: a worktree of an Agent it ran before it was read an
/// umbrella is cleaned up. Its own record (no own Worker, no refused start) is the sweep's
/// (Ruling R7).
#[test]
fn an_umbrella_close_cleans_up() {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::Umbrella;
    it.worker = None;
    recorded(&mut state, "gh-15-plan");
    let closed = result(
        START,
        WorkOutcome::IssueClosed {
            item: item_id(ITEM),
            number: 15,
            outcome: Ok(crate::domain::WriteOutcome::Sent),
        },
    );

    let patch = applied(&state, &inbox, &closed, false);

    assert_eq!(cleaned_names(&patch), ["gh-15-plan"], "{:?}", patch.work);
    let done = patch.state.unwrap();
    assert_eq!(done.items[&item_id(ITEM)].class, Class::Done);
    let cleaned = removed(&done, &inbox, &["gh-15-plan"]);
    assert!(
        leftovers(&cleaned)
            .iter()
            .all(|(item, name)| *item != item_id(ITEM) || name.as_str() != "gh-15-plan")
    );
}

/// An Item that left the board's scope ends skipped, its live Worker stopped and its worktree
/// cleaned up.
#[test]
fn an_item_gone_from_the_scope_cleans_up() {
    let (state, inbox) = in_review();
    let mut read = change(vec![row("acme/demo", 16)]);
    read.gone = BTreeMap::from([(item_id(ITEM), GoneAs::LeftScope)]);

    let patch = changed(&state, &inbox, read);

    assert_eq!(stop_of(&patch).0, JOB, "{:?}", patch.work);
    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let skipped = patch.state.unwrap();
    assert_eq!(skipped.items[&item_id(ITEM)].class, Class::Skipped);
    let cleaned = removed(&skipped, &inbox, &["gh-15"]);
    assert!(
        !leftovers(&cleaned).contains(&(item_id(ITEM), named("gh-15"))),
        "{:?}",
        leftovers(&cleaned)
    );
}

/// `ended`, the state an end path committed (its clean up in flight), after an engine restart:
/// the same batch's resumed Board commit with `rows`.
fn resumed_after(ended: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, rows: Vec<Row>) -> Patch {
    let board = resumed(rows, &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")]);
    apply_at(&reloaded(ended), inbox, &board).unwrap()
}

/// acme-demo-15's row read done, and acme-demo-16's.
fn done_rows() -> Vec<Row> {
    let mut done = row("acme/demo", 15);
    done.class = Class::Done;
    vec![done, row("acme/demo", 16)]
}

/// The engine died while `ended`'s clean up of `names` ran: the resumed batch sends it again,
/// because the end's line says when it was sent (`clean_up::sent_at`).
fn sent_again(
    ended: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    rows: Vec<Row>,
    names: &[&str],
) {
    assert_eq!(
        ended.items[&item_id(ITEM)].step,
        Some(FlowStep::CleanUp),
        "its clean up runs"
    );
    let again = resumed_after(ended, inbox, rows);
    let mut cleaned = cleaned_names(&again);
    cleaned.sort_unstable();
    assert_eq!(cleaned, names, "{:?}", again.work);
}

#[test]
fn a_clean_up_the_engine_died_in_is_sent_again_after_a_failed_pr_read() {
    let (state, inbox) = closed_while_done();
    let ended = applied(&state, &inbox, &failed_read(), false)
        .state
        .unwrap();

    sent_again(&ended, &inbox, done_rows(), &["gh-15"]);
}

#[test]
fn a_clean_up_the_engine_died_in_is_sent_again_after_an_open_pr_whose_issue_is_done() {
    let (state, inbox) = closed_while_done();
    let read = super::pr_reads::open(super::pr_reads::open_case("a person's open thread"));
    let ended = applied(&state, &inbox, &read, false).state.unwrap();

    sent_again(&ended, &inbox, done_rows(), &["gh-15"]);
}

#[test]
fn a_clean_up_the_engine_died_in_is_sent_again_after_a_cherry_pick_left_to_you() {
    let (state, inbox) = cherry_picking();
    let mut ended = state.clone();
    in_agents_context(|ctx| {
        let it = ended.items.get_mut(&item_id(ITEM)).unwrap();
        super::super::left_to_you((&state, &inbox), (&item_id(ITEM), it), 38, ctx)
    });

    sent_again(&ended, &inbox, done_rows(), &["gh-15", "gh-15-cherry-pick"]);
}

#[test]
fn a_clean_up_the_engine_died_in_is_sent_again_after_an_umbrella_close() {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::Umbrella;
    it.worker = None;
    recorded(&mut state, "gh-15-plan");
    let closed = result(
        START,
        WorkOutcome::IssueClosed {
            item: item_id(ITEM),
            number: 15,
            outcome: Ok(crate::domain::WriteOutcome::Sent),
        },
    );
    let ended = applied(&state, &inbox, &closed, false).state.unwrap();

    sent_again(&ended, &inbox, done_rows(), &["gh-15-plan"]);
}

#[test]
fn a_clean_up_the_engine_died_in_is_sent_again_after_an_item_left_the_board() {
    let (state, inbox) = in_review();
    let mut read = change(vec![row("acme/demo", 16)]);
    read.gone = BTreeMap::from([(item_id(ITEM), GoneAs::LeftScope)]);
    let ended = changed(&state, &inbox, read).state.unwrap();
    assert!(
        ended.items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| line == "gone from the board: left the scope")
    );

    sent_again(&ended, &inbox, vec![row("acme/demo", 16)], &["gh-15"]);
}

/// Ruling R7 (review I2): a fix start on an Item with a PR that failed keeps its Worker
/// `failed` with no job id, and its `--bg` may have run. At any later end (a skip, a merge) its
/// own worktree is left to the sweep: no clean up of it, and the Item still ends (no step
/// waits for a clean up that is never sent). A session that lands later clears it
/// ([`a_resume_that_lands_after_a_failed_start_cleans_up_at_its_end`]).
#[test]
fn a_failed_fix_start_on_an_item_with_a_pr_sends_no_clean_up_at_its_end() {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    let worker = it.worker.as_mut().unwrap();
    worker.id = None;
    worker.state = WorkerState::Working;
    let failed = applied(&state, &inbox, &start_failed(), false)
        .state
        .unwrap();
    let worker = failed.items[&item_id(ITEM)].worker.clone().unwrap();
    assert_eq!((worker.state, worker.id), (WorkerState::Failed, None));

    let skip = skipped(&failed, &inbox, false);
    assert!(clean_ups(&skip).is_empty(), "{:?}", skip.work);
    let ended = skip.state.unwrap();
    let it = &ended.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Skipped);
    assert_ne!(it.step, Some(FlowStep::CleanUp));
    assert!(super::super::clean_ups_ended(
        &ended,
        &item_id(ITEM),
        it,
        false
    ));
    assert_eq!(leftovers(&ended), [(item_id(ITEM), named("gh-15"))]);

    let merge = applied(&failed, &inbox, &merged_of(31, &[15]), false);
    assert!(clean_ups(&merge).is_empty(), "{:?}", merge.work);
    let merged = merge.state.unwrap();
    let it = &merged.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Done);
    assert_ne!(it.step, Some(FlowStep::CleanUp));
}

/// The relay's `--bg --resume` of acme-demo-15 (an Allow) that failed: its line is "the Allow
/// did not reach gh-15: …", and its Worker is kept `failed` with its decision not delivered.
fn relay_did_not_reach() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (_, next, inbox, _) = relay_of("allow");
    let failed = worker_result(
        ITEM,
        WorkerEvent::StartFailed {
            reason: "the resume failed: no row".to_owned(),
        },
    );
    let after = apply_at(&next, &inbox, &failed).unwrap().state.unwrap();
    let it = &after.items[&item_id(ITEM)];
    assert_eq!(
        it.next.as_deref(),
        Some("the Allow did not reach gh-15: the resume failed: no row")
    );
    assert!(it.worker.as_ref().unwrap().start_unconfirmed);
    (after, inbox)
}

/// Review I2 of fix round 2 (Ruling R9): a relay's resume that failed may still run (its line
/// is the relay's, no "could not start" line), so the Item's end sends no clean up of its
/// worktree, and the Item ends.
#[test]
fn a_relay_resume_that_did_not_reach_sends_no_clean_up_at_its_end() {
    let (failed, inbox) = relay_did_not_reach();

    let skip = skipped(&failed, &inbox, false);

    assert!(!cleaned_names(&skip).contains(&"gh-15"), "{:?}", skip.work);
    let ended = skip.state.unwrap();
    let it = &ended.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Skipped);
    assert_ne!(it.step, Some(FlowStep::CleanUp));
}

/// Review I3 (Ruling R9): a resume that lands is a landed session. A Worker kept `failed` after
/// an earlier start of it failed (its mark set) is resumed again (here by a relayed Allow, its
/// stop then its `--bg --resume`); once that resume lands (`WorkerEvent::Resumed`), the Item's
/// end cleans up its worktree again.
#[test]
fn a_resume_that_lands_after_a_failed_start_cleans_up_at_its_end() {
    let (patch, mut resuming, inbox, _) = relay_of("allow");
    assert!(
        matches!(stop_of(&patch).1, Some(Work::Resume { .. })),
        "the relay resumes it: {:?}",
        patch.work
    );
    // An earlier start of this Worker failed (`start_failed` keeps it `failed`, marked).
    resuming
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .start_unconfirmed = true;

    let landed = apply_at(
        &resuming,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15-2".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(
        !landed.items[&item_id(ITEM)]
            .worker
            .as_ref()
            .unwrap()
            .start_unconfirmed
    );

    let skip = skipped(&landed, &inbox, false);

    assert!(cleaned_names(&skip).contains(&"gh-15"), "{:?}", skip.work);
}

/// Review I3 (2) (Ruling R9): an end that sends the clean up of a live Worker whose last resume
/// is not confirmed (it stops it first) keeps that clean up the Item's: after an engine restart
/// before its outcome, the resumed batch sends it again, so the step can end.
#[test]
fn a_restart_during_a_live_workers_end_resends_its_clean_up() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .start_unconfirmed = true;

    let skip = skipped(&state, &inbox, false);

    assert_eq!(stop_of(&skip).0, JOB, "{:?}", skip.work);
    assert_eq!(cleaned_names(&skip), ["gh-15"], "{:?}", skip.work);
    let ended = skip.state.unwrap();
    sent_again(&ended, &inbox, done_rows(), &["gh-15"]);
}
