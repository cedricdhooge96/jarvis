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

/// Each `qa-serve:` text `patch` resumes a session with, by Item.
fn serves(patch: &Patch) -> Vec<(String, String)> {
    let resume = |work: &Work| match work {
        Work::Resume { item, text, .. } if text.starts_with("qa-serve:") => {
            Some((item.as_str().to_owned(), text.clone()))
        }
        _ => None,
    };
    patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Stop { then, .. } => then.as_deref().and_then(resume),
            other => resume(other),
        })
        .collect()
}

/// `state` with acme-demo-16 in its QA on the fixed port: a `qa-serve:` went to it.
fn other_in_qa(mut state: HudState) -> HudState {
    let other = state.items.get_mut(&item_id(OTHER)).unwrap();
    other.add_line(&now(), crate::domain::checks::qa_serve_line(OTHER_SHA));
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
            "qa-serve: the checks passed at 3f9a2c1. Start your dev server on port 4111 serving \
             this commit and end with 'QA: <url> @ <sha>'. Start the dev server on port 4111 \
             with these environment values set in its environment, over any value a copied \
             file holds: `BASE_URL=http://localhost:4111`."
                .to_owned()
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
            "qa-serve: the checks passed at 3f9a2c1. Start your dev server on port 3000 serving \
             this commit and end with 'QA: <url> @ <sha>'. Start the dev server on port 3000 \
             with these environment values set in its environment, over any value a copied \
             file holds: `BASE_URL=http://localhost:3000`."
                .to_owned()
        )]
    );
    assert_eq!(
        lines_of(&patch.state.unwrap(), ITEM, "qa-serve sent at 3f9a2c1"),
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
    assert_eq!(lines_of(&next, ITEM, "qa-serve sent at 3f9a2c1"), 0);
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

/// The holder stopped (Stop the agent: blocked) frees the port: the waiter gets its
/// `qa-serve:` on it in the same commit.
#[test]
fn a_stopped_holder_hands_the_port_on() {
    let (state, inbox) = waiting();
    let (doc_id, stop) = command("stopAgent", Some(OTHER));

    let patch = taken_patch(&state, &inbox, &doc_id, &stop);

    let served = serves(&patch);
    assert_eq!(served.len(), 1, "{:?}", patch.work);
    assert_eq!(served[0].0, ITEM);
    assert!(served[0].1.contains("on port 3000"), "{}", served[0].1);
    let next = patch.state.unwrap();
    assert_eq!(lines_of(&next, ITEM, "qa-serve sent at 3f9a2c1"), 1);
}

/// `state` with acme-demo-16 the waiter (at `OTHER_SHA`) and acme-demo-15 the holder, its QA
/// card asked on the port and its Worker resumed with the verdict.
fn fifteen_holds() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = both_running(true);
    let holder = state.items.get_mut(&item_id(ITEM)).unwrap();
    holder.add_line(&now(), crate::domain::checks::qa_serve_line(SHA));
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

/// The holder's `READY:` after `qa: pass` frees the port: the waiter gets its `qa-serve:`.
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
    assert!(
        served[0].1.starts_with(
            "qa-serve: the checks passed at 9e8d7c6. Start your dev server on port 3000"
        ),
        "{}",
        served[0].1
    );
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
            .map(|(item, _)| item.as_str())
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

/// While the workspace is paused the turn's `qa-serve:` is held, as every `qa-serve:` is, and
/// goes at Resume.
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

    assert!(
        serves(&patch)[0].1.contains("on port 4111"),
        "{:?}",
        patch.work
    );
    assert_eq!(
        lines_of(
            &patch.state.unwrap(),
            ITEM,
            "QA port :4100 is the dev server's own port: the QA serves on the Worker's port"
        ),
        1
    );
}
