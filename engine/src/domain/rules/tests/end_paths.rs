//! Bounded resources Task 3 (gaps 4 and 5): every end of an Item cleans up what the record
//! names, through the clean up the merge and the skip already send, so the write guard, the
//! unpushed-work rule and the Keep or Remove card stay as they are; once each clean up landed
//! the record names no leftover.

use super::pr_reads::merged_of;
use super::*;
use crate::domain::batch_remove;
use crate::domain::batch_report::LEAVE_IT_BLOCKED;
use crate::domain::clean_up::{self, CleanUp, leftovers};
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

/// After an end, the record of an Item with no Worker of its own (Ruling R6) is cleaned up, and
/// the batch may be removed.
fn ends_clean(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    assert!(state.items[&item_id(ITEM)].worker.is_none());
    let batch = state.items[&item_id(ITEM)].batch.clone().unwrap();

    let patch = skipped(state, inbox, false);

    assert_eq!(cleaned_names(&patch), ["gh-15"], "{:?}", patch.work);
    let skipped = patch.state.unwrap();
    assert!(batch_remove::refusal(&skipped, &batch).is_some());
    let cleaned = removed(&skipped, inbox, &["gh-15"]);
    no_leftovers(&cleaned);
    assert_eq!(batch_remove::refusal(&cleaned, &batch), None);
}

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

    ends_clean(&untrusted, &inbox);
}

#[test]
fn a_taken_back_start_cleans_up_its_record() {
    let (state, inbox) = starting(None);
    let mut taken_back = alone(state);
    super::super::take_back_start(taken_back.items.get_mut(&item_id(ITEM)).unwrap());

    ends_clean(&taken_back, &inbox);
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
