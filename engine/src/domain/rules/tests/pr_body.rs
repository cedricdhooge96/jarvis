//! Issue #115: a Worker changes its open PR's title and body through Jarvis. The Worker has no
//! `gh` login (the session lock), so it writes the new PR text in its last message and the
//! engine edits the PR (`Work::EditPr`) beside the turn's own work. A question about how to
//! write the PR goes back to the Worker once, with no card.

use super::pr_reads::{open_case, round_sent};
use super::*;
use crate::domain::probe::PrKey;
use crate::domain::worker_question;
use crate::domain::{Item, WriteOutcome};

const ITEM: &str = "acme-demo-15";
const SHA: &str = "3f9a2c1";

/// The issue's question, word for word.
const GH_QUESTION: &str = "gh is not signed in on this machine, so I cannot run gh pr edit. How \
                           should the body get onto the PR?";

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id(ITEM)]
}

/// acme-demo-15 on PR #31, which Jarvis opened, with a review round sent to its Worker, whose
/// turn now runs.
fn in_a_round() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = round_sent(&open_case("a person's open thread"));
    state.items.get_mut(&item_id(ITEM)).unwrap().add_line(
        &Timestamp::new("2026-11-01T09:00:00.000Z").unwrap(),
        "PR #31 opened: https://github.com/acme/demo/pull/31".to_owned(),
    );
    (state, inbox)
}

const NEW_TEXT_FIXED: &str =
    "Title: fix: sort the list\n\nIt sorts.\nReply T1:\nSorted.\nFIXED: 3f9a2c1";

fn turn_ended(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, text: &str) -> Patch {
    apply_at(state, inbox, &polled(ended_row(), text, None)).unwrap()
}

/// The `EditPr` among `work`: its title and body.
fn edit_of(work: &[Work]) -> Option<(&str, &str)> {
    work.iter().find_map(|work| match work {
        Work::EditPr { title, body, .. } => Some((title.as_str(), body.as_str())),
        _ => None,
    })
}

/// The resume's text among `work` (a stop's `then` or a resume alone).
fn resumed_text(work: &[Work]) -> Option<&str> {
    work.iter().find_map(|work| match work {
        Work::Resume { text, .. } => Some(text.as_str()),
        Work::Stop {
            then: Some(then), ..
        } => match then.as_ref() {
            Work::Resume { text, .. } => Some(text.as_str()),
            _ => None,
        },
        _ => None,
    })
}

#[test]
fn new_pr_text_above_fixed_on_an_open_pr_edits_the_pr_beside_the_rounds_work() {
    let (state, inbox) = in_a_round();

    let ended = turn_ended(
        &state,
        &inbox,
        &format!(
            "Title: fix: sort the list\n\nIt sorts. QA: not run.\nReply T1:\nSorted.\nFIXED: {SHA}"
        ),
    );

    assert_eq!(
        edit_of(&ended.work),
        Some(("fix: sort the list", "It sorts. QA: not run.\n\nCloses #15")),
        "{:?}",
        ended.work
    );
    assert!(
        ended
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { sha, .. } if sha == SHA)),
        "the round's own work still goes on (no checks set: the push): {:?}",
        ended.work
    );
}

#[test]
fn new_pr_text_above_ready_in_a_round_edits_the_pr() {
    let (state, inbox) = in_a_round();

    let ended = turn_ended(
        &state,
        &inbox,
        &format!("Title: fix: sort the list\n\nIt sorts.\nReply T1:\nSorted.\nREADY: {SHA}"),
    );

    assert_eq!(
        edit_of(&ended.work),
        Some(("fix: sort the list", "It sorts.\n\nCloses #15"))
    );
}

#[test]
fn the_same_pr_text_on_an_open_pr_edits_nothing() {
    let (mut state, inbox) = in_a_round();
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .pr_text = Some("Title: fix: sort the list\n\nIt sorts.".to_owned());

    let ended = turn_ended(
        &state,
        &inbox,
        &format!("Title: fix: sort the list\n\nIt sorts.\nReply T1:\nSorted.\nFIXED: {SHA}"),
    );

    assert_eq!(edit_of(&ended.work), None, "{:?}", ended.work);
}

#[test]
fn a_fixed_end_with_no_title_line_edits_nothing() {
    let (state, inbox) = in_a_round();

    let ended = turn_ended(
        &state,
        &inbox,
        &format!("Sorted it.\nReply T1:\nSorted.\nFIXED: {SHA}"),
    );

    assert_eq!(edit_of(&ended.work), None, "{:?}", ended.work);
}

#[test]
fn the_edit_beside_the_rounds_work_leaves_its_next_as_it_is() {
    let (state, inbox) = in_a_round();
    let ended = turn_ended(
        &state,
        &inbox,
        &format!("Title: fix: sort the list\n\nIt sorts.\nFIXED: {SHA}"),
    );
    let checking = ended.state.unwrap();
    let next = item_of(&checking).next.clone();
    assert_ne!(next.as_deref(), Some(""), "the push's own next");

    let edited = apply_at(
        &checking,
        &inbox,
        &result(
            START,
            WorkOutcome::PrEdited {
                item: item_id(ITEM),
                key: PrKey {
                    repo: RepoName::new("acme/demo").unwrap(),
                    number: 31,
                    item: item_id(ITEM),
                },
                title: "fix: sort the list".to_owned(),
                outcome: Ok(WriteOutcome::Sent),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(item_of(&edited).next, next);
}

#[test]
fn a_question_about_writing_the_pr_goes_back_to_the_worker_with_no_card() {
    let (state, inbox) = in_a_round();

    let ended = turn_ended(&state, &inbox, &format!("QUESTION: {GH_QUESTION}"));

    assert_eq!(
        resumed_text(&ended.work),
        Some(worker_question::pr_write_message().as_str()),
        "{:?}",
        ended.work
    );
    let next = ended.state.unwrap();
    assert_eq!(next.questions.len(), state.questions.len(), "no card");
    assert!(
        item_of(&next)
            .history
            .values()
            .any(|line| *line == worker_question::pr_write_sent_back_line(GH_QUESTION))
    );
}

#[test]
fn the_same_question_right_after_the_send_back_asks_the_user() {
    let (state, inbox) = in_a_round();
    let mut sent = turn_ended(&state, &inbox, &format!("QUESTION: {GH_QUESTION}"))
        .state
        .unwrap();
    let worker = sent
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;

    let again = turn_ended(&sent, &inbox, &format!("QUESTION: {GH_QUESTION} Still?"));

    assert_eq!(
        again.state.unwrap().questions.len(),
        sent.questions.len() + 1,
        "a card this time"
    );
}

#[test]
fn a_pr_jarvis_did_not_open_keeps_its_text() {
    let (state, inbox) = round_sent(&open_case("a person's open thread"));

    let ended = turn_ended(&state, &inbox, NEW_TEXT_FIXED);

    assert_eq!(edit_of(&ended.work), None, "{:?}", ended.work);
}

#[test]
fn an_item_no_longer_in_review_edits_nothing() {
    let (mut state, inbox) = in_a_round();
    state.items.get_mut(&item_id(ITEM)).unwrap().class = Class::Done;

    let ended = turn_ended(&state, &inbox, NEW_TEXT_FIXED);

    assert!(edit_of(&ended.work).is_none(), "{:?}", ended.work);
}

#[test]
fn while_paused_the_edit_and_the_push_both_wait() {
    let (mut state, inbox) = in_a_round();
    state.workspace.paused = Some(crate::domain::workspace::Paused {
        at: now(),
        held: Vec::new(),
        before: BTreeMap::new(),
    });

    let ended = turn_ended(&state, &inbox, NEW_TEXT_FIXED);

    let next = ended.state.unwrap();
    let held = &next.workspace.paused.as_ref().unwrap().held;
    assert!(
        held.iter().any(|work| matches!(work, Work::Push { .. }))
            && held.iter().any(|work| matches!(work, Work::EditPr { .. })),
        "{held:?}"
    );
}

/// Issue #115's sequence: the Worker asks how to get the body onto the PR, the question goes
/// back to it, and its `FIXED:` with the new PR text edits the PR beside the round's push.
#[test]
fn the_issues_question_then_the_new_text_edits_the_pr() {
    let (state, inbox) = in_a_round();
    let mut sent = turn_ended(&state, &inbox, &format!("QUESTION: {GH_QUESTION}"))
        .state
        .unwrap();
    let worker = sent
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;

    let ended = turn_ended(&sent, &inbox, NEW_TEXT_FIXED);

    assert_eq!(
        edit_of(&ended.work),
        Some(("fix: sort the list", "It sorts.\n\nCloses #15"))
    );
    assert!(
        ended
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { sha, .. } if sha == SHA)),
        "{:?}",
        ended.work
    );
}

/// An edit GitHub refused is not dropped: the same PR text in the next end sends it again.
#[test]
fn a_refused_edit_is_sent_again_with_the_same_text() {
    let (state, inbox) = in_a_round();
    let mut ended = turn_ended(&state, &inbox, NEW_TEXT_FIXED).state.unwrap();
    ended
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .pending = None;
    let refused = apply_at(
        &ended,
        &inbox,
        &result(
            START,
            WorkOutcome::PrEdited {
                item: item_id(ITEM),
                key: PrKey {
                    repo: RepoName::new("acme/demo").unwrap(),
                    number: 31,
                    item: item_id(ITEM),
                },
                title: "fix: sort the list".to_owned(),
                outcome: Err("HTTP 502".to_owned()),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let again = turn_ended(
        &refused,
        &inbox,
        "Title: fix: sort the list\n\nIt sorts.\nREADY: 4b5c6d7",
    );

    assert_eq!(
        edit_of(&again.work),
        Some(("fix: sort the list", "It sorts.\n\nCloses #15")),
        "{:?}",
        again.work
    );
}
