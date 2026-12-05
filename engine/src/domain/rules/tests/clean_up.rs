//! Spec §5.6 "Clean up": after an Item's PR merged, its Worker's worktree, branch and stopped
//! session go once the Worker is stopped; work that is not pushed is never removed without the
//! user's Remove on the Keep or Remove card.

use super::*;
use crate::domain::clean_up::{self, CleanUp};
use crate::domain::flow_step::FlowStep;
use crate::domain::follow::MERGED;
use crate::domain::item::Pr;
use crate::domain::pr_facts::PrRead;
use crate::domain::question::{CleanUpFile, FileChange};

const ITEM: &str = "acme-demo-15";
const HEAD: &str = "5151515151515151515151515151515151515151";
const JOB: &str = "fake-acme-demo-15";

fn name() -> WorkerName {
    WorkerName::new("gh-15").unwrap()
}

/// [`running`]'s acme-demo-15 in review on PR #31 at [`HEAD`], its Worker still live.
fn in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    let mut pr = Pr::opened(31);
    pr.head = Some(HEAD.to_owned());
    it.pr = Some(pr);
    (state, inbox)
}

/// A `Merged` read of PR `number`, which closes #15.
fn merged_of(number: u32) -> WorkResult {
    result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number,
            read: Ok(PrRead::Merged {
                merged_at: None,
                closes: vec![issue_key("acme/demo", 15)],
            }),
        },
    )
}

/// The clean up of gh-15 that `force` asks.
fn clean(force: bool) -> Work {
    Work::CleanUp {
        item: item_id(ITEM),
        name: name(),
        id: Some(JOB.to_owned()),
        base: clean_up::Base::PrHead(HEAD.to_owned()),
        force,
    }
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

/// [`in_review`] after its merge (the commit's state).
fn merged() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = in_review();
    let next = apply_at(&state, &inbox, &merged_of(31))
        .unwrap()
        .state
        .unwrap();
    (next, inbox)
}

/// What a clean up's `outcome` commits on `state`.
fn cleaned(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    outcome: Result<CleanUp, String>,
) -> Option<Patch> {
    apply_at(
        state,
        inbox,
        &result(
            START,
            WorkOutcome::CleanedUp {
                item: item_id(ITEM),
                name: name(),
                outcome,
                refused: Vec::new(),
            },
        ),
    )
}

const WORKTREE: &str = "/code/demo/.claude/worktrees/gh-15";

fn not_pushed() -> CleanUp {
    CleanUp::NotPushed {
        files: vec!["?? notes.md".to_owned(), " M src/lib.rs".to_owned()],
        commits: 1,
        numstat: Some("4\t2\tsrc/lib.rs\n".to_owned()),
        worktree: WORKTREE.to_owned(),
    }
}

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item_id(ITEM)]
        .history
        .values()
        .cloned()
        .collect()
}

#[test]
fn a_merge_cleans_up_after_the_stop() {
    let (state, inbox) = in_review();

    let patch = apply_at(&state, &inbox, &merged_of(31)).unwrap();

    assert_eq!(
        stop_of(&patch),
        (JOB, Some(&clean(false))),
        "{:?}",
        patch.work
    );
    assert_eq!(clean_ups(&patch).len(), 1, "{:?}", patch.work);
    let next = patch.state.unwrap();
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Done);
    assert_eq!(it.step, Some(FlowStep::CleanUp));

    // The confirmed stop hands the clean up out.
    let stopped = apply_at(
        &next,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Stopped {
                then: Some(Box::new(clean(false))),
            },
        ),
    )
    .unwrap();
    assert_eq!(stopped.work, vec![clean(false)]);

    // A Worker that is not live is cleaned up at once.
    let (mut ended, inbox) = in_review();
    ended
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Done;
    let patch = apply_at(&ended, &inbox, &merged_of(31)).unwrap();
    assert_eq!(patch.work, vec![clean(false)], "{:?}", patch.work);
}

/// Issue #114: with "Keep worktrees after merge" on (a taken `settings` doc), the merge stops
/// the Worker and cleans up nothing: no card, the worktree kept with its line, the Item done.
#[test]
fn keep_worktrees_after_merge_asks_nothing_and_keeps_the_worktree() {
    let (state, mut inbox) = in_review();
    inbox.insert(
        id("1793353500000-settings-k"),
        serde_json::from_value(json!({
            "kind": "settings",
            "keepWorktrees": true,
            "at": NOW,
            "doneAt": NOW,
            "note": null
        }))
        .unwrap(),
    );

    let patch = apply_at(&state, &inbox, &merged_of(31)).unwrap();

    assert!(clean_ups(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(stop_of(&patch), (JOB, None), "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    let next = patch.state.unwrap();
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(it.class, Class::Done);
    assert_eq!(it.step, None);
    assert!(
        lines(&next).contains(&"kept the worktree of gh-15".to_owned()),
        "{:?}",
        lines(&next)
    );
}

/// Issue #132: a Worker whose turn ended (`done`, its session idle but alive, as the agents
/// list showed for 21 hours) is stopped at the merge too when the worktree is kept: the Item
/// holds no agent after its merge. Its state stays `done`.
#[test]
fn keep_worktrees_after_merge_stops_the_idle_session_of_a_done_worker() {
    let (mut state, mut inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Done;
    inbox.insert(
        id("1793353500000-settings-k"),
        serde_json::from_value(json!({
            "kind": "settings",
            "keepWorktrees": true,
            "at": NOW,
            "doneAt": NOW,
            "note": null
        }))
        .unwrap(),
    );

    let patch = apply_at(&state, &inbox, &merged_of(31)).unwrap();

    assert_eq!(stop_of(&patch), (JOB, None), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
}

/// Fix round 1, minor 2: a Worker still starting at the merge (live, no job id) is not
/// cleaned up, and its line says why.
#[test]
fn a_worker_still_starting_at_the_merge_is_one_line() {
    let (mut state, inbox) = in_review();
    let worker = state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.id = None;

    let patch = apply_at(&state, &inbox, &merged_of(31)).unwrap();

    assert!(clean_ups(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(
        lines(&next)
            .contains(&"could not clean up gh-15: its Worker was still starting".to_owned()),
        "{:?}",
        lines(&next)
    );
}

/// The merge of PR #31 that starts acme-demo-15's cherry-pick onto `release/12`, with
/// [`in_review`]'s Worker gh-15 (whose session the record holds).
fn picking() -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .cherry_pick = "release/12".to_owned();
    let picking = in_agents_context(|ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &merged_of(31),
            ctx,
        )
    })
    .unwrap();
    (picking, inbox)
}

#[test]
fn a_cherry_pick_start_cleans_up_nothing_and_a_shown_only_merge_cleans_up() {
    // The merge that starts the cherry-pick: the Item goes on, its worktrees wait for the
    // cherry-pick PR's merge.
    let (picking, _) = picking();
    assert!(clean_ups(&picking).is_empty(), "{:?}", picking.work);
    let on_38 = picking.state.unwrap();
    let it = &on_38.items[&item_id(ITEM)];
    assert_eq!(it.cherry_pick_of, Some(31));
    assert_ne!(it.step, Some(FlowStep::CleanUp));

    // Another's PR under `showOnly`.
    let (state, mut inbox) = in_review();
    crate::domain::examples::set_flows(&mut inbox, "acme/demo", json!({"otherPRs": "showOnly"}));
    let state = flows_set_before_the_start(&state, &inbox);
    let shown = apply_at(&state, &inbox, &merged_of(31)).unwrap();
    // Bounded resources Task 3: the Item ends, so its worktree is cleaned up after the stop.
    assert_eq!(
        stop_of(&shown),
        (JOB, Some(&clean(false))),
        "{:?}",
        shown.work
    );
    assert_eq!(
        shown.state.unwrap().items[&item_id(ITEM)].class,
        Class::Done
    );
}

#[test]
fn not_pushed_asks_and_removes_nothing() {
    let (state, inbox) = merged();

    let patch = cleaned(&state, &inbox, Ok(not_pushed())).unwrap();

    let card = qid("clean-up-acme-demo-15");
    assert_eq!(patch.asked, vec![card.clone()]);
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(matches!(
        &next.questions[&card],
        Question::Choice { options, recommended, .. }
            if options == &["Keep", "Remove"] && recommended.as_deref() == Some("Keep")
    ));
    let Question::Choice {
        clean_up: Some(facts),
        ..
    } = &next.questions[&card]
    else {
        panic!("{:?}", next.questions[&card]);
    };
    assert_eq!(facts.worker, "gh-15");
    assert_eq!(facts.worktree, WORKTREE);
    assert_eq!(
        facts.files,
        [
            CleanUpFile {
                path: "notes.md".to_owned(),
                change: FileChange::New,
                lines: None,
            },
            CleanUpFile {
                path: "src/lib.rs".to_owned(),
                change: FileChange::Changed,
                lines: Some(6),
            },
        ]
    );
    assert_eq!((facts.more, facts.commits), (0, 1));
    assert_eq!(next.items[&item_id(ITEM)].step, Some(FlowStep::CleanUp));
    assert!(
        !lines(&next)
            .iter()
            .any(|line| clean_up::is_clean_up_line(line)),
        "{:?}",
        lines(&next)
    );
}

#[test]
fn removed_writes_its_line_and_ends_the_step() {
    let (state, inbox) = merged();

    let next = cleaned(&state, &inbox, Ok(CleanUp::Removed))
        .unwrap()
        .state
        .unwrap();

    assert!(lines(&next).contains(&"cleaned up gh-15".to_owned()));
    assert_eq!(next.items[&item_id(ITEM)].step, None);
}

/// The card on `merged()`'s state, and the state that asks it.
fn asked() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = merged();
    let next = cleaned(&state, &inbox, Ok(not_pushed()))
        .unwrap()
        .state
        .unwrap();
    (next, inbox, qid("clean-up-acme-demo-15"))
}

#[test]
fn keep_keeps() {
    let (state, inbox, card) = asked();
    let (doc_id, doc) = answer_to(&state, &card, "Keep");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(lines(&next).contains(&"kept the worktree of gh-15".to_owned()));
    assert_eq!(next.items[&item_id(ITEM)].step, None);
    // Issue #114: the Item stays done after Keep (the HUD reads MERGED, never BLOCKED).
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Done);
    assert!(patch.inbox[&doc_id].done_at().is_some());
}

#[test]
fn remove_forces_the_clean_up() {
    let (state, inbox, card) = asked();
    let (doc_id, doc) = answer_to(&state, &card, " remove ");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(patch.work, vec![clean(true)]);

    // Any other text is noted and asked again under a new id.
    let (doc_id, doc) = answer_to(&state, &card, "later");
    let again = taken_patch(&state, &inbox, &doc_id, &doc);
    assert!(again.work.is_empty(), "{:?}", again.work);
    assert_eq!(again.asked, vec![qid("clean-up-acme-demo-15-1")]);
    assert!(matches!(
        &again.inbox[&doc_id],
        InboxDoc::Answer { note: Some(note), .. } if note == "answer Keep or Remove"
    ));
}

#[test]
fn a_failed_read_is_one_line_and_removes_nothing() {
    let (state, inbox) = merged();
    let failed = || Err("git status did not read".to_owned());

    let patch = cleaned(&state, &inbox, failed()).unwrap();
    assert!(patch.work.is_empty() && patch.asked.is_empty(), "{patch:?}");
    let next = patch.state.unwrap();
    let again = cleaned(&next, &inbox, failed());

    let said = "could not clean up gh-15: git status did not read".to_owned();
    let all = again.and_then(|patch| patch.state).unwrap_or(next);
    assert_eq!(
        lines(&all).iter().filter(|line| **line == said).count(),
        1,
        "{:?}",
        lines(&all)
    );
}

#[test]
fn a_stop_that_failed_cleans_up_nothing() {
    let (state, inbox) = merged();

    let patch = apply_at(
        &state,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::StopFailed {
                id: JOB.to_owned(),
                reason: "its row still shows a live process after 30 s".to_owned(),
                then: Some(Box::new(clean(false))),
            },
        ),
    )
    .unwrap();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(
        lines(&next).contains(
            &"could not clean up gh-15: its Worker did not stop: its row still shows a live \
          process after 30 s"
                .to_owned()
        )
    );
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Done);
}

#[test]
fn under_the_guard_it_is_a_would_line() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Done;

    let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &merged_of(31), ctx)
    })
    .unwrap();

    assert!(clean_ups(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(lines(&next).contains(&"would clean up gh-15".to_owned()));

    // The same Run resumed without the guard sends what it held.
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    let board = resumed(
        vec![done_row, row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );
    let resumed = apply_at(&reloaded(&next), &inbox, &board).unwrap();
    assert_eq!(clean_ups(&resumed).len(), 1, "{:?}", resumed.work);
}

#[test]
fn a_resumed_run_cleans_up_what_has_no_line() {
    let (state, inbox) = merged();
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    let board = resumed(
        vec![done_row, row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );
    assert!(lines(&state).contains(&MERGED.to_owned()));

    // In flight when the engine died: stopped again, then cleaned up.
    let lost = apply_at(&reloaded(&state), &inbox, &board).unwrap();
    assert_eq!(
        stop_of(&lost),
        (JOB, Some(&clean(false))),
        "{:?}",
        lost.work
    );
    assert_eq!(clean_ups(&lost).len(), 1, "{:?}", lost.work);

    // Its line landed: nothing again.
    let landed = cleaned(&state, &inbox, Ok(CleanUp::Removed))
        .unwrap()
        .state
        .unwrap();
    let again = apply_at(&reloaded(&landed), &inbox, &board).unwrap();
    assert!(clean_ups(&again).is_empty(), "{:?}", again.work);

    // Its card is open: nothing again, the card waits.
    let (asking, inbox, _) = asked();
    let waiting = apply_at(&reloaded(&asking), &inbox, &board).unwrap();
    assert!(clean_ups(&waiting).is_empty(), "{:?}", waiting.work);
}

const CHERRY_HEAD: &str = "3838383838383838383838383838383838383838";
const CHERRY_JOB: &str = "fake-cherry-15";

/// P1 Task 16 (spec §5.6, D7): the cherry-pick PR's merge cleans up the cherry-pick Worker's
/// worktree after its stop, against the cherry-pick PR's head, and the first Worker's
/// (`gh-15`) at once, against the head of PR #31 whose merge started the cherry-pick.
#[test]
fn a_cherry_picks_worktree_is_cleaned_up() {
    let (picking, inbox) = picking();
    let on_38 = picking.state.unwrap();
    assert_eq!(on_38.items[&item_id(ITEM)].pr, None);
    let cherry = WorkerName::new("gh-15-cherry-pick").unwrap();
    let started = apply_at(
        &on_38,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Started {
                id: CHERRY_JOB.to_owned(),
                session_id: "session-cherry-15".to_owned(),
                host: local(),
                port: None,
                name: cherry.clone(),
                adopted: false,
                conflict: None,
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let mut open = started.clone();
    let it = open.items.get_mut(&item_id(ITEM)).unwrap();
    assert_eq!(it.worker.as_ref().unwrap().id.as_deref(), Some(CHERRY_JOB));
    let mut pr = Pr::opened(38);
    pr.head = Some(CHERRY_HEAD.to_owned());
    it.pr = Some(pr);

    let merged = apply_at(&open, &inbox, &merged_of(38)).unwrap();

    let own = Work::CleanUp {
        item: item_id(ITEM),
        name: cherry,
        id: Some(CHERRY_JOB.to_owned()),
        base: clean_up::Base::PrHead(CHERRY_HEAD.to_owned()),
        force: false,
    };
    let first = Work::CleanUp {
        item: item_id(ITEM),
        name: name(),
        id: None,
        base: clean_up::Base::PrHead(HEAD.to_owned()),
        force: false,
    };
    assert_eq!(
        stop_of(&merged),
        (CHERRY_JOB, Some(&own)),
        "{:?}",
        merged.work
    );
    assert!(merged.work.contains(&first), "{:?}", merged.work);
    assert_eq!(clean_ups(&merged).len(), 2, "{:?}", merged.work);

    // Where the merge's follow-up does not run (here `showOnly` and a cherry-pick PR this Run
    // did not open; the same rule holds before the gate's Yes and for a left-out Item): its
    // Worker is stopped, and its worktrees are cleaned up all the same (bounded resources,
    // Task 3: every end cleans up).
    let mut shown = inbox.clone();
    crate::domain::examples::set_flows(&mut shown, "acme/demo", json!({"otherPRs": "showOnly"}));
    let only = apply_at(
        &flows_set_before_the_start(&open, &shown),
        &shown,
        &merged_of(38),
    )
    .unwrap();
    assert_eq!(stop_of(&only), (CHERRY_JOB, Some(&own)), "{:?}", only.work);
    assert!(only.work.contains(&first), "{:?}", only.work);
    assert_eq!(clean_ups(&only).len(), 2, "{:?}", only.work);
}

/// The planner Agent of acme-demo-15, as the record names it.
fn plan() -> WorkerName {
    WorkerName::new("gh-15-plan").unwrap()
}

/// [`in_review`] whose Item ran its planner Agent first: the session logs' record holds it,
/// as `log_purge::noted` kept it when the Agent's session landed.
fn planned_in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = in_review();
    let mut planning = state.clone();
    let worker = planning
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.role = Some(crate::domain::worker::Role::Plan);
    worker.session_id = Some("plan-session-15".to_owned());
    crate::domain::log_purge::noted(&state, &mut planning, &at(NOW));
    let mut next = state;
    next.session_logs = planning.session_logs;
    assert!(
        next.session_logs
            .iter()
            .any(|record| record.name == "gh-15-plan"),
        "{:?}",
        next.session_logs
    );
    (next, inbox)
}

/// The clean up of the planner's worktree that `force` asks.
fn plan_clean(force: bool) -> Work {
    Work::CleanUp {
        item: item_id(ITEM),
        name: plan(),
        id: None,
        base: clean_up::Base::PrHead(HEAD.to_owned()),
        force,
    }
}

/// What the clean up of worktree `name` came to, committed on `state`.
fn cleaned_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    name: WorkerName,
    outcome: Result<CleanUp, String>,
) -> HudState {
    apply_at(
        state,
        inbox,
        &result(
            START,
            WorkOutcome::CleanedUp {
                item: item_id(ITEM),
                name,
                outcome,
                refused: Vec::new(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap()
}

/// P1 Task 16 (spec §5.6, D7): the merge cleans up the Agent's worktree too, at once (the
/// Agent ended long before), against the merged PR's head; the Item's step ends when both
/// clean ups ended; an Agent's card is its own, and its Remove removes the Agent's worktree.
#[test]
fn an_agents_worktree_is_cleaned_up_after_the_merge() {
    let (state, inbox) = planned_in_review();

    let patch = apply_at(&state, &inbox, &merged_of(31)).unwrap();

    assert_eq!(
        stop_of(&patch),
        (JOB, Some(&clean(false))),
        "{:?}",
        patch.work
    );
    assert!(patch.work.contains(&plan_clean(false)), "{:?}", patch.work);
    let merged = patch.state.unwrap();
    assert_eq!(merged.items[&item_id(ITEM)].step, Some(FlowStep::CleanUp));

    // The Worker's clean up landed: the step waits for the Agent's.
    let worker_done = cleaned_of(&merged, &inbox, name(), Ok(CleanUp::Removed));
    assert_eq!(
        worker_done.items[&item_id(ITEM)].step,
        Some(FlowStep::CleanUp)
    );
    let both = cleaned_of(&worker_done, &inbox, plan(), Ok(CleanUp::Removed));
    assert!(lines(&both).contains(&"cleaned up gh-15-plan".to_owned()));
    assert_eq!(both.items[&item_id(ITEM)].step, None);

    // The Agent's worktree holds work that is not pushed: its own card, its own Remove.
    let asking = cleaned_of(
        &worker_done,
        &inbox,
        plan(),
        Ok(CleanUp::NotPushed {
            files: vec!["?? plan.md".to_owned()],
            commits: 0,
            numstat: None,
            worktree: "/code/demo/.claude/worktrees/gh-15-plan".to_owned(),
        }),
    );
    let card = qid("clean-up-acme-demo-15");
    let Question::Choice {
        clean_up: Some(facts),
        ..
    } = &asking.questions[&card]
    else {
        panic!("{:?}", asking.questions);
    };
    assert_eq!(facts.worker, "gh-15-plan");
    let (doc_id, doc) = answer_to(&asking, &card, "Remove");
    assert_eq!(
        taken_patch(&asking, &inbox, &doc_id, &doc).work,
        vec![plan_clean(true)]
    );
    let (doc_id, doc) = answer_to(&asking, &card, "Keep");
    let kept = taken_patch(&asking, &inbox, &doc_id, &doc).state.unwrap();
    assert!(lines(&kept).contains(&"kept the worktree of gh-15-plan".to_owned()));
    assert_eq!(kept.items[&item_id(ITEM)].step, None);

    // Under the guard: a "would" line for each.
    let mut done = state.clone();
    done.items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Done;
    let held = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&done, &inbox, &merged_of(31), ctx)
    })
    .unwrap();
    assert!(clean_ups(&held).is_empty(), "{:?}", held.work);
    let held = held.state.unwrap();
    assert!(lines(&held).contains(&"would clean up gh-15".to_owned()));
    assert!(lines(&held).contains(&"would clean up gh-15-plan".to_owned()));
}

/// P1 Task 16 (D7): a `retry` sends a failed clean up again, its Worker stopped first (it may
/// not have stopped); an Agent's at once; under the guard a "would" line; a clean up that
/// landed is nothing to retry.
#[test]
fn retry_sends_a_failed_clean_up_again() {
    let (state, inbox) = planned_in_review();
    let merged = apply_at(&state, &inbox, &merged_of(31))
        .unwrap()
        .state
        .unwrap();
    let failed = cleaned_of(
        &merged,
        &inbox,
        name(),
        Err("WSL Ubuntu is down".to_owned()),
    );
    let failed = cleaned_of(
        &failed,
        &inbox,
        plan(),
        Err("WSL Ubuntu is down".to_owned()),
    );
    assert_eq!(failed.items[&item_id(ITEM)].step, None);
    let (doc_id, doc) = command("retry", Some(ITEM));

    let patch = taken_patch(&failed, &inbox, &doc_id, &doc);

    assert_eq!(
        stop_of(&patch),
        (JOB, Some(&clean(false))),
        "{:?}",
        patch.work
    );
    assert!(patch.work.contains(&plan_clean(false)), "{:?}", patch.work);
    assert_eq!(patch.work.len(), 2, "{:?}", patch.work);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].step,
        Some(FlowStep::CleanUp)
    );

    // Under the guard: its "would" lines, nothing sent.
    let held = taken_guarded(&failed, &inbox, &doc_id, &doc);
    assert!(clean_ups(&held).is_empty(), "{:?}", held.work);
    let held = held.state.unwrap();
    assert!(lines(&held).contains(&"would clean up gh-15".to_owned()));
    assert!(lines(&held).contains(&"would clean up gh-15-plan".to_owned()));

    // The guard off again (fix round 1, Important 2): the held retry blocks nothing, and its
    // step is not left behind.
    assert_eq!(held.items[&item_id(ITEM)].step, None);
    let freed = taken_patch(&held, &inbox, &doc_id, &doc);
    assert_eq!(clean_ups(&freed).len(), 2, "{:?}", freed.work);

    // A second retry while it runs (minor 4): noted, nothing sent twice.
    let running = taken_patch(&failed, &inbox, &doc_id, &doc).state.unwrap();
    let twice = taken_patch(&running, &inbox, &doc_id, &doc);
    assert!(twice.work.is_empty(), "{:?}", twice.work);
    assert_eq!(
        note_of_any(&twice.inbox[&doc_id]),
        Some(crate::domain::commands::CLEAN_UP_RUNS)
    );
    // It fails the same way again: its line again, and the step ends.
    let again_failed = cleaned_of(
        &running,
        &inbox,
        plan(),
        Err("WSL Ubuntu is down".to_owned()),
    );
    let said = "could not clean up gh-15-plan: WSL Ubuntu is down";
    assert_eq!(lines_of(&again_failed, ITEM, said), 2);

    // Only what failed: the Worker's clean up that landed is not sent again.
    let one = cleaned_of(&failed, &inbox, name(), Ok(CleanUp::Removed));
    let again = taken_patch(&one, &inbox, &doc_id, &doc);
    assert_eq!(again.work, vec![plan_clean(false)]);

    // Nothing failed: the retry is noted as before.
    let all = cleaned_of(&one, &inbox, plan(), Ok(CleanUp::Removed));
    let noted = taken_patch(&all, &inbox, &doc_id, &doc);
    assert!(clean_ups(&noted).is_empty(), "{:?}", noted.work);
}

/// Fix round 1, Important 3: a `retry` in a later Run of the one worktree whose clean up
/// failed ends the step once it lands, though the other worktree was cleaned up in the Run
/// before.
#[test]
fn a_retry_in_a_later_run_ends_the_step() {
    let (state, inbox) = planned_in_review();
    let merged = apply_at(&state, &inbox, &merged_of(31))
        .unwrap()
        .state
        .unwrap();
    let worker_done = cleaned_of(&merged, &inbox, name(), Ok(CleanUp::Removed));
    let mut later = cleaned_of(&worker_done, &inbox, plan(), Err("down".to_owned()));
    let last = *later.items[&item_id(ITEM)]
        .history
        .keys()
        .next_back()
        .unwrap();
    later.workspace.last_mut().unwrap().began_at = last + 1;
    let (doc_id, doc) = command("retry", Some(ITEM));

    let retried = taken_patch(&later, &inbox, &doc_id, &doc);

    assert_eq!(retried.work, vec![plan_clean(false)]);
    let retrying = retried.state.unwrap();
    assert!(
        lines(&retrying).contains(&"retried from the HUD: clean up gh-15-plan again".to_owned())
    );
    let done = cleaned_of(&retrying, &inbox, plan(), Ok(CleanUp::Removed));
    assert_eq!(done.items[&item_id(ITEM)].step, None);
}

/// Spec §5.6 and fact F13: the session logs `claude rm` keeps are purged
/// [`log_purge::LOG_DAYS`] after the clean up, at a Board commit.
mod purge {
    use super::*;
    use crate::domain::log_purge;

    const SESSION: &str = "session-acme-demo-15";

    /// [`NOW`] plus `days`.
    fn days_on(days: i64) -> Timestamp {
        Timestamp::from_epoch_millis(now().epoch_millis() + days * 24 * 60 * 60 * 1000)
    }

    /// The purge of gh-15's logs.
    fn purge() -> Work {
        Work::PurgeLog {
            item: item_id(ITEM),
            host: Some(crate::domain::HostName::new("local").unwrap()),
            repo: RepoName::new("acme/demo").unwrap(),
            name: name(),
            session_ids: vec![SESSION.to_owned()],
        }
    }

    fn purges(patch: &Patch) -> Vec<&Work> {
        patch
            .work
            .iter()
            .filter(|work| matches!(work, Work::PurgeLog { .. }))
            .collect()
    }

    /// [`merged`] and cleaned up at [`NOW`].
    fn cleaned_up() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let (state, inbox) = merged();
        let next = cleaned(&state, &inbox, Ok(CleanUp::Removed))
            .unwrap()
            .state
            .unwrap();
        (next, inbox)
    }

    /// The resumed Board commit of `state` (after a restart) at `when`, the guard `guarded`.
    fn board_at(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        when: &Timestamp,
        guarded: bool,
    ) -> Patch {
        let mut done_row = row("acme/demo", 15);
        done_row.class = Class::Done;
        let board = resumed(
            vec![done_row, row("acme/demo", 16)],
            &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
        );
        crate::domain::rules::in_context_guarded(when, &[], guarded, |ctx| {
            apply(&reloaded(state), inbox, &board, ctx)
        })
        .unwrap()
    }

    /// The Board commit of a new Run begun on `state` at `when` (the live one stopped first),
    /// whose board no longer names the merged #15.
    fn new_run_at(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        when: &Timestamp,
    ) -> Patch {
        let take_on = |state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, doc_id, doc| {
            in_context(when, &[], |ctx| {
                take(state, inbox, &id(doc_id), &doc, ctx, BoardCommit::Landed)
            })
            .unwrap()
        };
        let (stopped, mut inbox_after) = (close_batch(state), inbox.clone());
        let doc_id = "1795000000000-start-b2";
        let Taking::Begins { patch, .. } = take_on(&stopped, &inbox_after, doc_id, epic()) else {
            panic!("a start begins a Run");
        };
        let booting = patch.state.unwrap();
        inbox_after.extend(patch.inbox);
        in_context(when, &[], |ctx| {
            apply(
                &reloaded(&booting),
                &inbox_after,
                &result(doc_id, board(vec![row("acme/demo", 16)])),
                ctx,
            )
        })
        .unwrap()
    }

    /// Bounded resources, Task 4: the Board commit trims an ended Item whose clean up landed to its
    /// newest 500 lines, and leaves the Item whose clean up has not landed whole.
    #[test]
    fn a_board_commit_trims_an_ended_items_history_once_cleaned_up() {
        let padded = |state: &HudState| {
            let mut state = state.clone();
            let item = state.items.get_mut(&item_id(ITEM)).unwrap();
            for at in 1..=600_u64 {
                item.history.insert(at, format!("old line {at}"));
            }
            state
        };
        let history_of = |patch: &Patch, before: &HudState| {
            patch.state.as_ref().unwrap_or(before).items[&item_id(ITEM)]
                .history
                .clone()
        };

        let (cleaned, inbox) = cleaned_up();
        let before = padded(&cleaned);
        let trimmed = history_of(&board_at(&before, &inbox, &days_on(1), false), &before);
        assert_eq!(trimmed.len(), 500);
        // The Item's own lines are all newer than the 600 padded ones: every one stays, with
        // the newest of the padding, and the oldest padding goes.
        let own = cleaned.items[&item_id(ITEM)].history.len();
        assert_eq!(trimmed.keys().next(), Some(&(601 - (500 - own) as u64)));
        assert!(!trimmed.contains_key(&1), "the oldest line went");
        assert!(
            trimmed.values().any(|line| line.starts_with("cleaned up ")),
            "the newest lines stay: {trimmed:?}"
        );

        let (open, inbox) = merged();
        let before = padded(&open);
        let kept = history_of(&board_at(&before, &inbox, &days_on(1), false), &before);
        assert!(
            kept.len() > 600,
            "a clean up not landed keeps it whole: {}",
            kept.len()
        );
    }

    /// Bounded resources, Task 5: a Board commit names a done batch whose Items ended and were
    /// cleaned up for the archive 30 days after its newest line, judged on the whole state (the
    /// new batch's view holds none of it), and no sooner; a kept worktree keeps it.
    #[test]
    fn a_board_commit_names_a_done_batch_for_the_archive_after_thirty_days() {
        let (mut done, inbox) = cleaned_up();
        done.workspace.last_mut().unwrap().state = BatchState::Done;
        let due = |state: &HudState, days: i64| new_run_at(state, &inbox, &days_on(days)).archive;

        assert!(due(&done, 29).is_empty(), "29 days on");
        let late = due(&done, 31);
        assert_eq!(
            late.batches,
            vec![done.workspace.last().unwrap().id.clone()]
        );
        assert!(late.items.is_empty(), "its Item goes with the batch");

        let mut kept = done.clone();
        kept.session_logs[0].cleaned_at = None;
        kept.session_logs[0].kept_at = Some(1);
        assert!(due(&kept, 31).is_empty(), "a kept worktree stays");
    }

    #[test]
    fn a_log_is_purged_14_days_after_the_clean_up() {
        let (state, inbox) = cleaned_up();

        // 13 days on: kept.
        let early = board_at(&state, &inbox, &days_on(13), false);
        assert!(purges(&early).is_empty(), "{:?}", early.work);

        // 14 days on (and a minute: the line's key is a few ms past `NOW`), a second batch
        // whose board does not name the merged Item: purged. The Item stays in its closed
        // batch (Task 3: a new batch replaces none).
        let days = i64::try_from(log_purge::LOG_DAYS).unwrap();
        let fourteen = Timestamp::from_epoch_millis(days_on(days).epoch_millis() + 60_000);
        let late = new_run_at(&state, &inbox, &fourteen);
        assert_eq!(purges(&late), vec![&purge()], "{:?}", late.work);
        let kept = late.state.unwrap().items[&item_id(ITEM)].batch.clone();
        assert_eq!(kept, state.items[&item_id(ITEM)].batch);

        // After a restart, the resumed Run's Board commit checks it too.
        let resumed = board_at(&state, &inbox, &days_on(15), false);
        assert_eq!(purges(&resumed), vec![&purge()], "{:?}", resumed.work);
    }

    /// Ruling R41: an Agent's logs are purged 14 days after its own worktree's clean up (its
    /// `cleaned up gh-15-plan` line), never on the Item's Worker's.
    #[test]
    fn an_agents_log_is_purged_14_days_after_its_own_clean_up() {
        let plan = WorkerName::new("gh-15-plan").unwrap();
        let (mut state, inbox) = merged();
        state.session_logs.push(log_purge::SessionLogs {
            item: item_id(ITEM),
            host: Some(crate::domain::HostName::new("local").unwrap()),
            repo: RepoName::new("acme/demo").unwrap(),
            name: plan.to_string(),
            sessions: vec!["plan-session-15".to_owned()],
            ids: Vec::new(),
            cleaned_at: None,
            made_at: None,
            kept_at: None,
            branch: None,
            stages: Vec::new(),
        });
        // The Item's Worker's clean up: the Agent's record has no clock yet.
        let worker_cleaned = cleaned(&state, &inbox, Ok(CleanUp::Removed))
            .unwrap()
            .state
            .unwrap();
        let only_the_worker = board_at(&worker_cleaned, &inbox, &days_on(15), false);
        assert_eq!(purges(&only_the_worker), vec![&purge()]);

        // The Agent's own clean up (Task 16 sends it), then 14 days.
        let agent_cleaned = apply_at(
            &worker_cleaned,
            &inbox,
            &result(
                START,
                WorkOutcome::CleanedUp {
                    item: item_id(ITEM),
                    name: plan.clone(),
                    outcome: Ok(CleanUp::Removed),
                    refused: Vec::new(),
                },
            ),
        )
        .unwrap()
        .state
        .unwrap();
        let late = board_at(&agent_cleaned, &inbox, &days_on(15), false);

        let agent = Work::PurgeLog {
            item: item_id(ITEM),
            host: Some(crate::domain::HostName::new("local").unwrap()),
            repo: RepoName::new("acme/demo").unwrap(),
            name: plan,
            session_ids: vec!["plan-session-15".to_owned()],
        };
        assert_eq!(purges(&late), vec![&purge(), &agent], "{:?}", late.work);
    }

    /// Ruling R41 end to end in the rules (P1 Task 16): the merge sends the planner Agent's
    /// clean up, its `cleaned up gh-15-plan` line starts its record's clock, and 14 days on
    /// the Agent's session logs are purged.
    #[test]
    fn an_agents_session_log_is_purged_14_days_after_its_worktrees_clean_up() {
        let (state, inbox) = planned_in_review();
        let merge = apply_at(&state, &inbox, &merged_of(31)).unwrap();
        let sent = clean_ups(&merge)
            .into_iter()
            .find_map(|work| match work {
                Work::CleanUp { name, .. } if *name == plan() => Some(name.clone()),
                _ => None,
            })
            .expect("the merge cleans up the Agent's worktree");
        let merged = merge.state.unwrap();
        let worker_done = cleaned_of(&merged, &inbox, name(), Ok(CleanUp::Removed));
        let agent_done = cleaned_of(&worker_done, &inbox, sent, Ok(CleanUp::Removed));

        let agent = Work::PurgeLog {
            item: item_id(ITEM),
            host: Some(crate::domain::HostName::new("local").unwrap()),
            repo: RepoName::new("acme/demo").unwrap(),
            name: plan(),
            session_ids: vec!["plan-session-15".to_owned()],
        };
        let early = board_at(&agent_done, &inbox, &days_on(13), false);
        assert!(purges(&early).is_empty(), "{:?}", early.work);
        let late = board_at(&agent_done, &inbox, &days_on(15), false);
        assert_eq!(purges(&late), vec![&purge(), &agent], "{:?}", late.work);
    }

    #[test]
    fn a_kept_worktree_purges_nothing() {
        let (state, inbox, card) = asked();
        let (doc_id, doc) = answer_to(&state, &card, "Keep");
        let kept = taken_patch(&state, &inbox, &doc_id, &doc).state.unwrap();

        let late = board_at(&kept, &inbox, &days_on(30), false);

        assert!(purges(&late).is_empty(), "{:?}", late.work);
    }

    #[test]
    fn under_the_guard_it_is_a_would_line() {
        let (state, inbox) = cleaned_up();

        let held = board_at(&state, &inbox, &days_on(15), true);
        assert!(purges(&held).is_empty(), "{:?}", held.work);
        let next = held.state.unwrap();
        let would = "would purge the session logs of gh-15";
        assert_eq!(lines_of(&next, ITEM, would), 1);

        // Held again: one line.
        let again = board_at(&next, &inbox, &days_on(16), true);
        assert_eq!(lines_of(&again.state.unwrap(), ITEM, would), 1);

        // The same Run without the guard sends what it held.
        let free = board_at(&next, &inbox, &days_on(16), false);
        assert_eq!(purges(&free), vec![&purge()], "{:?}", free.work);
    }

    #[test]
    fn a_purge_writes_its_line_and_is_not_sent_again() {
        let (state, inbox) = cleaned_up();
        let purged = |state: &HudState, outcome: Result<u32, String>| {
            in_context(&days_on(15), &[], |ctx| {
                apply(
                    state,
                    &inbox,
                    &result(
                        START,
                        WorkOutcome::LogPurged {
                            item: item_id(ITEM),
                            name: name(),
                            outcome,
                        },
                    ),
                    ctx,
                )
            })
            .unwrap()
            .state
            .unwrap()
        };

        // Failed: one line, sent again at the next Board commit.
        let failed = purged(&state, Err("WSL Ubuntu is down".to_owned()));
        let said = "could not purge the session logs of gh-15: WSL Ubuntu is down";
        assert_eq!(lines_of(&failed, ITEM, said), 1);
        let again = board_at(&failed, &inbox, &days_on(16), false);
        assert_eq!(purges(&again), vec![&purge()], "{:?}", again.work);

        // None of the sessions' logs was there: said so, and never sent again.
        let none = purged(&failed, Ok(0));
        assert_eq!(lines_of(&none, ITEM, "found no session logs of gh-15"), 1);
        let after = board_at(&none, &inbox, &days_on(17), false);
        assert!(purges(&after).is_empty(), "{:?}", after.work);

        // Done: its line, and never sent again.
        let done = purged(&failed, Ok(1));
        assert_eq!(lines_of(&done, ITEM, "purged the session logs of gh-15"), 1);
        let after = board_at(&done, &inbox, &days_on(17), false);
        assert!(purges(&after).is_empty(), "{:?}", after.work);
    }
}

/// User-flow P2 Task 10 (the P1 acceptance's "resume copies pile up"): each job id the Item's
/// Worker and Agents got (a start, a resume copy, a relay copy) lands in the session logs'
/// record, and the clean up after the merge hands out every one of its worktree's ids, the
/// live Worker's too, so each is stopped and removed.
#[test]
fn every_copy_of_every_worker_is_stopped_then_removed() {
    let (state, inbox) = planned_in_review();
    // The Worker's start landed under JOB (the record notes it at that commit) ...
    let mut before = state.clone();
    before
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .id = None;
    let mut started = state;
    crate::domain::log_purge::noted(&before, &mut started, &at(NOW));
    for record in &mut started.session_logs {
        if record.name == "gh-15-plan" {
            record.ids = vec!["job-plan".to_owned()];
        }
    }
    // ... then a relay's copy under a new job id.
    let copied = apply_at(
        &started,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "job-copy".to_owned(),
                session_id: "session-copy".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let patch = apply_at(&copied, &inbox, &merged_of(31)).unwrap();

    let mut own = clean(false);
    if let Work::CleanUp { id, .. } = &mut own {
        *id = Some("job-copy".to_owned());
    }
    assert_eq!(
        stop_of(&patch),
        ("job-copy", Some(&own)),
        "{:?}",
        patch.work
    );
    assert!(patch.work.contains(&plan_clean(false)), "{:?}", patch.work);
    let merged = patch.state.unwrap();
    assert_eq!(
        clean_up::session_ids(&merged, &item_id(ITEM), &name(), Some("job-copy")),
        [JOB, "job-copy"]
    );
    assert_eq!(
        clean_up::session_ids(&merged, &item_id(ITEM), &plan(), None),
        ["job-plan"]
    );
}

/// User-flow P2 Task 10 (R46 parked in P1): a removed worktree takes its list of ignored files
/// with it, so the worktree a later start makes under the same name is never judged with the
/// old list; a worktree that is kept, or another worktree's clean up, keeps it.
#[test]
fn a_new_worktree_clears_the_ignored_list() {
    let (mut state, inbox) = merged();
    let list = clean_up::IgnoredAtChecks {
        worktree: "gh-15".to_owned(),
        agents: vec!["notes.local".to_owned()],
        engines: vec![".eslintcache".to_owned()],
        unsure: false,
    };
    state.items.get_mut(&item_id(ITEM)).unwrap().checked_ignored = Some(list.clone());

    let removed = cleaned(&state, &inbox, Ok(CleanUp::Removed))
        .unwrap()
        .state
        .unwrap();
    let kept = cleaned(&state, &inbox, Ok(not_pushed()))
        .unwrap()
        .state
        .unwrap();
    let other = cleaned_of(&state, &inbox, plan(), Ok(CleanUp::Removed));

    assert_eq!(removed.items[&item_id(ITEM)].checked_ignored, None);
    assert_eq!(
        kept.items[&item_id(ITEM)].checked_ignored,
        Some(list.clone())
    );
    assert_eq!(other.items[&item_id(ITEM)].checked_ignored, Some(list));
}

/// User-flow P2 Task 10: a session row that stayed is its line, written before the clean up's.
#[test]
fn a_row_that_stayed_is_its_line() {
    let (state, inbox) = merged();
    let line = clean_up::rm_refused(JOB, "kept it — the session may be restarting.");

    let next = apply_at(
        &state,
        &inbox,
        &result(
            START,
            WorkOutcome::CleanedUp {
                item: item_id(ITEM),
                name: name(),
                outcome: Ok(CleanUp::Removed),
                refused: vec![line.clone()],
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let lines = lines(&next);
    let at = |wanted: &str| lines.iter().position(|line| line == wanted).unwrap();
    let left = "could not clean up gh-15: the worktree is removed, but 1 thing it made stayed";
    assert!(at(&line) < at(left), "{lines:?}");
    assert!(!lines.contains(&"cleaned up gh-15".to_owned()), "{lines:?}");
}

/// Final review I7 (Ruling R24): a clean up that leaves something behind (a session row that
/// stayed, a stage folder that did not unstage) keeps its record open (`cleaned_at` none), so
/// the sweep lists it as a leftover and the purge never drops it; the clean up step still ends,
/// so no Item stays in it. A clean up that left nothing closes it, as before.
#[test]
fn a_clean_up_that_leaves_something_keeps_its_record_open() {
    let (state, inbox) = merged();
    let record = |state: &HudState| {
        state
            .session_logs
            .iter()
            .find(|record| record.name == "gh-15")
            .cloned()
            .unwrap()
    };
    assert_eq!(record(&state).cleaned_at, None);
    let with = |refused: Vec<String>| {
        apply_at(
            &state,
            &inbox,
            &result(
                START,
                WorkOutcome::CleanedUp {
                    item: item_id(ITEM),
                    name: name(),
                    outcome: Ok(CleanUp::Removed),
                    refused,
                },
            ),
        )
        .unwrap()
        .state
        .unwrap()
    };

    let stayed = with(vec![
        clean_up::rm_refused(JOB, "kept it — the session may be restarting."),
        clean_up::stage_stayed("plan-acme-demo-15", "the helper went"),
    ]);

    assert_eq!(record(&stayed).cleaned_at, None, "the record stays open");
    assert_eq!(stayed.items[&item_id(ITEM)].step, None, "the step ended");
    assert!(
        lines(&stayed).contains(
            &"could not clean up gh-15: the worktree is removed, but 2 things it made stayed"
                .to_owned()
        ),
        "{:?}",
        lines(&stayed)
    );
    let leftovers = clean_up::leftovers(&stayed);
    assert!(
        leftovers
            .iter()
            .any(|(item, name)| item.as_str() == ITEM && name.as_str() == "gh-15"),
        "{leftovers:?}"
    );
    let mut purged = stayed.clone();
    let late = at("2027-03-01T12:00:00.000Z");
    assert_eq!(
        crate::domain::log_purge::due(&mut purged, &late, false, None),
        Vec::<Work>::new()
    );
    assert_eq!(record(&purged).cleaned_at, None, "never purged");

    let clean = with(Vec::new());
    assert!(
        record(&clean).cleaned_at.is_some(),
        "nothing stayed: closed"
    );
}

/// The list of [`a_start_that_may_make_the_worktree_clears_the_ignored_list`].
fn gh_15_list(worktree: &str) -> clean_up::IgnoredAtChecks {
    clean_up::IgnoredAtChecks {
        worktree: worktree.to_owned(),
        agents: vec!["notes.local".to_owned()],
        engines: vec![".eslintcache".to_owned()],
        unsure: false,
    }
}

/// Review minor (R46): a worktree removed by hand, or whose git step failed after the discard,
/// may be made anew by the next start under the same name. The engine cannot tell a made
/// worktree from a reused one (`--worktree <name>` reuses an existing one, and the start reads
/// no folder), so a start that is no escalation drops the old list when it lands (every
/// ignored file then counts: a card more, never a file lost). An escalation (the route holds a
/// pending start) is a new session in the same worktree: it keeps the list. Another
/// worktree's list is not touched.
#[test]
fn a_start_that_may_make_the_worktree_clears_the_ignored_list() {
    let (mut first, inbox) = dispatched_state();
    first.items.get_mut(&item_id(ITEM)).unwrap().checked_ignored = Some(gh_15_list("gh-15"));
    let mut other = first.clone();
    other.items.get_mut(&item_id(ITEM)).unwrap().checked_ignored = Some(gh_15_list("gh-15-plan"));

    let landed = |state: &HudState| {
        apply_at(state, &inbox, &started(ITEM, false))
            .unwrap()
            .state
            .unwrap()
    };

    assert_eq!(landed(&first).items[&item_id(ITEM)].checked_ignored, None);
    assert_eq!(
        landed(&other).items[&item_id(ITEM)].checked_ignored,
        Some(gh_15_list("gh-15-plan"))
    );

    // An escalation after a `BLOCKED:` lands in the same worktree: the list stays.
    let (running, inbox) = running_on_the_cell("c1/medium");
    let blocked = polled(
        ended_row(),
        "The column cannot go in.\nBLOCKED: the migration conflicts",
        None,
    );
    let (failed, inbox) = through_the_no(&running, &inbox, &blocked);
    let mut escalating = failed.state.unwrap();
    let item = escalating.items.get_mut(&item_id(ITEM)).unwrap();
    assert!(
        item.route.as_ref().unwrap().pending().is_some(),
        "{:?}",
        item.route
    );
    item.checked_ignored = Some(gh_15_list("gh-15"));
    let escalated = apply_at(&escalating, &inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        escalated.items[&item_id(ITEM)].checked_ignored,
        Some(gh_15_list("gh-15"))
    );
}

/// P3 Task 6 (P2's gap "no clean up for a skipped Item"): a skip cleans up the Item's worktree as
/// a merge does, its live Worker stopped first; with no PR the worktree is judged against the
/// clone's own `HEAD`, so work that is not pushed asks Keep or Remove, and that card is taken.
#[test]
fn a_skipped_item_is_cleaned_up() {
    let (state, inbox) = running();
    let (doc_id, doc) = command("skip", Some(ITEM));
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let skipped = patch.state.clone().unwrap();
    let item = &skipped.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Skipped);
    assert_eq!(item.step, Some(FlowStep::CleanUp));
    let clean = Work::CleanUp {
        item: item_id(ITEM),
        name: name(),
        id: Some(JOB.to_owned()),
        base: clean_up::Base::CloneHead,
        force: false,
    };
    assert_eq!(
        patch.work,
        [Work::Stop {
            item: item_id(ITEM),
            id: JOB.to_owned(),
            then: Some(Box::new(clean)),
        }]
    );
    // Work that is not pushed asks Keep or Remove; the skipped Item takes the answer.
    let asked = cleaned(&skipped, &inbox, Ok(not_pushed())).unwrap();
    let card = asked.asked[0].clone();
    let asking = asked.state.unwrap();
    let (answer_id, answer) = answer_to(&asking, &card, "Keep");
    let kept = taken_patch(&asking, &inbox, &answer_id, &answer);
    assert!(matches!(
        &kept.inbox[&answer_id],
        InboxDoc::Answer {
            note: None,
            done_at: Some(_),
            ..
        }
    ));
    let kept = kept.state.unwrap();
    assert!(lines(&kept).contains(&clean_up::kept(&name())));
    assert_eq!(kept.items[&item_id(ITEM)].step, None, "the clean up ended");
}

/// A skipped Item's clean up that removed it all ends its step.
#[test]
fn a_skipped_items_clean_up_ends_its_step() {
    let (state, inbox) = running();
    let (doc_id, doc) = command("skip", Some(ITEM));
    let skipped = taken_patch(&state, &inbox, &doc_id, &doc).state.unwrap();
    let removed = cleaned(&skipped, &inbox, Ok(CleanUp::Removed))
        .unwrap()
        .state
        .unwrap();
    assert!(lines(&removed).contains(&clean_up::cleaned_up(&name())));
    assert_eq!(removed.items[&item_id(ITEM)].step, None);
}

/// Task 6 fix I2: a skip while a planner runs stops it, then cleans up the planner's worktree.
#[test]
fn a_skip_while_a_planner_runs_cleans_up_its_worktree() {
    let (mut state, inbox) = running();
    // The fixture's start named the Worker's worktree; a planner runs before any.
    state.session_logs.clear();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .role = Some(crate::domain::worker::Role::Plan);
    let (doc_id, doc) = command("skip", Some(ITEM));
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let [
        Work::Stop {
            then: Some(then), ..
        },
    ] = patch.work.as_slice()
    else {
        panic!("{:?}", patch.work);
    };
    assert!(
        matches!(then.as_ref(), Work::CleanUp { name, .. } if name.as_str() == "gh-15-plan"),
        "{then:?}"
    );
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].step,
        Some(FlowStep::CleanUp)
    );
}

/// Residual I6 (Ruling R23): the user's answer to the last rating Question of acme-demo-15
/// carries an attachment and, past the gate, starts the Item in the same commit. The start
/// stages that answer's attachment folder, so the record of gh-15 names it in that commit:
/// the record reads the answer as the commit leaves it (taken), as the start does.
#[test]
fn a_start_names_the_attachment_folder_of_the_answer_taken_in_its_commit() {
    let (mut state, mut inbox) = waiting();
    gate_passed(&mut state, &mut inbox);
    let first = state.questions[&qid("acme-demo-15-1")].clone();
    inbox.insert(
        id("1793534400005-answer-a"),
        taken_answer("acme-demo-15-1", &first, "Name"),
    );
    let last = &state.questions[&qid("acme-demo-15-2")];
    let doc_id = id("1793534400006-answer-b");
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": "acme-demo-15-2", "questionAskedAt": last.asked_at(),
        "answer": "Cards", "attachments": [{"id": "a1b2", "name": "log.txt",
            "contentType": "text/plain", "sizeBytes": 12}],
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::Dispatch { item, kind: StartKind::First, .. } if item.as_str() == ITEM)),
        "{:?}",
        patch.work
    );
    let after = patch.state.unwrap();
    let record = after
        .session_logs
        .iter()
        .find(|record| record.name == "gh-15")
        .unwrap();
    assert_eq!(record.stages, vec![doc_id.as_str()]);
}
