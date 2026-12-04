//! User-flow P4 Task 7 (D5, D7, Rulings R16 to R18 and R23): the Research flow. Its session
//! ends on a report, the engine asks the REPORT card, and Make issues, Post as a comment and Done
//! act on it; the hand-off it replaced is gone.

use super::*;
use crate::domain::WriteOutcome;
use crate::domain::clean_up::Base;
use crate::domain::github::Opened;
use crate::domain::hold::NewIssue;
use crate::domain::log_purge::SessionLogs;
use crate::domain::research::{
    self, HAND_OFF_IS_RESEARCH, REPORT_MARKER, RESEARCH_DONE, RESEARCH_READING,
    RESEARCH_WAITS_FOR_GATE,
};
use crate::domain::rules::in_context_guarded;
use crate::domain::worker::Role;

const ITEM: &str = "acme-demo-15";

/// The report the session's last message holds, with its last line.
const REPORT: &str = "Question: Why does checkout fail for a saved card?\n\
Findings:\n\
- A card saved before the migration has no card id.\n\
- The checkout reads the missing id as null.\n\
Evidence:\n\
- src/cards/store.ts:88\n\
- npm test -- cards: 1 failed\n\
Next:\n\
- Backfill the card ids of old cards\n\
- Refuse a null card id at checkout\n\
- Add a test for an old card\n\
REPORT: done";

/// `state`'s acme-demo-15 on the Research flow (no copy of a code flow from an earlier start).
fn on_research(state: &mut HudState) {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(crate::domain::FlowId::research());
    item.flow_run = None;
}

/// acme-demo-15 on Research, its session running.
fn session_running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running_agent();
    on_research(&mut state);
    (state, inbox)
}

fn issue() -> IssueKey {
    issue_key("acme/demo", 15)
}

fn card_id() -> QuestionId {
    QuestionId::of_report(&item_id(ITEM))
}

/// The session's turn ended on [`REPORT`]: the REPORT card is asked.
fn reported() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = session_running();
    let patch = apply_at(&state, &inbox, &polled(ended_row(), REPORT, None)).unwrap();
    assert_eq!(patch.asked, vec![card_id()]);
    (patch.state.unwrap(), inbox)
}

/// The answer doc `answer` (with `ticked`) to the REPORT card as `state` asks it.
fn report_answer(state: &HudState, answer: &str, ticked: &[usize]) -> (InboxId, InboxDoc) {
    let asked = &state.questions[&card_id()];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": card_id().as_str(), "questionAskedAt": asked.asked_at(),
        "answer": answer, "ticked": ticked, "attachments": [], "at": NOW, "doneAt": null,
        "note": null
    }))
    .unwrap();
    (id("1793534400300-answer-r"), doc)
}

/// The answer `answer` (with `ticked`) taken, under the write guard when `guard`; the patch and
/// the inbox with the doc taken.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    answer: &str,
    ticked: &[usize],
    guard: bool,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = report_answer(state, answer, ticked);
    let mut inbox = inbox.clone();
    inbox.insert(doc_id.clone(), doc.clone());
    let taking = in_context_guarded(&now(), &[], guard, |ctx| {
        take(state, &inbox, &doc_id, &doc, ctx, BoardCommit::Landed)
    });
    let Some(Taking::Taken(patch)) = taking else {
        panic!("{taking:?}");
    };
    inbox.extend(patch.inbox.clone());
    (patch, inbox)
}

fn card(state: &HudState) -> &Question {
    &state.questions[&card_id()]
}

fn made_and_posted(state: &HudState) -> (Vec<Option<u64>>, bool) {
    match card(state) {
        Question::Report { made, posted, .. } => (made.clone(), *posted),
        other => panic!("a REPORT card: {other:?}"),
    }
}

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item_id(ITEM)]
        .history
        .values()
        .cloned()
        .collect()
}

/// The result of the issue of next step `index`, the loop's `last` or not (Ruling R24: each
/// issue's result lands as it comes).
fn issue_landed(index: usize, outcome: Result<Opened, String>, last: bool) -> WorkResult {
    result(
        START,
        WorkOutcome::IssueMade {
            item: item_id(ITEM),
            index,
            outcome,
            last,
        },
    )
}

/// Each of `made` landed in turn on `state`, the last one the loop's last: the last patch, its
/// state holding every one; none when the first commits nothing.
fn land_issues(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    made: Vec<(usize, Result<Opened, String>)>,
) -> Option<Patch> {
    let mut state = state.clone();
    let mut last = None;
    let count = made.len();
    for (k, (index, outcome)) in made.into_iter().enumerate() {
        let patch = apply_at(&state, inbox, &issue_landed(index, outcome, k + 1 == count))?;
        if let Some(next) = &patch.state {
            state = next.clone();
        }
        last = Some(patch);
    }
    last
}

/// The read of the repository's issues the engine's login made since the answer (R24).
fn found_landed(found: Result<Vec<(u32, String)>, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::IssuesFound {
            item: item_id(ITEM),
            found: found.map(|issues| {
                issues
                    .into_iter()
                    .map(|(number, body)| crate::domain::github::FoundIssue { number, body })
                    .collect()
            }),
        },
    )
}

fn comment_landed(outcome: Result<WriteOutcome, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::Commented {
            item: item_id(ITEM),
            number: 15,
            outcome,
        },
    )
}

fn read_landed(posted: Result<bool, String>) -> WorkResult {
    result(
        START,
        WorkOutcome::ReportRead {
            item: item_id(ITEM),
            posted,
        },
    )
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the result of one create, as the outcome carries it"
)]
fn sent(number: u32) -> Result<Opened, String> {
    Ok(Opened::Sent {
        id: format!("I_{number}"),
        number,
    })
}

/// The rated `todo` acme-demo-15 on Research, waiting on the read of its issue's comments, on a
/// batch waiting at its gate, or past its Yes (`passed`).
fn reading(passed: bool) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15), row("acme/demo", 16)]);
    for (item, hash) in [(ITEM, "h1"), ("acme-demo-16", "h2")] {
        let rated_item = state.items.get_mut(&item_id(item)).unwrap();
        *rated_item = rated(rated_item.clone(), "sonnet/high", "standard", Some(hash));
    }
    on_research(&mut state);
    state.items.get_mut(&item_id(ITEM)).unwrap().next = Some(RESEARCH_READING.to_owned());
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    if passed {
        gate_passed(&mut state, &mut inbox);
    }
    (state, inbox)
}

fn session_dispatch(patch: &Patch) -> bool {
    patch.work.iter().any(|work| {
        matches!(work, Work::Dispatch { item, kind: StartKind::Agent { role: Role::Cause }, .. }
            if item.as_str() == ITEM)
    })
}

/// A Research Item reads its issue's comments, then its session starts (an agent place, as an
/// Agent's start); the session's report asks the REPORT card `<item>-report`, built from the
/// Item: the text the engine posts (its marker last), nothing made, not posted.
#[test]
fn a_research_item_starts_a_session_and_asks_a_report_card() {
    let (state, inbox) = reading(false);
    let patch = apply_at(&state, &inbox, &read_landed(Ok(false))).unwrap();
    assert!(!session_dispatch(&patch));
    assert_eq!(
        patch.state.unwrap().items[&item_id(ITEM)].next.as_deref(),
        Some(RESEARCH_WAITS_FOR_GATE)
    );
    let (state, inbox) = reading(true);
    let patch = apply_at(&state, &inbox, &read_landed(Ok(false))).unwrap();
    assert!(session_dispatch(&patch), "{:?}", patch.work);

    let (next, _) = reported();

    let item = &next.items[&item_id(ITEM)];
    assert_eq!(item.next.as_deref(), Some(WAITS_FOR_ANSWER));
    assert_eq!(item.class, Class::Todo);
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
    assert!(lines(&next).contains(&research::REPORT_READY.to_owned()));
    let Question::Report {
        question,
        findings,
        evidence,
        next: steps,
        text,
        made,
        posted,
        ..
    } = card(&next)
    else {
        panic!("{:?}", card(&next));
    };
    assert_eq!(question, "Why does checkout fail for a saved card?");
    assert_eq!(findings.len(), 2);
    assert_eq!(
        evidence,
        &["src/cards/store.ts:88", "npm test -- cards: 1 failed"]
    );
    assert_eq!(steps.len(), 3);
    assert_eq!(
        (made.as_slice(), *posted),
        ([None, None, None].as_slice(), false)
    );
    assert!(text.ends_with(REPORT_MARKER), "{text}");
    assert!(
        text.contains("- Backfill the card ids of old cards"),
        "{text}"
    );
    // No second session while the card is open.
    assert!(
        !dispatches(
            &apply_at(
                &next,
                &BTreeMap::new(),
                &result(START, WorkOutcome::Settled)
            )
            .unwrap_or_default()
        )
        .contains(&ITEM)
    );
}

/// A report found already on the issue (its marker) makes the card's `posted` true; the
/// session still starts.
#[test]
fn a_report_on_the_issue_already_reads_as_posted() {
    let (state, inbox) = reading(true);
    let patch = apply_at(&state, &inbox, &read_landed(Ok(true))).unwrap();
    assert!(session_dispatch(&patch), "{:?}", patch.work);
    let mut next = patch.state.unwrap();
    assert!(next.items[&item_id(ITEM)].research.as_ref().unwrap().posted);
    assert!(lines(&next).contains(&"the report is on #15 already".to_owned()));
    next.items.get_mut(&item_id(ITEM)).unwrap().worker =
        Some(crate::domain::item::Worker::agent(Role::Cause));
    let qid = research::reported(
        &mut next,
        &item_id(ITEM),
        research::parse(REPORT).unwrap().unwrap(),
        &now(),
    )
    .unwrap();
    assert!(matches!(
        &next.questions[&qid],
        Question::Report { posted: true, .. }
    ));
}

/// D7: a Research Item gets no push, PR, Checks, review or QA work, from its start to its end:
/// a `READY:` its session prints is no commit to check, and every answer writes only its own.
#[test]
fn research_makes_no_push_pr_checks_review_or_qa_work() {
    let code_work = |patch: &Patch| {
        patch.work.iter().any(|work| {
            matches!(
                work,
                Work::Push { .. }
                    | Work::OpenPr { .. }
                    | Work::RunChecks { .. }
                    | Work::RunReview { .. }
                    | Work::Qa { .. }
            )
        })
    };
    let (state, inbox) = session_running();
    let ready = apply_at(&state, &inbox, &polled(ended_row(), "READY: 3f9a2c1", None)).unwrap();
    assert!(!code_work(&ready), "{:?}", ready.work);

    let (state, inbox) = reported();
    for (answer, ticked) in [
        ("Make issues", vec![0]),
        ("Post as a comment", vec![]),
        ("Done", vec![]),
    ] {
        let (patch, _) = answered(&state, &inbox, answer, &ticked, false);
        assert!(!code_work(&patch), "{answer}: {:?}", patch.work);
    }
}

/// R16, R23: Make issues makes one issue per ticked step (its title the step, its body the
/// question, the findings and the step's key); each made step's `made` is set, and the card is
/// asked again under the same id with a later `askedAt`. A step made already cannot be ticked.
#[test]
fn make_issues_creates_one_per_ticked_step() {
    let (state, inbox) = reported();
    let first = card(&state).asked_at().clone();

    let (patch, inbox) = answered(&state, &inbox, "Make issues", &[0, 2], false);

    let [Work::CreateIssues { item, issues }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(item.as_str(), ITEM);
    let titles: Vec<(usize, &str)> = issues
        .iter()
        .map(|(index, issue)| (*index, issue.title.as_str()))
        .collect();
    assert_eq!(
        titles,
        [
            (0, "Backfill the card ids of old cards"),
            (2, "Add a test for an old card")
        ]
    );
    let NewIssue { repo, body, .. } = &issues[0].1;
    assert_eq!(repo.as_str(), "acme/demo");
    assert!(
        body.starts_with("From the research of #15: Why does checkout fail"),
        "{body}"
    );
    assert!(
        body.ends_with("<!-- jarvis: research acme-demo-15 next 0 -->"),
        "{body}"
    );
    let making = patch.state.unwrap();
    assert!(
        !making.questions.contains_key(&card_id()),
        "the card closes"
    );
    assert_eq!(
        making.items[&item_id(ITEM)].next.as_deref(),
        Some("research: making 2 issues")
    );

    let landed = land_issues(&making, &inbox, vec![(0, sent(41)), (2, sent(43))]).unwrap();
    assert_eq!(landed.asked, vec![card_id()]);
    let asked = landed.state.unwrap();
    assert_eq!(
        made_and_posted(&asked),
        (vec![Some(41), None, Some(43)], false)
    );
    assert!(card(&asked).asked_at().epoch_millis() > first.epoch_millis());
    assert!(lines(&asked).contains(&"made issue #41 from next step 1".to_owned()));

    let (doc_id, again) = report_answer(&asked, "Make issues", &[0]);
    assert_eq!(
        research::answer_refusal(&asked, &BTreeMap::new(), &doc_id, &again).as_deref(),
        Some("next step 0 is made already: #41")
    );
    let (doc_id, none) = report_answer(&asked, "Make issues", &[]);
    assert!(research::answer_refusal(&asked, &BTreeMap::new(), &doc_id, &none).is_some());
    let (doc_id, twice) = report_answer(&asked, "Make issues", &[1, 1, 7]);
    assert_eq!(
        research::answer_refusal(&asked, &BTreeMap::new(), &doc_id, &twice).as_deref(),
        Some("next step 1 is ticked twice\nthe card has no next step 7")
    );
}

/// §10 rule 12: Post as a comment needs an issue; with one it posts exactly the card's `text`,
/// and once posted it cannot be posted again. A free answer and a clarify are refused (R17).
#[test]
fn post_as_a_comment_needs_an_issue() {
    let (state, inbox) = reported();
    let text = match card(&state) {
        Question::Report { text, .. } => text.clone(),
        other => panic!("{other:?}"),
    };
    let (patch, inbox) = answered(&state, &inbox, "Post as a comment", &[], false);
    assert_eq!(
        patch.work,
        vec![Work::Comment {
            item: item_id(ITEM),
            key: issue(),
            body: text,
        }]
    );
    let posting = patch.state.unwrap();
    let landed = apply_at(&posting, &inbox, &comment_landed(Ok(WriteOutcome::Sent))).unwrap();
    let posted = landed.state.unwrap();
    assert_eq!(made_and_posted(&posted), (vec![None, None, None], true));
    assert!(lines(&posted).contains(&"commented on #15".to_owned()));
    let (doc_id, again) = report_answer(&posted, "Post as a comment", &[]);
    assert_eq!(
        research::answer_refusal(&posted, &BTreeMap::new(), &doc_id, &again).as_deref(),
        Some("the report is on the issue already")
    );
    let (doc_id, free) = report_answer(&posted, "Ask the agent more", &[]);
    assert!(research::answer_refusal(&posted, &BTreeMap::new(), &doc_id, &free).is_some());

    // A request Item has no issue: Post as a comment is refused.
    let (mut no_issue, _) = reported();
    let item = no_issue.items.get_mut(&item_id(ITEM)).unwrap();
    item.n = crate::domain::ItemNumber::Text("req-1".to_owned());
    let (doc_id, post) = report_answer(&no_issue, "Post as a comment", &[]);
    assert_eq!(
        research::answer_refusal(&no_issue, &BTreeMap::new(), &doc_id, &post).as_deref(),
        Some("Post as a comment needs an issue: copy the report as text")
    );
}

/// Done ends the Item `done` with no PR, the card gone, and cleans up the session's worktree
/// against the clone's `HEAD` (D7: no KEEP card unless it holds a commit).
#[test]
fn done_ends_the_item_with_no_pr() {
    let (mut state, inbox) = reported();
    // The fixture's start named the Item's own worktree too; a Research Item has only its
    // session's.
    state.session_logs.clear();
    let name = WorkerName::new("gh-15-cause").unwrap();
    state.session_logs.push(SessionLogs {
        item: item_id(ITEM),
        host: None,
        repo: RepoName::new("acme/demo").unwrap(),
        name: name.to_string(),
        sessions: vec!["cause-session".to_owned()],
        ids: vec!["job-cause".to_owned()],
        cleaned_at: None,
        made_at: None,
        kept_at: None,
        branch: None,
        stages: Vec::new(),
    });

    let (patch, _) = answered(&state, &inbox, "Done", &[], false);

    assert_eq!(
        patch.work,
        vec![Work::CleanUp {
            item: item_id(ITEM),
            name,
            id: None,
            base: Base::CloneHead,
            force: false,
        }]
    );
    let next = patch.state.unwrap();
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.pr.as_ref(), item.next.as_deref()),
        (Class::Done, None, Some(RESEARCH_DONE))
    );
    assert!(!next.questions.contains_key(&card_id()));
}

/// A report with no findings says what it checked: its evidence.
#[test]
fn a_report_with_no_findings_says_what_it_checked() {
    let (state, inbox) = session_running();
    let text = "Question: Why is the export slow?\nFindings:\nEvidence:\n- src/export.ts\n\
        - npm run bench: 1.2 s\nNext:\nREPORT: done";

    let patch = apply_at(&state, &inbox, &polled(ended_row(), text, None)).unwrap();

    let next = patch.state.unwrap();
    let Question::Report { findings, .. } = card(&next) else {
        panic!();
    };
    assert_eq!(
        findings,
        &["Found nothing. It checked: src/export.ts; npm run bench: 1.2 s."]
    );
    // A report that checked nothing is no report: the Item blocks with the reason.
    let empty = "Question: Why?\nFindings:\nEvidence:\nNext:\nREPORT: done";
    let patch = apply_at(&state, &inbox, &polled(ended_row(), empty, None)).unwrap();
    let item = &patch.state.unwrap().items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (
            Class::Blocked,
            Some("research: the report has no findings and says nothing it checked")
        )
    );
}

/// D5: the hand-off rule's text a schema 8 store held is step R1's Your instructions, and the
/// session's prompt carries it.
#[test]
fn research_reads_the_migrated_hand_off_instructions() {
    let flow = crate::domain::flow::moved::flow_of_rows_as(
        &json!({"handOff": "Hand it to the payments team."}),
        &crate::domain::FlowId::research(),
    );
    let (state, _) = session_running();
    let item = &state.items[&item_id(ITEM)];
    let prompt = crate::domain::worker::agent_prompt(
        item,
        std::path::Path::new("/src/demo"),
        &flow,
        Role::Cause,
        &[],
        &[],
        None,
        None,
        &crate::domain::repo_setup::ResolvedSetup::defaults(),
    )
    .unwrap();
    assert!(
        prompt.contains("## Your instructions\n\nHand it to the payments team."),
        "{prompt}"
    );
    assert!(prompt.contains("REPORT: done"), "{prompt}");
}

/// D5: a hand-off Item whose cause Agent ran at the upgrade is blocked "hand-off is now
/// Research"; RETRY starts it as a Research session.
#[test]
fn a_migrated_blocked_hand_off_item_retries_as_research() {
    let (mut state, inbox) = session_running();
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.class = Class::Blocked;
    item.next = Some(HAND_OFF_IS_RESEARCH.to_owned());
    let stops = research::migrated_stops(&state).unwrap();
    assert!(
        matches!(stops.work.as_slice(), [Work::Stop { .. }]),
        "{:?}",
        stops.work
    );
    let blocked = stops.state.unwrap();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&blocked, &inbox, &doc_id, &retry);

    let starts = patch.work.iter().any(|work| {
        let work = match work {
            Work::Stop {
                then: Some(then), ..
            } => then.as_ref(),
            other => other,
        };
        matches!(
            work,
            Work::Dispatch {
                kind: StartKind::Agent { role: Role::Cause },
                ..
            }
        )
    });
    assert!(starts, "{:?}", patch.work);
}

/// The write guard: each write is a "would" line and changes neither `made` nor `posted`; the
/// card is asked again.
#[test]
fn under_the_guard_each_write_is_a_would_line() {
    let (state, inbox) = reported();
    let (patch, inbox) = answered(&state, &inbox, "Make issues", &[0, 1], true);
    let making = patch.state.unwrap();
    let landed = land_issues(
        &making,
        &inbox,
        vec![(0, Ok(Opened::Guarded)), (1, Ok(Opened::Guarded))],
    )
    .unwrap();
    let asked = landed.state.unwrap();
    assert_eq!(made_and_posted(&asked), (vec![None, None, None], false));
    assert!(lines(&asked).contains(&"would create 2 issues".to_owned()));

    let (patch, inbox) = answered(&asked, &inbox, "Post as a comment", &[], true);
    let posting = patch.state.unwrap();
    let landed = apply_at(&posting, &inbox, &comment_landed(Ok(WriteOutcome::Guarded))).unwrap();
    let asked = landed.state.unwrap();
    assert_eq!(made_and_posted(&asked), (vec![None, None, None], false));
    assert!(lines(&asked).contains(&"would comment on #15".to_owned()));
}

/// R23: a refused write asks the card again with `made` and `posted` unchanged for what failed;
/// a step made beside it keeps its number.
#[test]
fn a_refused_write_asks_the_card_again_unchanged() {
    let (state, inbox) = reported();
    let (patch, inbox) = answered(&state, &inbox, "Make issues", &[0, 1], false);
    let landed = land_issues(
        &patch.state.unwrap(),
        &inbox,
        vec![(0, sent(41)), (1, Err("403".to_owned()))],
    )
    .unwrap();
    let asked = landed.state.unwrap();
    assert_eq!(made_and_posted(&asked), (vec![Some(41), None, None], false));
    assert!(lines(&asked).contains(&"could not make the issue of next step 2: 403".to_owned()));

    let (patch, inbox) = answered(&asked, &inbox, "Post as a comment", &[], false);
    let landed = apply_at(
        &patch.state.unwrap(),
        &inbox,
        &comment_landed(Err("403".to_owned())),
    )
    .unwrap();
    let asked = landed.state.unwrap();
    assert_eq!(made_and_posted(&asked), (vec![Some(41), None, None], false));
    assert!(lines(&asked).contains(&"could not comment on #15: 403".to_owned()));
}

/// R23, once only: the same answer doc taken twice makes one write (the card it answered is
/// closed, so the second taking is superseded); a late result of no pending write is dropped.
#[test]
fn the_same_answer_twice_makes_one_write() {
    let (state, inbox) = reported();
    let (doc_id, doc) = report_answer(&state, "Make issues", &[0]);
    let (first, inbox) = answered(&state, &inbox, "Make issues", &[0], false);
    let making = first.state.unwrap();

    let again = in_context_guarded(&now(), &[], false, |ctx| {
        take(&making, &inbox, &doc_id, &doc, ctx, BoardCommit::Landed)
    });

    let Some(Taking::Taken(patch)) = again else {
        panic!("{again:?}");
    };
    assert_eq!(patch.work, Vec::new());
    let landed = land_issues(&making, &inbox, vec![(0, sent(41))])
        .unwrap()
        .state
        .unwrap();
    // A late result of no pending write commits nothing.
    assert_eq!(
        land_issues(&landed, &inbox, vec![(0, sent(42))]).and_then(|patch| patch.state),
        None
    );
    assert_eq!(made_and_posted(&landed).0, vec![Some(41), None, None]);
}

/// R23, once only: a restart between the answer and the result. The comment is never posted
/// on a guess: the issue's comments are read for the marker, and only a comment not there is
/// posted, once. An issue create is never sent again: the card is asked again with a line that
/// names the steps to look for on GitHub.
#[test]
fn a_restart_between_the_answer_and_the_result_writes_once() {
    let (state, inbox) = reported();
    let (patch, inbox) = answered(&state, &inbox, "Post as a comment", &[], false);
    let posting = patch.state.unwrap();

    let lost = research::lost(&posting).unwrap();
    assert_eq!(
        lost.work,
        vec![Work::ReadReport {
            item: item_id(ITEM),
            key: issue(),
        }]
    );
    let reading = posting.clone();
    let found = apply_at(&reading, &inbox, &read_landed(Ok(true))).unwrap();
    assert!(found.work.is_empty(), "{:?}", found.work);
    assert_eq!(
        made_and_posted(&found.state.unwrap()),
        (vec![None, None, None], true)
    );
    let missing = apply_at(&reading, &inbox, &read_landed(Ok(false))).unwrap();
    assert_eq!(
        missing
            .work
            .iter()
            .filter(|work| matches!(work, Work::Comment { .. }))
            .count(),
        1
    );

    // Make issues: the restart reads the repository's issues the engine's login made since the
    // answer (R24); with none of them found, both are made, once.
    let (patch, _) = answered(&state, &inbox, "Make issues", &[0, 2], false);
    let making = patch.state.unwrap();
    let lost = research::lost(&making).unwrap();
    let [Work::FindIssues { item, repo, since }] = lost.work.as_slice() else {
        panic!("{:?}", lost.work);
    };
    assert_eq!((item.as_str(), repo.as_str()), (ITEM, "acme/demo"));
    assert_eq!(since, &now());
    let reading = making.clone();
    let none = apply_at(&reading, &inbox, &found_landed(Ok(Vec::new()))).unwrap();
    let [Work::CreateIssues { issues, .. }] = none.work.as_slice() else {
        panic!("{:?}", none.work);
    };
    assert_eq!(
        issues.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        [0, 2]
    );
}

/// R24: a restart after one of two issues was made makes only the second; an issue the read
/// finds by its key line fills `made` and is never made again.
#[test]
fn a_restart_after_one_of_two_issues_makes_only_the_second() {
    let (state, inbox) = reported();
    let (patch, inbox) = answered(&state, &inbox, "Make issues", &[0, 1], false);
    let making = patch.state.unwrap();
    // Issue 0 landed; the engine died before issue 1's result.
    let first = apply_at(&making, &inbox, &issue_landed(0, sent(41), false))
        .unwrap()
        .state
        .unwrap();
    let lost = research::lost(&first).unwrap();
    assert!(
        matches!(lost.work.as_slice(), [Work::FindIssues { .. }]),
        "{:?}",
        lost.work
    );
    let reading = first.clone();

    // Issue 1 was not made: only it is sent.
    let missing = apply_at(&reading, &inbox, &found_landed(Ok(Vec::new()))).unwrap();
    let [Work::CreateIssues { issues, .. }] = missing.work.as_slice() else {
        panic!("{:?}", missing.work);
    };
    assert_eq!(
        issues.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        [1]
    );

    // Issue 1 was made before the crash: the read finds its key and nothing is sent.
    let key = research::issue_key_line(&item_id(ITEM), 1);
    let found = apply_at(
        &reading,
        &inbox,
        &found_landed(Ok(vec![
            (41, research::issue_key_line(&item_id(ITEM), 0)),
            (42, "An issue of someone else's.".to_owned()),
            (43, format!("From the research of #15.\n\n{key}")),
        ])),
    )
    .unwrap();
    assert!(
        !found
            .work
            .iter()
            .any(|work| matches!(work, Work::CreateIssues { .. })),
        "{:?}",
        found.work
    );
    assert_eq!(found.asked, vec![card_id()]);
    let asked = found.state.unwrap();
    assert_eq!(
        made_and_posted(&asked),
        (vec![Some(41), Some(43), None], false)
    );
    assert!(research::lost(&asked).is_none(), "nothing pending is left");
}

/// R24: each issue's result is kept as it lands, so a crash in the middle of the loop keeps the
/// numbers already made; the card waits for the loop's last result.
#[test]
fn a_crash_in_the_middle_of_the_loop_keeps_the_first_number() {
    let (state, inbox) = reported();
    let (patch, inbox) = answered(&state, &inbox, "Make issues", &[0, 1], false);
    let making = patch.state.unwrap();

    let first = apply_at(&making, &inbox, &issue_landed(0, sent(41), false)).unwrap();

    assert!(first.asked.is_empty(), "the card waits for the last result");
    let stored = first.state.unwrap();
    let research = stored.items[&item_id(ITEM)].research.clone().unwrap();
    assert_eq!(research.made, vec![Some(41), None, None]);
    assert!(matches!(
        research.pending,
        Some(research::ResearchWrite::Issues(ref write)) if write.ticked == [1]
    ));
}

/// Task 4's carry: step R1 set to Ask me asks its card before the session starts.
#[test]
fn ask_me_on_investigate_asks_before_the_session() {
    let (state, mut inbox) = reading(true);
    super::flow_steps::set_step(
        &mut inbox,
        "research",
        "investigate",
        &json!({"decides": "askMe"}),
    );

    let patch = apply_at(&state, &inbox, &read_landed(Ok(false))).unwrap();

    assert!(!session_dispatch(&patch), "{:?}", patch.work);
    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked);
    };
    assert!(qid.as_str().starts_with("acme-demo-15-ask-R1-"), "{qid:?}");
}

/// A change to Research on a rated `todo` Item reads its issue's comments first, as a rating
/// does, so a report already posted is never posted twice.
#[test]
fn a_change_to_research_reads_the_issues_comments_first() {
    let (mut state, inbox) = reading(false);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = None;
    item.next = None;
    let (doc_id, _) = command("changeFlow", Some(ITEM));
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "command", "type": "changeFlow", "item": ITEM, "flow": "research",
        "at": NOW, "doneAt": null, "note": null
    }))
    .unwrap();

    let patch = taken_patch(&state, &inbox, &doc_id, &doc);

    assert_eq!(note_of_any(&patch.inbox[&doc_id]), None);
    assert_eq!(
        patch.work,
        vec![Work::ReadReport {
            item: item_id(ITEM),
            key: issue(),
        }]
    );
    let changed = &patch.state.unwrap().items[&item_id(ITEM)];
    assert_eq!(changed.next.as_deref(), Some(RESEARCH_READING));
}

/// A failed read holds the Item; `retry` reads again, one in flight only noted.
#[test]
fn a_failed_read_holds_the_item_and_retry_reads_again() {
    let (state, inbox) = reading(true);
    let failed = apply_at(&state, &inbox, &read_landed(Err("502".to_owned())))
        .unwrap()
        .state
        .unwrap();
    let line = "could not read #15's comments: 502";
    assert_eq!(failed.items[&item_id(ITEM)].next.as_deref(), Some(line));
    let (doc_id, retry) = command("retry", Some(ITEM));
    let patch = taken_patch(&failed, &inbox, &doc_id, &retry);
    assert_eq!(
        patch.work,
        vec![Work::ReadReport {
            item: item_id(ITEM),
            key: issue(),
        }]
    );
}

/// I2 (R21, D7): a user's copy `f1` of Research is Research by its kind, not by the id: before
/// its first start the dispatch starts its session, and no Push, PR, Checks, Review or QA work
/// is made.
#[test]
fn a_user_copy_of_research_starts_a_session_before_its_first_start() {
    let (mut state, mut inbox) = reading(true);
    let doc_id = id("1793534400000-flows-f");
    inbox.insert(
        doc_id,
        serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
            "layer": {"flows": {"f1": {"name": "Deep dive", "kind": "research", "steps": {}}}},
            "restores": null, "imported": false, "at": "2026-11-01T09:00:00.000Z",
            "doneAt": "2026-11-01T09:00:00.000Z", "note": null}))
        .unwrap(),
    );
    state.items.get_mut(&item_id(ITEM)).unwrap().flow =
        Some(crate::domain::FlowId::new("f1").unwrap());

    let patch = apply_at(&state, &inbox, &read_landed(Ok(false))).unwrap();

    assert!(session_dispatch(&patch), "{:?}", patch.work);
    assert!(
        !patch
            .work
            .iter()
            .filter(|work| work.item() == Some(&item_id(ITEM)))
            .any(|work| matches!(
                work,
                Work::Push { .. }
                    | Work::OpenPr { .. }
                    | Work::RunChecks { .. }
                    | Work::RunReview { .. }
                    | Work::Qa { .. }
                    | Work::Dispatch {
                        kind: StartKind::First,
                        ..
                    }
            )),
        "{:?}",
        patch.work
    );
}

/// I3: a `retry` while a write of the REPORT card is in flight is refused with a note; the
/// pending write and `made` stay, and no session starts again.
#[test]
fn a_retry_while_a_write_is_in_flight_is_refused() {
    let (state, inbox) = reported();
    let (patch, inbox) = answered(&state, &inbox, "Make issues", &[0, 1], false);
    let making = patch.state.unwrap();
    let (doc_id, retry) = command("retry", Some(ITEM));

    let patch = taken_patch(&making, &inbox, &doc_id, &retry);

    assert_eq!(
        note_of_any(&patch.inbox[&doc_id]),
        Some(crate::domain::commands::WRITE_IN_FLIGHT)
    );
    assert!(patch.work.is_empty(), "{:?}", patch.work);
    let research = patch.state.as_ref().unwrap_or(&making).items[&item_id(ITEM)]
        .research
        .clone()
        .unwrap();
    assert!(research.pending.is_some());
    assert_eq!(research.made, vec![None, None, None]);
}

/// I3: a restart while paused leaves a write the pause still holds alone: its record stays, and
/// Resume sends it.
#[test]
fn a_restart_while_paused_keeps_a_held_write() {
    let (state, inbox) = reported();
    let (patch, _) = answered(&state, &inbox, "Make issues", &[0], false);
    let mut making = patch.state.unwrap();
    making.workspace.paused = Some(crate::domain::Paused {
        at: now(),
        held: patch.work.clone(),
        before: BTreeMap::new(),
    });

    assert_eq!(research::lost(&making), None);
}

/// m2: Make issues on an Item whose repository is no `owner/name` is refused, never an empty
/// create.
#[test]
fn make_issues_with_no_repository_is_refused() {
    let (mut state, _) = reported();
    state.items.get_mut(&item_id(ITEM)).unwrap().repo = "nowhere".to_owned();
    let (doc_id, doc) = report_answer(&state, "Make issues", &[0]);
    assert!(
        research::answer_refusal(&state, &BTreeMap::new(), &doc_id, &doc).is_some(),
        "an Item with no repository makes no issue"
    );
}
