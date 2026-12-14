use super::*;
use crate::domain::ai_reviewer::AiReviewer;
use crate::domain::design_check::{CheckOutcome, Compared, CopyOrigin, DesignVerdict};
use crate::domain::follow::{
    BOARD_READS_DONE, MERGED, MERGED_SHOWN, PR_CLOSED, PR_CLOSED_ISSUE_DONE, PR_IS_A_DRAFT,
    fix_round_ended,
};
use crate::domain::item::RoundCause;
use crate::domain::item::{GateWord, Gates, Item, Pr, WaitOwner};
use crate::domain::pr_facts::examples::read_of_case;
use crate::domain::pr_facts::{OpenThread, PrFacts, PrRead};
use crate::domain::pr_merge::{self, MergeOrder, MergeOutcome};
use crate::domain::question::{QaFacts, QaState};
use crate::domain::rating::Design;
use crate::domain::routing::{Route, Trigger};
use crate::domain::rules::pr_reads;
use crate::domain::{PrNodeId, ReviewerId, ThreadId, WriteOutcome};

fn read_of(item: &str, read: Result<PrRead, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::PrRead {
            item: item_id(item),
            number: 31,
            read,
        },
    )
}

fn lines_of(state: &HudState, item: &str) -> Vec<String> {
    state.items[&item_id(item)]
        .history
        .values()
        .cloned()
        .collect()
}

/// A read of the followed PR that failed writes "could not read PR #<p>: <reason>"
/// once per distinct reason, and nothing else.
#[test]
fn a_failed_read_writes_one_line_per_reason() {
    let (state, inbox) = in_review();
    let item = "acme-demo-15";
    let failed = |reason: &str| read_of(item, Err(reason.to_owned()));
    let line = "could not read PR #31: not a PR this token can read".to_owned();

    let once = apply_at(&state, &inbox, &failed("not a PR this token can read"))
        .unwrap()
        .state
        .unwrap();

    let mut expected = state.items[&item_id(item)].clone();
    expected.add_line(&now(), line.clone());
    assert_eq!(
        once.items[&item_id(item)],
        expected,
        "the line, nothing else"
    );
    assert_eq!(
        apply_at(&once, &inbox, &failed("not a PR this token can read")),
        None,
        "the same reason again commits nothing"
    );
    let other = apply_at(&once, &inbox, &failed("GitHub refused the query"))
        .unwrap()
        .state
        .unwrap();
    assert!(
        lines_of(&other, item)
            .contains(&"could not read PR #31: GitHub refused the query".to_owned())
    );
}

/// The gate's Yes and a resumed Board commit read each followed PR (`Work::ReadPr`).
#[test]
fn pr_reads_name_each_followed_pr() {
    let (mut state, _) = running();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::InReview;
    it.pr = Some(Pr::opened(31));

    let work = pr_reads(&state);

    assert_eq!(work.len(), 1, "{work:?}");
    let Work::ReadPr { item, key } = &work[0] else {
        panic!("{work:?}")
    };
    assert_eq!(item, &item_id("acme-demo-15"));
    assert_eq!(
        (key.repo.as_str(), key.number, key.item.as_str()),
        ("acme/demo", 31, "acme-demo-15")
    );
}

// Plan 3B Task 1: the `repoSettings` doc (U14).

/// A `flows` doc of `repo` setting step 12's other PRs to `other_prs`, untaken.
fn repo_settings(repo: &str, other_prs: &str) -> (InboxId, InboxDoc) {
    let mut docs = BTreeMap::new();
    crate::domain::examples::set_flows(&mut docs, repo, json!({ "otherPRs": other_prs }));
    let (_, mut doc) = docs.into_iter().next().unwrap();
    if let InboxDoc::Flows { done_at, note, .. } = &mut doc {
        *done_at = None;
        *note = None;
    }
    (id("1793534400300-flows-r"), doc)
}

/// A taken doc reads each PR its repository follows again at once (Global
/// Constraints: a change applies at the next poll, an unchanged PR too), no other
/// repository's, and is taken with no note.
#[test]
fn a_taken_doc_reads_the_repositorys_prs_again() {
    let (mut state, inbox) = in_review();
    let other = state.items.get_mut(&item_id("acme-demo-16")).unwrap();
    other.class = Class::InReview;
    other.repo = "acme/api".to_owned();
    other.pr = Some(Pr::opened(40));
    let (doc_id, doc) = repo_settings("Acme/Demo", "showOnly");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(patch.inbox[&doc_id].done_at(), Some(&now()));
    assert_eq!(note_of_answer(&patch.inbox[&doc_id]), None);
    let reads: Vec<(&str, u32)> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::ReadPr { item, key } => Some((item.as_str(), key.number)),
            _ => None,
        })
        .collect();
    assert_eq!(reads, [("acme-demo-15", 31)], "{:?}", patch.work);
}

// User-flow P1 Task 1: the `repoSetup` doc.

/// A `repoSetup` doc of a confirmed repository is taken at once with no note, with no Run and
/// with a live one: it changes no state and sends no work (`repo_setup::setup_of` reads it
/// from then on). What it does to a repository not confirmed is `setup.rs`'s (Task 4).
#[test]
fn a_repo_setup_doc_is_taken_at_once_with_no_note() {
    let doc: InboxDoc = serde_json::from_value(json!({"kind": "repoSetup", "repo": "acme/demo",
        "rows": {"mergeAsk": false}, "at": NOW, "doneAt": null, "note": null}))
    .unwrap();
    let doc_id = id("1793534400300-repoSetup-r");
    let (live, live_inbox) = in_review();
    assert!(live.workspace.live().is_some());
    let mut no_run = HudState::default();
    crate::domain::setup_card::examples::confirm_all(&mut no_run);
    let mut no_run_inbox = BTreeMap::new();
    crate::domain::setup_card::examples::review_by(&mut no_run_inbox, &[]);
    for (state, inbox) in [(no_run, no_run_inbox), (live, live_inbox)] {
        let patch = taken_patch(&state, &inbox, &doc_id, &doc);

        assert_eq!(patch.inbox[&doc_id].done_at(), Some(&now()));
        assert_eq!(note_of_answer(&patch.inbox[&doc_id]), None);
        assert_eq!(patch.state, None);
        assert!(patch.work.is_empty(), "{:?}", patch.work);
    }
}

/// A taken `flows` doc of acme/demo setting step 12's conflict way to `way`.
fn taken_conflict_doc(way: &str) -> (InboxId, InboxDoc) {
    let mut docs = BTreeMap::new();
    crate::domain::examples::set_flows(&mut docs, "acme/demo", json!({ "conflict": way }));
    let (_, doc) = docs.into_iter().next().unwrap();
    (id("1793534400310-flows-c"), doc)
}

/// The conflict the Worker of acme-demo-15 (`done`, with a session) was started with.
fn started_with(way: ConflictWay) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let worker = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.session_id = Some("session-acme-demo-15".to_owned());
    worker.conflict = Some(way);
    (state, inbox)
}

/// A live Worker gets the way it started with after the setting changed (Review Focus
/// 1): it was filled with `merge`, the repository now says `rebase`.
#[test]
fn a_live_worker_gets_the_way_it_started_with_after_the_setting_changed() {
    let (state, mut inbox) = started_with(ConflictWay::Merge);
    let (doc_id, doc) = taken_conflict_doc("rebase");
    inbox.insert(doc_id, doc);

    let patch = apply_at(&state, &inbox, &open(open_case("a conflict (DIRTY)"))).unwrap();

    let text = resumed_text(&patch.work).unwrap();
    assert!(
        text.contains("merge `origin/HEAD` into your branch (never rebase)"),
        "{text}"
    );
}

/// A new Worker on the branch (the old one has no session) takes the way of the Item's copy of
/// its flow (D3, P4 Task 4): a way set after the start is not its; set before it, it is.
#[test]
fn a_new_worker_on_the_branch_takes_its_copys_way() {
    let (state, mut inbox) = in_review_without_a_session();
    let (doc_id, doc) = taken_conflict_doc("rebase");
    inbox.insert(doc_id, doc);
    let rebases = |patch: &Patch| {
        let Some(StartKind::Branch { text, .. }) = branch_start(&patch.work) else {
            panic!("{:?}", patch.work)
        };
        text.contains("rebase your branch on `origin/HEAD`")
    };
    let conflict = open(open_case("a conflict (DIRTY)"));

    let after = apply_at(&state, &inbox, &conflict).unwrap();
    let before = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &conflict,
    )
    .unwrap();

    assert!(!rebases(&after), "the copy merges: {:?}", after.work);
    assert!(rebases(&before), "{:?}", before.work);
}

/// With no open batch the doc is taken at once with no note; the in-review Item its closed
/// batch keeps is still followed (by the loose group, Task 3), so its PR is read under the new
/// value.
#[test]
fn a_doc_with_no_open_batch_reads_the_pr_a_closed_batch_still_follows() {
    let (mut state, inbox) = in_review();
    state.workspace.last_mut().unwrap().state = BatchState::Closed;
    let (doc_id, doc) = repo_settings("acme/demo", "showOnly");

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(patch.inbox[&doc_id].done_at(), Some(&now()));
    assert_eq!(note_of_answer(&patch.inbox[&doc_id]), None);
    let reads: Vec<&str> = patch
        .work
        .iter()
        .filter_map(|work| match work {
            Work::ReadPr { item, .. } => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(reads, ["acme-demo-15"], "{:?}", patch.work);
    assert!(patch.state.is_none());
}

// Plan 3A Task 6: what a read found.

/// `running()` with acme-demo-15 `in-review` on PR #31, its Worker `done`.
pub(super) fn in_review() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::InReview;
    it.next = Some(String::new());
    it.pr = Some(Pr::opened(31));
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    (state, inbox)
}

fn case(name: &str) -> WorkResult {
    read_of("acme-demo-15", Ok(read_of_case(name)))
}

fn item_of(state: &HudState) -> &Item {
    &state.items[&item_id("acme-demo-15")]
}

// Plan 3B Task 5: a gate per Item (Ruling 3B-P4).

/// `in_review()` whose first gate did not list acme-demo-15: its PR came after the Yes.
fn unlisted() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    for question in state.questions.values_mut() {
        if let Question::Start { rows, .. } = question {
            rows.retain(|row| row.item != item_id("acme-demo-15"));
        }
    }
    (state, inbox)
}

/// `inbox` with the gate's Yes leaving acme-demo-15 out.
fn left_out_15(inbox: &mut BTreeMap<InboxId, InboxDoc>) {
    for doc in inbox.values_mut() {
        if let InboxDoc::Answer {
            question, left_out, ..
        } = doc
            && question.as_str().starts_with("b1-")
        {
            *left_out = vec![item_id("acme-demo-15")];
        }
    }
}

/// acme/demo's flows with the moved repository setting `key` set to `value` (user-flow P4:
/// the follow's and the merge's values are step 12's to 14's).
fn setting(inbox: &mut BTreeMap<InboxId, InboxDoc>, key: &str, value: &str) {
    crate::domain::examples::set_flows(inbox, "acme/demo", json!({ key: value }));
}

/// `state` and `inbox` with a later card that lists acme-demo-15 answered Start: the one way a
/// PR found after the first Yes is followed (spec §7, Ruling R1 of P4: `prGate: auto` went).
fn admitted_by_a_later_card(state: &mut HudState, inbox: &mut BTreeMap<InboxId, InboxDoc>) {
    let (first_id, first) = state
        .questions
        .iter()
        .find(|(_, question)| matches!(question, Question::Start { .. }))
        .map(|(id, question)| (id.clone(), question.clone()))
        .unwrap();
    let (full, _) = in_review();
    let Some(Question::Start {
        rows: full_rows, ..
    }) = full.questions.get(&first_id).cloned()
    else {
        panic!("the first card is a start card");
    };
    let later_id = crate::domain::QuestionId::new(format!("{first_id}0")).unwrap();
    let mut later = first;
    if let Question::Start { rows, .. } = &mut later {
        *rows = full_rows
            .into_iter()
            .filter(|row| row.item == item_id("acme-demo-15"))
            .collect();
    }
    state.questions.insert(later_id.clone(), later);
    let (answer_id, answer) = inbox
        .iter()
        .find(|(_, doc)| matches!(doc, InboxDoc::Answer { question, .. } if *question == first_id))
        .map(|(id, doc)| (id.clone(), doc.clone()))
        .unwrap();
    let mut answer = answer;
    if let InboxDoc::Answer { question, .. } = &mut answer {
        *question = later_id;
    }
    inbox.insert(id(&format!("{answer_id}-later")), answer);
}

/// Review Focus 5: a PR merged by hand while its Item is left out still ends the
/// Item: the line and `done`, no follow-up.
#[test]
fn a_merged_read_of_a_left_out_item_still_ends_it() {
    let (state, mut inbox) = in_review();
    left_out_15(&mut inbox);
    assert_eq!(
        crate::domain::start_card::admission(&state, &inbox, &item_id("acme-demo-15")),
        crate::domain::start_card::Admission::LeftOut
    );

    let patch = apply_at(&state, &inbox, &case("merged")).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    let lines = lines_of(&next, "acme-demo-15");
    assert!(lines.contains(&MERGED_SHOWN.to_owned()), "{lines:?}");
    assert!(
        !lines.contains(&MERGED.to_owned()),
        "not this Run's merge: {lines:?}"
    );
    // Bounded resources Task 3: only the clean up, as at every end.
    assert_eq!(
        patch.work,
        [Work::CleanUp {
            item: item_id("acme-demo-15"),
            name: WorkerName::new("gh-15").unwrap(),
            id: Some("fake-acme-demo-15".to_owned()),
            base: crate::domain::clean_up::Base::PrHead(String::new()),
            force: false,
        }],
        "no card move, no Part of"
    );
    // A resumed Board commit sends no half of a follow-up that never ran, and the
    // umbrella's "merged by this Run" does not count it (3B-P10: the line decides).
    assert_eq!(
        in_context(&now(), &[], |ctx| super::super::follow_ups(
            &with_rows(&next, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            ctx.write_guard
        )),
        Vec::<Work>::new()
    );
    assert!(
        crate::domain::umbrella::merged_by_batch(&next).is_empty(),
        "a left-out Item's merge is not this Run's"
    );
}

/// Issue #154: a read that finds an Item's own PR merged when Jarvis sent no merge of it notes
/// when (`pr.mergedByHandAt`), for the report's "Done by hand"; with a merge sent, or on a PR no
/// Worker of Jarvis opened, it notes nothing.
#[test]
fn a_merge_jarvis_did_not_send_is_noted_on_the_pr() {
    let merged_by = |opened: bool, sent: bool| {
        let (mut state, inbox) = in_review();
        let item = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
        if opened {
            item.add_line(
                &now(),
                "PR #31 opened: https://github.com/acme/demo/pull/31".to_owned(),
            );
        }
        item.pr.as_mut().unwrap().merge_sent = sent;
        let patch = apply_at(&state, &inbox, &case("merged")).unwrap();
        item_of(&patch.state.unwrap())
            .pr
            .clone()
            .unwrap()
            .merged_by_hand_at
    };
    assert_eq!(merged_by(true, false), Some(now()));
    assert_eq!(merged_by(true, true), None, "Jarvis sent that merge");
    assert_eq!(merged_by(false, false), None, "not a PR of Jarvis's");
}

/// Issue #154: the read that sends the merge marks the PR `mergeSent`, so its merge read is
/// Jarvis's own.
#[test]
fn the_read_that_sends_a_merge_marks_the_pr_merge_sent() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    assert!(!item_of(&state).pr.as_ref().unwrap().merge_sent);
    let (bound, inbox) = merge_now_on(&state, &inbox, &ready);
    let patch = apply_at(&bound, &inbox, &open(ready)).unwrap();
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Merge { .. }))
    );
    assert!(
        item_of(&patch.state.unwrap())
            .pr
            .as_ref()
            .unwrap()
            .merge_sent
    );
}

/// Issue #154: each head an open read finds is noted once on `pr.headsSeen`; the report judges
/// them against Jarvis's own pushes.
#[test]
fn each_head_a_read_finds_is_noted_once() {
    let (state, inbox) = in_review();
    let facts = open_case("mergeable UNKNOWN just after a push");
    let head = facts.head.clone();
    let once = apply_at(&state, &inbox, &open(facts.clone()))
        .unwrap()
        .state
        .unwrap();
    let heads = |state: &HudState| {
        item_of(state)
            .pr
            .as_ref()
            .unwrap()
            .heads_seen
            .iter()
            .map(|seen| seen.head.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(heads(&once), std::slice::from_ref(&head));
    let again = apply_at(&once, &inbox, &open(facts)).map_or(once, |patch| patch.state.unwrap());
    assert_eq!(heads(&again), [head], "the same head again adds nothing");
}

/// A PR row admitted after it waited (a later card's Yes): an
/// Open read with no step clears the stale "waits for the gate's Yes" (the fix round
/// of Task 5), as it clears the draft line.
#[test]
fn an_admitted_read_with_no_step_clears_the_stale_gate_wait() {
    let (state, mut inbox) = unlisted();
    let held = apply_at(
        &state,
        &inbox,
        &open(open_case("mergeable UNKNOWN just after a push")),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        item_of(&held).next.as_deref(),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE)
    );

    let mut held = held;
    admitted_by_a_later_card(&mut held, &mut inbox);
    let patch = apply_at(
        &held,
        &inbox,
        &open(open_case("mergeable UNKNOWN just after a push")),
    )
    .unwrap();

    assert_eq!(
        patch.work,
        Vec::<Work>::new(),
        "no step: UNKNOWN is never ready"
    );
    assert_eq!(item_of(&patch.state.unwrap()).next.as_deref(), Some(""));
}

/// M3: a fix held for the board is read again at the landing as any held fix
/// (`held_fixes_again`): the line survives the row, and that read clears it.
#[test]
fn a_fix_held_for_the_board_is_read_again_at_the_landing() {
    let (mut state, inbox) = in_review();
    state.workspace.last_mut().unwrap().boarded = true;
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker = None;
    it.next = Some(crate::domain::dispatch::WAITS_FOR_THE_BOARD.to_owned());
    let state = super::super::resuming(&state, false)
        .unwrap()
        .state
        .unwrap();
    let mut on_31 = row("acme/demo", 15);
    on_31.class = Class::InReview;
    on_31.pr = Some(linked_pr(31, false));
    on_31.prs = vec![linked_pr(31, false)];
    let WorkOutcome::Board(mut read) = board(vec![on_31]) else {
        unreachable!("board() is a Board");
    };
    read.resumed = true;

    let landed = apply_at(&state, &inbox, &result(START, WorkOutcome::Board(read))).unwrap();

    assert_eq!(item_of(&landed.state.unwrap()).next.as_deref(), Some(""));
    assert!(
        landed
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{:?}",
        landed.work
    );
}

/// A board change whose fresh row wipes `next` on acme-demo-15, `in-review` on PR #31.
fn the_row_changed() -> WorkResult {
    let mut in_review_row = row("acme/demo", 15);
    in_review_row.class = Class::InReview;
    in_review_row.pr = Some(linked_pr(31, false));
    in_review_row.prs = vec![linked_pr(31, false)];
    result(START, WorkOutcome::Changed(change(vec![in_review_row])))
}

/// Final review I4: a gate's answer is derived, so the dispatch says it on a PR row with
/// no read: a change that wipes `next` on a left-out row writes "left out" again.
#[test]
fn a_left_out_pr_row_says_so_over_a_board_change() {
    let (mut state, mut inbox) = in_review();
    left_out_15(&mut inbox);
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().next =
        Some(crate::domain::start_card::LEFT_OUT.to_owned());

    let next = apply_at(&state, &inbox, &the_row_changed())
        .unwrap()
        .state
        .unwrap();

    assert_eq!(
        item_of(&next).next.as_deref(),
        Some(crate::domain::start_card::LEFT_OUT)
    );
}

/// A PR row a later card decides says why it waits with no read yet; once a later card's Yes
/// admits it the stale wait goes with no read either.
#[test]
fn the_dispatch_writes_and_clears_a_pr_rows_gate_wait() {
    let (state, mut inbox) = unlisted();

    let held = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        item_of(&held).next.as_deref(),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE)
    );

    let mut held = held;
    admitted_by_a_later_card(&mut held, &mut inbox);
    let next = apply_at(&held, &inbox, &result(START, WorkOutcome::Settled))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
}

/// The dispatch's gate line never covers a line that says more: a draft.
#[test]
fn the_dispatch_keeps_a_pr_rows_own_line() {
    let (mut state, inbox) = unlisted();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().next = Some(PR_IS_A_DRAFT.to_owned());

    let next = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .map_or(state, |patch| patch.state.unwrap());

    assert_eq!(item_of(&next).next.as_deref(), Some(PR_IS_A_DRAFT));
}

/// Ledger minor: a `repoSettings` doc before a resumed Run's Board commit sends no read:
/// that commit reads every followed PR under the new value.
#[test]
fn a_repo_settings_doc_before_the_board_commit_sends_no_read() {
    let (mut state, mut inbox) = in_review();
    state.workspace.last_mut().unwrap().boarded = true;
    let doc_id = id("1793534400150-settings-g");
    let doc: InboxDoc = serde_json::from_value(json!({"kind": "repoSettings",
        "repo": "acme/demo", "workerCeiling": "c2/high", "at": NOW, "doneAt": null, "note": null}))
    .unwrap();
    inbox.insert(doc_id.clone(), doc.clone());
    let on = |board| {
        in_context(&now(), &[], |ctx| {
            take(&state, &inbox, &doc_id, &doc, ctx, board)
        })
    };

    let Some(Taking::Taken(awaited)) = on(BoardCommit::Awaited) else {
        panic!("taken at once");
    };
    assert_eq!(awaited.work, Vec::<Work>::new());
    let Some(Taking::Taken(landed)) = on(BoardCommit::Landed) else {
        panic!("taken at once");
    };
    assert!(reads_pr_31(&landed.work), "{:?}", landed.work);
}

/// An Open read of a PR found after the first Yes writes its gates and why it waits, and
/// takes no step (spec §7).
#[test]
fn a_new_prs_open_read_waits_and_takes_no_step() {
    let (state, inbox) = unlisted();

    let patch = apply_at(&state, &inbox, &open(open_case("a person's open thread"))).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE)
    );
    assert!(
        item_of(&next).pr.as_ref().unwrap().head.is_some(),
        "the read landed"
    );
    assert_eq!(patch.work, Vec::<Work>::new());
    assert_eq!(fix_lines(&next), Vec::<String>::new());
}

/// A PR found after the first Yes that a later card's Yes admitted is followed: the thread's
/// fix goes at once.
#[test]
fn a_pr_a_later_card_admitted_is_followed_at_once() {
    let (mut state, mut inbox) = unlisted();
    admitted_by_a_later_card(&mut state, &mut inbox);

    let patch = apply_at(&state, &inbox, &open(open_case("a person's open thread"))).unwrap();

    assert!(resumed_text(&patch.work).is_some(), "{:?}", patch.work);
    assert_eq!(fix_lines(&patch.state.unwrap()).len(), 1);
}

// Plan 3A Task 9: the follow's step, applied.

/// The open facts of the shared case `name`.
pub(super) fn open_case(name: &str) -> PrFacts {
    match read_of_case(name) {
        PrRead::Open(facts) => *facts,
        other => panic!("{other:?}"),
    }
}

pub(super) fn open(facts: PrFacts) -> WorkResult {
    read_of("acme-demo-15", Ok(PrRead::Open(Box::new(facts))))
}

/// `in_review()` with no Worker session: the fix starts a new Worker.
fn in_review_without_a_session() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = None;
    (state, inbox)
}

fn fix_lines(state: &HudState) -> Vec<String> {
    lines_of(state, "acme-demo-15")
        .into_iter()
        .filter(|line| line.starts_with("fix sent: "))
        .collect()
}

/// The Branch start among `work`.
fn branch_start(work: &[Work]) -> Option<&StartKind> {
    work.iter().find_map(|work| match work {
        Work::Dispatch {
            kind: kind @ StartKind::Branch { .. },
            ..
        } => Some(kind),
        Work::Stop {
            then: Some(then), ..
        } => match then.as_ref() {
            Work::Dispatch {
                kind: kind @ StartKind::Branch { .. },
                ..
            } => Some(kind),
            _ => None,
        },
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

/// A `done` Worker with a session gets the fix as a resume, once per head and fact.
#[test]
fn an_unresolved_thread_resumes_the_workers_session_with_the_fix_text() {
    let (state, inbox) = in_review();
    let read = open(open_case("a person's open thread"));

    let patch = apply_at(&state, &inbox, &read).unwrap();

    assert_eq!(
        resumed_text(&patch.work),
        Some(
            crate::domain::follow::with_data(
                "fix: PR #31 at a1b2c3d4e5f6. Open threads:".to_owned(),
                &["[T1] the PR reviewer-a: ".to_owned()]
            )
            .as_str()
        ),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let worker = item_of(&next).worker.clone().unwrap();
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
    assert_eq!(
        fix_lines(&next),
        vec!["fix sent: review @ a1b2c3d4e5f6 2026-11-02T12:30:00Z".to_owned()]
    );
    assert_eq!(item_of(&next).class, Class::InReview);
    // The Worker's turn ended again with nothing new on GitHub: nothing is sent.
    let mut ended = next.clone();
    let it = ended.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker.as_mut().unwrap().state = WorkerState::Done;
    it.worker.as_mut().unwrap().pending = None;
    let again = apply_at(&ended, &inbox, &read);
    assert!(
        again.is_none_or(|patch| patch.work.is_empty()),
        "one fix per head and fact"
    );
}

/// The checks round's text of "red and pending checks" (its three checks, another app's each).
fn red_text() -> String {
    crate::domain::follow::with_data(
        "fix: PR #31 at a1b2c3d4e5f6: checks failed.".to_owned(),
        &[
            "build: FAILURE".to_owned(),
            "deploy: CANCELLED".to_owned(),
            "ci/legacy: ERROR".to_owned(),
        ],
    )
}

#[test]
fn a_fix_without_a_session_starts_a_worker_on_the_prs_branch() {
    let (state, inbox) = in_review_without_a_session();

    let patch = apply_at(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

    assert_eq!(
        branch_start(&patch.work),
        Some(&StartKind::Branch {
            head: None,
            take_over: false,
            branch: "gh-12".to_owned(),
            text: red_text(),
            doc: None,
            fork: None,
        }),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::InReview);
    assert_eq!(
        fix_lines(&next),
        vec!["fix sent: checks build, deploy, ci/legacy @ a1b2c3d4e5f6".to_owned()]
    );
}

/// P1 Task 11 fix round 1: a fork's branch is not `origin`'s and the engine cannot push a fix
/// there, so no Worker is started for it: one line says so, once.
#[test]
fn a_fork_pr_gets_no_fix_and_one_line() {
    let (state, inbox) = in_review_without_a_session();
    let fork = PrFacts {
        failing: vec!["lint".to_owned()],
        ..open_case("a fork")
    };
    let head_repo = fork.head_repo.clone().unwrap();

    let patch = apply_at(&state, &inbox, &open(fork.clone())).unwrap();

    assert_eq!(branch_start(&patch.work), None, "{:?}", patch.work);
    let next = patch.state.unwrap();
    let line = format!(
        "no fix sent: PR #31's branch is in the fork {head_repo}, which the engine does not push to"
    );
    assert!(
        lines_of(&next, "acme-demo-15").contains(&line),
        "{:?}",
        lines_of(&next, "acme-demo-15")
    );
    assert_eq!(fix_lines(&next), Vec::<String>::new());
    let again = apply_at(&next, &inbox, &open(fork));
    assert!(again.is_none_or(|patch| patch.work.is_empty()), "once");
}

/// A fix held because the dev server is down keeps the server's line and is read
/// again once the server is up (review of Task 9: only a slot hold was read again).
#[test]
fn a_fix_held_by_a_down_dev_server_is_read_again_once_it_is_up() {
    let (state, inbox) = in_review_without_a_session();
    let down = crate::domain::dispatch::PortFacts {
        down: BTreeMap::from([(RepoName::new("acme/demo").unwrap(), "exit 1".to_owned())]),
        ..crate::domain::dispatch::PortFacts::default()
    };
    let with =
        |ports: &crate::domain::dispatch::PortFacts, state: &HudState, result: &WorkResult| {
            crate::domain::rules::in_context_full(&now(), &[], false, ports, |ctx| {
                apply(state, &inbox, result, ctx)
            })
        };
    let held = with(&down, &state, &open(open_case("red and pending checks")))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        item_of(&held).next.as_deref(),
        Some("dev server did not start: exit 1; `retry` tries again")
    );
    assert_eq!(fix_lines(&held), Vec::<String>::new());
    // Still down: a commit sends no read.
    let still = with(&down, &held, &read_of("acme-demo-15", Err("x".to_owned()))).unwrap();
    assert!(
        !still
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. }))
    );

    // Up: the next commit reads the PR again.
    let up = crate::domain::dispatch::PortFacts::default();
    let patch = with(
        &up,
        &still.state.unwrap(),
        &read_of("acme-demo-15", Err("y".to_owned())),
    )
    .unwrap();

    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::ReadPr { item, key } if item == &item_id("acme-demo-15") && key.number == 31)),
        "{:?}",
        patch.work
    );
    assert_eq!(item_of(&patch.state.unwrap()).next.as_deref(), Some(""));
}

/// A Worker whose work is pending (a message's branch start a down dev server took
/// back) keeps it: the fix waits, no line written, so the next read sends it.
#[test]
fn a_fix_waits_while_the_workers_work_is_pending() {
    let (mut state, inbox) = in_review();
    let message = StartKind::Branch {
        head: None,
        take_over: false,
        branch: "gh-15".to_owned(),
        text: "Go on.".to_owned(),
        doc: None,
        fork: None,
    };
    let worker = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Failed;
    worker.pending = Some(crate::domain::item::PendingWork::Restart {
        stop: None,
        start: message.clone(),
    });

    let patch = apply_at(&state, &inbox, &open(open_case("a person's open thread"))).unwrap();

    // The dispatch starts the message's own branch start; the fix is not sent.
    assert!(resumed_text(&patch.work).is_none(), "{:?}", patch.work);
    assert_eq!(
        branch_start(&patch.work),
        Some(&message),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(
        item_of(&next).worker.as_ref().unwrap().pending,
        Some(crate::domain::item::PendingWork::Restart {
            stop: Some("fake-acme-demo-15".to_owned()),
            start: message,
        })
    );
    assert_eq!(fix_lines(&next), Vec::<String>::new());
}

/// A `failed` Worker resumed with a fix gets its resume once again and the "resumed"
/// line, as a delivery to it does (Ruling 2B-U12).
#[test]
fn a_fix_to_a_failed_worker_clears_its_resume_once() {
    let (mut state, inbox) = in_review();
    let worker = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.state = WorkerState::Failed;
    worker.resumed = true;

    let patch = apply_at(&state, &inbox, &open(open_case("a person's open thread"))).unwrap();

    assert!(resumed_text(&patch.work).is_some(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let worker = item_of(&next).worker.clone().unwrap();
    assert_eq!(worker.state, WorkerState::Working);
    assert!(worker.delivered);
    assert!(!worker.resumed);
    let lines = lines_of(&next, "acme-demo-15");
    assert!(lines.contains(&"resumed gh-15".to_owned()), "{lines:?}");
    assert_eq!(fix_lines(&next).len(), 1, "{lines:?}");
}

#[test]
fn no_login_sends_no_fix_and_one_line() {
    let (state, inbox) = in_review();
    let no_login = open(PrFacts {
        me: None,
        ..open_case("a person's open thread")
    });

    let patch = apply_at(&state, &inbox, &no_login).unwrap();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert!(lines_of(&next, "acme-demo-15").contains(&crate::domain::follow::NO_LOGIN.to_owned()));
    assert_eq!(apply_at(&next, &inbox, &no_login), None, "once per Run");
}

/// `read` applied to `state` under the write guard.
fn guarded_read(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    read: &WorkResult,
) -> Option<Patch> {
    crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(state, inbox, read, ctx)
    })
}

/// U18 (replaces Task 9's "sends no fix"): under the write guard a PR read writes
/// one "would send fix" line per head and fact, sends nothing, writes no "fix sent"
/// line (the fix goes once the guard lifts) and leaves the Worker as it was. It only
/// reads the PR again, for the later rules.
#[test]
fn under_the_write_guard_a_read_writes_one_would_send_fix_line_per_head() {
    let (state, inbox) = in_review();
    let thread = open_case("a person's open thread");
    let read = open(thread.clone());

    let patch = guarded_read(&state, &inbox, &read).unwrap();

    assert_eq!(patch.work.len(), 1, "{:?}", patch.work);
    assert!(reads_pr_31(&patch.work), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(fix_lines(&next), Vec::<String>::new());
    assert_eq!(item_of(&next).worker, item_of(&state).worker);
    let held: Vec<&String> = item_of(&next)
        .history
        .values()
        .filter(|line| line.starts_with("would send fix: review @ "))
        .collect();
    assert_eq!(held.len(), 1, "{held:?}");
    assert!(held[0].contains(&thread.head), "{held:?}");
    assert!(
        guarded_read(&next, &inbox, &read).is_none_or(|again| again.work.is_empty()
            && again
                .state
                .is_none_or(|again| item_of(&again).history == item_of(&next).history)),
        "the same read again: no second line"
    );

    // The guard lifted: the held fix is sent.
    let sent = apply_at(&next, &inbox, &read).unwrap();
    assert_eq!(fix_lines(&sent.state.unwrap()).len(), 1);
}

/// acme-demo-15 blocked by the follow with `reason`, after the fix lines `lines`.
fn stopped_with(reason: &str, lines: &[&str]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    for (k, line) in lines.iter().enumerate() {
        it.add_line(
            &Timestamp::from_epoch_millis(1_000 + i64::try_from(k).unwrap()),
            (*line).to_owned(),
        );
    }
    it.class = Class::Blocked;
    it.next = Some(reason.to_owned());
    it.add_line(&Timestamp::from_epoch_millis(5_000), reason.to_owned());
    (state, inbox)
}

#[test]
fn retry_after_still_red_sends_another_round() {
    use crate::domain::follow::{CHECKS_STILL_RED, RETRY_CHECKS};
    let (state, inbox) = stopped_with(
        CHECKS_STILL_RED,
        &[
            "fix sent: checks build @ 0a0a0a0a0a0a",
            "fix sent: checks build @ 0b0b0b0b0b0b",
        ],
    );
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{:?}",
        patch.work
    );
    let retried = patch.state.unwrap();
    assert_eq!(item_of(&retried).class, Class::InReview);
    assert!(lines_of(&retried, "acme-demo-15").contains(&RETRY_CHECKS.to_owned()));
    let read = apply_at(&retried, &inbox, &open(open_case("red and pending checks"))).unwrap();
    assert!(resumed_text(&read.work).is_some(), "{:?}", read.work);
    assert_eq!(item_of(&read.state.unwrap()).class, Class::InReview);
}

#[test]
fn retry_after_bot_rounds_sends_another_round() {
    use crate::domain::follow::{BOT_ROUNDS_STOPPED, RETRY_BOTS};
    let (state, inbox) = stopped_with(
        BOT_ROUNDS_STOPPED,
        &[
            "fix sent: review (bots) @ a1b2c3d4e5f6 2026-11-02T09:00:00Z",
            "fix sent: review (bots) @ a1b2c3d4e5f6 2026-11-02T09:10:00Z",
        ],
    );
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&state, &inbox, &doc_id, &retry).state.unwrap();

    assert!(lines_of(&retried, "acme-demo-15").contains(&RETRY_BOTS.to_owned()));
    let read = apply_at(
        &retried,
        &inbox,
        &open(open_case("Copilot's thread alone (bots only)")),
    )
    .unwrap();
    assert!(resumed_text(&read.work).is_some(), "{:?}", read.work);
    assert!(
        fix_lines(&read.state.unwrap())
            .last()
            .is_some_and(|line| line.starts_with("fix sent: review (bots) @ "))
    );
}

/// `in_review()` after two fix rounds of `lines`, at the times 1 000 and 1 001.
fn after_two_rounds(lines: [&str; 2]) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    for (k, line) in lines.iter().enumerate() {
        it.add_line(
            &Timestamp::from_epoch_millis(1_000 + i64::try_from(k).unwrap()),
            (*line).to_owned(),
        );
    }
    (state, inbox)
}

/// Task 6d (spec §8.6, replaces Plan 3A's block after two): the third round of a kind with a
/// round limit, read on `third`, takes the PR's one fix escalation: its fix on a new session
/// on the PR's branch one ESCALATE step up (`c2/high` → `c3/high`), never a resume of the
/// Worker's session, its "fix sent" line written, the PR's escalation spent when that start
/// lands, with the line "retried on opus/high: round limit: <limit>". The escalated round's
/// `FIXED:` reads the PR again, and the next round of that kind, on `fourth`, blocks with `limit`
/// as Plan 3A blocked: the escalation is spent.
fn third_round_escalates_once_then_blocks(
    lines: [&str; 2],
    third: PrFacts,
    fourth: PrFacts,
    limit: &str,
    fix_text: &str,
) {
    let (state, inbox) = after_two_rounds(lines);

    let patch = apply_at(&state, &inbox, &open(third)).unwrap();

    assert_eq!(resumed_text(&patch.work), None, "{:?}", patch.work);
    let Some(StartKind::Branch { text, .. }) = branch_start(&patch.work) else {
        panic!("{:?}", patch.work)
    };
    assert_eq!(text, fix_text);
    let escalated = patch.state.unwrap();
    assert_eq!(item_of(&escalated).class, Class::InReview);
    assert_eq!(item_of(&escalated).tier, Some(cell("c3/high")));
    assert_eq!(fix_lines(&escalated).len(), 3);
    assert_eq!(
        fix_escalated(&escalated),
        None,
        "spent when its start lands"
    );
    let ran = apply_at(&escalated, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(fix_escalated(&ran), Some(31));
    assert!(
        lines_of(&ran, "acme-demo-15")
            .contains(&format!("retried on opus/high: round limit: {limit}")),
        "{:?}",
        lines_of(&ran, "acme-demo-15")
    );
    // The escalated round ends on `FIXED:` (P1 Task 8): pushed (Task 11), the round ends, the
    // PR read again.
    let fixed = apply_at(
        &ran,
        &inbox,
        &polled(ended_row(), "Fixed.\nFIXED: 3f9a2c1", None),
    )
    .unwrap()
    .state
    .unwrap();
    let ended = apply_at(&fixed, &inbox, &pushed_fixed())
        .unwrap()
        .state
        .unwrap();

    let blocked = apply_at(&ended, &inbox, &open(fourth)).unwrap();

    assert!(blocked.work.is_empty(), "{:?}", blocked.work);
    let next = blocked.state.unwrap();
    assert_eq!(
        (item_of(&next).class, item_of(&next).next.as_deref()),
        (Class::Blocked, Some(limit))
    );
    assert!(crate::domain::carry::blocked_by_the_batch(item_of(&next)));
}

#[test]
fn the_third_red_round_escalates_once_then_blocks() {
    use crate::domain::follow::CHECKS_STILL_RED;
    let red = open_case("red and pending checks");
    let fourth = PrFacts {
        head: "0c0c0c0c0c0c".to_owned(),
        head_oid: format!("0c0c0c0c0c0c{}", "0".repeat(28)),
        ..red.clone()
    };
    third_round_escalates_once_then_blocks(
        [
            "fix sent: checks build @ 0a0a0a0a0a0a",
            "fix sent: checks build @ 0b0b0b0b0b0b",
        ],
        red,
        fourth,
        CHECKS_STILL_RED,
        &red_text(),
    );
}

#[test]
fn the_third_bot_round_escalates_once_then_blocks() {
    use crate::domain::follow::BOT_ROUNDS_STOPPED;
    let bots = open_case("Copilot's thread alone (bots only)");
    let newest = bots.newest_review_at.as_ref().unwrap().epoch_millis();
    let fourth = PrFacts {
        newest_review_at: Some(Timestamp::from_epoch_millis(newest + 600_000)),
        ..bots.clone()
    };
    third_round_escalates_once_then_blocks(
        [
            "fix sent: review (bots) @ a1b2c3d4e5f6 2026-11-02T09:00:00Z",
            "fix sent: review (bots) @ a1b2c3d4e5f6 2026-11-02T09:10:00Z",
        ],
        bots,
        fourth,
        BOT_ROUNDS_STOPPED,
        &crate::domain::follow::with_data(
            "fix: PR #31 at a1b2c3d4e5f6. Open threads:".to_owned(),
            &["[T1] the PR copilot-pull-request-reviewer: ".to_owned()],
        ),
    );
}

/// Task 6d: with the PR's one fix escalation spent, a third bot-only round blocks the Item,
/// as Plan 3A had it: the user's.
#[test]
fn a_third_bot_round_with_the_escalation_spent_blocks_the_item() {
    use crate::domain::follow::BOT_ROUNDS_STOPPED;
    let (mut state, inbox) = after_two_rounds([
        "fix sent: review (bots) @ a1b2c3d4e5f6 2026-11-02T09:00:00Z",
        "fix sent: review (bots) @ a1b2c3d4e5f6 2026-11-02T09:10:00Z",
    ]);
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let route = state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .route
        .as_mut()
        .unwrap();
    route.fix_failed(31, Trigger::Blocked, "red", "", &bounds);
    route.start_made(&bounds, &now());
    route.start_landed();

    let patch = apply_at(
        &state,
        &inbox,
        &open(open_case("Copilot's thread alone (bots only)")),
    )
    .unwrap();

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        (item_of(&next).class, item_of(&next).next.as_deref()),
        (Class::Blocked, Some(BOT_ROUNDS_STOPPED))
    );
    // Issue #137: its history line names the open thread, so a person can check it.
    let thread = open_case("Copilot's thread alone (bots only)").open_threads[0]
        .id
        .clone();
    let line = lines_of(&next, "acme-demo-15")
        .into_iter()
        .find(|line| line.starts_with(BOT_ROUNDS_STOPPED))
        .unwrap();
    assert!(
        line.starts_with(&format!("{BOT_ROUNDS_STOPPED}: ")),
        "{line}"
    );
    assert!(line.contains(&thread), "{line}");
}

/// acme-demo-15's board row `in-review` on its open PR #31.
fn in_review_row() -> Row {
    let mut in_review_row = row("acme/demo", 15);
    in_review_row.class = Class::InReview;
    let linked = linked_pr(31, false);
    in_review_row.pr = Some(linked.clone());
    in_review_row.prs = vec![linked];
    in_review_row
}

/// Final review C1: what the follow or a Worker blocked on an open PR stays blocked
/// over the board's `in-review` row, with its `next`, PR and Worker, whatever that
/// Worker: a change must not make it `in-review` again with no Worker and a fresh PR.
#[test]
fn a_block_on_an_open_pr_stays_over_an_in_review_row() {
    use crate::domain::follow::{BOT_ROUNDS_STOPPED, CHECKS_STILL_RED};
    let reasons = [
        CHECKS_STILL_RED.to_owned(),
        BOT_ROUNDS_STOPPED.to_owned(),
        crate::domain::design_check::differs_no_fix(31),
        "push refused: permission denied".to_owned(),
        crate::domain::pr_merge::no_method("squash", &["merge"]),
    ];
    for reason in &reasons {
        for worker in [Some(WorkerState::Done), Some(WorkerState::Failed), None] {
            let (mut state, inbox) = stopped_with(reason, &[]);
            let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
            match worker {
                Some(worker) => it.worker.as_mut().unwrap().state = worker,
                None => it.worker = None,
            }
            let was = item_of(&state).clone();

            let next = apply_at(
                &state,
                &inbox,
                &changed_to(vec![in_review_row(), row("acme/demo", 16)]),
            )
            .unwrap()
            .state
            .unwrap();

            let item = item_of(&next);
            assert_eq!(
                (item.class, item.next.as_deref()),
                (Class::Blocked, Some(reason.as_str())),
                "{reason} {worker:?}"
            );
            assert_eq!(item.pr, was.pr, "{reason} {worker:?}");
            assert_eq!(item.worker, was.worker, "{reason} {worker:?}");
        }
    }
}

/// The board's own block (its `why` as `next`, no line of the Run's) on a PR the app
/// did not open is its word: an `in-review` row ends it.
#[test]
fn the_boards_block_on_a_pr_gives_way_to_an_in_review_row() {
    let (mut state, inbox) = in_review_without_a_session();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some("blocked by #3".to_owned());

    let next = apply_at(
        &state,
        &inbox,
        &changed_to(vec![in_review_row(), row("acme/demo", 16)]),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(item_of(&next).class, Class::InReview);
}

#[test]
fn an_open_read_writes_review_gates_wait_and_head() {
    let (mut state, inbox) = in_review();
    // Its Worker works (a fix in flight): the read writes the facts and the follow
    // sends nothing (Task 9), so only the read's own writes show.
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;

    let next = apply_at(&state, &inbox, &case("a conflict and two failing checks"))
        .unwrap()
        .state
        .unwrap();

    let pr = item_of(&next).pr.clone().unwrap();
    assert_eq!(
        pr.gates,
        Gates::Words([
            GateWord::Conflict,
            GateWord::Red,
            GateWord::Ok,
            GateWord::Na
        ])
    );
    let wait = pr.wait.unwrap();
    assert_eq!(wait.owner, WaitOwner::Jarvis);
    assert_eq!(wait.text, "Jarvis fixes the conflict and build and lint");
    let PrRead::Open(facts) = read_of_case("a conflict and two failing checks") else {
        panic!()
    };
    assert_eq!(pr.head.as_deref(), Some(facts.head_oid.as_str()));
    assert_eq!(pr.head.as_ref().unwrap().len(), 40);
    let review = facts.review.map(|review| {
        serde_json::to_value(review)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    });
    assert_eq!(pr.review, review);
    assert!(!pr.fork);
    assert_eq!(item_of(&next).history, item_of(&state).history, "no line");
}

#[test]
fn the_same_read_twice_commits_nothing() {
    // A read with nothing to act on (Task 10: a stale approval re-requests at each
    // read until its line lands; Task 12: a ready PR merges): approvals pending,
    // nothing resolvable.
    let (state, inbox) = in_review();
    let read = case("a second reviewer approves");
    let once = apply_at(&state, &inbox, &read).unwrap().state.unwrap();

    assert_eq!(apply_at(&once, &inbox, &read), None);
}

#[test]
fn a_read_of_a_pr_the_item_no_longer_follows_is_dropped() {
    let (state, inbox) = in_review();
    let mut other = state.clone();
    other.items.get_mut(&item_id("acme-demo-15")).unwrap().pr = Some(Pr::opened(33));

    assert_eq!(apply_at(&other, &inbox, &case("ready to merge")), None);
}

#[test]
fn a_draft_says_pr_is_a_draft() {
    let (state, inbox) = in_review();

    let next = apply_at(&state, &inbox, &case("a draft"))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&next).next.as_deref(), Some(PR_IS_A_DRAFT));
    assert_eq!(item_of(&next).class, Class::InReview);

    // Ready for review: the override goes.
    let ready = apply_at(&next, &inbox, &case("ready to merge"))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&ready).next.as_deref(), Some(""));
}

#[test]
fn a_fork_writes_pr_fork() {
    let (state, inbox) = in_review();

    let next = apply_at(&state, &inbox, &case("a fork"))
        .unwrap()
        .state
        .unwrap();

    assert!(item_of(&next).pr.as_ref().unwrap().fork);
    let wire = serde_json::to_value(item_of(&next).pr.as_ref().unwrap()).unwrap();
    assert_eq!(wire["fork"], true);
    assert!(wire.get("head").is_some(), "engine-only, stored");
}

#[test]
fn a_closed_pr_blocks_the_item() {
    let (state, inbox) = in_review();

    let next = apply_at(&state, &inbox, &case("closed without a merge"))
        .unwrap()
        .state
        .unwrap();

    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(PR_CLOSED));
    assert!(lines_of(&next, "acme-demo-15").contains(&PR_CLOSED.to_owned()));
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Done);
    assert_eq!(item.pr.as_ref().unwrap().number, 31, "kept for retry");
    assert!(
        crate::domain::carry::blocked_by_the_batch(item),
        "a todo row does not start it again"
    );
}

/// A read of a closed PR after the board read the issue done makes the Item `done`; so does
/// an `Open` read, the issue closed by hand with its PR left open, the PR named as staying
/// open.
#[test]
fn a_closed_or_open_read_over_a_done_row_is_done() {
    for (read, line) in [
        ("closed without a merge", PR_CLOSED_ISSUE_DONE),
        ("ready to merge", "the issue is done; PR #31 stays open"),
    ] {
        let (mut state, inbox) = in_review();
        state
            .items
            .get_mut(&item_id("acme-demo-15"))
            .unwrap()
            .add_line(&now(), BOARD_READS_DONE.to_owned());

        let next = apply_at(&state, &inbox, &case(read))
            .unwrap()
            .state
            .unwrap();

        assert_eq!(item_of(&next).class, Class::Done, "{read}");
        assert!(
            lines_of(&next, "acme-demo-15").contains(&line.to_owned()),
            "{read}"
        );
    }
}

/// Issue #133: a merge on GitHub ends the Item at once, with no question: the PR is read
/// before the start card's Yes (or never listed), and the Item must not wait for a card that
/// never comes. Nothing of GitHub is touched (no card move, no close, no cherry-pick).
#[test]
fn a_merged_read_before_the_gate_ends_the_item_with_no_question() {
    let (state, _) = in_review();
    let inbox = BTreeMap::new();

    let patch = apply_at(&state, &inbox, &case("merged")).unwrap();

    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
    let lines = lines_of(&next, "acme-demo-15");
    assert!(
        lines.contains(&"merged on GitHub: done".to_owned()),
        "{lines:?}"
    );
    assert!(
        !lines.contains(&MERGED.to_owned()),
        "no follow-up: {lines:?}"
    );
    // Bounded resources Task 3: only the clean up, as at every end.
    assert_eq!(
        patch.work,
        [Work::CleanUp {
            item: item_id("acme-demo-15"),
            name: WorkerName::new("gh-15").unwrap(),
            id: Some("fake-acme-demo-15".to_owned()),
            base: crate::domain::clean_up::Base::PrHead(String::new()),
            force: false,
        }],
        "no card move, no Part of"
    );
    assert_eq!(apply_at(&next, &inbox, &case("merged")), None, "once");
}

/// Issue #133 (frontend-5493): an Item the batch blocked itself kept its block when its PR
/// merged on GitHub, so it showed BLOCKED beside a merged PR.
#[test]
fn a_merged_read_of_a_blocked_item_before_the_gate_ends_it() {
    let (mut state, _) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some("PR closed without a merge".to_owned());
    it.worker.as_mut().unwrap().state = WorkerState::Failed;
    let inbox = BTreeMap::new();

    let next = apply_at(&state, &inbox, &case("merged"))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
    assert!(lines_of(&next, "acme-demo-15").contains(&"merged on GitHub: done".to_owned()));
}

#[test]
fn a_fix_rounds_pr_line_keeps_the_gates_and_reads_again() {
    let (state, inbox) = in_review();
    let read = apply_at(&state, &inbox, &case("ready to merge"))
        .unwrap()
        .state
        .unwrap();
    let pr = item_of(&read).pr.clone();
    let mut fixing = read.clone();
    fixing
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;

    let fixed = apply_at(
        &fixing,
        &inbox,
        &polled(ended_row(), "Fixed.\nFIXED: 3f9a2c1", None),
    )
    .unwrap();
    // P1 Task 11: the engine pushes the round's commit first.
    assert!(
        matches!(
            fixed.work.as_slice(),
            [
                Work::Push { expect: None, .. },
                Work::Stop { then: None, .. }
            ]
        ),
        "{:?}",
        fixed.work
    );
    let patch = apply_at(&fixed.state.unwrap(), &inbox, &pushed_fixed()).unwrap();

    let next = patch.state.clone().unwrap();
    assert_eq!(item_of(&next).pr, pr, "the read gates stay");
    assert_eq!(item_of(&next).class, Class::InReview);
    assert!(lines_of(&next, "acme-demo-15").contains(&fix_round_ended(31)));
    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::ReadPr { item, key } if item == &item_id("acme-demo-15") && key.number == 31)),
        "{:?}",
        patch.work
    );
}

#[test]
fn retry_on_a_closed_pr_starts_a_first_worker_on_a_new_branch() {
    let (state, inbox) = in_review();
    let mut closed = apply_at(&state, &inbox, &case("closed without a merge"))
        .unwrap()
        .state
        .unwrap();
    closed
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .resume_branch = "gh-15".to_owned();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&closed, &inbox, &doc_id, &retry);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::First,
                ..
            })
        ),
        "{then:?}"
    );
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.pr, None);
    assert_eq!(item.rating.as_ref().unwrap().resume_branch, "");
    assert_eq!(item.class, Class::Todo);
}

#[test]
fn a_done_row_before_the_merged_read_keeps_in_review() {
    let (state, inbox) = in_review();
    let read = apply_at(&state, &inbox, &case("ready to merge"))
        .unwrap()
        .state
        .unwrap();
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    let mut rows = vec![done_row, row("acme/demo", 16)];
    rows[0].pr = None;

    let next = apply_at(&read, &inbox, &changed_to(rows))
        .unwrap()
        .state
        .unwrap();

    let item = item_of(&next);
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.pr, item_of(&read).pr);
    assert!(lines_of(&next, "acme-demo-15").contains(&BOARD_READS_DONE.to_owned()));
    assert_eq!(item.worker, item_of(&read).worker);
}

#[test]
fn a_changed_row_keeps_the_read_gates() {
    let (state, inbox) = in_review();
    let read = apply_at(&state, &inbox, &case("ready to merge"))
        .unwrap()
        .state
        .unwrap();
    let mut in_review_row = row("acme/demo", 15);
    in_review_row.class = Class::InReview;
    let linked = linked_pr(31, false);
    in_review_row.pr = Some(linked.clone());
    in_review_row.prs = vec![linked];

    let next = apply_at(
        &read,
        &inbox,
        &changed_to(vec![in_review_row.clone(), row("acme/demo", 16)]),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(item_of(&next).pr, item_of(&read).pr);

    // A PR the app did not open (no Worker) keeps its read gates too.
    let mut theirs = read.clone();
    theirs
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = None;
    let next = apply_at(
        &theirs,
        &inbox,
        &changed_to(vec![in_review_row, row("acme/demo", 16)]),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(item_of(&next).pr, item_of(&read).pr, "no Worker");
    assert!(matches!(
        item_of(&next).pr.as_ref().unwrap().gates,
        Gates::Words([GateWord::Ok, ..])
    ));
}

#[test]
fn two_open_prs_follow_the_newest_and_link_the_other() {
    let (mut state, inbox) = in_review();
    // A PR the app did not open: no Worker.
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = None;
    let mut in_review_row = row("acme/demo", 15);
    in_review_row.class = Class::InReview;
    in_review_row.pr = Some(linked_pr(31, false));
    in_review_row.prs = vec![linked_pr(31, false), linked_pr(33, false)];

    let next = apply_at(
        &state,
        &inbox,
        &changed_to(vec![in_review_row, row("acme/demo", 16)]),
    )
    .unwrap()
    .state
    .unwrap();

    let item = item_of(&next);
    assert_eq!(item.pr.as_ref().unwrap().number, 33);
    assert!(
        item.links
            .as_ref()
            .unwrap()
            .contains(&crate::domain::follow::pr_link(
                31,
                &linked_pr(31, false).url
            ))
    );
}

/// On a `repo` or `list` scope a merged issue leaves the probe (`gone: Done`): an
/// `in-review` Item with a PR keeps its Class, PR and Worker, with the line
/// [`BOARD_READS_DONE`] once, and the next `Merged` read ends it `done`.
#[test]
fn a_gone_done_in_review_item_waits_for_the_merged_read() {
    let (state, inbox) = in_review();
    let read = apply_at(&state, &inbox, &case("ready to merge"))
        .unwrap()
        .state
        .unwrap();
    let mut gone = change(vec![row("acme/demo", 16)]);
    gone.gone = BTreeMap::from([(item_id("acme-demo-15"), GoneAs::Done)]);

    let patch = apply_at(
        &read,
        &inbox,
        &result(START, WorkOutcome::Changed(gone.clone())),
    )
    .unwrap();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Stop { .. })),
        "the Worker is not stopped: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::InReview);
    assert_eq!(item.pr, item_of(&read).pr);
    assert_eq!(item.worker, item_of(&read).worker);
    let count = |state: &HudState| {
        lines_of(state, "acme-demo-15")
            .iter()
            .filter(|line| line.as_str() == BOARD_READS_DONE)
            .count()
    };
    assert_eq!(count(&next), 1);
    let again = apply_at(&next, &inbox, &result(START, WorkOutcome::Changed(gone)))
        .map_or(next.clone(), |patch| patch.state.unwrap_or(next.clone()));
    assert_eq!(count(&again), 1, "once");

    let merged = apply_at(&next, &inbox, &case("merged"))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&merged).class, Class::Done);
    assert!(lines_of(&merged, "acme-demo-15").contains(&MERGED.to_owned()));
}

/// A read that failed for good over a `done` row: nothing reads the PR again, so the
/// board's word stands. The Item ends, its Worker stopped, and the line says why.
#[test]
fn a_failed_read_over_a_done_row_ends_an_in_review_item() {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker.as_mut().unwrap().state = WorkerState::Working;
    it.worker.as_mut().unwrap().id = Some("fake-acme-demo-15".to_owned());
    it.add_line(&now(), BOARD_READS_DONE.to_owned());

    let patch = apply_at(
        &state,
        &inbox,
        &read_of(
            "acme-demo-15",
            Err("not a PR this token can read".to_owned()),
        ),
    )
    .unwrap();

    // Bounded resources, Task 3: the end cleans up its worktree after the stop.
    assert!(
        matches!(patch.work.as_slice(), [Work::Stop { then: Some(then), .. }]
            if matches!(then.as_ref(), Work::CleanUp { name, .. } if name.as_str() == "gh-15")),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
    assert!(
        lines_of(&next, "acme-demo-15")
            .contains(&"could not read PR #31: not a PR this token can read".to_owned())
    );
}

/// The same for a Run's block, its line written before the row read done: not twice.
#[test]
fn a_failed_read_over_a_done_row_ends_a_blocked_item() {
    let (state, inbox) = blocked_on_pr_31();
    let failed = read_of(
        "acme-demo-15",
        Err("not a PR this token can read".to_owned()),
    );
    let read = apply_at(&state, &inbox, &failed).unwrap().state.unwrap();
    assert_eq!(item_of(&read).class, Class::Blocked, "no done row yet");
    let waiting = on_board(&read, &inbox, &a_done_row())
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&waiting).class, Class::Blocked);

    let next = apply_at(&waiting, &inbox, &failed).unwrap().state.unwrap();

    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
    assert_eq!(
        lines_of(&next, "acme-demo-15")
            .iter()
            .filter(|line| line.starts_with("could not read PR #31: "))
            .count(),
        1
    );
}

/// A stale read of a PR the Item no longer follows writes no "could not read" line.
#[test]
fn a_failed_read_of_a_replaced_pr_writes_nothing() {
    let (mut state, inbox) = in_review();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().pr = Some(Pr::opened(33));

    assert_eq!(
        apply_at(
            &state,
            &inbox,
            &read_of("acme-demo-15", Err("GitHub did not answer".to_owned())),
        ),
        None
    );
}

// Plan 3A Task 10: threads and reviewers.

fn resolved_of(
    threads: Vec<(&str, Result<WriteOutcome, String>)>,
    ask_again: Option<Result<WriteOutcome, String>>,
) -> WorkResult {
    result(
        START,
        WorkOutcome::Resolved {
            item: item_id("acme-demo-15"),
            number: 31,
            threads: threads
                .into_iter()
                .map(|(id, outcome)| (ThreadId::new(id), outcome))
                .collect(),
            ask_again: ask_again.map(|outcome| (AiReviewer::Copilot, outcome)),
        },
    )
}

fn requested_of(outcome: Result<WriteOutcome, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::ReviewsRequested {
            item: item_id("acme-demo-15"),
            number: 31,
            logins: vec!["reviewer-a".to_owned()],
            head: "a1b2c3d4e5f6".to_owned(),
            outcome,
        },
    )
}

fn reads_pr_31(work: &[Work]) -> bool {
    work.iter().any(|work| {
        matches!(work, Work::ReadPr { item, key }
            if item == &item_id("acme-demo-15") && key.number == 31)
    })
}

// Plan 3A Task 12: the merge.

/// The `Work::Merge` among `work`.
pub(super) fn merge_of(work: &[Work]) -> Option<&MergeOrder> {
    work.iter().find_map(|work| match work {
        Work::Merge { order, .. } => Some(order),
        _ => None,
    })
}

fn merge_tried(head: &str, outcome: Option<MergeOutcome>) -> WorkResult {
    result(
        START,
        WorkOutcome::MergeTried {
            item: item_id("acme-demo-15"),
            number: 31,
            head: head.to_owned(),
            outcome,
        },
    )
}

/// The inbox with `patch`'s docs written.
fn with_docs(inbox: &BTreeMap<InboxId, InboxDoc>, patch: &Patch) -> BTreeMap<InboxId, InboxDoc> {
    let mut inbox = inbox.clone();
    inbox.extend(patch.inbox.clone());
    inbox
}

/// Spec §5.6: a read of `facts` asks MERGE? on its head, and `answer` is taken: the state
/// with the card, the inbox with the answer, and the answer's patch.
pub(super) fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &PrFacts,
    answer: &str,
) -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let read = apply_at(state, inbox, &open(facts.clone())).unwrap();
    assert!(
        merge_of(&read.work).is_none(),
        "asked first: {:?}",
        read.work
    );
    let qid = QuestionId::new(format!("merge-acme-demo-15-{}", facts.head)).unwrap();
    assert_eq!(read.asked, vec![qid.clone()]);
    let asked = read.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, &qid, answer);
    let taken = taken_patch(&asked, inbox, &doc_id, &doc);
    let inbox = with_docs(inbox, &taken);
    (taken.state.clone().unwrap_or(asked), inbox, taken)
}

/// [`answered`] with "Merge now": the head of `facts` is bound.
fn merge_now_on(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    facts: &PrFacts,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox, _) = answered(state, inbox, facts, "Merge now");
    (state, inbox)
}

#[test]
fn merge_now_merges_at_the_asked_head() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");

    let first = apply_at(&state, &inbox, &open(ready.clone())).unwrap();
    let qid = first.asked[0].clone();
    let Question::Choice {
        question,
        options,
        evidence,
        ..
    } = &first.state.as_ref().unwrap().questions[&qid]
    else {
        panic!()
    };
    assert_eq!(question, "Merge #31?");
    assert_eq!(options, &["Merge now", "Wait"]);
    assert_eq!(
        evidence,
        &format!(
            "All checks pass on {}. Method: squash. Nothing tested this change.",
            ready.head
        )
    );
    let (asked, inbox, taken) = answered(&state, &inbox, &ready, "Merge now");
    assert!(reads_pr_31(&taken.work), "{:?}", taken.work);
    assert!(
        merge_of(&taken.work).is_none(),
        "the answer itself merges nothing"
    );

    let read = apply_at(&asked, &inbox, &open(ready.clone())).unwrap();

    let order = merge_of(&read.work).expect("a merge");
    assert_eq!(order.head, ready.head_oid, "the full head");
    assert_eq!(order.bound.as_deref(), Some(ready.head.as_str()));
    assert_eq!(order.pr.as_str(), ready.id);
    assert_eq!(order.method, crate::domain::pr_facts::MergeMethod::Squash);
    assert_eq!(read.asked, Vec::<QuestionId>::new());
}

/// "ready to merge" with the size of its change read (fact F9).
fn ready_with_its_size() -> PrFacts {
    let mut ready = open_case("ready to merge");
    ready.changed_files = 5;
    ready.additions = 182;
    ready.deletions = 12;
    ready
}

/// The MERGE? card the read of `facts` asks on `state`.
fn merge_card(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, facts: &PrFacts) -> Question {
    let read = apply_at(state, inbox, &open(facts.clone())).unwrap();
    read.state.unwrap().questions[&read.asked[0]].clone()
}

/// Task 12, board 6.1: the card carries the read's facts; no passed QA plan, no round.
#[test]
fn the_merge_card_carries_the_reads_facts() {
    let (state, inbox) = in_review();
    let ready = ready_with_its_size();

    let card = merge_card(&state, &inbox, &ready);

    let Question::Choice {
        merge: Some(facts), ..
    } = &card
    else {
        panic!("{card:?}");
    };
    assert_eq!(facts.pr, 31);
    assert_eq!(facts.url, ready.url);
    assert_eq!(facts.head, ready.head);
    assert_eq!(facts.method, crate::domain::pr_facts::MergeMethod::Squash);
    assert_eq!(
        (facts.files, facts.additions, facts.deletions),
        (5, 182, 12)
    );
    assert_eq!(facts.checks, ready.checks.pass);
    assert_eq!(facts.approved_by, ready.approved_on_head);
    assert!(!facts.only_check);
    assert_eq!(facts.qa, None);
}

/// Task 12, Ruling 2-R22: where the Item's manual QA stands is on the card.
#[test]
fn the_merge_card_names_the_round_qa_passed_in() {
    let (mut state, mut inbox) = in_review();
    let (qid, asked_at) = qa_plan_of_15(&mut state);
    inbox.insert(
        id("1793534400301-answer-q"),
        qa_answer(&qid, &asked_at, "QA1 PASS"),
    );

    let card = merge_card(&state, &inbox, &ready_with_its_size());

    assert!(
        matches!(&card, Question::Choice { merge: Some(facts), .. } if facts.qa == Some(QaFacts { state: QaState::Passed, round: 1 })),
        "{card:?}"
    );
}

#[test]
fn wait_merges_nothing_and_asks_nothing_more_on_that_head() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");

    let (asked, inbox, taken) = answered(&state, &inbox, &ready, "Wait");

    assert!(taken.work.is_empty() && taken.asked.is_empty());
    assert_eq!(apply_at(&asked, &inbox, &open(ready)), None);
}

/// Review Focus 3: a head pushed after "Merge now" is not merged: the answer binds only the
/// head it was asked on, so a read of the new head sends no merge, and asks again once that
/// head is ready.
#[test]
fn a_head_pushed_after_merge_now_is_not_merged() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let (bound, inbox) = merge_now_on(&state, &inbox, &ready);

    let mut pushed = ready.clone();
    pushed.head_oid = "b2c3d4e5f6a1".repeat(4)[..40].to_owned();
    pushed.head = pushed.head_oid[..12].to_owned();
    let mut running = pushed.clone();
    running.checks.pending = 1;
    running.gates[1] = false;
    let read = apply_at(&bound, &inbox, &open(running));
    assert!(
        read.as_ref()
            .is_none_or(|patch| merge_of(&patch.work).is_none() && patch.asked.is_empty()),
        "a running check on the new head: nothing yet"
    );
    let again = apply_at(&bound, &inbox, &open(pushed.clone())).unwrap();

    assert!(merge_of(&again.work).is_none(), "another head: no merge");
    assert_eq!(
        again.asked,
        vec![QuestionId::new(format!("merge-acme-demo-15-{}", pushed.head)).unwrap()]
    );
}

/// Under the write guard the "Merge now" is answered as without it: the read past it
/// sends the merge to the client, whose held merge is the "would merge" line; nothing
/// is merged before the answer.
#[test]
fn under_the_guard_merge_now_is_a_would_merge_line() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let guarded = |state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, result: &WorkResult| {
        crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
            apply(state, inbox, result, ctx)
        })
    };
    let first = guarded(&state, &inbox, &open(ready.clone())).unwrap();
    assert!(merge_of(&first.work).is_none(), "{:?}", first.work);
    assert_eq!(first.asked.len(), 1);
    let (bound, inbox) = merge_now_on(&state, &inbox, &ready);

    let read = guarded(&bound, &inbox, &open(ready.clone())).unwrap();
    assert!(merge_of(&read.work).is_some(), "{:?}", read.work);
    let held = guarded(
        &bound,
        &inbox,
        &merge_tried(&ready.head_oid, Some(MergeOutcome::Guarded)),
    )
    .unwrap()
    .state
    .unwrap();

    let line = format!("would merge #31 @ {}", ready.head);
    assert!(lines_of(&held, "acme-demo-15").contains(&line));
    assert!(
        guarded(&held, &inbox, &open(ready))
            .is_none_or(|patch| merge_of(&patch.work).is_none() && patch.asked.is_empty()),
        "held once per head"
    );
}

/// "no checks yet" with no review asked and no approval: G1 and zero checks only.
fn alone_with_no_checks() -> PrFacts {
    let mut alone = open_case("no checks yet");
    alone.review = None;
    alone.approved_on_head.clear();
    alone.human_reviews = 0;
    alone.gates[2] = false;
    alone
}

/// Final review 2: a head read with zero checks for the first time (CI may not have
/// registered yet) asks nothing; its facts are written.
fn first_read_with_no_checks() -> (HudState, BTreeMap<InboxId, InboxDoc>, PrFacts) {
    let (state, inbox) = in_review();
    let alone = alone_with_no_checks();
    let first = apply_at(&state, &inbox, &open(alone.clone())).unwrap();
    assert!(first.asked.is_empty(), "{:?}", first.asked);
    assert!(merge_of(&first.work).is_none());
    (first.state.unwrap(), inbox, alone)
}

/// Spec §5.6: a PR no one needs to review and no one approved asks MERGE? with "You are
/// the only check."; one with no checks says "No checks ran.", on a later read of the same
/// head that still shows none (final review 2).
#[test]
fn no_reviewers_and_no_checks_ask_with_their_sentences() {
    let (state, inbox, alone) = first_read_with_no_checks();

    let patch = apply_at(&state, &inbox, &open(alone.clone())).unwrap();

    assert!(merge_of(&patch.work).is_none());
    let Question::Choice { evidence, .. } = &patch.state.unwrap().questions[&patch.asked[0]] else {
        panic!()
    };
    assert_eq!(
        evidence,
        &format!(
            "No conflict on {}. Method: squash. You are the only check. No checks ran. Nothing \
             tested this change.",
            alone.head
        )
    );
}

/// Ruling R47's bound (Task 19 fix round 2): the second read of a head with zero checks writes
/// `no checks ran on <head12>` once; the first read writes none (CI may not have registered).
#[test]
fn a_second_read_with_zero_checks_says_no_checks_ran_once() {
    let (state, inbox, alone) = first_read_with_no_checks();
    let line = crate::domain::pr_merge::no_checks_line(&alone.head);
    let count = |state: &HudState| {
        lines_of(state, "acme-demo-15")
            .iter()
            .filter(|written| **written == line)
            .count()
    };
    assert_eq!(count(&state), 0, "the first read writes none");

    let second = apply_at(&state, &inbox, &open(alone.clone())).unwrap();
    let state = second.state.unwrap();
    assert_eq!(count(&state), 1);

    let third = apply_at(&state, &inbox, &open(alone.clone()));
    let after = third.and_then(|patch| patch.state).unwrap_or(state);
    assert_eq!(count(&after), 1, "once per head");
}

/// Issue #152: the approved head of a repository whose workflows run on a PR push, read twice
/// with zero checks and held BLOCKED by GitHub (its required checks never came), is CI that did
/// not start: the CI card asks the user to start it, once per head; no "no checks ran" line
/// takes it as a repository with no CI, and no MERGE? is asked.
#[test]
fn an_approved_head_whose_ci_did_not_start_asks_the_ci_card_once() {
    let (state, inbox) = in_review();
    let mut blocked = open_case("no checks yet");
    blocked.ci_workflows = vec!["pr.yml".to_owned()];
    blocked.merge_state = crate::domain::pr_facts::MergeStateStatus::Blocked;
    blocked.gates[0] = false;
    let first = apply_at(&state, &inbox, &open(blocked.clone())).unwrap();
    assert!(first.asked.is_empty(), "{:?}", first.asked);
    let state = first.state.unwrap();

    let second = apply_at(&state, &inbox, &open(blocked.clone())).unwrap();

    assert!(merge_of(&second.work).is_none(), "{:?}", second.work);
    let after = second.state.unwrap();
    let lines = lines_of(&after, "acme-demo-15");
    assert!(!lines.contains(&crate::domain::pr_merge::no_checks_line(&blocked.head)));
    assert!(
        lines.contains(&crate::domain::pr_merge::ci_did_not_start_line(
            &blocked.head,
            &["pr.yml".to_owned()]
        )),
        "{lines:?}"
    );
    assert_eq!(second.asked.len(), 1, "{:?}", second.asked);
    let card = &second.asked[0];
    assert!(card.as_str().starts_with("ci-acme-demo-15-"), "{card}");
    let Question::Choice { evidence, .. } = &after.questions[card] else {
        panic!()
    };
    assert!(evidence.contains("pr.yml"), "{evidence}");
    let (doc_id, doc) = answer_to(&after, card, "I started it");
    let taken = taken_patch(&after, &inbox, &doc_id, &doc);
    assert!(taken.work.is_empty(), "{:?}", taken.work);
    let inbox = with_docs(&inbox, &taken);
    assert!(
        inbox[&doc_id].done_at().is_some(),
        "the answer is taken as is"
    );

    let third = apply_at(&after, &inbox, &open(blocked));
    assert!(
        third.is_none_or(|patch| patch.asked.is_empty()),
        "asked once per head"
    );
}

/// Issue #152: a head whose workflows run on a PR push, read twice with zero checks and not
/// held by GitHub, asks the CI card, not MERGE? with "No checks ran.".
#[test]
fn zero_checks_where_ci_runs_ask_the_ci_card_not_merge() {
    let (state, inbox) = in_review();
    let mut alone = alone_with_no_checks();
    alone.ci_workflows = vec!["pr.yml".to_owned()];
    let first = apply_at(&state, &inbox, &open(alone.clone())).unwrap();
    let state = first.state.unwrap();

    let second = apply_at(&state, &inbox, &open(alone)).unwrap();

    assert_eq!(second.asked.len(), 1, "{:?}", second.asked);
    assert!(
        second.asked[0].as_str().starts_with("ci-"),
        "{:?}",
        second.asked
    );
}

/// Final review 2: zero checks on another head than the one read before is a first read again.
#[test]
fn zero_checks_on_a_new_head_ask_nothing_on_its_first_read() {
    let (state, inbox, alone) = first_read_with_no_checks();
    let mut pushed = alone.clone();
    pushed.head_oid = "b2c3d4e5f6a1".repeat(4)[..40].to_owned();
    pushed.head = pushed.head_oid[..12].to_owned();

    let read = apply_at(&state, &inbox, &open(pushed));

    assert!(
        read.is_none_or(|patch| patch.asked.is_empty()),
        "a new head with zero checks waits for its next read"
    );
}

/// Final review 2: an open, unanswered MERGE? whose flags change on its head ("No checks ran."
/// asked, then CI came and passed) is asked again under a new id that keeps the head; the old
/// card is gone, and a "Merge now" sent to it merges nothing.
#[test]
fn an_open_merge_card_whose_flags_change_on_its_head_is_asked_again() {
    let (state, inbox, alone) = first_read_with_no_checks();
    let asked = apply_at(&state, &inbox, &open(alone.clone())).unwrap();
    let old = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let mut passed = alone.clone();
    passed.checks.pass = 1;
    passed.gates[1] = true;

    let again = apply_at(&asked, &inbox, &open(passed.clone())).unwrap();

    let new = QuestionId::new(format!("merge-acme-demo-15-{}-1", passed.head)).unwrap();
    assert_eq!(again.asked, vec![new.clone()]);
    let state = again.state.unwrap();
    assert!(!state.questions.contains_key(&old), "the old card is gone");
    let Question::Choice { evidence, .. } = &state.questions[&new] else {
        panic!()
    };
    assert_eq!(
        evidence,
        &format!(
            "All checks pass on {}. Method: squash. You are the only check. Nothing tested this \
             change.",
            passed.head
        )
    );
    assert!(
        apply_at(&state, &inbox, &open(passed.clone())).is_none_or(|patch| patch.asked.is_empty()),
        "the same flags ask nothing more"
    );

    let (doc_id, doc) = answer_to(&asked, &old, "Merge now");
    let late = taken_patch(&state, &inbox, &doc_id, &doc);
    let inbox = with_docs(&inbox, &late);
    let state = late.state.clone().unwrap_or(state);
    let read = apply_at(&state, &inbox, &open(passed));
    assert!(
        read.is_none_or(|patch| merge_of(&patch.work).is_none()),
        "an answer to the replaced card binds no head"
    );
}

#[test]
fn a_live_worker_holds_the_merge() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Blocked;

    let patch = apply_at(&state, &inbox, &case("ready to merge"));

    assert!(
        patch.is_none_or(|patch| merge_of(&patch.work).is_none()),
        "a Worker that waits on its QA round holds it (Ruling 3A-P6)"
    );
}

/// U18: under the guard a ready PR's merge goes to the client, which holds it as its
/// "would merge" line.
#[test]
fn under_the_write_guard_a_ready_pr_sends_the_merge_to_the_client() {
    let (state, inbox) = in_review();
    let (state, inbox) = merge_now_on(&state, &inbox, &open_case("ready to merge"));
    let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &case("ready to merge"), ctx)
    })
    .unwrap();
    assert!(merge_of(&patch.work).is_some(), "{:?}", patch.work);
}

#[test]
fn missing_approvals_ask_once_per_head() {
    let (state, inbox) = in_review();
    let waits = open_case("waits only for one requested reviewer");
    let read = open(waits.clone());

    let patch = apply_at(&state, &inbox, &read).unwrap();

    let asked = QuestionId::new(format!("merge-acme-demo-15-{}", waits.head)).unwrap();
    assert_eq!(patch.asked, vec![asked.clone()]);
    assert!(merge_of(&patch.work).is_none(), "no merge");
    let next = patch.state.unwrap();
    let Question::Choice {
        question,
        options,
        merge,
        ..
    } = &next.questions[&asked]
    else {
        panic!()
    };
    assert_eq!(question, "Merge #31 without the approval of reviewer-b?");
    assert_eq!(options[1], "Merge now without them");
    // Issue #134: the question carries the MERGE? card's facts, so the HUD shows it in that card.
    let merge = merge.as_ref().expect("a merge question carries its facts");
    assert_eq!((merge.pr, merge.head.as_str()), (31, waits.head.as_str()));
    assert_eq!(merge.approved_by, waits.approved_on_head);
    assert_eq!(apply_at(&next, &inbox, &read), None, "once per head");
}

/// Final review I6: merge cards do not pile up: a new head's ask takes the Item's
/// unanswered ask's place; an answered one stays, `bound_head` reads it.
#[test]
fn a_new_heads_ask_replaces_the_unanswered_one() {
    let (state, inbox) = in_review();
    let first = open_case("waits only for one requested reviewer");
    let asked = apply_at(&state, &inbox, &open(first.clone())).unwrap();
    let open_ask = asked.asked[0].clone();
    let asked = asked.state.unwrap();

    let mut pushed = first.clone();
    pushed.head = "0123456789ab".to_owned();
    let again = apply_at(&asked, &inbox, &open(pushed)).unwrap();

    let new_ask = again.asked[0].clone();
    assert_ne!(new_ask, open_ask);
    let next = again.state.unwrap();
    assert!(next.questions.contains_key(&new_ask));
    assert!(!next.questions.contains_key(&open_ask), "the old card goes");

    // An answered ask stays.
    let (doc_id, doc) = answer_to(&asked, &open_ask, "Wait for them");
    let inbox = with_docs(&inbox, &taken_patch(&asked, &inbox, &doc_id, &doc));
    let mut pushed = first;
    pushed.head = "0123456789ab".to_owned();
    let next = apply_at(&asked, &inbox, &open(pushed))
        .unwrap()
        .state
        .unwrap();
    assert!(next.questions.contains_key(&open_ask), "it was answered");
}

/// Final review I6: a PR that ended leaves no card to answer: a `Merged` read and a
/// `Closed` read drop the Item's unanswered asks.
#[test]
fn a_merged_or_closed_read_drops_the_unanswered_ask() {
    let (state, inbox) = in_review();
    let waits = open_case("waits only for one requested reviewer");
    let patch = apply_at(&state, &inbox, &open(waits)).unwrap();
    let ask = patch.asked[0].clone();
    let asked = patch.state.unwrap();

    let merged = apply_at(&asked, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    assert!(!merged.questions.contains_key(&ask), "merged");

    let closed = apply_at(
        &asked,
        &inbox,
        &result(
            START,
            WorkOutcome::PrRead {
                item: item_id("acme-demo-15"),
                number: 31,
                read: Ok(PrRead::Closed),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(!closed.questions.contains_key(&ask), "closed");
}

#[test]
fn merge_now_binds_its_head_and_a_new_head_asks_again() {
    let (state, inbox) = in_review();
    let waits = open_case("waits only for one requested reviewer");
    let asked = apply_at(&state, &inbox, &open(waits.clone())).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, &qid, "Merge now without them");

    let taken = taken_patch(&asked, &inbox, &doc_id, &doc);

    assert!(reads_pr_31(&taken.work), "{:?}", taken.work);
    let inbox = with_docs(&inbox, &taken);
    assert_eq!(
        pr_merge::bound_head(&asked, &inbox, &item_id("acme-demo-15")).as_deref(),
        Some(waits.head.as_str())
    );
    let read = apply_at(&asked, &inbox, &open(waits.clone())).unwrap();
    assert_eq!(
        merge_of(&read.work).map(|order| order.head.as_str()),
        Some(waits.head_oid.as_str()),
        "the bound head merges"
    );
    assert_eq!(
        merge_of(&read.work).and_then(|order| order.bound.as_deref()),
        Some(waits.head.as_str())
    );

    let mut pushed = waits.clone();
    pushed.head_oid = "b2c3d4e5f6a1".repeat(4)[..40].to_owned();
    pushed.head = pushed.head_oid[..12].to_owned();
    let again = apply_at(&asked, &inbox, &open(pushed.clone())).unwrap();
    assert!(merge_of(&again.work).is_none(), "another head: no merge");
    assert_eq!(
        again.asked,
        vec![QuestionId::new(format!("merge-acme-demo-15-{}", pushed.head)).unwrap()]
    );
}

#[test]
fn a_wait_answer_is_taken_and_asks_nothing_more_on_that_head() {
    let (state, inbox) = in_review();
    let waits = open_case("waits only for one requested reviewer");
    let asked = apply_at(&state, &inbox, &open(waits.clone())).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, &qid, "Wait for their approval");

    let taken = taken_patch(&asked, &inbox, &doc_id, &doc);

    assert!(taken.work.is_empty() && taken.asked.is_empty());
    let inbox = with_docs(&inbox, &taken);
    assert_eq!(apply_at(&asked, &inbox, &open(waits)), None);
}

/// A stale approver beside an approval of the head: the first read asks the reviewer
/// and no user, the read that landing asks puts the "Merge without …?" card, and Wait
/// leaves a reviewer who has been asked: no second request, no merge.
#[test]
fn a_stale_approver_is_asked_before_the_user_and_wait_leaves_them_asked() {
    let (state, inbox) = in_review();
    let PrRead::Open(facts) = crate::domain::pr_facts::examples::stale_beside_an_approval() else {
        panic!();
    };
    let facts = *facts;
    let requests = |work: &[Work]| {
        work.iter()
            .filter(|work| matches!(work, Work::RequestReviews { .. }))
            .count()
    };

    let first = apply_at(&state, &inbox, &open(facts.clone())).unwrap();
    assert_eq!(requests(&first.work), 1, "{:?}", first.work);
    assert!(first.asked.is_empty(), "no card yet");

    let landed = apply_at(
        &first.state.unwrap(),
        &inbox,
        &result(
            START,
            WorkOutcome::ReviewsRequested {
                item: item_id("acme-demo-15"),
                number: 31,
                logins: vec!["reviewer-b".to_owned()],
                head: facts.head.clone(),
                outcome: Ok(WriteOutcome::Sent),
            },
        ),
    )
    .unwrap();
    assert!(reads_pr_31(&landed.work), "{:?}", landed.work);
    assert!(landed.asked.is_empty(), "still no card");

    let read = apply_at(&landed.state.unwrap(), &inbox, &open(facts.clone())).unwrap();
    assert_eq!(requests(&read.work), 0, "{:?}", read.work);
    assert!(merge_of(&read.work).is_none(), "{:?}", read.work);
    let qid = read.asked[0].clone();
    assert_eq!(qid.as_str(), format!("merge-acme-demo-15-{}", facts.head));
    let asked = read.state.unwrap();

    let (doc_id, doc) = answer_to(&asked, &qid, "Wait for their approval");
    let inbox = with_docs(&inbox, &taken_patch(&asked, &inbox, &doc_id, &doc));

    assert_eq!(apply_at(&asked, &inbox, &open(facts)), None);
}

#[test]
fn bound_head_reads_the_question_id() {
    let (state, inbox) = in_review();
    let waits = open_case("waits only for one requested reviewer");
    let asked = apply_at(&state, &inbox, &open(waits.clone())).unwrap();
    let qid = asked.asked[0].clone();
    let asked = asked.state.unwrap();
    let (doc_id, doc) = answer_to(&asked, &qid, "not sure");

    let taken = taken_patch(&asked, &inbox, &doc_id, &doc);

    assert_eq!(
        taken.asked,
        vec![QuestionId::new(format!("merge-acme-demo-15-{}-1", waits.head)).unwrap()]
    );
    let InboxDoc::Answer { note, .. } = &taken.inbox[&doc_id] else {
        panic!()
    };
    assert_eq!(note.as_deref(), Some(pr_merge::NOT_AN_OPTION));
    // "Merge now" to the re-ask binds the same head.
    let reasked = taken.state.clone().unwrap();
    let inbox = with_docs(&inbox, &taken);
    let (now_id, now_doc) = answer_to(&reasked, &taken.asked[0], "Merge now without them");
    let bound = taken_patch(&reasked, &inbox, &id("1793534400400-answer-m"), &now_doc);
    let _ = now_id;
    let inbox = with_docs(&inbox, &bound);
    assert_eq!(
        pr_merge::bound_head(&reasked, &inbox, &item_id("acme-demo-15")).as_deref(),
        Some(waits.head.as_str())
    );
}

#[test]
fn review_null_with_an_approval_asks_never_merges() {
    let (state, inbox) = in_review();
    let read = case("review null with an approval");

    let patch = apply_at(&state, &inbox, &read).unwrap();

    assert!(merge_of(&patch.work).is_none());
    assert_eq!(patch.asked.len(), 1);
    let Question::Choice {
        question, merge, ..
    } = &patch.state.unwrap().questions[&patch.asked[0]]
    else {
        panic!()
    };
    assert!(question.ends_with("needs no review here. Merge it with reviewer-a' approval?"));
    // Issue #134: it shows in the MERGE? card, so it carries the card's facts.
    assert_eq!(merge.as_ref().map(|facts| facts.pr), Some(31));
}

#[test]
fn no_single_allowed_method_blocks_only_when_ready() {
    let (state, inbox) = in_review();
    let mut ready = open_case("ready to merge");
    ready.merge_methods = crate::domain::pr_facts::MergeMethods {
        squash: false,
        merge: true,
        rebase: true,
    };

    let next = apply_at(&state, &inbox, &open(ready))
        .unwrap()
        .state
        .unwrap();

    let line = "no merge method: squash is not allowed here and merge and rebase leave a choice";
    assert_eq!(item_of(&next).class, Class::Blocked);
    assert_eq!(item_of(&next).next.as_deref(), Some(line));
    assert!(lines_of(&next, "acme-demo-15").contains(&line.to_owned()));
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&next, &inbox, &doc_id, &retry);
    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    assert_eq!(item_of(&retried.state.unwrap()).class, Class::InReview);
}

#[test]
fn a_merged_try_reads_the_pr_again_and_writes_no_line() {
    let (state, inbox) = in_review();
    let patch = apply_at(
        &state,
        &inbox,
        &merge_tried(&"3".repeat(40), Some(MergeOutcome::Merged)),
    )
    .unwrap();
    assert!(reads_pr_31(&patch.work), "{:?}", patch.work);
    assert_eq!(
        item_of(&patch.state.unwrap()).history,
        item_of(&state).history
    );
    let not_tried = apply_at(&state, &inbox, &merge_tried(&"3".repeat(40), None)).unwrap();
    assert!(
        reads_pr_31(&not_tried.work),
        "not ready on the job's read: read again"
    );
}

#[test]
fn the_guarded_merge_writes_its_would_line() {
    let (state, inbox) = in_review();
    let patch = apply_at(
        &state,
        &inbox,
        &merge_tried(&"3".repeat(40), Some(MergeOutcome::Guarded)),
    )
    .unwrap();
    assert_eq!(patch.work, Vec::<Work>::new());
    assert!(
        lines_of(&patch.state.unwrap(), "acme-demo-15")
            .contains(&"would merge #31 @ 333333333333".to_owned())
    );
}

#[test]
fn a_refused_merge_writes_one_line_and_waits_for_a_new_head() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let refused = merge_tried(
        &ready.head_oid,
        Some(MergeOutcome::Refused(
            "Head branch was modified. Review and try the merge again.".to_owned(),
        )),
    );

    let patch = apply_at(&state, &inbox, &refused).unwrap();

    assert!(patch.work.is_empty(), "no loop: {:?}", patch.work);
    let next = patch.state.unwrap();
    let line = format!(
        "merge refused @ {}: Head branch was modified. Review and try the merge again.",
        ready.head
    );
    assert!(lines_of(&next, "acme-demo-15").contains(&line));
    assert_eq!(item_of(&next).class, Class::InReview);
    assert_eq!(apply_at(&next, &inbox, &refused), None, "one line");
    assert!(
        apply_at(&next, &inbox, &open(ready.clone()))
            .is_none_or(|patch| merge_of(&patch.work).is_none()),
        "no merge on that head again"
    );
    let mut pushed = ready.clone();
    pushed.head_oid = "4".repeat(40);
    pushed.head = "4".repeat(12);
    let (bound, inbox) = merge_now_on(&next, &inbox, &pushed);
    let read = apply_at(&bound, &inbox, &open(pushed.clone())).unwrap();
    assert_eq!(
        merge_of(&read.work).map(|order| order.head.as_str()),
        Some(pushed.head_oid.as_str()),
        "the next head tries again"
    );
}

/// Final review I5: a merge job whose own read failed for good tried nothing: one
/// line per reason, no head held, and the PR read again, whose ready facts merge.
#[test]
fn a_merge_whose_read_failed_is_not_tried_and_holds_no_head() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let (state, inbox) = merge_now_on(&state, &inbox, &ready);
    let unread = merge_tried(
        &ready.head_oid,
        Some(MergeOutcome::Unread("timed out".to_owned())),
    );

    let patch = apply_at(&state, &inbox, &unread).unwrap();

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let line = "merge not tried: could not read PR #31: timed out".to_owned();
    let lines = lines_of(&next, "acme-demo-15");
    assert_eq!(lines.iter().filter(|written| **written == line).count(), 1);
    assert!(
        !lines
            .iter()
            .any(|written| written.starts_with("merge refused @ ")),
        "{lines:?}"
    );
    let again = apply_at(&next, &inbox, &unread).unwrap().state.unwrap();
    let lines = lines_of(&again, "acme-demo-15");
    assert_eq!(
        lines.iter().filter(|written| **written == line).count(),
        1,
        "once per reason"
    );
    let read = apply_at(&again, &inbox, &open(ready.clone())).unwrap();
    assert_eq!(
        merge_of(&read.work).map(|order| order.head.as_str()),
        Some(ready.head_oid.as_str()),
        "the same head tries again"
    );
}

#[test]
fn retry_tries_a_refused_merge_again() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let (state, inbox) = merge_now_on(&state, &inbox, &ready);
    let next = apply_at(
        &state,
        &inbox,
        &merge_tried(
            &ready.head_oid,
            Some(MergeOutcome::Refused("a rule".to_owned())),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&next, &inbox, &doc_id, &retry);

    assert!(reads_pr_31(&patch.work), "{:?}", patch.work);
    let retried = patch.state.unwrap();
    assert!(lines_of(&retried, "acme-demo-15").contains(&pr_merge::RETRY_MERGE.to_owned()));
    let read = apply_at(&retried, &inbox, &open(ready.clone())).unwrap();
    assert_eq!(
        merge_of(&read.work).map(|order| order.head.as_str()),
        Some(ready.head_oid.as_str())
    );
}

/// A retry whose merge GitHub refuses again for the same reason writes the line
/// again, so the head is held once more: no merge at each later read.
#[test]
fn a_refusal_after_a_retry_holds_the_head_again() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let refused = merge_tried(
        &ready.head_oid,
        Some(MergeOutcome::Refused("a rule".to_owned())),
    );
    let once = apply_at(&state, &inbox, &refused).unwrap().state.unwrap();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&once, &inbox, &doc_id, &retry).state.unwrap();

    let again = apply_at(&retried, &inbox, &refused).unwrap().state.unwrap();

    let line = format!("merge refused @ {}: a rule", ready.head);
    assert_eq!(
        lines_of(&again, "acme-demo-15")
            .iter()
            .filter(|written| **written == line)
            .count(),
        2
    );
    assert!(
        apply_at(&again, &inbox, &open(ready)).is_none_or(|patch| merge_of(&patch.work).is_none()),
        "the head is held again"
    );
}

#[test]
fn a_merge_try_for_a_pr_no_longer_followed_is_dropped() {
    let (mut state, inbox) = in_review();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().class = Class::Done;
    assert_eq!(
        apply_at(
            &state,
            &inbox,
            &merge_tried(&"3".repeat(40), Some(MergeOutcome::Merged))
        ),
        None
    );
}

/// A read with a resolvable thread sends the resolve (rule 4), its Worker kept.
#[test]
fn a_read_with_a_resolvable_thread_sends_the_resolve() {
    let (state, inbox) = in_review();
    let read = open(open_case("a bot thread replied (resolvable)"));

    let patch = apply_at(&state, &inbox, &read).unwrap();

    let resolve = patch.work.iter().find_map(|work| match work {
        Work::Resolve {
            item,
            key,
            threads,
            ask_again,
            ..
        } => Some((item, key, threads, ask_again)),
        _ => None,
    });
    let (item, key, threads, ask_again) = resolve.expect("a resolve");
    assert_eq!(item, &item_id("acme-demo-15"));
    assert_eq!(key.number, 31);
    assert_eq!(threads, &[ThreadId::new("PRRT_bot1")]);
    assert_eq!(
        ask_again.as_ref().map(|ask| ask.reviewer),
        Some(AiReviewer::Copilot)
    );
    assert!(
        !Work::Resolve {
            item: item.clone(),
            key: key.clone(),
            pr: PrNodeId::new("PR_x"),
            threads: Vec::new(),
            ask_again: None,
        }
        .runs_a_worker()
    );
    let worker = patch.state.as_ref().map_or_else(
        || item_of(&state).worker.clone(),
        |next| item_of(next).worker.clone(),
    );
    assert_eq!(worker, item_of(&state).worker);
}

/// A resolve that landed writes its line with the ids, and Copilot's.
#[test]
fn a_resolve_lands_its_line_and_asks_copilot_again() {
    let (state, inbox) = in_review();

    let patch = apply_at(
        &state,
        &inbox,
        &resolved_of(
            vec![
                ("PRRT_a", Ok(WriteOutcome::Sent)),
                ("PRRT_b", Ok(WriteOutcome::Sent)),
            ],
            Some(Ok(WriteOutcome::Sent)),
        ),
    )
    .unwrap();

    let lines = lines_of(&patch.state.unwrap(), "acme-demo-15");
    assert!(
        lines.contains(&"resolved 2 agreed threads: PRRT_a, PRRT_b".to_owned()),
        "{lines:?}"
    );
    assert!(lines.contains(&"asked Copilot to review again".to_owned()));
}

/// The write guard held each write: its "would …" line, and the PR read again, which
/// that line keeps from asking the same write twice.
#[test]
fn the_guarded_client_writes_the_would_lines() {
    let (state, inbox) = in_review();

    let held = apply_at(
        &state,
        &inbox,
        &resolved_of(
            vec![("PRRT_a", Ok(WriteOutcome::Guarded))],
            Some(Ok(WriteOutcome::Guarded)),
        ),
    )
    .unwrap();
    let asked = apply_at(&state, &inbox, &requested_of(Ok(WriteOutcome::Guarded))).unwrap();

    assert!(reads_pr_31(&held.work), "{:?}", held.work);
    assert!(reads_pr_31(&asked.work), "{:?}", asked.work);
    let held = lines_of(&held.state.unwrap(), "acme-demo-15");
    assert!(
        held.contains(&"would resolve 1 agreed threads: PRRT_a".to_owned()),
        "{held:?}"
    );
    assert!(held.contains(&"would ask Copilot to review again".to_owned()));
    assert!(
        lines_of(&asked.state.unwrap(), "acme-demo-15")
            .contains(&"would re-request reviewer-a @ a1b2c3d4e5f6".to_owned())
    );
}

/// CI at 840d3a1 and 6e0f748: an agreed thread's held resolve came before the design
/// check and read nothing, so an unchanged PR was never checked. The read after it
/// asks the check, and the thread's "would resolve" line holds the resolve.
#[test]
fn under_the_guard_the_read_after_a_held_resolve_asks_the_design_check() {
    let (state, inbox) = designed();
    let facts = open_case("a bot thread replied (resolvable)");
    let first = guarded_read(&state, &inbox, &open(facts.clone())).unwrap();
    let thread = first
        .work
        .iter()
        .find_map(|work| match work {
            Work::Resolve { threads, .. } => Some(threads[0].as_str().to_owned()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{:?}", first.work));

    let held = guarded_read(
        &first.state.unwrap(),
        &inbox,
        &resolved_of(
            vec![(thread.as_str(), Ok(WriteOutcome::Guarded))],
            Some(Ok(WriteOutcome::Guarded)),
        ),
    )
    .unwrap();

    assert!(reads_pr_31(&held.work), "{:?}", held.work);
    let again = guarded_read(&held.state.unwrap(), &inbox, &open(facts.clone())).unwrap();
    assert_eq!(checks(&again.work), vec![facts.head_oid.as_str()]);
}

/// A held fix comes before the design check as a held resolve does: the read after
/// its "would send fix" line asks the check, and no second line.
#[test]
fn under_the_guard_the_read_after_a_held_fix_asks_the_design_check() {
    let (state, inbox) = designed();
    let facts = open_case("a person's open thread");

    let held = guarded_read(&state, &inbox, &open(facts.clone())).unwrap();

    assert!(reads_pr_31(&held.work), "{:?}", held.work);
    let next = held.state.unwrap();
    let again = guarded_read(&next, &inbox, &open(facts.clone())).unwrap();
    assert_eq!(checks(&again.work), vec![facts.head_oid.as_str()]);
    let lines = lines_of(&again.state.unwrap(), "acme-demo-15");
    let would = lines
        .iter()
        .filter(|line| line.starts_with("would send fix: "));
    assert_eq!(would.count(), 1, "{lines:?}");
}

/// The read after a held re-request asks it no more: its "would re-request" line
/// holds it, so the PR is not read for ever.
#[test]
fn under_the_guard_the_read_after_a_held_re_request_asks_it_no_more() {
    let (state, inbox) = in_review();
    let mut facts = open_case("an approval on an older head (stale)");
    facts
        .reviewer_ids
        .insert("reviewer-a".to_owned(), "U_reviewer_a".to_owned());
    let first = guarded_read(&state, &inbox, &open(facts.clone())).unwrap();
    let requested = result(
        START,
        WorkOutcome::ReviewsRequested {
            item: item_id("acme-demo-15"),
            number: 31,
            logins: vec!["reviewer-a".to_owned()],
            head: facts.head.clone(),
            outcome: Ok(WriteOutcome::Guarded),
        },
    );

    let held = guarded_read(&first.state.unwrap(), &inbox, &requested).unwrap();

    assert!(reads_pr_31(&held.work), "{:?}", held.work);
    let again = guarded_read(&held.state.unwrap(), &inbox, &open(facts))
        .map(|patch| patch.work)
        .unwrap_or_default();
    assert!(
        !again
            .iter()
            .any(|work| matches!(work, Work::RequestReviews { .. })),
        "{again:?}"
    );
}

/// A resolve and a re-request that landed read the PR again: the next step may need
/// no change on the PR to fire.
#[test]
fn resolved_and_re_requested_read_the_pr_again() {
    let (state, inbox) = in_review();

    let resolved = apply_at(
        &state,
        &inbox,
        &resolved_of(vec![("PRRT_a", Ok(WriteOutcome::Sent))], None),
    )
    .unwrap();
    let asked = apply_at(&state, &inbox, &requested_of(Ok(WriteOutcome::Sent))).unwrap();

    assert!(reads_pr_31(&resolved.work), "{:?}", resolved.work);
    assert!(reads_pr_31(&asked.work), "{:?}", asked.work);
    assert!(
        lines_of(&asked.state.unwrap(), "acme-demo-15")
            .contains(&"re-requested reviewer-a @ a1b2c3d4e5f6".to_owned())
    );
}

/// A refused resolve writes why once per head and reason, and reads the PR once more:
/// the read goes on to the later rules, so an unchanged PR does not stop there and
/// cannot loop. A `retry` tries it again, whose refusal is written and read again too.
#[test]
fn a_refused_resolve_writes_why_once_and_reads_on() {
    let (mut state, inbox) = in_review();
    let head = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2";
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .pr
        .as_mut()
        .unwrap()
        .head = Some(head.to_owned());
    let refused = resolved_of(
        vec![("PRRT_a", Err("thread not found".to_owned()))],
        Some(Err(crate::domain::follow::NO_BOT_ID.to_owned())),
    );

    let patch = apply_at(&state, &inbox, &refused).unwrap();

    assert!(reads_pr_31(&patch.work), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let lines = lines_of(&next, "acme-demo-15");
    let line = "could not resolve PRRT_a @ a1b2c3d4e5f6: thread not found".to_owned();
    assert!(lines.contains(&line));
    assert!(lines.contains(&"Copilot not asked again: no bot id read".to_owned()));
    assert_eq!(apply_at(&next, &inbox, &refused), None, "once per reason");

    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&next, &inbox, &doc_id, &retry);
    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    let again = retried.state.unwrap();
    assert!(
        lines_of(&again, "acme-demo-15").contains(&crate::domain::follow::RETRY_RESOLVE.to_owned())
    );
    let refused_again = apply_at(&again, &inbox, &refused).unwrap();
    assert!(reads_pr_31(&refused_again.work), "{:?}", refused_again.work);
    let lines = lines_of(&refused_again.state.unwrap(), "acme-demo-15");
    assert_eq!(lines.iter().filter(|written| **written == line).count(), 2);
}

/// A refused re-request writes why once per head, login and reason, and reads the PR
/// once more, as a refused resolve does: the line holds the step, so the read goes on
/// and cannot loop. A `retry` tries it again.
#[test]
fn a_refused_re_request_writes_why_once_and_reads_on() {
    let (state, inbox) = in_review();
    let refused = requested_of(Err("not a reviewer".to_owned()));

    let failed = apply_at(&state, &inbox, &refused).unwrap();

    assert!(reads_pr_31(&failed.work), "{:?}", failed.work);
    let next = failed.state.unwrap();
    let line = "could not re-request reviewer-a @ a1b2c3d4e5f6: not a reviewer".to_owned();
    assert!(lines_of(&next, "acme-demo-15").contains(&line));
    assert_eq!(
        apply_at(&next, &inbox, &refused),
        None,
        "the same reason again commits nothing"
    );

    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&next, &inbox, &doc_id, &retry);
    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    let again = retried.state.unwrap();
    assert!(
        lines_of(&again, "acme-demo-15")
            .contains(&crate::domain::follow::RETRY_RE_REQUEST.to_owned())
    );
    let refused_again = apply_at(&again, &inbox, &refused).unwrap();
    assert!(reads_pr_31(&refused_again.work), "{:?}", refused_again.work);
    let lines = lines_of(&refused_again.state.unwrap(), "acme-demo-15");
    assert_eq!(lines.iter().filter(|written| **written == line).count(), 2);
}

/// One `retry` of an Item with a refused resolve and a refused re-request tries both:
/// each has its own line, and neither waits for a second `retry`.
#[test]
fn a_retry_tries_a_refused_resolve_and_re_request_together() {
    let (state, inbox) = in_review();
    let thread = resolved_of(vec![("PRRT_a", Err("gone".to_owned()))], None);
    let next = apply_at(&state, &inbox, &thread).unwrap().state.unwrap();
    let refused = requested_of(Err("not a reviewer".to_owned()));
    let next = apply_at(&next, &inbox, &refused).unwrap().state.unwrap();

    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let again = taken_patch(&next, &inbox, &doc_id, &retry).state.unwrap();

    let lines = lines_of(&again, "acme-demo-15");
    assert!(lines.contains(&crate::domain::follow::RETRY_RESOLVE.to_owned()));
    assert!(lines.contains(&crate::domain::follow::RETRY_RE_REQUEST.to_owned()));
}

/// A stale approver GitHub will not ask holds nothing: the read the refusal sends goes
/// on to the "Merge without …?" card.
#[test]
fn a_refused_re_request_still_reaches_the_merge_ask() {
    let (state, inbox) = in_review();
    let PrRead::Open(facts) = crate::domain::pr_facts::examples::stale_beside_an_approval() else {
        panic!();
    };
    let facts = *facts;
    let first = apply_at(&state, &inbox, &open(facts.clone())).unwrap();
    let refused = apply_at(
        &first.state.unwrap(),
        &inbox,
        &result(
            START,
            WorkOutcome::ReviewsRequested {
                item: item_id("acme-demo-15"),
                number: 31,
                logins: vec!["reviewer-b".to_owned()],
                head: facts.head.clone(),
                outcome: Err("not a reviewer".to_owned()),
            },
        ),
    )
    .unwrap();

    let read = apply_at(&refused.state.unwrap(), &inbox, &open(facts.clone())).unwrap();

    assert!(
        read.work
            .iter()
            .all(|work| !matches!(work, Work::RequestReviews { .. })),
        "{:?}",
        read.work
    );
    assert_eq!(
        read.asked[0].as_str(),
        format!("merge-acme-demo-15-{}", facts.head)
    );
}

/// A stale approval sends the re-request on the head, while the Worker lives too.
#[test]
fn a_stale_approval_sends_the_re_request() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let mut facts = open_case("an approval on an older head (stale)");
    facts
        .reviewer_ids
        .insert("reviewer-a".to_owned(), "U_reviewer_a".to_owned());

    let patch = apply_at(&state, &inbox, &open(facts.clone())).unwrap();

    let Some(Work::RequestReviews {
        head, reviewers, ..
    }) = patch
        .work
        .iter()
        .find(|work| matches!(work, Work::RequestReviews { .. }))
    else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(head, &facts.head);
    assert_eq!(
        reviewers,
        &[("reviewer-a".to_owned(), ReviewerId::new("U_reviewer_a"))]
    );
}

/// U18: under the guard a resolvable thread's resolve goes to the client, which
/// holds it as its "would resolve" line.
#[test]
fn under_the_write_guard_a_resolvable_thread_goes_to_the_client() {
    let (state, inbox) = in_review();
    let read = open(open_case("a bot thread replied (resolvable)"));

    let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &read, ctx)
    })
    .unwrap();

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Resolve { .. })),
        "{:?}",
        patch.work
    );
}

/// A resolve outcome for a PR the Item no longer follows is dropped.
#[test]
fn a_resolve_of_a_pr_no_longer_followed_is_dropped() {
    let (mut state, inbox) = in_review();
    state.items.get_mut(&item_id("acme-demo-15")).unwrap().pr = Some(Pr::opened(32));

    assert_eq!(
        apply_at(
            &state,
            &inbox,
            &resolved_of(vec![("PRRT_a", Ok(WriteOutcome::Sent))], None)
        ),
        None
    );
}

// Plan 3A Task 11: the design check.

/// `in_review()` with acme-demo-15 rated `design: needed`.
fn designed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.rating.as_mut().unwrap().design = Design::Needed;
    (state, inbox)
}

fn checked_of(head: &str, outcome: CheckOutcome) -> WorkResult {
    result(
        START,
        WorkOutcome::DesignChecked {
            item: item_id("acme-demo-15"),
            number: 31,
            head: head.to_owned(),
            fetched: None,
            compared: None,
            outcome,
        },
    )
}

/// `state` after the read of `facts`.
fn read_into(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, facts: &PrFacts) -> Patch {
    apply_at(state, inbox, &open(facts.clone())).unwrap()
}

fn checks(work: &[Work]) -> Vec<&str> {
    work.iter()
        .filter_map(|work| match work {
            Work::DesignCheck { item, key, head } => {
                assert_eq!((item, key.number), (&item_id("acme-demo-15"), 31));
                Some(head.as_str())
            }
            _ => None,
        })
        .collect()
}

fn g4(state: &HudState) -> GateWord {
    match &item_of(state).pr.as_ref().unwrap().gates {
        Gates::Words(words) => words[3],
        Gates::Legacy(_) => panic!("legacy gates"),
    }
}

#[test]
fn no_login_holds_a_design_item_with_one_wait_line() {
    let (state, inbox) = designed();
    let ready = PrFacts {
        me: None,
        ..open_case("ready to merge")
    };

    let patch = read_into(&state, &inbox, &ready);

    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let wait = crate::domain::follow::DESIGN_WAITS_FOR_LOGIN.to_owned();
    assert_eq!(item_of(&next).next.as_ref(), Some(&wait));
    let again = apply_at(&next, &inbox, &open(ready)).and_then(|p| p.state);
    let lines = lines_of(again.as_ref().unwrap_or(&next), "acme-demo-15");
    assert_eq!(lines.iter().filter(|l| **l == wait).count(), 1, "{lines:?}");
}

#[test]
fn a_new_head_sets_g4_run_and_checks_once() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");

    let first = read_into(&state, &inbox, &ready);

    assert_eq!(checks(&first.work), vec![ready.head_oid.as_str()]);
    let next = first.state.unwrap();
    assert_eq!(g4(&next), GateWord::Run);
    assert_eq!(
        item_of(&next).pr.as_ref().unwrap().design_head.as_deref(),
        Some(ready.head_oid.as_str())
    );
    assert!(
        apply_at(&next, &inbox, &open(ready.clone()))
            .is_none_or(|patch| checks(&patch.work).is_empty()),
        "the same head is not checked again"
    );
}

#[test]
fn a_design_none_item_has_g4_na_and_no_check() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");

    let patch = apply_at(&state, &inbox, &open(ready));

    let patch = patch.unwrap_or_default();
    assert_eq!(checks(&patch.work), Vec::<&str>::new());
    let next = patch.state.unwrap_or(state);
    assert_eq!(g4(&next), GateWord::Na);
}

/// 3B-U2: under the guard the design check runs for real (a read-only `-p` call):
/// the read asks it, G4 `run`, and the actor lets it through.
#[test]
fn under_the_write_guard_a_read_asks_the_design_check() {
    let (state, inbox) = designed();
    let read = open(open_case("ready to merge"));

    let patch = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&state, &inbox, &read, ctx)
    })
    .unwrap();

    let check = patch
        .work
        .iter()
        .find(|work| matches!(work, Work::DesignCheck { .. }));
    assert!(
        check.is_some_and(|work| !work.held_by_the_guard()),
        "{:?}",
        patch.work
    );
    assert_eq!(g4(&patch.state.unwrap()), GateWord::Run);
}

#[test]
fn a_pass_reads_the_pr_again() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();

    let passed = apply_at(
        &asked,
        &inbox,
        &checked_of(&ready.head_oid, CheckOutcome::Verdict(DesignVerdict::Pass)),
    )
    .unwrap();

    assert!(reads_pr_31(&passed.work), "{:?}", passed.work);
    let next = passed.state.unwrap();
    assert_eq!(g4(&next), GateWord::Ok);
    assert!(
        lines_of(&next, "acme-demo-15")
            .contains(&format!("design check: pass @ {}", &ready.head_oid[..12]))
    );
    // The read it asks checks nothing more on that head: G4 passed, it asks MERGE?
    // (Task 12, spec §5.6) and the "Merge now" merges.
    let (bound, inbox) = merge_now_on(&next, &inbox, &ready);
    let work = apply_at(&bound, &inbox, &open(ready.clone())).unwrap().work;
    assert!(
        matches!(work.as_slice(), [Work::Merge { order, .. }] if order.head == ready.head_oid),
        "{work:?}"
    );
}

/// Issue #128: the HUD's Merge on an approved PR with its checks passed reads the PR again, and
/// that read merges at the head the press bound, as a "Merge now" does: no card answer needed.
#[test]
fn the_hud_merge_merges_an_approved_pr_at_the_read_head() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    let (doc_id, merge) = command("mergePr", Some(ITEM_15));

    let taken = taken_patch(&asked, &inbox, &doc_id, &merge);

    assert!(reads_pr_31(&taken.work), "{:?}", taken.work);
    let pressed = taken.state.unwrap();
    assert!(
        lines_of(&pressed, ITEM_15).contains(&crate::domain::pr_actions::merge_asked(
            &ready.head_oid[..12]
        ))
    );
    let mut inbox = inbox.clone();
    inbox.extend(taken.inbox);
    let work = apply_at(&pressed, &inbox, &open(ready.clone()))
        .unwrap()
        .work;
    assert!(
        matches!(work.as_slice(), [Work::Merge { order, .. }] if order.head == ready.head_oid),
        "{work:?}"
    );
}

/// Issue #128: a new head since the press merges nothing: the MERGE? card asks on it.
#[test]
fn the_hud_merge_merges_nothing_on_a_new_head() {
    let (state, inbox) = in_review();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    let (doc_id, merge) = command("mergePr", Some(ITEM_15));
    let pressed = taken_patch(&asked, &inbox, &doc_id, &merge).state.unwrap();
    let mut moved = ready.clone();
    moved.head_oid = "f".repeat(40);
    moved.head = "f".repeat(12);

    let work = apply_at(&pressed, &inbox, &open(moved)).map(|patch| patch.work);

    assert!(
        !work
            .unwrap_or_default()
            .iter()
            .any(|work| matches!(work, Work::Merge { .. })),
        "no merge on a head the user did not see"
    );
}

/// Issue #128: Merge on a PR not approved, or with no PR read yet, is refused with a note.
#[test]
fn the_hud_merge_is_refused_on_a_pr_that_is_not_approved() {
    let (state, inbox) = in_review();
    let (doc_id, merge) = command("mergePr", Some(ITEM_15));

    let taken = taken_patch(&state, &inbox, &doc_id, &merge);

    assert_eq!(taken.work, Vec::new());
    assert_eq!(
        taken.inbox.values().find_map(note_of),
        Some(crate::domain::pr_actions::NOT_READY)
    );
}

/// Issue #128: Read the PR again reads it now, with its line.
#[test]
fn read_the_pr_again_reads_it_now() {
    let (state, inbox) = in_review();
    let (doc_id, read) = command("readPr", Some(ITEM_15));

    let taken = taken_patch(&state, &inbox, &doc_id, &read);

    assert!(reads_pr_31(&taken.work), "{:?}", taken.work);
    assert!(
        lines_of(&taken.state.unwrap(), ITEM_15)
            .contains(&crate::domain::pr_actions::read_asked(31))
    );
}

#[test]
fn a_pass_on_an_old_head_is_dropped() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    let pushed = PrFacts {
        head: "b2c3d4e5f6a1".to_owned(),
        head_oid: format!("b2c3d4e5f6a1{}", "0".repeat(28)),
        ..ready.clone()
    };
    let moved = read_into(&asked, &inbox, &pushed).state.unwrap();

    assert_eq!(
        apply_at(
            &moved,
            &inbox,
            &checked_of(&ready.head_oid, CheckOutcome::Verdict(DesignVerdict::Pass)),
        ),
        None
    );
}

#[test]
fn differs_sends_the_rows_as_a_design_fix() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    let rows = "| element | design | PR |\n|---|---|---|\n| Save | right | left |";

    let differs = apply_at(
        &asked,
        &inbox,
        &checked_of(
            &ready.head_oid,
            CheckOutcome::Verdict(DesignVerdict::Differs(rows.to_owned())),
        ),
    )
    .unwrap();

    assert!(reads_pr_31(&differs.work));
    let next = differs.state.unwrap();
    assert_eq!(g4(&next), GateWord::Differs);
    let fixed = read_into(&next, &inbox, &ready);
    let Some(Work::Stop {
        then: Some(then), ..
    }) = fixed.work.first()
    else {
        panic!("{:?}", fixed.work);
    };
    let Work::Resume { text, .. } = then.as_ref() else {
        panic!("{then:?}");
    };
    assert_eq!(
        text,
        &format!(
            "fix: design differences on PR #31 at {}:\n{rows}",
            ready.head
        )
    );
    assert_eq!(
        fix_lines(&fixed.state.unwrap()),
        vec![format!("fix sent: design @ {}", ready.head)]
    );
}

/// Issue #138: the saved page the design Agent drew, the copy a check usually reads.
fn saved_copy() -> Compared {
    Compared {
        path: "/stage/design-acme-demo-15/2.html".to_owned(),
        origin: CopyOrigin::Saved,
    }
}

/// A check of `head` that read `compared` and came to `outcome`.
fn checked_against(head: &str, compared: Compared, outcome: CheckOutcome) -> WorkResult {
    result(
        START,
        WorkOutcome::DesignChecked {
            item: item_id("acme-demo-15"),
            number: 31,
            head: head.to_owned(),
            fetched: None,
            compared: Some(compared),
            outcome,
        },
    )
}

const SAVED_WORDS: &str = "the page saved when the design was drawn, not the live artifact: /stage/design-acme-demo-15/2.html";

/// Issue #138: a design check that came to a verdict says which copy it read, so a person who
/// sees "differs" can tell an old copy from the live design.
#[test]
fn a_verdict_names_the_copy_it_compared_with() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();

    let passed = apply_at(
        &asked,
        &inbox,
        &checked_against(
            &ready.head_oid,
            saved_copy(),
            CheckOutcome::Verdict(DesignVerdict::Pass),
        ),
    )
    .unwrap()
    .state
    .unwrap();

    assert!(
        lines_of(&passed, "acme-demo-15")
            .contains(&format!("design check: compared with {SAVED_WORDS}"))
    );
}

/// Issue #138: the design fix the Worker gets names the copy too, and says the next check
/// reads the file again, so the Worker can tell the person the copy is old.
#[test]
fn the_design_fix_names_the_copy_the_check_read() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    let rows = "| element | design | PR |\n|---|---|---|\n| Save | right | left |";
    let differs = apply_at(
        &asked,
        &inbox,
        &checked_against(
            &ready.head_oid,
            saved_copy(),
            CheckOutcome::Verdict(DesignVerdict::Differs(rows.to_owned())),
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let fixed = read_into(&differs, &inbox, &ready);

    let Some(Work::Stop {
        then: Some(then), ..
    }) = fixed.work.first()
    else {
        panic!("{:?}", fixed.work);
    };
    let Work::Resume { text, .. } = then.as_ref() else {
        panic!("{then:?}");
    };
    assert_eq!(
        text,
        &format!(
            "fix: design differences on PR #31 at {}:\n{rows}\n\nThe check compared the PR with \
             {SAVED_WORDS}. It reads that file again at each check: a newer page saved over \
             it is what the next check compares with.",
            ready.head
        )
    );
}

#[test]
fn no_copy_skips_with_g4_na_and_a_fetched_copy_is_kept() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();

    let skipped = apply_at(
        &asked,
        &inbox,
        &checked_of(&ready.head_oid, CheckOutcome::NoCopy),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(g4(&skipped), GateWord::Na);
    assert!(
        lines_of(&skipped, "acme-demo-15")
            .contains(&"design check: no local copy of the design".to_owned())
    );
    let fetched = result(
        START,
        WorkOutcome::DesignChecked {
            item: item_id("acme-demo-15"),
            number: 31,
            head: ready.head_oid.clone(),
            fetched: Some("existing.png".to_owned()),
            compared: None,
            outcome: CheckOutcome::Verdict(DesignVerdict::Pass),
        },
    );
    let kept = apply_at(&asked, &inbox, &fetched).unwrap().state.unwrap();
    assert_eq!(
        item_of(&kept).pr.as_ref().unwrap().design_copy.as_deref(),
        Some("existing.png")
    );
}

#[test]
fn a_failed_check_keeps_g4_run_and_retry_checks_again() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();

    let failed = apply_at(
        &asked,
        &inbox,
        &checked_of(
            &ready.head_oid,
            CheckOutcome::Failed("not PASS nor a table".to_owned()),
        ),
    )
    .unwrap();

    assert_eq!(failed.work, Vec::new());
    let next = failed.state.unwrap();
    assert_eq!(g4(&next), GateWord::Run);
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some("design check failed: not PASS nor a table")
    );
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&next, &inbox, &doc_id, &retry);
    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    let again = retried.state.unwrap();
    assert_eq!(item_of(&again).pr.as_ref().unwrap().design_head, None);
    assert!(lines_of(&again, "acme-demo-15").contains(&"retry: design check".to_owned()));
}

/// The Item the ruling's route leaves (no Worker in this Run): `retry` of a failed
/// check reads the PR again, never a first start.
#[test]
fn retry_of_a_failed_check_without_a_worker_checks_again() {
    let (mut state, inbox) = in_review_without_a_session();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .rating
        .as_mut()
        .unwrap()
        .design = Design::Needed;
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    let failed = apply_at(
        &asked,
        &inbox,
        &checked_of(
            &ready.head_oid,
            CheckOutcome::Failed("timed out".to_owned()),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&failed, &inbox, &doc_id, &retry);

    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    assert!(
        !retried
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })),
        "{:?}",
        retried.work
    );
}

/// The design check asked on PR #31's head and never landed: G4 `run`,
/// `pr.designHead` that head, `next` as the ask left it (no `CHECK_FAILED`).
fn asked_check() -> (HudState, BTreeMap<InboxId, InboxDoc>, PrFacts) {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");
    let asked = read_into(&state, &inbox, &ready).state.unwrap();
    assert_eq!(g4(&asked), GateWord::Run);
    (asked, inbox, ready)
}

/// The resumed Board read of the Run with acme-demo-15 `in-review` on PR #31.
fn resumed_on_pr_31() -> WorkResult {
    let mut in_review_row = row("acme/demo", 15);
    in_review_row.class = Class::InReview;
    in_review_row.pr = Some(linked_pr(31, false));
    in_review_row.prs = vec![linked_pr(31, false)];
    let WorkOutcome::Board(mut read) = board(vec![in_review_row, row("acme/demo", 16)]) else {
        unreachable!("board() is a Board");
    };
    read.resumed = true;
    result(START, WorkOutcome::Board(read))
}

/// 3A-U6 review: the engine died while a design check ran. The resumed Board commit
/// clears `pr.designHead`, so its read of PR #31 asks the check again, once.
#[test]
fn a_resumed_board_asks_again_a_check_the_engine_died_in() {
    let (asked, inbox, ready) = asked_check();

    let resumed = apply_at(&asked, &inbox, &resumed_on_pr_31()).unwrap();

    let pr_31_reads = resumed
        .work
        .iter()
        .filter(|work| {
            matches!(work, Work::ReadPr { item, key }
            if item == &item_id("acme-demo-15") && key.number == 31)
        })
        .count();
    assert_eq!(pr_31_reads, 1, "{:?}", resumed.work);
    assert_eq!(checks(&resumed.work), Vec::<&str>::new());
    let next = resumed.state.unwrap();
    assert_eq!(item_of(&next).pr.as_ref().unwrap().design_head, None);
    let read = read_into(&next, &inbox, &ready);
    assert_eq!(checks(&read.work), vec![ready.head_oid.as_str()]);
}

/// Issue #138: an Item stopped on "design still differs after two fixes" may be stopped
/// by a copy that is old. `retry` checks the same head again, so a newer page saved over
/// the copy is read, instead of a third round on the same table.
#[test]
fn retry_after_the_design_stopped_still_differing_checks_the_head_again() {
    let (asked, inbox, ready) = asked_check();
    let rows = "| element | design | PR |\n|---|---|---|\n| Save | right | left |";
    let mut stopped = apply_at(
        &asked,
        &inbox,
        &checked_of(
            &ready.head_oid,
            CheckOutcome::Verdict(DesignVerdict::Differs(rows.to_owned())),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    stopped
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .next = Some(crate::domain::follow::DESIGN_STILL_DIFFERS.to_owned());
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&stopped, &inbox, &doc_id, &retry);

    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    let again = retried.state.unwrap();
    assert_eq!(item_of(&again).pr.as_ref().unwrap().design_head, None);
    let read = read_into(&again, &inbox, &ready);
    assert_eq!(checks(&read.work), vec![ready.head_oid.as_str()]);
}

/// A resumed Board commit leaves a check that landed alone: G4 `ok` asks none.
#[test]
fn a_resumed_board_asks_no_check_that_landed() {
    let (asked, inbox, ready) = asked_check();
    let passed = apply_at(
        &asked,
        &inbox,
        &checked_of(&ready.head_oid, CheckOutcome::Verdict(DesignVerdict::Pass)),
    )
    .unwrap()
    .state
    .unwrap();

    let resumed = apply_at(&passed, &inbox, &resumed_on_pr_31()).unwrap();

    let next = resumed.state.unwrap();
    assert_eq!(
        item_of(&next).pr.as_ref().unwrap().design_head.as_deref(),
        Some(ready.head_oid.as_str())
    );
}

/// `retry` of an Item whose check the engine died in (no `CHECK_FAILED` next) reads
/// the PR again with `designHead` cleared: the follow asks the check again. One still
/// in flight is the run loop's to drop (one check per Item and head).
#[test]
fn retry_asks_again_a_check_that_never_landed() {
    let (asked, inbox, _) = asked_check();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&asked, &inbox, &doc_id, &retry);

    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    let again = retried.state.unwrap();
    assert_eq!(item_of(&again).pr.as_ref().unwrap().design_head, None);
    assert!(lines_of(&again, "acme-demo-15").contains(&"retry: design check".to_owned()));
}

/// `retry` while the check is still in flight: the check then lands on its head, and
/// the retry's read asks no second paid check of that head.
#[test]
fn a_check_landing_after_a_retry_is_not_asked_again() {
    let (asked, inbox, ready) = asked_check();
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let retried = taken_patch(&asked, &inbox, &doc_id, &retry).state.unwrap();

    let passed = apply_at(
        &retried,
        &inbox,
        &checked_of(&ready.head_oid, CheckOutcome::Verdict(DesignVerdict::Pass)),
    )
    .unwrap()
    .state
    .unwrap();

    assert_eq!(
        item_of(&passed).pr.as_ref().unwrap().design_head.as_deref(),
        Some(ready.head_oid.as_str())
    );
    assert!(
        apply_at(&passed, &inbox, &open(ready)).is_none_or(|patch| checks(&patch.work).is_empty())
    );
}

/// A failed check whose `CHECK_FAILED` next another step overwrote (a fix's
/// `next = ""`): `retry` still checks again, by the state, not the `next`.
#[test]
fn retry_checks_again_a_failed_check_whose_next_was_overwritten() {
    let (asked, inbox, ready) = asked_check();
    let mut failed = apply_at(
        &asked,
        &inbox,
        &checked_of(
            &ready.head_oid,
            CheckOutcome::Failed("timed out".to_owned()),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    failed.items.get_mut(&item_id("acme-demo-15")).unwrap().next = Some(String::new());
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&failed, &inbox, &doc_id, &retry);

    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    assert_eq!(
        item_of(&retried.state.unwrap())
            .pr
            .as_ref()
            .unwrap()
            .design_head,
        None
    );
}

/// An Item held by differences no fix may follow (another's PR under `mergeOnly`):
/// `retry` makes it `in-review` and reads the PR with `designHead` cleared, so the
/// follow checks the head again.
#[test]
fn retry_of_a_merge_only_hold_checks_again() {
    let (asked, inbox, ready) = asked_check();
    let mut held = apply_at(
        &asked,
        &inbox,
        &checked_of(
            &ready.head_oid,
            CheckOutcome::Verdict(DesignVerdict::Differs(
                "| a | b | c |\n|---|---|---|\n| x | y | z |".to_owned(),
            )),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let it = held.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some(crate::domain::design_check::differs_no_fix(31));
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&held, &inbox, &doc_id, &retry);

    assert!(reads_pr_31(&retried.work), "{:?}", retried.work);
    let again = retried.state.unwrap();
    assert_eq!(item_of(&again).class, Class::InReview);
    assert_eq!(item_of(&again).pr.as_ref().unwrap().design_head, None);
    assert!(lines_of(&again, "acme-demo-15").contains(&"retry: design check".to_owned()));
}

fn changed_to(rows: Vec<Row>) -> WorkResult {
    result(START, WorkOutcome::Changed(change(rows)))
}

fn linked_pr(number: u32, is_draft: bool) -> crate::domain::LinkedPr {
    crate::domain::LinkedPr {
        url: format!("https://github.com/acme/demo/pull/{number}"),
        state: crate::domain::PullRequestState::Open,
        is_draft,
        head_ref_name: format!("gh-{number}"),
    }
}

// Plan 3A Task 13: after the merge (U17, 3A-U1).

/// A `Merged` read of acme-demo-15's PR #`number` that closes the issues `numbers`
/// of acme/demo.
pub(super) fn merged_of(number: u32, numbers: &[u32]) -> WorkResult {
    result(
        START,
        WorkOutcome::PrRead {
            item: item_id("acme-demo-15"),
            number,
            read: Ok(PrRead::Merged {
                merged_at: None,
                closes: numbers
                    .iter()
                    .map(|n| IssueKey {
                        repo: RepoName::new("acme/demo").unwrap(),
                        number: *n,
                    })
                    .collect(),
            }),
        },
    )
}

/// `result` applied over the agents Setup, which names its board's words.
fn on_board(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    result: &WorkResult,
) -> Option<Patch> {
    in_agents_context(|ctx| {
        apply(
            &with_rows(state, agents_rows()),
            &crate::domain::examples::agents_inbox(inbox),
            result,
            ctx,
        )
    })
}

fn moves(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| {
            matches!(work, Work::MoveDone { item, key }
            if item == &item_id("acme-demo-15") && key.number == 15)
        })
        .count()
}

/// `in_review()` with a `cherryPick` in the rating.
fn picking() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
    (state, inbox)
}

/// `picking()` after the merge of PR #31: the cherry-pick Worker started and its
/// `PR:` line opened PR #38.
fn on_the_cherry_pick_pr() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = picking();
    let mut next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let it = next.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker = Some(Worker::new(WorkerState::Done, None));
    it.pr = Some(Pr::opened(38));
    it.add_line(
        &now(),
        "PR #38 opened: https://github.com/acme/demo/pull/38".to_owned(),
    );
    (next, inbox)
}

#[test]
fn a_merged_read_moves_the_card_and_marks_done() {
    let (state, inbox) = in_review();

    let patch = on_board(&state, &inbox, &merged_of(31, &[15])).unwrap();

    let next = patch.state.clone().unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(
        lines_of(&next, "acme-demo-15")
            .iter()
            .filter(|line| *line == MERGED)
            .count(),
        1
    );
    assert_eq!(moves(&patch), 1, "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "the PR closes #15: no Part of");

    let landed = on_board(
        &next,
        &inbox,
        &result(
            START,
            WorkOutcome::Moved {
                item: item_id("acme-demo-15"),
                status: "Done".to_owned(),
                outcome: HoldOutcome::Moved,
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(lines_of(&landed, "acme-demo-15").contains(&pr_merge::moved_to("Done")));
}

#[test]
fn no_board_moves_no_card() {
    let (state, inbox) = in_review();

    let patch = apply_at(&state, &inbox, &merged_of(31, &[15])).unwrap();

    assert_eq!(moves(&patch), 0, "the default Setup has no board");
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert!(lines_of(&next, "acme-demo-15").contains(&MERGED.to_owned()));
}

/// U18 (replaces the follow-up's wait under the guard): the merged PR's follow-up
/// runs: the card move goes to the client (its "would move" line), and the
/// cherry-pick's start is one "would start" line, no Worker and no Dispatch.
#[test]
fn under_the_write_guard_the_merged_follow_up_runs_with_would_lines() {
    let (state, inbox) = picking();

    let patch = in_agents_context_guarded(true, |ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &merged_of(31, &[15]),
            ctx,
        )
    })
    .unwrap();

    assert_eq!(moves(&patch), 1, "{:?}", patch.work);
    assert!(
        patch.work.iter().all(|work| !work.held_by_the_guard()),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert!(lines_of(&next, "acme-demo-15").contains(&MERGED.to_owned()));
    assert_eq!(item.cherry_pick_of, Some(31));
    assert_eq!(item.class, Class::CherryPick);
    assert_eq!(item.next.as_deref(), Some("would start gh-15-cherry-pick"));
    assert!(
        item.worker
            .as_ref()
            .is_none_or(|worker| !worker.state.is_live())
    );
}

/// `picking()` after a merge of PR #31 under the write guard: Class `cherry-pick`, no
/// PR, no live Worker, `next` the "would start" line.
fn held_cherry_pick() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = picking();
    let next = in_agents_context_guarded(true, |ctx| {
        apply(
            &with_rows(&state, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &merged_of(31, &[15]),
            ctx,
        )
    })
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&next).class, Class::CherryPick);
    (next, inbox)
}

/// The cherry-pick start `work` holds: alone, or after the old Worker's stop.
fn cherry_pick_starts(work: &[Work]) -> usize {
    work.iter()
        .filter(|work| {
            let start = match work {
                Work::Stop { then, .. } => then.as_deref(),
                other => Some(*other),
            };
            matches!(
                start,
                Some(Work::Dispatch {
                    kind: StartKind::CherryPick { .. },
                    ..
                })
            )
        })
        .count()
}

/// The resumed Board read of a Run with acme-demo-15's issue closed by its merge.
fn resumed_on_a_done_row() -> WorkResult {
    let mut done = row("acme/demo", 15);
    done.class = Class::Done;
    let WorkOutcome::Board(mut read) = board(vec![done]) else {
        unreachable!("board() is a Board");
    };
    read.resumed = true;
    result(START, WorkOutcome::Board(read))
}

/// Final review I5: the guard lifted, the same Run resumed starts the cherry-pick the
/// guard held, once: nothing else would (`orphans` needs a live Worker, `follow_ups`
/// sends GitHub's halves). Its next Board commit finds the start in flight.
#[test]
fn a_resumed_board_without_the_guard_starts_a_held_cherry_pick() {
    let (held, inbox) = held_cherry_pick();

    let patch = on_board(&held, &inbox, &resumed_on_a_done_row()).unwrap();

    assert_eq!(cherry_pick_starts(&patch.work), 1, "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::CherryPick);
    assert_eq!(item.next, None);
    assert!(crate::domain::item::has_live_worker(item));
}

/// Under the guard again the resumed Board commit holds it still: no start.
#[test]
fn a_resumed_board_under_the_guard_holds_the_cherry_pick() {
    let (held, inbox) = held_cherry_pick();

    let patch = in_agents_context_guarded(true, |ctx| {
        apply(
            &with_rows(&held, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &resumed_on_a_done_row(),
            ctx,
        )
    })
    .unwrap();

    assert_eq!(cherry_pick_starts(&patch.work), 0, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::CherryPick);
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some("would start gh-15-cherry-pick")
    );
}

/// Final review I5: past the guard a `retry` starts it; it is not read as a PR a later card
/// decides.
#[test]
fn a_retry_without_the_guard_starts_a_held_cherry_pick() {
    let (mut held, inbox) = held_cherry_pick();
    // The first gate as 3B asks one: it names its rows, and this Item came after it.
    for question in held.questions.values_mut() {
        if let Question::Confirm { items, .. } = question {
            *items = Some(vec![item_id("acme-demo-16")]);
        }
    }
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&held, &inbox, &doc_id, &retry);

    assert_eq!(cherry_pick_starts(&patch.work), 1, "{:?}", patch.work);
    assert_eq!(item_of(&patch.state.unwrap()).class, Class::CherryPick);
}

#[test]
fn a_merged_read_twice_follows_up_once() {
    let (state, inbox) = in_review();
    let next = on_board(&state, &inbox, &merged_of(31, &[]))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(on_board(&next, &inbox, &merged_of(31, &[])), None);
}

/// A merged read with a live Worker on the PR stops it: only its clean up (spec §5.6) follows
/// it now.
#[test]
fn a_merged_read_stops_a_live_worker() {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker.as_mut().unwrap().state = WorkerState::Working;

    let patch = on_board(&state, &inbox, &merged_of(31, &[15])).unwrap();

    let (id, then) = stop_of(&patch);
    assert_eq!(id, "fake-acme-demo-15");
    assert!(
        matches!(then, Some(Work::CleanUp { force: false, .. })),
        "{then:?}"
    );
    let next = patch.state.unwrap();
    assert_eq!(
        item_of(&next).worker.as_ref().unwrap().state,
        WorkerState::Failed
    );
}

/// Review Focus 2: the engine died after the follow-up's commit. The resumed Board
/// commit sends the card move whose line never landed, and never one that landed.
#[test]
fn a_move_that_landed_is_not_sent_again_after_a_restart() {
    let (state, inbox) = in_review();
    let merged = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    let board = resumed(
        vec![done_row, row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );

    let lost = on_board(&reloaded(&merged), &inbox, &board).unwrap();
    assert_eq!(moves(&lost), 1, "the lost move: {:?}", lost.work);

    let landed = on_board(
        &merged,
        &inbox,
        &result(
            START,
            WorkOutcome::Moved {
                item: item_id("acme-demo-15"),
                status: "Done".to_owned(),
                outcome: HoldOutcome::Moved,
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let again = on_board(&reloaded(&landed), &inbox, &board).unwrap();
    assert_eq!(moves(&again), 0, "{:?}", again.work);
    assert_eq!(item_of(again.state.as_ref().unwrap()).class, Class::Done);
}

/// Ruling 3B-P3 (Review Focus 2): a move the write guard held holds only under the
/// guard. The same Run resumed under the guard sends nothing; resumed without it, the
/// held move is sent, and its landed line then holds in any mode.
#[test]
fn a_run_resumed_without_the_guard_sends_the_held_move() {
    let (state, inbox) = in_review();
    let merged = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let held_move = result(
        START,
        WorkOutcome::Moved {
            item: item_id("acme-demo-15"),
            status: "Done".to_owned(),
            outcome: HoldOutcome::Guarded,
        },
    );
    let held = in_agents_context_guarded(true, |ctx| {
        apply(
            &with_rows(&merged, agents_rows()),
            &crate::domain::examples::agents_inbox(&inbox),
            &held_move,
            ctx,
        )
    })
    .unwrap()
    .state
    .unwrap();
    assert!(lines_of(&held, "acme-demo-15").contains(&"would move to Done".to_owned()));
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    let board = resumed(
        vec![done_row, row("acme/demo", 16)],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );

    let guarded = in_agents_context_guarded(true, |ctx| {
        apply(
            &with_rows(&reloaded(&held), agents_rows()),
            &inbox,
            &board,
            ctx,
        )
    })
    .unwrap();
    assert_eq!(moves(&guarded), 0, "held: {:?}", guarded.work);

    let lifted = on_board(&reloaded(&held), &inbox, &board).unwrap();
    assert_eq!(moves(&lifted), 1, "sent: {:?}", lifted.work);

    let moved = on_board(
        &held,
        &inbox,
        &result(
            START,
            WorkOutcome::Moved {
                item: item_id("acme-demo-15"),
                status: "Done".to_owned(),
                outcome: HoldOutcome::Moved,
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(lines_of(&moved, "acme-demo-15").contains(&"moved to Done".to_owned()));
    let again = on_board(&reloaded(&moved), &inbox, &board).unwrap();
    assert_eq!(moves(&again), 0, "{:?}", again.work);
}

#[test]
fn a_failed_move_is_noted_once_and_retry_sends_it_again() {
    let (state, inbox) = in_review();
    let merged = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let refused = result(
        START,
        WorkOutcome::Moved {
            item: item_id("acme-demo-15"),
            status: "Done".to_owned(),
            outcome: HoldOutcome::Refused("no access".to_owned()),
        },
    );
    let failed = on_board(&merged, &inbox, &refused).unwrap().state.unwrap();
    assert!(
        lines_of(&failed, "acme-demo-15")
            .contains(&pr_merge::could_not_move_to("Done", "no access"))
    );
    assert_eq!(on_board(&failed, &inbox, &refused), None, "once");

    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let mut docs = inbox.clone();
    docs.insert(doc_id.clone(), retry.clone());
    let taking = in_agents_context(|ctx| {
        take(
            &with_rows(&failed, agents_rows()),
            &crate::domain::examples::agents_inbox(&docs),
            &doc_id,
            &retry,
            ctx,
            BoardCommit::Landed,
        )
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}")
    };
    assert_eq!(moves(&patch), 1, "{:?}", patch.work);
}

#[test]
fn a_pr_that_does_not_close_the_issue_asks_part_of_once() {
    let (state, inbox) = in_review();

    let patch = apply_at(&state, &inbox, &merged_of(31, &[4])).unwrap();

    let qid = QuestionId::new("part-of-acme-demo-15-31").unwrap();
    assert_eq!(patch.asked, vec![qid.clone()]);
    let next = patch.state.unwrap();
    assert!(matches!(
        &next.questions[&qid],
        Question::Choice { question, .. }
            if question == "PR #31 merged, but #15 stays open (Part of). Close #15?"
    ));
    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(apply_at(&next, &inbox, &merged_of(31, &[4])), None, "once");
}

#[test]
fn close_it_closes_the_issue() {
    let (state, inbox) = in_review();
    let next = apply_at(&state, &inbox, &merged_of(31, &[]))
        .unwrap()
        .state
        .unwrap();
    let qid = QuestionId::new("part-of-acme-demo-15-31").unwrap();
    let (doc_id, doc) = answer_to(&next, &qid, "Close it");

    let patch = taken_patch(&next, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(
        matches!(patch.work.as_slice(), [Work::CloseIssue { item, key, comment: None }]
            if item == &item_id("acme-demo-15") && key.number == 15),
        "{:?}",
        patch.work
    );
    let closed = apply_at(
        &next,
        &inbox,
        &result(
            START,
            WorkOutcome::IssueClosed {
                item: item_id("acme-demo-15"),
                number: 15,
                outcome: Ok(WriteOutcome::Sent),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(lines_of(&closed, "acme-demo-15").contains(&pr_merge::closed_issue(15)));

    let (doc_id, doc) = answer_to(&next, &qid, "Leave it open");
    let left = taken_patch(&next, &inbox, &doc_id, &doc);
    assert_eq!(left.work, Vec::<Work>::new());
}

#[test]
fn a_cherry_pick_rating_starts_gh_n_cherry_pick_after_the_merge() {
    let (state, inbox) = picking();

    let patch = on_board(&state, &inbox, &merged_of(31, &[15])).unwrap();

    let (stopped, then) = stop_of(&patch);
    assert_eq!(stopped, "fake-acme-demo-15", "the merged PR's Worker");
    assert!(
        matches!(then, Some(Work::Dispatch { kind: StartKind::CherryPick { merged, branch, .. }, .. })
            if merged == "https://github.com/acme/demo/pull/31" && branch == "release/12"),
        "{then:?}"
    );
    assert_eq!(moves(&patch), 1, "the card moves too");
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::CherryPick);
    assert_eq!(item.cherry_pick_of, Some(31));
    assert_eq!(item.pr, None, "none until its PR: line");
    assert!(
        lines_of(&next, "acme-demo-15").contains(&pr_merge::cherry_pick_line(31, "release/12"))
    );
    assert_eq!(
        on_board(&next, &inbox, &merged_of(31, &[15])),
        None,
        "no second cherry-pick"
    );
}

#[test]
fn the_cherry_pick_worker_is_named_from_cherry_pick_of_and_runs_its_own_cell() {
    let (state, inbox) = picking();
    let next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let item = item_of(&next);

    assert_eq!(
        WorkerName::of_item(item).map(|name| name.to_string()),
        Some("gh-15-cherry-pick".to_owned())
    );
    assert_eq!(item.worker.as_ref().unwrap().role, None);
}

/// Task 6b (spec §8.4, §8.6): the cherry-pick Worker starts on `c2/medium` clamped, on a route
/// of its own (rated `c2/medium`, nothing counted, no grant), whatever the Item's rating and
/// earlier route: an older store's grant of the Item's own Worker never reaches it.
#[test]
fn a_cherry_pick_starts_on_c2_medium_with_a_route_of_its_own() {
    let (mut state, inbox) = picking();
    let bounds = crate::domain::repo_settings::RepoSettings::defaults().bounds();
    let picked = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    picked.rating.as_mut().unwrap().tier = cell("c3/high");
    let mut granted = Route::new(cell("c3/high"), &bounds);
    granted.stored_offer(cell("c4/high"), Trigger::Blocked, "stuck", "");
    granted.stored_grant();
    granted.start_made(&bounds, &at(NOW));
    granted.start_landed();
    assert_eq!(granted.granted(), Some(cell("c3/high")));
    picked.route = Some(granted);

    let next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let item = item_of(&next);

    let route = item.route.as_ref().unwrap();
    assert_eq!(
        (
            route.rated(),
            route.current(),
            route.escalations(),
            route.granted()
        ),
        (cell("c2/medium"), cell("c2/medium"), 0, None)
    );
    assert_eq!(item.tier, Some(cell("c2/medium")));
    assert_eq!(
        crate::domain::worker::tier_of(item, &bounds),
        Some(cell("c2/medium"))
    );
    assert_eq!(
        item.rating.as_ref().unwrap().tier,
        cell("c3/high"),
        "the rating stands"
    );

    // Clamped: under a floor of `c2/high` the cherry-pick starts on the floor.
    let (state, mut inbox) = picking();
    inbox.insert(
        id("1793534400900-settings-f"),
        serde_json::from_value(json!({"kind": "repoSettings", "repo": "acme/demo",
            "workerFloor": "c2/high", "at": NOW, "doneAt": NOW, "note": null}))
        .unwrap(),
    );
    let next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let route = item_of(&next).route.as_ref().unwrap();
    assert_eq!(
        (route.rated(), route.current()),
        (cell("c2/medium"), cell("c2/high"))
    );
    assert_eq!(item_of(&next).tier, Some(cell("c2/high")));
}

/// The cherry-pick Worker's PR, which the engine opens: the Item stays `cherry-pick` on it.
#[test]
fn the_cherry_pick_workers_pr_line_keeps_its_class() {
    let (state, inbox) = picking();
    let mut next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let it = next.items.get_mut(&item_id("acme-demo-15")).unwrap();
    let worker = it.worker.as_mut().unwrap();
    worker.pending = None;
    worker.id = Some("fake-acme-demo-15".to_owned());
    worker.session_id = Some("session-acme-demo-15".to_owned());

    // Its `READY:`, the push and the open onto the cherry-pick branch (P1 Task 10).
    let mut state = next;
    for result in [
        polled(ended_row(), READY_TAIL, None),
        pushed_result(),
        opened_result(38),
    ] {
        state = on_board(&state, &inbox, &result).unwrap().state.unwrap();
    }

    let next = state;
    assert_eq!(item_of(&next).class, Class::CherryPick);
    assert_eq!(item_of(&next).pr.as_ref().map(|pr| pr.number), Some(38));
}

#[test]
fn the_cherry_pick_prs_merge_moves_no_card_and_asks_no_part_of() {
    let (state, inbox) = on_the_cherry_pick_pr();

    let patch = on_board(&state, &inbox, &merged_of(38, &[])).unwrap();

    assert_eq!(moves(&patch), 0, "{:?}", patch.work);
    assert!(patch.asked.is_empty(), "{:?}", patch.asked);
    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. } | Work::Stop { .. })),
        "no second cherry-pick: {:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert!(lines_of(&next, "acme-demo-15").contains(&pr_merge::CHERRY_PICK_MERGED.to_owned()));
}

#[test]
fn the_cherry_pick_pr_asks_before_its_merge_under_ask() {
    let (state, inbox) = on_the_cherry_pick_pr();
    let ready = open_case("ready to merge");
    let read = result(
        START,
        WorkOutcome::PrRead {
            item: item_id("acme-demo-15"),
            number: 38,
            read: Ok(PrRead::Open(Box::new(ready.clone()))),
        },
    );

    let patch = on_board(&state, &inbox, &read).unwrap();

    assert!(
        !patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Merge { .. })),
        "asked first: {:?}",
        patch.work
    );
    let qid = QuestionId::new(pr_merge::ask_prefix(&item_id("acme-demo-15"), &ready.head)).unwrap();
    assert_eq!(patch.asked, vec![qid.clone()]);
    let next = patch.state.unwrap();
    assert!(matches!(
        &next.questions[&qid],
        Question::Confirm { question, .. }
            if question == "Merge the cherry-pick PR #38 onto release/12?"
    ));
    assert_eq!(item_of(&next).class, Class::CherryPick);

    // Yes: the PR read again, which merges at the head the Yes bound.
    let (doc_id, yes) = answer_to(&next, &qid, "Yes");
    let taken = taken_patch(&next, &inbox, &doc_id, &yes);
    assert!(
        matches!(taken.work.as_slice(), [Work::ReadPr { key, .. }] if key.number == 38),
        "{:?}",
        taken.work
    );
    let mut answered = inbox.clone();
    answered.extend(taken.inbox);
    let merging = on_board(&next, &answered, &read).unwrap();
    assert!(
        merging.work.iter().any(|work| matches!(work,
            Work::Merge { order, .. } if order.head == ready.head_oid)),
        "{:?}",
        merging.work
    );

    // No: left to the user, and the Item is done.
    let (doc_id, no) = answer_to(&next, &qid, "No");
    let left = taken_patch(&next, &inbox, &doc_id, &no).state.unwrap();
    assert_eq!(item_of(&left).class, Class::Done);
    assert!(lines_of(&left, "acme-demo-15").contains(&pr_merge::left_to_you(38)));
}

/// 3A-U1's `never`, through the follow's step on the cherry-pick PR: done once G1 and
/// G2 pass, the line "cherry-pick PR #<q> left to you".
#[test]
fn never_is_done_once_the_cherry_pick_pr_is_green() {
    let (state, _) = on_the_cherry_pick_pr();
    let mut next = state.clone();
    let inbox = BTreeMap::new();

    let work = in_agents_context(|ctx| {
        let it = next.items.get_mut(&item_id("acme-demo-15")).unwrap();
        super::super::left_to_you((&state, &inbox), (&item_id("acme-demo-15"), it), 38, ctx)
    });

    // Its Worker ended: nothing to stop; its worktrees are cleaned up (bounded resources,
    // Task 3).
    assert!(
        work.iter().all(|work| matches!(work, Work::CleanUp { .. })),
        "{work:?}"
    );
    assert_eq!(item_of(&next).class, Class::Done);
    assert!(lines_of(&next, "acme-demo-15").contains(&pr_merge::left_to_you(38)));
}

/// A `cherry-pick` Item gone from a `repo` or `list` probe (its issue closed by the
/// merge) stays: its cherry-pick PR decides.
#[test]
fn a_cherry_pick_item_whose_issue_left_the_probe_stays() {
    let (state, inbox) = on_the_cherry_pick_pr();
    let mut next = HudState {
        items: indexmap::IndexMap::new(),
        ..state.clone()
    };
    let gone = BTreeMap::from([(item_id("acme-demo-15"), GoneAs::Done)]);

    let (work, _) = in_agents_context(|ctx| {
        crate::domain::rules::end_gone(&state, &inbox, &mut next, (&gone, &BTreeSet::new()), ctx)
    });

    assert_eq!(work, Vec::<Work>::new());
    assert_eq!(item_of(&next).class, Class::CherryPick);
}

/// A `blocked` cherry-pick (a held start, a `BLOCKED:` turn, a failed Worker: no PR)
/// whose issue the merge closed stays `blocked` with `cherryPickOf`, so `retry` has it.
#[test]
fn a_blocked_cherry_pick_whose_issue_left_the_probe_stays() {
    let (mut state, inbox) = on_the_cherry_pick_pr();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.pr = None;
    let mut next = HudState {
        items: indexmap::IndexMap::new(),
        ..state.clone()
    };
    let gone = BTreeMap::from([(item_id("acme-demo-15"), GoneAs::Done)]);

    in_agents_context(|ctx| {
        crate::domain::rules::end_gone(&state, &inbox, &mut next, (&gone, &BTreeSet::new()), ctx)
    });

    let kept = item_of(&next);
    assert_eq!(kept.class, Class::Blocked);
    assert!(kept.cherry_pick_of.is_some());
}

/// 3A-U1: another's merged PR under `showOnly` is its own line and `done`, the
/// Worker stopped, and nothing else: no card move, no follow-up, no cherry-pick. Since bounded
/// resources Task 3 its worktree is cleaned up after the stop, as at every end.
#[test]
fn show_only_merged_is_done_with_no_follow_up() {
    let (state, _) = in_review();
    let mut it = item_of(&state).clone();
    it.worker.as_mut().unwrap().state = WorkerState::Working;
    it.worker.as_mut().unwrap().id = Some("job-1".to_owned());

    let work = in_agents_context(|ctx| {
        super::super::merged_line_only(
            (&state, &BTreeMap::new()),
            (&item_id("acme-demo-15"), &mut it),
            MERGED_SHOWN,
            ctx,
        )
    });

    assert_eq!(it.class, Class::Done);
    assert_eq!(it.cherry_pick_of, None);
    assert_eq!(
        it.history
            .iter()
            .filter(|(_, l)| *l == MERGED_SHOWN)
            .count(),
        1,
        "{:?}",
        it.history
    );
    assert!(
        !it.history.values().any(|l| l == MERGED),
        "shown only: not this Run's merge"
    );
    assert_eq!(it.worker.as_ref().unwrap().state, WorkerState::Failed);
    assert!(
        matches!(work.as_slice(), [Work::Stop { then: Some(then), .. }]
            if matches!(then.as_ref(), Work::CleanUp { name, .. } if name.as_str() == "gh-15")),
        "{work:?}"
    );
}

/// A cherry-pick PR closed unmerged blocks the Item; `retry` starts the cherry-pick
/// Worker again as itself, never the issue's own Worker on a merged issue.
#[test]
fn retry_on_a_closed_cherry_pick_pr_starts_the_cherry_pick_again() {
    let (state, inbox) = on_the_cherry_pick_pr();
    let closed = on_board(
        &state,
        &inbox,
        &result(
            START,
            WorkOutcome::PrRead {
                item: item_id("acme-demo-15"),
                number: 38,
                read: Ok(PrRead::Closed),
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(item_of(&closed).class, Class::Blocked);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&closed, &inbox, &doc_id, &retry);

    let started = patch.work.iter().find_map(|work| match work {
        Work::Dispatch { kind, .. } => Some(kind.clone()),
        Work::Stop { then, .. } => match then.as_deref() {
            Some(Work::Dispatch { kind, .. }) => Some(kind.clone()),
            _ => None,
        },
        _ => None,
    });
    assert!(
        matches!(&started, Some(StartKind::CherryPick { branch, .. }) if branch == "release/12"),
        "{:?}",
        patch.work
    );
    assert_eq!(item_of(&patch.state.unwrap()).class, Class::CherryPick);
}

/// A No to the cherry-pick `confirm` once its PR is gone (closed, the Item blocked) is
/// taken `superseded`, never left untaken.
#[test]
fn a_no_to_a_gone_cherry_pick_confirm_is_superseded() {
    let (state, inbox) = on_the_cherry_pick_pr();
    let ready = open_case("ready to merge");
    let read = result(
        START,
        WorkOutcome::PrRead {
            item: item_id("acme-demo-15"),
            number: 38,
            read: Ok(PrRead::Open(Box::new(ready.clone()))),
        },
    );
    let mut asked = on_board(&state, &inbox, &read).unwrap().state.unwrap();
    let qid = QuestionId::new(pr_merge::ask_prefix(&item_id("acme-demo-15"), &ready.head)).unwrap();
    asked.items.get_mut(&item_id("acme-demo-15")).unwrap().class = Class::Blocked;
    let (doc_id, no) = answer_to(&asked, &qid, "No");

    let patch = taken_patch(&asked, &inbox, &doc_id, &no);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::answers::SUPERSEDED)
    );
}

// Plan 3A Task 14: umbrellas.

/// `state` with the umbrella acme-demo-23 (`umbrella`, its two children closed).
fn with_umbrella(mut state: HudState) -> HudState {
    let mut umbrella = crate::domain::carry::examples::item("acme/demo", 23, "umbrella");
    umbrella.url = Some("https://github.com/acme/demo/issues/23".to_owned());
    umbrella.next = Some("2/2 children closed".to_owned());
    umbrella.batch = state.workspace.last().map(|batch| batch.id.clone());
    state.items.insert(item_id("acme-demo-23"), umbrella);
    state
}

fn umbrella_row() -> Row {
    let mut umbrella = row("acme/demo", 23);
    umbrella.class = Class::Umbrella;
    umbrella.why = Some("2/2 children closed".to_owned());
    umbrella
}

fn umbrella_reads(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| {
            matches!(work, Work::ReadUmbrella { item, key }
            if item == &item_id("acme-demo-23") && key.number == 23)
        })
        .count()
}

fn child(n: u32, pr: Option<u32>) -> crate::domain::UmbrellaChild {
    crate::domain::UmbrellaChild {
        key: IssueKey {
            repo: RepoName::new("acme/demo").unwrap(),
            number: n,
        },
        open: false,
        pr: pr.map(|p| {
            (
                format!("https://github.com/acme/demo/pull/{p}"),
                Timestamp::new("2026-11-01T15:00:00Z").unwrap(),
            )
        }),
        ready_pr: false,
        blocked: false,
        statuses: Vec::new(),
    }
}

fn umbrella_read(children: Result<Vec<crate::domain::UmbrellaChild>, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::UmbrellaRead {
            item: item_id("acme-demo-23"),
            children,
        },
    )
}

fn umbrella_closed(outcome: Result<WriteOutcome, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::IssueClosed {
            item: item_id("acme-demo-23"),
            number: 23,
            outcome,
        },
    )
}

/// acme-demo-15's PR #31 merged and followed up, beside the umbrella acme-demo-23.
fn merged_beside_an_umbrella() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = in_review();
    let next = apply_at(&with_umbrella(state), &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    (next, inbox)
}

const BODY: &str = "acme/demo#15: https://github.com/acme/demo/pull/31, merged \
                    2026-11-01\nacme/demo#25: closed without a PR";

fn close_of(patch: &Patch) -> Option<&str> {
    patch.work.iter().find_map(|work| match work {
        Work::CloseIssue { item, key, comment }
            if item == &item_id("acme-demo-23") && key.number == 23 =>
        {
            comment.as_deref()
        }
        _ => None,
    })
}

fn close_confirm_of(state: &HudState) -> Vec<(&QuestionId, &Question)> {
    state
        .questions
        .iter()
        .filter(|(_, question)| crate::domain::umbrella::is_close_confirm(question))
        .collect()
}

#[test]
fn a_childs_merge_reads_each_umbrella() {
    let (state, inbox) = in_review();

    let patch = apply_at(&with_umbrella(state), &inbox, &merged_of(31, &[15])).unwrap();

    assert_eq!(umbrella_reads(&patch), 1, "{:?}", patch.work);
}

#[test]
fn an_umbrella_whose_child_this_run_merged_closes_with_one_line_per_child() {
    let (state, inbox) = merged_beside_an_umbrella();

    let patch = apply_at(
        &state,
        &inbox,
        &umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)])),
    )
    .unwrap();

    assert_eq!(close_of(&patch), Some(BODY), "{:?}", patch.work);
    assert_eq!(patch.asked, Vec::<QuestionId>::new());
    let next = patch.state.unwrap_or(state);
    let closed = apply_at(&next, &inbox, &umbrella_closed(Ok(WriteOutcome::Sent)))
        .unwrap()
        .state
        .unwrap();
    let umbrella = &closed.items[&item_id("acme-demo-23")];
    assert_eq!(umbrella.class, Class::Done);
    assert!(lines_of(&closed, "acme-demo-23").contains(&"closed umbrella #23".to_owned()));
    assert_eq!(
        apply_at(
            &closed,
            &inbox,
            &umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)]))
        ),
        None,
        "the closed line is the once-guard"
    );
}

#[test]
fn an_umbrella_closed_by_others_asks_the_confirm() {
    let (state, inbox) = in_review();
    let state = with_umbrella(state);
    let read = umbrella_read(Ok(vec![child(24, Some(34)), child(25, None)]));

    let patch = apply_at(&state, &inbox, &read).unwrap();

    assert!(close_of(&patch).is_none(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let asked = close_confirm_of(&next);
    assert_eq!(patch.asked, vec![asked[0].0.clone()]);
    assert!(matches!(
        asked[0].1,
        Question::Confirm { question, draft: Some(draft), .. }
            if question == "Close umbrella #23?"
                && draft.lines().count() == 2
    ));
    assert_eq!(apply_at(&next, &inbox, &read), None, "asked once per Run");
}

#[test]
fn yes_reads_the_umbrella_and_the_fresh_read_closes_it() {
    let (state, inbox) = in_review();
    let read = umbrella_read(Ok(vec![child(24, Some(34)), child(25, None)]));
    let next = apply_at(&with_umbrella(state), &inbox, &read)
        .unwrap()
        .state
        .unwrap();
    let qid = close_confirm_of(&next)[0].0.clone();
    let (doc_id, yes) = answer_to(&next, &qid, "Yes");

    let patch = taken_patch(&next, &inbox, &doc_id, &yes);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(close_of(&patch), None, "no close on the stale draft");
    assert_eq!(umbrella_reads(&patch), 1, "{:?}", patch.work);

    // The children as of the Yes: a fresh body, and the close.
    let taken = patch.state.clone().unwrap_or(next);
    let mut inbox = inbox;
    inbox.insert(doc_id, yes);
    inbox.extend(patch.inbox.clone());
    let fresh = umbrella_read(Ok(vec![child(24, Some(34)), child(26, None)]));
    let close = apply_at(&taken, &inbox, &fresh).unwrap();
    assert_eq!(
        close_of(&close),
        Some(
            "acme/demo#24: https://github.com/acme/demo/pull/34, merged 2026-11-01\n\
             acme/demo#26: closed without a PR"
        ),
        "{:?}",
        close.work
    );

    // A child reopened between the Ask and the Yes: no close.
    let mut reopened = child(26, None);
    reopened.open = true;
    let open = umbrella_read(Ok(vec![child(24, Some(34)), reopened]));
    assert_eq!(
        apply_at(&taken, &inbox, &open).as_ref().and_then(close_of),
        None
    );
}

#[test]
fn no_answers_once_per_run() {
    let (state, inbox) = in_review();
    let read = umbrella_read(Ok(vec![child(24, Some(34)), child(25, None)]));
    let next = apply_at(&with_umbrella(state), &inbox, &read)
        .unwrap()
        .state
        .unwrap();
    let qid = close_confirm_of(&next)[0].0.clone();
    let (doc_id, no) = answer_to(&next, &qid, "No");

    let patch = taken_patch(&next, &inbox, &doc_id, &no);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(close_of(&patch).is_none(), "{:?}", patch.work);
    let mut docs = inbox.clone();
    docs.extend(patch.inbox.clone());
    let after = patch.state.unwrap_or(next);
    assert_eq!(
        apply_at(&after, &docs, &read),
        None,
        "nothing more this Run"
    );
}

/// A child merged by this Run after the umbrella asked (the board read the children
/// closed before the PR read `MERGED`): the open `confirm` goes and the umbrella
/// closes.
#[test]
fn a_merge_after_the_confirm_closes_and_drops_it() {
    let (state, inbox) = in_review();
    let others = umbrella_read(Ok(vec![child(15, None), child(25, None)]));
    let asked = apply_at(&with_umbrella(state), &inbox, &others)
        .unwrap()
        .state
        .unwrap();
    let merged = apply_at(&asked, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();

    let patch = apply_at(
        &merged,
        &inbox,
        &umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)])),
    )
    .unwrap();

    assert_eq!(close_of(&patch), Some(BODY));
    assert_eq!(close_confirm_of(patch.state.as_ref().unwrap()), Vec::new());
}

#[test]
fn a_failed_close_is_noted_once_and_the_next_read_sends_nothing() {
    let (state, inbox) = merged_beside_an_umbrella();
    let refused = umbrella_closed(Err("no access".to_owned()));

    let failed = apply_at(&state, &inbox, &refused).unwrap().state.unwrap();

    assert!(
        lines_of(&failed, "acme-demo-23")
            .contains(&"could not close umbrella #23: no access".to_owned())
    );
    assert_eq!(
        failed.items[&item_id("acme-demo-23")].class,
        Class::Umbrella
    );
    assert_eq!(apply_at(&failed, &inbox, &refused), None, "once per reason");
    let again = apply_at(
        &failed,
        &inbox,
        &umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)])),
    );
    assert_eq!(again, None, "a refused close waits for a retry");
}

#[test]
fn a_second_close_outcome_of_an_umbrella_adds_nothing() {
    let (state, inbox) = merged_beside_an_umbrella();
    let sent = umbrella_closed(Ok(WriteOutcome::Sent));

    let closed = apply_at(&state, &inbox, &sent).unwrap().state.unwrap();

    assert_eq!(closed.items[&item_id("acme-demo-23")].class, Class::Done);
    assert_eq!(apply_at(&closed, &inbox, &sent), None);
    assert!(
        !lines_of(&closed, "acme-demo-23").contains(&"closed #23".to_owned()),
        "{:?}",
        lines_of(&closed, "acme-demo-23")
    );
}

/// A refused close is a stop: the board change that reads N/N closed sends nothing, and
/// `retry` reads the children again, which closes.
#[test]
fn a_refused_umbrella_close_stops_until_retry() {
    let (state, inbox) = merged_beside_an_umbrella();
    let refused = umbrella_closed(Err("no access".to_owned()));
    let failed = apply_at(&state, &inbox, &refused).unwrap().state.unwrap();
    let umbrella = &failed.items[&item_id("acme-demo-23")];
    assert_eq!(
        umbrella.next.as_deref(),
        Some("could not close umbrella #23: no access")
    );

    let rows = vec![row("acme/demo", 15), row("acme/demo", 16), umbrella_row()];
    let patch = changed(&failed, &inbox, change(rows));
    assert_eq!(umbrella_reads(&patch), 0, "{:?}", patch.work);
    let read = umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)]));
    assert_eq!(apply_at(&failed, &inbox, &read), None, "a read in flight");

    let (doc_id, retry) = command("retry", Some("acme-demo-23"));
    let patch = taken_patch(&failed, &inbox, &doc_id, &retry);
    assert_eq!(umbrella_reads(&patch), 1, "{:?}", patch.work);
    let retried = patch.state.unwrap();
    assert_eq!(
        retried.items[&item_id("acme-demo-23")].next.as_deref(),
        Some("")
    );
    let again = apply_at(&retried, &inbox, &read).unwrap();
    assert_eq!(close_of(&again), Some(BODY));
}

/// More than a page of children cannot be told: one line, no ask, no close.
#[test]
fn an_umbrella_with_more_than_a_page_of_children_asks_and_closes_nothing() {
    let (state, inbox) = merged_beside_an_umbrella();
    let read = umbrella_read(Err(
        crate::domain::umbrella::MORE_THAN_A_PAGE_OF_CHILDREN.to_owned()
    ));

    let patch = apply_at(&state, &inbox, &read).unwrap();

    let next = patch.state.unwrap();
    let lines = lines_of(&next, "acme-demo-23");
    assert_eq!(
        lines.last().map(String::as_str),
        Some("umbrella #23 has more than 50 children: close it by hand")
    );
    assert_eq!(close_confirm_of(&next), Vec::new());
    assert!(patch.work.is_empty() && patch.asked.is_empty());
    let rows = vec![row("acme/demo", 15), row("acme/demo", 16), umbrella_row()];
    assert_eq!(umbrella_reads(&changed(&next, &inbox, change(rows))), 0);
}

/// A failing children read is a stop the same way.
#[test]
fn a_failed_children_read_stops_until_retry() {
    let (state, inbox) = merged_beside_an_umbrella();
    let failed = apply_at(&state, &inbox, &umbrella_read(Err("rate".to_owned())))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        failed.items[&item_id("acme-demo-23")].next.as_deref(),
        Some("could not read umbrella #23: rate")
    );
    let rows = vec![row("acme/demo", 15), row("acme/demo", 16), umbrella_row()];
    let patch = changed(&failed, &inbox, change(rows));
    assert_eq!(umbrella_reads(&patch), 0, "{:?}", patch.work);

    let (doc_id, retry) = command("retry", Some("acme-demo-23"));
    let patch = taken_patch(&failed, &inbox, &doc_id, &retry);
    assert_eq!(umbrella_reads(&patch), 1, "{:?}", patch.work);
}

#[test]
fn a_child_that_changed_reads_its_umbrella() {
    let (state, inbox) = in_review();
    let state = with_umbrella(state);
    let mut child_row = row("acme/demo", 24);
    child_row.class = Class::Done;
    child_row.parent = Some(crate::domain::board::ParentIssue {
        number: 23,
        url: "https://github.com/acme/demo/issues/23".to_owned(),
    });
    let mut seen = change(vec![
        row("acme/demo", 15),
        row("acme/demo", 16),
        umbrella_row(),
        child_row,
    ]);
    seen.changed.insert(item_id("acme-demo-24"));

    let patch = changed(&state, &inbox, seen);

    assert_eq!(umbrella_reads(&patch), 1, "{:?}", patch.work);
}

/// A change whose umbrella row reads every child closed reads its children, though
/// neither it nor a child is among the changed rows (a child closed out of scope);
/// not while its `confirm` is open.
#[test]
fn a_change_whose_umbrella_reads_all_closed_reads_it() {
    let (state, inbox) = in_review();
    let state = with_umbrella(state);
    let rows = || vec![row("acme/demo", 15), row("acme/demo", 16), umbrella_row()];

    let patch = changed(&state, &inbox, change(rows()));
    assert_eq!(umbrella_reads(&patch), 1, "{:?}", patch.work);

    let mut open = umbrella_row();
    open.why = Some("1/2 children closed".to_owned());
    let patch = changed(
        &state,
        &inbox,
        change(vec![row("acme/demo", 15), row("acme/demo", 16), open]),
    );
    assert_eq!(umbrella_reads(&patch), 0, "{:?}", patch.work);

    let read = umbrella_read(Ok(vec![child(24, Some(34)), child(25, None)]));
    let asked = apply_at(&state, &inbox, &read).unwrap().state.unwrap();
    let patch = changed(&asked, &inbox, change(rows()));
    assert_eq!(umbrella_reads(&patch), 0, "asked: {:?}", patch.work);
}

#[test]
fn a_guarded_close_writes_its_would_line_and_keeps_the_class() {
    let (state, inbox) = merged_beside_an_umbrella();
    let guarded = |state: &HudState, result: &WorkResult| {
        crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
            apply(state, &inbox, result, ctx)
        })
    };

    let held = guarded(&state, &umbrella_closed(Ok(WriteOutcome::Guarded)))
        .unwrap()
        .state
        .unwrap();

    assert!(lines_of(&held, "acme-demo-23").contains(&"would close umbrella #23".to_owned()));
    assert_eq!(held.items[&item_id("acme-demo-23")].class, Class::Umbrella);
    assert_eq!(
        guarded(
            &held,
            &umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)]))
        ),
        None,
        "the would line is the once-guard too, under the guard"
    );
}

/// Ruling 3B-P3, I7 (Review Focus 2): the umbrella close the guard held is sent by
/// the same Run resumed without the guard: its children read again, then the close.
#[test]
fn a_run_resumed_without_the_guard_sends_the_held_umbrella_close() {
    let (state, inbox) = merged_beside_an_umbrella();
    let held = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(
            &state,
            &inbox,
            &umbrella_closed(Ok(WriteOutcome::Guarded)),
            ctx,
        )
    })
    .unwrap()
    .state
    .unwrap();
    let board = resumed(
        vec![row("acme/demo", 15), row("acme/demo", 16), umbrella_row()],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );

    let guarded = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        apply(&reloaded(&held), &inbox, &board, ctx)
    })
    .unwrap();
    assert_eq!(umbrella_reads(&guarded), 0, "held: {:?}", guarded.work);

    let lifted = apply_at(&reloaded(&held), &inbox, &board).unwrap();
    assert_eq!(umbrella_reads(&lifted), 1, "{:?}", lifted.work);
    let read = umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)]));
    let close = apply_at(&held, &inbox, &read).unwrap();
    assert!(
        close.work.iter().any(|work| matches!(
            work,
            Work::CloseIssue {
                comment: Some(_),
                ..
            }
        )),
        "{:?}",
        close.work
    );
}

#[test]
fn a_resumed_board_reads_each_umbrella_it_did_not_close() {
    let (state, inbox) = merged_beside_an_umbrella();
    let board = resumed(
        vec![row("acme/demo", 15), row("acme/demo", 16), umbrella_row()],
        &[("acme-demo-15", "h1"), ("acme-demo-16", "h2")],
    );

    let lost = apply_at(&reloaded(&state), &inbox, &board).unwrap();
    assert_eq!(umbrella_reads(&lost), 1, "{:?}", lost.work);

    let closed = apply_at(&state, &inbox, &umbrella_closed(Ok(WriteOutcome::Sent)))
        .unwrap()
        .state
        .unwrap();
    let again = apply_at(&reloaded(&closed), &inbox, &board).unwrap();
    assert_eq!(umbrella_reads(&again), 0, "{:?}", again.work);
}

// Plan 3B Task 7, Ruling 3B-P10: a shown-only merge has its own line.

/// `in_review()`'s PR #31 merged by hand under `otherPRs: showOnly`: the commit's state.
fn merged_under_show_only() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = in_review();
    setting(&mut inbox, "otherPRs", "showOnly");
    let state = flows_set_before_the_start(&state, &inbox);
    let next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    (next, inbox)
}

#[test]
fn a_show_only_merge_writes_merged_shown_only() {
    let (next, _) = merged_under_show_only();

    let lines = lines_of(&next, "acme-demo-15");
    assert_eq!(item_of(&next).class, Class::Done);
    assert!(lines.contains(&MERGED_SHOWN.to_owned()), "{lines:?}");
    assert!(!lines.contains(&MERGED.to_owned()), "{lines:?}");
}

/// Review Focus 1: the line decides, never the setting at the time of the resume.
#[test]
fn a_resumed_run_sends_no_follow_up_for_a_show_only_merge_after_the_setting_changed() {
    let (next, mut inbox) = merged_under_show_only();
    setting(&mut inbox, "otherPRs", "follow");
    let inbox = crate::domain::examples::agents_inbox(&inbox);
    // The Item's copy reads `follow` too (D3): only the line decides.
    let next = flows_set_before_the_start(&with_rows(&next, agents_rows()), &inbox);

    assert_eq!(
        super::super::follow_ups(&next, &inbox, false),
        Vec::<Work>::new()
    );
}

#[test]
fn an_umbrella_counts_no_shown_only_merge_as_the_runs() {
    let (next, _) = merged_under_show_only();
    assert!(crate::domain::umbrella::merged_by_batch(&next).is_empty());

    // The Item's own follow-up does count.
    let (state, inbox) = in_review();
    let followed_up = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        crate::domain::umbrella::merged_by_batch(&followed_up).len(),
        1
    );
}

// Plan 3B Task 7, Ruling 3B-P11: a Run-blocked PR is read, never gated.

/// `in_review()` as the Run blocked it on its open PR #31 (a `BLOCKED:` from Opus).
fn blocked_on_pr_31() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some("tests are red".to_owned());
    it.add_line(&now(), "tests are red".to_owned());
    it.worker.as_mut().unwrap().state = WorkerState::Failed;
    (state, inbox)
}

/// Review Focus 5: a PR merged by hand ends the block with its follow-up.
#[test]
fn a_blocked_items_pr_merged_by_hand_is_followed_up() {
    let (state, inbox) = blocked_on_pr_31();

    let patch = on_board(&state, &inbox, &merged_of(31, &[15])).unwrap();

    assert_eq!(moves(&patch), 1, "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
    assert!(lines_of(&next, "acme-demo-15").contains(&MERGED.to_owned()));
}

/// Read at every poll while the Item stays blocked on it: one line.
#[test]
fn a_blocked_items_pr_closed_by_hand_says_pr_closed() {
    let (state, inbox) = blocked_on_pr_31();
    let closed = case("closed without a merge");

    let next = apply_at(&state, &inbox, &closed).unwrap().state.unwrap();

    assert_eq!(item_of(&next).class, Class::Blocked);
    assert_eq!(item_of(&next).next.as_deref(), Some(PR_CLOSED));
    assert!(lines_of(&next, "acme-demo-15").contains(&PR_CLOSED.to_owned()));
    assert_eq!(
        apply_at(&next, &inbox, &closed),
        None,
        "the same read again"
    );
}

/// Its gates, wait and head are written; no fix for its person's thread, no merge, and
/// a draft's line does not replace why it is blocked.
#[test]
fn an_open_read_of_a_blocked_items_pr_takes_no_step() {
    let (state, inbox) = blocked_on_pr_31();

    for name in ["a person's open thread", "ready to merge", "a draft"] {
        let facts = open_case(name);
        let patch = apply_at(&state, &inbox, &open(facts.clone())).unwrap();

        assert_eq!(patch.work, Vec::<Work>::new(), "{name}");
        assert_eq!(patch.asked, Vec::<QuestionId>::new(), "{name}");
        let next = patch.state.unwrap();
        let item = item_of(&next);
        assert_eq!(item.class, Class::Blocked, "{name}");
        assert_eq!(item.next.as_deref(), Some("tests are red"), "{name}");
        assert_eq!(item.history, item_of(&state).history, "{name}");
        let pr = item.pr.as_ref().unwrap();
        assert_eq!(pr.head.as_deref(), Some(facts.head_oid.as_str()), "{name}");
        assert!(pr.wait.is_some(), "{name}");
    }
}

/// Plan 3B Global Constraints: a changed setting reads a Run-blocked PR too.
#[test]
fn settings_reads_name_a_run_blocked_items_pr() {
    let (state, _) = blocked_on_pr_31();

    let work = super::super::settings_reads(&state, &RepoName::new("acme/demo").unwrap());

    assert!(
        matches!(work.as_slice(), [Work::ReadPr { key, .. }] if key.number == 31),
        "{work:?}"
    );
}

/// Issue #133: before the first Yes a merged read ends an Item the batch blocked itself (it
/// used to keep the block and wait for a Yes that may never come), with its own line.
#[test]
fn a_merged_read_before_the_yes_ends_the_block() {
    let (mut state, mut inbox) = blocked_on_pr_31();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = None;
    inbox.retain(|_, doc| !matches!(doc, InboxDoc::Answer { .. }));

    let next = on_board(&state, &inbox, &merged_of(31, &[15]))
        .and_then(|patch| patch.state)
        .unwrap();

    assert_eq!(item_of(&next).class, Class::Done);
    assert!(lines_of(&next, "acme-demo-15").contains(&"merged on GitHub: done".to_owned()));
}

// Plan 3B Task 7, 3B-U3: an escalation in a fix round stays on its PR.

/// `state` with acme-demo-15's fix round Worker working on its PR, whose head branch a
/// read found as `head_ref`.
fn in_a_fix_round(state: &mut HudState, head_ref: Option<&str>) {
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker.as_mut().unwrap().state = WorkerState::Working;
    it.worker.as_mut().unwrap().id = Some("fake-acme-demo-15".to_owned());
    it.pr.as_mut().unwrap().head_ref = head_ref.map(str::to_owned);
}

/// The Worker's `BLOCKED: tests are red` from a Sonnet Tier, read as it ends
/// ([`super::super::blocked_end`]): the new state and the work.
fn blocked_ended(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> (HudState, Vec<Work>) {
    let mut next = state.clone();
    let work = super::super::blocked_end(
        state,
        inbox,
        &item_id("acme-demo-15"),
        &mut next,
        (crate::domain::routing::Trigger::Blocked, "tests are red"),
        &now(),
        (false, state),
    );
    (next, work.work)
}

/// The start after the Stop of `work`'s one Worker.
fn start_after_the_stop(work: &[Work]) -> &StartKind {
    let [
        Work::Stop {
            then: Some(then), ..
        },
    ] = work
    else {
        panic!("{work:?}")
    };
    let Work::Dispatch { kind, .. } = then.as_ref() else {
        panic!("{then:?}")
    };
    kind
}

#[test]
fn an_escalation_in_a_fix_round_starts_on_the_prs_branch_with_the_fix_text() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));

    let (next, work) = blocked_ended(&state, &inbox);

    assert_eq!(
        start_after_the_stop(&work),
        &StartKind::Branch {
            head: None,
            take_over: false,
            branch: "gh-15".to_owned(),
            // The reason rides in the fenced hand-over note, never in the message (review I4).
            text: "fix: PR #31: an earlier Worker could not finish this fix round. Finish the \
                   fix the branch's commits began, commit, and end with 'FIXED: <short commit \
                   SHA>'."
                .to_owned(),
            doc: None,
            fork: None,
        }
    );
    let item = item_of(&next);
    assert_eq!(item.class, Class::InReview, "it stays on its PR");
    assert_eq!(item.pr.as_ref().unwrap().number, 31);
    // Task 6c (spec §8.6): the PR's one fix escalation, one ESCALATE step of the cell it ran
    // on (rated `c2/high`), waits on the route until its start commits and lands; Task 6d: it
    // is spent then.
    let route = item.route.as_ref().unwrap();
    assert_eq!(
        route
            .pending()
            .map(crate::domain::routing::PendingEscalation::target),
        Some(cell("c3/high"))
    );
    assert_eq!(route.fix_escalated(), None);
    assert_eq!(route.escalations(), 0, "not one of the Item's two");
}

/// A fork's PR: the new Worker's branch names the fork (3A-U4).
#[test]
fn an_escalation_on_a_forks_pr_names_the_fork() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));
    let fork = RepoName::new("reviewer-a/demo").unwrap();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .pr
        .as_mut()
        .unwrap()
        .head_repo = Some(fork.clone());

    let (_, work) = blocked_ended(&state, &inbox);

    assert!(
        matches!(start_after_the_stop(&work), StartKind::Branch { fork: Some(named), .. } if *named == fork),
        "{work:?}"
    );
}

/// Each open read keeps the branch (and a fork's name) the next escalation starts on.
#[test]
fn an_open_read_writes_the_prs_head_branch() {
    let (state, inbox) = in_review();

    let next = apply_at(&state, &inbox, &open(open_case("a fork")))
        .unwrap()
        .state
        .unwrap();

    let facts = open_case("a fork");
    let pr = item_of(&next).pr.as_ref().unwrap();
    assert_eq!(pr.head_ref.as_deref(), Some(facts.head_ref_name.as_str()));
    assert_eq!(pr.head_repo, facts.head_repo);
    let wire = serde_json::to_value(pr).unwrap();
    assert_eq!(wire["headRef"], facts.head_ref_name.as_str());
}

#[test]
fn a_cherry_pick_escalation_with_its_pr_open_keeps_the_cherry_pick_prompt_and_branch() {
    let (mut state, inbox) = on_the_cherry_pick_pr();
    in_a_fix_round(&mut state, Some("gh-15-cherry-pick"));

    let (next, work) = blocked_ended(&state, &inbox);

    assert_eq!(
        start_after_the_stop(&work),
        &StartKind::CherryPick {
            merged: "https://github.com/acme/demo/pull/31".to_owned(),
            branch: "release/12".to_owned(),
            open: Some("gh-15-cherry-pick".to_owned()),
        }
    );
    let item = item_of(&next);
    assert_eq!(item.class, Class::CherryPick);
    assert_eq!(item.pr.as_ref().unwrap().number, 38);
    // Its own route's (rated `c2/medium`) fix escalation on its own PR (spec §8.6), spent on
    // PR #38 when its start lands (Task 6d).
    let route = item.route.as_ref().unwrap();
    assert_eq!(
        route
            .pending()
            .map(crate::domain::routing::PendingEscalation::target),
        Some(cell("c3/high"))
    );
    assert_eq!(route.fix_escalated(), None);
    let mut landed = route.clone();
    landed.start_landed();
    assert_eq!(landed.fix_escalated(), Some(38));
}

/// No branch read yet: nothing starts from the issue beside the open PR. The Item waits
/// for a `retry`, its Worker stopped, its PR read now.
#[test]
fn an_escalation_with_no_branch_read_blocks() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, None);

    let (next, work) = blocked_ended(&state, &inbox);

    let line = "no branch read for PR #31: retry once it is read";
    let item = item_of(&next);
    assert_eq!(item.class, Class::Blocked);
    assert_eq!(item.next.as_deref(), Some(line));
    assert!(lines_of(&next, "acme-demo-15").contains(&line.to_owned()));
    assert_eq!(item.tier, Some(cell("c2/high")), "no escalation yet");
    assert!(
        !work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })),
        "{work:?}"
    );
    assert!(
        work.iter().any(
            |work| matches!(work, Work::Stop { then: None, id, .. } if id == "fake-acme-demo-15")
        ),
        "{work:?}"
    );
    assert!(
        work.iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{work:?}"
    );
}

/// The block's own word holds: once the branch is read, a `retry` escalates on it; its
/// read stays a read with no step until then.
#[test]
fn a_retry_after_no_branch_read_escalates_on_the_branch_read_since() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, None);
    let (blocked, _) = blocked_ended(&state, &inbox);
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    // Not read yet: the same block, the PR read again.
    let unread = taken_patch(&blocked, &inbox, &doc_id, &retry);
    assert!(
        unread
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        unread.work
    );
    assert_eq!(
        item_of(unread.state.as_ref().unwrap()).class,
        Class::Blocked
    );

    let read = apply_at(&blocked, &inbox, &open(open_case("ready to merge")))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(
        item_of(&read).next.as_deref(),
        item_of(&blocked).next.as_deref()
    );

    let patch = taken_patch(&read, &inbox, &doc_id, &retry);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert!(
        matches!(start_after_the_stop(&patch.work), StartKind::Branch { .. }),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::InReview);
    // The PR's one fix escalation, one step of the cell it ran on (Task 6c).
    assert_eq!(item_of(&next).tier, Some(cell("c3/high")));
}

// Plan 3B Task 7, the fix round: a hand merge whose issue closes first.

/// `blocked_on_pr_31()` with a `cherryPick` in its rating.
fn blocked_with_a_cherry_pick() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = blocked_on_pr_31();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.rating.as_mut().unwrap().cherry_pick = "release/12".to_owned();
    (state, inbox)
}

/// A probe's change whose row reads acme-demo-15's issue done.
fn a_done_row() -> WorkResult {
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    done_row.pr = None;
    changed_to(vec![done_row, row("acme/demo", 16)])
}

/// A probe's change that says acme-demo-15's issue left the scope merged.
fn gone_done() -> WorkResult {
    let mut gone = change(vec![row("acme/demo", 16)]);
    gone.gone = BTreeMap::from([(item_id("acme-demo-15"), GoneAs::Done)]);
    result(START, WorkOutcome::Changed(gone))
}

/// The poll sends the `Changed` before the PR's read: the merged read that follows
/// still does the whole follow-up.
fn merged_after(first: &WorkResult) {
    let (state, inbox) = blocked_with_a_cherry_pick();

    let waiting = on_board(&state, &inbox, first).unwrap().state.unwrap();

    let item = item_of(&waiting);
    assert_eq!(item.class, Class::Blocked, "the PR's read decides");
    assert_eq!(item.next.as_deref(), Some("tests are red"));
    assert_eq!(item.pr.as_ref().unwrap().number, 31);
    assert_eq!(item.worker, item_of(&state).worker);
    assert!(lines_of(&waiting, "acme-demo-15").contains(&BOARD_READS_DONE.to_owned()));

    let patch = on_board(&waiting, &inbox, &merged_of(31, &[15])).unwrap();

    assert_eq!(moves(&patch), 1, "{:?}", patch.work);
    let (_, then) = stop_of(&patch);
    assert!(
        matches!(
            then,
            Some(Work::Dispatch {
                kind: StartKind::CherryPick { .. },
                ..
            })
        ),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).class, Class::CherryPick);
    assert!(lines_of(&next, "acme-demo-15").contains(&MERGED.to_owned()));
    assert_eq!(crate::domain::umbrella::merged_by_batch(&next).len(), 1);
}

#[test]
fn a_done_row_then_a_merged_read_follows_up_a_blocked_items_pr() {
    merged_after(&a_done_row());
}

#[test]
fn a_gone_done_then_a_merged_read_follows_up_a_blocked_items_pr() {
    merged_after(&gone_done());
}

/// The line is written once, and the PR read at once: its probe line may never move.
#[test]
fn a_done_row_reads_a_blocked_items_pr_once() {
    let (state, inbox) = blocked_on_pr_31();

    let patch = on_board(&state, &inbox, &a_done_row()).unwrap();

    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{:?}",
        patch.work
    );
    let again = on_board(&patch.state.unwrap(), &inbox, &a_done_row()).unwrap();
    assert!(
        !again
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        again.work
    );
    let next = again.state.unwrap();
    let lines = lines_of(&next, "acme-demo-15");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.as_str() == BOARD_READS_DONE)
            .count(),
        1,
        "{lines:?}"
    );
}

/// A block on a closed PR whose issue then closes by hand ends: the once-guard of a
/// `Closed` read comes after the board's word.
#[test]
fn a_pr_closed_block_ends_when_its_issue_closes_by_hand() {
    let (state, inbox) = blocked_on_pr_31();
    let closed = case("closed without a merge");
    let blocked = apply_at(&state, &inbox, &closed).unwrap().state.unwrap();
    assert_eq!(item_of(&blocked).next.as_deref(), Some(PR_CLOSED));
    let waiting = on_board(&blocked, &inbox, &a_done_row())
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&waiting).class, Class::Blocked);

    let next = apply_at(&waiting, &inbox, &closed).unwrap().state.unwrap();

    assert_eq!(item_of(&next).class, Class::Done);
    assert!(lines_of(&next, "acme-demo-15").contains(&PR_CLOSED_ISSUE_DONE.to_owned()));
}

/// An issue closed by hand with its PR left open ends a Run's block too.
#[test]
fn an_open_read_over_a_done_row_ends_a_block() {
    let (state, inbox) = blocked_on_pr_31();
    let waiting = on_board(&state, &inbox, &a_done_row())
        .unwrap()
        .state
        .unwrap();

    let next = apply_at(&waiting, &inbox, &case("ready to merge"))
        .unwrap()
        .state
        .unwrap();

    assert_eq!(item_of(&next).class, Class::Done);
    assert!(
        lines_of(&next, "acme-demo-15")
            .contains(&"the issue is done; PR #31 stays open".to_owned())
    );
}

/// A blocked cherry-pick's own PR decides: its issue reads done once the first PR
/// merged, so neither a done row nor an old line ends it.
#[test]
fn a_done_row_does_not_end_a_blocked_cherry_pick() {
    let (mut state, inbox) = on_the_cherry_pick_pr();
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some("tests are red".to_owned());
    it.add_line(&now(), "tests are red".to_owned());
    it.add_line(&now(), BOARD_READS_DONE.to_owned());
    let lines = it.history.clone();
    let closed = result(
        START,
        WorkOutcome::PrRead {
            item: item_id("acme-demo-15"),
            number: 38,
            read: Ok(PrRead::Closed),
        },
    );

    let next = apply_at(&state, &inbox, &closed).unwrap().state.unwrap();
    assert_eq!(item_of(&next).next.as_deref(), Some(PR_CLOSED));

    let carried = on_board(&state, &inbox, &a_done_row())
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&carried).class, Class::Blocked);
    assert_eq!(item_of(&carried).history, lines, "no line");
}

/// A Run-blocked Item merged under `showOnly`, not its own, or one a gate left out, merged by
/// hand: the shown line, no follow-up.
#[test]
fn a_blocked_items_pr_merged_under_show_only_or_when_left_out_is_shown_only() {
    type SetUp = fn(&mut BTreeMap<InboxId, InboxDoc>);
    let setups: [(&str, SetUp); 2] = [
        ("showOnly", |inbox| setting(inbox, "otherPRs", "showOnly")),
        ("left out by a gate", left_out_15),
    ];
    for (label, set_up) in setups {
        let (state, mut inbox) = blocked_with_a_cherry_pick();
        set_up(&mut inbox);
        let state = flows_set_before_the_start(&state, &inbox);

        let patch = on_board(&state, &inbox, &merged_of(31, &[15])).unwrap();

        assert_eq!(moves(&patch), 0, "{label}: {:?}", patch.work);
        let next = patch.state.unwrap();
        assert_eq!(item_of(&next).class, Class::Done, "{label}");
        let lines = lines_of(&next, "acme-demo-15");
        assert!(
            lines.contains(&MERGED_SHOWN.to_owned()),
            "{label}: {lines:?}"
        );
        assert!(!lines.contains(&MERGED.to_owned()), "{label}: {lines:?}");
    }
}

// The fix round: `otherPRs` holds for an escalation too.

/// A `BLOCKED:` on another's PR once the user set `showOnly` or `mergeOnly`: no Opus
/// Worker pushes to it; the Item is blocked with the reason.
#[test]
fn an_escalation_on_anothers_pr_under_show_only_or_merge_only_blocks() {
    for other_prs in ["showOnly", "mergeOnly"] {
        let (mut state, mut inbox) = in_review();
        in_a_fix_round(&mut state, Some("gh-15"));
        setting(&mut inbox, "otherPRs", other_prs);
        let state = flows_set_before_the_start(&state, &inbox);

        let (next, work) = blocked_ended(&state, &inbox);

        assert_eq!(work, Vec::<Work>::new(), "{other_prs}");
        let item = item_of(&next);
        assert_eq!(item.class, Class::Blocked, "{other_prs}");
        assert_eq!(item.next.as_deref(), Some("tests are red"), "{other_prs}");
        assert_eq!(item.tier, Some(cell("c2/high")), "{other_prs}");
        assert_eq!(
            item.worker.as_ref().unwrap().state,
            WorkerState::Failed,
            "{other_prs}"
        );
    }
}

/// The Item's own PR under the same setting escalates: the setting names other PRs.
#[test]
fn an_escalation_on_its_own_pr_under_show_only_stays_on_it() {
    let (mut state, mut inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));
    setting(&mut inbox, "otherPRs", "showOnly");
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &now(),
            "PR #31 opened: https://github.com/acme/demo/pull/31".to_owned(),
        );

    let (_, work) = blocked_ended(&state, &inbox);

    assert!(
        matches!(start_after_the_stop(&work), StartKind::Branch { .. }),
        "{work:?}"
    );
}

// The fix round: a closed PR under an On Hold Item.

/// The hold stands: its `next`, its held Worker and no `retry` past it.
#[test]
fn a_closed_read_of_an_on_hold_items_pr_keeps_the_hold() {
    let (mut state, inbox) = in_review();
    let hold = "On Hold until #4 closes";
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.class = Class::Blocked;
    it.next = Some(hold.to_owned());
    it.worker.as_mut().unwrap().held = true;
    let closed = case("closed without a merge");

    let patch = apply_at(&state, &inbox, &closed).unwrap();

    assert_eq!(patch.work, Vec::<Work>::new(), "the held Worker stays");
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.next.as_deref(), Some(hold));
    assert_eq!(item.worker.as_ref().unwrap().state, WorkerState::Done);
    assert!(lines_of(&next, "acme-demo-15").contains(&PR_CLOSED.to_owned()));
    assert_eq!(apply_at(&next, &inbox, &closed), None, "the line once");

    let (doc_id, retry) = command("retry", Some("acme-demo-15"));
    let after = taken_patch(&next, &inbox, &doc_id, &retry);
    assert!(
        !after
            .work
            .iter()
            .any(|work| matches!(work, Work::Dispatch { .. })
                || matches!(work, Work::Stop { then: Some(_), .. })),
        "{:?}",
        after.work
    );
}

// Plan 3B Task 7: a left-out Item is out for `retry` too.

/// A failed start of a rated `todo` Item would start again: left out, it never does.
#[test]
fn a_retry_of_a_left_out_item_is_refused() {
    let (mut state, mut inbox) = running();
    left_out_15(&mut inbox);
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker = None;
    it.class = Class::Todo;
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::start_card::LEFT_OUT)
    );
    assert_eq!(patch.work, Vec::<Work>::new());
    let next = patch.state.unwrap_or(state);
    assert_eq!(item_of(&next).worker, None, "no start");
    assert_eq!(item_of(&next).class, Class::Todo);
}

/// Nor does a retry start an Item a later gate still decides.
#[test]
fn a_retry_of_an_item_a_later_gate_decides_waits() {
    let (mut state, mut inbox) = running();
    setting(&mut inbox, "newItems", "gate");
    for question in state.questions.values_mut() {
        if let Question::Start { rows, .. } = question {
            rows.retain(|row| row.item != item_id("acme-demo-15"));
        }
    }
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker = None;
    it.class = Class::Todo;
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let patch = taken_patch(&state, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::start_card::WAITS_FOR_A_GATE)
    );
    assert_eq!(patch.work, Vec::<Work>::new());
}

/// Ruling 3C-P14: a start held by the repository's open trust `confirm` or reviewer
/// `choice` (`repo_asks::waits_on_repo`).
mod held_by_the_repository {
    use std::path::PathBuf;

    use super::*;
    use crate::domain::commands::{HAS_A_PR, restart_room};
    use crate::domain::dispatch::{Held, REPO_ANSWERED_RETRY};
    use crate::domain::item::has_live_worker;
    use crate::domain::repo_asks::{reviewer_question, trust_question};

    const TRUST: &str = "repo-acme-demo-1";

    fn repo() -> RepoName {
        RepoName::new("acme/demo").unwrap()
    }

    /// `state` with acme/demo's trust `confirm` open.
    fn trust_open(state: &mut HudState) -> Question {
        let trust = trust_question(
            &repo(),
            &crate::domain::HostName::new("local").unwrap(),
            std::path::Path::new("/c/demo"),
            &now(),
        );
        state.questions.insert(qid(TRUST), trust.clone());
        state.workspace.trusted.remove("acme/demo");
        trust
    }

    /// The Yes to `trust` taken, then the trust entry's landing: the state and work
    /// the landing leaves, and the inbox with the Yes.
    fn trust_yes(
        state: &HudState,
        inbox: &BTreeMap<InboxId, InboxDoc>,
        trust: &Question,
    ) -> (HudState, Vec<Work>, BTreeMap<InboxId, InboxDoc>) {
        let mut yes = taken_answer(TRUST, trust, "Yes");
        if let InboxDoc::Answer { done_at, .. } = &mut yes {
            *done_at = None;
        }
        let doc = id("1793534400400-answer-t");
        let taken = taken_patch(state, inbox, &doc, &yes);
        let mut inbox = inbox.clone();
        inbox.extend(taken.inbox);
        let after_yes = taken.state.unwrap_or_else(|| state.clone());
        let landed = apply_at(
            &after_yes,
            &inbox,
            &result(
                START,
                WorkOutcome::Trusted {
                    repo: repo(),
                    place: None,
                    written: Ok(()),
                },
            ),
        )
        .unwrap();
        (landed.state.unwrap(), landed.work, inbox)
    }

    fn reads_of_31(work: &[Work]) -> usize {
        work.iter()
            .filter(|work| {
                matches!(work, Work::ReadPr { item, key }
                    if item == &item_id("acme-demo-15") && key.number == 31)
            })
            .count()
    }

    #[test]
    fn an_open_trust_confirm_leaves_a_restart_no_room() {
        let (mut state, inbox) = in_review_without_a_session();
        trust_open(&mut state);

        assert_eq!(
            restart_room(
                &state,
                &inbox,
                &item_id("acme-demo-15"),
                false,
                &crate::domain::dispatch::Places::NONE
            ),
            Some(Held::Untrusted)
        );
    }

    #[test]
    fn an_open_reviewer_choice_leaves_a_restart_no_room() {
        let (mut state, inbox) = in_review_without_a_session();
        state.questions.insert(
            qid("repo-acme-demo-2"),
            reviewer_question(&repo(), vec!["reviewer-a".to_owned()], &now()),
        );

        assert_eq!(
            restart_room(
                &state,
                &inbox,
                &item_id("acme-demo-15"),
                false,
                &crate::domain::dispatch::Places::NONE
            ),
            Some(Held::Untrusted)
        );
    }

    /// The order of `restart_room`: the guard and the Board commit's hold come first.
    #[test]
    fn the_guard_and_the_board_come_before_the_trust_hold() {
        let (mut state, inbox) = in_review_without_a_session();
        trust_open(&mut state);
        assert!(matches!(
            restart_room(
                &state,
                &inbox,
                &item_id("acme-demo-15"),
                true,
                &crate::domain::dispatch::Places::NONE
            ),
            Some(Held::Guarded { .. })
        ));
        state.workspace.last_mut().unwrap().board_awaited = true;
        assert_eq!(
            restart_room(
                &state,
                &inbox,
                &item_id("acme-demo-15"),
                false,
                &crate::domain::dispatch::Places::NONE
            ),
            Some(Held::Board)
        );
    }

    #[test]
    fn another_repositorys_confirm_holds_no_restart() {
        let (mut state, inbox) = in_review_without_a_session();
        state.questions.insert(
            qid("repo-acme-api-1"),
            trust_question(
                &RepoName::new("acme/api").unwrap(),
                &crate::domain::HostName::new("local").unwrap(),
                std::path::Path::new("/c/api"),
                &now(),
            ),
        );

        assert_eq!(
            restart_room(
                &state,
                &inbox,
                &item_id("acme-demo-15"),
                false,
                &crate::domain::dispatch::Places::NONE
            ),
            None
        );
    }

    /// No "fix sent" line and no start under the open `confirm`: the read after the
    /// Yes fires the fix once, and starts one Worker on the branch.
    #[test]
    fn a_fix_held_by_the_trust_confirm_fires_once_after_the_yes() {
        let (mut state, inbox) = in_review_without_a_session();
        let trust = trust_open(&mut state);
        let facts = open_case("red and pending checks");

        let held = apply_at(&state, &inbox, &open(facts.clone())).unwrap();

        assert_eq!(held.work, Vec::<Work>::new());
        let held = held.state.unwrap();
        assert_eq!(item_of(&held).next.as_deref(), Some(WAITS_FOR_ANSWER));
        assert_eq!(fix_lines(&held), Vec::<String>::new());
        assert_eq!(item_of(&held).worker, None);

        let (landed, work, inbox) = trust_yes(&held, &inbox, &trust);

        assert_eq!(reads_of_31(&work), 1, "the landing reads the PR: {work:?}");
        assert_eq!(fix_lines(&landed), Vec::<String>::new());

        let fired = apply_at(&landed, &inbox, &open(facts.clone())).unwrap();

        assert!(branch_start(&fired.work).is_some(), "{:?}", fired.work);
        let fired_state = fired.state.unwrap();
        assert_eq!(fix_lines(&fired_state).len(), 1);
        assert_eq!(item_of(&fired_state).next.as_deref(), Some(""));

        // The same read again, the Worker in flight: no second fix, no second start.
        let again = apply_at(&fired_state, &inbox, &open(facts));
        let again_work = again.as_ref().map(|patch| patch.work.clone());
        assert!(
            again_work
                .as_deref()
                .is_none_or(|work| branch_start(work).is_none()),
            "{again_work:?}"
        );
        let after = again.and_then(|patch| patch.state).unwrap_or(fired_state);
        assert_eq!(fix_lines(&after).len(), 1);
    }

    /// A `--bg` refused with no `confirm` open (a repository with no `todo` row is
    /// asked no trust before its first start): no fix reached a Worker, so the "fix
    /// sent" line does not stand, and the read after the Yes fires it once.
    #[test]
    fn a_fix_whose_start_was_refused_fires_once_after_the_yes() {
        let (state, inbox) = in_review_without_a_session();
        let facts = open_case("red and pending checks");
        let sent = apply_at(&state, &inbox, &open(facts.clone())).unwrap();
        assert!(branch_start(&sent.work).is_some(), "{:?}", sent.work);
        let sent = sent.state.unwrap();
        assert_eq!(fix_lines(&sent).len(), 1);

        let refused = apply_at(
            &sent,
            &inbox,
            &result(
                START,
                WorkOutcome::Worker {
                    item: item_id("acme-demo-15"),
                    event: WorkerEvent::Untrusted {
                        repo: repo(),
                        host: crate::domain::HostName::new("local").unwrap(),
                        clone: PathBuf::from("/c/demo"),
                    },
                },
            ),
        )
        .unwrap();
        let qid = refused.asked[0].clone();
        let refused = refused.state.unwrap();
        assert_eq!(item_of(&refused).worker, None);
        assert_eq!(fix_lines(&refused), Vec::<String>::new());
        let trust = refused.questions[&qid].clone();

        let mut yes = taken_answer(qid.as_str(), &trust, "Yes");
        if let InboxDoc::Answer { done_at, .. } = &mut yes {
            *done_at = None;
        }
        let doc = id("1793534400400-answer-t");
        let taken = taken_patch(&refused, &inbox, &doc, &yes);
        let mut inbox = inbox.clone();
        inbox.extend(taken.inbox);
        let landed = apply_at(
            &taken.state.unwrap_or(refused),
            &inbox,
            &result(
                START,
                WorkOutcome::Trusted {
                    repo: repo(),
                    place: None,
                    written: Ok(()),
                },
            ),
        )
        .unwrap();
        assert_eq!(reads_of_31(&landed.work), 1, "{:?}", landed.work);

        let fired = apply_at(&landed.state.unwrap(), &inbox, &open(facts)).unwrap();

        assert!(branch_start(&fired.work).is_some(), "{:?}", fired.work);
        assert_eq!(fix_lines(&fired.state.unwrap()).len(), 1);
    }

    /// An escalation in a fix round refused the same way keeps the "fix sent" line of
    /// the fix an earlier Worker did get: only the start's own line goes.
    #[test]
    fn a_refused_escalation_keeps_the_fix_an_earlier_worker_got() {
        let (mut state, inbox) = in_review();
        in_a_fix_round(&mut state, Some("gh-15"));
        let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
        it.add_line(&now(), "fix sent: conflict @ 000000000001".to_owned());
        let (escalated, _) = blocked_ended(&state, &inbox);
        assert_eq!(fix_lines(&escalated).len(), 1);

        let refused = apply_at(
            &escalated,
            &inbox,
            &result(
                START,
                WorkOutcome::Worker {
                    item: item_id("acme-demo-15"),
                    event: WorkerEvent::Untrusted {
                        repo: repo(),
                        host: crate::domain::HostName::new("local").unwrap(),
                        clone: PathBuf::from("/c/demo"),
                    },
                },
            ),
        )
        .unwrap()
        .state
        .unwrap();

        assert_eq!(fix_lines(&refused).len(), 1);
    }

    /// Task 6d: a round past its limit refused the same way takes back its own "fix sent"
    /// line (its start is that fix's, not an earlier Worker's), so it counts no round no
    /// Worker made.
    #[test]
    fn a_refused_third_rounds_start_takes_back_its_own_fix_line() {
        let (state, inbox) = after_two_rounds([
            "fix sent: checks build @ 0a0a0a0a0a0a",
            "fix sent: checks build @ 0b0b0b0b0b0b",
        ]);
        let escalated = apply_at(&state, &inbox, &open(open_case("red and pending checks")))
            .unwrap()
            .state
            .unwrap();
        assert_eq!(fix_lines(&escalated).len(), 3);

        let refused = apply_at(
            &escalated,
            &inbox,
            &result(
                START,
                WorkOutcome::Worker {
                    item: item_id("acme-demo-15"),
                    event: WorkerEvent::Untrusted {
                        repo: repo(),
                        host: crate::domain::HostName::new("local").unwrap(),
                        clone: PathBuf::from("/c/demo"),
                    },
                },
            ),
        )
        .unwrap()
        .state
        .unwrap();

        assert_eq!(fix_lines(&refused).len(), 2);
    }

    /// The read after the Yes that finds nothing to fix leaves no stale "waits for
    /// your answer": the landing clears the hold's line as `held_fixes_again` does.
    #[test]
    fn the_landing_clears_the_holds_line() {
        let (mut state, inbox) = in_review_without_a_session();
        let trust = trust_open(&mut state);
        let held = apply_at(&state, &inbox, &open(open_case("red and pending checks")))
            .unwrap()
            .state
            .unwrap();

        let (landed, _, _) = trust_yes(&held, &inbox, &trust);

        assert_eq!(item_of(&landed).next.as_deref(), Some(""));
    }

    /// A live Worker that asks a Question of its own keeps its "waits for your answer".
    #[test]
    fn the_landing_keeps_the_line_of_a_live_workers_question() {
        let (mut state, inbox) = in_review();
        let trust = trust_open(&mut state);
        let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
        it.worker.as_mut().unwrap().state = WorkerState::Blocked;
        it.next = Some(WAITS_FOR_ANSWER.to_owned());

        let (landed, work, _) = trust_yes(&state, &inbox, &trust);

        assert_eq!(item_of(&landed).next.as_deref(), Some(WAITS_FOR_ANSWER));
        assert_eq!(reads_of_31(&work), 1, "still read: {work:?}");
    }

    /// The reviewer `choice` holds a start too (`waits_on_repo`), so its answer reads
    /// the PR as the trust landing does.
    #[test]
    fn a_reviewer_answer_reads_a_fix_it_held() {
        let (mut state, inbox) = in_review_without_a_session();
        let choice = reviewer_question(&repo(), vec!["reviewer-a".to_owned()], &now());
        state
            .questions
            .insert(qid("repo-acme-demo-2"), choice.clone());
        let facts = open_case("red and pending checks");
        let held = apply_at(&state, &inbox, &open(facts.clone()))
            .unwrap()
            .state
            .unwrap();
        assert_eq!(item_of(&held).next.as_deref(), Some(WAITS_FOR_ANSWER));
        let mut answer = taken_answer("repo-acme-demo-2", &choice, "reviewer-a");
        if let InboxDoc::Answer { done_at, .. } = &mut answer {
            *done_at = None;
        }
        let doc = id("1793534400401-answer-r");

        let taken = taken_patch(&held, &inbox, &doc, &answer);

        assert_eq!(reads_of_31(&taken.work), 1, "{:?}", taken.work);
        let mut inbox = inbox.clone();
        inbox.extend(taken.inbox);
        let fired = apply_at(&taken.state.unwrap_or(held), &inbox, &open(facts)).unwrap();
        assert!(branch_start(&fired.work).is_some(), "{:?}", fired.work);
    }

    /// A resume checks no trust (a `--bg --resume` refuses nothing): a fix to a Worker
    /// with a session goes on under the open `confirm`.
    #[test]
    fn a_fix_to_a_worker_with_a_session_is_not_held() {
        let (mut state, inbox) = in_review();
        trust_open(&mut state);
        let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
        it.worker.as_mut().unwrap().session_id = Some("session-15".to_owned());

        let patch = apply_at(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

        assert!(resumed_text(&patch.work).is_some(), "{:?}", patch.work);
        assert_eq!(fix_lines(&patch.state.unwrap()).len(), 1);
    }

    /// A message's branch start: taken with the held line, as under no room; no Worker.
    #[test]
    fn a_messages_branch_start_holds() {
        let (mut state, inbox) = in_review_without_a_session();
        trust_open(&mut state);
        let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
        it.rating.as_mut().unwrap().resume_branch = "fix/audit-15".to_owned();
        let message: InboxDoc = serde_json::from_value(json!({
            "kind": "message", "item": "acme-demo-15", "text": "Go on.",
            "attachments": [], "at": NOW, "doneAt": null, "note": null
        }))
        .unwrap();
        let doc = id("1793534400402-message-m");

        let patch = taken_patch(&state, &inbox, &doc, &message);

        assert_eq!(note_of_any(&patch.inbox[&doc]), Some(WAITS_FOR_ANSWER));
        assert_eq!(patch.work, Vec::<Work>::new());
        let after = patch.state.unwrap_or(state);
        assert_eq!(item_of(&after).worker, None);
    }

    /// A cherry-pick's start after the merge: `blocked` with the held line, and no
    /// Worker; once the Yes landed the line says what starts it, and a `retry` does.
    #[test]
    fn a_cherry_pick_start_holds_and_a_retry_starts_it_after_the_yes() {
        let (mut state, inbox) = picking();
        let trust = trust_open(&mut state);

        let patch = on_board(&state, &inbox, &merged_of(31, &[15])).unwrap();

        assert!(
            !patch
                .work
                .iter()
                .any(|work| matches!(work, Work::Dispatch { .. })),
            "{:?}",
            patch.work
        );
        let held = patch.state.unwrap();
        assert_eq!(item_of(&held).class, Class::Blocked);
        assert_eq!(item_of(&held).next.as_deref(), Some(WAITS_FOR_ANSWER));
        assert!(item_of(&held).cherry_pick_of.is_some());

        let (landed, _, inbox) = trust_yes(&held, &inbox, &trust);

        assert_eq!(item_of(&landed).next.as_deref(), Some(REPO_ANSWERED_RETRY));
        let (doc, retry) = command("retry", Some("acme-demo-15"));
        let started = taken_patch(&landed, &inbox, &doc, &retry);

        assert_eq!(note_of_any(&started.inbox[&doc]), None);
        assert_eq!(item_of(&started.state.unwrap()).class, Class::CherryPick);
    }

    /// An escalation in a fix round held by the `confirm` is `blocked` on its PR with no
    /// start. Under the `confirm` a `retry` starts nothing; once the Yes landed its
    /// line is one a `retry` escalates from, so "the Item has a PR" does not end it.
    #[test]
    fn a_fix_rounds_escalation_held_by_the_confirm_retries_after_the_yes() {
        let (mut state, inbox) = in_review();
        in_a_fix_round(&mut state, Some("gh-15"));
        let trust = trust_open(&mut state);

        let (blocked, work) = blocked_ended(&state, &inbox);

        assert!(
            !work
                .iter()
                .any(|work| matches!(work, Work::Stop { then: Some(_), .. })),
            "{work:?}"
        );
        assert_eq!(item_of(&blocked).class, Class::Blocked);
        assert_eq!(item_of(&blocked).next.as_deref(), Some(WAITS_FOR_ANSWER));
        let (doc, retry) = command("retry", Some("acme-demo-15"));

        let held = taken_patch(&blocked, &inbox, &doc, &retry);
        assert_eq!(note_of_any(&held.inbox[&doc]), Some(HAS_A_PR));
        assert_eq!(held.work, Vec::<Work>::new());

        let (landed, _, inbox) = trust_yes(&blocked, &inbox, &trust);
        assert_eq!(item_of(&landed).next.as_deref(), Some(REPO_ANSWERED_RETRY));
        let started = taken_patch(&landed, &inbox, &doc, &retry);

        assert_eq!(note_of_any(&started.inbox[&doc]), None);
        let started = started.state.unwrap();
        assert_eq!(item_of(&started).class, Class::InReview);
        assert!(has_live_worker(item_of(&started)));
    }

    /// A Question of its own writes the same line on a `blocked` Item with a PR: the
    /// landing leaves it, since that answer still waits.
    #[test]
    fn the_landing_keeps_a_blocked_items_own_wait() {
        let (mut state, inbox) = in_review();
        let trust = trust_open(&mut state);
        let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
        it.class = Class::Blocked;
        it.next = Some(WAITS_FOR_ANSWER.to_owned());
        it.worker.as_mut().unwrap().state = WorkerState::Failed;
        let asked = crate::domain::hold::continue_question(&item_id("acme-demo-15"), "15", &now());
        state.questions.insert(qid("acme-demo-15-9"), asked);

        let (landed, _, _) = trust_yes(&state, &inbox, &trust);

        assert_eq!(item_of(&landed).next.as_deref(), Some(WAITS_FOR_ANSWER));
    }
}

// Task 6d (spec §8.6): the fix rounds' cells.

/// `in_review()` whose Item was rated `c3/high` and whose Worker's session ran on it, its try
/// clock started an hour before [`now`].
fn in_review_rated_c3_high() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = in_review();
    let bounds = crate::domain::repo_settings::bounds_of(&inbox, "acme/demo");
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.rating.as_mut().unwrap().tier = cell("c3/high");
    let mut route = Route::new(cell("c3/high"), &bounds);
    route.start_made(&bounds, &at("2026-11-01T11:00:00Z"));
    route.start_landed();
    it.tier = Some(route.current());
    it.route = Some(route);
    (state, inbox)
}

#[test]
fn a_fix_round_starts_on_the_lower_of_rated_and_c2_high() {
    let (mut state, inbox) = in_review_rated_c3_high();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = None;

    let patch = apply_at(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

    assert!(branch_start(&patch.work).is_some(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let it = item_of(&next);
    assert_eq!(
        (it.tier, it.route.as_ref().unwrap().current()),
        (Some(cell("c2/high")), cell("c2/high"))
    );
}

/// A fix sent by resume runs on the cell its session ran on, within a ceiling lowered since
/// (issue #108: no session runs above the ceiling, a resumed one neither).
#[test]
fn a_resumed_fix_runs_within_a_lowered_ceiling() {
    let (state, mut inbox) = in_review_rated_c3_high();
    let lowered: InboxDoc = serde_json::from_value(json!({"kind": "repoSettings",
        "repo": "acme/demo", "workerFloor": "c1/medium", "workerCeiling": "c2/high",
        "at": "2026-11-01T12:30:00.000Z", "doneAt": "2026-11-01T12:30:00.000Z", "note": null}))
    .unwrap();
    inbox.insert(id("1793534400905-settings-l"), lowered);
    let moved = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled))
        .and_then(|patch| patch.state)
        .unwrap_or(state);
    // The final wave's T5: while the ended Worker is the Item's, the Item shows the cell its
    // session ran on; the route's next start is the lowered one.
    assert_eq!(
        (
            item_of(&moved).tier,
            item_of(&moved).route.as_ref().unwrap().current()
        ),
        (Some(cell("c3/high")), cell("c2/high")),
        "the session's, and the next start's"
    );

    let patch = apply_at(&moved, &inbox, &open(open_case("a person's open thread"))).unwrap();

    assert!(resumed_text(&patch.work).is_some(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        item_of(&next).tier,
        Some(cell("c2/high")),
        "the live Worker's, within the ceiling"
    );
    assert_eq!(
        crate::domain::worker::resumed_tier_of(
            item_of(&next),
            &crate::domain::repo_settings::bounds_of(&inbox, "acme/demo")
        ),
        Some(cell("c2/high"))
    );
}

/// The try clock starts again at a fix sent by resume (spec §8.9): from zero, stopped until
/// the resume lands (issue #136: a resume waiting to land does not count).
#[test]
fn a_fix_resume_restarts_the_try_clock() {
    let (state, inbox) = in_review_rated_c3_high();

    let patch = apply_at(&state, &inbox, &open(open_case("a person's open thread"))).unwrap();

    assert!(resumed_text(&patch.work).is_some(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        serde_json::to_value(item_of(&next).route.as_ref().unwrap().try_clock()).unwrap(),
        json!({"workingMs": 0, "since": null})
    );
}

/// The PR whose one fix escalation acme-demo-15's route spent.
fn fix_escalated(state: &HudState) -> Option<u64> {
    item_of(state).route.as_ref().unwrap().fix_escalated()
}

/// Task 6d (spec §8.6): a fix round Worker's FAIL takes its PR's one fix escalation, a new
/// session on the PR's branch one ESCALATE step up (`c2/high` → `c3/high`), spent when that
/// start lands; the escalated session's FAIL then blocks.
#[test]
fn a_fix_workers_blocked_takes_the_prs_one_escalation_then_blocks() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));
    let text = "The fix did not hold.\nBLOCKED: tests are red";

    let (fail, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));

    assert!(branch_start(&fail.work).is_some(), "{:?}", fail.work);
    let escalated = fail.state.unwrap();
    assert_eq!(item_of(&escalated).tier, Some(cell("c3/high")));
    assert_eq!(
        fix_escalated(&escalated),
        None,
        "spent when its start lands"
    );
    let ran = apply_at(&escalated, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(fix_escalated(&ran), Some(31));
    let again = apply_at(&ran, &inbox, &polled(ended_row(), text, None)).unwrap();
    assert!(
        again.work.iter().all(|work| !matches!(
            work,
            Work::Stop { then: Some(_), .. } | Work::Dispatch { .. }
        )),
        "{:?}",
        again.work
    );
    let blocked = again.state.unwrap();
    assert_eq!(
        (item_of(&blocked).class, item_of(&blocked).next.as_deref()),
        (Class::Blocked, Some("tests are red"))
    );
}

/// Task 6d: a fix escalation whose start failed keeps the PR's one escalation and its pending
/// start: nothing ran on it. Review I3: the Item stays on its PR (Bug A) with a session-less
/// `failed` Worker, so a `retry` starts that escalation again on the PR's branch, once, with
/// its hand-over note; the PR's escalation is spent only when that start lands.
#[test]
fn a_retry_starts_a_fix_escalation_whose_start_failed() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));
    let text = "The fix did not hold.\nBLOCKED: tests are red";
    let (fail, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let failed_start = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "the host went away".to_owned(),
        },
    );
    let failed = apply_at(&fail.state.unwrap(), &inbox, &failed_start)
        .unwrap()
        .state
        .unwrap();
    assert_eq!(fix_escalated(&failed), None);
    assert!(item_of(&failed).route.as_ref().unwrap().pending().is_some());
    let (doc_id, retry) = command("retry", Some("acme-demo-15"));

    let retried = taken_patch(&failed, &inbox, &doc_id, &retry);

    let Some(StartKind::Branch { text, .. }) = branch_start(&retried.work) else {
        panic!("{:?}", retried.work)
    };
    assert!(text.contains("could not finish this fix round."), "{text}");
    let next = retried.state.unwrap();
    assert_eq!(item_of(&next).tier, Some(cell("c3/high")));
    assert!(
        crate::domain::worker::handover_of(item_of(&next)).is_some(),
        "its note"
    );
    assert_eq!(fix_escalated(&next), None);
    let (again_id, again) = command("retry", Some("acme-demo-15"));
    let once = taken_patch(&next, &inbox, &again_id, &again);
    assert!(branch_start(&once.work).is_none(), "once: {:?}", once.work);
}

/// Task 6d's re-review: a fix escalation whose start failed waits for a `retry` only while
/// the Item follows its PR or is blocked; once its PR merged (`done`) or the user skipped it,
/// a `retry` starts no paid Worker on it.
#[test]
fn a_retry_of_a_done_item_with_a_failed_fix_escalation_starts_nothing() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));
    let text = "The fix did not hold.\nBLOCKED: tests are red";
    let (fail, inbox) = through_the_no(&state, &inbox, &polled(ended_row(), text, None));
    let failed_start = worker_result(
        "acme-demo-15",
        WorkerEvent::StartFailed {
            reason: "the host went away".to_owned(),
        },
    );
    for class in [Class::Done, Class::Skipped] {
        let mut failed = apply_at(&fail.state.clone().unwrap(), &inbox, &failed_start)
            .unwrap()
            .state
            .unwrap();
        failed
            .items
            .get_mut(&item_id("acme-demo-15"))
            .unwrap()
            .class = class;
        let (doc_id, retry) = command("retry", Some("acme-demo-15"));

        let retried = taken_patch(&failed, &inbox, &doc_id, &retry);

        assert!(
            branch_start(&retried.work).is_none(),
            "{class:?}: {:?}",
            retried.work
        );
    }
}

/// Review I4 of Task 6e (spec §8.7): a fix round's new session the window holds (the week at 85
/// percent asks every start, D16) is taken back; a board change in between gives the row's
/// Class back; the card's Yes then starts it once on its branch, with its fix line kept.
#[test]
fn a_window_held_fix_round_survives_a_board_change_and_starts_once_on_the_yes() {
    use crate::domain::dispatch::WindowFacts;
    use crate::domain::rules::in_context_windowed;
    let (mut state, inbox) = in_review_rated_c3_high();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker = None;
    let state = with_reading(state, Some(10), Some(85), NOW);
    let facts = WindowFacts::default();
    let windowed = |state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, result: &WorkResult| {
        in_context_windowed(&now(), false, &facts, |ctx| {
            apply(state, inbox, result, ctx)
        })
    };

    let held = windowed(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

    assert!(branch_start(&held.work).is_none(), "{:?}", held.work);
    assert_eq!(
        held.asked
            .iter()
            .map(QuestionId::as_str)
            .collect::<Vec<_>>(),
        ["usage-acme-demo-15-1"]
    );
    let held = held.state.unwrap();
    let fix_lines = |state: &HudState| {
        item_of(state)
            .history
            .values()
            .filter(|line| line.starts_with("fix sent"))
            .count()
    };
    assert_eq!(fix_lines(&held), 1);
    // A board change before the Yes.
    let changed = windowed(&held, &inbox, &the_row_changed())
        .unwrap()
        .state
        .unwrap();
    assert!(
        matches!(
            item_of(&changed).worker.as_ref().unwrap().pending,
            Some(crate::domain::item::PendingWork::Restart {
                start: StartKind::Branch { .. },
                ..
            })
        ),
        "the branch start still waits: {:?}",
        item_of(&changed).worker
    );
    let qid = QuestionId::new("usage-acme-demo-15-1").unwrap();
    let (yes_id, yes) = answer_to(&changed, &qid, "Yes");

    let started = taken_windowed(&changed, &inbox, &yes_id, &yes, &facts);

    let starts: Vec<&StartKind> = started
        .work
        .iter()
        .filter_map(|work| match work {
            Work::Dispatch { kind, .. } => Some(kind),
            Work::Stop {
                then: Some(then), ..
            } => match then.as_ref() {
                Work::Dispatch { kind, .. } => Some(kind),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(
        matches!(starts.as_slice(), [StartKind::Branch { .. }]),
        "one start on the branch: {:?}",
        started.work
    );
    let next = started.state.unwrap();
    assert_eq!(fix_lines(&next), 1, "the fix line kept, once");
    assert_eq!(item_of(&next).class, Class::InReview);
}

/// The QA plan of Item 15 (`acme-demo-15-qa-1`) put on `state`: its id and when it was asked.
fn qa_plan_of_15(state: &mut HudState) -> (QuestionId, Timestamp) {
    let mut plan: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-qa.json"
    ))
    .unwrap();
    plan["item"] = json!("acme-demo-15");
    let plan: Question = serde_json::from_value(plan).unwrap();
    let qid = QuestionId::new("acme-demo-15-qa-1").unwrap();
    let asked_at = plan.asked_at().clone();
    state.questions.insert(qid.clone(), plan);
    (qid, asked_at)
}

/// A relayed answer `answer` to the QA plan `qid` asked at `asked_at`.
fn qa_answer(qid: &QuestionId, asked_at: &Timestamp, answer: &str) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(), "questionAskedAt": asked_at,
        "answer": answer, "attachments": [], "at": NOW, "doneAt": NOW, "note": "sent to gh-15"
    }))
    .unwrap()
}

/// Final review 1: QA that ends while a MERGE? card is open changes the card's QA row in place
/// on the next read: the same id, no new notify, no new ask.
#[test]
fn qa_that_ends_while_merge_is_open_updates_the_cards_qa_row_in_place() {
    for (answer, state_after) in [
        ("QA1 PASS", QaState::Passed),
        ("QA1 FAIL: the button does nothing", QaState::Failed),
    ] {
        let (mut state, mut inbox) = in_review();
        let (qid, asked_at) = qa_plan_of_15(&mut state);
        let ready = ready_with_its_size();
        let first = apply_at(&state, &inbox, &open(ready.clone())).unwrap();
        let card_id = first.asked[0].clone();
        let asked = first.state.unwrap();
        assert!(
            matches!(&asked.questions[&card_id], Question::Choice { merge: Some(facts), .. } if facts.qa == Some(QaFacts { state: QaState::Open, round: 1 })),
            "{:?}",
            asked.questions[&card_id]
        );
        inbox.insert(
            id("1793534400301-answer-q"),
            qa_answer(&qid, &asked_at, answer),
        );

        let read = apply_at(&asked, &inbox, &open(ready)).unwrap();

        assert_eq!(read.asked, Vec::<QuestionId>::new(), "{answer}");
        assert!(read.work.is_empty(), "{answer}");
        let after = read.state.unwrap();
        assert!(
            matches!(&after.questions[&card_id], Question::Choice { merge: Some(facts), .. } if facts.qa == Some(QaFacts { state: state_after, round: 1 })),
            "{answer}: {:?}",
            after.questions[&card_id]
        );
        assert_eq!(
            after
                .questions
                .keys()
                .filter(|q| q.as_str().starts_with("merge-"))
                .count(),
            1,
            "{answer}"
        );
    }
}

// P1 Task 11: fix rounds carry their facts; after the Worker's `FIXED:` the engine runs the
// checks, pushes, replies on each thread once and asks the reviewers again (spec step 12).

const ITEM_15: &str = "acme-demo-15";
/// The commit the Worker's `FIXED:` names, and its full oid as the push reads it.
const FIXED_SHA: &str = "3f9a2c1";
const FIXED_HEAD: &str = "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567";

/// An open thread `id` at `path`:`line`, opened by the person `opener` with `body`.
fn open_thread(id: &str, path: &str, line: u32, opener: &str, body: &str) -> OpenThread {
    OpenThread {
        id: id.to_owned(),
        path: Some(path.to_owned()),
        line: Some(line),
        comments: vec![(opener.to_owned(), body.to_owned())],
        opener_id: Some(format!("U_{opener}")),
        earlier: 0,
        by_bot: false,
        url: None,
    }
}

/// "a person's open thread" with `threads` as its open threads.
fn with_threads(threads: Vec<OpenThread>) -> PrFacts {
    PrFacts {
        open_threads: threads,
        ..open_case("a person's open thread")
    }
}

/// Each of `replies` (a thread and its text) shown as the user's last comment on its thread, as
/// a read after the reply landed finds it.
fn shown(facts: &PrFacts, replies: &[(&str, &str)]) -> BTreeMap<String, (String, String)> {
    let me = facts.me.clone().unwrap();
    replies
        .iter()
        .map(|(thread, body)| ((*thread).to_owned(), (me.clone(), (*body).to_owned())))
        .collect()
}

/// Three open threads, T1 to T3.
fn three_threads() -> PrFacts {
    with_threads(vec![
        open_thread("PRRT_1", "src/list.rs", 40, "reviewer-a", "Sort first."),
        open_thread(
            "PRRT_2",
            "src/page.rs",
            7,
            "reviewer-b",
            "Skip the empty page.",
        ),
        open_thread("PRRT_3", "README.md", 3, "reviewer-a", "Name the flag."),
    ])
}

/// acme-demo-15 in review on PR #31 after the review round of `facts` was sent to its
/// Worker, the resume done (its turn runs).
pub(super) fn round_sent(facts: &PrFacts) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = in_review();
    let mut next = apply_at(&state, &inbox, &open(facts.clone()))
        .unwrap()
        .state
        .unwrap();
    let worker = next
        .items
        .get_mut(&item_id(ITEM_15))
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.pending = None;
    worker.delivered = false;
    (next, inbox)
}

/// The Worker's turn ended with `text`.
fn turn_ended(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, text: &str) -> Patch {
    apply_at(state, inbox, &polled(ended_row(), text, None)).unwrap()
}

fn checks_passed_at(sha: &str) -> WorkResult {
    result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM_15),
            sha: sha.to_owned(),
            result: crate::domain::checks::ChecksResult::Passed,
            ignored: None,
            changed: None,
        },
    )
}

fn push_landed(outcome: crate::domain::publish::PushOutcome) -> WorkResult {
    result(
        START,
        WorkOutcome::Pushed {
            item: item_id(ITEM_15),
            outcome,
        },
    )
}

fn pushed_fixed() -> WorkResult {
    push_landed(crate::domain::publish::PushOutcome::Pushed {
        branch: "gh-12".to_owned(),
        head: FIXED_HEAD.to_owned(),
        committed_on: None,
        template: None,
    })
}

fn reply_landed(thread: &str, outcome: Result<WriteOutcome, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::Replied {
            item: item_id(ITEM_15),
            thread: ThreadId::new(thread),
            outcome,
        },
    )
}

/// The threads and bodies of `work`'s replies.
fn replies_of(work: &[Work]) -> Vec<(&str, &str)> {
    work.iter()
        .filter_map(|work| match work {
            Work::Reply { thread, body, .. } => Some((thread.as_str(), body.as_str())),
            _ => None,
        })
        .collect()
}

/// The state of `patch`, through each result of `results` in turn.
fn through(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    results: &[WorkResult],
) -> (HudState, Vec<Work>) {
    let mut state = state.clone();
    let mut work = Vec::new();
    for result in results {
        let patch = apply_at(&state, inbox, result).unwrap();
        work = patch.work;
        state = patch.state.unwrap();
    }
    (state, work)
}

#[test]
fn fixed_runs_checks_then_pushes_then_replies_then_rerequests() {
    let facts = with_threads(vec![open_thread(
        "PRRT_1",
        "src/list.rs",
        40,
        "reviewer-a",
        "Sort first.",
    )]);
    let (sent, inbox) = round_sent(&facts);
    let sent = with_rows(&sent, json!({"checks": ["npm test"]}));

    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Sorted before the cut.\nReply T1:\nSorted first now.\nFIXED: {FIXED_SHA}"),
    );

    assert!(
        matches!(ended.work.as_slice(), [Work::RunChecks { sha, .. }, Work::Stop { then: None, .. }] if sha == FIXED_SHA),
        "the checks first: {:?}",
        ended.work
    );
    let checking = ended.state.unwrap();
    let passed = apply_at(&checking, &inbox, &checks_passed_at(FIXED_SHA)).unwrap();
    assert_eq!(
        passed.work,
        vec![Work::Push {
            item: item_id(ITEM_15),
            sha: FIXED_SHA.to_owned(),
            expect: None,
            onto: "gh-12".to_owned(),
        }],
        "then the push"
    );
    let pushing = passed.state.unwrap();
    assert_eq!(
        item_of(&pushing).next.as_deref(),
        Some(crate::domain::publish::PUSHES)
    );
    let replying = apply_at(&pushing, &inbox, &pushed_fixed()).unwrap();
    assert_eq!(
        replies_of(&replying.work),
        vec![("PRRT_1", "Sorted first now.\n\n<!-- jarvis: reply -->")],
        "then the replies, each marked as the engine's"
    );
    let answering = replying.state.unwrap();
    assert_eq!(
        item_of(&answering).next.as_deref(),
        Some(crate::domain::fix_round::ANSWERS)
    );
    assert_eq!(
        item_of(&answering).pr.as_ref().unwrap().rounds[0]
            .head
            .as_deref(),
        Some(FIXED_HEAD),
        "the round names the head its push made"
    );

    let ending = apply_at(
        &answering,
        &inbox,
        &reply_landed("PRRT_1", Ok(WriteOutcome::Sent)),
    )
    .unwrap();

    match ending.work.as_slice() {
        [
            Work::RequestReviews {
                pr,
                head,
                reviewers,
                ..
            },
            Work::ReadPr { key, .. },
        ] => {
            assert_eq!(pr, &PrNodeId::new(facts.id.clone()));
            assert_eq!(head, &FIXED_HEAD[..12]);
            assert_eq!(
                reviewers,
                &vec![("reviewer-a".to_owned(), ReviewerId::new("U_reviewer-a"))]
            );
            assert_eq!(key.number, 31);
        }
        other => panic!("the re-request, then the read: {other:?}"),
    }
    let ended = ending.state.unwrap();
    let lines = lines_of(&ended, ITEM_15);
    let at = |line: &str| lines.iter().position(|written| written == line).unwrap();
    assert!(at("checks passed at 3f9a2c1") < at("pushed gh-12 at 3f9a2c1d4e5f"));
    assert!(at("pushed gh-12 at 3f9a2c1d4e5f") < at("replied on src/list.rs:40"));
    assert!(at("replied on src/list.rs:40") < at(&fix_round_ended(31)));
    let it = item_of(&ended);
    assert_eq!(it.class, Class::InReview);
    assert_eq!(it.worker.as_ref().unwrap().state, WorkerState::Done);
    assert_eq!(it.pr.as_ref().unwrap().open_round, None, "the round ended");
}

/// Review Focus 2, case 3: a fix round's push landed but not every reply did. T1's reply was
/// marked before the restart, T2's landed on GitHub but its outcome died with the engine, T3's
/// was never sent: after the restart the PR is read first, and only T3 is posted.
#[test]
fn a_reply_is_posted_once_across_a_restart() {
    let facts = three_threads();
    let (sent, inbox) = round_sent(&facts);
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nReply T2:\nSkipped.\nReply T3:\nNamed.\nFIXED: {FIXED_SHA}"),
    );
    let (answering, work) = through(&ended.state.unwrap(), &inbox, &[pushed_fixed()]);
    assert_eq!(replies_of(&work).len(), 3);
    let marked = apply_at(
        &answering,
        &inbox,
        &reply_landed("PRRT_1", Ok(WriteOutcome::Sent)),
    )
    .unwrap()
    .state
    .unwrap();
    let rows = crate::domain::agents::parse_rows(
        &json!([{"id": "fake-acme-demo-15", "sessionId": "session-acme-demo-15",
            "name": "gh-15", "cwd": "/code/demo", "kind": "background", "startedAt": 2_000,
            "status": "idle", "state": "done"}])
        .to_string(),
    )
    .unwrap()
    .rows;
    let reconcile = result(
        START,
        WorkOutcome::Reconciled {
            host: local(),
            rows,
            clones: BTreeMap::from([(
                RepoName::new("acme/demo").unwrap(),
                std::path::PathBuf::from("/code/demo"),
            )]),
            again: true,
        },
    );

    let restarted = apply_at(&marked, &inbox, &reconcile).unwrap();

    assert!(
        replies_of(&restarted.work).is_empty(),
        "nothing posted before the read: {:?}",
        restarted.work
    );
    assert!(
        restarted
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { key, .. } if key.number == 31)),
        "{:?}",
        restarted.work
    );
    let checking = restarted.state.unwrap();
    let read = PrFacts {
        last_comments: shown(&facts, &[("PRRT_1", "Sorted."), ("PRRT_2", "Skipped.")]),
        open_threads: vec![facts.open_threads[2].clone()],
        ..facts.clone()
    };
    let posted = apply_at(&checking, &inbox, &open(read)).unwrap();
    assert_eq!(
        replies_of(&posted.work),
        vec![("PRRT_3", "Named.\n\n<!-- jarvis: reply -->")]
    );
    let lines = lines_of(&posted.state.unwrap(), ITEM_15);
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("replied on "))
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            "replied on src/list.rs:40".to_owned(),
            "replied on src/page.rs:7".to_owned()
        ],
        "T1 once, T2 from the read"
    );
}

/// The merge try's first round (P1): a Worker started for the round ended `READY:` with its
/// `Reply T1:` block above. In an open fix round that end is its `FIXED:` end: the reply is
/// posted after the push, not dropped (which cost a second paid round at the same thread).
#[test]
fn a_ready_end_in_a_fix_round_posts_its_replies() {
    let facts = with_threads(vec![open_thread(
        "PRRT_1",
        "src/list.rs",
        40,
        "reviewer-a",
        "Sort first.",
    )]);
    let (sent, inbox) = round_sent(&facts);
    let sent = with_rows(&sent, json!({"checks": ["npm test"]}));

    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Title: Sort the list\n\nReply T1:\nSorted first now.\n\nREADY: {FIXED_SHA}"),
    );
    let (_, work) = through(
        &ended.state.unwrap(),
        &inbox,
        &[checks_passed_at(FIXED_SHA), pushed_fixed()],
    );

    assert_eq!(
        replies_of(&work),
        vec![("PRRT_1", "Sorted first now.\n\n<!-- jarvis: reply -->")]
    );
}

#[test]
fn an_unknown_reply_key_is_one_line() {
    let (sent, inbox) = round_sent(&three_threads());

    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nReply T7:\nWho?\nReply C1:\nThanks.\nFIXED: {FIXED_SHA}"),
    );

    let next = ended.state.unwrap();
    let lines = lines_of(&next, ITEM_15);
    assert!(lines.contains(&"reply to an unknown thread T7 dropped".to_owned()));
    assert!(lines.contains(&"reply to an unknown thread C1 dropped".to_owned()));
    let round = item_of(&next).pr.clone().unwrap().open_round.unwrap();
    assert_eq!(
        round
            .replies
            .iter()
            .map(|reply| reply.key.as_str())
            .collect::<Vec<_>>(),
        vec!["T1"]
    );
}

/// A conflict round under `rebase` pushes with a lease on the head the round was sent at, not a
/// head a later read found while the Worker worked (another's push); under `merge` a plain push
/// (it refuses a rewritten branch). Both onto the PR's head branch.
#[test]
fn a_conflict_round_pushes_with_a_lease() {
    let conflict = open_case("a conflict (DIRTY)");
    let pushed_after = |way: ConflictWay| -> Vec<Work> {
        let (mut state, inbox) = in_review();
        let it = state.items.get_mut(&item_id(ITEM_15)).unwrap();
        it.worker.as_mut().unwrap().conflict = Some(way);
        let mut sent = apply_at(&state, &inbox, &open(conflict.clone()))
            .unwrap()
            .state
            .unwrap();
        let it = sent.items.get_mut(&item_id(ITEM_15)).unwrap();
        it.worker.as_mut().unwrap().pending = None;
        it.pr.as_mut().unwrap().head = Some("9".repeat(40));
        turn_ended(
            &sent,
            &inbox,
            &format!("Rebased on main.\nFIXED: {FIXED_SHA}"),
        )
        .work
    };
    let push = |expect: Option<String>| Work::Push {
        item: item_id(ITEM_15),
        sha: FIXED_SHA.to_owned(),
        expect,
        onto: "gh-12".to_owned(),
    };

    assert_eq!(
        pushed_after(ConflictWay::Rebase),
        vec![push(Some(conflict.head_oid.clone())), turn_end_stop()],
        "no Check set: the push at once"
    );
    assert_eq!(
        pushed_after(ConflictWay::Merge),
        vec![push(None), turn_end_stop()],
        "merge: a plain push"
    );
}

/// A fix round's push git refused blocks the Item (its PR still read, the reason kept); `retry`
/// pushes the same commit again onto the PR's branch with the round's lease, and the replies
/// still wait for it.
#[test]
fn a_refused_fix_round_push_blocks_until_retry() {
    let (sent, inbox) = round_sent(&three_threads());
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nFIXED: {FIXED_SHA}"),
    );
    let pushing = ended.state.unwrap();
    let refused = push_landed(crate::domain::publish::PushOutcome::Refused {
        branch: "gh-15".to_owned(),
        reason: "[remote rejected] (protected branch hook declined)".to_owned(),
    });

    let blocked = apply_at(&pushing, &inbox, &refused).unwrap().state.unwrap();

    let reason = Some("push refused: [remote rejected] (protected branch hook declined)");
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(item_of(&blocked).next.as_deref(), reason);
    let after_read = apply_at(&blocked, &inbox, &open(three_threads()))
        .and_then(|patch| patch.state)
        .unwrap_or_else(|| blocked.clone());
    assert_eq!(
        item_of(&after_read).next.as_deref(),
        reason,
        "a read keeps it"
    );
    let (doc_id, retry) = command("retry", Some(ITEM_15));
    let again = taken_patch(&after_read, &inbox, &doc_id, &retry);
    assert_eq!(
        again.work,
        vec![Work::Push {
            item: item_id(ITEM_15),
            sha: FIXED_SHA.to_owned(),
            expect: None,
            onto: "gh-12".to_owned(),
        }]
    );
    let retried = again.state.unwrap();
    assert_eq!(item_of(&retried).class, Class::InReview);
    let round = item_of(&retried).pr.clone().unwrap().open_round.unwrap();
    assert_eq!(round.replies.len(), 1, "the reply still waits");
}

/// Issue #128: a fix round's push refused for the PR branch's new commits (a person pushed to
/// it) fetches that branch and asks the Worker once to merge it; its `FIXED:` pushes again with
/// no lease, its replies still waiting; a second refusal blocks with git's reason.
#[test]
fn a_push_refused_for_new_commits_on_the_pr_branch_merges_them_once() {
    use crate::domain::pr_branch;
    use crate::domain::publish::PushOutcome;
    const MERGED_SHA: &str = "4b5c6d7e8f90";
    let (sent, inbox) = round_sent(&three_threads());
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nFIXED: {FIXED_SHA}"),
    );
    let pushing = ended.state.unwrap();
    let refused = |reason: &str| {
        push_landed(PushOutcome::Refused {
            branch: "gh-12".to_owned(),
            reason: reason.to_owned(),
        })
    };

    let fetching = apply_at(&pushing, &inbox, &refused("[rejected] (non-fast-forward)")).unwrap();

    let repo = item_of(&pushing).repo_name().unwrap();
    assert_eq!(
        fetching.work,
        vec![Work::FetchBase {
            item: item_id(ITEM_15),
            repo,
            base: "gh-12".to_owned(),
            head: FIXED_SHA.to_owned(),
        }]
    );
    let fetching = fetching.state.unwrap();
    assert_eq!(item_of(&fetching).class, Class::InReview, "no block yet");
    assert_eq!(
        item_of(&fetching).next.as_deref(),
        Some(pr_branch::FETCHES_THE_PR_BRANCH)
    );

    let fetched = result(
        START,
        WorkOutcome::BaseFetched {
            item: item_id(ITEM_15),
            base: "gh-12".to_owned(),
            head: FIXED_SHA.to_owned(),
            outcome: Ok(()),
        },
    );
    let asked = apply_at(&fetching, &inbox, &fetched).unwrap();
    assert!(!asked.work.is_empty(), "the Worker is resumed");
    let mut asked = asked.state.unwrap();
    let it = asked.items.get_mut(&item_id(ITEM_15)).unwrap();
    let worker = it.worker.as_mut().unwrap();
    assert_eq!(worker.state, WorkerState::Working);
    match worker.pending.as_ref() {
        Some(PendingWork::Resume { text, .. }) => assert_eq!(*text, pr_branch::merge_text("gh-12")),
        other => panic!("no resume: {other:?}"),
    }
    assert!(lines_of(&asked, ITEM_15).contains(&pr_branch::merge_sent("gh-12")));
    let it = asked.items.get_mut(&item_id(ITEM_15)).unwrap();
    it.worker.as_mut().unwrap().pending = None;
    it.worker.as_mut().unwrap().delivered = false;

    let merged = turn_ended(
        &asked,
        &inbox,
        &format!("Merged origin/gh-12.\nFIXED: {MERGED_SHA}"),
    );
    assert_eq!(
        merged.work,
        vec![
            Work::Push {
                item: item_id(ITEM_15),
                sha: MERGED_SHA.to_owned(),
                expect: None,
                onto: "gh-12".to_owned(),
            },
            turn_end_stop()
        ],
        "no Check set: the push again at once, a plain push"
    );
    let pushing = merged.state.unwrap();
    let round = item_of(&pushing).pr.clone().unwrap().open_round.unwrap();
    assert_eq!(round.replies.len(), 1, "the reply still waits");

    let blocked = apply_at(&pushing, &inbox, &refused("[rejected] (non-fast-forward)")).unwrap();
    assert!(blocked.work.is_empty(), "no second merge");
    let blocked = blocked.state.unwrap();
    assert_eq!(item_of(&blocked).class, Class::Blocked);
    assert_eq!(
        item_of(&blocked).next.as_deref(),
        Some(pr_branch::refused_again("gh-12", "[rejected] (non-fast-forward)").as_str())
    );
}

/// Issue #128: a fetch of the PR branch that failed blocks with the reason; nothing is sent.
#[test]
fn a_pr_branch_that_does_not_fetch_blocks_with_the_reason() {
    use crate::domain::pr_branch;
    use crate::domain::publish::PushOutcome;
    let (sent, inbox) = round_sent(&three_threads());
    let pushing = turn_ended(&sent, &inbox, &format!("FIXED: {FIXED_SHA}"))
        .state
        .unwrap();
    let fetching = apply_at(
        &pushing,
        &inbox,
        &push_landed(PushOutcome::Refused {
            branch: "gh-12".to_owned(),
            reason: "[rejected] (fetch first)".to_owned(),
        }),
    )
    .unwrap()
    .state
    .unwrap();

    let failed = apply_at(
        &fetching,
        &inbox,
        &result(
            START,
            WorkOutcome::BaseFetched {
                item: item_id(ITEM_15),
                base: "gh-12".to_owned(),
                head: FIXED_SHA.to_owned(),
                outcome: Err("host went".to_owned()),
            },
        ),
    )
    .unwrap();

    assert_eq!(failed.work, Vec::new());
    let failed = failed.state.unwrap();
    assert_eq!(item_of(&failed).class, Class::Blocked);
    assert_eq!(
        item_of(&failed).next.as_deref(),
        Some(pr_branch::not_fetched("gh-12", "host went").as_str())
    );
}

/// A reply in flight across a reconcile (a host's reconnect) lands while the PR is read: it is
/// marked once, and the read posts only the rest.
#[test]
fn a_reply_landing_during_the_restart_read_is_marked_once() {
    let facts = three_threads();
    let (sent, inbox) = round_sent(&facts);
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nReply T2:\nSkipped.\nFIXED: {FIXED_SHA}"),
    );
    let (mut checking, _) = through(&ended.state.unwrap(), &inbox, &[pushed_fixed()]);
    checking.items.get_mut(&item_id(ITEM_15)).unwrap().next =
        Some(crate::domain::fix_round::ANSWERS_CHECKING.to_owned());

    let landed = apply_at(
        &checking,
        &inbox,
        &reply_landed("PRRT_2", Ok(WriteOutcome::Sent)),
    )
    .unwrap();

    assert!(landed.work.is_empty(), "{:?}", landed.work);
    let read = PrFacts {
        last_comments: shown(&facts, &[("PRRT_2", "Skipped.")]),
        ..facts.clone()
    };
    let posted = apply_at(&landed.state.unwrap(), &inbox, &open(read)).unwrap();
    assert_eq!(
        replies_of(&posted.work),
        vec![("PRRT_1", "Sorted.\n\n<!-- jarvis: reply -->")]
    );
    let lines = lines_of(&posted.state.unwrap(), ITEM_15);
    assert_eq!(
        lines
            .iter()
            .filter(|line| *line == "replied on src/page.rs:7")
            .count(),
        1
    );
}

/// `Pr.rounds` gains one round per sent round: its cause, who it answers (a reviewer, a CI
/// check, a Check's command, Ruling R37), then the head its push made.
#[test]
fn each_round_is_listed_on_the_pr() {
    let facts = with_threads(vec![open_thread(
        "PRRT_1",
        "src/list.rs",
        40,
        "reviewer-a",
        "Sort first.",
    )]);
    let (sent, inbox) = round_sent(&facts);
    let sent = with_rows(&sent, json!({"checks": ["e2e"]}));
    let rounds = |state: &HudState| -> Vec<(RoundCause, Option<String>, Option<String>)> {
        item_of(state)
            .pr
            .as_ref()
            .unwrap()
            .rounds
            .iter()
            .map(|round| (round.cause, round.by.clone(), round.head.clone()))
            .collect()
    };
    assert_eq!(
        rounds(&sent),
        vec![(RoundCause::Review, Some("reviewer-a".to_owned()), None)]
    );
    let checking = turn_ended(&sent, &inbox, &format!("FIXED: {FIXED_SHA}"))
        .state
        .unwrap();
    let failed = result(
        START,
        WorkOutcome::ChecksRan {
            item: item_id(ITEM_15),
            sha: FIXED_SHA.to_owned(),
            result: crate::domain::checks::ChecksResult::Failed {
                command: "e2e".to_owned(),
                code: Some(1),
                tail: "1 failing\n".to_owned(),
            },
            ignored: None,
            changed: None,
        },
    );

    let resumed = apply_at(&checking, &inbox, &failed).unwrap().state.unwrap();

    assert_eq!(
        rounds(&resumed),
        vec![
            (RoundCause::Review, Some("reviewer-a".to_owned()), None),
            (RoundCause::Checks, Some("e2e".to_owned()), None),
        ]
    );
    let mut ran = resumed.clone();
    ran.items
        .get_mut(&item_id(ITEM_15))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .pending = None;
    let checking = turn_ended(&ran, &inbox, "FIXED: 4b5c6d7").state.unwrap();
    let (pushed, _) = through(
        &checking,
        &inbox,
        &[
            checks_passed_at("4b5c6d7"),
            push_landed(crate::domain::publish::PushOutcome::Pushed {
                branch: "gh-12".to_owned(),
                head: "4b5c6d7".repeat(5) + "45678",
                committed_on: None,
                template: None,
            }),
        ],
    );
    let head = Some("4b5c6d7".repeat(5) + "45678");
    assert_eq!(
        rounds(&pushed),
        vec![
            (
                RoundCause::Review,
                Some("reviewer-a".to_owned()),
                head.clone()
            ),
            (RoundCause::Checks, Some("e2e".to_owned()), head),
        ]
    );
    // A CI round names its first failing check.
    let red = PrFacts {
        failing: vec!["build".to_owned(), "lint".to_owned()],
        ..open_case("red and pending checks")
    };
    let (state, inbox) = in_review();
    let next = apply_at(&state, &inbox, &open(red)).unwrap().state.unwrap();
    assert_eq!(
        rounds(&next),
        vec![(RoundCause::Checks, Some("build".to_owned()), None)]
    );
}

/// Under the write guard the push reads the branch and sends nothing, and each reply is a
/// "would reply" line: no reply is posted, and the round waits with its replies, so a `retry`
/// once the guard is off pushes them.
#[test]
fn under_the_guard_replies_are_would_lines() {
    let (sent, inbox) = round_sent(&three_threads());
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T2:\nSkipped.\nFIXED: {FIXED_SHA}"),
    )
    .state
    .unwrap();
    let guarded_push = push_landed(crate::domain::publish::PushOutcome::Guarded {
        branch: "gh-12".to_owned(),
    });

    let held = crate::domain::rules::in_context_guarded(&now(), &[], true, |ctx| {
        crate::domain::rules::apply(&ended, &inbox, &guarded_push, ctx)
    })
    .unwrap();

    assert_eq!(held.work, Vec::new(), "no reply posted");
    let held = held.state.unwrap();
    let lines = lines_of(&held, ITEM_15);
    assert!(lines.contains(&"would push gh-12".to_owned()));
    assert!(lines.contains(&"would reply on src/page.rs:7".to_owned()));
    assert!(!lines.iter().any(|line| line.starts_with("replied on ")));
    assert!(!lines.contains(&fix_round_ended(31)));
    assert_eq!(
        item_of(&held).next.as_deref(),
        Some(crate::domain::publish::FIX_ROUND_HELD)
    );
    let (doc_id, retry) = command("retry", Some(ITEM_15));
    let again = taken_patch(&held, &inbox, &doc_id, &retry);
    assert!(
        matches!(again.work.as_slice(), [Work::Push { .. }]),
        "{:?}",
        again.work
    );
}

/// A refused reply is a line, never a block: the round still ends, and its person is not asked
/// again.
#[test]
fn a_refused_reply_is_a_line_and_the_round_ends() {
    let (sent, inbox) = round_sent(&three_threads());
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nFIXED: {FIXED_SHA}"),
    );
    let (answering, _) = through(&ended.state.unwrap(), &inbox, &[pushed_fixed()]);

    let ending = apply_at(
        &answering,
        &inbox,
        &reply_landed("PRRT_1", Err("NOT_FOUND".to_owned())),
    )
    .unwrap();

    assert!(
        matches!(ending.work.as_slice(), [Work::ReadPr { .. }]),
        "no re-request: {:?}",
        ending.work
    );
    let next = ending.state.unwrap();
    assert!(
        lines_of(&next, ITEM_15)
            .contains(&"could not reply on src/list.rs:40: NOT_FOUND".to_owned())
    );
    assert_eq!(item_of(&next).class, Class::InReview);
}

/// Fact F11: a checks round on a red GitHub Actions check reads its job's log first (the PR read
/// again with the log tails, `Work::ReadLogs`); nothing is sent before, and the read with the
/// logs sends the round with its tail.
#[test]
fn a_checks_round_reads_its_logs_first() {
    use crate::domain::pr_facts::FailingCheck;
    let (state, inbox) = in_review();
    let check = FailingCheck {
        name: "e2e".to_owned(),
        conclusion: "FAILURE".to_owned(),
        job: Some(9_001),
        link: None,
        log: None,
    };
    let red = PrFacts {
        failing: vec!["e2e".to_owned()],
        failing_checks: vec![check.clone()],
        ..open_case("red and pending checks")
    };

    let patch = apply_at(&state, &inbox, &open(red.clone())).unwrap();

    assert!(
        matches!(patch.work.as_slice(), [Work::ReadLogs { key, .. }] if key.number == 31),
        "{:?}",
        patch.work
    );
    assert_eq!(
        fix_lines(&patch.state.unwrap_or(state.clone())),
        Vec::<String>::new()
    );
    let logged = PrFacts {
        failing_checks: vec![FailingCheck {
            log: Some(Ok("step 1\nError: 1 failing".to_owned())),
            ..check
        }],
        ..red
    };
    let sent = apply_at(&state, &inbox, &open(logged)).unwrap();
    assert_eq!(
        resumed_text(&sent.work),
        Some(
            crate::domain::follow::with_data(
                "fix: PR #31 at a1b2c3d4e5f6: checks failed.".to_owned(),
                &[
                    "e2e: FAILURE. The last 120 lines of its log:\nstep 1\nError: 1 failing"
                        .to_owned()
                ]
            )
            .as_str()
        )
    );
}

// P1 Task 11 fix round 1.

/// Ruling R42: a conflict round's base is fetched into the clone first (the agent's `gh` is
/// signed out); the read after the fetch sends the round, whose text names `origin/<base>`,
/// asks for no fetch and says whether the fetch landed. A failed fetch is a line, and the round
/// goes anyway.
#[test]
fn a_conflict_round_fetches_the_base_first() {
    let conflict = PrFacts {
        base: "main".to_owned(),
        ..open_case("a conflict (DIRTY)")
    };
    for outcome in [Ok(()), Err("fatal: could not read from remote".to_owned())] {
        let (state, inbox) = in_review();

        let first = apply_at(&state, &inbox, &open(conflict.clone())).unwrap();

        assert_eq!(
            first.work,
            vec![Work::FetchBase {
                item: item_id(ITEM_15),
                repo: RepoName::new("acme/demo").unwrap(),
                base: "main".to_owned(),
                head: conflict.head.clone(),
            }]
        );
        let fetching = first.state.unwrap_or_else(|| state.clone());
        assert!(
            fix_lines(&fetching).is_empty(),
            "nothing sent before the fetch"
        );
        let fetched = result(
            START,
            WorkOutcome::BaseFetched {
                item: item_id(ITEM_15),
                base: "main".to_owned(),
                head: conflict.head.clone(),
                outcome: outcome.clone(),
            },
        );
        let landed = apply_at(&fetching, &inbox, &fetched).unwrap();
        // The fetch of the default branch also reads the flow file (P4 Task 11, Ruling R31).
        assert!(
            matches!(
                landed.work.as_slice(),
                [Work::ReadPr { key, .. }, rest @ ..]
                    if key.number == 31
                        && rest.iter().all(|work| matches!(work, Work::ReadFlowFile { .. }))
            ),
            "{:?}",
            landed.work
        );
        let read = landed.state.unwrap();
        let line = match &outcome {
            Ok(()) => format!("fetched origin/main @ {}", conflict.head),
            Err(reason) => format!("could not fetch origin/main @ {}: {reason}", conflict.head),
        };
        assert!(lines_of(&read, ITEM_15).contains(&line));
        assert_eq!(apply_at(&read, &inbox, &fetched), None, "its line once");

        let sent = apply_at(&read, &inbox, &open(conflict.clone())).unwrap();

        let text = resumed_text(&sent.work).unwrap();
        assert!(
            text.starts_with(&format!(
                "fix: PR #31 at {} conflicts with main: merge `origin/main` into your branch",
                conflict.head
            )),
            "{text}"
        );
        // The round says whether the fetch landed: a false "fetched" costs a wasted round. The
        // agent fetches nothing either way, and git's reason stays in the history.
        let fetch = match &outcome {
            Ok(()) => "Jarvis fetched `origin/main` for you.",
            Err(_) => {
                "Jarvis could not fetch `origin/main`: work from the `origin/main` your clone has."
            }
        };
        assert!(text.ends_with(fetch), "{text}");
        assert!(!text.contains("could not read from remote"), "{text}");
    }
}

/// The state of a fix round whose replies T1 and T2 wait while a restart reads the PR.
fn checking_two_replies(facts: &PrFacts) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (sent, inbox) = round_sent(facts);
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nReply T2:\nSkipped.\nFIXED: {FIXED_SHA}"),
    );
    let (mut checking, _) = through(&ended.state.unwrap(), &inbox, &[pushed_fixed()]);
    checking.items.get_mut(&item_id(ITEM_15)).unwrap().next =
        Some(crate::domain::fix_round::ANSWERS_CHECKING.to_owned());
    (checking, inbox)
}

/// A restart's read that fails tells nothing of which replies landed: none is posted on a
/// guess, one line waits, and the next read decides.
#[test]
fn a_failed_restart_read_posts_no_reply() {
    let (checking, inbox) = checking_two_replies(&three_threads());

    let failed = apply_at(
        &checking,
        &inbox,
        &read_of(ITEM_15, Err("timed out".to_owned())),
    )
    .unwrap();

    assert_eq!(replies_of(&failed.work), Vec::<(&str, &str)>::new());
    let waiting = failed.state.unwrap();
    assert_eq!(
        item_of(&waiting).next.as_deref(),
        Some(crate::domain::fix_round::ANSWERS_CHECKING)
    );
    assert!(
        lines_of(&waiting, ITEM_15).contains(&crate::domain::fix_round::WAIT_FOR_A_READ.to_owned())
    );
    let posted = apply_at(&waiting, &inbox, &open(three_threads())).unwrap();
    assert_eq!(replies_of(&posted.work).len(), 2, "the next read decides");
}

/// A reply on a thread the user opened landed before the restart: the read shows the user's
/// last comment with the reply's text, so it is not posted again.
#[test]
fn a_reply_on_the_users_own_thread_is_seen_landed_after_a_restart() {
    // T1 is the user's own thread: it stays open (a thread the user opened waits on the
    // Worker whoever replies), so the round keys it and gets its reply.
    let mut own = three_threads();
    let me = own.me.clone().unwrap();
    own.open_threads[0].comments[0].0.clone_from(&me);
    let (checking, inbox) = checking_two_replies(&own);
    let mut read = own.clone();
    // GitHub shows the reply as the engine posts it, marked (an unmarked one, an older engine's,
    // is seen landed too: `a_reply_is_posted_once_across_a_restart`'s read).
    read.last_comments = shown(&read, &[("PRRT_1", "Sorted.\n\n<!-- jarvis: reply -->")]);

    let posted = apply_at(&checking, &inbox, &open(read)).unwrap();

    assert_eq!(
        replies_of(&posted.work),
        vec![("PRRT_2", "Skipped.\n\n<!-- jarvis: reply -->")]
    );
    assert!(
        lines_of(&posted.state.unwrap(), ITEM_15).contains(&"replied on src/list.rs:40".to_owned())
    );
}

#[test]
fn the_check_holds_no_slot_and_counts_no_start() {
    let (state, inbox) = designed();
    let ready = open_case("ready to merge");

    let patch = read_into(&state, &inbox, &ready);

    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).worker, item_of(&state).worker);
    assert!(
        patch
            .work
            .iter()
            .all(|work| matches!(work, Work::DesignCheck { .. }))
    );
    let work = &patch.work[0];
    assert!(work.runs_a_worker(), "a -p call: refused under the guard");
}

// Ported to the agents at once (user-flow P3 Task 1, Ruling R3): a reached Max starts made
// "no room"; every slot taken does now.

#[test]
fn no_start_room_holds_the_fix_and_writes_no_fix_sent_line() {
    let (mut state, inbox) = in_review_without_a_session();
    every_slot_taken(&mut state);

    let patch = apply_at(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

    assert!(branch_start(&patch.work).is_none(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some(crate::domain::follow::FIX_WAITS_FOR_A_SLOT)
    );
    assert_eq!(fix_lines(&next), Vec::<String>::new());
}

#[test]
fn a_freed_slot_reads_the_held_fix_again() {
    let (mut state, inbox) = in_review_without_a_session();
    every_slot_taken(&mut state);
    let held = apply_at(&state, &inbox, &open(open_case("red and pending checks")))
        .unwrap()
        .state
        .unwrap();
    // Still no room: a commit sends no read.
    let still = apply_at(&held, &inbox, &read_of("acme-demo-15", Err("x".to_owned()))).unwrap();
    assert!(
        !still
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. }))
    );

    // A start frees (the cap raised in the HUD): the next commit reads the PR again,
    // once.
    let mut freed = still.state.unwrap();
    free_the_slot(&mut freed);
    let patch = apply_at(
        &freed,
        &inbox,
        &read_of("acme-demo-15", Err("y".to_owned())),
    )
    .unwrap();

    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::ReadPr { item, key } if item == &item_id("acme-demo-15") && key.number == 31)),
        "{:?}",
        patch.work
    );
    let next = patch.state.unwrap();
    assert_eq!(item_of(&next).next.as_deref(), Some(""));
    let again = apply_at(&next, &inbox, &read_of("acme-demo-15", Err("z".to_owned()))).unwrap();
    assert!(
        !again
            .work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "once"
    );
}

/// Final review I2: a fix held as `next` alone (no slot) keeps its hold over a change,
/// so a freed slot reads the PR again.
#[test]
fn a_held_fix_survives_a_change_and_is_read_again_once_room_frees() {
    use crate::domain::follow::FIX_WAITS_FOR_A_SLOT;
    let (mut state, inbox) = in_review_without_a_session();
    every_slot_taken(&mut state);
    let held = apply_at(&state, &inbox, &open(open_case("red and pending checks")))
        .unwrap()
        .state
        .unwrap();
    assert_eq!(item_of(&held).next.as_deref(), Some(FIX_WAITS_FOR_A_SLOT));

    let changed = apply_at(
        &held,
        &inbox,
        &changed_to(vec![in_review_row(), row("acme/demo", 16)]),
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(
        item_of(&changed).next.as_deref(),
        Some(FIX_WAITS_FOR_A_SLOT)
    );

    let mut freed = changed;
    free_the_slot(&mut freed);
    let patch = apply_at(
        &freed,
        &inbox,
        &read_of("acme-demo-15", Err("y".to_owned())),
    )
    .unwrap();
    assert!(
        patch.work.iter().any(|work| matches!(work,
            Work::ReadPr { item, key } if item == &item_id("acme-demo-15") && key.number == 31)),
        "{:?}",
        patch.work
    );
}

// Issue #35: a FAIL's escalation takes back its own Worker's place, and a batch has no agents at
// once of its own, so no room holds it (Task 6d's held fix escalation, its `retry` once room
// frees and that `retry` under `showOnly` went with the batch's limit; a `retry` that meets no
// room is `a_retry_with_every_slot_taken_blocks_the_item`'s).

/// The new Worker's hand-over names why the Worker before it stopped (Task 6c: in its fenced
/// note, never in the message).
#[test]
fn a_fix_escalation_names_the_blocked_reason_in_its_note() {
    let (mut state, inbox) = in_review();
    in_a_fix_round(&mut state, Some("gh-15"));
    // Its Worker waits on the user and holds no place (D24); an older blocked line stays.
    worker_mut(&mut state).state = WorkerState::Blocked;
    let it = state.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.add_line(&now(), "blocked: an older reason".to_owned());

    let (next, work) = blocked_ended(&state, &inbox);

    let StartKind::Branch { text, .. } = start_after_the_stop(&work) else {
        panic!("{work:?}")
    };
    assert!(!text.contains("tests are red"), "{text}");
    let pending = crate::domain::worker::handover_of(item_of(&next)).unwrap();
    assert_eq!(pending.reason(), "tests are red");
}

/// Task 6d: a third round no room holds writes nothing on the route: the read again once a slot
/// frees takes the escalation then.
#[test]
fn a_held_third_round_leaves_the_route_as_it_was() {
    let (mut state, inbox) = after_two_rounds([
        "fix sent: checks build @ 0a0a0a0a0a0a",
        "fix sent: checks build @ 0b0b0b0b0b0b",
    ]);
    every_slot_taken(&mut state);

    let patch = apply_at(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

    assert!(branch_start(&patch.work).is_none(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    assert_eq!(
        item_of(&next).next.as_deref(),
        Some(crate::domain::follow::FIX_WAITS_FOR_A_SLOT)
    );
    assert_eq!(item_of(&next).route, item_of(&state).route);
    assert_eq!(fix_lines(&next).len(), 2);
}

/// An escalation of a cherry-pick with no room writes the held line and leaves the
/// Item `blocked`: its Class is never put back to `cherry-pick` over it.
#[test]
fn an_escalated_cherry_pick_with_no_room_stays_held() {
    let (state, _) = on_the_cherry_pick_pr();
    let mut it = state.items[&item_id("acme-demo-15")].clone();
    it.pr = None;

    let _ = crate::domain::commands::escalate(
        &item_id("acme-demo-15"),
        &mut it,
        "stuck",
        Some(crate::domain::dispatch::Held::Machine(local())),
        &BTreeMap::new(),
        &now(),
        crate::domain::flow::PlanRule::RatingAsks,
    );

    assert_eq!(it.class, Class::Blocked);
    assert_eq!(it.next, Some(slot_line()));
}

/// No room at that commit: `blocked` with the held line, `retry`'s to start.
#[test]
fn a_resumed_board_with_no_room_blocks_a_held_cherry_pick() {
    let (mut held, inbox) = held_cherry_pick();
    every_slot_taken(&mut held);

    let patch = on_board(&held, &inbox, &resumed_on_a_done_row()).unwrap();

    assert_eq!(cherry_pick_starts(&patch.work), 0, "{:?}", patch.work);
    assert_eq!(item_of(&patch.state.unwrap()).class, Class::Blocked);
}

/// acme-demo-15's Worker.
fn worker_mut(state: &mut HudState) -> &mut crate::domain::Worker {
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// User-flow P4 Task 3, Ruling R3: steps 12, 13 and 14 switched off remove Jarvis's own work.

/// Whether `patch` sends any work of steps 12 to 14: a fix round, a resolve, a re-request, a
/// merge, a card move or an issue close.
fn writes_of_12_to_14(patch: &Patch) -> Vec<&Work> {
    patch
        .work
        .iter()
        .filter(|work| {
            matches!(
                work,
                Work::Resume { .. }
                    | Work::Dispatch { .. }
                    | Work::Stop { .. }
                    | Work::Resolve { .. }
                    | Work::RequestReviews { .. }
                    | Work::Merge { .. }
                    | Work::MoveDone { .. }
                    | Work::CloseIssue { .. }
            )
        })
        .collect()
}

#[test]
fn follow_off_sends_no_fix_round() {
    let (state, mut inbox) = in_review();
    super::flow_steps::set_step(&mut inbox, "feature", "follow", &json!({"on": false}));

    let patch = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &open(open_case("red and pending checks")),
    )
    .unwrap();

    assert!(writes_of_12_to_14(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::InReview);
    assert_eq!(
        item.next.as_deref(),
        Some("checks fail: build, deploy, ci/legacy; Follow CI and reviews is switched off")
    );
    assert_eq!(
        lines_of(&next, "acme-demo-15")
            .iter()
            .filter(|line| *line == "skipped Follow CI and reviews: switched off")
            .count(),
        1
    );
}

#[test]
fn merge_off_asks_no_merge_card_and_merges_nothing() {
    let (state, mut inbox) = in_review();
    super::flow_steps::set_step(&mut inbox, "feature", "merge", &json!({"on": false}));
    super::flow_steps::set_step(&mut inbox, "feature", "afterMerge", &json!({"on": false}));

    let ready = apply_at(
        &flows_set_before_the_start(&state, &inbox),
        &inbox,
        &open(open_case("ready to merge")),
    )
    .unwrap();

    assert!(ready.asked.is_empty(), "no MERGE? card: {:?}", ready.asked);
    assert!(writes_of_12_to_14(&ready).is_empty(), "{:?}", ready.work);
    let waiting = ready.state.unwrap();
    assert_eq!(
        item_of(&waiting).next.as_deref(),
        Some("Merge is switched off: merge or close the PR on GitHub")
    );
    assert_eq!(waiting.questions, state.questions, "no Question");
    // Merged on GitHub: done, cleaned up. Closed on GitHub: skipped, cleaned up.
    let merged = apply_at(
        &flows_set_before_the_start(&waiting, &inbox),
        &inbox,
        &merged_of(31, &[15]),
    )
    .unwrap();
    assert_eq!(item_of(merged.state.as_ref().unwrap()).class, Class::Done);
    assert!(writes_of_12_to_14(&merged).is_empty(), "{:?}", merged.work);
    let closed = apply_at(
        &flows_set_before_the_start(&waiting, &inbox),
        &inbox,
        &case("closed without a merge"),
    )
    .unwrap();
    assert_eq!(
        item_of(closed.state.as_ref().unwrap()).class,
        Class::Skipped
    );
}

#[test]
fn after_merge_off_moves_no_card_and_closes_nothing() {
    let (state, inbox) = picking();
    // The agents Setup's board, its flows with step 14 off.
    let mut inbox = crate::domain::examples::agents_inbox(&inbox);
    super::flow_steps::set_step(&mut inbox, "feature", "afterMerge", &json!({"on": false}));
    let state = flows_set_before_the_start(&with_rows(&state, agents_rows()), &inbox);

    let patch = in_agents_context(|ctx| apply(&state, &inbox, &merged_of(31, &[15]), ctx)).unwrap();

    assert_eq!(moves(&patch), 0, "{:?}", patch.work);
    assert!(writes_of_12_to_14(&patch).is_empty(), "{:?}", patch.work);
    let next = patch.state.unwrap();
    let item = item_of(&next);
    assert_eq!(item.class, Class::Done, "no cherry-pick");
    assert_eq!(item.cherry_pick_of, None);
    assert!(
        lines_of(&next, "acme-demo-15")
            .contains(&"skipped After the merge: switched off".to_owned())
    );
}

// P4 Task 4 (Ruling R7): step 12 asks before each fix round, step 14 in the merge's commit; a
// started Item reads its copy of the flow (D3, review I5).

/// `in_review()` with the Feature's `step` set to `value` before its start.
fn in_review_with(step: &str, value: &Value) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, mut inbox) = in_review();
    super::flow_steps::set_step(&mut inbox, "feature", step, value);
    (flows_set_before_the_start(&state, &inbox), inbox)
}

/// The answer `answer` to `qid` in `state`, taken in the agents' context; its patch and the
/// inbox with it.
fn answered_in(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    answer: &str,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = answer_to(state, qid, answer);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking =
        in_agents_context(|ctx| take(state, &inbox, &doc_id, &doc, ctx, BoardCommit::Landed));
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}")
    };
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

#[test]
fn step_12_asks_before_each_fix_round() {
    let (state, inbox) = in_review_with("follow", &json!({"decides": "askMe"}));
    let read = open(open_case("a person's open thread"));

    let patch = apply_at(&state, &inbox, &read).unwrap();

    assert_eq!(resumed_text(&patch.work), None, "{:?}", patch.work);
    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked)
    };
    assert!(qid.as_str().starts_with("acme-demo-15-ask-12-"), "{qid:?}");
    let asked = patch.state.unwrap();
    // Run it: the PR read again sends the round, and the grant covers that round alone.
    let (run, later) = answered_in(&asked, &inbox, qid, "Run it");
    assert!(
        run.work
            .iter()
            .any(|work| matches!(work, Work::ReadPr { .. })),
        "{:?}",
        run.work
    );
    let sent = apply_at(run.state.as_ref().unwrap(), &later, &read).unwrap();
    assert!(
        resumed_text(&sent.work).is_some_and(|text| text.starts_with("fix:")),
        "{:?}",
        sent.work
    );
    assert_eq!(item_of(sent.state.as_ref().unwrap()).granted_steps, []);
    // Skip it: the round at this head is the user's; no round, no second card.
    let (skipped, later) = answered_in(&asked, &inbox, qid, "Skip it");
    let left = apply_at(skipped.state.as_ref().unwrap(), &later, &read).unwrap();
    assert_eq!(resumed_text(&left.work), None, "{:?}", left.work);
    assert!(left.asked.is_empty(), "{:?}", left.asked);
    let next = left.state.unwrap();
    assert!(
        item_of(&next)
            .next
            .as_deref()
            .is_some_and(|line| line.ends_with("you skipped this round of Follow CI and reviews")),
        "{:?}",
        item_of(&next).next
    );
}

#[test]
fn step_14_asks_in_the_merges_commit_with_no_stop() {
    let (state, inbox) = picking();
    let mut inbox = crate::domain::examples::agents_inbox(&inbox);
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "afterMerge",
        &json!({"decides": "askMe"}),
    );
    let state = flows_set_before_the_start(&with_rows(&state, agents_rows()), &inbox);

    let patch = in_agents_context(|ctx| apply(&state, &inbox, &merged_of(31, &[15]), ctx)).unwrap();

    assert_eq!(moves(&patch), 0, "{:?}", patch.work);
    assert!(writes_of_12_to_14(&patch).is_empty(), "{:?}", patch.work);
    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked)
    };
    assert!(qid.as_str().starts_with("acme-demo-15-ask-14-"), "{qid:?}");
    let asked = patch.state.unwrap();
    match &asked.questions[qid] {
        Question::Confirm { options, .. } => assert_eq!(options, &["Run it", "Skip it"]),
        other => panic!("{other:?}"),
    }
    // Run it follows the merge up: the card's move, the cherry-pick.
    let (run, _) = answered_in(&asked, &inbox, qid, "Run it");
    assert_eq!(moves(&run), 1, "{:?}", run.work);
    assert_eq!(
        item_of(run.state.as_ref().unwrap()).cherry_pick_of,
        Some(31)
    );
    // Skip it: no move, no cherry-pick, done.
    let (skipped, _) = answered_in(&asked, &inbox, qid, "Skip it");
    assert_eq!(moves(&skipped), 0, "{:?}", skipped.work);
    let next = skipped.state.unwrap();
    assert_eq!(item_of(&next).class, Class::Done);
    assert_eq!(item_of(&next).cherry_pick_of, None);
    assert!(
        lines_of(&next, "acme-demo-15")
            .contains(&"skipped After the merge: you skipped it".to_owned())
    );
}

/// Task 4 re-review (carried to P4 Task 5): Run it on step 14's card reads the umbrellas, as
/// the merge's follow-up does without the card; Skip it reads none (R3: no umbrella close).
#[test]
fn run_it_on_step_14_reads_the_umbrellas() {
    let (state, mut inbox) = in_review();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "afterMerge",
        &json!({"decides": "askMe"}),
    );
    let state = with_umbrella(flows_set_before_the_start(&state, &inbox));
    let patch = apply_at(&state, &inbox, &merged_of(31, &[15])).unwrap();
    assert_eq!(umbrella_reads(&patch), 0, "{:?}", patch.work);
    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked)
    };
    let asked = patch.state.unwrap();

    let (run, _) = answered_in(&asked, &inbox, qid, "Run it");
    let (skipped, _) = answered_in(&asked, &inbox, qid, "Skip it");

    assert_eq!(umbrella_reads(&run), 1, "{:?}", run.work);
    assert_eq!(umbrella_reads(&skipped), 0, "{:?}", skipped.work);
}

/// Review I5 (D3): a flows doc taken after the start changes nothing of the Item's run: step
/// 13 Automatic still asks MERGE?, step 12 off still sends the round, and the user's RETRY is
/// the one way to take the change.
#[test]
fn a_started_item_reads_its_copy_at_every_step() {
    let (state, mut inbox) = in_review();
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "merge",
        &json!({"decides": "automatic"}),
    );
    super::flow_steps::set_step(&mut inbox, "feature", "follow", &json!({"on": false}));
    let mut ready = open_case("ready to merge");
    ready.merge_methods.squash = true;

    let merging = apply_at(&state, &inbox, &open(ready)).unwrap();
    let fixing = apply_at(&state, &inbox, &open(open_case("a person's open thread"))).unwrap();

    assert_eq!(
        merging.asked.len(),
        1,
        "MERGE? as the copy says: {:?}",
        merging.work
    );
    assert!(
        resumed_text(&fixing.work).is_some_and(|text| text.starts_with("fix:")),
        "the copy follows: {:?}",
        fixing.work
    );

    // Step 14 switched off and `otherPRs: showOnly` after the start: the merge follows up as
    // the copy says (Task 4 re-review, carried to Task 5).
    let (state, mut inbox) = in_review();
    super::flow_steps::set_step(&mut inbox, "feature", "afterMerge", &json!({"on": false}));
    setting(&mut inbox, "otherPRs", "showOnly");
    let merged = on_board(&state, &inbox, &merged_of(31, &[15]))
        .unwrap()
        .state
        .unwrap();
    let lines = lines_of(&merged, "acme-demo-15");
    assert!(lines.contains(&MERGED.to_owned()), "{lines:?}");
    assert!(!lines.contains(&MERGED_SHOWN.to_owned()), "{lines:?}");
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("skipped After the merge")),
        "{lines:?}"
    );

    // Step 9 switched off after the start: the Review still runs at the agent's commit.
    let (state, mut inbox) = running();
    crate::domain::setup_card::examples::review_by(
        &mut inbox,
        &[crate::domain::review::ReviewerSpec::Claude {
            class: None,
            effort: None,
        }],
    );
    let state = flows_set_before_the_start(&state, &inbox);
    super::flow_steps::set_step(&mut inbox, "feature", "review", &json!({"on": false}));
    let ran = apply_at(&state, &inbox, &super::checks::ready("3f9a2c1")).unwrap();
    assert!(
        ran.work
            .iter()
            .any(|work| matches!(work, Work::RunReview { .. })),
        "the copy reviews: {:?}",
        ran.work
    );
}

/// Task 4 re-review (carried to P4 Task 5): step 12's pass (the PR ready to merge: nothing
/// left to fix) ends its spent Retry.
#[test]
fn step_12s_pass_ends_its_spent_retry() {
    let (mut state, inbox) = in_review();
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .retried_steps
        .push(crate::domain::flow_step::BuiltInStep::Follow);
    let mut ready = open_case("ready to merge");
    ready.merge_methods.squash = true;

    let read = apply_at(&state, &inbox, &open(ready)).unwrap();

    assert_eq!(item_of(&read.state.unwrap()).retried_steps, []);
}

/// Ruling R8: step 12 takes If it fails. Its round limit after the PR's one fix escalation
/// (`checks still red after two fixes`) asks the failure card under Ask me; Skip this step
/// leaves the PR's fixes at that head to the user, and a read again there blocks no more.
#[test]
fn step_12_round_limits_take_if_fails() {
    use crate::domain::follow::CHECKS_STILL_RED;
    let red = open_case("red and pending checks");
    let fourth = PrFacts {
        head: "0c0c0c0c0c0c".to_owned(),
        head_oid: format!("0c0c0c0c0c0c{}", "0".repeat(28)),
        ..red.clone()
    };
    let (state, mut inbox) = after_two_rounds([
        "fix sent: checks build @ 0a0a0a0a0a0a",
        "fix sent: checks build @ 0b0b0b0b0b0b",
    ]);
    super::flow_steps::set_step(
        &mut inbox,
        "feature",
        "follow",
        &json!({"ifFails": "askMe"}),
    );
    let state = flows_set_before_the_start(&state, &inbox);
    let escalated = apply_at(&state, &inbox, &open(red)).unwrap().state.unwrap();
    let ran = apply_at(&escalated, &inbox, &started("acme-demo-15", false))
        .unwrap()
        .state
        .unwrap();
    let fixed = apply_at(
        &ran,
        &inbox,
        &polled(ended_row(), "Fixed.\nFIXED: 3f9a2c1", None),
    )
    .unwrap()
    .state
    .unwrap();
    let ended = apply_at(&fixed, &inbox, &pushed_fixed())
        .unwrap()
        .state
        .unwrap();

    let blocked = apply_at(&ended, &inbox, &open(fourth.clone())).unwrap();

    let next = blocked.state.clone().unwrap();
    assert_eq!(item_of(&next).next.as_deref(), Some(CHECKS_STILL_RED));
    let [qid] = blocked.asked.as_slice() else {
        panic!("the failure card: {:?}", blocked.asked)
    };
    assert!(qid.as_str().starts_with("fail-acme-demo-15-"), "{qid:?}");
    let (skipped, later) = answered_in(&next, &inbox, qid, "Skip this step");
    let left = skipped.state.unwrap();
    assert_eq!(item_of(&left).class, Class::InReview);
    let again = apply_at(&left, &later, &open(fourth)).unwrap();
    let after = again.state.unwrap_or(left);
    assert_eq!(
        item_of(&after).class,
        Class::InReview,
        "no block at that head"
    );
    assert!(
        again.work.is_empty() && again.asked.is_empty(),
        "{:?}",
        again.work
    );
}

// Issue #42: an epic's card moves to done only with its close, and an umbrella goes to the
// review word with its last open child.

/// The open child #`n` a ready PR closes, its card at `status`.
fn child_in_review(n: u32, status: &str) -> crate::domain::UmbrellaChild {
    crate::domain::UmbrellaChild {
        open: true,
        ready_pr: true,
        statuses: vec![status.to_owned()],
        ..child(n, None)
    }
}

fn review_moves(patch: &Patch) -> usize {
    patch
        .work
        .iter()
        .filter(|work| {
            matches!(work, Work::MoveReview { item, key }
            if item == &item_id("acme-demo-23") && key.number == 23)
        })
        .count()
}

fn done_moves_of(patch: &Patch, id: &str) -> usize {
    patch
        .work
        .iter()
        .filter(|work| matches!(work, Work::MoveDone { item, .. } if item == &item_id(id)))
        .count()
}

#[test]
fn a_part_of_merge_moves_no_card_until_its_close() {
    let (state, inbox) = in_review();

    let patch = on_board(&state, &inbox, &merged_of(31, &[4])).unwrap();

    assert_eq!(moves(&patch), 0, "#15 stays open: {:?}", patch.work);
    let next = patch.state.unwrap();
    let qid = QuestionId::new("part-of-acme-demo-15-31").unwrap();
    assert!(next.questions.contains_key(&qid));
    let closed = on_board(
        &next,
        &inbox,
        &result(
            START,
            WorkOutcome::IssueClosed {
                item: item_id("acme-demo-15"),
                number: 15,
                outcome: Ok(WriteOutcome::Sent),
            },
        ),
    )
    .unwrap();
    assert_eq!(moves(&closed), 1, "the close moves it: {:?}", closed.work);
}

#[test]
fn a_resumed_board_sends_no_done_move_while_part_of_leaves_the_issue_open() {
    let (state, inbox) = in_review();
    let merged = on_board(&state, &inbox, &merged_of(31, &[4]))
        .unwrap()
        .state
        .unwrap();
    let mut done_row = row("acme/demo", 15);
    done_row.class = Class::Done;
    let board = resumed(vec![done_row], &[("acme-demo-15", "h1")]);

    let again = on_board(&reloaded(&merged), &inbox, &board).unwrap();

    assert_eq!(moves(&again), 0, "{:?}", again.work);
}

#[test]
fn an_umbrellas_close_moves_its_card_to_done() {
    let (state, inbox) = in_review();
    let state = with_umbrella(state);

    let closed = on_board(&state, &inbox, &umbrella_closed(Ok(WriteOutcome::Sent))).unwrap();

    assert_eq!(
        done_moves_of(&closed, "acme-demo-23"),
        1,
        "{:?}",
        closed.work
    );
    let no_board = apply_at(&state, &inbox, &umbrella_closed(Ok(WriteOutcome::Sent))).unwrap();
    assert_eq!(
        done_moves_of(&no_board, "acme-demo-23"),
        0,
        "no Board words"
    );
}

#[test]
fn an_umbrella_with_an_unchecked_task_is_not_closed() {
    let (mut state, inbox) = merged_beside_an_umbrella();
    state
        .items
        .get_mut(&item_id("acme-demo-23"))
        .unwrap()
        .unfinished = Some(crate::domain::epic::Unfinished {
        open_sub_issues: 0,
        sub_issues: 2,
        open_tasks: 1,
        open_blockers: 0,
    });

    let patch = apply_at(
        &state,
        &inbox,
        &umbrella_read(Ok(vec![child(15, Some(31)), child(25, None)])),
    );

    assert!(
        patch.as_ref().is_none_or(|patch| close_of(patch).is_none()),
        "{patch:?}"
    );
}

#[test]
fn an_umbrella_goes_to_review_when_its_last_open_child_is_in_review() {
    let (state, inbox) = in_review();
    let state = with_umbrella(state);
    let read = |second: crate::domain::UmbrellaChild| {
        umbrella_read(Ok(vec![child_in_review(24, "In Review"), second]))
    };

    let moved = on_board(&state, &inbox, &read(child_in_review(25, "In Progress"))).unwrap();
    assert_eq!(review_moves(&moved), 1, "{:?}", moved.work);
    assert!(close_of(&moved).is_none());

    let on_hold = on_board(&state, &inbox, &read(child_in_review(25, "On Hold")));
    assert!(
        on_hold
            .as_ref()
            .is_none_or(|patch| review_moves(patch) == 0),
        "a child on hold: {on_hold:?}"
    );
    let no_board = apply_at(&state, &inbox, &read(child_in_review(25, "In Review")));
    assert!(
        no_board
            .as_ref()
            .is_none_or(|patch| review_moves(patch) == 0),
        "no Board words: {no_board:?}"
    );

    let landed = on_board(
        &state,
        &inbox,
        &result(
            START,
            WorkOutcome::Moved {
                item: item_id("acme-demo-23"),
                status: "In Review".to_owned(),
                outcome: HoldOutcome::Moved,
            },
        ),
    )
    .unwrap()
    .state
    .unwrap();
    assert!(lines_of(&landed, "acme-demo-23").contains(&pr_merge::moved_to("In Review")));
    let again = on_board(&landed, &inbox, &read(child_in_review(25, "In Review")));
    assert!(
        again.as_ref().is_none_or(|patch| review_moves(patch) == 0),
        "once per Run: {again:?}"
    );
}

/// Issue #32: a red check the Setup names as on the PR text asks the Worker for its PR text, no
/// round; its answer edits the PR (`UpdatePullRequest`), and the PR is read again.
#[test]
fn a_red_check_on_the_pr_text_edits_the_pr_not_the_code() {
    let (state, inbox) = in_review();
    let state = with_rows(
        &state,
        json!({"prTextChecks": ["ci/legacy"], "prTitlePattern": "^feat: "}),
    );

    let asked = apply_at(&state, &inbox, &open(open_case("red and pending checks"))).unwrap();

    assert_eq!(
        resumed_text(&asked.work),
        Some(
            crate::domain::follow::with_data(
                crate::domain::publish::pr_text_message(
                    "PR #31's checks on its title and body fail: ci/legacy. Jarvis edits the \
                     PR with your new text",
                    Some("^feat: "),
                ),
                &["ci/legacy: ERROR".to_owned()],
            )
            .as_str()
        ),
        "{:?}",
        asked.work
    );
    let mut waits = asked.state.unwrap();
    assert_eq!(
        fix_lines(&waits),
        vec!["fix sent: pr text ci/legacy @ a1b2c3d4e5f6".to_owned()]
    );
    let pr = item_of(&waits).pr.clone().unwrap();
    assert!(pr.rounds.is_empty() && pr.open_round.is_none(), "no round");

    let it = waits.items.get_mut(&item_id("acme-demo-15")).unwrap();
    it.worker.as_mut().unwrap().pending = None;
    let answer = polled(
        ended_row(),
        "Title: feat: sort the list\n\nIt sorts.\nREADY: a1b2c3d",
        None,
    );
    let edit = apply_at(&waits, &inbox, &answer).unwrap();

    let key = crate::domain::probe::PrKey {
        repo: RepoName::new("acme/demo").unwrap(),
        number: 31,
        item: item_id("acme-demo-15"),
    };
    assert_eq!(
        edit.work,
        vec![
            Work::EditPr {
                item: item_id("acme-demo-15"),
                key: key.clone(),
                head: "gh-12".to_owned(),
                title: "feat: sort the list".to_owned(),
                body: "It sorts.\n\nCloses #15".to_owned(),
            },
            turn_end_stop()
        ]
    );
    let editing = edit.state.unwrap();
    assert_eq!(
        item_of(&editing).worker.as_ref().unwrap().state,
        WorkerState::Done
    );

    let edited = apply_at(
        &editing,
        &inbox,
        &result(
            START,
            WorkOutcome::PrEdited {
                item: item_id("acme-demo-15"),
                key,
                title: "feat: sort the list".to_owned(),
                outcome: Ok(WriteOutcome::Sent),
            },
        ),
    )
    .unwrap();

    assert_eq!(
        edited.work,
        vec![Work::read_pr(
            &item_id("acme-demo-15"),
            RepoName::new("acme/demo").unwrap(),
            31
        )]
    );
    assert!(
        lines_of(&edited.state.unwrap(), "acme-demo-15")
            .contains(&"edited PR #31's text: feat: sort the list".to_owned())
    );
}

// Issue #141: a Setup with Reviewers None.

/// A taken `repoSetup` doc of acme/demo whose Reviewers row is `reviewers` (a `Reviewers` in
/// its wire form).
fn reviewers_doc(reviewers: &Value) -> (InboxId, InboxDoc) {
    let doc = serde_json::from_value(json!({
        "kind": "repoSetup", "repo": "acme/demo", "rows": {"reviewers": reviewers},
        "at": NOW, "doneAt": NOW, "note": null
    }))
    .unwrap();
    (id("1793534400320-repoSetup-reviewers"), doc)
}

/// What the read of the case "no review and no request" (GitHub asks a review, no one is
/// requested) writes as the wait of acme-demo-15, under `reviewers`.
fn wait_with_reviewers(reviewers: &Value) -> crate::domain::item::PrWait {
    let (state, mut inbox) = in_review();
    let (doc_id, doc) = reviewers_doc(reviewers);
    inbox.insert(doc_id, doc);
    let patch = apply_at(&state, &inbox, &case("no review and no request")).unwrap();
    item_of(&patch.state.unwrap())
        .pr
        .clone()
        .unwrap()
        .wait
        .unwrap()
}

/// Issue #141: Reviewers None, and GitHub asks a review: the PR's wait names GitHub's rule, not
/// "You name a reviewer", which no setting lets the user do, and the review gate (G3) does not
/// apply (`na`).
#[test]
fn reviewers_none_with_a_required_review_names_githubs_rule_and_the_gate_is_off() {
    let (state, mut inbox) = in_review();
    let (doc_id, doc) = reviewers_doc(&json!({"kind": "none"}));
    inbox.insert(doc_id, doc);
    let patch = apply_at(&state, &inbox, &case("no review and no request")).unwrap();
    let pr = item_of(&patch.state.unwrap()).pr.clone().unwrap();

    let wait = pr.wait.unwrap();
    assert_eq!(wait.owner, WaitOwner::You);
    assert!(wait.text.contains("GitHub's rule"), "{}", wait.text);
    assert!(wait.text.contains("Reviewers is None"), "{}", wait.text);
    let Gates::Words(words) = pr.gates else {
        panic!("the gates are words");
    };
    assert_eq!(words[2], GateWord::Na);
}

/// Issue #141: the user's "Merge without a reviewer" on this head (its line on the Item) makes
/// the next read of the PR ask MERGE? (the merge card's question), with a card of its own, "You
/// are the only check.", bound to the head.
#[test]
fn a_merge_without_a_reviewer_makes_the_read_ask_the_merge_card() {
    let (mut state, inbox) = in_review();
    let head12 = {
        let PrRead::Open(facts) = read_of_case("no review and no request") else {
            panic!("an open PR");
        };
        facts.head.clone()
    };
    state
        .items
        .get_mut(&item_id("acme-demo-15"))
        .unwrap()
        .add_line(
            &at(NOW),
            crate::domain::pr_merge::without_reviewer_line(&head12),
        );

    let patch = apply_at(&state, &inbox, &case("no review and no request")).unwrap();

    let card = qid(&format!("merge-acme-demo-15-{head12}"));
    assert_eq!(patch.asked, vec![card.clone()]);
    let Question::Choice {
        options,
        evidence,
        merge,
        ..
    } = &patch.state.unwrap().questions[&card]
    else {
        panic!("MERGE? is a choice");
    };
    assert_eq!(options, &["Merge now", "Wait"]);
    assert!(evidence.contains("You are the only check."), "{evidence}");
    assert!(merge.as_ref().unwrap().only_check);
}

/// A read of `facts` of #15 at `when`.
fn read_at(
    (state, inbox): (&HudState, &BTreeMap<InboxId, InboxDoc>),
    facts: &PrFacts,
    when: &str,
) -> Option<Patch> {
    in_context(&at(when), &[], |ctx| {
        apply(state, inbox, &open(facts.clone()), ctx)
    })
}

/// Issue #141: "Merge without a reviewer" answered again on a head whose MERGE? card the user
/// answered Wait asks MERGE? again, under that head's next id (`-1`): once per answer, never in a loop
/// (the same answer's read asks no second card, and a read with no new answer asks none).
#[test]
fn a_new_merge_without_a_reviewer_asks_the_merge_card_again_on_the_same_head() {
    let (mut state, inbox) = in_review();
    let facts = open_case("no review and no request");
    let waive = |state: &mut HudState, when: &str| {
        state
            .items
            .get_mut(&item_id("acme-demo-15"))
            .unwrap()
            .add_line(&at(when), pr_merge::without_reviewer_line(&facts.head));
    };
    waive(&mut state, "2026-11-01T11:59:00.000Z");
    let (mut state, inbox, _) = answered(&state, &inbox, &facts, "Wait");
    assert_eq!(
        read_at((&state, &inbox), &facts, "2026-11-01T12:03:00.000Z"),
        None,
        "Wait: nothing asks again on that head by itself"
    );

    waive(&mut state, "2026-11-01T12:05:00.000Z");
    let again = read_at((&state, &inbox), &facts, "2026-11-01T12:06:00.000Z").unwrap();

    let second = qid(&format!("merge-acme-demo-15-{}-1", facts.head));
    assert_eq!(again.asked, vec![second.clone()]);
    let asked = again.state.unwrap();
    assert!(
        matches!(&asked.questions[&second], Question::Choice { merge: Some(m), .. } if m.only_check)
    );
    assert_eq!(
        read_at((&asked, &inbox), &facts, "2026-11-01T12:07:00.000Z"),
        None,
        "the answer is asked once: a later read asks no third card"
    );
}

#[test]
fn another_reviewers_row_keeps_the_wait_naming_a_reviewer() {
    let wait = wait_with_reviewers(&json!({"kind": "codeowners"}));

    assert_eq!(wait.text, "You name a reviewer");
}

/// A fix round's checks pass after a review item of another batch took hold of its PR (the
/// request landed while the checks ran, with no PR read since): no push onto the teammate's
/// PR, and the Item says why.
#[test]
fn a_fix_round_whose_checks_pass_after_a_review_request_pushes_nothing() {
    let facts = with_threads(vec![open_thread(
        "PRRT_1",
        "src/list.rs",
        40,
        "reviewer-a",
        "Sort first.",
    )]);
    let (sent, inbox) = round_sent(&facts);
    let sent = with_rows(&sent, json!({"checks": ["npm test"]}));
    let ended = turn_ended(
        &sent,
        &inbox,
        &format!("Reply T1:\nSorted.\nFIXED: {FIXED_SHA}"),
    );
    let mut checking = ended.state.unwrap();
    let pushes = |patch: &Patch| {
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Push { .. }))
    };
    let passed = apply_at(&checking, &inbox, &checks_passed_at(FIXED_SHA)).unwrap();
    assert!(pushes(&passed), "with no review item it pushes");

    super::review_items::hold_pr_31(&mut checking);
    let passed = apply_at(&checking, &inbox, &checks_passed_at(FIXED_SHA)).unwrap();

    assert!(!pushes(&passed), "{:?}", passed.work);
    let after = passed.state.unwrap();
    assert_eq!(item_of(&after).class, Class::Blocked);
    assert_eq!(
        item_of(&after).next.as_deref(),
        Some(crate::domain::review_items::stopped_for_review(31).as_str())
    );
}
