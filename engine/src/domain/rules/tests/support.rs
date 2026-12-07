use super::*;

pub(super) const NOW: &str = "2026-11-01T12:00:00.000Z";

/// The next probe, a minute on (the budget's floor).
pub(super) const MINUTE_ON: &str = "2026-11-01T12:01:00.000Z";

pub(super) const START: &str = "1793534400000-start-a1";

pub(super) fn now() -> Timestamp {
    at(NOW)
}

pub(super) fn take_at(state: &HudState, id: &InboxId, doc: &InboxDoc) -> Option<Taking> {
    in_context(&now(), &[], |ctx| {
        take(state, &BTreeMap::new(), id, doc, ctx, BoardCommit::Landed)
    })
}

pub(super) fn apply_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
) -> Option<Patch> {
    in_context(&now(), &[], |ctx| apply(state, inbox, result, ctx))
}

pub(super) fn id(text: &str) -> InboxId {
    InboxId::new(text).unwrap()
}

/// A `newBatch` doc of `source` (a `Source` in its wire form).
pub(super) fn start_doc(source: &Value) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "newBatch",
        "source": source,
        "name": null,
        "newItems": "ask",
        "at": "2026-11-01T11:59:00Z",
        "doneAt": null,
        "note": null
    }))
    .unwrap()
}

pub(super) fn epic() -> InboxDoc {
    start_doc(&json!({"type": "epic", "ref": "acme/demo#100"}))
}

/// The id of the first batch a `newBatch` doc makes: `b1`.
pub(super) fn first_batch() -> BatchId {
    BatchId::new("b1").unwrap()
}

/// A batch begun by the `newBatch` doc `doc_id` on `state`, and its inbox. The repositories the tests
/// name (`acme/demo`, `acme/api`, `globex/api`) are confirmed: their Items may start (the
/// setup card's own tests, `setup.rs`, begin with none). Their Review step has no reviewer, so
/// an Item goes from its checks to its QA or its publish (the Review step's own tests,
/// `review.rs`, set one with `setup_card::examples::review_by`).
pub(super) fn begin(state: &HudState, doc_id: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let Some(Taking::Begins { patch, .. }) = take_at(state, &id(doc_id), &epic()) else {
        panic!("a good start begins a batch");
    };
    let mut begun = patch.state.unwrap();
    crate::domain::setup_card::examples::confirm_all(&mut begun);
    let mut inbox = patch.inbox;
    crate::domain::setup_card::examples::review_by(&mut inbox, &[]);
    (begun, inbox)
}

/// [`begin`] with no repository connected.
pub(super) fn begin_unconnected(
    state: &HudState,
    doc_id: &str,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let Some(Taking::Begins { patch, .. }) = take_at(state, &id(doc_id), &epic()) else {
        panic!("a good start begins a batch");
    };
    (patch.state.unwrap(), patch.inbox)
}

pub(super) fn note_of(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::NewBatch { note, .. } | InboxDoc::Command { note, .. } => note.as_deref(),
        _ => None,
    }
}

pub(super) fn row(repo: &str, n: u32) -> Row {
    let repo = RepoName::new(repo).unwrap();
    Row {
        id: ItemId::of_issue(&repo, n),
        key: Some(crate::domain::IssueKey { repo, number: n }),
        n,
        class: Class::Todo,
        why: None,
        unblocks: None,
        fields: BoardFields::default(),
        pr: None,
        prs: Vec::new(),
        title: format!("Issue {n}"),
        updated_at: None,
        brief: String::new(),
        assignees: Vec::new(),
        others: Vec::new(),
        parent: None,
        blockers: Vec::new(),
        labels: Vec::new(),
        unfinished: None,
        review: None,
    }
}

pub(super) fn board(rows: Vec<Row>) -> WorkOutcome {
    WorkOutcome::Board(BoardRead {
        rows,
        iteration: Some("Sprint 12".to_owned()),
        repos: BTreeSet::new(),
        board: None,
        holds: Vec::new(),
        hashes: BTreeMap::new(),
        resumed: false,
        gone: BTreeMap::new(),
        adopted: BTreeMap::new(),
    })
}

pub(super) fn issue_key(repo: &str, number: u32) -> IssueKey {
    IssueKey {
        repo: RepoName::new(repo).unwrap(),
        number,
    }
}

pub(super) fn rate(item: &str, number: u32) -> Work {
    Work::Rate {
        item: item_id(item),
        subject: RatingSubject::Issue(IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number,
        }),
    }
}

/// A Run begun by `START`, its board of `rows` committed, and its inbox.
pub(super) fn on_board(rows: Vec<Row>) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = begin(&HudState::default(), START);
    let patch = apply_at(&state, &inbox, &result(START, board(rows))).unwrap();
    (patch.state.unwrap(), inbox)
}

pub(super) fn rated_result(item: &str, outcome: RatingOutcome) -> WorkResult {
    result(
        START,
        WorkOutcome::Rated {
            item: item_id(item),
            outcome,
        },
    )
}

pub(super) fn decided() -> Decided {
    Decided {
        copilot: CopilotRule::Never,
        cherry_pick: None,
        resume_branch: None,
        cherry_pick_not_checked: None,
        resume_branch_not_checked: None,
        big_repo: false,
    }
}

pub(super) fn millis() -> u64 {
    u64::try_from(now().epoch_millis()).unwrap()
}

/// A result of the batch [`START`] began (`b1`); another doc id names the batch after it
/// (`b2`, one batch at a time).
pub(super) fn result(run: &str, outcome: WorkOutcome) -> WorkResult {
    WorkResult {
        batch: BatchId::new(if run == START { "b1" } else { "b2" }).unwrap(),
        outcome,
    }
}

/// `state` with its live batch closed (as its start card's No closes it), so a new batch may
/// begin.
pub(super) fn close_batch(state: &HudState) -> HudState {
    let mut closed = state.clone();
    if let Some(batch) = closed.workspace.live_mut() {
        batch.state = BatchState::Closed;
    }
    closed
}

/// A state whose closed batch held Item 13, rated (text hash `h13`), and asked it to
/// continue as `acme-demo-13-1`; and a held row 13 whose blockers closed.
pub(super) fn held_before() -> (HudState, Row) {
    let (mut state, _) = begin(&HudState::default(), START);
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    state.workspace.question_ids = BTreeMap::from([("acme-demo-13".to_owned(), 1)]);
    state.items.insert(
        item_id("acme-demo-13"),
        rated(
            crate::domain::carry::examples::item("acme/demo", 13, "blocked"),
            "sonnet/high",
            "standard",
            Some("h13"),
        ),
    );
    let confirm: Question = serde_json::from_value(json!({
        "kind": "confirm", "item": "acme-demo-13",
        "question": "The blockers of #13 are closed. Continue #13?", "recommended": null,
        "evidence": crate::domain::board::HELD_BLOCKERS_CLOSED, "options": ["Yes", "No"],
        "draft": null, "askedAt": "2026-11-01T11:00:00.000Z"
    }))
    .unwrap();
    state
        .questions
        .insert(QuestionId::new("acme-demo-13-1").unwrap(), confirm);
    let mut held = row("acme/demo", 13);
    held.class = Class::Blocked;
    held.why = Some(crate::domain::board::HELD_BLOCKERS_CLOSED.to_owned());
    (state, held)
}

pub(super) fn read_of(rows: Vec<Row>, hashes: &[(&str, &str)]) -> WorkOutcome {
    let WorkOutcome::Board(read) = board(rows) else {
        unreachable!("board() is a Board");
    };
    WorkOutcome::Board(BoardRead {
        hashes: hashes
            .iter()
            .map(|(item, text)| (item_id(item), hash(text)))
            .collect(),
        ..read
    })
}

pub(super) fn board_unread(reason: &str) -> WorkOutcome {
    WorkOutcome::BoardUnread {
        reason: reason.to_owned(),
    }
}

/// `doc` taken while the live Run's task still waits for its Board commit.
pub(super) fn take_awaited(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
) -> Option<Taking> {
    in_context(&now(), &[], |ctx| {
        take(state, inbox, doc_id, doc, ctx, BoardCommit::Awaited)
    })
}

/// A resumed Run past its gate, whose board did not land yet.
pub(super) fn resumed_past_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = past_gate();
    state.workspace.last_mut().unwrap().boarded = true;
    let state = resuming(&state, false).unwrap().state.unwrap();
    (state, inbox)
}

pub(super) fn resumed_board(rows: Vec<Row>) -> WorkOutcome {
    let WorkOutcome::Board(mut read) = board(rows) else {
        panic!("a board");
    };
    read.resumed = true;
    WorkOutcome::Board(read)
}

/// When the probe's answer was in.
pub(super) const PROBED: &str = "2026-11-01T11:59:30.000Z";

pub(super) fn probed() -> Timestamp {
    Timestamp::new(PROBED).unwrap()
}

pub(super) fn qid(text: &str) -> QuestionId {
    QuestionId::new(text).unwrap()
}

pub(super) fn change(rows: Vec<Row>) -> BoardChange {
    BoardChange {
        at: probed(),
        rows,
        hashes: BTreeMap::new(),
        gone: BTreeMap::new(),
        holds: Vec::new(),
        changed: std::collections::BTreeSet::new(),
        unlisted: std::collections::BTreeSet::new(),
    }
}

pub(super) fn changed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    change: BoardChange,
) -> Patch {
    apply_at(state, inbox, &result(START, WorkOutcome::Changed(change))).unwrap()
}

pub(super) fn ids(state: &HudState) -> Vec<&str> {
    state.questions.keys().map(QuestionId::as_str).collect()
}

/// A Run waiting at its gate `run-1` over acme/demo#15, rated with text hash `h1` and
/// two rating Questions, and #16, unrated.
pub(super) fn waiting() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    *item = rated(item.clone(), "sonnet/high", "standard", Some("h1"));
    for id in ["acme-demo-15-1", "acme-demo-15-2"] {
        state.questions.insert(
            qid(id),
            crate::domain::carry::examples::question(Some("acme-demo-15")),
        );
    }
    state
        .questions
        .insert(qid("b1-1"), crate::domain::carry::examples::question(None));
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    (state, inbox)
}

/// An answer doc `answer` to the Question `question` as it was asked, taken now.
pub(super) fn taken_answer(question: &str, asked: &Question, answer: &str) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "answer", "question": question, "questionAskedAt": asked.asked_at(),
        "answer": answer, "attachments": [], "at": NOW, "doneAt": NOW, "note": null
    }))
    .unwrap()
}

/// `state` and `inbox` with the trust `confirm` of acme/demo asked now and answered No.
pub(super) fn trust_refused(state: &mut HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>) {
    let trust = crate::domain::repo_asks::trust_question(
        &RepoName::new("acme/demo").unwrap(),
        &crate::domain::HostName::new("local").unwrap(),
        std::path::Path::new("/c/demo"),
        &now(),
    );
    inbox.insert(
        id("1793534400100-answer-t"),
        taken_answer("repo-acme-demo-1", &trust, "No"),
    );
    state.questions.insert(qid("repo-acme-demo-1"), trust);
}

/// The gate a store of schema 7 held (a `confirm` with `items`, Yes or No), asked now over
/// `items`.
pub(super) fn old_gate(items: &[&str]) -> Question {
    serde_json::from_value(json!({
        "kind": "confirm", "item": null, "repo": "",
        "question": "Start the Workers for this plan?", "recommended": null,
        "evidence": crate::domain::start_card::GATE_EVIDENCE, "options": ["Yes", "No"],
        "draft": "1. the plan", "items": items, "askedAt": NOW
    }))
    .unwrap()
}

/// `state` and `inbox` with the gate `run-1` asked now and answered Yes.
pub(super) fn gate_passed(state: &mut HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>) {
    let mut asked = state.clone();
    asked.questions.remove(&qid("b1-1"));
    crate::domain::start_card::gate(
        &mut asked,
        inbox,
        &crate::domain::start_card::CardFacts::none(),
        &now(),
    );
    let (gate_id, gate) = asked
        .questions
        .iter()
        .find(|(id, q)| crate::domain::start_card::is_gate(id, q))
        .map(|(id, q)| (id.clone(), q.clone()))
        .unwrap();
    state.questions.remove(&qid("b1-1"));
    inbox.insert(
        id("1793534400101-answer-g"),
        taken_answer(gate_id.as_str(), &gate, "Yes"),
    );
    state.questions.insert(gate_id, gate);
}

/// Takes `doc` as the inbox doc `doc_id` on `state`: the taken patch.
pub(super) fn take_caps(
    state: &HudState,
    inbox: &mut BTreeMap<InboxId, InboxDoc>,
    doc_id: &str,
    doc: &InboxDoc,
) -> Patch {
    let doc_id = id(doc_id);
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context(&now(), &[], |ctx| {
        take(state, inbox, &doc_id, doc, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    patch
}

pub(super) fn rates(patch: &Patch) -> Vec<&str> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Rate { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect()
}

/// A waiting Run past its gate's Yes, acme-demo-15 and -16 rated with no Question, no
/// Worker started yet.
pub(super) fn past_gate() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    for (item, hash) in [("acme-demo-15", "h1"), ("acme-demo-16", "h2")] {
        let rated_item = state.items.get_mut(&item_id(item)).unwrap();
        *rated_item = rated(rated_item.clone(), "sonnet/high", "standard", Some(hash));
    }
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut state, &mut inbox);
    (state, inbox)
}

pub(super) fn dispatches(patch: &Patch) -> Vec<&str> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect()
}

/// The Settled of `state` under the write guard.
pub(super) fn settled_guarded(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Option<Patch> {
    let settled = result(START, WorkOutcome::Settled);
    crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(state, inbox, &settled, ctx)
    })
}

/// The history lines of Item `id` in `state` that read `line`.
pub(super) fn lines_of(state: &HudState, id: &str, line: &str) -> usize {
    state.items[&item_id(id)]
        .history
        .values()
        .filter(|written| written.as_str() == line)
        .count()
}

/// [`past_gate`] dispatched: acme-demo-15 and -16 each have a Worker with no id yet.
pub(super) fn dispatched_state() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = past_gate();
    let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();
    (patch.state.unwrap(), inbox)
}

pub(super) fn worker_result(item: &str, event: WorkerEvent) -> WorkResult {
    result(
        START,
        WorkOutcome::Worker {
            item: item_id(item),
            event,
        },
    )
}

pub(super) fn started(item: &str, adopted: bool) -> WorkResult {
    worker_result(
        item,
        WorkerEvent::Started {
            id: format!("fake-{item}"),
            session_id: format!("session-{item}"),
            host: crate::domain::HostName::new("local").unwrap(),
            port: None,
            name: WorkerName::new(format!("gh-{}", &item[10..])).unwrap(),
            adopted,
            conflict: (!adopted).then_some(ConflictWay::Merge),
        },
    )
}

pub(super) fn note_of_answer(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::Settings { note, .. }
        | InboxDoc::RepoSettings { note, .. }
        | InboxDoc::RepoSetup { note, .. }
        | InboxDoc::Flows { note, .. } => note.as_deref(),
        _ => Some("not a settings doc"),
    }
}

/// A live Item whose rating failed, acme/demo#16.
pub(super) fn with_a_failed_rating() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = waiting();
    let failed = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    failed.class = Class::Blocked;
    failed.next = Some("rating failed: the rater timed out".to_owned());
    (state, inbox)
}

/// The Board result of the resumed Run of [`START`]: `rows`, with each rated Item's text
/// read again as `hashes` says.
pub(super) fn resumed(rows: Vec<Row>, hashes: &[(&str, &str)]) -> WorkResult {
    let WorkOutcome::Board(read) = read_of(rows, hashes) else {
        unreachable!("read_of() is a Board");
    };
    result(
        START,
        WorkOutcome::Board(BoardRead {
            resumed: true,
            ..read
        }),
    )
}

/// acme-demo-15's Worker, started and followed.
pub(super) fn running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = dispatched_state();
    let patch = apply_at(&state, &inbox, &started("acme-demo-15", false)).unwrap();
    (patch.state.unwrap(), inbox)
}

/// [`running`] with acme-demo-15's Worker asked to serve its commit for QA (Ruling R28: a
/// `QA:` end is a QA end only after a `qa-serve:` message).
pub(super) fn serving_qa() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(&now(), crate::domain::checks::qa_serve_line("4f2c1ab"));
    (state, inbox)
}

pub(super) fn row_of(state: &str, status: Option<&str>, waiting_for: Option<&str>) -> AgentRow {
    let rows = crate::domain::agents::parse_rows(
        &serde_json::json!([{"id": "fake-acme-demo-15", "sessionId": "session-acme-demo-15",
            "name": "gh-15", "kind": "background", "status": status, "state": state,
            "waitingFor": waiting_for}])
        .to_string(),
    )
    .unwrap()
    .rows;
    rows.into_iter().next().unwrap()
}

pub(super) fn polled(
    row: AgentRow,
    last_text: &str,
    pending: Option<serde_json::Value>,
) -> WorkResult {
    polled_with(row, last_text, pending, None)
}

/// [`polled`] with the job state's `needs` (F8), read when the tail holds no pending call.
pub(super) fn polled_with(
    row: AgentRow,
    last_text: &str,
    pending: Option<serde_json::Value>,
    needs: Option<&str>,
) -> WorkResult {
    worker_result(
        "acme-demo-15",
        WorkerEvent::Row {
            row: Some(row),
            tail: Some(TranscriptTail {
                found: true,
                last_text: Some(last_text.to_owned()),
                ended: pending.is_none(),
                pending: pending.map(|call| serde_json::from_value(call).unwrap()),
                ..TranscriptTail::default()
            }),
            needs: needs.map(str::to_owned),
        },
    )
}

/// The case above for a delivered Worker, or (`resumed_once`, review of 57d43ce) for a
/// resume once after an end with no result line (`no_result` sets `resumed`): either
/// boots over the old end.
pub(super) fn ended_tail_acted_on_changes_nothing(resumed_once: bool) {
    let (mut state, mut inbox) = running();
    let text = "Done the first part.";
    let worker = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    if resumed_once {
        worker.resumed = true;
    } else {
        worker.delivered = true;
    }
    worker.last_result = Some(TextHash::of_text(text));
    let message: InboxDoc = serde_json::from_value(serde_json::json!({
        "kind": "message", "item": "acme-demo-15", "text": "Also check the empty list.",
        "attachments": [], "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    inbox.insert(id("1793534400500-message-m"), message);
    assert_eq!(
        crate::domain::relay::queued(&state, &inbox, &item_id("acme-demo-15")).len(),
        1
    );

    let booting = polled(row_of("working", Some("idle"), None), text, None);
    assert_eq!(
        apply_at(&state, &inbox, &booting),
        None,
        "resumed once: {resumed_once}"
    );
}

pub(super) fn ended_row() -> AgentRow {
    row_of("done", Some("idle"), None)
}

pub(super) fn stopped_row() -> AgentRow {
    row_of("done", None, None)
}

/// The Stop of `patch`'s work and what waits on it.
pub(super) fn stop_of(patch: &Patch) -> (&str, Option<&Work>) {
    patch
        .work
        .iter()
        .find_map(|work| match work {
            Work::Stop { id, then, .. } => Some((id.as_str(), then.as_deref())),
            _ => None,
        })
        .expect("a Stop")
}

pub(super) fn worker_of<'a>(state: &'a HudState, item: &str) -> &'a Worker {
    state.items[&item_id(item)].worker.as_ref().unwrap()
}

/// acme-demo-15's Worker as the cause Agent (`worker.role`), running.
pub(super) fn running_agent() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .role = Some(crate::domain::worker::Role::Cause);
    (state, inbox)
}

pub(super) fn answer_to(state: &HudState, qid: &QuestionId, answer: &str) -> (InboxId, InboxDoc) {
    let asked = &state.questions[qid];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(), "questionAskedAt": asked.asked_at(),
        "answer": answer, "attachments": [], "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400300-answer-n"), doc)
}

/// The `planAnswer` doc `verdict` (`approve`, `change`, `stop`) to the Plan card `qid` as it
/// was asked in `state`, with `text` and `picks`.
pub(super) fn plan_answer_to(
    state: &HudState,
    qid: &QuestionId,
    verdict: &str,
    text: Option<&str>,
    picks: &[usize],
) -> (InboxId, InboxDoc) {
    let asked = &state.questions[qid];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "planAnswer", "question": qid.as_str(), "questionAskedAt": asked.asked_at(),
        "verdict": verdict, "text": text, "picks": picks, "at": NOW, "doneAt": null,
        "note": null
    }))
    .unwrap();
    (id("1793534400300-planAnswer-n"), doc)
}

pub(super) fn taken_patch(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
) -> Patch {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context(&now(), &[], |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

/// A Worker's `BLOCKED:` turn `ended` on acme-demo-15 (2C-U11, Task 10): its blocker read
/// (`Work::ReadBlocker`), the poll's outcome (no open issue: a new one in the Item's
/// repository), the On Hold proposal asked, and the user's No: that No's patch, and the
/// inbox with the answer. The 2A path runs from the No, so the tests of that path add this
/// step before their own.
pub(super) fn through_the_no(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    ended: &WorkResult,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let blocked = apply_at(state, inbox, ended).unwrap();
    let line = blocked
        .work
        .iter()
        .find_map(|work| match work {
            Work::ReadBlocker { line, .. } => Some(line.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a blocker read: {:?}", blocked.work));
    let checking = blocked.state.unwrap();
    let found = result(
        START,
        WorkOutcome::Blockers {
            item: item_id("acme-demo-15"),
            source: crate::domain::hold::BlockerSource::Worker(line.reason),
            open: Ok(Vec::new()),
            open_in: Some(RepoName::new("acme/demo").unwrap()),
            unreadable: None,
        },
    );
    let asked = apply_at(&checking, inbox, &found).unwrap();
    let [qid] = asked.asked.as_slice() else {
        panic!("one proposal: {asked:?}");
    };
    let proposing = asked.state.unwrap();
    // An id of its own: a test's inbox may hold `answer_to`'s.
    let (_, doc) = answer_to(&proposing, qid, "No");
    let doc_id = id("1793534400400-answer-n");
    let no = taken_patch(&proposing, inbox, &doc_id, &doc);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id, doc);
    inbox.extend(no.inbox.clone());
    (no, inbox)
}

/// Issue #132: a `retry` that starts nothing changes only its Item's history, by one line that
/// says why (`retry: <the note>`): `patch`'s state is `before` plus that line.
pub(super) fn only_the_retry_line(before: &HudState, patch: &Patch, item: &str) {
    let mut next = patch.state.clone().expect("the retry's history line");
    let history = &mut next.items.get_mut(&item_id(item)).unwrap().history;
    let lines: Vec<u64> = history
        .iter()
        .filter(|(_, line)| line.starts_with("retry: "))
        .map(|(at, _)| *at)
        .collect();
    assert_eq!(lines.len(), 1, "one retry line: {history:?}");
    history.remove(&lines[0]);
    assert_eq!(&next, before, "nothing else changes");
}

pub(super) fn note_of_any(doc: &InboxDoc) -> Option<&str> {
    match doc {
        InboxDoc::Answer { note, .. }
        | InboxDoc::Command { note, .. }
        | InboxDoc::PlanAnswer { note, .. }
        | InboxDoc::Message { note, .. } => note.as_deref(),
        _ => Some("another kind"),
    }
}

pub(super) fn command(kind: &str, item: Option<&str>) -> (InboxId, InboxDoc) {
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "command", "type": kind, "item": item,
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();
    (id("1793534400400-command-c"), doc)
}

/// [`taken_patch`] under the write guard.
pub(super) fn taken_guarded(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
) -> Patch {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

pub(super) fn local() -> HostName {
    HostName::new("local").unwrap()
}

/// `rules` in a context at `now`, as the Agents' tests read it: their states carry the agents
/// Setup ([`agents_rows`], [`agents_rated`]).
pub(super) fn in_agents_context<R>(rules: impl FnOnce(&WorkContext<'_>) -> R) -> R {
    in_agents_context_guarded(false, rules)
}

/// [`in_agents_context`] with the write guard `write_guard`.
pub(super) fn in_agents_context_guarded<R>(
    write_guard: bool,
    rules: impl FnOnce(&WorkContext<'_>) -> R,
) -> R {
    crate::domain::rules::in_context_guarded(&now(), &[], write_guard, rules)
}

/// A Run whose ratings landed: acme-demo-15 tracked `hand-off`, acme-demo-16
/// `standard` with `design: needed`, neither with a rating Question; no gate yet.
pub(super) fn agents_rated() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    *item = rated(item.clone(), "sonnet/high", "hand-off", Some("h1"));
    let item = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    *item = rated(item.clone(), "sonnet/high", "standard", Some("h2"));
    if let Some(rating) = item.rating.as_mut() {
        rating.design = crate::domain::rating::Design::Needed;
    }
    (
        with_rows(&state, agents_rows()),
        crate::domain::examples::agents_inbox(&inbox),
    )
}

/// The state as the store holds it after a restart: written and read back.
pub(super) fn reloaded(state: &HudState) -> HudState {
    serde_json::from_value(serde_json::to_value(state).unwrap()).unwrap()
}

/// The resumed Board commit of [`running`]'s Run, both Items read again.
pub(super) fn board_again() -> WorkResult {
    resumed(
        vec![row("acme/demo", 15), row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    )
}

/// The held call of these examples: one `held_call::rule_for` names.
pub(super) fn install() -> Value {
    json!({"tool": "Bash", "input": {"command": "npm install --save-exact left-pad",
        "description": "Install the package the check needs"}, "cwd": null})
}

pub(super) fn waiting_row() -> AgentRow {
    row_of("blocked", Some("waiting"), Some("input needed"))
}

/// acme-demo-15's Worker held on `call`: the commit's patch.
pub(super) fn held_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    call: &Value,
) -> Patch {
    apply_at(
        state,
        inbox,
        &polled(waiting_row(), "Needs a package.", Some(call.clone())),
    )
    .unwrap()
}

/// The one `permission` Question of `state`.
pub(super) fn permission_of(state: &HudState) -> (QuestionId, Question) {
    let found: Vec<_> = state
        .questions
        .iter()
        .filter(|(_, q)| matches!(q, Question::Permission { .. }))
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    (found[0].0.clone(), found[0].1.clone())
}

pub(super) const APPROVAL: &str = "1793534400100-approval-p1";

pub(super) fn approval(qid: &QuestionId, asked: &Question, decision: &str) -> InboxDoc {
    approval_via(qid, asked, decision, None)
}

/// [`approval`], sent from the paired device `via` when one is named (Remote Part B, Task 5).
pub(super) fn approval_via(
    qid: &QuestionId,
    asked: &Question,
    decision: &str,
    via: Option<&str>,
) -> InboxDoc {
    let mut doc = json!({"kind": "approval", "question": qid,
        "questionAskedAt": asked.asked_at(), "decision": decision,
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null});
    if let Some(device) = via {
        doc["via"] = json!(device);
    }
    serde_json::from_value(doc).unwrap()
}

pub(super) fn take_in(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc: &InboxDoc,
) -> Option<Taking> {
    in_context(&now(), &[], |ctx| {
        take(state, inbox, &id(APPROVAL), doc, ctx, BoardCommit::Landed)
    })
}

pub(super) fn relayed(
    qid: &QuestionId,
    decision: Decision,
    row: AgentRow,
    pending: Option<Value>,
) -> WorkResult {
    relayed_with(qid, decision, row, pending, None)
}

/// [`relayed`] with the job state's `needs` (F8).
pub(super) fn relayed_with(
    qid: &QuestionId,
    decision: Decision,
    row: AgentRow,
    pending: Option<Value>,
    needs: Option<&str>,
) -> WorkResult {
    worker_result(
        "acme-demo-15",
        WorkerEvent::Relay {
            inbox: id(APPROVAL),
            question: qid.clone(),
            decision,
            row: Some(row),
            tail: Some(TranscriptTail {
                found: true,
                last_text: Some("Needs a package.".to_owned()),
                ended: pending.is_none(),
                pending: pending.map(|call| serde_json::from_value(call).unwrap()),
                ..TranscriptTail::default()
            }),
            needs: needs.map(str::to_owned),
        },
    )
}

/// acme-demo-15's Worker held on [`install`], its `permission` Question asked, and the
/// user's `decision` in the inbox, untaken.
pub(super) fn decided_on(decision: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    decided_via(decision, None)
}

/// [`decided_on`], the decision sent from the paired device `via` when one is named.
pub(super) fn decided_via(
    decision: &str,
    via: Option<&str>,
) -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, mut inbox) = running();
    let held = held_on(&state, &inbox, &install()).state.unwrap();
    let (qid, asked) = permission_of(&held);
    inbox.insert(id(APPROVAL), approval_via(&qid, &asked, decision, via));
    (held, inbox, qid)
}

pub(super) fn approval_note(patch: &Patch) -> Option<&str> {
    match &patch.inbox[&id(APPROVAL)] {
        InboxDoc::Approval { note, .. } => note.as_deref(),
        _ => None,
    }
}

pub(super) fn gh15() -> WorkerName {
    WorkerName::new("gh-15").unwrap()
}

pub(super) const INSTALL: &str = "npm install --save-exact left-pad";

/// The Relay's patch for `decision`, and the state and inbox after it.
pub(super) fn relay_of(
    decision: &str,
) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    relay_via(decision, None)
}

/// [`relay_of`], the decision sent from the paired device `via` when one is named.
pub(super) fn relay_via(
    decision: &str,
    via: Option<&str>,
) -> (Patch, HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, mut inbox, qid) = decided_via(decision, via);
    let verdict = if decision == "allow" {
        Decision::Allow
    } else {
        Decision::Deny
    };
    let patch = apply_at(
        &state,
        &inbox,
        &relayed(&qid, verdict, waiting_row(), Some(install())),
    )
    .unwrap();
    inbox.extend(patch.inbox.clone());
    let next = patch.state.clone().unwrap();
    (patch, next, inbox, qid)
}

/// The relay landed: the copy `copy` (new id and sessionId) goes on.
pub(super) fn resumed_as(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    copy: &str,
) -> HudState {
    let event = worker_result(
        "acme-demo-15",
        WorkerEvent::Resumed {
            id: format!("fake-{copy}"),
            session_id: format!("session-{copy}"),
        },
    );
    apply_at(state, inbox, &event).unwrap().state.unwrap()
}

/// A row of the copy `copy`.
pub(super) fn copy_row(
    copy: &str,
    state: &str,
    status: Option<&str>,
    waiting: Option<&str>,
) -> AgentRow {
    let mut row = row_of(state, status, waiting);
    row.id = format!("fake-{copy}");
    row.session_id = Some(format!("session-{copy}"));
    row
}

pub(super) const SECOND: &str = "1793534400200-approval-p2";

pub(super) fn relayed_doc(
    doc: &str,
    qid: &QuestionId,
    decision: Decision,
    row: AgentRow,
    pending: Option<Value>,
) -> WorkResult {
    let mut result = relayed(qid, decision, row, pending);
    if let WorkOutcome::Worker {
        event: WorkerEvent::Relay { inbox, .. },
        ..
    } = &mut result.outcome
    {
        *inbox = id(doc);
    }
    result
}

pub(super) fn noted(patch: &Patch, doc: &str) -> Option<String> {
    match &patch.inbox[&id(doc)] {
        InboxDoc::Approval { note, .. } => note.clone(),
        _ => None,
    }
}

/// [`running`] with acme-demo-15 rated `rated` and its Worker running on it (its route's start
/// made and landed under the default bounds).
pub(super) fn running_on_the_cell(rated: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    item.rating.as_mut().unwrap().tier = crate::domain::examples::cell(rated);
    let mut route =
        crate::domain::routing::Route::new(crate::domain::examples::cell(rated), &bounds);
    route.start_made(&bounds, &now());
    route.start_landed();
    item.tier = Some(route.current());
    item.route = Some(route);
    (state, inbox)
}

/// When the test reading's windows reset: long after [`NOW`].
pub(super) const RESETS: &str = "2026-11-05T09:00:00.000Z";

/// `state` with the workspace's reading `workspace.usage` at `read_at`: the five hours and the week.
pub(super) fn with_reading(
    mut state: HudState,
    five_hour: Option<u64>,
    seven_day: Option<u64>,
    read_at: &str,
) -> HudState {
    let window = |percent: u64| crate::domain::workspace::UsageWindow {
        used_percentage: percent.into(),
        resets_at: at(RESETS),
    };
    state.workspace.usage = Some(crate::domain::Usage {
        model: "haiku".to_owned(),
        model_id: "claude-haiku-5-5".to_owned(),
        effort: Some("low".to_owned()),
        five_hour: five_hour.map(window),
        seven_day: seven_day.map(window),
        at: at(read_at),
    });
    state
}

/// The `doc` (id `doc_id`) taken with the usage window rule on, its probe's memory `facts`.
pub(super) fn taken_windowed(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    doc_id: &InboxId,
    doc: &InboxDoc,
    facts: &crate::domain::dispatch::WindowFacts,
) -> Patch {
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = crate::domain::rules::in_context_windowed(&now(), false, facts, |ctx| {
        take(state, &inbox, doc_id, doc, ctx, BoardCommit::Landed)
    });
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

/// The tail a Worker's turn ends on once its work is committed (P1 Task 8): its PR text, then
/// `READY:`.
pub(super) const READY_TAIL: &str = "Title: Done\n\nDone.\nREADY: 4f2c1ab";

/// The push of acme-demo-15's `gh-15` landed (P1 Task 10).
pub(super) fn pushed_result() -> WorkResult {
    result(
        START,
        WorkOutcome::Pushed {
            item: item_id("acme-demo-15"),
            outcome: crate::domain::publish::PushOutcome::Pushed {
                branch: "gh-15".to_owned(),
                head: "4f2c1ab0000000000000000000000000000000ab".to_owned(),
                committed_on: None,
                template: None,
            },
        },
    )
}

/// acme-demo-15's PR #`number` opened for `gh-15` (P1 Task 10).
pub(super) fn opened_result(number: u32) -> WorkResult {
    result(
        START,
        WorkOutcome::PrOpened {
            item: item_id("acme-demo-15"),
            branch: "gh-15".to_owned(),
            opened: Ok(crate::domain::publish::PrOpening::Created {
                number,
                url: format!("https://github.com/acme/demo/pull/{number}"),
            }),
            reviewers: None,
            ai: None,
            moved: None,
            assigned: None,
            project: None,
        },
    )
}

/// `state`'s acme-demo-15, at its publish's push, after the push of `gh-15` and the open of PR
/// #`number` (P1 Task 10): the Item in review, its Worker `done`.
pub(super) fn published(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    number: u32,
) -> HudState {
    let opening = apply_at(state, inbox, &pushed_result())
        .unwrap()
        .state
        .unwrap();
    apply_at(&opening, inbox, &opened_result(number))
        .unwrap()
        .state
        .unwrap()
}

/// `state`'s acme-demo-15 after its Worker's [`READY_TAIL`] (no Check set), its push and the
/// open of PR #`number`: where a `PR:` tail took it before P1 Task 10.
pub(super) fn ready_and_published(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    number: u32,
) -> HudState {
    let pushing = apply_at(state, inbox, &polled(ended_row(), READY_TAIL, None))
        .unwrap()
        .state
        .unwrap();
    published(&pushing, inbox, number)
}

/// The Item that holds the one agent slot in [`every_slot_taken`].
pub(super) const SLOT_HOLDER: &str = "acme-demo-98";

/// Takes every agent place, as a reached Max starts did before user-flow P3 (Ruling R3 ports
/// those tests here): the rules' contexts run on one machine of one agent at once
/// ([`one_place`]), and the Item [`SLOT_HOLDER`], with no PR, holds that place with a working
/// Worker.
pub(super) fn every_slot_taken(state: &mut HudState) {
    let holder: crate::domain::Item = serde_json::from_value(json!({
        "n": 98, "repo": "acme/demo", "title": "Holds the slot", "source": "board",
        "class": "todo", "worker": {"state": "working", "port": null, "id": "fake-acme-demo-98"},
        "pr": null, "next": null, "links": [], "history": {}
    }))
    .unwrap();
    put(state, item_id(SLOT_HOLDER), holder);
    one_place(state, 1);
}

/// Gives room again after [`every_slot_taken`], as a raised Max starts did: its holder's Worker
/// is done, and the machine runs the most agents at once (4), so the fixture's other working
/// Workers leave a place free.
pub(super) fn free_the_slot(state: &mut HudState) {
    let holder = state
        .items
        .get_mut(&item_id(SLOT_HOLDER))
        .expect("the holder");
    holder.worker.as_mut().expect("its Worker").state = WorkerState::Done;
    one_place(state, 4);
}

/// Runs this test's rules contexts on one machine, `local`, with `agents` agents at once and
/// a clone of each repository of `state` and of the fixtures (issue #35: the machine's agents
/// at once is the one limit; `rules::one_place_for_tests`).
pub(super) fn one_place(state: &HudState, agents: u8) {
    let mut repos: BTreeSet<RepoName> = state
        .items
        .values()
        .filter_map(|item| RepoName::new(&item.repo).ok())
        .collect();
    repos.extend(
        crate::domain::setup_card::examples::REPOS
            .iter()
            .filter_map(|repo| RepoName::new(*repo).ok()),
    );
    crate::domain::rules::one_place_for_tests(Some((agents, repos.into_iter().collect())));
}

/// The hold line of [`every_slot_taken`] and [`one_place`]: every place on the one machine
/// taken (P3 Task 7, `Held::Machine`).
pub(super) fn slot_line() -> String {
    crate::domain::dispatch::Held::Machine(local()).next()
}

/// Puts `item` in `state` as `id`, in its newest batch (an Item a test adds to a batch).
pub(super) fn put(state: &mut HudState, id: ItemId, mut item: crate::domain::Item) {
    item.batch = state.workspace.last().map(|batch| batch.id.clone());
    state.items.insert(id, item);
}

/// `state` as if the flows docs of `inbox` had been taken before each Item's first start: each
/// Item that holds a copy of its flow (D3, P4 Task 4) takes it from `inbox` now. A test that
/// changes a flow after `running()` reads its change through this, as a live Item would only
/// after the user's RETRY.
pub(super) fn flows_set_before_the_start(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> HudState {
    let mut state = state.clone();
    let frozen: Vec<ItemId> = state
        .items
        .iter()
        .filter(|(_, item)| item.flow_run.is_some())
        .map(|(id, _)| id.clone())
        .collect();
    for id in frozen {
        let item = &state.items[&id];
        let flow = crate::domain::flow::flow_of(
            &state,
            inbox,
            &item.repo,
            &item
                .flow
                .clone()
                .unwrap_or_else(crate::domain::FlowId::feature),
        );
        state.items.get_mut(&id).unwrap().flow_run = Some(std::sync::Arc::new(flow));
    }
    state
}

/// The stop of acme-demo-15's session that its turn end adds (bounded resources, Task 12): a
/// `READY:`, `QUESTION:`, `FIXED:` or `BLOCKED:` end lands with it beside its other work.
pub(super) fn turn_end_stop() -> Work {
    Work::Stop {
        item: item_id("acme-demo-15"),
        id: "fake-acme-demo-15".to_owned(),
        then: None,
    }
}
