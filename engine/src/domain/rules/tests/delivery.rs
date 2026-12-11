use super::*;
use crate::domain::commands::ITEM_SKIPPED;
use crate::domain::dispatch::Held;
use crate::domain::item::PendingWork;
use crate::domain::relay::{
    NO_WORKER_NO_BRANCH, new_agent, resumed as resumed_note, sent_to, waits_for_turn,
};

const ITEM: &str = "acme-demo-15";
const MESSAGE: &str = "1793534400500-message-m";
/// The Worker's `READY:` tail, which published PR #151 (P1 Task 10).
const PR: &str = READY_TAIL;

fn gh15() -> WorkerName {
    WorkerName::new("gh-15").unwrap()
}

/// acme-demo-15's Worker blocked on its `QUESTION:`, and that Question's id.
fn asked() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = running();
    let patch = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap();
    let qid = patch.asked[0].clone();
    (patch.state.unwrap(), inbox, qid)
}

fn message(id_text: &str, text: &str, at: &str) -> (InboxId, InboxDoc) {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "message", "item": ITEM, "text": text, "attachments": [],
        "at": at, "doneAt": null, "note": null
    }))
    .unwrap();
    (id(id_text), doc)
}

fn note_of_doc(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::Answer { note, .. }
        | InboxDoc::Message { note, .. }
        | InboxDoc::Command { note, .. } => note.as_deref(),
        _ => Some("another kind"),
    }
}

/// The take of `doc` against `state` with `doc` in `inbox`: the patch, and the inbox
/// with it.
fn taking(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
) -> Option<Taking> {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    in_context(&now(), &[], |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    })
}

/// The Resume a patch's work makes, after its Stop or alone.
fn resume_of(patch: &Patch) -> Option<&Work> {
    patch.work.iter().find_map(|work| match work {
        Work::Stop { then, .. } => then.as_deref(),
        Work::Resume { .. } => Some(work),
        _ => None,
    })
}

fn docs_of(work: Option<&Work>) -> Vec<&str> {
    match work {
        Some(Work::Resume { docs, .. }) => docs.iter().map(InboxId::as_str).collect(),
        _ => Vec::new(),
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
fn an_answer_to_a_blocked_workers_question_asks_a_fresh_row_read() {
    let (state, inbox, qid) = asked();
    let (doc_id, answer) = answer_to(&state, &qid, "the new one");

    let patch = taken_patch(&state, &inbox, &doc_id, &answer);

    assert!(patch.inbox.is_empty(), "the answer stays untaken");
    assert_eq!(
        patch.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
}

/// Issue #62: a Worker's yes or no (`| options: Yes / No`, or a proposal's verb with no marker)
/// asks a `choice` of Yes and No with its recommendation; the user's Yes, or own text, waits for
/// the Worker as a text answer does, and the Item waits for the answer.
#[test]
fn a_workers_yes_or_no_asks_yes_and_no_and_its_answer_goes_to_the_worker() {
    for (text, why) in [
        (
            "QUESTION: Add the index? | options: Yes / No | recommended: Yes",
            None,
        ),
        (
            "QUESTION: File the issue and mark #15 as blocked by it? | recommended: yes, it is drafted",
            Some("It is drafted"),
        ),
    ] {
        let (state, inbox) = running();
        let patch = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();
        let qid = patch.asked[0].clone();
        let next = patch.state.unwrap();
        let Question::Choice {
            options,
            recommended,
            why: said,
            evidence,
            ..
        } = &next.questions[&qid]
        else {
            panic!("{text}: a choice, not {:?}", next.questions[&qid]);
        };
        assert_eq!(options, &["Yes", "No"], "{text}");
        assert_eq!(recommended.as_deref(), Some("Yes"), "{text}");
        assert_eq!(said.as_deref(), why, "{text}");
        assert_eq!(evidence, "asked by worker gh-15", "{text}");
        let item = &next.items[&item_id(ITEM)];
        assert_eq!(item.next.as_deref(), Some(WAITS_FOR_ANSWER), "{text}");
        assert_eq!(worker_of(&next, ITEM).state, WorkerState::Blocked, "{text}");

        for said in ["Yes", "Only after the review"] {
            let (doc_id, answer) = answer_to(&next, &qid, said);
            let taken = taken_patch(&next, &inbox, &doc_id, &answer);
            assert!(taken.inbox.is_empty(), "{said}: the answer stays untaken");
            assert_eq!(
                taken.work,
                vec![Work::Tail {
                    item: item_id(ITEM)
                }],
                "{said}"
            );
        }
    }
}

#[test]
fn an_answer_while_the_worker_works_waits_for_its_turn_with_the_next_line() {
    let (mut state, inbox, qid) = asked();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let (doc_id, answer) = answer_to(&state, &qid, "the new one");

    let patch = taken_patch(&state, &inbox, &doc_id, &answer);

    assert!(patch.inbox.is_empty(), "the answer stays untaken");
    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(waits_for_turn(&gh15()).as_str())
    );
    // Taken again (the actor's `take_waiting`): nothing new to commit.
    let mut again = inbox.clone();
    again.insert(doc_id.clone(), answer.clone());
    assert_eq!(
        in_context(&now(), &[], |ctx| take(
            &next,
            &again,
            &doc_id,
            &answer,
            ctx,
            BoardCommit::Landed
        )),
        None
    );
}

#[test]
fn a_clarify_delivers_nothing() {
    let (state, inbox, qid) = asked();
    let (doc_id, answer) = answer_to(&state, &qid, "I need to think");
    let mut value = serde_json::to_value(&answer).unwrap();
    value["clarify"] = json!(true);
    let clarify: InboxDoc = serde_json::from_value(value).unwrap();

    let patch = taken_patch(&state, &inbox, &doc_id, &clarify);

    assert_eq!(note_of_doc(&patch.inbox[&doc_id]), None);
    assert_eq!(patch.work, Vec::<Work>::new());
    assert_eq!(patch.state, None, "the Worker stays blocked");
}

/// Issue #79: a Worker's question about a fact it can read (the maintainer's question of
/// 2026-12-02) goes back to the Worker one time, with no card; asked again right after, it
/// asks the user, and the card shows what the Worker checked.
#[test]
fn a_question_about_a_fact_goes_back_to_the_worker_once_then_asks_the_user() {
    const FACT: &str = "Is the fix of #12 on the default branch already?";
    let (state, inbox) = running();
    let patch = apply_at(
        &state,
        &inbox,
        &polled(
            ended_row(),
            &format!("QUESTION: {FACT} | options: Yes / No | recommended: No"),
            None,
        ),
    )
    .unwrap();
    assert!(patch.asked.is_empty(), "no card: {:?}", patch.asked);
    let Some(Work::Resume { text, .. }) = resume_of(&patch) else {
        panic!("a resume, not {:?}", patch.work);
    };
    assert!(text.starts_with("read: "), "{text}");
    assert!(text.contains(FACT), "{text}");
    let next = patch.state.unwrap();
    assert_eq!(next.questions, state.questions, "no new Question");
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Working);
    assert!(
        lines(&next).contains(&format!("question sent back to read: {FACT}")),
        "{:?}",
        lines(&next)
    );

    // The resume lands; the Worker read it and asks again: the user gets the card, with what
    // it checked.
    let next = apply_at(
        &next,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let checked = "git log origin/main shows no commit that names #12";
    let again = apply_at(
        &next,
        &inbox,
        &polled(
            ended_row(),
            &format!("QUESTION: {FACT} | options: Yes / No | recommended: No | checked: {checked}"),
            None,
        ),
    )
    .unwrap();
    let qid = again.asked[0].clone();
    let after = again.state.unwrap();
    let Question::Choice { evidence, .. } = &after.questions[&qid] else {
        panic!("a choice");
    };
    assert_eq!(
        evidence,
        &format!("asked by worker gh-15. Checked: {checked}")
    );
    assert_eq!(
        after.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
}

#[test]
fn the_queue_is_delivered_after_the_result_rule_as_one_resume_and_each_doc_noted() {
    let (state, mut inbox, qid) = asked();
    let (answer_id, answer) = answer_to(&state, &qid, "the new one");
    inbox.insert(answer_id.clone(), answer);
    let (message_id, message) =
        message(MESSAGE, "Use the audit schema.", "2026-11-01T12:00:01.000Z");
    inbox.insert(message_id.clone(), message);

    // The same ended tail again: nothing new, and the queue is delivered.
    let patch = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap();

    let (stopped, _) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15");
    let resume = resume_of(&patch);
    assert!(
        matches!(resume, Some(Work::Resume { text, rule: None, .. }) if text.is_empty()),
        "{resume:?}"
    );
    assert_eq!(
        docs_of(resume),
        vec![answer_id.as_str(), message_id.as_str()]
    );
    assert_eq!(patch.work.len(), 1, "one stop and one resume");
    for doc in [&answer_id, &message_id] {
        assert_eq!(
            note_of_doc(&patch.inbox[doc]),
            Some(sent_to(&gh15()).as_str())
        );
    }
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
    assert!(matches!(
        &worker.pending,
        Some(PendingWork::Resume { docs, .. }) if docs.len() == 2
    ));
    assert_eq!(next.items[&item_id(ITEM)].next.as_deref(), Some(""));
    assert!(
        next.questions.contains_key(&qid),
        "the answered Question stays"
    );
}

/// A done Worker with the PR tail read again, and a message queued.
fn done_with_a_message() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = running();
    let state = ready_and_published(&state, &inbox, 151);
    let (message_id, message) = message(MESSAGE, "Add a changelog line.", NOW);
    inbox.insert(message_id, message);
    (state, inbox)
}

#[test]
fn a_delivery_to_a_done_worker_is_noted_resumed_and_the_item_stays_in_review() {
    let (state, inbox) = done_with_a_message();
    let (message_id, message) = (id(MESSAGE), inbox[&id(MESSAGE)].clone());
    let mut without = inbox.clone();
    without.remove(&message_id);
    let take = taking(&state, &without, &message_id, &message);
    let Some(Taking::Taken(asks)) = take else {
        panic!("{take:?}")
    };
    assert!(asks.inbox.is_empty(), "the message waits for the row read");
    assert_eq!(
        asks.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );

    let patch = apply_at(&state, &inbox, &polled(ended_row(), PR, None)).unwrap();

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(resumed_note(&gh15()).as_str())
    );
    assert_eq!(docs_of(resume_of(&patch)), vec![MESSAGE]);
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].class, Class::InReview);
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Working);
    assert_eq!(
        lines(&next),
        lines(&state),
        "no history line for the delivery"
    );
}

/// The delivery to acme-demo-15's done Worker (its PR open) in flight: the state with
/// its Stop and that Stop's Resume, and the inbox with the message taken.
fn delivering() -> (HudState, BTreeMap<InboxId, InboxDoc>, Work) {
    let (state, mut inbox) = done_with_a_message();
    let patch = apply_at(&state, &inbox, &polled(ended_row(), PR, None)).unwrap();
    let (_, then) = stop_of(&patch);
    let then = then.unwrap().clone();
    inbox.extend(patch.inbox);
    (patch.state.unwrap(), inbox, then)
}

/// Asserts the Run's in-review acme-demo-15 kept its Class, PR and a `failed` Worker
/// with `next` `line`, and that a poll's board that reads its issue `todo` keeps it
/// in review (Bug A): no second Worker is dispatched.
fn kept_in_review(
    after: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    id: Option<&str>,
    line: &str,
) {
    let item = &after.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview);
    assert!(item.pr.is_some());
    assert_eq!(item.next.as_deref(), Some(line));
    assert_eq!(lines(after).last().map(String::as_str), Some(line));
    let worker = worker_of(after, ITEM);
    assert_eq!(
        (worker.state, worker.id.as_deref(), &worker.pending),
        (WorkerState::Failed, id, &None)
    );
    assert!(!worker.delivered);
    let mut read = change(vec![row("acme/demo", 15)]);
    read.changed.insert(item_id(ITEM));
    let patch = changed(after, inbox, read);
    let carried = patch.state.as_ref().unwrap_or(after);
    assert_eq!(carried.items[&item_id(ITEM)].class, Class::InReview);
    assert!(carried.items[&item_id(ITEM)].pr.is_some());
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })),
        "{:?}",
        patch.work
    );
}

/// Final review C1: a resume to an in-review Item's Worker that fails keeps the Worker
/// (`failed`) and the Class, so a poll that reads the issue `todo` keeps its PR, and
/// a later message resumes it again (Ruling 2B-U4).
#[test]
fn a_failed_resume_of_an_in_review_worker_keeps_it_its_class_and_its_pr() {
    let (state, inbox, _) = delivering();
    let failed = worker_result(
        ITEM,
        WorkerEvent::StartFailed {
            reason: "the resume failed: no row".to_owned(),
        },
    );

    let after = apply_at(&state, &inbox, &failed).unwrap().state.unwrap();

    kept_in_review(
        &after,
        &inbox,
        Some("fake-acme-demo-15"),
        "worker could not start: the resume failed: no row",
    );
    let (again_id, again) = message("1793534400501-message-n", "Try once more.", NOW);
    let take = taking(&after, &inbox, &again_id, &again);
    let Some(Taking::Taken(asks)) = take else {
        panic!("{take:?}")
    };
    assert_eq!(
        asks.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
}

/// Final review C1: a stop before a resume to an in-review Item's Worker that is not
/// confirmed keeps the Worker under its id and the Class.
#[test]
fn a_failed_stop_before_a_resume_of_an_in_review_worker_keeps_it_in_review() {
    let (state, inbox, then) = delivering();
    let failed = worker_result(
        ITEM,
        WorkerEvent::StopFailed {
            id: "fake-acme-demo-15".to_owned(),
            reason: "its row still shows a live process after 10 s".to_owned(),
            then: Some(Box::new(then)),
        },
    );

    let after = apply_at(&state, &inbox, &failed).unwrap().state.unwrap();

    kept_in_review(
        &after,
        &inbox,
        Some("fake-acme-demo-15"),
        "worker could not stop: its row still shows a live process after 10 s",
    );
}

/// Final review M3: a message queued for a Worker whose start is in flight keeps the
/// Item's "waits for gh-15's turn to end" when the start lands.
#[test]
fn a_start_that_lands_keeps_the_line_of_a_queued_message() {
    let (state, mut inbox) = dispatched_state();
    let (message_id, message) = message(MESSAGE, "Use the audit schema.", NOW);
    let take = taking(&state, &inbox, &message_id, &message);
    let Some(Taking::Taken(queued)) = take else {
        panic!("{take:?}")
    };
    let line = waits_for_turn(&gh15());
    let waiting = queued.state.unwrap();
    assert_eq!(
        waiting.items[&item_id(ITEM)].next.as_deref(),
        Some(line.as_str())
    );
    inbox.insert(message_id, message);

    let landed = apply_at(&waiting, &inbox, &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        landed.items[&item_id(ITEM)].next.as_deref(),
        Some(line.as_str())
    );
    let (bare, _) = dispatched_state();
    let alone = apply_at(&bare, &inbox_without(&inbox), &started(ITEM, false))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(alone.items[&item_id(ITEM)].next, None, "no queue: cleared");
}

/// `inbox` without its messages.
fn inbox_without(inbox: &BTreeMap<InboxId, InboxDoc>) -> BTreeMap<InboxId, InboxDoc> {
    inbox
        .iter()
        .filter(|(_, doc)| !matches!(doc, InboxDoc::Message { .. }))
        .map(|(id, doc)| (id.clone(), doc.clone()))
        .collect()
}

/// Final review M5: a message to a `failed` Worker whose row still waits on a call
/// stays queued with the Item's "waits for gh-15's turn to end".
#[test]
fn a_message_to_a_failed_worker_held_on_a_call_says_it_waits_for_its_turn() {
    let (mut state, mut inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: nothing".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    let (message_id, message) = message(MESSAGE, "Try the other schema.", NOW);
    inbox.insert(message_id.clone(), message);
    let call = json!({"tool": "Bash", "input": {"command": "make test"}, "cwd": null});

    let patch = apply_at(
        &state,
        &inbox,
        &polled(
            row_of("blocked", Some("waiting"), Some("input needed")),
            "Needs make.",
            Some(call.clone()),
        ),
    )
    .unwrap();

    assert!(patch.inbox.is_empty(), "the message stays queued");
    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(waits_for_turn(&gh15()).as_str())
    );
    assert_eq!(
        apply_at(
            &next,
            &inbox,
            &polled(
                row_of("blocked", Some("waiting"), Some("input needed")),
                "Needs make.",
                Some(call),
            ),
        ),
        None,
        "once"
    );
}

/// Ruling 2B-U12: a `failed` Worker (it failed twice, `resumed` set) that a message
/// resumed gets the resume once again, as on a fresh start: its first reply with no
/// result line resumes it with `CONTINUE`, and only a second fails it.
#[test]
fn a_failed_worker_resumed_by_a_message_gets_the_resume_once_again() {
    let (mut state, mut inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: nothing".to_owned());
    let worker = item.worker.as_mut().unwrap();
    worker.state = WorkerState::Failed;
    worker.resumed = true;
    worker.last_result = Some(TextHash::of_text("nothing"));
    let (message_id, message) = message(MESSAGE, "Try the other schema.", NOW);
    inbox.insert(message_id.clone(), message);
    let delivered = apply_at(&state, &inbox, &polled(stopped_row(), "nothing", None)).unwrap();
    inbox.extend(delivered.inbox);
    let delivered = delivered.state.unwrap();
    assert!(!worker_of(&delivered, ITEM).resumed, "the mark is cleared");
    let copy = apply_at(
        &delivered,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let first = apply_at(&copy, &inbox, &polled(ended_row(), "Looked at it.", None)).unwrap();

    let resume = resume_of(&first);
    assert!(
        matches!(resume, Some(Work::Resume { text, .. }) if text == crate::domain::worker::CONTINUE),
        "{:?}",
        first.work
    );
    let once = first.state.unwrap();
    assert_eq!(worker_of(&once, ITEM).state, WorkerState::Working);
    let again = apply_at(
        &once,
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let second = apply_at(&again, &inbox, &polled(ended_row(), "Still looking.", None))
        .unwrap()
        .state
        .unwrap();
    // The second no-result turn is a FAIL `stalled` (Task 6c), its line written.
    let item = &second.items[&item_id(ITEM)];
    assert_eq!(
        item.route
            .as_ref()
            .and_then(|route| route.pending())
            .map(crate::domain::routing::PendingEscalation::trigger),
        Some(crate::domain::routing::Trigger::Stalled)
    );
    assert_eq!(
        lines_of(&second, ITEM, "worker failed twice: Still looking."),
        1
    );
}

#[test]
fn a_message_to_a_failed_worker_resumes_it_with_the_line_and_keeps_the_class() {
    let (mut state, mut inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some("worker failed twice: nothing".to_owned());
    item.worker.as_mut().unwrap().state = WorkerState::Failed;
    let (message_id, message) = message(MESSAGE, "Try the other schema.", NOW);
    let take = taking(&state, &inbox, &message_id, &message);
    let Some(Taking::Taken(asks)) = take else {
        panic!("{take:?}")
    };
    assert_eq!(
        asks.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
    inbox.insert(message_id.clone(), message);

    let patch = apply_at(&state, &inbox, &polled(stopped_row(), "nothing", None)).unwrap();

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(resumed_note(&gh15()).as_str())
    );
    assert!(matches!(patch.work.as_slice(), [Work::Resume { .. }]));
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].class, Class::Blocked);
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Working);
    assert_eq!(
        lines(&next).last().map(String::as_str),
        Some(resumed_note(&gh15()).as_str())
    );
}

#[test]
fn a_qa_end_holds_the_queue_for_the_qa_relay() {
    let (state, mut inbox) = serving_qa();
    let (message_id, message) = message(MESSAGE, "Also check the empty list.", NOW);
    inbox.insert(message_id.clone(), message);
    let qa = "Ready.\nQA: http://127.0.0.1:4110/audit @ 4f2c1ab";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), qa, None)).unwrap();

    assert!(!patch.inbox.contains_key(&message_id), "the message waits");
    assert_eq!(resume_of(&patch), None);
    let blocked = patch.state.unwrap();
    // The same `QA:` tail read again (a Tail after the message): still held.
    assert_eq!(
        apply_at(&blocked, &inbox, &polled(ended_row(), qa, None)),
        None
    );
}

#[test]
fn the_turn_after_a_delivery_writes_the_workers_line() {
    let (state, mut inbox) = running();
    let (message_id, message) = message(MESSAGE, "Add a changelog line.", NOW);
    inbox.insert(message_id, message);
    let delivered = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap();
    let mut inbox = inbox.clone();
    inbox.extend(delivered.inbox);
    let resumed = apply_at(
        &delivered.state.unwrap(),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let patch = apply_at(&resumed, &inbox, &polled(ended_row(), PR, None)).unwrap();

    let next = patch.state.unwrap();
    assert!(
        lines(&next).contains(&"gh-15: READY: 4f2c1ab".to_owned()),
        "{:?}",
        lines(&next)
    );
    assert!(!worker_of(&next, ITEM).delivered);
}

/// acme-demo-15 in review with no Worker session, its rating's resume branch `branch`.
fn in_review(branch: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker = None;
    item.class = Class::InReview;
    item.rating.as_mut().unwrap().resume_branch = branch.to_owned();
    (state, inbox)
}

/// Review of 3B Task 8: a message's start on a resumed Run waits for the Board commit,
/// whose `orphans` would run the same start again.
#[test]
fn a_message_waits_for_a_resumed_runs_board_commit() {
    let (mut state, inbox) = in_review("fix/audit-15");
    state.workspace.last_mut().unwrap().boarded = true;
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let taking = in_context(&now(), &[], |ctx| {
        take(
            &state,
            &inbox,
            &message_id,
            &message,
            ctx,
            BoardCommit::Awaited,
        )
    });

    assert_eq!(taking, None);
}

/// Re-review of the Task 9 fixes, minor 4: an Item that waits on its On Hold step (its
/// writes checked after a restart, which the carry keeps over an `in-review` row)
/// starts no branch Worker for a message.
#[test]
fn a_message_during_the_on_hold_step_starts_no_branch_worker() {
    let (mut state, inbox) = in_review("fix/audit-15");
    state.items.get_mut(&item_id(ITEM)).unwrap().next =
        Some(crate::domain::hold::HOLD_CHECKING.to_owned());
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })),
        "{:?}",
        patch.work
    );
    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(crate::domain::hold::WAITS_ON_HOLD_STEP)
    );
}

/// `in_review` on PR #31 (not its own), with a taken `otherPRs` of `value`.
fn on_anothers_pr(value: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = in_review("fix/audit-15");
    state.items.get_mut(&item_id(ITEM)).unwrap().pr = Some(crate::domain::item::Pr::opened(31));
    crate::domain::examples::set_flows(&mut inbox, "acme/demo", json!({"otherPRs": value}));
    (flows_set_before_the_start(&state, &inbox), inbox)
}

/// Final review M3 (the controller's ruling): a message starts no Worker on another's
/// PR branch under `showOnly` or `mergeOnly`, as `retry` starts none since Task 7; it is
/// taken with what the setting says.
#[test]
fn a_message_starts_no_worker_on_anothers_pr_under_its_setting() {
    for (value, note) in [
        ("mergeOnly", "no Worker on another's PR under mergeOnly"),
        ("showOnly", "no Worker on another's PR under showOnly"),
    ] {
        let (state, inbox) = on_anothers_pr(value);
        let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

        let patch = taken_patch(&state, &inbox, &message_id, &message);

        assert_eq!(note_of_doc(&patch.inbox[&message_id]), Some(note));
        assert_eq!(patch.work, Vec::<Work>::new(), "{value}");
    }
}

/// The Item's own PR takes it whatever the setting, and `follow` takes another's.
#[test]
fn a_message_starts_a_worker_on_its_own_pr_under_merge_only() {
    let (mut state, inbox) = on_anothers_pr("mergeOnly");
    state.items.get_mut(&item_id(ITEM)).unwrap().add_line(
        &now(),
        "PR #31 opened: https://github.com/acme/demo/pull/31".to_owned(),
    );
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(dispatches(&patch), [ITEM]);

    let (state, inbox) = on_anothers_pr("follow");
    let patch = taken_patch(&state, &inbox, &message_id, &message);
    assert_eq!(dispatches(&patch), [ITEM]);
}

/// A message to a live Worker stays: the setting decides a new Worker only.
#[test]
fn a_message_to_a_live_worker_stays_under_merge_only() {
    let (mut state, inbox) = on_anothers_pr("mergeOnly");
    let (running, _) = running();
    state.items.get_mut(&item_id(ITEM)).unwrap().worker =
        running.items[&item_id(ITEM)].worker.clone();
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(
        patch.inbox.get(&message_id),
        None,
        "queued for it, untaken: {:?}",
        patch.inbox
    );
}

/// A branch with no PR is no row a gate lists: past the first Yes it starts, as
/// `a_branch_message_before_the_gate_starts_after_its_yes` runs it end to end.
#[test]
fn a_message_on_a_branch_with_no_pr_waits_for_no_later_gate() {
    let (mut state, inbox) = in_review("fix/audit-15");
    for question in state.questions.values_mut() {
        if let Question::Confirm { items, .. } = question {
            *items = Some(vec![item_id("acme-demo-16")]);
        }
    }
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(dispatches(&patch), [ITEM]);
}

/// A row a gate left out, or still decides, takes no new Worker: the gate's line.
#[test]
fn a_message_starts_no_worker_on_a_row_a_gate_holds() {
    let (mut state, mut inbox) = in_review("fix/audit-15");
    state.items.get_mut(&item_id(ITEM)).unwrap().pr = Some(crate::domain::item::Pr::opened(31));
    for doc in inbox.values_mut() {
        if let InboxDoc::Answer {
            question, left_out, ..
        } = doc
            && question.as_str().starts_with("b1-")
        {
            *left_out = vec![item_id(ITEM)];
        }
    }
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);
    let patch = taken_patch(&state, &inbox, &message_id, &message);
    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(crate::domain::start_card::LEFT_OUT)
    );
    assert_eq!(patch.work, Vec::<Work>::new());

    for doc in inbox.values_mut() {
        if let InboxDoc::Answer { left_out, .. } = doc {
            left_out.clear();
        }
    }
    for question in state.questions.values_mut() {
        if let Question::Start { rows, .. } = question {
            rows.retain(|row| row.item != item_id(ITEM));
        }
    }
    let patch = taken_patch(&state, &inbox, &message_id, &message);
    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE)
    );
}

/// U18, Ruling 3B-P7: under the guard a message to a Worker (a seeded store's) is
/// taken at once with nothing sent and its "would message" line, nothing queued; one
/// that would start a Worker on the branch writes "would start" instead.
#[test]
fn under_the_write_guard_a_message_is_taken_with_nothing_sent() {
    let (state, inbox) = running();
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_guarded(&state, &inbox, &message_id, &message);

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(crate::domain::guard::NOTHING_SENT)
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(lines(&next).contains(&"would message gh-15".to_owned()));
    assert_eq!(worker_of(&next, ITEM), worker_of(&state, ITEM));

    let (state, inbox) = in_review("fix/audit-15");
    let patch = taken_guarded(&state, &inbox, &message_id, &message);
    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(crate::domain::guard::NOTHING_SENT)
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.worker.as_ref(), item.next.as_deref()),
        (Class::InReview, None, Some("would start gh-15"))
    );
}

/// A message's new Worker on the branch is the Item's own Worker, named `gh-<n>`,
/// with no role, though the Item held an Agent before (one that ended with no
/// session: nothing to resume).
#[test]
fn a_message_branch_start_names_the_items_worker() {
    let (mut state, inbox) = in_review("fix/audit-15");
    state.items.get_mut(&item_id(ITEM)).unwrap().worker = Some(Worker {
        state: WorkerState::Failed,
        ..Worker::agent(crate::domain::worker::Role::Cause)
    });
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(new_agent(&gh15(), "fix/audit-15").as_str())
    );
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!((worker.state, worker.role), (WorkerState::Working, None));
    assert_eq!(
        WorkerName::of_item(&next.items[&item_id(ITEM)]),
        Some(gh15())
    );
}

#[test]
fn a_message_with_no_worker_and_no_branch_is_noted() {
    let (state, inbox) = in_review("");
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(NO_WORKER_NO_BRANCH)
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

#[test]
fn skip_notes_the_queued_docs_item_skipped() {
    let (state, mut inbox, qid) = asked();
    let (answer_id, answer) = answer_to(&state, &qid, "the new one");
    inbox.insert(answer_id.clone(), answer);
    let (message_id, message) = message(MESSAGE, "Use the audit schema.", NOW);
    inbox.insert(message_id.clone(), message);
    let (doc_id, skip) = command("skip", Some(ITEM));

    let patch = taken_patch(&state, &inbox, &doc_id, &skip);

    for doc in [&answer_id, &message_id] {
        assert_eq!(note_of_doc(&patch.inbox[doc]), Some(ITEM_SKIPPED));
    }
    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
}

#[test]
fn an_escalation_leaves_the_queue_for_the_new_worker() {
    let (state, mut inbox) = running();
    let (message_id, message) = message(MESSAGE, "Use the audit schema.", NOW);
    inbox.insert(message_id.clone(), message);

    let (patch, _) = through_the_no(
        &state,
        &inbox,
        &polled(ended_row(), "BLOCKED: the migration conflicts", None),
    );

    assert!(!patch.inbox.contains_key(&message_id), "the message waits");
    let (_, then) = stop_of(&patch);
    assert!(matches!(
        then,
        Some(Work::Dispatch {
            kind: StartKind::Escalation { .. },
            ..
        })
    ));
}

/// The state after acme-demo-15's done Worker got a message and its resume landed.
fn done_and_delivered() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = done_with_a_message();
    let delivered = apply_at(&state, &inbox, &polled(ended_row(), PR, None)).unwrap();
    inbox.extend(delivered.inbox);
    let resumed = apply_at(
        &delivered.state.unwrap(),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    (resumed, inbox)
}

/// Ruling 2B-U10: a done Worker's reply to a delivery with no result line keeps it
/// done and its Item in review, its last text one history line: no resume once.
#[test]
fn a_done_workers_reply_with_no_result_line_keeps_it_done_with_one_line() {
    let (state, inbox) = done_and_delivered();
    let reply = "  Added the changelog line. It names the export.\nNothing else changed.";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), reply, None)).unwrap();

    assert_eq!(resume_of(&patch), None, "no resume once");
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview);
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Done);
    assert!(!worker.delivered);
    let added: Vec<String> = lines(&next)
        .into_iter()
        .filter(|line| !lines(&state).contains(line))
        .collect();
    assert_eq!(added, vec!["gh-15: Added the changelog line.".to_owned()]);
}

/// Issue #128: a delivered turn (a fix round's, a message's) that the agent tool cut at the
/// usage limit is no reply: its last text is the tool's own limit message. The Worker is not
/// done; as a `BLOCKED: usage limit` (issue #78) the usage is read and it is resumed after the
/// reset, so a conflict round cut at the limit runs again.
#[test]
fn a_delivered_turn_cut_at_the_usage_limit_is_resumed_after_the_reset() {
    use crate::domain::rules::usage_hold::READS_THE_USAGE;

    let (state, inbox) = done_and_delivered();
    let state = with_reading(state, Some(40), Some(40), NOW);
    let cut = "You've hit your 5-hour limit · resets 3pm";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), cut, None)).unwrap();

    assert_eq!(
        patch.work,
        vec![Work::ReadWindows {
            repo: RepoName::new("acme/demo").unwrap()
        }]
    );
    let next = patch.state.unwrap();
    assert_ne!(worker_of(&next, ITEM).state, WorkerState::Done);
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(READS_THE_USAGE)
    );
}

/// Ruling 2B-U10: a done Worker's reply that ends on a result line goes through the
/// result rules as any turn does.
#[test]
fn a_done_workers_reply_with_a_result_line_takes_the_result_rules() {
    let (state, inbox) = done_and_delivered();
    let reply = "Rebased.\nQUESTION: Keep the old column?";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), reply, None)).unwrap();

    assert_eq!(patch.asked.len(), 1);
    assert_eq!(
        worker_of(&patch.state.unwrap(), ITEM).state,
        WorkerState::Blocked
    );
}

/// Ruling 2B-U10's line: the reply's last text trimmed, its first sentence, else its
/// first 200 characters, on one line.
#[test]
fn a_reply_line_is_the_first_sentence_or_200_characters() {
    use crate::domain::relay::reply_line;
    assert_eq!(reply_line("  Added it. Also more.\nAnd more."), "Added it.");
    assert_eq!(reply_line("one\ntwo"), "one two");
    let long = "x".repeat(250);
    assert_eq!(reply_line(&long), "x".repeat(200));
}

/// Ruling 2B-U11: before this Run's gate Yes, a message that would start a Worker on
/// the Item's branch waits, untaken, and the Item says it waits for the gate.
#[test]
fn a_branch_message_before_the_gate_waits_for_it() {
    let (state, mut inbox) = in_review("fix/audit-15");
    inbox.retain(|_, doc| !matches!(doc, InboxDoc::Answer { .. }));
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert!(!patch.inbox.contains_key(&message_id), "the message waits");
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. }))
    );
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::relay::WAITS_FOR_THE_GATE)
    );
}

/// Ruling 2B-U11: the gate's Yes starts the Worker the waiting message asked for.
#[test]
fn the_gates_yes_starts_the_branch_worker_a_message_waited_for() {
    let (mut state, mut inbox) = in_review("fix/audit-15");
    inbox.retain(|_, doc| !matches!(doc, InboxDoc::Answer { .. }));
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);
    let waits = taken_patch(&state, &inbox, &message_id, &message);
    let state = waits.state.unwrap();
    inbox.insert(message_id.clone(), message);
    let gate = state
        .questions
        .iter()
        .find(|(qid, q)| crate::domain::start_card::is_gate(qid, q))
        .map(|(qid, _)| qid.clone())
        .unwrap();
    let (yes_id, yes) = answer_to(&state, &gate, "Yes");

    let patch = taken_patch(&state, &inbox, &yes_id, &yes);

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(new_agent(&gh15(), "fix/audit-15").as_str())
    );
    assert!(patch.work.iter().any(|work| matches!(
        work,
        Work::Dispatch {
            kind: StartKind::Branch { .. },
            ..
        }
    )));
}

/// acme-demo-15 in review with no session, before the gate's Yes, its message waiting
/// for the gate: the state, the inbox with the message, the gate's id.
fn waiting_for_the_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (mut state, mut inbox) = in_review("fix/audit-15");
    inbox.retain(|_, doc| !matches!(doc, InboxDoc::Answer { .. }));
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);
    let waits = taken_patch(&state, &inbox, &message_id, &message);
    let state = waits.state.unwrap();
    inbox.insert(message_id, message);
    let gate = state
        .questions
        .iter()
        .find(|(qid, q)| crate::domain::start_card::is_gate(qid, q))
        .map(|(qid, _)| qid.clone())
        .unwrap();
    (state, inbox, gate)
}

/// Review: a gate-waiting message taken once the Run stopped clears the gate's line.
#[test]
fn a_gate_waiting_message_taken_after_a_stop_clears_the_gate_line() {
    let (mut state, inbox, _) = waiting_for_the_gate();
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    let message = inbox[&id(MESSAGE)].clone();

    let patch = taken_patch(&state, &inbox, &id(MESSAGE), &message);

    assert_eq!(
        note_of_doc(&patch.inbox[&id(MESSAGE)]),
        Some(crate::domain::answers::NO_BATCH_IS_OPEN)
    );
    assert_ne!(
        patch.state.as_ref().unwrap_or(&state).items[&item_id(ITEM)]
            .next
            .as_deref(),
        Some(crate::domain::relay::WAITS_FOR_THE_GATE)
    );
}

/// `rules` with the dev-server facts `ports` (the states carry acme/demo's dev server,
/// [`dev`]).
fn with_dev<R>(
    ports: &crate::domain::dispatch::PortFacts,
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    crate::domain::rules::in_context_full(&now(), &[], false, ports, rules)
}

/// `state` with acme/demo's Setup running a dev server, its Workers' ports from 4110.
fn dev(state: &HudState) -> HudState {
    with_rows(state, crate::domain::examples::dev_rows(4110))
}

/// The take of `doc` with the dev-server Setup of acme and the dev-server facts
/// `ports`.
fn take_with_dev(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
    ports: &crate::domain::dispatch::PortFacts,
) -> Option<Taking> {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    with_dev(ports, |ctx| {
        take(&dev(state), &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    })
}

fn down() -> crate::domain::dispatch::PortFacts {
    crate::domain::dispatch::PortFacts {
        down: BTreeMap::from([(RepoName::new("acme/demo").unwrap(), "exit 1".to_owned())]),
        ..crate::domain::dispatch::PortFacts::default()
    }
}

/// Ledger minor: an Item that waits to escalate in its fix round, after the room came:
/// `blocked` on PR #31 with no live Worker.
fn waits_to_escalate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review("fix/audit-15");
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.class = Class::Blocked;
    it.next = Some(super::support::slot_line());
    let mut pr = crate::domain::item::Pr::opened(31);
    pr.head_ref = Some("fix/audit-15".to_owned());
    it.pr = Some(pr);
    (state, inbox)
}

/// A `retry`'s escalation takes its port as a message's Worker on the branch does.
#[test]
fn a_retrys_escalation_takes_a_worker_port() {
    let (state, inbox) = waits_to_escalate();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let take = take_with_dev(
        &state,
        &inbox,
        &doc_id,
        &retry,
        &crate::domain::dispatch::PortFacts::default(),
    );

    let Some(Taking::Taken(patch)) = take else {
        panic!("{take:?}");
    };
    let next = patch.state.unwrap();
    assert_eq!(worker_of(&next, ITEM).port, Some(4110));
    assert_eq!(next.items[&item_id(ITEM)].class, Class::InReview);
}

/// With its dev server down the same `retry` starts nothing: noted, the Item as it was.
#[test]
fn a_retrys_escalation_waits_for_a_dev_server_that_is_down() {
    let (state, inbox) = waits_to_escalate();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let take = take_with_dev(&state, &inbox, &doc_id, &retry, &down());

    let Some(Taking::Taken(patch)) = take else {
        panic!("{take:?}");
    };
    assert_eq!(patch.work, Vec::<Work>::new());
    assert!(
        patch.state.as_ref().unwrap().items[&item_id(ITEM)]
            .history
            .values()
            .any(|line| line.starts_with("retry: dev server did not start")),
        "the retry says why in the history"
    );
    assert!(
        note_of_doc(&patch.inbox[&doc_id])
            .is_some_and(|note| note.starts_with("dev server did not start")),
        "{:?}",
        patch.inbox
    );
}

/// The review: a branch Worker of a dev-server repository takes a Worker port.
#[test]
fn a_branch_worker_of_a_dev_server_repository_takes_a_worker_port() {
    let (state, inbox) = in_review("fix/audit-15");
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let take = take_with_dev(
        &state,
        &inbox,
        &message_id,
        &message,
        &crate::domain::dispatch::PortFacts::default(),
    );

    let Some(Taking::Taken(patch)) = take else {
        panic!("{take:?}")
    };
    assert_eq!(worker_of(&patch.state.unwrap(), ITEM).port, Some(4110));
}

/// The review's Important 1: a branch message for a repository whose dev server is down
/// waits, untaken, with the dev server's line; nothing starts.
#[test]
fn a_branch_message_while_the_dev_server_is_down_waits_with_its_line() {
    let (state, inbox) = in_review("fix/audit-15");
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let take = take_with_dev(&state, &inbox, &message_id, &message, &down());

    let Some(Taking::Taken(patch)) = take else {
        panic!("{take:?}")
    };
    assert!(!patch.inbox.contains_key(&message_id), "the message waits");
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(Held::DevServer("exit 1".to_owned()).next().as_str())
    );
}

/// The review's Important 1: a dev server that did not start takes back a branch
/// Worker's start in flight too, whatever its Item's Class. Ledger minors: the
/// message was taken, so its start is kept (a `failed` Worker with the start
/// pending) and runs once the server is up, and an Item with a PR keeps a Worker, so
/// the carry keeps its PR (Bug A).
/// acme-demo-15 in review with PR #6, a message's branch start in flight on it, and
/// that start then taken back by a dev server that did not start: the patch of the
/// take-back, the inbox with the taken message, and the message's id.
fn taken_back_branch_start() -> (Patch, BTreeMap<InboxId, InboxDoc>, InboxId) {
    let (mut state, mut inbox) = in_review("fix/audit-15");
    state.items.get_mut(&item_id(ITEM)).unwrap().pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);
    let Some(Taking::Taken(started)) = take_with_dev(
        &state,
        &inbox,
        &message_id,
        &message,
        &crate::domain::dispatch::PortFacts::default(),
    ) else {
        panic!("no start")
    };
    inbox.extend(started.inbox);
    let state = started.state.unwrap();
    assert!(worker_of(&state, ITEM).id.is_none(), "a start in flight");
    let failed = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Err("exit 1".to_owned()),
        },
    );
    let patch = with_dev(&down(), |ctx| apply(&dev(&state), &inbox, &failed, ctx)).unwrap();
    (patch, inbox, message_id)
}

/// No `Work::Dispatch` of acme-demo-15 in `patch`, and no `working` Worker on it.
fn assert_no_branch_start(patch: &Patch) {
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { item, .. } if *item == item_id(ITEM))),
        "{:?}",
        patch.work
    );
    let next = patch.state.as_ref().unwrap();
    assert!(
        next.items[&item_id(ITEM)]
            .worker
            .as_ref()
            .is_none_or(|worker| worker.state != WorkerState::Working),
        "{:?}",
        next.items[&item_id(ITEM)].worker
    );
}

#[test]
fn a_down_dev_server_takes_back_a_branch_workers_start_and_starts_it_once_up() {
    let (patch, inbox, message_id) = taken_back_branch_start();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview);
    let worker = item.worker.as_ref().unwrap();
    assert_eq!(worker.state, WorkerState::Failed, "no slot held");
    assert!(matches!(
        &worker.pending,
        Some(PendingWork::Restart { start: StartKind::Branch { doc, .. }, .. })
            if doc.as_ref() == Some(&message_id)
    ));
    assert!(
        item.next
            .as_deref()
            .is_some_and(|line| line.starts_with("dev server did not start: exit 1")),
        "{:?}",
        item.next
    );

    // The server is up (the actor cleared `down`): the kept start runs.
    let up = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Ok(4100),
        },
    );
    let patch = with_dev(&crate::domain::dispatch::PortFacts::default(), |ctx| {
        apply(&dev(&next), &inbox, &up, ctx)
    })
    .unwrap();
    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::Dispatch { kind: StartKind::Branch { doc, .. }, .. }
                if doc.as_ref() == Some(&message_id))),
        "{:?}",
        patch.work
    );
    let restarted = patch.state.unwrap();
    let item = &restarted.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Working);
    assert_eq!(item.next, None);
}

/// The re-review's Important: a skip of an Item whose branch start a down dev server
/// took back ends that start; the server coming up starts no Worker on it.
#[test]
fn a_skip_ends_a_taken_back_branch_start() {
    let (taken_back, inbox, _) = taken_back_branch_start();
    let state = taken_back.state.unwrap();
    let (doc_id, skip) = command("skip", Some(ITEM));

    let patch = with_dev(&crate::domain::dispatch::PortFacts::default(), |ctx| {
        let mut inbox = inbox.clone();
        inbox.insert(doc_id.clone(), skip.clone());
        take(
            &dev(&state),
            &inbox,
            &doc_id,
            &skip,
            ctx,
            BoardCommit::Landed,
        )
    });

    let Some(Taking::Taken(patch)) = patch else {
        panic!("{patch:?}")
    };
    assert_no_branch_start(&patch);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (Class::Skipped, Some(crate::domain::commands::OWNER_SKIP))
    );
    assert!(item.worker.as_ref().unwrap().pending.is_none());
}

/// The re-review's Important: an Item that ends (its PR merged) while a down dev
/// server holds its taken-back branch start gets no Worker once the server is up.
/// Plan 3A: the issue leaving the probe done keeps the Item `in-review` until its PR
/// read (Ruling 3A-P3), and the start does not run meanwhile; the `Merged` read
/// ends it.
#[test]
fn an_item_that_ends_drops_its_taken_back_branch_start() {
    let (taken_back, inbox, _) = taken_back_branch_start();
    let state = taken_back.state.unwrap();
    let mut read = change(Vec::new());
    read.gone = BTreeMap::from([(item_id(ITEM), GoneAs::Done)]);
    let up = crate::domain::dispatch::PortFacts::default();

    let patch = with_dev(&up, |ctx| {
        apply(
            &dev(&state),
            &inbox,
            &result(START, WorkOutcome::Changed(read)),
            ctx,
        )
    })
    .unwrap();

    assert_no_branch_start(&patch);
    let waiting = patch.state.unwrap();
    assert_eq!(waiting.items[&item_id(ITEM)].class, Class::InReview);

    let merged = result(
        START,
        WorkOutcome::PrRead {
            item: item_id(ITEM),
            number: 6,
            read: Ok(crate::domain::pr_facts::examples::read_of_case("merged")),
        },
    );
    let patch = with_dev(&up, |ctx| apply(&dev(&waiting), &inbox, &merged, ctx)).unwrap();

    assert_no_branch_start(&patch);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].class,
        Class::Done
    );
}

/// The dispatch starts a taken-back branch start only on an Item that still wants a
/// Worker on its branch (`in-review` or `resume`), whatever path left the start.
#[test]
fn a_taken_back_branch_start_on_a_skipped_item_never_runs() {
    let (taken_back, inbox, _) = taken_back_branch_start();
    let mut state = taken_back.state.unwrap();
    state.items.get_mut(&item_id(ITEM)).unwrap().class = Class::Skipped;
    let up = result(
        START,
        WorkOutcome::DevServer {
            repo: RepoName::new("acme/demo").unwrap(),
            outcome: Ok(4100),
        },
    );

    let patch = with_dev(&crate::domain::dispatch::PortFacts::default(), |ctx| {
        apply(&dev(&state), &inbox, &up, ctx)
    })
    .unwrap();

    assert_no_branch_start(&patch);
}

/// acme-demo-15 in review, a message's branch start in flight on it (its Worker
/// `working` with no id, the start pending), and the inbox with the taken message.
fn branch_start_in_flight() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = in_review("fix/audit-15");
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);
    let Some(Taking::Taken(started)) = take_with_dev(
        &state,
        &inbox,
        &message_id,
        &message,
        &crate::domain::dispatch::PortFacts::default(),
    ) else {
        panic!("no start")
    };
    inbox.extend(started.inbox);
    let state = started.state.unwrap();
    let worker = worker_of(&state, ITEM);
    assert_eq!(
        (worker.state, worker.id.as_ref()),
        (WorkerState::Working, None)
    );
    assert!(
        matches!(
            &worker.pending,
            Some(PendingWork::Restart {
                start: StartKind::Branch { .. },
                ..
            })
        ),
        "{:?}",
        worker.pending
    );
    (state, inbox)
}

/// Plan 2B's ledger 2: a skip stops a live branch Worker and drops its pending
/// start, so no `Restart{Branch}` outlives the stop (not only the Class filter).
#[test]
fn skip_clears_a_pending_branch_restart() {
    let (state, inbox) = branch_start_in_flight();
    let (doc_id, skip) = command("skip", Some(ITEM));

    let patch = with_dev(&crate::domain::dispatch::PortFacts::default(), |ctx| {
        let mut inbox = inbox.clone();
        inbox.insert(doc_id.clone(), skip.clone());
        take(
            &dev(&state),
            &inbox,
            &doc_id,
            &skip,
            ctx,
            BoardCommit::Landed,
        )
    });

    let Some(Taking::Taken(patch)) = patch else {
        panic!("{patch:?}")
    };
    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Failed);
    assert_eq!(worker.pending, None);
}

/// Plan 2B's ledger 2: an Item that ends stops its live branch Worker and drops its
/// pending start.
#[test]
fn end_gone_clears_a_pending_branch_restart() {
    let (state, inbox) = branch_start_in_flight();
    let mut read = change(Vec::new());
    read.gone = BTreeMap::from([(item_id(ITEM), GoneAs::Done)]);

    let patch = with_dev(&crate::domain::dispatch::PortFacts::default(), |ctx| {
        apply(
            &dev(&state),
            &inbox,
            &result(START, WorkOutcome::Changed(read)),
            ctx,
        )
    })
    .unwrap();

    let next = patch.state.unwrap();
    let worker = worker_of(&next, ITEM);
    assert_eq!(worker.state, WorkerState::Failed);
    assert_eq!(worker.pending, None);
}

/// Plan 2B's ledger 1: a stop with work after it that fails after a down dev server
/// cleared the Item's Worker still writes its "could not stop" line; `next` stays.
#[test]
fn a_late_stop_failure_after_dev_served_keeps_its_line() {
    let (mut state, inbox) = running();
    let held = Held::DevServer("exit 1".to_owned()).next();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.worker = None;
    item.next = Some(held.clone());
    let failed = worker_result(
        ITEM,
        WorkerEvent::StopFailed {
            id: "fake-acme-demo-15".to_owned(),
            reason: "its row still shows a live process after 10 s".to_owned(),
            then: Some(Box::new(Work::Dispatch {
                item: item_id(ITEM),
                port: None,
                stored: Some("fake-acme-demo-15".to_owned()),
                orphan: false,
                kind: StartKind::Escalation {
                    reason: "stuck".to_owned(),
                },
            })),
        },
    );

    // The dev server is still down: the dispatch holds the Item with its line.
    let patch = with_dev(&down(), |ctx| apply(&dev(&state), &inbox, &failed, ctx)).unwrap();
    assert!(
        patch.work.is_empty(),
        "the stop's `then` is dropped: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();

    let item = &next.items[&item_id(ITEM)];
    assert!(
        lines(&next).contains(
            &"worker could not stop: its row still shows a live process after 10 s".to_owned()
        ),
        "{:?}",
        lines(&next)
    );
    assert_eq!(item.next.as_deref(), Some(held.as_str()));
    assert_eq!(item.worker, None, "no stray Worker");
}

/// Plan 2B's ledger 3: a start failure that changes nothing (no Worker left to fail
/// on an Item with a PR) is `None`, so no commit follows.
#[test]
fn start_failed_on_a_no_op_returns_none() {
    let (mut state, _) = in_review("fix/audit-15");
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.pr = Some(
        serde_json::from_value(
            json!({"number": 6, "review": null, "gates": ["na", "na", "na", "na"]}),
        )
        .unwrap(),
    );
    let was = item.clone();

    let changed = crate::domain::rules::start_failed(item, "no row", &now());

    assert_eq!(changed, None);
    assert_eq!(*item, was);
}

#[test]
fn tail_of_names_a_done_workers_session() {
    let (state, _) = done_with_a_message();
    assert_eq!(worker_of(&state, ITEM).state, WorkerState::Done);

    let tail = crate::domain::worker::tail_of(&state, &item_id(ITEM)).unwrap();

    assert_eq!(tail.session_id, "session-acme-demo-15");
    assert_eq!(tail.id.as_deref(), Some("fake-acme-demo-15"));
    assert!(
        crate::domain::worker::followed_workers(&state).is_empty(),
        "the poll does not follow a done Worker"
    );
}

/// A message to an Item its closed batch keeps (its Worker ended: nothing follows it) is noted
/// "no batch is open".
#[test]
fn a_message_while_no_run_is_live_is_noted_the_run_is_stopped() {
    let (mut state, inbox) = running();
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    state.items[&item_id(ITEM)].worker = None;
    let (message_id, message) = message(MESSAGE, "Use the audit schema.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(crate::domain::answers::NO_BATCH_IS_OPEN)
    );
}

// The P2 try 2, review I1: every resume is bounded, not only a planner's.

/// `read` applied to `state` at `at`.
fn applied_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    read: &WorkResult,
    when: &str,
) -> Option<Patch> {
    in_context(&at(when), &[], |ctx| apply(state, inbox, read, ctx))
}

/// [`asked`]'s Worker, a message delivered to it, the resume landed at [`NOW`]: its row not
/// read since.
fn message_landed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox, _) = asked();
    let (message_id, message) =
        message(MESSAGE, "Use the audit schema.", "2026-11-01T12:00:01.000Z");
    inbox.insert(message_id, message);
    let patch = apply_at(
        &state,
        &inbox,
        &polled(ended_row(), "QUESTION: Which schema?", None),
    )
    .unwrap();
    inbox.extend(patch.inbox);
    let landed = apply_at(
        &patch.state.unwrap(),
        &inbox,
        &worker_result(
            ITEM,
            WorkerEvent::Resumed {
                id: "fake-acme-demo-15".to_owned(),
                session_id: "session-acme-demo-15".to_owned(),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    (landed, inbox)
}

/// A message's resume whose row stays `working`/`idle` over the text acted on, never read busy,
/// blocks the Item two minutes after it landed, with a line naming the Worker and its row
/// stopped; `retry` stops the row and sends the same message again.
#[test]
fn a_message_resume_that_shows_no_new_turn_blocks_and_retry_sends_it_again() {
    let (landed, inbox) = message_landed();
    let old_tail = polled(
        row_of("working", Some("idle"), None),
        "QUESTION: Which schema?",
        None,
    );

    assert_eq!(
        applied_at(&landed, &inbox, &old_tail, "2026-11-01T12:01:59.000Z"),
        None,
        "inside the bound it waits"
    );
    let patch = applied_at(&landed, &inbox, &old_tail, "2026-11-01T12:02:00.000Z").unwrap();

    assert_eq!(
        patch.work,
        [Work::Stop {
            item: item_id(ITEM),
            id: "fake-acme-demo-15".to_owned(),
            then: None
        }]
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(crate::domain::item::NO_NEW_TURN));
    assert!(
        lines(&next).contains(&"gh-15: no new turn 2 minutes after its resume".to_owned()),
        "{:?}",
        lines(&next)
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Failed);

    let (retry_id, retry) = command("retry", Some(ITEM));
    let again = taken_patch(&next, &inbox, &retry_id, &retry);

    let (stopped, then) = stop_of(&again);
    assert_eq!(stopped, "fake-acme-demo-15");
    assert_eq!(docs_of(then), vec![MESSAGE]);
    let after = again.state.unwrap();
    let item = &after.items[&item_id(ITEM)];
    assert_eq!((item.class, item.next.as_deref()), (Class::Todo, None));
    assert_eq!(worker_of(&after, ITEM).state, WorkerState::Working);
}

/// The P2 gap (P3 Task 7, Review Focus 5): a retry's resume makes the Worker `working`, so it
/// needs a free agent place as a start does. With every place of the batch taken the retry
/// sends nothing and is noted with the hold's line; once a place frees, the same retry goes.
#[test]
fn a_retry_resume_counts() {
    let (landed, inbox) = message_landed();
    let old_tail = polled(
        row_of("working", Some("idle"), None),
        "QUESTION: Which schema?",
        None,
    );
    let mut blocked = applied_at(&landed, &inbox, &old_tail, "2026-11-01T12:02:00.000Z")
        .unwrap()
        .state
        .unwrap();
    every_slot_taken(&mut blocked);

    let (retry_id, retry) = command("retry", Some(ITEM));
    let held = taken_patch(&blocked, &inbox, &retry_id, &retry);

    assert_eq!(held.work, Vec::new(), "nothing is sent");
    assert_eq!(
        note_of_doc(&held.inbox[&retry_id]),
        Some(slot_line().as_str())
    );
    assert!(held.state.is_none_or(|state| {
        worker_of(&state, ITEM).state == WorkerState::Failed
            && state.items[&item_id(ITEM)].next.as_deref() == Some(crate::domain::item::NO_NEW_TURN)
    }));

    free_the_slot(&mut blocked);
    let again = taken_patch(&blocked, &inbox, &retry_id, &retry);
    assert_eq!(
        worker_of(&again.state.unwrap(), ITEM).state,
        WorkerState::Working
    );
}

/// A resume whose row was read busy runs a turn: the bound no longer holds.
#[test]
fn a_resume_read_busy_is_not_blocked() {
    let (landed, inbox) = message_landed();
    let busy = polled(row_of("working", Some("busy"), None), "", None);
    let working = apply_at(&landed, &inbox, &busy).unwrap().state.unwrap();
    assert!(
        worker_of(&working, ITEM)
            .resume_turn
            .as_ref()
            .is_some_and(|turn| turn.working)
    );

    let old_tail = polled(
        row_of("working", Some("idle"), None),
        "QUESTION: Which schema?",
        None,
    );
    let later = applied_at(&working, &inbox, &old_tail, "2026-11-01T12:05:00.000Z");

    assert!(
        later.is_none_or(|patch| patch
            .state
            .is_none_or(|state| state.items[&item_id(ITEM)].class != Class::Blocked)),
        "not blocked"
    );
}

/// The poll's read of acme-demo-15's Worker whose session is gone (no row in the agents list),
/// its transcript's last text `last_text`.
fn gone(last_text: &str) -> WorkResult {
    worker_result(
        ITEM,
        WorkerEvent::Row {
            row: None,
            tail: Some(TranscriptTail {
                found: true,
                last_text: Some(last_text.to_owned()),
                ended: true,
                pending: None,
                ..TranscriptTail::default()
            }),
            needs: None,
        },
    )
}

/// Issue #132: a resume whose turn ran (read busy), then whose session is gone with no new text
/// (the restart or the usage limit ended it), leaves no `working` Worker with no agent: it is
/// resumed once, as any session gone with no result line is.
#[test]
fn a_session_gone_after_its_resume_ran_is_resumed_once() {
    let (landed, inbox) = message_landed();
    let busy = polled(row_of("working", Some("busy"), None), "", None);
    let working = apply_at(&landed, &inbox, &busy).unwrap().state.unwrap();

    let patch = applied_at(
        &working,
        &inbox,
        &gone("QUESTION: Which schema?"),
        "2026-11-01T12:05:00.000Z",
    )
    .expect("a gone session moves the Item");

    let resume = resume_of(&patch);
    assert!(
        matches!(resume, Some(Work::Resume { text, .. }) if text == crate::domain::worker::CONTINUE),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert!(worker_of(&next, ITEM).resumed);
    assert!(
        lines(&next).contains(&"resumed gh-15".to_owned()),
        "{:?}",
        lines(&next)
    );
}

/// Issue #132: the same gone session after its resume once: the Worker failed twice, and the
/// Item leaves `working` (blocked, or its escalation's fresh session).
#[test]
fn a_session_gone_again_after_the_resume_once_fails_twice() {
    let (landed, inbox) = message_landed();
    let busy = polled(row_of("working", Some("busy"), None), "", None);
    let working = apply_at(&landed, &inbox, &busy).unwrap().state.unwrap();
    let mut resumed = working.clone();
    let worker = resumed
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.resumed = true;

    let patch = applied_at(
        &resumed,
        &inbox,
        &gone("QUESTION: Which schema?"),
        "2026-11-01T12:05:00.000Z",
    )
    .expect("a gone session moves the Item");

    let next = patch.state.unwrap();
    assert!(
        lines(&next)
            .iter()
            .any(|line| line.starts_with("worker failed twice")),
        "{:?}",
        lines(&next)
    );
}

/// Issue #132: a gone session whose resume is pending (held until the usage reset) is left to
/// that resume, and one whose resume landed but never ran waits for the resume's bound.
#[test]
fn a_gone_session_with_a_resume_pending_or_not_yet_run_waits() {
    let (landed, inbox) = message_landed();
    assert_eq!(
        applied_at(
            &landed,
            &inbox,
            &gone("QUESTION: Which schema?"),
            "2026-11-01T12:01:00.000Z"
        ),
        None,
        "inside the resume's bound it waits"
    );
}

// Ported to the agents at once (user-flow P3 Task 1, Ruling R3): a reached Max starts made
// "no room"; every slot taken does now.

/// Review: a take past the gate that starts nothing (no room) clears the gate's line.
#[test]
fn a_gate_waiting_message_with_no_room_after_yes_clears_the_gate_line() {
    let (mut state, inbox, gate) = waiting_for_the_gate();
    every_slot_taken(&mut state);
    let (yes_id, yes) = answer_to(&state, &gate, "Yes");

    let patch = taken_patch(&state, &inbox, &yes_id, &yes);

    assert_eq!(
        note_of_doc(&patch.inbox[&id(MESSAGE)]),
        Some(slot_line().as_str())
    );
    assert_ne!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(crate::domain::relay::WAITS_FOR_THE_GATE)
    );
}

#[test]
fn a_message_to_an_in_review_item_without_a_session_starts_a_branch_worker_under_the_caps() {
    let (state, inbox) = in_review("fix/audit-15");
    let (message_id, message) = message(MESSAGE, "Rebase it on main.", NOW);

    let patch = taken_patch(&state, &inbox, &message_id, &message);

    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(new_agent(&gh15(), "fix/audit-15").as_str())
    );
    assert!(
        patch.work.iter().any(|work| matches!(work, Work::Dispatch {
            kind: StartKind::Branch { branch, text, doc, fork: None, head: None, take_over: false }, ..
        } if branch == "fix/audit-15" && text == "Rebase it on main."
            && doc.as_ref() == Some(&message_id))),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.class, Class::InReview, "the Class stays");
    let worker = item.worker.as_ref().unwrap();
    assert_eq!(
        (worker.state, worker.id.as_ref()),
        (WorkerState::Working, None)
    );

    // No room, every slot taken (Max starts before user-flow P3): noted with the held line,
    // nothing started.
    let mut capped = state.clone();
    every_slot_taken(&mut capped);
    let patch = taken_patch(&capped, &inbox, &message_id, &message);
    assert_eq!(
        note_of_doc(&patch.inbox[&message_id]),
        Some(slot_line().as_str())
    );
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. }))
    );
}
