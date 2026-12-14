//! Issue #83: the server environment values and the fixed QA port. One Item at a time serves
//! its QA on the fixed port; the others wait at the QA step, and the port goes to the Item that
//! waited longest when its holder's QA ends.

use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::flow_step::FlowStep;

const ITEM: &str = "acme-demo-15";
const OTHER: &str = "acme-demo-16";
const SHA: &str = "3f9a2c1";
const OTHER_SHA: &str = "9e8d7c6";
const URL: &str = "http://127.0.0.1:3000/sort";

/// acme/demo with a Check, a dev server on 4100 whose Worker ports start at 4111, the value
/// `BASE_URL` and, with `fixed`, the fixed QA port 3000.
fn rows(fixed: bool) -> Value {
    let mut rows = crate::domain::examples::merged(
        crate::domain::examples::dev_rows(4111),
        json!({"checks": ["npm test"],
            "serverEnv": [{"name": "BASE_URL", "value": "http://localhost:{port}"}]}),
    );
    if fixed {
        rows["qaPort"] = json!(3000);
    }
    rows
}

/// acme-demo-15's Worker running on port 4111 (and acme-demo-16's on 4112, started too).
fn both_running(fixed: bool) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let state = apply_at(&state, &inbox, &started(OTHER, false))
        .unwrap()
        .state
        .unwrap();
    let mut state = with_rows(&state, rows(fixed));
    for (item, port) in [(ITEM, 4111), (OTHER, 4112)] {
        let worker = state
            .items
            .get_mut(&item_id(item))
            .unwrap()
            .worker
            .as_mut()
            .unwrap();
        worker.port = Some(port);
    }
    (state, inbox)
}

fn ready(sha: &str) -> WorkResult {
    polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {sha}"),
        None,
    )
}

fn passed(sha: &str) -> WorkResult {
    result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM),
            sha: sha.to_owned(),
            result: ChecksResult::Passed,
            ignored: None,
            changed: None,
        },
    )
}

/// acme-demo-15's READY and its checks' pass, on `state`.
fn through_the_checks(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let checking = apply_at(state, inbox, &ready(SHA)).unwrap().state.unwrap();
    apply_at(&checking, inbox, &passed(SHA)).unwrap()
}

/// Each QA server `patch` starts (bounded resources, Task 11), by Item: its port, its commit
/// and its environment values filled with the port.
fn serves(patch: &Patch) -> Vec<(String, u16, String, Vec<String>)> {
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::ServeQa {
                item,
                port,
                sha,
                env,
                ..
            } => Some((
                item.as_str().to_owned(),
                *port,
                sha.clone(),
                crate::domain::qa_port::filled(env, *port),
            )),
            _ => None,
        })
        .collect()
}

/// `state` with acme-demo-16 in its QA on the fixed port: the engine started its QA server.
fn other_in_qa(mut state: HudState) -> HudState {
    let other = state.items.get_mut(&item_id(OTHER)).unwrap();
    other.add_line(&now(), crate::domain::checks::qa_server_line(OTHER_SHA));
    state
}

/// Acceptance: a Worker's server gets its own port in the configured environment values.
#[test]
fn the_qa_serve_names_the_workers_port_in_the_environment_values() {
    let (state, inbox) = both_running(false);

    let patch = through_the_checks(&state, &inbox);

    assert_eq!(
        serves(&patch),
        [(
            ITEM.to_owned(),
            4111,
            SHA.to_owned(),
            vec!["BASE_URL=http://localhost:4111".to_owned()]
        )]
    );
}

/// Acceptance: with the fixed port, the QA serves on it, so the QA card's address is on it.
#[test]
fn with_a_fixed_port_the_qa_serves_on_it() {
    let (state, inbox) = both_running(true);

    let patch = through_the_checks(&state, &inbox);

    assert_eq!(
        serves(&patch),
        [(
            ITEM.to_owned(),
            3000,
            SHA.to_owned(),
            vec!["BASE_URL=http://localhost:3000".to_owned()]
        )]
    );
    assert_eq!(
        lines_of(&patch.state.unwrap(), ITEM, "QA server starts at 3f9a2c1"),
        1
    );
}

/// One Item at a time: while acme-demo-16 is in its QA on the port, acme-demo-15 waits at the
/// QA step with its commit, and nothing is sent.
#[test]
fn a_second_item_waits_for_the_fixed_port() {
    let (state, inbox) = both_running(true);

    let patch = through_the_checks(&other_in_qa(state), &inbox);

    assert_eq!(serves(&patch), []);
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        item.next.as_deref(),
        Some("waits for the QA port :3000 (#16 is in QA)")
    );
    assert_eq!(item.step, Some(FlowStep::Qa));
    assert_eq!(lines_of(&next, ITEM, "QA port :3000: waits at 3f9a2c1"), 1);
    assert_eq!(lines_of(&next, ITEM, "QA server starts at 3f9a2c1"), 0);
}

/// Without the fixed port, two Items serve their QA at once, each on its own port.
#[test]
fn without_a_fixed_port_nothing_waits() {
    let (state, inbox) = both_running(false);

    let patch = through_the_checks(&other_in_qa(state), &inbox);

    assert_eq!(serves(&patch).len(), 1);
}

/// The waiting state of acme-demo-15 (its checks passed while acme-demo-16 held the port).
fn waiting() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = both_running(true);
    let patch = through_the_checks(&other_in_qa(state), &inbox);
    (patch.state.unwrap(), inbox)
}

/// The holder stopped (Stop the agent: blocked) frees the port: the waiter's QA server starts
/// on it in the same commit.
#[test]
fn a_stopped_holder_hands_the_port_on() {
    let (state, inbox) = waiting();
    let (doc_id, stop) = command("stopAgent", Some(OTHER));

    let patch = taken_patch(&state, &inbox, &doc_id, &stop);

    let served = serves(&patch);
    assert_eq!(served.len(), 1, "{:?}", patch.work);
    assert_eq!(served[0].0, ITEM);
    assert_eq!(served[0].1, 3000);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "QA server starts at 3f9a2c1"), 1);
}

/// `state` with acme-demo-16 the waiter (at `OTHER_SHA`) and acme-demo-15 the holder, its QA
/// card asked on the port and its Worker resumed with the verdict.
fn fifteen_holds() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = both_running(true);
    let holder = state.items.get_mut(&item_id(ITEM)).unwrap();
    holder.add_line(&now(), crate::domain::checks::qa_server_line(SHA));
    holder.add_line(&now(), format!("QA: {URL} @ {SHA}"));
    holder.add_line(&now(), "checks passed at 3f9a2c1".to_owned());
    let waiter = state.items.get_mut(&item_id(OTHER)).unwrap();
    waiter.add_line(&now(), format!("ready at {OTHER_SHA}"));
    waiter.add_line(&now(), crate::domain::qa_port::wait_line(3000, OTHER_SHA));
    waiter.step = Some(FlowStep::Qa);
    waiter.next = Some("waits for the QA port :3000 (#15 is in QA)".to_owned());
    waiter.worker.as_mut().unwrap().state = WorkerState::Blocked;
    (state, inbox)
}

/// The holder's `READY:` after `qa: pass` frees the port: the waiter's QA server starts.
#[test]
fn the_holders_ready_after_its_qa_hands_the_port_on() {
    let (state, inbox) = fifteen_holds();
    let after_qa = polled(
        ended_row(),
        &format!("Title: Sort the list\n\nQA passed.\nREADY: {SHA}"),
        None,
    );

    let patch = apply_at(&state, &inbox, &after_qa).unwrap();

    let served = serves(&patch);
    assert_eq!(served.len(), 1, "{:?}", patch.work);
    assert_eq!(served[0].0, OTHER);
    assert_eq!((served[0].1, served[0].2.as_str()), (3000, OTHER_SHA));
}

/// The holder's `READY:` after a QA fail's fix frees the port too: its checks run on the new
/// commit, and the waiter serves first.
#[test]
fn the_holders_fix_after_a_qa_fail_hands_the_port_on() {
    let (state, inbox) = fifteen_holds();
    let after_fail = polled(
        ended_row(),
        "Title: Sort the list\n\nFixed QA2.\nREADY: 4b5c6d7",
        None,
    );

    let patch = apply_at(&state, &inbox, &after_fail).unwrap();

    assert_eq!(
        serves(&patch)
            .iter()
            .map(|(item, ..)| item.as_str())
            .collect::<Vec<_>>(),
        [OTHER]
    );
}

/// One Item at a time over the whole workspace: a holder in another view (here a loose Item,
/// out of acme-demo-15's batch) holds the port too.
#[test]
fn a_holder_outside_the_batch_holds_the_port_too() {
    let (state, inbox) = both_running(true);
    let mut state = other_in_qa(state);
    state.items.get_mut(&item_id(OTHER)).unwrap().batch = None;

    let patch = through_the_checks(&state, &inbox);

    assert_eq!(serves(&patch), []);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some("waits for the QA port :3000 (#16 is in QA)")
    );
}

/// While the workspace is paused the turn's QA server start is held, as every step's next work
/// is, and goes at Resume.
#[test]
fn a_turn_while_paused_is_held() {
    let (mut state, inbox) = waiting();
    state.workspace.paused = Some(serde_json::from_value(json!({"at": NOW})).unwrap());
    let (doc_id, stop) = command("stopAgent", Some(OTHER));

    let patch = taken_patch(&state, &inbox, &doc_id, &stop);

    assert_eq!(serves(&patch), []);
    let next = patch.state.unwrap();
    let held = &next.workspace.paused.as_ref().unwrap().held;
    let held_serves = serves(&Patch {
        work: held.clone(),
        ..Patch::default()
    });
    assert_eq!(held_serves.len(), 1, "{held:?}");
}

/// A fixed QA port that the dev server listens on (set in another layer) cannot serve the
/// Item's commit: the QA serves on the Worker's own port, and the history says why, once.
#[test]
fn a_fixed_port_on_the_dev_servers_port_says_why_it_is_not_used() {
    let (state, inbox) = both_running(false);
    let mut rows = rows(false);
    rows["qaPort"] = json!(4100);
    let state = with_rows(&state, rows);

    let patch = through_the_checks(&state, &inbox);

    assert_eq!(serves(&patch)[0].1, 4111, "{:?}", patch.work);
    assert_eq!(
        lines_of(
            &patch.state.unwrap(),
            ITEM,
            "QA port :4100 is the dev server's own port: the QA serves on the Worker's port"
        ),
        1
    );
}

// Review desk Task 17d: a deep review's QA waits for the same fixed port, in one line with the
// Items' QA.

/// acme/demo's review item #482, its deep review's draft ready at its head on the machine
/// `box`.
const REVIEW: &str = "acme-demo-482";

fn with_review(mut state: HudState) -> HudState {
    use crate::domain::review_items::{DeepReview, DeepState, ReviewDraft, ReviewStart};
    let mut item: crate::domain::Item = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/item-review-request.json"
    ))
    .unwrap();
    item.repo = "acme/demo".to_owned();
    item.batch = state.items[&item_id(ITEM)].batch.clone();
    let review = item.requested_review.as_mut().unwrap();
    let head = review.head.clone();
    review.started = Some(ReviewStart {
        head: head.clone(),
        request: 0,
        card: QuestionId::new("b1-1").unwrap(),
        at: now(),
        automatic: false,
        answered: false,
        kept: false,
        by_rule: false,
    });
    review.deep = Some(DeepReview {
        head,
        state: DeepState::Ready,
        draft: Some(ReviewDraft {
            summary: "No findings.".to_owned(),
            threads: Vec::new(),
            proposed: crate::domain::review_write::ReviewEvent::Approve,
            findings: None,
            reviewers: None,
            checks: None,
        }),
        qa: None,
        worktree: "gh-482-deep".to_owned(),
        diff_lines: None,
        machine: Some(HostName::new("box").unwrap()),
    });
    state.items.insert(item_id(REVIEW), item);
    state
}

fn press_deep_qa(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> Patch {
    let (doc_id, doc) = command("deepReviewQa", Some(REVIEW));
    taken_patch(state, inbox, &doc_id, &doc)
}

/// What `qa_port::turns` gives the QA of `kind` of `id` in `state`.
fn turn_of(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    (id, kind): (&str, QaKind),
) -> Option<Turn> {
    crate::domain::qa_port::turns((state, None), inbox)
        .into_iter()
        .find(|(of, at, ..)| of.as_str() == id && *at == kind)
        .map(|(.., turn)| turn)
}

use crate::domain::qa_port::{QaKind, Turn};

/// An Item's own QA holds the port: the deep review's QA waits, its turn naming the holder,
/// and nothing is served.
#[test]
fn a_deep_qa_waits_while_an_items_qa_holds_the_port() {
    let (state, inbox) = both_running(true);
    let state = with_review(other_in_qa(state));

    let patch = press_deep_qa(&state, &inbox);

    assert_eq!(serves(&patch), []);
    let next = patch.state.unwrap();
    assert_eq!(
        turn_of(&next, &inbox, (REVIEW, QaKind::Deep)),
        Some(Turn::Wait(
            "waits for the QA port :3000 (#16 is in QA)".to_owned()
        ))
    );
}

/// A deep review's QA holds the port: an Item whose checks pass waits, its `next` naming the
/// review item.
#[test]
fn an_items_qa_waits_while_a_deep_qa_holds_the_port() {
    let (state, inbox) = both_running(true);
    let holding = press_deep_qa(&with_review(state), &inbox);
    assert_eq!(serves(&holding).len(), 1, "the port was free");

    let patch = through_the_checks(&holding.state.unwrap(), &inbox);

    assert_eq!(serves(&patch), []);
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some("waits for the QA port :3000 (#482 is in QA)")
    );
}

/// Task 17e: a deep review's QA that took a free Worker port (its Setup had no fixed port
/// then) neither waits for the fixed port nor holds it: an Item whose checks pass serves at once.
#[test]
fn a_free_port_deep_qa_does_not_wait_for_or_hold_the_fixed_port() {
    let (state, inbox) = both_running(true);
    let mut state = with_review(state);
    let deep = state
        .items
        .get_mut(&item_id(REVIEW))
        .unwrap()
        .requested_review
        .as_mut()
        .unwrap()
        .deep
        .as_mut()
        .unwrap();
    deep.qa = Some(crate::domain::review_items::DeepQa {
        verdicts: Vec::new(),
        error: None,
        state: crate::domain::review_items::DeepQaState::Serving,
        url: None,
        tests: Vec::new(),
        login: None,
        port: Some(4113),
    });

    let patch = through_the_checks(&state, &inbox);

    assert_eq!(
        serves(&patch).first().map(|serve| serve.1),
        Some(3000),
        "{:?}",
        patch.work
    );
    assert_eq!(
        turn_of(&patch.state.unwrap(), &inbox, (REVIEW, QaKind::Deep)),
        None
    );
}

/// `state` (acme-demo-15 waits behind acme-demo-16 since NOW) with the deep review's QA
/// waiting too, its place in the line taken at `since`.
fn both_kinds_wait(since: &str) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = waiting();
    let mut state = with_review(state);
    let item = state.items.get_mut(&item_id(REVIEW)).unwrap();
    let deep = item
        .requested_review
        .as_mut()
        .unwrap()
        .deep
        .as_mut()
        .unwrap();
    let head = deep.head.clone();
    deep.qa = Some(crate::domain::review_items::DeepQa {
        verdicts: Vec::new(),
        error: None,
        state: crate::domain::review_items::DeepQaState::Waiting,
        url: None,
        tests: Vec::new(),
        login: None,
        port: None,
    });
    item.add_line(
        &at(since),
        crate::domain::deep_review::qa::wait_line(3000, &head),
    );
    (state, inbox)
}

/// When the holder stops, the QA that waited longest gets the port, whatever its kind.
#[test]
fn the_oldest_waiter_of_either_kind_gets_the_port() {
    let (doc_id, stop) = command("stopAgent", Some(OTHER));

    let (earlier, inbox) = both_kinds_wait("2026-11-01T11:00:00.000Z");
    let patch = taken_patch(&earlier, &inbox, &doc_id, &stop);
    let served: Vec<String> = serves(&patch).into_iter().map(|(id, ..)| id).collect();
    assert_eq!(served, [REVIEW.to_owned()]);
    let next = patch.state.unwrap();
    assert!(
        next.items[&item_id(ITEM)]
            .next
            .as_deref()
            .is_some_and(|next| next.starts_with("waits for the QA port :3000")),
        "{:?}",
        next.items[&item_id(ITEM)].next
    );
    assert_eq!(
        turn_of(&next, &inbox, (ITEM, QaKind::Item)),
        Some(Turn::Wait(
            "waits for the QA port :3000 (#482 is in QA)".to_owned()
        ))
    );

    let (later, inbox) = both_kinds_wait("2026-11-01T12:30:00.000Z");
    let patch = taken_patch(&later, &inbox, &doc_id, &stop);
    let served: Vec<String> = serves(&patch).into_iter().map(|(id, ..)| id).collect();
    assert_eq!(served, [ITEM.to_owned()]);
    assert_eq!(
        turn_of(&patch.state.unwrap(), &inbox, (REVIEW, QaKind::Deep)),
        Some(Turn::Wait(
            "waits for the QA port :3000 (#15 is in QA)".to_owned()
        ))
    );
}
