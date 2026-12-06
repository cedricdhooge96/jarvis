use super::*;
use crate::domain::WriteOutcome;
use crate::domain::answers::{ANSWER_YES_OR_NO, SUPERSEDED};
use crate::domain::carry::examples;
use crate::domain::dispatch::WAITS_FOR_ANSWER;
use crate::domain::hold::{
    BlockerSource, DEPENDS_READING, HOLD_CHECKING, HOLD_INTERRUPTED, HoldFound, HoldOrder,
    HoldWrites, IS_ON_HOLD, IssueRef, NewIssue, PUTTING_ON_HOLD, is_proposal,
};
use crate::domain::rules::in_context_guarded;
use crate::domain::{HoldMove, HoldOutcome, Opened};

const ITEM: &str = "acme-demo-15";
const DRAFT: &str = "On Hold until #5 closes: this issue depends on it.";

fn issue() -> IssueKey {
    issue_key("acme/demo", 15)
}

fn blocker(number: u32) -> IssueRef {
    IssueRef {
        repo: RepoName::new("acme/demo").unwrap(),
        number,
        id: format!("I_acme_demo_{number}"),
    }
}

/// `rating` with `dependsOn` `numbers`.
fn depends(numbers: &[u32]) -> RatingOutcome {
    let mut rating = examples::rating(15, "sonnet/high", "standard", "none");
    rating.questions.clear();
    rating.depends_on = numbers.to_vec();
    RatingOutcome::Done {
        rating,
        hash: hash("h1"),
        decided: decided(),
    }
}

fn found(open: Vec<IssueRef>) -> WorkResult {
    result(
        START,
        WorkOutcome::Blockers {
            item: item_id(ITEM),
            source: BlockerSource::DependsOn,
            open: Ok(open),
            open_in: None,
            unreadable: None,
        },
    )
}

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item_id(ITEM)]
        .history
        .values()
        .cloned()
        .collect()
}

/// The answer `text` to `qid` taken, under the write guard when `guard`.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    text: &str,
    guard: bool,
) -> (InboxId, Patch) {
    let (doc_id, doc) = answer_to(state, qid, text);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context_guarded(&now(), &[], guard, |ctx| {
        take(state, &inbox, &doc_id, &doc, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => (doc_id, patch),
        other => panic!("{other:?}"),
    }
}

/// `state` with the proposal for acme-demo-15 asked (blockers `open`).
fn proposed_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    open: Vec<IssueRef>,
) -> (HudState, QuestionId) {
    let patch = apply_at(state, inbox, &found(open)).unwrap();
    assert_eq!(patch.asked.len(), 1, "{patch:?}");
    (patch.state.unwrap(), patch.asked[0].clone())
}

/// acme-demo-15 past the gate (no Worker), its proposal for #5 asked.
fn proposed() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = past_gate();
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);
    (state, inbox, qid)
}

fn order() -> HoldOrder {
    HoldOrder {
        item: item_id(ITEM),
        key: issue(),
        blockers: vec![issue_key("acme/demo", 5)],
        new_issue: None,
        card: true,
        why: "blocked by #5".to_owned(),
        draft: Some(crate::domain::hold::comment_body(DRAFT)),
        linked_before: false,
    }
}

/// The state after the proposal's Yes, and the inbox with the answer taken.
fn holding() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox, qid) = proposed();
    let (_, patch) = answered(&state, &inbox, &qid, "Yes", false);
    inbox.extend(patch.inbox);
    (patch.state.unwrap(), inbox)
}

fn moved(outcome: HoldOutcome) -> HoldMove {
    HoldMove {
        item: item_id(ITEM),
        hold: "On Hold".to_owned(),
        why: "blocked by #5".to_owned(),
        outcome,
    }
}

fn held_with(writes: HoldWrites) -> WorkResult {
    result(
        START,
        WorkOutcome::Held {
            item: item_id(ITEM),
            writes,
        },
    )
}

fn all_sent() -> HoldWrites {
    HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Ok(WriteOutcome::Sent))],
        moved: Some(moved(HoldOutcome::Moved)),
        commented: Some(Ok(WriteOutcome::Sent)),
        ..HoldWrites::default()
    }
}

fn retried(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, retry) = command("retry", Some(ITEM));
    taken_patch(state, inbox, &doc_id, &retry)
}

#[test]
fn a_depends_read_lands_before_the_gate_is_asked() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15)]);
    state.workspace.last_mut().unwrap().state = BatchState::Open;

    let patch = apply_at(&state, &inbox, &rated_result(ITEM, depends(&[5, 7]))).unwrap();

    assert!(
        patch.work.contains(&Work::ReadDepends {
            item: item_id(ITEM),
            key: issue(),
            numbers: vec![5, 7],
        }),
        "{:?}",
        patch.work
    );
    assert!(
        !Work::ReadDepends {
            item: item_id(ITEM),
            key: issue(),
            numbers: vec![5],
        }
        .runs_a_worker()
    );
    let rated = patch.state.unwrap();
    assert_eq!(
        rated.items[&item_id(ITEM)].next.as_deref(),
        Some(DEPENDS_READING)
    );
    // Its outcome asks the proposal, not the gate: the Run settles after it.
    let asked = apply_at(&rated, &inbox, &found(vec![blocker(5)])).unwrap();
    let next = asked.state.unwrap();
    assert!(is_proposal(&next.questions[&asked.asked[0]]));
    assert!(!next.questions.iter().any(|(qid, q)| is_gate(qid, q)));
}

#[test]
fn an_open_depends_on_asks_the_proposal_with_its_draft() {
    let (state, _, qid) = proposed();

    let Question::Confirm {
        question,
        options,
        draft,
        evidence,
        item,
        ..
    } = &state.questions[&qid]
    else {
        panic!("{:?}", state.questions[&qid]);
    };
    assert_eq!(question, "Issue 15: put #15 On Hold until #5?");
    assert_eq!(options, &["Yes", "No"]);
    assert_eq!(draft.as_deref(), Some(DRAFT));
    assert!(evidence.starts_with("On Hold proposal"), "{evidence}");
    assert_eq!(item.as_ref(), Some(&item_id(ITEM)));
    let it = &state.items[&item_id(ITEM)];
    assert_eq!(it.next.as_deref(), Some(WAITS_FOR_ANSWER));
    assert!(lines(&state).contains(&"blockers found: #5".to_owned()));
}

#[test]
fn an_in_review_item_gets_the_proposal_too() {
    let (mut state, inbox) = past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::InReview;
    item.pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );

    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);

    assert!(is_proposal(&state.questions[&qid]));
    let done = &mut state.clone();
    done.items.get_mut(&item_id(ITEM)).unwrap().class = Class::Done;
    assert_eq!(
        apply_at(done, &inbox, &found(vec![blocker(5)])),
        None,
        "a done Item is not proposed"
    );
}

#[test]
fn several_blockers_ask_one_confirm() {
    let (state, inbox) = past_gate();

    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5), blocker(7)]);

    assert_eq!(
        state.questions[&qid].text(),
        "Issue 15: put #15 On Hold until #5, #7?"
    );
    assert_eq!(
        state
            .questions
            .values()
            .filter(|question| is_proposal(question))
            .count(),
        1
    );
    let (_, patch) = answered(&state, &inbox, &qid, "Yes", false);
    let Work::Hold(order) = &patch.work[0] else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(
        order.blockers,
        vec![issue_key("acme/demo", 5), issue_key("acme/demo", 7)],
        "one link each"
    );
    assert!(order.card);
    assert!(order.draft.is_some(), "one comment");
}

#[test]
fn an_open_proposal_holds_dispatch() {
    let (state, inbox) = past_gate();
    let mut waiting = state.clone();
    waiting.items.get_mut(&item_id(ITEM)).unwrap().next = Some(DEPENDS_READING.to_owned());
    let settled = result(START, WorkOutcome::Settled);
    let patch = apply_at(&waiting, &inbox, &settled).unwrap();
    assert!(!dispatches(&patch).contains(&ITEM), "held while it reads");

    let patch = apply_at(&state, &inbox, &found(vec![blocker(5)])).unwrap();

    assert!(!dispatches(&patch).contains(&ITEM));
    assert!(dispatches(&patch).contains(&"acme-demo-16"));
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
}

#[test]
fn no_leaves_the_item_to_dispatch() {
    let (state, inbox, qid) = proposed();

    let (doc_id, patch) = answered(&state, &inbox, &qid, "No", false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(!patch.work.iter().any(|work| matches!(work, Work::Hold(_))));
    assert!(dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
}

#[test]
fn other_text_asks_the_proposal_again_under_a_new_id() {
    let (state, inbox, qid) = proposed();

    let (doc_id, patch) = answered(&state, &inbox, &qid, "maybe", false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(ANSWER_YES_OR_NO));
    assert_eq!(patch.asked.len(), 1);
    assert_ne!(patch.asked[0], qid);
}

#[test]
fn yes_links_moves_comments_and_blocks_on_hold_until() {
    let (state, inbox, qid) = proposed();

    let (doc_id, patch) = answered(&state, &inbox, &qid, "Yes", false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, vec![Work::Hold(order())]);
    assert!(!Work::Hold(order()).runs_a_worker());
    let holding = patch.state.unwrap();
    let it = &holding.items[&item_id(ITEM)];
    assert_eq!(
        (it.class, it.next.as_deref()),
        (Class::Blocked, Some(PUTTING_ON_HOLD))
    );
    let mut inbox = inbox;
    inbox.extend(patch.inbox);

    let landed = apply_at(&holding, &inbox, &held_with(all_sent())).unwrap();

    assert!(!dispatches(&landed).contains(&ITEM));
    let next = landed.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some("On Hold until #5"))
    );
    for line in [
        "linked #5",
        "moved to On Hold: blocked by #5",
        "commented on #15",
    ] {
        assert!(lines(&next).contains(&line.to_owned()), "{line}");
    }
}

/// 2C-U5: under the write guard Yes still sends the hold (the client holds each
/// mutation) and blocks the Item, with the "would" lines.
#[test]
fn under_the_guard_yes_writes_the_would_lines() {
    let (state, mut inbox, qid) = proposed();
    let (_, patch) = answered(&state, &inbox, &qid, "Yes", true);
    assert_eq!(patch.work, vec![Work::Hold(order())]);
    inbox.extend(patch.inbox);
    let holding = patch.state.unwrap();
    let writes = HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Ok(WriteOutcome::Guarded))],
        moved: Some(moved(HoldOutcome::Guarded)),
        commented: Some(Ok(WriteOutcome::Guarded)),
        ..HoldWrites::default()
    };

    let landed = in_context_guarded(&now(), &[], true, |ctx| {
        apply(&holding, &inbox, &held_with(writes), ctx)
    })
    .unwrap();

    let next = landed.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some("On Hold until #5"))
    );
    for line in [
        "would link #5",
        "would move to On Hold: blocked by #5",
        "would comment on #15",
    ] {
        assert!(lines(&next).contains(&line.to_owned()), "{line}");
    }
}

#[test]
fn a_refused_link_keeps_the_move_and_comment_lines() {
    let (state, inbox) = holding();
    let writes = HoldWrites {
        linked: vec![(
            issue_key("acme/demo", 5),
            Err("Resource not accessible by integration".to_owned()),
        )],
        ..all_sent()
    };

    let next = apply_at(&state, &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();

    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Blocked, Some("On Hold until #5"))
    );
    for line in [
        "could not link #5: Resource not accessible by integration",
        "moved to On Hold: blocked by #5",
        "commented on #15",
    ] {
        assert!(lines(&next).contains(&line.to_owned()), "{line}");
    }
}

/// Re-review of the Task 9 fixes, Important 1: a `blocked` Item no longer the hold's
/// (a later `BLOCKED:` wrote its own `next`) whose every hold half landed, a link
/// refused once and linked by a `retry` since: its `retry` is not the hold's.
#[test]
fn a_retry_after_the_hold_landed_is_not_taken_by_an_old_failure_line() {
    let (state, mut inbox) = holding();
    let writes = HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Err("refused".to_owned()))],
        ..all_sent()
    };
    let failed = apply_at(&state, &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();
    let resent = retried(&failed, &inbox);
    inbox.extend(resent.inbox);
    let linked = HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Ok(WriteOutcome::Sent))],
        ..HoldWrites::default()
    };
    let mut done = apply_at(&resent.state.unwrap(), &inbox, &held_with(linked))
        .unwrap()
        .state
        .unwrap();
    done.items.get_mut(&item_id(ITEM)).unwrap().next = Some("the API key is missing".to_owned());

    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&done, &inbox, &doc_id, &retry);

    assert_ne!(note_of_any(&again.inbox[&doc_id]), Some(IS_ON_HOLD));
    assert!(
        !again.work.iter().any(|work| matches!(work, Work::Hold(_))),
        "{:?}",
        again.work
    );
}

/// The same `retry` while a hold half that failed has no landed line since: the hold's.
#[test]
fn a_retry_of_a_board_held_item_with_a_failed_half_resends_it() {
    let (state, inbox) = holding();
    let writes = HoldWrites {
        commented: Some(Err("refused".to_owned())),
        ..all_sent()
    };
    let mut failed = apply_at(&state, &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();
    // The board's word took over (a link landed): its own `next`.
    failed.items.get_mut(&item_id(ITEM)).unwrap().next = None;

    let patch = retried(&failed, &inbox);

    let [Work::Hold(again)] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert!(again.draft.is_some() && again.blockers.is_empty() && !again.card);
}

/// The link landed, the move and the comment were refused: `retry` sends those two,
/// and their landing names the blocker the first write linked.
#[test]
fn a_retried_move_and_comment_name_the_blockers() {
    let (state, inbox) = holding();
    let writes = HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Ok(WriteOutcome::Sent))],
        moved: Some(moved(HoldOutcome::Refused("no write access".to_owned()))),
        commented: Some(Err("refused".to_owned())),
        ..HoldWrites::default()
    };
    let failed = apply_at(&state, &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        failed.items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::hold::COULD_NOT_HOLD)
    );
    let patch = retried(&failed, &inbox);
    assert_eq!(
        patch.work,
        vec![Work::Hold(HoldOrder {
            blockers: Vec::new(),
            linked_before: true,
            ..order()
        })]
    );
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let landed = HoldWrites {
        moved: Some(moved(HoldOutcome::Moved)),
        commented: Some(Ok(WriteOutcome::Sent)),
        ..HoldWrites::default()
    };

    let next = apply_at(&patch.state.unwrap(), &inbox, &held_with(landed))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some("On Hold until #5")
    );
}

/// A Research Item whose rating names a `dependsOn`: the proposal does not write
/// over the read of its issue's comments, which its outcome still needs (2C-U14).
#[test]
fn a_proposal_keeps_a_research_reads_line() {
    let (mut state, inbox) = past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(crate::domain::FlowId::research());
    item.next = Some(crate::domain::research::RESEARCH_READING.to_owned());

    let patch = apply_at(&state, &inbox, &found(vec![blocker(5)])).unwrap();

    assert_eq!(patch.asked.len(), 1);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::research::RESEARCH_READING)
    );
}

/// 2C-U12 (Task 10 feeds it): the issue opened but its link refused; `retry` links
/// the issue already opened, never opens a second.
#[test]
fn retry_links_the_issue_already_opened() {
    let (state, inbox) = past_gate();
    let found_none = result(
        START,
        WorkOutcome::Blockers {
            item: item_id(ITEM),
            source: BlockerSource::Worker("the auth service returns 500".to_owned()),
            open: Ok(Vec::new()),
            open_in: Some(RepoName::new("acme/api").unwrap()),
            unreadable: None,
        },
    );
    let asked = apply_at(&state, &inbox, &found_none).unwrap();
    let qid = asked.asked[0].clone();
    let state = asked.state.unwrap();
    assert_eq!(
        state.questions[&qid].text(),
        "Issue 15: put #15 On Hold and open an issue in acme/api?"
    );
    let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
    let Work::Hold(order) = &yes.work[0] else {
        panic!("{:?}", yes.work);
    };
    assert_eq!(
        order.new_issue.as_ref().map(|new| new.repo.as_str()),
        Some("acme/api")
    );
    let mut inbox = inbox;
    inbox.extend(yes.inbox);
    let api = RepoName::new("acme/api").unwrap();
    let writes = HoldWrites {
        opened: Some((
            api.clone(),
            Ok(Opened::Sent {
                id: "I_acme_api_13".to_owned(),
                number: 13,
            }),
        )),
        linked: vec![(issue_key("acme/api", 13), Err("refused".to_owned()))],
        moved: Some(moved(HoldOutcome::Moved)),
        commented: Some(Ok(WriteOutcome::Sent)),
        ..HoldWrites::default()
    };
    let failed = apply_at(&yes.state.unwrap(), &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();
    assert!(lines(&failed).contains(&"opened #13 in acme/api".to_owned()));

    let patch = retried(&failed, &inbox);

    let [Work::Hold(again)] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(again.blockers, vec![issue_key("acme/api", 13)]);
    assert_eq!(again.new_issue, None::<NewIssue>, "never a second issue");
    assert!(!again.card);
    assert_eq!(again.draft, None, "never a second comment");
}

/// §7: an Item whose card shows the hold word already asks nothing: the poll reads it
/// with no open blocker, and nothing is asked.
#[test]
fn an_item_at_the_hold_status_is_not_proposed() {
    let (mut state, inbox) = past_gate();
    state.items.get_mut(&item_id(ITEM)).unwrap().next = Some(DEPENDS_READING.to_owned());

    let patch = apply_at(&state, &inbox, &found(Vec::new())).unwrap();

    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = patch.state.unwrap();
    assert!(!next.questions.values().any(is_proposal));
    assert_ne!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(DEPENDS_READING)
    );
}

#[test]
fn yes_stops_a_live_worker_beside_the_hold_and_sets_it_done() {
    let (state, inbox) = running();
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);

    let (_, patch) = answered(&state, &inbox, &qid, "Yes", false);

    assert_eq!(
        patch.work,
        vec![
            Work::Hold(order()),
            Work::Stop {
                item: item_id(ITEM),
                id: "fake-acme-demo-15".to_owned(),
                then: None,
            },
        ]
    );
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Done);
    assert!(!worker.delivered);
}

/// Re-review of the Task 9 fixes, Important 2: the Yes writes the Class it takes, and
/// clears one an earlier hold left on an Item `blocked` at this Yes, so a later
/// release never gives back a stale Class.
#[test]
fn the_yes_writes_or_clears_the_class_it_takes() {
    let (state, inbox, qid) = proposed();
    let (_, patch) = answered(&state, &inbox, &qid, "Yes", false);
    let item = &patch.state.unwrap().items[&item_id(ITEM)];
    assert_eq!(item.class_before_hold, Some(Class::Todo));

    let (mut state, inbox, qid) = proposed();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.class_before_hold = Some(Class::Resume);
    let (_, patch) = answered(&state, &inbox, &qid, "Yes", false);
    let item = &patch.state.unwrap().items[&item_id(ITEM)];
    assert_eq!(item.class_before_hold, None);
}

/// Under the guard the actor refuses the stop (a Worker's work) and the hold runs
/// (not a Worker's): they go side by side, never the hold as the stop's `then`.
#[test]
fn under_the_guard_the_hold_runs_though_the_stop_is_refused() {
    let (state, inbox) = running();
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);

    let (_, patch) = answered(&state, &inbox, &qid, "Yes", true);

    let refused: Vec<&Work> = patch
        .work
        .iter()
        .filter(|work| work.runs_a_worker())
        .collect();
    let kept: Vec<&Work> = patch
        .work
        .iter()
        .filter(|work| !work.runs_a_worker())
        .collect();
    assert_eq!(kept, vec![&Work::Hold(order())]);
    assert!(
        matches!(refused.as_slice(), [Work::Stop { then: None, .. }]),
        "{refused:?}"
    );
}

#[test]
fn an_in_review_item_on_hold_keeps_its_pr_and_frees_its_port() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::InReview;
    item.pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Done;
    worker.port = Some(5174);
    assert!(crate::domain::dispatch::held_ports(&state).contains(&5174));
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);
    let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
    let mut inbox = inbox;
    inbox.extend(yes.inbox);

    let next = apply_at(&yes.state.unwrap(), &inbox, &held_with(all_sent()))
        .unwrap()
        .state
        .unwrap();

    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.pr.as_ref().map(|pr| pr.number), Some(6));
    assert!(!crate::domain::dispatch::held_ports(&next).contains(&5174));
}

/// Final review, finding 1: an `in-review` Item the Run put On Hold keeps its PR,
/// its ended Worker and the Class it had at the Yes over the poll's row at the hold
/// word (`blocked`), and the continue Yes gives it back `in-review`, starting no
/// Worker beside its open PR.
#[test]
fn an_in_review_item_on_hold_keeps_its_pr_over_a_poll_and_continues_in_review() {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::InReview;
    item.pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );
    item.worker.as_mut().unwrap().state = WorkerState::Done;
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);
    let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
    let mut inbox = inbox;
    inbox.extend(yes.inbox);
    let held = apply_at(&yes.state.unwrap(), &inbox, &held_with(all_sent()))
        .unwrap()
        .state
        .unwrap();
    let mut at_hold = row("acme/demo", 15);
    at_hold.class = Class::Blocked;
    at_hold.why = Some("blocked by #5".to_owned());

    let polled = changed(&held, &inbox, change(vec![at_hold])).state.unwrap();

    let item = &polled.items[&item_id(ITEM)];
    assert_eq!(item.pr.as_ref().map(|pr| pr.number), Some(6));
    assert_eq!(item.worker, held.items[&item_id(ITEM)].worker);
    assert_eq!(item.class_before_hold, Some(Class::InReview));
    let qid = QuestionId::numbered(ITEM, 90);
    let mut asking = polled;
    asking.questions.insert(
        qid.clone(),
        crate::domain::hold::continue_question(&item_id(ITEM), "15", &now()),
    );

    let (_, patch) = answered(&asking, &inbox, &qid, "Yes", false);

    let next = patch.state.as_ref().unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.pr.as_ref().map(|pr| pr.number), Some(6));
    assert!(!dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. } | Work::Resume { .. })),
        "{:?}",
        patch.work
    );
}

/// Review Focus 4: a blocker the Run holds as an Item that is `done` now closed
/// before the Yes: nothing is written.
#[test]
fn a_blocker_closed_before_the_yes_is_superseded() {
    let (mut state, inbox, qid) = proposed();
    put(
        &mut state,
        item_id("acme-demo-5"),
        examples::item("acme/demo", 5, "done"),
    );

    let (doc_id, patch) = answered(&state, &inbox, &qid, "Yes", false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(SUPERSEDED));
    assert!(!patch.work.iter().any(|work| matches!(work, Work::Hold(_))));
}

#[test]
fn a_lost_depends_read_is_sent_again_and_lost_writes_are_not_guessed() {
    let (mut state, inbox) = begin(&HudState::default(), START);
    let mut item = rated(
        examples::item("acme/demo", 15, "todo"),
        "sonnet/high",
        "standard",
        Some("h1"),
    );
    item.rating.as_mut().unwrap().depends_on = vec![5];
    item.next = Some(DEPENDS_READING.to_owned());
    state.items.insert(item_id(ITEM), item);
    let mut putting = rated(
        examples::item("acme/demo", 16, "blocked"),
        "sonnet/high",
        "standard",
        Some("h2"),
    );
    putting.next = Some(PUTTING_ON_HOLD.to_owned());
    state.items.insert(item_id("acme-demo-16"), putting);
    let WorkOutcome::Board(mut read) = board(vec![row("acme/demo", 15), row("acme/demo", 16)])
    else {
        unreachable!()
    };
    read.resumed = true;

    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Board(read))).unwrap();

    assert!(
        patch.work.contains(&Work::ReadDepends {
            item: item_id(ITEM),
            key: issue(),
            numbers: vec![5],
        }),
        "{:?}",
        patch.work
    );
    assert!(!patch.work.iter().any(|work| matches!(work, Work::Hold(_))));
    assert!(
        patch.work.contains(&Work::CheckHold {
            item: item_id("acme-demo-16"),
            key: issue_key("acme/demo", 16),
        }),
        "{:?}",
        patch.work
    );
    assert!(
        !Work::CheckHold {
            item: item_id("acme-demo-16"),
            key: issue_key("acme/demo", 16),
        }
        .runs_a_worker()
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id("acme-demo-16")].next.as_deref(),
        Some(HOLD_CHECKING)
    );
}

fn checked(found: Result<HoldFound, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::HoldChecked {
            item: item_id(ITEM),
            found,
        },
    )
}

/// [`holding`] as a resumed Board commit leaves it: its writes' result never came.
fn checking() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = holding();
    state.items.get_mut(&item_id(ITEM)).unwrap().next = Some(HOLD_CHECKING.to_owned());
    (state, inbox)
}

/// Fix round (Task 9, finding 3): the check after a restart found the link and the
/// marked comment: their lines are written, and only the move is sent; never a second
/// comment.
#[test]
fn a_checked_hold_writes_what_landed_and_sends_only_the_rest() {
    let (state, inbox) = checking();
    let found = HoldFound {
        commented: true,
        blocked_by: vec![(issue_key("acme/demo", 5), true)],
        at_hold: false,
    };

    let patch = apply_at(&state, &inbox, &checked(Ok(found))).unwrap();

    assert_eq!(
        patch.work,
        vec![Work::Hold(HoldOrder {
            blockers: Vec::new(),
            draft: None,
            linked_before: true,
            ..order()
        })]
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(PUTTING_ON_HOLD)
    );
    for line in ["linked #5", "commented on #15"] {
        assert!(lines(&next).contains(&line.to_owned()), "{line}");
    }
}

/// Every half landed before the engine stopped: the Item is On Hold, nothing sent.
#[test]
fn a_check_that_finds_every_half_holds_the_item() {
    let (state, inbox) = checking();
    let found = HoldFound {
        commented: true,
        blocked_by: vec![(issue_key("acme/demo", 5), true)],
        at_hold: true,
    };

    let patch = apply_at(&state, &inbox, &checked(Ok(found))).unwrap();

    assert!(!patch.work.iter().any(|work| matches!(work, Work::Hold(_))));
    let next = patch.state.unwrap();
    let it = &next.items[&item_id(ITEM)];
    assert_eq!(
        (it.class, it.next.as_deref()),
        (Class::Blocked, Some("On Hold until #5"))
    );
    assert!(lines(&next).contains(&"moved to On Hold: blocked by #5".to_owned()));
}

/// A check that did not read sends nothing; `retry` checks again.
#[test]
fn a_failed_check_sends_nothing_and_retry_checks_again() {
    let (state, inbox) = checking();

    let patch = apply_at(&state, &inbox, &checked(Err("GitHub is down".to_owned()))).unwrap();

    assert!(!patch.work.iter().any(|work| matches!(work, Work::Hold(_))));
    let failed = patch.state.unwrap();
    assert_eq!(
        failed.items[&item_id(ITEM)].next.as_deref(),
        Some(HOLD_INTERRUPTED)
    );
    assert!(
        lines(&failed).contains(&"could not check its On Hold writes: GitHub is down".to_owned())
    );
    let patch = retried(&failed, &inbox);
    assert_eq!(
        patch.work,
        vec![Work::CheckHold {
            item: item_id(ITEM),
            key: issue(),
        }]
    );
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(HOLD_CHECKING)
    );
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&checking().0, &inbox, &doc_id, &retry);
    assert_eq!(
        note_of_any(&again.inbox[&doc_id]),
        Some(crate::domain::hold::HOLD_IN_FLIGHT),
        "a check in flight is not sent twice"
    );
}

/// The Yes of a proposal that opens an issue in acme/api, and the inbox with it taken.
fn opening() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = past_gate();
    let found_none = result(
        START,
        WorkOutcome::Blockers {
            item: item_id(ITEM),
            source: BlockerSource::Worker("the auth service returns 500".to_owned()),
            open: Ok(Vec::new()),
            open_in: Some(RepoName::new("acme/api").unwrap()),
            unreadable: None,
        },
    );
    let asked = apply_at(&state, &inbox, &found_none).unwrap();
    let qid = asked.asked[0].clone();
    let (_, yes) = answered(&asked.state.unwrap(), &inbox, &qid, "Yes", false);
    let mut inbox = inbox;
    inbox.extend(yes.inbox);
    let mut state = yes.state.unwrap();
    state.items.get_mut(&item_id(ITEM)).unwrap().next = Some(HOLD_CHECKING.to_owned());
    (state, inbox)
}

/// Fix round (Task 9, finding 3): a new issue the check finds (an open one in
/// `open_in` the Item's `blockedBy` holds) is written opened and linked; one it cannot
/// find is never opened a second time, and the line says so.
#[test]
fn a_new_issue_is_found_by_its_link_or_never_opened_again() {
    let (state, inbox) = opening();
    let found = HoldFound {
        commented: false,
        blocked_by: vec![
            (issue_key("acme/api", 2), false),
            (issue_key("acme/api", 13), true),
        ],
        at_hold: false,
    };
    let patch = apply_at(&state, &inbox, &checked(Ok(found))).unwrap();
    let next = patch.state.unwrap();
    for line in ["opened #13 in acme/api", "linked acme/api#13"] {
        assert!(lines(&next).contains(&line.to_owned()), "{line}");
    }
    let [Work::Hold(rest)] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!((rest.new_issue.as_ref(), rest.blockers.len()), (None, 0));
    assert!(rest.card && rest.linked_before && rest.draft.is_some());

    let lost = HoldFound {
        commented: false,
        blocked_by: vec![(issue_key("acme/api", 2), false)],
        at_hold: false,
    };
    let patch = apply_at(&state, &inbox, &checked(Ok(lost))).unwrap();
    let next = patch.state.unwrap();
    assert!(
        lines(&next).contains(&crate::domain::hold::not_opened_again(
            &RepoName::new("acme/api").unwrap()
        )),
        "{:?}",
        lines(&next)
    );
    let [Work::Hold(rest)] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(rest.new_issue, None::<NewIssue>, "never a second issue");
    assert!(
        !rest.linked_before,
        "nothing is linked: the card does not move"
    );
}

/// The minor of the fix round: the link landed (so the board reads the Item `chained`),
/// the comment was refused; `retry` on the board's `chained` row sends the comment.
#[test]
fn retry_on_the_boards_chained_row_sends_a_refused_comment() {
    let (state, inbox) = holding();
    let writes = HoldWrites {
        commented: Some(Err("refused".to_owned())),
        ..all_sent()
    };
    let mut failed = apply_at(&state, &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();
    let it = failed.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::Chained;
    it.next = Some("after acme/demo#5".to_owned());

    let patch = retried(&failed, &inbox);

    assert_eq!(
        patch.work,
        vec![Work::Hold(HoldOrder {
            blockers: Vec::new(),
            card: false,
            linked_before: true,
            ..order()
        })]
    );
}

/// Fix round (Task 9, finding 1): #5 closed between the Yes and the writes, #7 is open:
/// #7 is linked, the card moved and the comment posted, and the Item is On Hold until
/// #7 alone; a `retry` sends nothing for #5.
#[test]
fn a_partly_closed_hold_holds_until_the_open_blocker() {
    let (state, inbox) = past_gate();
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5), blocker(7)]);
    let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
    let mut inbox = inbox;
    inbox.extend(yes.inbox);
    let writes = HoldWrites {
        closed: vec![issue_key("acme/demo", 5)],
        linked: vec![(issue_key("acme/demo", 7), Ok(WriteOutcome::Sent))],
        ..all_sent()
    };

    let next = apply_at(&yes.state.unwrap(), &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();

    let it = &next.items[&item_id(ITEM)];
    assert_eq!(
        (it.class, it.next.as_deref()),
        (Class::Blocked, Some("On Hold until #7"))
    );
    for line in [
        "#5 closed before the On Hold writes: not linked",
        "linked #7",
        "commented on #15",
    ] {
        assert!(lines(&next).contains(&line.to_owned()), "{line}");
    }
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&next, &inbox, &doc_id, &retry);
    assert_eq!(note_of_any(&again.inbox[&doc_id]), Some(IS_ON_HOLD));
}

/// Fix round (Task 9, finding 1, at the Yes): #5 is an Item the Run holds `done`, #7 is
/// open: the Yes still holds the Item (the poll's node read drops #5), never
/// superseded whole, which would never propose #7 again.
#[test]
fn a_yes_with_one_blocker_done_still_holds_on_the_open_one() {
    let (state, inbox) = past_gate();
    let (mut state, qid) = proposed_on(&state, &inbox, vec![blocker(5), blocker(7)]);
    state.items.insert(
        item_id("acme-demo-5"),
        examples::item("acme/demo", 5, "done"),
    );

    let (doc_id, patch) = answered(&state, &inbox, &qid, "Yes", false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    let [Work::Hold(order)] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(
        order.blockers,
        vec![issue_key("acme/demo", 5), issue_key("acme/demo", 7)]
    );
}

/// Fix round (Task 9, finding 1): #5 linked, #7's link refused; #7 closes before the
/// retry: the Item stays On Hold until #5, never released.
#[test]
fn a_retry_whose_blocker_closed_keeps_the_hold_of_the_linked_one() {
    let (state, inbox) = past_gate();
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5), blocker(7)]);
    let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
    let mut inbox = inbox;
    inbox.extend(yes.inbox);
    let writes = HoldWrites {
        linked: vec![
            (issue_key("acme/demo", 5), Ok(WriteOutcome::Sent)),
            (issue_key("acme/demo", 7), Err("refused".to_owned())),
        ],
        ..all_sent()
    };
    let failed = apply_at(&yes.state.unwrap(), &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();
    let patch = retried(&failed, &inbox);
    let [Work::Hold(again)] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(again.blockers, vec![issue_key("acme/demo", 7)]);
    assert!(again.linked_before);
    inbox.extend(patch.inbox);
    let closed = HoldWrites {
        closed: vec![issue_key("acme/demo", 7)],
        ..HoldWrites::default()
    };

    let next = apply_at(&patch.state.unwrap(), &inbox, &held_with(closed))
        .unwrap()
        .state
        .unwrap();

    let it = &next.items[&item_id(ITEM)];
    assert_eq!(
        (it.class, it.next.as_deref()),
        (Class::Blocked, Some("On Hold until #5"))
    );
}

/// Fix round (Task 9, finding 4): a `resume` Item keeps its Class across the Yes, so
/// when its blockers closed before the writes it goes on as `resume`, never `todo`.
#[test]
fn a_resume_item_whose_blockers_closed_goes_on_as_resume() {
    let (mut state, inbox) = past_gate();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Resume;
    item.rating.as_mut().unwrap().resume_branch = "feat/15".to_owned();
    let (state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);
    let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
    let mut inbox = inbox;
    inbox.extend(yes.inbox);
    let closed = HoldWrites {
        closed: vec![issue_key("acme/demo", 5)],
        ..HoldWrites::default()
    };

    let next = apply_at(&yes.state.unwrap(), &inbox, &held_with(closed))
        .unwrap()
        .state
        .unwrap();

    let it = &next.items[&item_id(ITEM)];
    assert_eq!((it.class, it.next.as_deref()), (Class::Resume, None));
}

/// Fix round (Task 9, finding 4): a Yes superseded by a blocker the Run holds `done`
/// clears "waits for your answer", as No does: before the gate nothing else would.
#[test]
fn a_superseded_yes_clears_waits_for_your_answer() {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15)]);
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    *it = rated(it.clone(), "sonnet/high", "standard", Some("h1"));
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let (mut state, qid) = proposed_on(&state, &inbox, vec![blocker(5)]);
    assert_eq!(
        state.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
    put(
        &mut state,
        item_id("acme-demo-5"),
        examples::item("acme/demo", 5, "done"),
    );

    let (doc_id, patch) = answered(&state, &inbox, &qid, "Yes", false);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), Some(SUPERSEDED));
    let next = patch.state.expect("the wait is cleared");
    assert_eq!(next.items[&item_id(ITEM)].next, None);
}

/// Plan 2C, Task 10: a Worker's `BLOCKED:` asks the On Hold proposal first (2C-U11,
/// 2C-U12); its No runs the 2A path; its Yes holds the Worker, which 1b's continue
/// Yes resumes (2C-U13).
mod worker_blocked {
    use super::*;
    use crate::domain::hold::{BlockedLine, CHECKING_BLOCKER, continue_question, is_continue};

    const AUTH: &str = "BLOCKED: the auth service returns 500 on login | repo: acme/api";

    /// acme-demo-15's running Worker ended on `text`: the patch.
    fn blocked_on(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, text: &str) -> Patch {
        apply_at(state, inbox, &polled(ended_row(), text, None)).unwrap()
    }

    /// The poll's read of a Worker's line: `open` blockers, else a new issue in
    /// `open_in`.
    fn read(open: Vec<IssueRef>, open_in: Option<&str>) -> WorkResult {
        result(
            START,
            WorkOutcome::Blockers {
                item: item_id(ITEM),
                source: BlockerSource::Worker("waits for acme/demo#5 to merge".to_owned()),
                open: Ok(open),
                open_in: open_in.map(|repo| RepoName::new(repo).unwrap()),
                unreadable: None,
            },
        )
    }

    /// [`running`]'s Worker blocked on #5, its proposal asked.
    fn proposed_for_5() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
        let (state, inbox) = running();
        let blocked = blocked_on(&state, &inbox, "BLOCKED: waits for acme/demo#5 to merge");
        let asked = apply_at(
            &blocked.state.unwrap(),
            &inbox,
            &read(vec![blocker(5)], None),
        )
        .unwrap();
        let qid = asked.asked[0].clone();
        (asked.state.unwrap(), inbox, qid)
    }

    /// The continue `confirm` asked of acme-demo-15 in `state`, as 1b asks it once the
    /// board reads its blockers closed.
    fn continue_asked(mut state: HudState) -> (HudState, QuestionId) {
        let qid = QuestionId::numbered(ITEM, 90);
        state
            .questions
            .insert(qid.clone(), continue_question(&item_id(ITEM), "15", &now()));
        (state, qid)
    }

    fn resumes(patch: &Patch) -> Vec<&Work> {
        patch
            .work
            .iter()
            .filter(|work| matches!(work, Work::Resume { .. }))
            .collect()
    }

    #[test]
    fn a_sonnet_blocked_asks_the_proposal_before_any_escalation() {
        let (state, inbox) = running();

        let patch = blocked_on(&state, &inbox, AUTH);

        let repo = RepoName::new("acme/demo").unwrap();
        assert_eq!(
            patch.work,
            vec![
                Work::ReadBlocker {
                    item: item_id(ITEM),
                    key: issue(),
                    line: BlockedLine {
                        reason: "the auth service returns 500 on login".to_owned(),
                        repo: Some(RepoName::new("acme/api").unwrap()),
                        issues: Vec::new(),
                    },
                },
                turn_end_stop()
            ]
        );
        let next = patch.state.unwrap();
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(item.tier, Some(cell("c2/high")), "no escalation");
        assert_eq!(
            item.next.as_deref(),
            Some(format!("{CHECKING_BLOCKER}{}", &AUTH[9..]).as_str())
        );
        assert!(
            lines(&next).contains(&"blocked: the auth service returns 500 on login".to_owned())
        );
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
        let _ = repo;

        let found = result(
            START,
            WorkOutcome::Blockers {
                item: item_id(ITEM),
                source: BlockerSource::Worker("the auth service returns 500 on login".to_owned()),
                open: Ok(Vec::new()),
                open_in: Some(RepoName::new("acme/api").unwrap()),
                unreadable: None,
            },
        );
        let asked = apply_at(&next, &inbox, &found).unwrap();
        assert_eq!(asked.work, Vec::<Work>::new());
        let state = asked.state.unwrap();
        assert_eq!(
            state.questions[&asked.asked[0]].text(),
            "Issue 15: put #15 On Hold and open an issue in acme/api?"
        );
        assert_eq!(
            state.items[&item_id(ITEM)].next.as_deref(),
            Some(WAITS_FOR_ANSWER)
        );
    }

    /// What the escalation of acme-demo-15's Sonnet Worker under the write guard
    /// leaves (U18, Ruling 3B-P7): one "would start gh-15" line and `next`, no Tier
    /// change, no "retried on" line, the Worker still `blocked`, no work (a `Stop` or a
    /// `Dispatch` would reach the actor's backstop only).
    fn assert_held_escalation(patch: &Patch, before: &HudState) {
        assert_eq!(patch.work, Vec::<Work>::new());
        let next = patch.state.clone().unwrap();
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(item.next.as_deref(), Some("would start gh-15"));
        assert_eq!(
            lines(&next)
                .iter()
                .filter(|line| *line == "would start gh-15")
                .count(),
            1
        );
        assert_eq!(
            item.tier,
            before.items[&item_id(ITEM)].tier,
            "no escalation"
        );
        assert!(
            !lines(&next)
                .iter()
                .any(|line| line.starts_with("retried on ")),
            "{:?}",
            lines(&next)
        );
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
    }

    /// U18: a blocker read that fails under the write guard goes the 2A path, but the
    /// escalation it would make is held as a "would start" line (`Held::Guarded`),
    /// never a `Stop` or a `Dispatch` that only the actor's backstop refuses.
    #[test]
    fn a_blocker_read_under_the_write_guard_holds_the_escalation() {
        let (state, inbox) = running();
        let checking = blocked_on(&state, &inbox, AUTH).state.unwrap();
        let failed = result(
            START,
            WorkOutcome::Blockers {
                item: item_id(ITEM),
                source: BlockerSource::Worker("the auth service returns 500 on login".to_owned()),
                open: Err("GitHub did not answer".to_owned()),
                open_in: None,
                unreadable: None,
            },
        );

        let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
            apply(&checking, &inbox, &failed, ctx)
        })
        .unwrap();

        assert_held_escalation(&patch, &checking);
        assert!(
            lines(&patch.state.unwrap())
                .contains(&"could not read the blocker: GitHub did not answer".to_owned())
        );
    }

    /// U18: a Worker's `BLOCKED:` that goes the 2A path at once (an Item with no issue,
    /// a request's: no blocker to read) holds its escalation under the write guard too.
    #[test]
    fn a_blocked_worker_under_the_write_guard_holds_its_escalation() {
        let (mut state, inbox) = running();
        let item = state.items.get_mut(&item_id(ITEM)).unwrap();
        item.n = crate::domain::item::ItemNumber::Text("req-1".to_owned());
        let ended = polled(ended_row(), "Stuck.\nBLOCKED: the API key is missing", None);

        let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
            apply(&state, &inbox, &ended, ctx)
        })
        .unwrap();

        assert_eq!(patch.work, vec![turn_end_stop()]);
        let next = patch.state.clone().unwrap();
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(item.next.as_deref(), Some("would start gh-demo-req-1"));
        assert_eq!(item.tier, state.items[&item_id(ITEM)].tier, "no escalation");
        assert!(
            !lines(&next)
                .iter()
                .any(|line| line.starts_with("retried on ")),
            "{:?}",
            lines(&next)
        );
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked);
        assert!(lines(&next).contains(&"blocked: the API key is missing".to_owned()));
    }

    /// Ruling 2B-U7 across the proposal: the Deny's mark is read at the `BLOCKED:` turn
    /// (before `delivered` is cleared) and kept on the Worker for the No.
    #[test]
    fn after_deny_is_kept_across_the_proposal() {
        let (_, next, inbox, _) = relay_of("deny");
        let resumed = worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        );
        let resumed = apply_at(&next, &inbox, &resumed).unwrap().state.unwrap();

        let checking = blocked_on(&resumed, &inbox, "BLOCKED: the check needs left-pad")
            .state
            .unwrap();

        let worker = worker_of(&checking, ITEM);
        assert!(worker.blocked_after_deny && !worker.delivered);
    }

    /// Review Focus 3: a message delivered while the proposal is open resumes the Worker;
    /// the proposal goes, and its later answer is superseded.
    #[test]
    fn a_worker_that_works_again_drops_its_proposal() {
        let (state, mut inbox, qid) = proposed_for_5();
        let (message_id, message): (InboxId, InboxDoc) = (
            id("1793534400500-message-m"),
            serde_json::from_value(json!({
                "kind": "message", "item": ITEM, "text": "#5 merged.",
                "attachments": [], "at": NOW, "doneAt": null, "note": null
            }))
            .unwrap(),
        );
        inbox.insert(message_id.clone(), message);

        let patch = blocked_on(&state, &inbox, "BLOCKED: waits for acme/demo#5 to merge");

        assert_eq!(
            resumes(&patch).len()
                + patch
                    .work
                    .iter()
                    .filter(|w| matches!(w, Work::Stop { then: Some(_), .. }))
                    .count(),
            1,
            "{:?}",
            patch.work
        );
        assert!(patch.inbox.contains_key(&message_id), "the message is sent");
        let next = patch.state.unwrap();
        assert!(!next.questions.contains_key(&qid), "the proposal goes");
        inbox.extend(patch.inbox);
        let (doc_id, doc) = answer_to(&state, &qid, "No");
        let late = taken_patch(&next, &inbox, &doc_id, &doc);
        assert_eq!(note_of_any(&late.inbox[&doc_id]), Some(SUPERSEDED));
        assert!(late.work.is_empty(), "no escalation: {:?}", late.work);
    }

    /// A `retry` while the Worker's proposal is open escalates with the `BLOCKED:`
    /// line's reason (never "waits for your answer"), and the proposal goes.
    #[test]
    fn a_retry_at_an_open_proposal_escalates_with_its_reason() {
        let (state, inbox, qid) = proposed_for_5();
        assert_eq!(
            state.items[&item_id(ITEM)].next.as_deref(),
            Some(WAITS_FOR_ANSWER)
        );
        let (doc_id, retry) = command("retry", Some(ITEM));

        let patch = taken_patch(&state, &inbox, &doc_id, &retry);

        let (_, then) = stop_of(&patch);
        assert!(
            matches!(
                then,
                Some(Work::Dispatch { kind: StartKind::Escalation { reason }, .. })
                    if reason == "waits for acme/demo#5 to merge"
            ),
            "{then:?}"
        );
        assert!(!patch.state.unwrap().questions.contains_key(&qid));
    }

    /// A Worker's `BLOCKED:` read the engine died in is sent again by the resumed Board
    /// commit, its reason read back from the Item's `next`.
    #[test]
    fn a_lost_blocker_read_is_sent_again_at_the_board_commit() {
        let (state, inbox) = running();
        let checking = blocked_on(&state, &inbox, AUTH).state.unwrap();

        let patch = apply_at(&reloaded(&checking), &inbox, &board_again()).unwrap();

        assert!(
            patch.work.iter().any(|work| matches!(work,
                Work::ReadBlocker { line, .. }
                    if line.reason == "the auth service returns 500 on login"
                        && line.repo.as_ref().map(RepoName::as_str) == Some("acme/api"))),
            "{:?}",
            patch.work
        );
    }

    /// An Opus Worker after the Sonnet's No reports the same reason: no proposal again,
    /// the FAIL at once: at the ceiling (`c3/high`), blocked with no card (issue #108).
    #[test]
    fn a_reason_already_answered_no_skips_the_proposal() {
        let (state, inbox) = running();
        let text = "BLOCKED: the migration conflicts";
        let (escalated, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
        let opus = apply_at(&escalated.state.unwrap(), &inbox, &started(ITEM, false))
            .unwrap()
            .state
            .unwrap();

        let patch = blocked_on(&opus, &inbox, text);

        assert!(
            !patch
                .work
                .iter()
                .any(|work| matches!(work, Work::ReadBlocker { .. })),
            "{:?}",
            patch.work
        );
        assert_eq!(
            patch
                .asked
                .iter()
                .map(QuestionId::as_str)
                .collect::<Vec<_>>(),
            Vec::<&str>::new(),
            "no proposal, and no card past the ceiling (issue #108)"
        );
        let next = patch.state.unwrap();
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(
            (item.class, item.next.as_deref()),
            (
                Class::Blocked,
                Some("the migration conflicts (stopped at opus/high)")
            )
        );
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);
    }

    /// 2C-U13: the Yes on a Worker's proposal holds that Worker: `done`, stopped beside
    /// the hold, `held`, with its session.
    #[test]
    fn yes_on_a_workers_proposal_marks_the_worker_held() {
        let (state, inbox, qid) = proposed_for_5();

        let (_, patch) = answered(&state, &inbox, &qid, "Yes", false);

        assert_eq!(
            patch.work,
            vec![
                Work::Hold(HoldOrder {
                    draft: Some(crate::domain::hold::comment_body(
                        "On Hold until #5 closes: waits for acme/demo#5 to merge"
                    )),
                    ..order()
                }),
                Work::Stop {
                    item: item_id(ITEM),
                    id: "fake-acme-demo-15".to_owned(),
                    then: None,
                },
            ]
        );
        let next = patch.state.unwrap();
        let worker = worker_of(&next, ITEM);
        assert_eq!(worker.state, WorkerState::Done);
        assert!(worker.held);
        assert_eq!(worker.session_id.as_deref(), Some("session-acme-demo-15"));
        assert_eq!(
            next.items[&item_id(ITEM)].class_before_hold,
            Some(Class::Todo)
        );
    }

    /// The held Item On Hold until #5, and the inbox with the Yes taken.
    fn on_hold() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
        let (state, mut inbox, qid) = proposed_for_5();
        let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
        inbox.extend(yes.inbox);
        let held = apply_at(&yes.state.unwrap(), &inbox, &held_with(all_sent()))
            .unwrap()
            .state
            .unwrap();
        assert_eq!(
            held.items[&item_id(ITEM)].next.as_deref(),
            Some("On Hold until #5")
        );
        (held, inbox)
    }

    /// Second review of 3B Task 8: a continue Yes before a resumed Run's Board commit
    /// would send a resume nothing reads, and the commit's `orphans` the same one again:
    /// two `--resume`. It waits, and once the commit landed it is one resume.
    #[test]
    fn a_continue_yes_waits_for_a_resumed_runs_board_commit() {
        let (held, inbox) = on_hold();
        let (asking, qid) = continue_asked(held);
        let (doc_id, yes) = answer_to(&asking, &qid, "Yes");

        assert_eq!(take_awaited(&asking, &inbox, &doc_id, &yes), None);

        let patch = taken_patch(&asking, &inbox, &doc_id, &yes);
        let resumes = patch
            .work
            .iter()
            .filter(|work| matches!(work, Work::Resume { .. }))
            .count();
        assert_eq!(resumes, 1);
    }

    /// 2C-U13 with 2B-U1's queue: a message to the held Worker waits, untaken, and goes
    /// with the continue text in the one resume.
    #[test]
    fn a_message_to_a_held_worker_waits_for_the_continuation() {
        let (held, mut inbox) = on_hold();
        let (message_id, message): (InboxId, InboxDoc) = (
            id("1793534400500-message-m"),
            serde_json::from_value(json!({
                "kind": "message", "item": ITEM, "text": "Use the new token.",
                "attachments": [], "at": NOW, "doneAt": null, "note": null
            }))
            .unwrap(),
        );
        inbox.insert(message_id.clone(), message.clone());

        let taking = in_context(&now(), &[], |ctx| {
            take(
                &held,
                &inbox,
                &message_id,
                &message,
                ctx,
                BoardCommit::Landed,
            )
        });
        assert!(taking.is_none(), "it waits, untaken: {taking:?}");

        let (asking, qid) = continue_asked(held);
        let (_, patch) = answered(&asking, &inbox, &qid, "Yes", false);
        let [Work::Resume { docs, .. }] = patch.work.as_slice() else {
            panic!("{:?}", patch.work);
        };
        assert_eq!(docs, &vec![message_id.clone()]);
        assert_eq!(
            note_of_any(&patch.inbox[&message_id]),
            Some("resumed gh-15")
        );
    }

    /// Without a held Worker (a `dependsOn` hold before any start), 1b's path: `todo`,
    /// no resume.
    #[test]
    fn continue_yes_without_a_held_worker_starts_a_new_one_as_in_1b() {
        let (mut state, inbox) = holding();
        let all = apply_at(&state, &inbox, &held_with(all_sent())).unwrap();
        state = all.state.unwrap();
        let (asking, qid) = continue_asked(state);

        let (_, patch) = answered(&asking, &inbox, &qid, "Yes", false);

        assert!(resumes(&patch).is_empty(), "{:?}", patch.work);
        let next = patch.state.unwrap();
        assert_eq!(next.items[&item_id(ITEM)].class, Class::Todo);
    }

    /// The same, with the blocker closed between the Yes and its writes: the hold is off,
    /// and the held Worker is asked to continue, never replaced by a new one.
    #[test]
    fn a_release_before_the_writes_asks_to_continue_the_held_worker() {
        let (state, mut inbox, qid) = proposed_for_5();
        let (_, yes) = answered(&state, &inbox, &qid, "Yes", false);
        inbox.extend(yes.inbox);
        let closed = HoldWrites {
            closed: vec![issue_key("acme/demo", 5)],
            ..HoldWrites::default()
        };

        let patch = apply_at(&yes.state.unwrap(), &inbox, &held_with(closed)).unwrap();

        assert!(dispatches(&patch).is_empty(), "{:?}", patch.work);
        let [again] = patch.asked.as_slice() else {
            panic!("{patch:?}");
        };
        let next = patch.state.unwrap();
        assert!(is_continue(&next.questions[again]));
        let item = &next.items[&item_id(ITEM)];
        assert_eq!((item.class, item.next.as_deref()), (Class::Blocked, None));
        let (_, go) = answered(&next, &inbox, again, "Yes", false);
        assert_eq!(resumes(&go).len(), 1, "{:?}", go.work);
        assert_eq!(go.state.unwrap().items[&item_id(ITEM)].class, Class::Todo);
    }

    /// 2C-U12 under the write guard (2C-U5): the Yes still blocks the Item, with the
    /// "would …" lines for the new issue in acme/api and its link.
    #[test]
    fn under_the_guard_yes_writes_would_open_an_issue() {
        let (state, inbox) = running();
        let checking = blocked_on(&state, &inbox, AUTH).state.unwrap();
        let found = result(
            START,
            WorkOutcome::Blockers {
                item: item_id(ITEM),
                source: BlockerSource::Worker("the auth service returns 500 on login".to_owned()),
                open: Ok(Vec::new()),
                open_in: Some(RepoName::new("acme/api").unwrap()),
                unreadable: None,
            },
        );
        let asked = apply_at(&checking, &inbox, &found).unwrap();
        let qid = asked.asked[0].clone();
        let (_, yes) = answered(&asked.state.unwrap(), &inbox, &qid, "Yes", true);
        let Some(Work::Hold(order)) = yes.work.first() else {
            panic!("{:?}", yes.work);
        };
        assert_eq!(
            order.new_issue.as_ref().map(|new| new.title.as_str()),
            Some("Blocks acme/demo#15: the auth service returns 500 on login")
        );
        let mut inbox = inbox;
        inbox.extend(yes.inbox);
        let api = RepoName::new("acme/api").unwrap();
        let guarded = HoldWrites {
            opened: Some((api, Ok(Opened::Guarded))),
            linked: vec![(issue_key("acme/api", 0), Ok(WriteOutcome::Guarded))],
            moved: Some(moved(HoldOutcome::Guarded)),
            commented: Some(Ok(WriteOutcome::Guarded)),
            ..HoldWrites::default()
        };

        let next = apply_at(&yes.state.unwrap(), &inbox, &held_with(guarded))
            .unwrap()
            .state
            .unwrap();

        for line in [
            "would open an issue in acme/api",
            "would link the new issue",
        ] {
            assert!(lines(&next).contains(&line.to_owned()), "{line}");
        }
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(
            (item.class, item.next.as_deref()),
            (
                Class::Blocked,
                Some("On Hold until a new issue in acme/api")
            )
        );
        assert!(worker_of(&next, ITEM).held);
    }

    /// Issue #151: the issue a Yes opens in another repository is the Worker's own draft
    /// (its title and its body, above its `BLOCKED:` line), never Jarvis's status note; the
    /// card shows it before anything is filed.
    #[test]
    fn a_workers_issue_draft_is_what_the_yes_opens_in_the_other_repository() {
        let (state, inbox) = running();
        let message = "I wrote the issue.\n\nNew issue:\nTitle: GET /country answers 501\n\n## Cause\n\n`src/country.rs:42` returns `NotImplemented`.\n\nBLOCKED: #15 waits for GET /country | repo: acme/api";
        let checking = blocked_on(&state, &inbox, message).state.unwrap();
        let found = result(
            START,
            WorkOutcome::Blockers {
                item: item_id(ITEM),
                source: BlockerSource::Worker("#15 waits for GET /country".to_owned()),
                open: Ok(Vec::new()),
                open_in: Some(RepoName::new("acme/api").unwrap()),
                unreadable: None,
            },
        );
        let asked = apply_at(&checking, &inbox, &found).unwrap();
        let qid = asked.asked[0].clone();
        let asked_state = asked.state.unwrap();
        let Question::Confirm { evidence, .. } = &asked_state.questions[&qid] else {
            panic!("{:?}", asked_state.questions[&qid]);
        };
        assert!(
            evidence.contains("Issue to open: GET /country answers 501"),
            "{evidence}"
        );

        let (_, yes) = answered(&asked_state, &inbox, &qid, "Yes", false);

        let Some(Work::Hold(order)) = yes.work.first() else {
            panic!("{:?}", yes.work);
        };
        let new = order.new_issue.as_ref().unwrap();
        assert_eq!(new.title, "GET /country answers 501");
        assert!(new.body.starts_with("## Cause\n\n`src/country.rs:42`"));
        assert!(new.body.contains("Found by the Worker on acme/demo#15."));
    }

    /// A Worker's blocker that did not read: the proposal is not asked; the line goes
    /// as a No does (Sonnet: the escalation).
    #[test]
    fn a_blocker_that_does_not_read_goes_the_2a_path() {
        let (state, inbox) = running();
        let checking = blocked_on(&state, &inbox, AUTH).state.unwrap();
        let failed = result(
            START,
            WorkOutcome::Blockers {
                item: item_id(ITEM),
                source: BlockerSource::Worker("the auth service returns 500 on login".to_owned()),
                open: Err("GitHub did not answer".to_owned()),
                open_in: None,
                unreadable: None,
            },
        );

        let patch = apply_at(&checking, &inbox, &failed).unwrap();

        assert_eq!(patch.asked, Vec::<QuestionId>::new());
        let (_, then) = stop_of(&patch);
        assert!(
            matches!(then, Some(Work::Dispatch { kind: StartKind::Escalation { reason }, .. })
            if reason == "the auth service returns 500 on login")
        );
        assert!(
            lines(&patch.state.unwrap())
                .contains(&"could not read the blocker: GitHub did not answer".to_owned())
        );
    }

    /// 2C-U13: the continue Yes resumes the held Worker on its session (no flag, the
    /// continue text), counts no start, and starts no new Worker.
    #[test]
    fn continue_yes_resumes_the_held_worker_without_a_start() {
        let (held, inbox) = on_hold();
        let (asking, qid) = continue_asked(held);

        let (doc_id, patch) = answered(&asking, &inbox, &qid, "Yes", false);

        assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
        assert_eq!(
            patch.work,
            vec![Work::Resume {
                item: item_id(ITEM),
                session_id: "session-acme-demo-15".to_owned(),
                text: "The blockers #5 are closed: continue your work on this branch.".to_owned(),
                since: Some(u64::try_from(now().epoch_millis()).unwrap()),
                rule: None,
                docs: Vec::new(),
                orphan: false,
            }]
        );
        let next = patch.state.unwrap();
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(item.class, Class::Todo);
        let worker = worker_of(&next, ITEM);
        assert_eq!(worker.state, WorkerState::Working);
        assert!(!worker.held && worker.delivered);
    }

    /// The controller's case: every blocker the Worker's proposal names closed before
    /// the Yes. The Yes is superseded, and the Worker is held and asked to continue at
    /// once; that Yes resumes it, no start counted.
    #[test]
    fn blockers_closed_before_the_yes_ask_to_continue_the_held_worker() {
        let (mut state, inbox, qid) = proposed_for_5();
        put(
            &mut state,
            item_id("acme-demo-5"),
            examples::item("acme/demo", 5, "done"),
        );

        let (doc_id, yes) = answered(&state, &inbox, &qid, "Yes", false);

        assert_eq!(note_of_any(&yes.inbox[&doc_id]), Some(SUPERSEDED));
        assert!(!yes.work.iter().any(|work| matches!(work, Work::Hold(_))));
        let [again] = yes.asked.as_slice() else {
            panic!("{yes:?}");
        };
        let asking = yes.state.unwrap();
        assert!(is_continue(&asking.questions[again]));
        assert!(worker_of(&asking, ITEM).held);
        let mut inbox = inbox;
        inbox.extend(yes.inbox);

        let (_, go) = answered(&asking, &inbox, again, "Yes", false);

        assert_eq!(resumes(&go).len(), 1, "{:?}", go.work);
        assert!(
            !go.work
                .iter()
                .any(|work| matches!(work, Work::Dispatch { .. }))
        );
        let next = go.state.unwrap();
        assert_eq!(next.items[&item_id(ITEM)].class, Class::Todo);
    }
}

#[test]
fn retry_resends_only_the_failed_link() {
    let (state, inbox) = holding();
    let writes = HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Err("refused".to_owned()))],
        ..all_sent()
    };
    let failed = apply_at(&state, &inbox, &held_with(writes))
        .unwrap()
        .state
        .unwrap();

    let patch = retried(&failed, &inbox);

    assert_eq!(
        patch.work,
        vec![Work::Hold(HoldOrder {
            card: false,
            draft: None,
            ..order()
        })]
    );
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(PUTTING_ON_HOLD)
    );
    // Once all landed, `retry` sends nothing: never a second comment.
    let mut inbox = inbox;
    inbox.extend(patch.inbox);
    let linked = HoldWrites {
        linked: vec![(issue_key("acme/demo", 5), Ok(WriteOutcome::Sent))],
        ..HoldWrites::default()
    };
    let done = apply_at(&next, &inbox, &held_with(linked))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        done.items[&item_id(ITEM)].next.as_deref(),
        Some("On Hold until #5"),
        "the move and comment landed before"
    );
    let (doc_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&done, &inbox, &doc_id, &retry);
    assert_eq!(note_of_any(&again.inbox[&doc_id]), Some(IS_ON_HOLD));
    assert_eq!(again.work, Vec::<Work>::new());
}
