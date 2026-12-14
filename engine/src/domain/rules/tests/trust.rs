//! Spec §9.1: no trust card and no reviewer card. The engine writes a clone's trust entry at
//! the first start in a repository (one automatic write per repository and Run), and a start
//! waits for it; review Focus 5: an old store's open trust or reviewer card still takes its
//! answer, and the Item still starts, with its claim.

use super::*;
use crate::domain::repo_asks::{CloneTrust, RepoFacts, is_trust};

fn demo() -> RepoName {
    RepoName::new("acme/demo").unwrap()
}

/// What the board step read of acme/demo: its clone `trust` on host `local`.
fn facts(trust: CloneTrust) -> WorkResult {
    result(
        START,
        WorkOutcome::RepoRead(RepoFacts {
            repo: demo(),
            host: HostName::new("local").unwrap(),
            clone: PathBuf::from("/c/demo"),
            trust,
            me: "acme-demo".to_owned(),
        }),
    )
}

fn written(written: Result<(), String>) -> WorkResult {
    result(
        START,
        WorkOutcome::Trusted {
            repo: demo(),
            place: Some((HostName::new("local").unwrap(), PathBuf::from("/c/demo"))),
            written,
        },
    )
}

/// The `Work::Claim`s of `patch`, by Item.
fn claimed(patch: &Patch) -> Vec<&str> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Claim { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect()
}

/// [`past_gate`] with acme/demo's trust write in flight (`run.trusting`).
fn past_gate_writing() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    let patch = apply_at(&state, &inbox, &facts(CloneTrust::Untrusted)).unwrap();
    assert_eq!(
        patch.work,
        [Work::Trust {
            repo: demo(),
            host: None
        }]
    );
    assert_eq!(patch.asked, Vec::<QuestionId>::new(), "no trust card");
    state = patch.state.unwrap();
    (state, inbox)
}

/// A start waits while the trust entry is written; once written, the Items start, each with
/// its claim (Task 5's claim rides on the first start's dispatch).
#[test]
fn a_start_waits_while_the_trust_is_written_and_then_claims() {
    let (state, inbox) = past_gate_writing();

    let settled = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled));
    let settled_work = settled.as_ref().map(|patch| patch.work.clone());
    assert!(
        settled
            .as_ref()
            .is_none_or(|patch| dispatches(patch).is_empty() && claimed(patch).is_empty()),
        "no --bg and no claim before the entry: {settled_work:?}"
    );
    let state = settled.and_then(|patch| patch.state).unwrap_or(state);

    let patch = apply_at(&state, &inbox, &written(Ok(()))).unwrap();

    assert_eq!(dispatches(&patch), ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(claimed(&patch), ["acme-demo-15", "acme-demo-16"]);
}

/// A `--bg` that still meets "Workspace not trusted" after the automatic write asks today's
/// trust `confirm`; the facts read again then write nothing more (one write per Run).
#[test]
fn an_untrusted_start_after_the_write_asks_the_confirm() {
    let (state, inbox) = past_gate_writing();
    let state = apply_at(&state, &inbox, &written(Ok(())))
        .unwrap()
        .state
        .unwrap();
    let untrusted = worker_result(
        "acme-demo-15",
        WorkerEvent::Untrusted {
            repo: demo(),
            host: HostName::new("local").unwrap(),
            clone: PathBuf::from("/c/demo"),
        },
    );

    let patch = apply_at(&state, &inbox, &untrusted).unwrap();

    assert_eq!(patch.asked.len(), 1);
    let next = patch.state.unwrap();
    assert!(is_trust(&next.questions[&patch.asked[0]]));
    let again = apply_at(&next, &inbox, &facts(CloneTrust::Untrusted));
    assert!(
        again.is_none_or(|patch| patch.work.is_empty() && patch.asked.is_empty()),
        "no second automatic write"
    );
}

/// A failed write asks the `confirm` once, and its Items wait for the answer, starting none.
#[test]
fn a_failed_trust_write_asks_the_confirm_once() {
    let (state, inbox) = past_gate_writing();

    let patch = apply_at(&state, &inbox, &written(Err("no home".to_owned()))).unwrap();

    assert_eq!(patch.asked.len(), 1);
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let next = patch.state.unwrap();
    assert!(is_trust(&next.questions[&patch.asked[0]]));
    assert!(next.workspace.trusting.is_empty());
    let again = apply_at(&next, &inbox, &facts(CloneTrust::Untrusted));
    assert!(again.is_none_or(|patch| patch.work.is_empty() && patch.asked.is_empty()));
}

/// Under the write guard the board's facts write no entry (today's "would trust" line) and
/// the Items go on to their held starts, with no claim.
#[test]
fn under_the_guard_no_trust_is_written() {
    let (state, inbox) = past_gate();

    let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &facts(CloneTrust::Untrusted), ctx)
    })
    .unwrap();

    assert!(
        patch
            .work
            .iter()
            .all(|work| !matches!(work, Work::Trust { .. })),
        "{:?}",
        patch.work
    );
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let held = patch.state.unwrap();
    assert!(
        held.items[&item_id("acme-demo-15")]
            .lines_since(None)
            .any(|line| line == "would trust /c/demo")
    );
    assert!(held.workspace.trusting.is_empty());
}

/// Review Focus 5: an old store's open reviewer `choice` still takes its answer, and the
/// Items it held start then, with their claims and that reviewer.
#[test]
fn an_open_reviewer_card_of_an_old_store_still_takes_its_answer() {
    let (mut state, mut inbox) = past_gate();
    let card = Question::Choice {
        item: None,
        repo: Some("acme/demo".to_owned()),
        question: "Who reviews acme/demo?".to_owned(),
        recommended: Some("reviewer-a".to_owned()),
        why: None,
        evidence: "The Worker asks this login to review its PR.".to_owned(),
        options: vec!["reviewer-a".to_owned(), "reviewer-b".to_owned()],
        notes: None,
        draft: None,
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now(),
    };
    state
        .questions
        .insert(qid("repo-acme-demo-1"), card.clone());
    let held = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled));
    assert!(
        held.as_ref()
            .is_none_or(|patch| dispatches(patch).is_empty()),
        "the open card holds the start"
    );
    let state = held.and_then(|patch| patch.state).unwrap_or(state);
    let mut answer = taken_answer("repo-acme-demo-1", &card, "reviewer-b");
    if let InboxDoc::Answer { done_at, .. } = &mut answer {
        *done_at = None;
    }
    let doc = id("1793534400400-answer-r");
    inbox.insert(doc.clone(), answer.clone());

    let taking = in_context(&now(), &[], |ctx| {
        take(&state, &inbox, &doc, &answer, ctx, BoardCommit::Landed)
    });

    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    let InboxDoc::Answer { note, .. } = &patch.inbox[&doc] else {
        panic!("{:?}", patch.inbox);
    };
    assert_eq!(note, &None, "taken, no note");
    let started = if dispatches(&patch).is_empty() {
        inbox.extend(patch.inbox);
        let state = patch.state.unwrap_or(state);
        apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap()
    } else {
        patch
    };
    assert_eq!(dispatches(&started), ["acme-demo-15", "acme-demo-16"]);
    assert_eq!(claimed(&started), ["acme-demo-15", "acme-demo-16"]);
}

/// What the board step read of `repo` (`owner/name`): its clone untrusted on host `local`.
fn untrusted(repo: &str) -> WorkResult {
    let name = repo.rsplit('/').next().unwrap();
    result(
        START,
        WorkOutcome::RepoRead(RepoFacts {
            repo: RepoName::new(repo).unwrap(),
            host: HostName::new("local").unwrap(),
            clone: PathBuf::from(format!("/c/{name}")),
            trust: CloneTrust::Untrusted,
            me: "acme-demo".to_owned(),
        }),
    )
}

/// The repositories `patch`'s trust writes name.
fn trust_writes(patch: &Patch) -> Vec<&str> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Trust { repo, .. } => Some(repo.as_str()),
            _ => None,
        })
        .collect()
}

/// A Run waiting at its first gate, not answered: acme-demo-15, -16 and acme-api-5 rated, both
/// clones read untrusted. The gate's id and Question.
fn at_the_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId, Question) {
    let (mut state, inbox) = on_board(vec![
        row("acme/demo", 15),
        row("acme/demo", 16),
        row("acme/api", 5),
    ]);
    for (item, hash) in [
        ("acme-demo-15", "h1"),
        ("acme-demo-16", "h2"),
        ("acme-api-5", "h3"),
    ] {
        let rated_item = state.items.get_mut(&item_id(item)).unwrap();
        *rated_item = rated(rated_item.clone(), "sonnet/high", "standard", Some(hash));
    }
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    for repo in ["acme/demo", "acme/api"] {
        let patch = apply_at(&state, &inbox, &untrusted(repo)).unwrap();
        assert_eq!(
            trust_writes(&patch),
            Vec::<&str>::new(),
            "no write before the gate's Yes: {repo}"
        );
        assert_eq!(patch.asked, Vec::<QuestionId>::new(), "no trust card");
        state = patch.state.unwrap();
    }
    state.questions.remove(&qid("b1-1"));
    crate::domain::start_card::gate(
        &mut state,
        &inbox,
        &crate::domain::start_card::CardFacts::none(),
        &now(),
    );
    let (gate_id, gate) = state
        .questions
        .iter()
        .find(|(id, q)| crate::domain::start_card::is_gate(id, q))
        .map(|(id, q)| (id.clone(), q.clone()))
        .unwrap();
    (state, inbox, gate_id, gate)
}

/// The answer `text` to the gate, taken (the doc not yet in `inbox`).
fn gate_answer(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    gate_id: &QuestionId,
    gate: &Question,
    text: &str,
) -> Option<Taking> {
    let mut answer = taken_answer(gate_id.as_str(), gate, text);
    if let InboxDoc::Answer { done_at, .. } = &mut answer {
        *done_at = None;
    }
    let doc = id("1793534400500-answer-g");
    in_context(&now(), &[], |ctx| {
        take(state, inbox, &doc, &answer, ctx, BoardCommit::Landed)
    })
}

/// Spec §9.1, Ruling T6: the trust entry is a grant written at the first start. Before the
/// start card the board step only holds the repository (`run.trusting`); a card answered Not
/// now starts nothing and writes no trust.
#[test]
fn a_start_card_answered_not_now_writes_no_trust() {
    let (state, inbox, gate_id, gate) = at_the_gate();
    let trusting = &state.workspace.trusting;
    assert!(trusting.contains("acme/demo") && trusting.contains("acme/api"));

    let taking = gate_answer(&state, &inbox, &gate_id, &gate, "Not now");

    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    assert_eq!(trust_writes(&patch), Vec::<&str>::new());
}

/// The gate's Yes, taken: its patch. `left_out` names the rows its switches left out.
fn yes_leaving_out(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    gate_id: &QuestionId,
    gate: &Question,
    left: &[&str],
) -> Patch {
    let mut answer = taken_answer(gate_id.as_str(), gate, "Yes");
    if let InboxDoc::Answer {
        done_at, left_out, ..
    } = &mut answer
    {
        *done_at = None;
        *left_out = left.iter().map(|item| item_id(item)).collect();
    }
    let doc = id("1793534400500-answer-g");
    let taking = in_context(&now(), &[], |ctx| {
        take(state, inbox, &doc, &answer, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    patch
}

/// Final review 1 (spec §9.1, "at the first start in a repository"): the gate's Yes writes the
/// trust entry of each repository whose first admitted Item is about to start, and holds that
/// start until the write lands. A start held for its write takes its slot: acme-api-5, which
/// waits for a free slot behind acme/demo's two, is not written yet.
#[test]
fn the_gates_yes_writes_the_trust_of_each_repository_about_to_start() {
    let (state, inbox, gate_id, gate) = at_the_gate();
    super::support::one_place(&state, 2);

    let patch = yes_leaving_out(&state, &inbox, &gate_id, &gate, &[]);

    assert_eq!(trust_writes(&patch), ["acme/demo"]);
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let held = patch.state.unwrap();
    assert_eq!(
        held.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("writes the trust entry")
    );
    assert_eq!(
        held.items[&item_id("acme-api-5")].next.as_deref(),
        Some(super::support::slot_line().as_str())
    );
}

/// Final review 1: a repository whose Items the gate left out is never written; with acme/demo
/// left out, acme/api's start comes and its write goes.
#[test]
fn a_left_out_repository_is_never_written() {
    let (state, inbox, gate_id, gate) = at_the_gate();

    let patch = yes_leaving_out(
        &state,
        &inbox,
        &gate_id,
        &gate,
        &["acme-demo-15", "acme-demo-16"],
    );

    assert_eq!(trust_writes(&patch), ["acme/api"]);
}

/// Final review 1: the written entry leaves one line on the Item whose start waited for it.
#[test]
fn the_written_trust_leaves_one_line_on_the_item_that_waited() {
    let (state, inbox) = past_gate_writing();

    let patch = apply_at(&state, &inbox, &written(Ok(()))).unwrap();

    let next = patch.state.unwrap();
    let line = "trusted /c/demo for Workers";
    let on: Vec<&str> = next
        .items
        .iter()
        .filter(|(_, item)| item.history.values().any(|written| written == line))
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(on, ["acme-demo-15"]);
}

/// Final review 1: a later gate's Yes sends no extra write: the repository is trusted.
#[test]
fn a_later_gates_yes_sends_no_extra_write() {
    let (state, mut inbox) = past_gate_writing();
    let mut state = apply_at(&state, &inbox, &written(Ok(())))
        .unwrap()
        .state
        .unwrap();
    inbox.insert(
        id("1793534400301-settings-n"),
        serde_json::from_value::<InboxDoc>(json!({"kind": "repoSettings",
            "repo": "acme/demo", "newItems": "gate", "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap(),
    );
    put(
        &mut state,
        item_id("acme-demo-17"),
        rated(
            crate::domain::carry::examples::item("acme/demo", 17, "todo"),
            "sonnet/high",
            "standard",
            Some("h17"),
        ),
    );
    let asked = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    let later = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let question = state.questions[&later].clone();

    let patch = yes_leaving_out(&state, &inbox, &later, &question, &[]);

    assert_eq!(trust_writes(&patch), Vec::<&str>::new());
}

/// Minor 2: while the engine writes the trust entry, a held Item says so; "waits for your
/// answer" stays for an open trust `confirm` (after a failed write).
#[test]
fn a_start_held_by_the_trust_write_says_so() {
    let (state, inbox) = past_gate_writing();

    let held = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or(state);

    assert_eq!(
        held.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("writes the trust entry")
    );
    let failed = apply_at(&held, &inbox, &written(Err("no home".to_owned())))
        .unwrap()
        .state
        .unwrap();
    let asked = apply_at(&failed, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or(failed);
    assert_eq!(
        asked.items[&item_id("acme-demo-15")].next.as_deref(),
        Some("waits for your answer")
    );
}

/// Final review 1, the restart path: with every Todo row of acme/demo left out, a `retry` of a
/// blocked acme/demo Item is a start too: held for the trust write last, it sends the write,
/// and the written entry releases the hold.
#[test]
fn a_restart_held_for_the_trust_write_sends_it() {
    let (state, mut inbox, gate_id, gate) = at_the_gate();
    let yes = yes_leaving_out(
        &state,
        &inbox,
        &gate_id,
        &gate,
        &["acme-demo-15", "acme-demo-16", "acme-api-5"],
    );
    assert_eq!(trust_writes(&yes), Vec::<&str>::new(), "every row left out");
    inbox.extend(yes.inbox.clone());
    let mut state = yes.state.unwrap();
    let mut blocked = rated(
        crate::domain::carry::examples::item("acme/demo", 20, "blocked"),
        "sonnet/high",
        "standard",
        Some("h20"),
    );
    blocked.next = Some("BLOCKED: tests fail".to_owned());
    put(&mut state, item_id("acme-demo-20"), blocked);
    let (doc_id, doc) = command("retry", Some("acme-demo-20"));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(trust_writes(&patch), ["acme/demo"]);
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    let held = patch.state.unwrap();
    assert_eq!(
        held.items[&item_id("acme-demo-20")].next.as_deref(),
        Some("writes the trust entry")
    );
    inbox.extend(patch.inbox.clone());
    let released = apply_at(&held, &inbox, &written(Ok(()))).unwrap();
    let next = released.state.unwrap();
    assert!(next.workspace.trusted.contains("acme/demo"));
    assert_ne!(
        next.items[&item_id("acme-demo-20")].next.as_deref(),
        Some("writes the trust entry"),
        "the hold ended"
    );
}

/// Final review 1, the restart path through `restart_room`: a `retry` of an acme/demo Item
/// whose Worker failed (an escalation) is held for the trust write last and sends it.
#[test]
fn an_escalation_held_for_the_trust_write_sends_it() {
    let (state, mut inbox, gate_id, gate) = at_the_gate();
    let yes = yes_leaving_out(
        &state,
        &inbox,
        &gate_id,
        &gate,
        &["acme-demo-15", "acme-demo-16", "acme-api-5"],
    );
    inbox.extend(yes.inbox.clone());
    let mut state = yes.state.unwrap();
    let mut blocked = rated(
        crate::domain::carry::examples::item("acme/demo", 20, "blocked"),
        "sonnet/high",
        "standard",
        Some("h20"),
    );
    blocked.worker = Some(Worker::new(WorkerState::Failed, None));
    blocked.next = Some("BLOCKED: tests fail".to_owned());
    state.items.insert(item_id("acme-demo-20"), blocked);
    let (doc_id, doc) = command("retry", Some("acme-demo-20"));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(trust_writes(&patch), ["acme/demo"], "{:?}", patch.work);
    assert_eq!(dispatches(&patch), Vec::<&str>::new());
    assert_eq!(
        patch.state.unwrap().items[&item_id("acme-demo-20")]
            .next
            .as_deref(),
        Some("writes the trust entry")
    );
}

/// Re-review minor: a `retry` of an Item whose start failed with no Worker, every slot taken,
/// still waits for its repository's trust write (`restart_room` answers the slot first): no
/// start, held for the write, which goes out.
#[test]
fn a_retry_with_no_worker_and_no_free_slot_waits_for_the_trust_write() {
    let (state, mut inbox, gate_id, gate) = at_the_gate();
    let yes = yes_leaving_out(
        &state,
        &inbox,
        &gate_id,
        &gate,
        &["acme-demo-15", "acme-demo-16", "acme-api-5"],
    );
    inbox.extend(yes.inbox.clone());
    let mut state = yes.state.unwrap();
    for n in [30, 31] {
        let mut busy = crate::domain::carry::examples::item("acme/web", n, "todo");
        busy.worker = Some(Worker::new(WorkerState::Working, None));
        state.items.insert(item_id(&format!("acme-web-{n}")), busy);
    }
    let mut blocked = rated(
        crate::domain::carry::examples::item("acme/demo", 20, "blocked"),
        "sonnet/high",
        "standard",
        Some("h20"),
    );
    blocked.next = Some("BLOCKED: tests fail".to_owned());
    state.items.insert(item_id("acme-demo-20"), blocked);
    let (doc_id, doc) = command("retry", Some("acme-demo-20"));

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(dispatches(&patch), Vec::<&str>::new(), "{:?}", patch.work);
    assert_eq!(trust_writes(&patch), ["acme/demo"]);
    assert_eq!(
        patch.state.unwrap().items[&item_id("acme-demo-20")]
            .next
            .as_deref(),
        Some("writes the trust entry")
    );
}

/// The Items of `state` with a Worker: the starts a dispatch made.
fn dispatches_of(state: &HudState) -> usize {
    state
        .items
        .values()
        .filter(|item| item.worker.is_some())
        .count()
}

/// A resumed batch past its Yes sends its waiting trust write again; before the gate nothing
/// is. (Its middle check, "Max starts 0: no start waits, nothing is written", went with the
/// caps in user-flow P3: with every slot taken it passed with or without the hold, so it
/// proved nothing, review round 2.)
#[test]
fn a_resumed_run_past_its_yes_sends_the_waiting_write_again() {
    let (state, inbox) = past_gate_writing();
    let waiting = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or(state);

    let patch = apply_at(&waiting, &inbox, &untrusted("acme/demo")).unwrap();

    assert_eq!(trust_writes(&patch), ["acme/demo"]);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = patch.state.unwrap_or(waiting);
    assert!(next.workspace.trusting.contains("acme/demo"));
    assert_eq!(dispatches_of(&next), 0);

    let (before, inbox, _, _) = at_the_gate();
    assert_eq!(apply_at(&before, &inbox, &untrusted("acme/demo")), None);
}

/// User-flow P5, D12: the first start still writes a missing trust entry, whether the
/// repository's connect was the user's (its entry written at the connect, which a failed
/// write or a new clone path may leave missing) or its first Item's.
#[test]
fn the_first_start_still_writes_a_missing_trust_entry() {
    for by_setup_doc in [true, false] {
        let (mut state, inbox) = past_gate();
        if let Some(entry) = state.repos.get_mut(&demo()) {
            entry.by_setup_doc = by_setup_doc;
        }
        let patch = apply_at(&state, &inbox, &facts(CloneTrust::Untrusted)).unwrap();
        assert!(
            patch
                .state
                .unwrap()
                .workspace
                .trusting
                .contains("acme/demo"),
            "by_setup_doc {by_setup_doc}"
        );
    }
}
