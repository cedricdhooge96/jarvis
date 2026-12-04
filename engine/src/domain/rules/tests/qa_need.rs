//! Issue #77: Jarvis decides per change if manual QA is necessary (`domain::qa_need`), shows the
//! decision with its reason, and lets the user override it in each direction.

use super::*;
use crate::domain::checks::ChecksResult;
use crate::domain::flow_step::FlowStep;
use crate::domain::qa_need::{QA_DECISION_WAITS, RUN_QA_ANYWAY, SKIP_QA};

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";

/// acme-demo-15's Worker on port 4111 in a repository with a Check and a dev server, after its
/// `READY: <SHA>`: its checks run.
fn checking_served() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = running();
    let rows = crate::domain::examples::merged(
        crate::domain::examples::dev_rows(4111),
        json!({"checks": ["npm test"]}),
    );
    let mut state = with_rows(&state, rows);
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .port = Some(4111);
    let ready = polled(
        ended_row(),
        &format!("Title: Sort the list\n\nIt sorts by name.\nREADY: {SHA}"),
        None,
    );
    let checking = apply_at(&state, &inbox, &ready).unwrap().state.unwrap();
    (checking, inbox)
}

/// The checks' pass at `SHA`, their diff `paths`.
fn passed_on(paths: &[&str]) -> WorkResult {
    super::result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM),
            sha: SHA.to_owned(),
            result: ChecksResult::Passed,
            ignored: None,
            changed: Some(paths.iter().map(|path| (*path).to_owned()).collect()),
        },
    )
}

/// Whether `patch` asks the Worker's session to serve the change for QA (`qa-serve:`).
fn serves(patch: &Patch) -> bool {
    patch.work.iter().any(|work| match work {
        Work::Stop { then, .. } => {
            matches!(then.as_deref(), Some(Work::Resume { text, .. }) if text.starts_with("qa-serve:"))
        }
        Work::Resume { text, .. } => text.starts_with("qa-serve:"),
        _ => false,
    })
}

/// Whether `patch` runs any QA work: the serve, the dev servers' check or the QA author.
fn runs_qa(patch: &Patch) -> bool {
    serves(patch)
        || patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Qa { .. } | Work::Serve { .. }))
}

/// The Item's open decision card in `state`: its id and Question.
fn decision_card(state: &HudState) -> (QuestionId, Question) {
    let (qid, question) = state
        .questions
        .iter()
        .find(|(qid, _)| qid.as_str().starts_with(&format!("{ITEM}-qa-need-")))
        .expect("a QA decision card");
    (qid.clone(), question.clone())
}

/// Criterion 1: a test-only diff gets "No manual QA" with its reason, and no QA work runs: no
/// serve, no dev server check and no QA author call. The card shows the decision and its reason
/// with "Skip QA" and "Run QA anyway", and the Item waits on it.
#[test]
fn a_test_only_change_gets_no_manual_qa_and_no_author_call() {
    let (state, inbox) = checking_served();

    let patch = apply_at(
        &state,
        &inbox,
        &passed_on(&["src/sort.test.ts", "tests/e2e/sort.spec.ts"]),
    )
    .unwrap();

    assert!(!runs_qa(&patch), "{:?}", patch.work);
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { .. })),
        "the PR waits for the decision: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let (qid, card) = decision_card(&next);
    assert!(patch.asked.contains(&qid));
    let Question::Choice {
        question,
        options,
        recommended,
        ..
    } = &card
    else {
        panic!("a choice: {card:?}");
    };
    assert_eq!(question, "No manual QA: test files only");
    assert_eq!(options, &vec![SKIP_QA.to_owned(), RUN_QA_ANYWAY.to_owned()]);
    assert_eq!(recommended.as_deref(), Some(SKIP_QA));
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(QA_DECISION_WAITS));
    assert_eq!(item.step, Some(FlowStep::Qa));
    assert_eq!(lines_of(&next, ITEM, "No manual QA: test files only"), 1);
}

/// Criterion 2: a diff that changes a sign-in page gets full QA: the session is asked to serve
/// the change for the QA author's plan, no decision card is asked, and the history says why.
#[test]
fn a_sign_in_page_change_gets_full_qa() {
    let (state, inbox) = checking_served();

    let patch = apply_at(
        &state,
        &inbox,
        &passed_on(&["src/pages/SignIn.tsx", "src/pages/SignIn.test.tsx"]),
    )
    .unwrap();

    assert!(serves(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(
        !next
            .questions
            .keys()
            .any(|qid| qid.as_str().contains("-qa-need-")),
        "no decision card on full QA"
    );
    assert_eq!(
        lines_of(
            &next,
            ITEM,
            "Full QA: a sign-in or auth file changed: src/pages/SignIn.tsx"
        ),
        1
    );
    assert_eq!(
        crate::domain::publish::manual_qa(&next, &inbox, &item_id(ITEM)).as_deref(),
        Some("QA decision: Full QA: a sign-in or auth file changed: src/pages/SignIn.tsx")
    );
}

/// A change the rule cannot place (a source file no UI or sign-in path names) is the QA
/// author's to decide, as before: served, no card, no decision line.
#[test]
fn a_change_the_rule_cannot_place_goes_to_the_qa_author() {
    let (state, inbox) = checking_served();

    let patch = apply_at(&state, &inbox, &passed_on(&["src/sort.ts"])).unwrap();

    assert!(serves(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(
        !next
            .questions
            .keys()
            .any(|qid| qid.as_str().contains("-qa-need-"))
    );
}

/// The test-only Item at its decision card, and the card's id.
fn at_the_decision() -> (HudState, BTreeMap<InboxId, InboxDoc>, QuestionId) {
    let (state, inbox) = checking_served();
    let patch = apply_at(&state, &inbox, &passed_on(&["src/sort.test.ts"])).unwrap();
    let next = patch.state.unwrap();
    let (qid, _) = decision_card(&next);
    (next, inbox, qid)
}

/// Criterion 3, one way: Skip QA on the "No manual QA" card goes on to the publish, with no QA
/// work, and the history names the user's choice.
#[test]
fn skip_qa_on_the_decision_card_goes_to_the_publish() {
    let (state, inbox, qid) = at_the_decision();
    let (doc_id, doc) = answer_to(&state, &qid, SKIP_QA);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(!runs_qa(&patch), "{:?}", patch.work);
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { .. })),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].step, Some(FlowStep::Publish));
    assert_eq!(lines_of(&next, ITEM, "You chose Skip QA"), 1);
    // The PR body states the decision and its reason, and the user's choice.
    assert_eq!(
        crate::domain::publish::manual_qa(&next, &inbox, &item_id(ITEM)).as_deref(),
        Some("QA decision: No manual QA: test files only. You chose Skip QA.")
    );
}

/// Criterion 3, the other way: Run QA anyway on the "No manual QA" card asks the session to
/// serve the change, and the QA goes as on a full decision.
#[test]
fn run_qa_anyway_on_the_decision_card_serves_the_change() {
    let (state, inbox, qid) = at_the_decision();
    let (doc_id, doc) = answer_to(&state, &qid, RUN_QA_ANYWAY);

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(serves(&patch), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(next.items[&item_id(ITEM)].step, Some(FlowStep::Qa));
    assert_eq!(lines_of(&next, ITEM, "You chose Run QA anyway"), 1);
}

/// Any other answer to the decision card is refused, and the card stays open.
#[test]
fn a_free_answer_to_the_decision_card_is_refused() {
    let (state, inbox, qid) = at_the_decision();
    let (doc_id, doc) = answer_to(&state, &qid, "maybe later");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    assert!(note_of_any(&patch.inbox[&doc_id]).is_some());
    assert_eq!(patch.state, None);
}
