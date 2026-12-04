//! Issue #134: the merge questions that show inside the MERGE? card, each carrying the card's
//! facts (`merge: Some(..)`): a merge with a check red or missing, a merge right after a
//! conflict fix; and an open question about an approval takes the facts of a later read.

use super::pr_reads::{answered, in_review, merge_of, open, open_case};
use super::*;
use crate::domain::follow::{Fix, fix_sent_line};
use crate::domain::pr_facts::{MergeStateStatus, PrFacts};

const ITEM: &str = "acme-demo-15";

/// "ready to merge" with the size of its change read.
fn ready() -> PrFacts {
    let mut ready = open_case("ready to merge");
    ready.changed_files = 5;
    ready.additions = 182;
    ready.deletions = 12;
    ready
}

/// `ready()` with the check `lint` red, which GitHub does not require (`UNSTABLE`).
fn red() -> PrFacts {
    let mut facts = ready();
    facts.merge_state = MergeStateStatus::Unstable;
    facts.failing = vec!["lint".to_owned()];
    facts.checks.fail = 1;
    facts.gates[1] = false;
    facts
}

/// `ready()` that GitHub holds (`BLOCKED`) with no check red or running and no review missing:
/// a required check that never reported.
fn missing() -> PrFacts {
    let mut facts = ready();
    facts.merge_state = MergeStateStatus::Blocked;
    facts.gates[0] = false;
    facts
}

/// The state of acme-demo-15 after Jarvis sent the fix `fix` at the head of `facts`.
fn fixed(fix: &Fix, facts: &PrFacts) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), fix_sent_line(fix, &facts.head, None));
    (state, inbox)
}

/// acme-demo-15 in review under the Setup's merge ask off (its flow is read again).
fn merge_ask_off() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = in_review();
    crate::domain::examples::set_flows(&mut inbox, "acme/demo", json!({"mergeAsk": false}));
    state.items.get_mut(&item_id(ITEM)).unwrap().flow_run = None;
    (state, inbox)
}

/// The merge question the read of `facts` asks on `state`.
fn asked_by(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &PrFacts,
) -> (QuestionId, Question) {
    let patch = apply_at(state, inbox, &open(facts.clone())).unwrap();
    assert!(merge_of(&patch.work).is_none(), "{:?}", patch.work);
    let id = patch.asked[0].clone();
    let question = patch.state.unwrap().questions[&id].clone();
    (id, question)
}

#[test]
fn a_red_check_the_fix_left_asks_inside_the_merge_card() {
    let facts = red();
    let (state, inbox) = fixed(&Fix::Checks(vec!["lint".to_owned()]), &facts);

    let (_, question) = asked_by(&state, &inbox, &facts);

    let Question::Choice {
        question,
        options,
        recommended,
        merge: Some(merge),
        ..
    } = question
    else {
        panic!("a merge question carries the card's facts");
    };
    assert_eq!(question, "Merge #31 with lint red?");
    assert_eq!(options, ["Wait", "Merge now"]);
    assert_eq!(recommended.as_deref(), Some("Wait"));
    assert_eq!((merge.pr, merge.head.as_str()), (31, facts.head.as_str()));
    assert_eq!(
        (merge.files, merge.additions, merge.deletions),
        (5, 182, 12)
    );
}

#[test]
fn a_red_check_is_fixed_before_it_is_asked() {
    let facts = red();
    let (state, inbox) = in_review();

    let patch = apply_at(&state, &inbox, &open(facts)).unwrap();

    assert!(patch.asked.is_empty(), "the Worker fixes it first");
}

#[test]
fn merge_now_merges_a_pr_with_a_red_check_at_its_head() {
    let facts = red();
    let (state, inbox) = fixed(&Fix::Checks(vec!["lint".to_owned()]), &facts);

    let (state, inbox, _) = answered(&state, &inbox, &facts, "Merge now");
    let read = apply_at(&state, &inbox, &open(facts.clone())).unwrap();

    assert_eq!(
        merge_of(&read.work).map(|order| order.head.as_str()),
        Some(facts.head_oid.as_str())
    );
}

#[test]
fn a_wait_answer_merges_nothing_and_asks_nothing_more() {
    let facts = red();
    let (state, inbox) = fixed(&Fix::Checks(vec!["lint".to_owned()]), &facts);

    let (state, inbox, _) = answered(&state, &inbox, &facts, "Wait");

    let read = apply_at(&state, &inbox, &open(facts));
    assert!(
        read.as_ref()
            .is_none_or(|patch| patch.asked.is_empty() && merge_of(&patch.work).is_none()),
        "{read:?}"
    );
}

#[test]
fn a_check_that_never_reported_asks_inside_the_merge_card() {
    let facts = missing();
    let (state, inbox) = in_review();

    let (_, question) = asked_by(&state, &inbox, &facts);

    let Question::Choice {
        question,
        options,
        merge: Some(merge),
        ..
    } = question
    else {
        panic!("a merge question carries the card's facts");
    };
    assert_eq!(question, "Merge #31 with a required check missing?");
    assert_eq!(options, ["Wait", "Merge now"]);
    assert_eq!(merge.pr, 31);
}

#[test]
fn merge_now_merges_a_pr_with_a_check_missing() {
    let facts = missing();
    let (state, inbox) = in_review();

    let (state, inbox, _) = answered(&state, &inbox, &facts, "Merge now");
    let read = apply_at(&state, &inbox, &open(facts.clone())).unwrap();

    assert_eq!(
        merge_of(&read.work).map(|order| order.head.as_str()),
        Some(facts.head_oid.as_str())
    );
}

/// The Setup's merge ask off merges a reviewed head with checks unasked; a head that Jarvis's
/// own conflict fix made is not merged unwatched.
#[test]
fn a_merge_right_after_a_conflict_fix_asks_though_the_merge_ask_is_off() {
    let (mut state, inbox) = merge_ask_off();
    let facts = ready();
    let unasked = apply_at(&state, &inbox, &open(facts.clone())).unwrap();
    assert!(
        merge_of(&unasked.work).is_some(),
        "without the fix it merges: {:?}",
        unasked.work
    );
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .add_line(&now(), fix_sent_line(&Fix::Conflict, "0a0a0a0a0a0a", None));

    let (_, question) = asked_by(&state, &inbox, &facts);

    let Question::Choice {
        question,
        options,
        merge: Some(merge),
        ..
    } = question
    else {
        panic!("a merge question carries the card's facts");
    };
    assert_eq!(question, "Merge #31 after the conflict fix?");
    assert_eq!(options, ["Merge now", "Wait"]);
    assert_eq!(merge.pr, 31);
}

/// A fix of another kind after the conflict fix ends the case: the head is not the conflict
/// fix's own.
#[test]
fn a_later_fix_ends_the_conflict_fix_ask() {
    let (mut state, inbox) = merge_ask_off();
    let it = state.items.get_mut(&item_id(ITEM)).unwrap();
    it.add_line(
        &Timestamp::from_epoch_millis(1_000),
        fix_sent_line(&Fix::Conflict, "0a0a0a0a0a0a", None),
    );
    it.add_line(
        &Timestamp::from_epoch_millis(2_000),
        fix_sent_line(&Fix::Checks(vec!["build".to_owned()]), "0b0b0b0b0b0b", None),
    );

    let patch = apply_at(&state, &inbox, &open(ready())).unwrap();

    assert!(merge_of(&patch.work).is_some(), "{:?}", patch.work);
}

/// An open question about an approval takes the facts of a later read of the same head, as the
/// plain MERGE? card does.
#[test]
fn an_open_approval_card_takes_the_facts_of_a_later_read() {
    let (state, inbox) = in_review();
    let first = open_case("waits only for one requested reviewer");
    let asked = apply_at(&state, &inbox, &open(first.clone())).unwrap();
    let id = asked.asked[0].clone();
    let state = asked.state.unwrap();
    let mut later = first.clone();
    later.changed_files = 9;
    later.additions = 300;
    later.checks.pass += 3;

    let read = apply_at(&state, &inbox, &open(later.clone())).unwrap();

    assert!(read.asked.is_empty(), "nothing is asked again");
    let next = read.state.unwrap();
    let Question::Choice {
        question,
        merge: Some(merge),
        ..
    } = &next.questions[&id]
    else {
        panic!()
    };
    assert_eq!(question, "Merge #31 without the approval of reviewer-b?");
    assert_eq!(
        (merge.files, merge.additions, merge.checks),
        (9, 300, later.checks.pass)
    );
}
