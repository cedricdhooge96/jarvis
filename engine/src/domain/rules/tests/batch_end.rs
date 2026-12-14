//! User-flow P3 Task 6 (spec §5.6 "A batch is done", Review Focus 4): a hand-picked list and an
//! epic end by themselves once every Item is merged, skipped or left blocked, with nothing of
//! them in flight; a growing source says "all done for now"; a done batch's close keeps its
//! Items in it, out of the hive.

use super::*;

use crate::domain::batch_report::{self, ReportOutcome};
use crate::domain::flow_step::FlowStep;
use crate::domain::item::Pr;

use super::plan_review;

/// The id of the `newBatch` doc of the tests' batch: it makes `b1`.
const BATCH_DOC: &str = "1793534400000-start-a1";

/// A batch of `source` begun and its board of `rows` committed, and its inbox.
fn boarded(source: &Value, rows: Vec<Row>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let Some(Taking::Begins { patch, .. }) =
        take_at(&HudState::default(), &id(BATCH_DOC), &start_doc(source))
    else {
        panic!("a good start begins a batch");
    };
    let mut begun = patch.state.unwrap();
    crate::domain::setup_card::examples::confirm_all(&mut begun);
    let inbox = patch.inbox;
    let read = apply_at(&begun, &inbox, &result(START, board(rows))).unwrap();
    (opened(read.state.unwrap()), inbox)
}

/// `state` with its batch past its start card: open, its Board commit landed.
fn opened(mut state: HudState) -> HudState {
    let batch = state.workspace.batches.get_mut(&first_batch()).unwrap();
    batch.state = BatchState::Open;
    batch.boarded = true;
    state
}

/// A hand-picked list of #1 and #2.
fn list() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    boarded(
        &json!({"type": "list", "refs": ["acme/demo#1", "acme/demo#2"]}),
        vec![row("acme/demo", 1), row("acme/demo", 2)],
    )
}

/// `state` with Item `item` merged: `done` on its PR, no Worker.
fn merge(state: &mut HudState, item: &str) {
    let it = state.items.get_mut(&item_id(item)).unwrap();
    let n = it.n.int().unwrap();
    it.class = Class::Done;
    it.worker = None;
    it.pr = Some(Pr::opened(n + 100));
    it.next = Some(String::new());
}

/// `state` with Item `item` blocked, its Worker ended.
fn block(state: &mut HudState, item: &str) {
    let it = state.items.get_mut(&item_id(item)).unwrap();
    it.class = Class::Blocked;
    it.worker = None;
    it.next = Some("the migration conflicts with #29".to_owned());
    it.add_line(&at("2026-11-01T11:00:00.000Z"), "Worker blocked".to_owned());
}

/// What any commit on `state` makes of it (a `settings` doc, which changes nothing itself): the
/// end pass runs on every commit.
fn any_commit(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "settings", "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    taken_patch(state, inbox, &id("1793534400900-settings-a"), &doc)
}

/// The state `patch` leaves on `state`.
fn after(state: &HudState, patch: &Patch) -> HudState {
    patch.state.clone().unwrap_or_else(|| state.clone())
}

fn batch_of(state: &HudState) -> &crate::domain::Batch {
    &state.workspace.batches[&first_batch()]
}

/// Issue #96: the report shows each Item's tokens and its steps', and the batch's total.
#[test]
fn the_report_shows_the_tokens_per_item_and_per_step() {
    use crate::domain::flow_step::BuiltInStep;
    use crate::domain::token_use::StepTokens;
    let (mut state, inbox) = list();
    merge(&mut state, "acme-demo-1");
    merge(&mut state, "acme-demo-2");
    let tokens = &mut state.items.get_mut(&item_id("acme-demo-1")).unwrap().tokens;
    tokens.steps.insert(BuiltInStep::Implement, 900);
    tokens.steps.insert(BuiltInStep::Plan, 100);
    let done = after(&state, &any_commit(&state, &inbox));
    let report = &batch_report::reports(&done, &inbox)[&first_batch()];
    assert_eq!(report.tokens, 1000);
    let row = |id: &str| {
        report
            .items
            .iter()
            .find(|row| row.item == item_id(id))
            .unwrap()
    };
    assert_eq!(row("acme-demo-1").tokens, 1000);
    assert_eq!(
        row("acme-demo-1").steps,
        [
            StepTokens {
                step: BuiltInStep::Plan,
                tokens: 100
            },
            StepTokens {
                step: BuiltInStep::Implement,
                tokens: 900
            },
        ]
    );
    assert_eq!(
        (row("acme-demo-2").tokens, row("acme-demo-2").steps.len()),
        (0, 0)
    );
}

#[test]
fn a_hand_picked_batch_ends_when_every_item_is_merged() {
    let (mut state, inbox) = list();
    assert_eq!(batch_of(&state).state, BatchState::Open);
    merge(&mut state, "acme-demo-1");
    let one = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&one).state, BatchState::Open, "#2 has not ended");
    merge(&mut state, "acme-demo-2");
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);
    assert_eq!(batch_of(&done).done_at, Some(now()));
    let reports = batch_report::reports(&done, &inbox);
    let report = &reports[&first_batch()];
    assert_eq!((report.merged, report.skipped, report.blocked), (2, 0, 0));
    let pr = report.items[0].pr.as_ref().unwrap();
    assert_eq!(
        (pr.number, pr.url.as_str()),
        (101, "https://github.com/acme/demo/pull/101")
    );
}

#[test]
fn an_epic_ends_when_its_sub_issues_are_done() {
    let (state, inbox) = on_board(vec![
        row("acme/demo", 100),
        row("acme/demo", 101),
        row("acme/demo", 102),
    ]);
    let mut state = opened(state);
    merge(&mut state, "acme-demo-101");
    merge(&mut state, "acme-demo-102");
    // The epic's own Item stays until the app closes it (its umbrella close).
    state
        .items
        .get_mut(&item_id("acme-demo-100"))
        .unwrap()
        .class = Class::Umbrella;
    let open = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&open).state, BatchState::Open);
    merge(&mut state, "acme-demo-100");
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);
}

#[test]
fn an_iteration_batch_says_all_done_for_now() {
    let (mut state, inbox) = boarded(
        &json!({"type": "iteration", "project": "acme/7"}),
        vec![row("acme/demo", 1), row("acme/demo", 2)],
    );
    merge(&mut state, "acme-demo-1");
    merge(&mut state, "acme-demo-2");
    let next = after(&state, &any_commit(&state, &inbox));
    let batch = batch_of(&next);
    assert_eq!(
        batch.state,
        BatchState::Open,
        "a growing source never ends by itself"
    );
    let counts = batch_report::counts(&next, &inbox, &first_batch());
    assert_eq!((counts.items, counts.ended, counts.left_blocked), (2, 2, 0));
    assert!(batch_report::all_done_for_now(batch, counts, None));
    assert!(batch_report::reports(&next, &inbox).contains_key(&first_batch()));
}

#[test]
fn a_running_item_keeps_the_batch_open() {
    let (mut state, inbox) = list();
    merge(&mut state, "acme-demo-1");
    merge(&mut state, "acme-demo-2");
    // #2 merged, and its clean up runs: work in flight.
    state.items.get_mut(&item_id("acme-demo-2")).unwrap().step = Some(FlowStep::CleanUp);
    let cleaning = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&cleaning).state, BatchState::Open);
    // A live Worker of an Item that is done (a cherry-pick's) keeps it open too.
    let it = state.items.get_mut(&item_id("acme-demo-2")).unwrap();
    it.step = None;
    it.worker = Some(serde_json::from_value(json!({"state": "working"})).unwrap());
    let running = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&running).state, BatchState::Open);
    assert!(!batch_report::reports(&running, &inbox).contains_key(&first_batch()));
}

#[test]
fn leave_it_blocked_counts_as_done() {
    let (asking, inbox, card) = one_blocked();
    assert_eq!(
        batch_of(&asking).state,
        BatchState::Open,
        "a blocked Item has not ended"
    );
    let Question::Choice { options, .. } = &asking.questions[&card] else {
        panic!("the end card is a choice");
    };
    assert_eq!(options, &["Leave it blocked", "Retry"]);
    // Asked once: the next commit asks it no more.
    assert_eq!(any_commit(&asking, &inbox).asked, Vec::<QuestionId>::new());
    let (doc_id, doc) = answer_to(&asking, &card, "Leave it blocked");
    let patch = taken_patch(&asking, &inbox, &doc_id, &doc);
    let done = after(&asking, &patch);
    assert_eq!(batch_of(&done).state, BatchState::Done);
    assert!(done.items[&item_id("acme-demo-15")].left_blocked);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let report = &batch_report::reports(&done, &inbox)[&first_batch()];
    assert_eq!((report.merged, report.blocked), (1, 1));
    let blocked = report
        .items
        .iter()
        .find(|row| row.outcome == ReportOutcome::Blocked)
        .unwrap();
    assert_eq!(
        blocked.reason.as_deref(),
        Some("the migration conflicts with #29")
    );
    let counts = batch_report::counts(&done, &inbox, &first_batch());
    assert_eq!((counts.ended, counts.left_blocked), (2, 1));
}

/// Before its first Start the start card decides the batch's Items: no end card.
#[test]
fn no_end_card_before_the_first_start() {
    let (mut state, inbox) = list();
    merge(&mut state, "acme-demo-1");
    block(&mut state, "acme-demo-2");
    assert_eq!(any_commit(&state, &inbox).asked, Vec::<QuestionId>::new());
}

/// The report's Retry: an Item a done batch left blocked goes on as loose work.
#[test]
fn the_reports_retry_frees_a_left_blocked_item() {
    let (mut state, inbox) = list();
    merge(&mut state, "acme-demo-1");
    block(&mut state, "acme-demo-2");
    let it = state.items.get_mut(&item_id("acme-demo-2")).unwrap();
    it.left_blocked = true;
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);
    let (doc_id, doc) = command("retry", Some("acme-demo-2"));
    let patch = taken_patch(&done, &inbox, &doc_id, &doc);
    let next = after(&done, &patch);
    let freed = &next.items[&item_id("acme-demo-2")];
    assert_eq!(freed.batch, None);
    assert!(!freed.left_blocked);
    assert!(
        freed
            .history
            .values()
            .any(|line| line == "left 2 issues: retried")
    );
    assert_eq!(batch_of(&next).state, BatchState::Done);
}

#[test]
fn close_drops_the_items_from_the_hive() {
    let (mut state, inbox) = list();
    merge(&mut state, "acme-demo-1");
    merge(&mut state, "acme-demo-2");
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let patch = taken_patch(&done, &inbox, &id("1793534400950-batch-settings-a"), &close);
    let closed = after(&done, &patch);
    assert_eq!(batch_of(&closed).state, BatchState::Closed);
    // Its Items stay in it (kept in the store), and no report is derived any more.
    assert!(
        closed
            .items
            .values()
            .all(|item| item.batch == Some(first_batch()))
    );
    assert_eq!(batch_report::reports(&closed, &inbox).len(), 0);
    let taken = &patch.inbox[&id("1793534400950-batch-settings-a")];
    assert_eq!(taken.done_at(), Some(&now()));
    assert!(matches!(taken, InboxDoc::BatchSettings { note: None, .. }));
}

/// [`past_gate`]'s epic with #16 merged and #15 blocked, its Worker gone: the end card asks #15.
fn one_blocked() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, inbox) = past_gate();
    merge(&mut state, "acme-demo-16");
    block(&mut state, "acme-demo-15");
    let asked = any_commit(&state, &inbox);
    let card = qid("end-acme-demo-15-1");
    assert_eq!(asked.asked, vec![card.clone()]);
    (after(&state, &asked), inbox, card)
}

/// The end card's Retry is the Item's `retry`: a rated Item with no Worker starts again, and the
/// answer is taken with no note.
#[test]
fn the_end_cards_retry_starts_the_item_again() {
    let (state, inbox, card) = one_blocked();
    let (doc_id, doc) = answer_to(&state, &card, "Retry");
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    assert!(
        matches!(
            &patch.inbox[&doc_id],
            InboxDoc::Answer {
                note: None,
                done_at: Some(_),
                ..
            }
        ),
        "{:?}",
        patch.inbox[&doc_id]
    );
    assert_eq!(dispatches(&patch), ["acme-demo-15"]);
    assert_eq!(batch_of(&after(&state, &patch)).state, BatchState::Open);
}

/// The report's Retry: the Item a done batch left blocked starts again as loose work.
#[test]
fn the_reports_retry_starts_the_item_as_loose_work() {
    let (state, inbox, card) = one_blocked();
    let (doc_id, doc) = answer_to(&state, &card, "Leave it blocked");
    let done = after(&state, &taken_patch(&state, &inbox, &doc_id, &doc));
    assert_eq!(batch_of(&done).state, BatchState::Done);
    let (retry_id, retry) = command("retry", Some("acme-demo-15"));
    let patch = taken_patch(&done, &inbox, &retry_id, &retry);
    assert_eq!(note_of(&patch.inbox[&retry_id]), None);
    assert_eq!(dispatches(&patch), ["acme-demo-15"]);
    assert_eq!(
        after(&done, &patch).items[&item_id("acme-demo-15")].batch,
        None
    );
}

/// An open end card whose Item moved on (its Worker runs again) goes, and the batch waits.
#[test]
fn an_end_card_goes_when_its_item_moves_on() {
    let (mut state, inbox, card) = one_blocked();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Todo;
    it.worker = Some(serde_json::from_value(json!({"state": "working"})).unwrap());
    let next = after(&state, &any_commit(&state, &inbox));
    assert!(!next.questions.contains_key(&card));
    assert_eq!(batch_of(&next).state, BatchState::Open);
}

/// A batch whose Items had all ended at its board read asks no start card and ends while booting.
#[test]
fn a_booting_batch_whose_items_all_ended_is_done() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 101), row("acme/demo", 102)]);
    assert_eq!(batch_of(&state).state, BatchState::Booting);
    state
        .workspace
        .batches
        .get_mut(&first_batch())
        .unwrap()
        .boarded = true;
    merge(&mut state, "acme-demo-101");
    merge(&mut state, "acme-demo-102");
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);
}

/// Final review M5: a list with no Item of its own (each ref in another batch, or none read)
/// and an epic with no sub-issue end by themselves at once, `done` with an empty report:
/// nothing to do, never open with no card.
#[test]
fn a_list_or_an_epic_with_no_item_of_its_own_is_done() {
    let (state, inbox) = boarded(&json!({"type": "list", "refs": ["acme/demo#1"]}), vec![]);
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);
    let reports = batch_report::reports(&done, &inbox);
    assert_eq!(reports[&first_batch()].items, Vec::new());

    let (state, inbox) = on_board(vec![row("acme/demo", 100)]);
    let state = opened(state);
    let done = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&done).state, BatchState::Done);

    // A source whose read failed is not empty: it reads again, open.
    let (mut state, inbox) = boarded(&json!({"type": "list", "refs": ["acme/demo#1"]}), vec![]);
    state
        .workspace
        .batches
        .get_mut(&first_batch())
        .unwrap()
        .board_error = Some("GitHub refused the read".to_owned());
    let open = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&open).state, BatchState::Open);
}

// Fix round 1 (Rulings R40 to R42).

/// An epic board past its start card: the epic's own Item #100 (`umbrella`) and #101, #102.
fn epic_past_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = on_board(vec![
        row("acme/demo", 100),
        row("acme/demo", 101),
        row("acme/demo", 102),
    ]);
    let mut state = opened(state);
    gate_passed(&mut state, &mut inbox);
    state
        .items
        .get_mut(&item_id("acme-demo-100"))
        .unwrap()
        .class = Class::Umbrella;
    (state, inbox)
}

/// C1 (R40): the epic's own Item holds no batch open; its blocked child is asked the end card,
/// and "Leave it blocked" ends the epic. R41: the epic's own Item is in no row and no count.
#[test]
fn an_epic_with_a_blocked_child_ends_after_leave_it_blocked() {
    let (mut state, inbox) = epic_past_gate();
    merge(&mut state, "acme-demo-101");
    block(&mut state, "acme-demo-102");
    let asked = any_commit(&state, &inbox);
    let card = qid("end-acme-demo-102-1");
    assert_eq!(asked.asked, vec![card.clone()]);
    let asking = after(&state, &asked);
    let (doc_id, doc) = answer_to(&asking, &card, "Leave it blocked");
    let patch = taken_patch(&asking, &inbox, &doc_id, &doc);
    let done = after(&asking, &patch);
    assert_eq!(batch_of(&done).state, BatchState::Done);
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let report = &batch_report::reports(&done, &inbox)[&first_batch()];
    assert_eq!(
        report
            .items
            .iter()
            .map(|row| row.item.as_str())
            .collect::<Vec<_>>(),
        ["acme-demo-101", "acme-demo-102"]
    );
    let counts = batch_report::counts(&done, &inbox, &first_batch());
    assert_eq!((counts.items, counts.ended), (2, 2));
}

/// R40: a list with a blocked Item and a chained one asks both, and ends once both are left.
#[test]
fn a_batch_with_a_blocked_and_a_chained_item_ends() {
    let (mut state, inbox) = past_gate();
    block(&mut state, "acme-demo-15");
    let chained = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    chained.class = Class::Chained;
    chained.next = Some("waits for #15".to_owned());
    let asked = any_commit(&state, &inbox);
    assert_eq!(
        asked.asked,
        vec![qid("end-acme-demo-15-1"), qid("end-acme-demo-16-1")]
    );
    let mut asking = after(&state, &asked);
    let mut inbox = inbox;
    for (card, n) in [("end-acme-demo-15-1", "a"), ("end-acme-demo-16-1", "b")] {
        let (_, doc) = answer_to(&asking, &qid(card), "Leave it blocked");
        let doc_id = id(&format!("1793534400310-answer-{n}"));
        let patch = taken_patch(&asking, &inbox, &doc_id, &doc);
        inbox.extend(patch.inbox.clone());
        asking = after(&asking, &patch);
    }
    assert_eq!(batch_of(&asking).state, BatchState::Done);
}

/// M1: a done batch's close frees a left-out Item that never started: loose, held for the Yes.
#[test]
fn a_done_batchs_close_frees_a_left_out_item() {
    let (mut state, inbox) = list();
    merge(&mut state, "acme-demo-1");
    state
        .workspace
        .batches
        .get_mut(&first_batch())
        .unwrap()
        .state = BatchState::Done;
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let patch = taken_patch(
        &state,
        &inbox,
        &id("1793534400950-batch-settings-a"),
        &close,
    );
    let closed = after(&state, &patch);
    let freed = &closed.items[&item_id("acme-demo-2")];
    assert_eq!(freed.batch, None);
    assert!(freed.held_for_yes);
    assert_eq!(
        closed.items[&item_id("acme-demo-1")].batch,
        Some(first_batch())
    );
}

/// M2: a new batch marks the usage read before it began, so the week's rise counts from there.
#[test]
fn a_new_batch_marks_the_usage_it_began_with() {
    let mut state = HudState::default();
    state.workspace.usage = Some(
        serde_json::from_value(json!({
            "model": "Opus", "modelId": "claude-opus", "effort": null,
            "fiveHour": {"usedPercentage": 30, "resetsAt": NOW},
            "sevenDay": {"usedPercentage": 22, "resetsAt": NOW},
            "at": NOW
        }))
        .unwrap(),
    );
    let Some(Taking::Begins { patch, .. }) = take_at(&state, &id(BATCH_DOC), &epic()) else {
        panic!("a good start begins a batch");
    };
    let marks = patch.state.unwrap().workspace.batches[&first_batch()].usage_marks;
    assert_eq!(marks.and_then(|marks| marks.week_first), Some(22));
}

/// Fix round 2: a chained Item left blocked whose blocker closed is `todo` again, queued: it has
/// not ended, its "Leave it blocked" goes, and the batch stays open with no blocked row.
#[test]
fn a_left_blocked_item_queued_again_keeps_the_batch_open() {
    let (mut state, inbox) = past_gate();
    merge(&mut state, "acme-demo-15");
    let queued = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    queued.class = Class::Todo;
    queued.worker = None;
    queued.left_blocked = true;
    let next = after(&state, &any_commit(&state, &inbox));
    assert_eq!(batch_of(&next).state, BatchState::Open);
    assert!(!next.items[&item_id("acme-demo-16")].left_blocked);
    let counts = batch_report::counts(&state, &inbox, &first_batch());
    assert_eq!((counts.ended, counts.left_blocked), (1, 0));
}

/// P3 Task 19, defect B (spec §5.6, §8): an Item whose PR the batch follows waits for its
/// review, its CI or the user's MERGE?: it is in flight, not blocked for good. Every other Item
/// ended, and still no end card is asked of it, and the batch stays open.
#[test]
fn an_item_whose_pr_waits_is_asked_no_end_card() {
    let (mut state, inbox) = past_gate();
    merge(&mut state, "acme-demo-16");
    let waits = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    waits.class = Class::InReview;
    waits.worker = Some(serde_json::from_value(json!({"state": "done"})).unwrap());
    waits.pr = Some(Pr::opened(105));
    waits.next = Some(String::new());
    waits.add_line(
        &at("2026-11-01T11:00:00.000Z"),
        "PR #105 opened: https://github.com/acme/demo/pull/105".to_owned(),
    );
    let patch = any_commit(&state, &inbox);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = after(&state, &patch);
    assert!(
        !next
            .questions
            .keys()
            .any(|question| question.as_str().starts_with("end-")),
        "{:?}",
        next.questions.keys().collect::<Vec<_>>()
    );
    assert_eq!(batch_of(&next).state, BatchState::Open);
}

/// P3 Task 19, defect B: one end card per Item at a time. A new line of the blocked Item while
/// its card is open (a request, a read) asks no second card; the open one stays.
#[test]
fn an_open_end_card_is_not_asked_again_on_a_new_line() {
    let (mut state, inbox, card) = one_blocked();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &at("2026-11-01T12:30:00.000Z"),
            "requested @reviewer-a".to_owned(),
        );
    let patch = any_commit(&state, &inbox);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = after(&state, &patch);
    let cards: Vec<&QuestionId> = next
        .questions
        .keys()
        .filter(|question| question.as_str().starts_with("end-"))
        .collect();
    assert_eq!(cards, vec![&card]);
}

/// P3 Task 19, defect C (board.e2e's last case): a close takes the batch's open start card with
/// it. A card of a closed batch can start nothing, yet the HUD reads every unanswered Question
/// as open: its rows (an Item a later read blocked for no local clone) would stay START?.
#[test]
fn a_close_drops_its_open_start_card() {
    let (state, inbox) = on_board(vec![row("acme/demo", 7)]);
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let state = patch.state.unwrap();
    let card = qid("b1-1");
    assert!(
        state.questions.contains_key(&card),
        "{:?}",
        state.questions.keys().collect::<Vec<_>>()
    );
    let close: InboxDoc = serde_json::from_value(json!({
        "kind": "batchSettings", "batch": "b1", "newItems": null,
        "close": true, "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    let patch = taken_patch(
        &state,
        &inbox,
        &id("1793534400950-batch-settings-a"),
        &close,
    );
    let closed = after(&state, &patch);
    assert_eq!(batch_of(&closed).state, BatchState::Closed);
    assert!(
        !closed.questions.contains_key(&card),
        "{:?}",
        closed.questions.keys().collect::<Vec<_>>()
    );
}

/// P3 Task 19 (batches.e2e's report case): a permission card the user allowed waits on the user
/// no more. The `approval` doc is its reply (`answers::replied`), not an `answer`: both Items
/// merged, the list ends by itself.
#[test]
fn an_allowed_permission_card_does_not_hold_the_batch_open() {
    let (mut state, mut inbox) = list();
    merge(&mut state, "acme-demo-1");
    merge(&mut state, "acme-demo-2");
    let mut card: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-permission.json"
    ))
    .unwrap();
    card["item"] = json!("acme-demo-1");
    card["agent"] = json!("gh-1");
    state
        .questions
        .insert(qid("acme-demo-1-1"), serde_json::from_value(card).unwrap());
    let allow: InboxDoc = serde_json::from_value(json!({
        "kind": "approval", "question": "acme-demo-1-1",
        "questionAskedAt": "2026-10-28T09:31:00Z", "decision": "allow",
        "at": "2026-10-28T09:35:00Z", "doneAt": "2026-10-28T09:35:02Z",
        "note": "allowed, gh-1 resumed"
    }))
    .unwrap();
    inbox.insert(id("1793534400800-approval-a"), allow);

    let done = after(&state, &any_commit(&state, &inbox));

    assert_eq!(batch_of(&done).state, BatchState::Done);
}

/// The head of the tests' PR #105 (40 hex) and its 12-character lead.
const HEAD_105: &str = "5f06c59ef44e3b62185c4edd8b18e7ae16f6492f";

/// [`past_gate`] with #16 merged and #15 the batch's own PR #105, opened after the batch began,
/// its Worker done, the PR's last read `gates` and `wait` (`owner`, `text`), and `next`.
fn waits_on_its_pr(
    gates: &Value,
    owner: &str,
    text: &str,
    next: &str,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    merge(&mut state, "acme-demo-16");
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::InReview;
    it.worker = Some(serde_json::from_value(json!({"state": "done"})).unwrap());
    it.pr = Some(
        serde_json::from_value(json!({"number": 105, "review": "APPROVED", "gates": gates,
            "wait": {"owner": owner, "who": null, "text": text}, "head": HEAD_105}))
        .unwrap(),
    );
    it.next = Some(next.to_owned());
    it.add_line(
        &at("2026-11-01T12:00:00.000Z"),
        "PR #105 opened: https://github.com/acme/demo/pull/105".to_owned(),
    );
    (state, inbox)
}

/// The end card `patch` asked of #15, with its words.
fn end_card_of_15(state: &HudState, patch: &Patch) -> Option<String> {
    let card = qid("end-acme-demo-15-1");
    patch.asked.contains(&card).then(|| {
        let Question::Choice { question, .. } = &after(state, patch).questions[&card] else {
            panic!("the end card is a choice");
        };
        question.clone()
    })
}

/// Ruling R47: a PR that waits on CI is in flight: no end card, the batch open.
#[test]
fn a_pr_that_waits_on_ci_asks_no_end_card() {
    let (state, inbox) = waits_on_its_pr(
        &json!(["ok", "run", "ok", "na"]),
        "ci",
        "Checks are running",
        "",
    );
    let patch = any_commit(&state, &inbox);
    assert_eq!(end_card_of_15(&state, &patch), None);
    assert_eq!(batch_of(&after(&state, &patch)).state, BatchState::Open);
}

/// Ruling R47: the user answered Wait on MERGE? for the current head. Nothing asks again until
/// the head moves, so the next move is the user's: the end card, "its PR waits on you".
#[test]
fn wait_on_merge_asks_the_end_card() {
    let (mut state, inbox) = waits_on_its_pr(
        &json!(["ok", "ok", "ok", "na"]),
        "you",
        "You decide the merge",
        "",
    );
    let mut card: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-choice.json"
    ))
    .unwrap();
    card["item"] = json!("acme-demo-15");
    card["options"] = json!(["Merge now", "Wait"]);
    let merge_card = qid(&format!("merge-acme-demo-15-{}", &HEAD_105[..12]));
    state
        .questions
        .insert(merge_card.clone(), serde_json::from_value(card).unwrap());
    assert_eq!(
        any_commit(&state, &inbox).asked,
        Vec::<QuestionId>::new(),
        "MERGE? is open"
    );

    let (doc_id, wait) = answer_to(&state, &merge_card, "Wait");
    let patch = taken_patch(&state, &inbox, &doc_id, &wait);

    let words = end_card_of_15(&state, &patch).expect("the end card");
    assert!(words.contains("its PR waits on you"), "{words}");
}

/// Issue #141: the end card of an Item whose PR waits on the user carries the PR's own words of
/// that move, so the card says what to do.
#[test]
fn the_end_card_carries_the_words_of_the_prs_wait() {
    let (mut state, inbox) = waits_on_its_pr(
        &json!(["ok", "ok", "wait", "na"]),
        "you",
        "GitHub's rule holds the merge: it requires a review, and the Setup's Reviewers is None",
        "",
    );
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &at("2026-11-01T12:10:00.000Z"),
            crate::domain::pr_merge::no_checks_line(&HEAD_105[..12]),
        );
    let patch = any_commit(&state, &inbox);

    let words = end_card_of_15(&state, &patch).expect("the end card");
    assert!(
        words.contains("its PR waits on you (GitHub's rule holds the merge: it requires a review"),
        "{words}"
    );
}

/// [`waits_on_its_pr`] with GitHub's review decision `review` on its PR.
fn waits_on_its_pr_under(
    review: Option<&str>,
    (gates, owner, text): (&Value, &str, &str),
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = waits_on_its_pr(gates, owner, text, "");
    let pr = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .pr
        .as_mut()
        .unwrap();
    pr.review = review.map(str::to_owned);
    (state, inbox)
}

/// The options of the end card `patch` asked of #15.
fn end_card_options(state: &HudState, patch: &Patch) -> Vec<String> {
    let card = qid("end-acme-demo-15-1");
    assert!(patch.asked.contains(&card), "{:?}", patch.asked);
    let Question::Choice { options, .. } = &after(state, patch).questions[&card] else {
        panic!("the end card is a choice");
    };
    options.clone()
}

/// Issue #141: an Item whose PR GitHub holds for a review (its rule asks one: with the Setup's
/// Reviewers None, no gate waits for it; with another row, the gate waits and no reviewer is
/// named) gets a way forward on its end card: "Merge without a reviewer".
#[test]
fn the_end_card_of_a_pr_held_for_a_review_offers_to_merge_without_a_reviewer() {
    let github_rule = (
        &json!(["ok", "ok", "na", "na"]),
        "you",
        "GitHub's rule holds the merge: it requires a review, and the Setup's Reviewers is None",
    );
    let no_reviewer_named = (
        &json!(["ok", "ok", "wait", "na"]),
        "you",
        "You name a reviewer",
    );
    for (gates, owner, text) in [github_rule, no_reviewer_named] {
        let (state, inbox) = waits_on_its_pr_under(Some("REVIEW_REQUIRED"), (gates, owner, text));
        let patch = any_commit(&state, &inbox);
        assert_eq!(
            end_card_options(&state, &patch),
            ["Leave it blocked", "Retry", "Merge without a reviewer"],
            "{text}"
        );
    }
}

/// Issue #141: no other end card offers it: GitHub holds the PR for another rule, asks no
/// review, or the review is not what the PR waits on.
#[test]
fn an_end_card_of_a_pr_not_held_for_a_review_offers_no_merge_without_a_reviewer() {
    let held_by_a_rule = (
        &json!(["ok", "ok", "wait", "na"]),
        "you",
        "GitHub holds the merge: a branch rule other than a review",
    );
    let fixes = (
        &json!(["ok", "ok", "changes", "na"]),
        "you",
        "You fix the open threads: Follow CI and reviews is switched off",
    );
    for review in [None, Some("APPROVED")] {
        let (state, inbox) = waits_on_its_pr_under(review, held_by_a_rule);
        let patch = any_commit(&state, &inbox);
        assert_eq!(
            end_card_options(&state, &patch),
            ["Leave it blocked", "Retry"],
            "{review:?}"
        );
    }
    let (state, inbox) = waits_on_its_pr_under(Some("REVIEW_REQUIRED"), fixes);
    let patch = any_commit(&state, &inbox);
    assert_eq!(
        end_card_options(&state, &patch),
        ["Leave it blocked", "Retry"]
    );
}

/// Issue #141: "Merge without a reviewer" is no block and no retry: the Item stays on its PR,
/// a line says the user chose it on this head, and the PR is read again, whose read asks
/// MERGE? (the merge card's question). The end card is answered, and the batch stays open.
#[test]
fn merge_without_a_reviewer_reads_the_pr_again_for_the_merge_card() {
    let (state, inbox) = waits_on_its_pr_under(
        Some("REVIEW_REQUIRED"),
        (
            &json!(["ok", "ok", "na", "na"]),
            "you",
            "GitHub's rule holds the merge: it requires a review, and the Setup's Reviewers is None",
        ),
    );
    let asked = any_commit(&state, &inbox);
    let card = qid("end-acme-demo-15-1");
    let state = after(&state, &asked);
    let (doc_id, doc) = answer_to(&state, &card, "Merge without a reviewer");
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(
        matches!(
            &patch.inbox[&doc_id],
            InboxDoc::Answer {
                note: None,
                done_at: Some(_),
                ..
            }
        ),
        "{:?}",
        patch.inbox[&doc_id]
    );
    let next = after(&state, &patch);
    let item = &next.items[&item_id("acme-demo-15")];
    assert!(!item.left_blocked);
    assert_eq!(item.class, Class::InReview);
    assert_eq!(
        lines_of(
            &next,
            "acme-demo-15",
            &crate::domain::pr_merge::without_reviewer_line(&HEAD_105[..12])
        ),
        1
    );
    assert_eq!(
        patch.work,
        vec![Work::read_pr(
            &item_id("acme-demo-15"),
            RepoName::new("acme/demo").unwrap(),
            105
        )]
    );
    assert_eq!(batch_of(&next).state, BatchState::Open);
    // The line is no new move of the Item: the end card is not asked again before the read.
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    assert_eq!(any_commit(&next, &inbox).asked, Vec::<QuestionId>::new());
}

/// The state of #15 whose PR the GitHub rule holds, its end card asked (`end-acme-demo-15-1`),
/// and the inbox.
fn the_end_card_is_asked() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = waits_on_its_pr_under(
        Some("REVIEW_REQUIRED"),
        (
            &json!(["ok", "ok", "na", "na"]),
            "you",
            "GitHub's rule holds the merge: it requires a review, and the Setup's Reviewers is None",
        ),
    );
    let asked = any_commit(&state, &inbox);
    (after(&state, &asked), inbox)
}

/// Issue #141: each "Merge without a reviewer" is one line on the Item (not one per head): the
/// merge card's ask reads it against the card's time, so a new answer asks MERGE? again.
#[test]
fn each_merge_without_a_reviewer_answer_writes_its_own_line() {
    let (state, inbox) = the_end_card_is_asked();
    let first = after(&state, &answered_end(&state, &inbox, "end-acme-demo-15-1"));
    let mut again = first.clone();
    let end = again.questions[&qid("end-acme-demo-15-1")].clone();
    again.questions.insert(qid("end-acme-demo-15-2"), end);

    let second = after(&again, &answered_end(&again, &inbox, "end-acme-demo-15-2"));

    assert_eq!(
        lines_of(
            &second,
            "acme-demo-15",
            &crate::domain::pr_merge::without_reviewer_line(&HEAD_105[..12])
        ),
        2
    );
}

/// The patch of the answer "Merge without a reviewer" to the end card `card`.
fn answered_end(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, card: &str) -> Patch {
    let (doc_id, doc) = answer_to(state, &qid(card), "Merge without a reviewer");
    taken_patch(state, inbox, &doc_id, &doc)
}

/// Issue #141 ("Also seen"): a typed answer that is not an option is taken with "answer one of
/// the options" and its card asked again under a new id: one card stays open, not two.
#[test]
fn a_typed_answer_that_is_no_option_leaves_one_open_end_card() {
    let (state, inbox) = the_end_card_is_asked();
    let card = qid("end-acme-demo-15-1");
    let (doc_id, doc) = answer_to(&state, &card, "go on please");
    let patch = taken_patch(&state, &inbox, &doc_id, &doc);
    let next = after(&state, &patch);
    let mut inbox = inbox;
    inbox.extend(patch.inbox.clone());
    // The end pass of the next commit.
    let later = after(&next, &any_commit(&next, &inbox));

    let open: Vec<&QuestionId> = later
        .questions
        .iter()
        .filter(|(qid, question)| {
            crate::domain::batch_report::is_end_card(qid, question)
                && !crate::domain::answers::replied(qid, question, &inbox)
        })
        .map(|(qid, _)| qid)
        .collect();
    assert_eq!(open, vec![&qid("end-acme-demo-15-2")]);
}

/// Ruling R47: a draft PR waits on the user (nothing acts on a draft): the end card.
#[test]
fn a_draft_pr_asks_the_end_card() {
    let (state, inbox) = waits_on_its_pr(
        &json!(["ok", "ok", "wait", "na"]),
        "reviewer",
        "reviewer-a approves the head",
        crate::domain::follow::PR_IS_A_DRAFT,
    );
    let patch = any_commit(&state, &inbox);
    let words = end_card_of_15(&state, &patch).expect("the end card");
    assert!(words.contains("its PR waits on you"), "{words}");
}

/// Ruling R47 (setup.e2e's last case): the PR the engine just opened has no check yet and no
/// reviewer to wait on ("You name a reviewer"). CI has not reported: it is in flight, no card.
#[test]
fn a_new_pr_whose_checks_have_not_started_asks_no_end_card() {
    let (state, inbox) = waits_on_its_pr(
        &json!(["ok", "na", "wait", "na"]),
        "you",
        "You name a reviewer",
        "",
    );
    let patch = any_commit(&state, &inbox);
    assert_eq!(end_card_of_15(&state, &patch), None);
}

/// Ruling R47, bound on G2 `na` (fix round 2): two reads of the same head found no check, so the
/// repository runs no CI (`pr_merge::no_checks_line`). The PR waits on the user to name a
/// reviewer: the end card. Before that second read, `na` is CI that has not reported:
/// [`a_new_pr_whose_checks_have_not_started_asks_no_end_card`].
#[test]
fn a_no_ci_pr_that_waits_on_a_reviewer_to_name_asks_the_end_card() {
    let (mut state, inbox) = waits_on_its_pr(
        &json!(["ok", "na", "wait", "na"]),
        "you",
        "You name a reviewer",
        "",
    );
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &at("2026-11-01T12:10:00.000Z"),
            crate::domain::pr_merge::no_checks_line(&HEAD_105[..12]),
        );
    let patch = any_commit(&state, &inbox);
    let words = end_card_of_15(&state, &patch).expect("the end card");
    assert!(words.contains("its PR waits on you"), "{words}");
}

/// The same bound with G3 `ok`: "Checks have not started" names CI, but no CI runs here, and
/// GitHub holds the PR (no MERGE? came): the end card.
#[test]
fn a_no_ci_pr_with_every_other_gate_ok_asks_the_end_card() {
    let (mut state, inbox) = waits_on_its_pr(
        &json!(["ok", "na", "ok", "na"]),
        "ci",
        "Checks have not started",
        "",
    );
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &at("2026-11-01T12:10:00.000Z"),
            crate::domain::pr_merge::no_checks_line(&HEAD_105[..12]),
        );
    let patch = any_commit(&state, &inbox);
    assert!(end_card_of_15(&state, &patch).is_some());
}

/// The end cards `state` holds open (`end-<item>-<k>`), in id order.
fn end_cards(state: &HudState) -> Vec<&str> {
    state
        .questions
        .keys()
        .map(QuestionId::as_str)
        .filter(|question| question.starts_with("end-"))
        .collect()
}

/// [`plan_review::planner_running`] with #16 merged: #15, the batch's one Item left, is planned
/// first, its planner `gh-15-plan` running.
fn planning() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = plan_review::planner_running();
    merge(&mut state, "acme-demo-16");
    (state, inbox)
}

/// [`planning`]'s planner ended on its plan: the commit that writes it (its round 0 review in
/// flight) and the state it leaves.
fn plan_written() -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = planning();
    let patch = apply_at(
        &state,
        &inbox,
        &polled(
            ended_row(),
            &plan_review::plan_done(plan_review::PLAN),
            None,
        ),
    )
    .unwrap();
    let next = after(&state, &patch);
    (patch, next, inbox)
}

/// The real P2 try (2026-11-22): an Item whose planner runs is in flight, not blocked for good.
/// Every other Item ended, and still no end card is asked of it.
#[test]
fn a_running_planner_asks_no_end_card() {
    let (state, inbox) = planning();
    let patch = any_commit(&state, &inbox);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(end_cards(&after(&state, &patch)), Vec::<&str>::new());
}

/// The real P2 try (2026-11-22, end card 1): the planner ended on its plan and the plan reviewer
/// runs (`plan.reviewing`). The Item is `todo` with its planner `done`, not its own Worker: it
/// has not started, and it is not stuck. No "#15 did not end: it has not started" card.
#[test]
fn a_plan_review_in_flight_asks_no_end_card() {
    let (patch, next, inbox) = plan_written();
    assert_eq!(plan_review::plan_of(&next).reviewing, Some(0));
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(end_cards(&next), Vec::<&str>::new());
    let again = any_commit(&next, &inbox);
    assert_eq!(again.asked, Vec::<QuestionId>::new());
}

/// The plan reviewer approved, and the Plan card waits on the user: an open card of the Item's
/// own, so the end card waits too.
#[test]
fn an_open_plan_card_asks_no_end_card() {
    let (_, written, inbox) = plan_written();
    let patch = apply_at(
        &written,
        &inbox,
        &plan_review::reviewed(
            0,
            plan_review::PLAN,
            Ok(plan_review::verdict(
                crate::domain::plan_review::Verdict::Approve,
                &[],
            )),
        ),
    )
    .unwrap();
    let carded = after(&written, &patch);
    let (card, _) = plan_review::doubt_of(&carded);
    assert!(patch.asked.contains(&card), "{:?}", patch.asked);
    assert_eq!(end_cards(&carded), Vec::<&str>::new());
    assert_eq!(any_commit(&carded, &inbox).asked, Vec::<QuestionId>::new());
}

/// The real P2 try (2026-11-22, end card 2): the reviewer's revise resumes the planner, and its
/// new plan goes to the reviewer again. Over the whole plan stage no end card is asked, and never
/// a second one beside an open first.
#[test]
fn a_revised_plan_asks_no_second_end_card() {
    let (first, written, inbox) = plan_written();
    let mut asked = first.asked.clone();
    let second =
        plan_review::revised_to(&written, &inbox, 1, plan_review::PLAN, "the plan, round 1");
    assert_eq!(plan_review::plan_of(&second).reviewing, Some(1));
    assert!(end_cards(&second).len() <= 1, "{:?}", end_cards(&second));
    assert_eq!(end_cards(&second), Vec::<&str>::new());
    let again = any_commit(&second, &inbox);
    asked.extend(again.asked.iter().cloned());
    assert_eq!(asked, Vec::<QuestionId>::new());
    assert_eq!(end_cards(&after(&second, &again)), Vec::<&str>::new());
}

/// The user approved the plan, and the Worker's start waits (usage above `holdAbove`, D16): the
/// Item is `todo` with its planner `done`, queued, not stuck. No end card.
#[test]
fn an_approved_plan_whose_start_waits_asks_no_end_card() {
    let (_, mut written, inbox) = plan_written();
    let plan = written
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .plan
        .as_mut()
        .unwrap();
    plan.reviewing = None;
    plan.approved = Some(crate::domain::planner::PlanApprover::User);
    written
        .questions
        .retain(|question, _| !question.as_str().starts_with("end-"));
    let state = with_reading(written, Some(10), Some(96), NOW);
    let patch = crate::domain::rules::in_context_windowed(
        &now(),
        false,
        &crate::domain::dispatch::WindowFacts::default(),
        |ctx| apply(&state, &inbox, &result(START, WorkOutcome::Settled), ctx),
    )
    .unwrap();
    assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = after(&state, &patch);
    assert_eq!(end_cards(&next), Vec::<&str>::new());
    assert_eq!(
        next.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("usage above 95 %: starts wait")
    );
}

/// A plan review in flight is work in flight whatever the Item's Class: an Item blocked while
/// its reviewer runs (a hold's Yes) waits for the verdict's Plan card, not for an end card.
#[test]
fn a_blocked_item_whose_plan_review_runs_asks_no_end_card() {
    let (_, mut written, inbox) = plan_written();
    written
        .questions
        .retain(|question, _| !question.as_str().starts_with("end-"));
    let held = written.items.get_mut(&item_id("acme-demo-15")).unwrap();
    held.class = Class::Blocked;
    held.next = Some("On Hold: waits for #29".to_owned());
    assert_eq!(plan_review::plan_of(&written).reviewing, Some(0));
    let patch = any_commit(&written, &inbox);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    assert_eq!(end_cards(&after(&written, &patch)), Vec::<&str>::new());
}

/// P4 Task 3, fix round 2: with step 12 off, the fix the PR needs is the user's ("You fix …"),
/// so the Item is not in flight: once every other Item ended, its end card asks ("its PR
/// waits on you").
#[test]
fn with_follow_off_a_red_pr_waits_on_you_and_asks_the_end_card() {
    let (mut state, mut inbox) = past_gate();
    super::flow_steps::set_step(&mut inbox, "feature", "follow", &json!({"on": false}));
    merge(&mut state, "acme-demo-16");
    let waits = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    waits.class = Class::InReview;
    waits.worker = Some(serde_json::from_value(json!({"state": "done"})).unwrap());
    waits.pr = Some(Pr::opened(31));
    waits.next = Some(String::new());
    let red = super::pr_reads::open(super::pr_reads::open_case("red and pending checks"));

    let on_red = apply_at(&state, &inbox, &red).unwrap();
    let next = after(&state, &on_red);
    let wait = next.items[&item_id("acme-demo-15")]
        .pr
        .as_ref()
        .and_then(|pr| pr.wait.clone())
        .unwrap();
    let ended = any_commit(&next, &inbox);

    assert_eq!(wait.owner, crate::domain::item::WaitOwner::You);
    assert_eq!(
        wait.text,
        "You fix the failing checks: Follow CI and reviews is switched off"
    );
    let asked: Vec<&QuestionId> = on_red.asked.iter().chain(&ended.asked).collect();
    assert!(
        asked
            .iter()
            .any(|question| question.as_str().starts_with("end-acme-demo-15")),
        "{asked:?}"
    );
}
