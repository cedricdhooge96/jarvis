//! User-flow P4 Task 8 (D6, D7, board 5.7, Rulings R15, R17, R19, R22, R25): the Brainstorm
//! flow. Its session asks one question at a time, lays out approaches and writes a short design;
//! the DESIGN card's next steps make issues or start a Feature flow, and a change goes back to
//! the session.

use super::*;
use crate::domain::allow_list::SessionPermissions;
use crate::domain::brainstorm::{
    self, BRAINSTORM_DONE, FIELDS, MAKE_ISSUES, NEXT, START_A_FEATURE_FLOW,
};
use crate::domain::cli_agent::{CliAgent, SessionLock};
use crate::domain::github::Opened;
use crate::domain::repo_setup::ResolvedSetup;
use crate::domain::rules::in_context_guarded;
use crate::domain::worker::{Role, resume_argv, start_argv};

const ITEM: &str = "acme-demo-15";

const QUESTION_TURN: &str = "I read the export code first.\n\n\
QUESTION: Who waits for an export today?\n\
- A person at the screen | recommended\n\
- A nightly job";

const APPROACHES_TURN: &str = "APPROACHES: Which approach?\n\
- Stream the rows | Fast to build. The query stays slow for big lists. | recommended\n\
- Add an index, then stream | Fastest export. Needs a migration.\n\
- Export in the background | No waiting at the screen. More parts to build.";

const DESIGN_TURN: &str = "DESIGN:\n\
Goal: An export of 10,000 orders takes under 5 seconds.\n\
Approach: Add an index on created_at. Stream the rows to the file.\n\
Parts:\n\
- One migration\n\
- The export endpoint\n\
- A progress line on the button\n\
Not doing: Background exports. New file formats.\n\
Open points: The index on the live database: run it at night?";

/// `state`'s acme-demo-15 on the Brainstorm flow (no copy of a code flow from an earlier start).
fn on_brainstorm(state: &mut HudState) {
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    item.flow = Some(crate::domain::FlowId::brainstorm());
    item.flow_run = None;
}

/// acme-demo-15 on Brainstorm, its session running.
fn session_running() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, inbox) = running();
    on_brainstorm(&mut state);
    state
        .items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .role = Some(Role::Brainstorm);
    (state, inbox)
}

/// The session's turn ended on `text`.
fn turn(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, text: &str) -> Patch {
    apply_at(state, inbox, &polled(ended_row(), text, None)).unwrap()
}

fn design_id() -> QuestionId {
    QuestionId::of_design(&item_id(ITEM))
}

/// The session's turn ended on [`DESIGN_TURN`]: the DESIGN card is asked.
fn designed() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = session_running();
    let patch = turn(&state, &inbox, DESIGN_TURN);
    assert_eq!(patch.asked, vec![design_id()], "{patch:?}");
    (patch.state.unwrap(), inbox)
}

/// The answer `answer` (a clarify when `clarify`) to the card `qid` as `state` asks it.
fn answer_doc(
    state: &HudState,
    qid: &QuestionId,
    answer: &str,
    clarify: bool,
) -> (InboxId, InboxDoc) {
    let asked = &state.questions[qid];
    let doc: InboxDoc = serde_json::from_value(json!({
        "kind": "answer", "question": qid.as_str(), "questionAskedAt": asked.asked_at(),
        "answer": answer, "clarify": clarify, "attachments": [], "at": NOW, "doneAt": null,
        "note": null
    }))
    .unwrap();
    (id("1793534400300-answer-b"), doc)
}

/// The answer `answer` to card `qid` taken (under the write guard when `guard`): the patch and
/// the inbox with the doc in it, as the patch left it.
fn answered(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    qid: &QuestionId,
    answer: &str,
    guard: bool,
) -> (Patch, BTreeMap<InboxId, InboxDoc>) {
    let (doc_id, doc) = answer_doc(state, qid, answer, false);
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

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item_id(ITEM)]
        .history
        .values()
        .cloned()
        .collect()
}

/// The one `choice` the patch asked, with its id.
fn asked_choice(patch: &Patch) -> (QuestionId, Question) {
    let [qid] = patch.asked.as_slice() else {
        panic!("one card: {:?}", patch.asked);
    };
    (
        qid.clone(),
        patch.state.as_ref().unwrap().questions[qid].clone(),
    )
}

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

/// Any push, PR, Checks, review or QA work, or a start of a Worker, for the Item (D7).
fn code_work(patch: &Patch) -> bool {
    patch
        .work
        .iter()
        .filter(|work| work.item() == Some(&item_id(ITEM)))
        .any(|work| {
            matches!(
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
            )
        })
}

fn session_dispatch(patch: &Patch) -> bool {
    patch.work.iter().any(|work| {
        matches!(work, Work::Dispatch { item, kind: StartKind::Agent { role: Role::Brainstorm }, .. }
            if item.as_str() == ITEM)
    })
}

/// No session starts again on `state` (a Settled pass of the dispatch).
fn no_second_session(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    let patch = apply_at(state, inbox, &result(START, WorkOutcome::Settled)).unwrap_or_default();
    assert!(!dispatches(&patch).contains(&ITEM), "{:?}", patch.work);
}

/// A rated `todo` acme-demo-15 on `flow` past the gate: the dispatch's next pass starts it.
fn ready_on(
    flow: &str,
    inbox_more: Vec<(InboxId, InboxDoc)>,
) -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (mut state, mut inbox) = on_board(vec![row("acme/demo", 15)]);
    let item = state.items.get_mut(&item_id(ITEM)).unwrap();
    *item = rated(item.clone(), "sonnet/high", "standard", Some("h1"));
    item.flow = Some(crate::domain::FlowId::new(flow).unwrap());
    item.flow_run = None;
    state.workspace.last_mut().unwrap().state = BatchState::Open;
    gate_passed(&mut state, &mut inbox);
    inbox.extend(inbox_more);
    (state, inbox)
}

/// B1: the session's turn that ends on a `QUESTION:` block asks one `choice` (its answers as
/// options, the recommended one), and the Item waits for the answer; the session is done and no
/// second session starts. A later question replaces an open one: one card at a time.
#[test]
fn brainstorm_asks_one_question_at_a_time() {
    let (state, inbox) = session_running();

    let patch = turn(&state, &inbox, QUESTION_TURN);

    let (first, card) = asked_choice(&patch);
    let Question::Choice {
        question,
        options,
        recommended,
        notes,
        ..
    } = &card
    else {
        panic!("{card:?}");
    };
    assert_eq!(question, "Who waits for an export today?");
    assert_eq!(options, &["A person at the screen", "A nightly job"]);
    assert_eq!(recommended.as_deref(), Some("A person at the screen"));
    assert_eq!(notes, &None, "notes are the approaches card's only");
    let next = patch.state.unwrap();
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
    assert_eq!(worker_of(&next, ITEM).state, WorkerState::Done);
    no_second_session(&next, &inbox);

    // The answer's resume runs a new turn: the session works, then ends on the next question.
    let mut next = next;
    next.items
        .get_mut(&item_id(ITEM))
        .unwrap()
        .worker
        .as_mut()
        .unwrap()
        .state = WorkerState::Working;
    let again = turn(
        &next,
        &inbox,
        "QUESTION: How many rows is a big export?\n- 10,000\n- 1,000,000 | recommended",
    );
    let (second, _) = asked_choice(&again);
    let after = again.state.unwrap();
    assert!(!after.questions.contains_key(&first), "the open card goes");
    let open: Vec<&QuestionId> = after
        .questions
        .iter()
        .filter(|(_, question)| brainstorm::is_card(question))
        .map(|(qid, _)| qid)
        .collect();
    assert_eq!(open, vec![&second]);
}

/// B2, Ruling R19: an `APPROACHES:` turn asks a `choice` whose options are the approach names
/// only, its notes parallel in `notes`, and the recommended name.
#[test]
fn approaches_become_a_choice_with_recommended() {
    let (state, inbox) = session_running();

    let patch = turn(&state, &inbox, APPROACHES_TURN);

    let (_, card) = asked_choice(&patch);
    let Question::Choice {
        question,
        options,
        recommended,
        notes: Some(notes),
        ..
    } = &card
    else {
        panic!("{card:?}");
    };
    assert_eq!(question, "Which approach?");
    assert_eq!(
        options,
        &[
            "Stream the rows",
            "Add an index, then stream",
            "Export in the background"
        ]
    );
    assert_eq!(notes.len(), options.len());
    assert_eq!(notes[1], "Fastest export. Needs a migration.");
    assert_eq!(recommended.as_deref(), Some("Stream the rows"));
    // An approaches block with no recommended one is no card: the Item blocks with the reason.
    let unmarked = "APPROACHES: Which?\n- A | one\n- B | two";
    let item = &turn(&state, &inbox, unmarked).state.unwrap().items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.next.as_deref()),
        (
            Class::Blocked,
            Some("brainstorm: the approaches recommend exactly one")
        )
    );
}

/// B3, Ruling R15: a `DESIGN:` turn asks the DESIGN card `<item>-design`: the five fields in
/// order (Parts one entry per line), its word count and the engine's next steps.
#[test]
fn the_design_card_has_five_fields() {
    let (next, inbox) = designed();

    let Question::Design {
        item,
        fields,
        words,
        next: steps,
        ..
    } = &next.questions[&design_id()]
    else {
        panic!("{:?}", next.questions[&design_id()]);
    };
    assert_eq!(item.as_ref(), Some(&item_id(ITEM)));
    let names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, FIELDS);
    assert_eq!(
        fields[2].1,
        "One migration\nThe export endpoint\nA progress line on the button"
    );
    assert_eq!(*words, 46);
    assert_eq!(steps, &NEXT);
    assert_eq!(
        next.items[&item_id(ITEM)].next.as_deref(),
        Some(WAITS_FOR_ANSWER)
    );
    assert!(lines(&next).contains(&brainstorm::DESIGN_READY.to_owned()));
    no_second_session(&next, &inbox);
    // A design with no Parts is no card.
    let (state, inbox) = session_running();
    let partless = "DESIGN:\nGoal: g\nApproach: a\nNot doing: n\nOpen points: none";
    let item = &turn(&state, &inbox, partless).state.unwrap().items[&item_id(ITEM)];
    assert_eq!(
        item.next.as_deref(),
        Some("brainstorm: the design has no Parts")
    );
}

/// R15: Start a Feature flow approves the design and makes a new loose request Item on Feature
/// whose request text is the design; the Brainstorm Item is done with no PR, its card gone.
#[test]
fn start_a_feature_flow_approves_and_makes_a_loose_feature_item() {
    let (state, inbox) = designed();

    let (patch, _) = answered(&state, &inbox, &design_id(), START_A_FEATURE_FLOW, false);

    assert!(!code_work(&patch), "{:?}", patch.work);
    let next = patch.state.clone().unwrap();
    let new: Vec<(&ItemId, &crate::domain::Item)> = next
        .items
        .iter()
        .filter(|(id, _)| !state.items.contains_key(*id))
        .collect();
    let [(new_id, new)] = new.as_slice() else {
        panic!("one new Item: {new:?}");
    };
    assert_eq!(new_id.as_str(), "acme-demo-req-1");
    assert_eq!(new.batch, None, "loose");
    assert_eq!(new.class, Class::Todo);
    assert_eq!(new.flow, Some(crate::domain::FlowId::feature()));
    let text = new.request_text.as_deref().unwrap();
    assert!(
        text.starts_with("Goal: An export of 10,000 orders"),
        "{text}"
    );
    assert!(text.contains("- The export endpoint"), "{text}");
    assert!(
        patch
            .work
            .iter()
            .any(|work| matches!(work, Work::Rate { item, .. } if item == *new_id)),
        "the new Item is rated: {:?}",
        patch.work
    );
    let item = &next.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.pr.as_ref(), item.next.as_deref()),
        (Class::Done, None, Some(BRAINSTORM_DONE))
    );
    assert!(!next.questions.contains_key(&design_id()));
}

/// R25: Make issues approves the design and makes one issue per part (its title the part, its
/// body the design and the part's key line); once every part has its issue the Item is done.
/// A part refused asks the card again, and a second Make issues makes only the rest.
#[test]
fn make_issues_approves_and_creates_them() {
    let (state, inbox) = designed();

    let (patch, inbox) = answered(&state, &inbox, &design_id(), MAKE_ISSUES, false);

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
            (0, "One migration"),
            (1, "The export endpoint"),
            (2, "A progress line on the button")
        ]
    );
    let body = &issues[1].1.body;
    assert!(
        body.starts_with("From the brainstorm of #15: An export"),
        "{body}"
    );
    assert!(
        body.ends_with("<!-- jarvis: brainstorm acme-demo-15 part 1 -->"),
        "{body}"
    );
    let making = patch.state.unwrap();
    assert!(
        !making.questions.contains_key(&design_id()),
        "the card closes"
    );
    assert_eq!(
        making.items[&item_id(ITEM)].next.as_deref(),
        Some("brainstorm: making 3 issues")
    );

    // One refused: the card is asked again, the made parts kept.
    let first = apply_at(&making, &inbox, &issue_landed(0, sent(41), false)).unwrap();
    let second = apply_at(
        first.state.as_ref().unwrap(),
        &inbox,
        &issue_landed(1, Err("422".to_owned()), false),
    )
    .unwrap();
    let last = apply_at(
        second.state.as_ref().unwrap(),
        &inbox,
        &issue_landed(2, sent(43), true),
    )
    .unwrap();
    assert_eq!(last.asked, vec![design_id()]);
    let again = last.state.unwrap();
    assert_eq!(again.items[&item_id(ITEM)].class, Class::Todo);
    assert!(lines(&again).contains(&"made issue #41 from part 1".to_owned()));
    assert!(lines(&again).contains(&"could not make the issue of part 2: 422".to_owned()));

    let (patch, inbox) = answered(&again, &inbox, &design_id(), MAKE_ISSUES, false);
    let [Work::CreateIssues { issues, .. }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(
        issues.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        [1]
    );
    let landed = apply_at(
        patch.state.as_ref().unwrap(),
        &inbox,
        &issue_landed(1, sent(42), true),
    )
    .unwrap();
    assert!(!code_work(&landed), "{:?}", landed.work);
    let done = landed.state.unwrap();
    let item = &done.items[&item_id(ITEM)];
    assert_eq!(
        (item.class, item.pr.as_ref(), item.next.as_deref()),
        (Class::Done, None, Some(BRAINSTORM_DONE))
    );
}

/// R15: any other text on the DESIGN card is a change: it stays queued for the session and goes
/// back to it as a resume. `Approve`, an empty answer and a clarify are refused (R15, R17).
#[test]
fn change_sends_the_text_back() {
    let (state, inbox) = designed();
    for (answer, clarify) in [("Approve", false), ("  ", false), ("Make issues", true)] {
        let (doc_id, doc) = answer_doc(&state, &design_id(), answer, clarify);
        assert!(
            brainstorm::answer_refusal(&state, &inbox, &doc_id, &doc).is_some(),
            "{answer:?} clarify {clarify}"
        );
    }
    let (doc_id, change) = answer_doc(&state, &design_id(), "Also export to CSV.", false);
    assert_eq!(
        brainstorm::answer_refusal(&state, &inbox, &doc_id, &change),
        None
    );

    let (patch, inbox) = answered(&state, &inbox, &design_id(), "Also export to CSV.", false);

    assert!(
        patch.inbox.is_empty(),
        "the change stays queued: {:?}",
        patch.inbox
    );
    assert_eq!(
        patch.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
    assert_eq!(
        crate::domain::relay::queued(&state, &inbox, &item_id(ITEM)).len(),
        1
    );
    // The tail read delivers it: one resume of the session carries the change (the run side
    // quotes it as the user's words, `relay::words_of`).
    let delivered = turn(&state, &inbox, DESIGN_TURN);
    let docs = delivered
        .work
        .iter()
        .find_map(|work| match work {
            Work::Resume { docs, .. } => Some(docs.clone()),
            Work::Stop { then, .. } => match then.as_deref() {
                Some(Work::Resume { docs, .. }) => Some(docs.clone()),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or_else(|| panic!("no resume: {:?}", delivered.work));
    assert_eq!(docs, vec![doc_id.clone()]);
    let words = crate::domain::relay::words_of(&inbox[&doc_id], &state).unwrap();
    assert!(
        matches!(&words, crate::domain::relay::Words::Answer { answer, .. } if answer == "Also export to CSV."),
        "{words:?}"
    );
}

/// D7: a Brainstorm Item gets no push, PR, Checks, review or QA work: a `READY:` its session
/// prints is no commit to check, and neither next step writes code.
#[test]
fn brainstorm_makes_no_code_work() {
    let (state, inbox) = session_running();
    let ready = turn(&state, &inbox, "READY: 3f9a2c1");
    assert!(!code_work(&ready), "{:?}", ready.work);

    let (state, inbox) = designed();
    for answer in NEXT {
        let (patch, _) = answered(&state, &inbox, &design_id(), answer, false);
        assert!(!code_work(&patch), "{answer}: {:?}", patch.work);
    }
}

/// D7, C1: every start and every resume of a Brainstorm session denies `Edit`, `Write` and
/// `NotebookEdit` beside the session lock's rules; any other session does not.
#[test]
fn a_brainstorm_session_denies_edits() {
    let deny_of = |argv: &[String]| -> Vec<String> {
        let at = argv.iter().position(|arg| arg == "--settings").unwrap();
        let settings: serde_json::Value = serde_json::from_str(&argv[at + 1]).unwrap();
        settings["permissions"]["deny"]
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| rule.as_str().unwrap().to_owned())
            .collect()
    };
    let lock = SessionLock::on_host(std::path::Path::new("/home/u"));
    let setup = ResolvedSetup::defaults();
    let name = crate::domain::worker::WorkerName::new("gh-15-brainstorm").unwrap();
    let tier = crate::domain::routing::Tier::new(
        crate::domain::routing::ModelClass::C3,
        crate::domain::routing::Effort::Medium,
    );
    let session = SessionPermissions::of_session(&setup, Some(Role::Brainstorm));
    let start = start_argv(&name, tier, CliAgent::Claude, &lock, &session);
    let resume = resume_argv(
        "sess-1",
        &name,
        Some(tier),
        CliAgent::Claude,
        &lock,
        &session,
    )
    .unwrap();
    for argv in [&start, &resume] {
        let deny = deny_of(argv);
        for rule in ["Edit", "Write", "NotebookEdit", "Bash(git push:*)"] {
            assert!(deny.iter().any(|d| d == rule), "{rule} in {deny:?}");
        }
    }
    let research = SessionPermissions::of_session(&setup, Some(Role::Cause));
    let cause = start_argv(&name, tier, CliAgent::Claude, &lock, &research);
    assert!(!deny_of(&cause).iter().any(|d| d == "Edit"));
}

/// R21: a user's copy `f1` of Brainstorm is Brainstorm by its kind: past the gate the dispatch
/// starts its session (with no Ask me card before it: B1's "You" is the question cards), never a
/// Worker.
#[test]
fn a_user_copy_of_brainstorm_starts_a_session() {
    let flows: InboxDoc = serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
        "layer": {"flows": {"f1": {"name": "Idea", "kind": "brainstorm", "steps": {}}}},
        "restores": null, "imported": false, "at": "2026-11-01T09:00:00.000Z",
        "doneAt": "2026-11-01T09:00:00.000Z", "note": null}))
    .unwrap();
    for flow in ["brainstorm", "f1"] {
        let (state, inbox) = ready_on(flow, vec![(id("1793534400000-flows-f"), flows.clone())]);

        let patch = apply_at(&state, &inbox, &result(START, WorkOutcome::Settled)).unwrap();

        assert!(session_dispatch(&patch), "{flow}: {:?}", patch.work);
        assert!(!code_work(&patch), "{flow}: {:?}", patch.work);
        assert!(
            patch.asked.is_empty(),
            "{flow}: no Ask me card: {:?}",
            patch.asked
        );
    }
}

/// R22: an issue Item's session takes the issue's text as its subject; a request Item's, its
/// words. The prompt asks for approaches only while B2 is on.
#[test]
fn the_session_prompt_names_its_subject() {
    let (state, inbox) = session_running();
    let item = &state.items[&item_id(ITEM)];
    let flow = crate::domain::flow::of_item(&state, &inbox, item);
    let fence = crate::domain::routing::FenceId::from_bytes([0xf0; 8]);
    let issue = crate::domain::worker::IssueData {
        facts: r#"{"title":"Faster exports","body":"Exports are slow."}"#,
        pr: None,
        fence: &fence,
    };
    let clone = std::path::Path::new("/home/me/src/demo");

    let prompt = crate::domain::worker::agent_prompt(
        item,
        clone,
        &flow,
        Role::Brainstorm,
        &[],
        &[],
        None,
        Some(&issue),
        &crate::domain::repo_setup::ResolvedSetup::defaults(),
    )
    .unwrap();

    assert!(prompt.contains("Exports are slow."), "{prompt}");
    assert!(prompt.contains("APPROACHES: Which approach?"), "{prompt}");
    let mut request = item.clone();
    request.n = crate::domain::ItemNumber::Text("req-3".to_owned());
    request.title = "Make the export fast".to_owned();
    let prompt = crate::domain::worker::agent_prompt(
        &request,
        clone,
        &flow,
        Role::Brainstorm,
        &[],
        &[],
        None,
        None,
        &crate::domain::repo_setup::ResolvedSetup::defaults(),
    )
    .unwrap();
    assert!(prompt.contains("Make the export fast"), "{prompt}");
}

/// R24, R25: a restart with a Make issues in flight reads the issues made since the answer and
/// makes only the parts no found issue holds (its key line).
#[test]
fn a_restart_finds_the_issues_made_before_it_makes_the_rest() {
    let (state, inbox) = designed();
    let (patch, inbox) = answered(&state, &inbox, &design_id(), MAKE_ISSUES, false);
    let making = patch.state.unwrap();

    let lost = brainstorm::lost(&making).unwrap();
    assert!(
        matches!(lost.work.as_slice(), [Work::FindIssues { item, .. }] if item.as_str() == ITEM),
        "{:?}",
        lost.work
    );
    let found = result(
        START,
        WorkOutcome::IssuesFound {
            item: item_id(ITEM),
            found: Ok(vec![crate::domain::github::FoundIssue {
                number: 41,
                body: "From the brainstorm\n\n<!-- jarvis: brainstorm acme-demo-15 part 0 -->"
                    .to_owned(),
            }]),
        },
    );
    let patch = apply_at(&making, &inbox, &found).unwrap();
    let [Work::CreateIssues { issues, .. }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(
        issues.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(lines(patch.state.as_ref().unwrap()).contains(&"found issue #41 of part 1".to_owned()));
}

/// A loose Brainstorm Item (Brainstorm words make one) takes its answers with no live batch:
/// the answer to its question is queued for the session.
#[test]
fn a_loose_items_answer_goes_to_its_session() {
    let (mut state, inbox) = session_running();
    let patch = turn(&state, &inbox, QUESTION_TURN);
    let (qid, _) = asked_choice(&patch);
    state = patch.state.unwrap();
    state.items.get_mut(&item_id(ITEM)).unwrap().batch = None;
    state.workspace.last_mut().unwrap().state = BatchState::Done;

    let (patch, _) = answered(&state, &inbox, &qid, "A nightly job", false);

    assert!(patch.inbox.is_empty(), "queued: {:?}", patch.inbox);
    assert_eq!(
        patch.work,
        vec![Work::Tail {
            item: item_id(ITEM)
        }]
    );
}

/// The write guard: each part's create is held ("would create 3 issues"), nothing is made, and
/// the DESIGN card is asked again with no part made, so the Item does not end on a guess.
#[test]
fn under_the_write_guard_make_issues_is_a_would_line() {
    let (state, inbox) = designed();
    let (patch, inbox) = answered(&state, &inbox, &design_id(), MAKE_ISSUES, true);
    let mut making = patch.state.unwrap();
    for index in 0..3 {
        let landed = in_context_guarded(&now(), &[], true, |ctx| {
            apply(
                &making,
                &inbox,
                &issue_landed(index, Ok(Opened::Guarded), index == 2),
                ctx,
            )
        })
        .unwrap();
        making = landed.state.unwrap();
    }
    assert!(lines(&making).contains(&"would create 3 issues".to_owned()));
    assert_eq!(making.items[&item_id(ITEM)].class, Class::Todo);
    assert!(making.questions.contains_key(&design_id()));
}

/// B2 switched off (it is not Required): the session's prompt asks for no approaches.
#[test]
fn approaches_off_asks_for_none() {
    let (state, mut inbox) = session_running();
    super::flow_steps::set_step(
        &mut inbox,
        "brainstorm",
        "approaches",
        &json!({"on": false}),
    );
    let item = &state.items[&item_id(ITEM)];
    let flow = crate::domain::flow::of_item(&state, &inbox, item);
    let clone = std::path::Path::new("/home/me/src/demo");

    let prompt = crate::domain::worker::agent_prompt(
        item,
        clone,
        &flow,
        Role::Brainstorm,
        &[],
        &[],
        None,
        None,
        &crate::domain::repo_setup::ResolvedSetup::defaults(),
    )
    .unwrap();

    assert!(!prompt.contains("APPROACHES:"), "{prompt}");
}

/// Ruling R26: once any part of the design has an issue, the DESIGN card refuses a change (a new
/// design would make the made parts' numbers meaningless); only Make issues for the rest is
/// left, or Stop.
#[test]
fn a_change_after_a_part_is_made_is_refused() {
    let (state, inbox) = designed();
    let (patch, inbox) = answered(&state, &inbox, &design_id(), MAKE_ISSUES, false);
    let mut making = patch.state.unwrap();
    for (index, outcome) in [(0, sent(41)), (1, Err("422".to_owned())), (2, sent(43))] {
        making = apply_at(&making, &inbox, &issue_landed(index, outcome, index == 2))
            .unwrap()
            .state
            .unwrap();
    }
    assert!(making.questions.contains_key(&design_id()), "asked again");

    // A new doc (the first answer's id is in the inbox: a resend is the same doc).
    let (_, change) = answer_doc(&making, &design_id(), "Also export to CSV.", false);
    let doc_id = id("1793534400400-answer-c");
    assert_eq!(
        brainstorm::answer_refusal(&making, &inbox, &doc_id, &change).as_deref(),
        Some("2 issues are made from this design: make the rest, or stop the Item")
    );
    let (_, rest) = answer_doc(&making, &design_id(), MAKE_ISSUES, false);
    assert_eq!(
        brainstorm::answer_refusal(&making, &inbox, &doc_id, &rest),
        None
    );
    let (patch, _) = answered(&making, &inbox, &design_id(), MAKE_ISSUES, false);
    let [Work::CreateIssues { issues, .. }] = patch.work.as_slice() else {
        panic!("{:?}", patch.work);
    };
    assert_eq!(
        issues.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        [1]
    );
}

/// The DESIGN card asked at `state`, its `made`.
fn made_of(state: &HudState) -> Vec<Option<u64>> {
    match &state.questions[&design_id()] {
        Question::Design { made, .. } => made.clone(),
        other => panic!("a DESIGN card: {other:?}"),
    }
}

/// A partial Make issues of [`designed`]: parts 0 and 2 made (#41, #43), part 1 refused; the
/// card asked again, and the inbox with the answer.
fn partly_made() -> (HudState, BTreeMap<InboxId, InboxDoc>) {
    let (state, inbox) = designed();
    let (patch, inbox) = answered(&state, &inbox, &design_id(), MAKE_ISSUES, false);
    let mut making = patch.state.unwrap();
    for (index, outcome) in [(0, sent(41)), (1, Err("422".to_owned())), (2, sent(43))] {
        making = apply_at(&making, &inbox, &issue_landed(index, outcome, index == 2))
            .unwrap()
            .state
            .unwrap();
    }
    (making, inbox)
}

/// Ruling R27: the DESIGN card's `made` is parallel to the parts, empty of numbers when first
/// asked, and the reasked card holds each made issue's number.
#[test]
fn the_reasked_design_card_holds_the_made_numbers() {
    let (state, _) = designed();
    assert_eq!(made_of(&state), vec![None, None, None]);

    let (again, _) = partly_made();

    assert_eq!(made_of(&again), vec![Some(41), None, Some(43)]);
}

/// Ruling R27 (R26 extended): once any part is made, Start a Feature flow is refused with the
/// change's words; only Make issues for the rest, or Stop, is left.
#[test]
fn start_a_feature_flow_is_refused_after_a_partial_make_issues() {
    let (state, inbox) = partly_made();
    let (_, start) = answer_doc(&state, &design_id(), START_A_FEATURE_FLOW, false);
    let doc_id = id("1793534400400-answer-f");

    assert_eq!(
        brainstorm::answer_refusal(&state, &inbox, &doc_id, &start).as_deref(),
        Some("2 issues are made from this design: make the rest, or stop the Item")
    );
}
