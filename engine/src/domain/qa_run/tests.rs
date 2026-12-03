use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{
    NO_ADDRESS, NO_OPEN_CARD, NO_TEST_TO_RUN, PLAYWRIGHT_VERSION, QA_RUN_BUDGET, RESULT_DROPPED,
    RUN_ASKED, RUNS_ALREADY, RanTest, RunAnswer, RunInput, RunRefusal, ShotBytes, WOULD_RUN,
    landed, parse_run, qa_run_schema, run_call, run_folder, run_prompt, running_again, shot_asset,
    take_run,
};
use crate::domain::HudState;
use crate::domain::cli_agent::{CliAgent, ToolPolicy};
use crate::domain::examples::at;
use crate::domain::ids::{InboxId, ItemId, QuestionId};
use crate::domain::inbox::InboxDoc;
use crate::domain::qa::{QaPlan, qa_question};
use crate::domain::question::{QaBy, QaRun, QaRunVerdict, QaTest, Question};
use crate::domain::rules::Work;
use crate::domain::template::names;

const ITEM: &str = "acme-demo-17";
const CARD: &str = "acme-demo-17-1";
const ASKED: &str = "2026-11-05T10:00:00Z";
const PRESSED: &str = "2026-11-05T10:05:00Z";
const LANDED: &str = "2026-11-05T10:12:00Z";

fn item() -> ItemId {
    ItemId::new(ITEM).unwrap()
}

fn card() -> QuestionId {
    QuestionId::new(CARD).unwrap()
}

fn test(k: u32) -> QaTest {
    QaTest {
        id: format!("QA{k}"),
        criterion: format!("A{k}"),
        role: "admin".to_owned(),
        title: format!("Criterion {k} holds"),
        steps: vec![format!("Open /runs/{k}."), "Press Export.".to_owned()],
        expected: format!("Criterion {k} shows."),
        result: None,
        kept: None,
        why: None,
        automated: None,
        by: None,
    }
}

/// Item #17 with its `qa` card at `url`, asked at [`ASKED`], two tests.
fn state_at(url: &str) -> HudState {
    let mut state = HudState::default();
    state.items.insert(
        item(),
        crate::domain::carry::examples::item("acme/demo", 17, "todo"),
    );
    let plan = QaPlan {
        question: "Test the export: 2 tests".to_owned(),
        evidence: "Covers A1 and A2.".to_owned(),
        login: "admin, admin@acme.test".to_owned(),
        tests: vec![test(1), test(2)],
        serve: None,
    };
    state.questions.insert(
        card(),
        qa_question(&item(), plan, url, "4f2c1ab", 1, &at(ASKED)),
    );
    state
}

fn state() -> HudState {
    state_at("http://localhost:4110/runs")
}

fn automated(state: &HudState) -> Option<QaRun> {
    match &state.questions[&card()] {
        Question::Qa { automated, .. } => automated.clone(),
        _ => unreachable!(),
    }
}

fn tests_of(state: &HudState) -> Vec<QaTest> {
    match &state.questions[&card()] {
        Question::Qa { tests, .. } => tests.clone(),
        _ => unreachable!(),
    }
}

fn lines(state: &HudState) -> Vec<String> {
    state.items[&item()].history.values().cloned().collect()
}

/// An answer doc to the card, taken with `note` when it has one.
fn answer(note: Option<&str>) -> BTreeMap<InboxId, InboxDoc> {
    let doc = InboxDoc::Answer {
        question: card(),
        question_asked_at: at(ASKED),
        answer: "QA1 PASS\nQA2 PASS".to_owned(),
        clarify: false,
        rows: Vec::new(),
        left_out: Vec::new(),
        ticked: Vec::new(),
        attachments: Vec::new(),
        at: at(PRESSED),
        done_at: note.map(|_| at(PRESSED)),
        note: note.map(str::to_owned),
    };
    BTreeMap::from([(InboxId::new("a1").unwrap(), doc)])
}

/// The state after a press at [`PRESSED`].
fn pressed() -> HudState {
    let before = state();
    let mut next = before.clone();
    take_run(
        &before,
        &BTreeMap::new(),
        &item(),
        &mut next,
        &at(PRESSED),
        false,
    )
    .unwrap();
    next
}

#[test]
fn the_playwright_version_is_the_one_the_ui_pins() {
    let package: Value = serde_json::from_str(include_str!("../../../../ui/package.json")).unwrap();
    assert_eq!(
        package["devDependencies"]["playwright"].as_str(),
        Some(PLAYWRIGHT_VERSION)
    );
}

#[test]
fn a_press_records_the_run_on_the_card_and_asks_it() {
    let before = state();
    let mut next = before.clone();

    let work = take_run(
        &before,
        &BTreeMap::new(),
        &item(),
        &mut next,
        &at(PRESSED),
        false,
    );

    assert_eq!(
        work,
        Ok(vec![Work::RunQa {
            item: item(),
            question: card(),
            at: at(PRESSED),
        }])
    );
    assert_eq!(automated(&next), Some(QaRun::Running { at: at(PRESSED) }));
    assert_eq!(lines(&next), [RUN_ASKED]);
}

#[test]
fn a_press_while_it_runs_or_with_no_open_card_changes_nothing() {
    let running = pressed();
    let mut next = running.clone();
    assert_eq!(
        take_run(
            &running,
            &BTreeMap::new(),
            &item(),
            &mut next,
            &at(LANDED),
            false
        ),
        Err(RUNS_ALREADY)
    );

    let mut none = HudState::default();
    none.items.insert(
        item(),
        crate::domain::carry::examples::item("acme/demo", 17, "todo"),
    );
    let mut next = none.clone();
    assert_eq!(
        take_run(
            &none,
            &BTreeMap::new(),
            &item(),
            &mut next,
            &at(PRESSED),
            false
        ),
        Err(NO_OPEN_CARD)
    );

    // An answered card (relayed, or queued for the Worker) is no open card.
    for inbox in [answer(Some("sent to gh-17")), answer(None)] {
        let before = state();
        let mut next = before.clone();
        assert_eq!(
            take_run(&before, &inbox, &item(), &mut next, &at(PRESSED), false),
            Err(NO_OPEN_CARD)
        );
    }
}

#[test]
fn under_the_write_guard_a_press_is_a_would_line_and_runs_nothing() {
    let before = state();
    let mut next = before.clone();

    let work = take_run(
        &before,
        &BTreeMap::new(),
        &item(),
        &mut next,
        &at(PRESSED),
        true,
    );

    assert_eq!(work, Ok(Vec::new()));
    assert_eq!(automated(&next), None);
    assert_eq!(lines(&next), [WOULD_RUN]);
}

#[test]
fn a_card_with_no_address_fails_the_run_at_once_and_runs_nothing() {
    for url in ["n/a", ""] {
        let before = state_at(url);
        let mut next = before.clone();

        let work = take_run(
            &before,
            &BTreeMap::new(),
            &item(),
            &mut next,
            &at(PRESSED),
            false,
        );

        assert_eq!(work, Ok(Vec::new()), "{url}");
        assert_eq!(
            automated(&next),
            Some(QaRun::Failed {
                at: at(PRESSED),
                reason: NO_ADDRESS.to_owned()
            })
        );
        assert_eq!(
            lines(&next),
            ["automated QA failed: the QA card has no address to open"]
        );
    }
}

fn ran(id: &str, verdict: QaRunVerdict, shot: bool) -> RanTest {
    RanTest {
        id: id.to_owned(),
        verdict,
        evidence: format!("{id}: the page showed it"),
        shot: shot.then(|| {
            let asset = shot_asset(&card(), &at(PRESSED), id, &format!("{id}.jpg"), 4).unwrap();
            (asset, ShotBytes(b"jpeg".to_vec()))
        }),
    }
}

#[test]
fn a_run_that_came_back_prefills_each_test_and_the_card_stays_open() {
    let running = pressed();
    let outcome = Ok(vec![
        ran("QA1", QaRunVerdict::Passed, true),
        ran("QA2", QaRunVerdict::Blocked, false),
    ]);

    let next = landed(
        &running,
        &BTreeMap::new(),
        (&item(), &card(), &at(PRESSED)),
        &outcome,
        &at(LANDED),
    )
    .unwrap();

    assert_eq!(automated(&next), Some(QaRun::Done { at: at(PRESSED) }));
    let tests = tests_of(&next);
    let first = tests[0].automated.as_ref().unwrap();
    assert_eq!(first.verdict, QaRunVerdict::Passed);
    assert_eq!(first.evidence, "QA1: the page showed it");
    let shot = first.screenshot.as_ref().unwrap();
    assert_eq!(
        shot.id.as_str(),
        format!("qa-{CARD}-{}-QA1.jpg", at(PRESSED).epoch_millis())
    );
    assert_eq!(shot.content_type, "image/jpeg");
    let second = tests[1].automated.as_ref().unwrap();
    assert_eq!(second.verdict, QaRunVerdict::Blocked);
    assert_eq!(second.screenshot, None);
    // The user's own marks stay theirs: nothing is kept as an earlier round's result.
    assert!(tests.iter().all(|test| test.result.is_none()));
    assert_eq!(
        lines(&next).last().unwrap(),
        "automated QA: 1 passed, 0 failed, 1 could not run"
    );
    // The run never answers: the Item's `next` is as it was.
    assert_eq!(next.items[&item()].next, running.items[&item()].next);
}

#[test]
fn a_run_that_failed_says_why_on_the_card() {
    let running = pressed();

    let next = landed(
        &running,
        &BTreeMap::new(),
        (&item(), &card(), &at(PRESSED)),
        &Err("no browser could be installed".to_owned()),
        &at(LANDED),
    )
    .unwrap();

    assert_eq!(
        automated(&next),
        Some(QaRun::Failed {
            at: at(PRESSED),
            reason: "no browser could be installed".to_owned()
        })
    );
    assert_eq!(
        lines(&next).last().unwrap(),
        "automated QA failed: no browser could be installed"
    );
    assert!(tests_of(&next).iter().all(|test| test.automated.is_none()));
}

#[test]
fn a_hand_answer_sent_while_it_ran_wins_and_the_result_is_dropped() {
    let running = pressed();
    for inbox in [answer(None), answer(Some("sent to gh-17"))] {
        let next = landed(
            &running,
            &inbox,
            (&item(), &card(), &at(PRESSED)),
            &Ok(vec![ran("QA1", QaRunVerdict::Failed, true)]),
            &at(LANDED),
        )
        .unwrap();

        assert_eq!(automated(&next), None);
        assert!(tests_of(&next).iter().all(|test| test.automated.is_none()));
        assert_eq!(lines(&next).last().unwrap(), RESULT_DROPPED);
    }
}

#[test]
fn a_late_result_of_another_run_or_a_gone_card_changes_nothing() {
    let running = pressed();
    let outcome = Ok(vec![ran("QA1", QaRunVerdict::Passed, false)]);
    assert_eq!(
        landed(
            &running,
            &BTreeMap::new(),
            (&item(), &card(), &at(ASKED)),
            &outcome,
            &at(LANDED)
        ),
        None,
        "another run's"
    );
    let mut gone = running.clone();
    gone.questions.clear();
    assert_eq!(
        landed(
            &gone,
            &BTreeMap::new(),
            (&item(), &card(), &at(PRESSED)),
            &outcome,
            &at(LANDED)
        ),
        None,
        "the card gone"
    );
    assert_eq!(
        landed(
            &state(),
            &BTreeMap::new(),
            (&item(), &card(), &at(PRESSED)),
            &outcome,
            &at(LANDED)
        ),
        None,
        "no run running"
    );
}

#[test]
fn a_running_run_is_asked_again_and_a_done_one_is_not() {
    assert_eq!(
        running_again(&pressed(), &BTreeMap::new(), &item()),
        Some(Work::RunQa {
            item: item(),
            question: card(),
            at: at(PRESSED)
        })
    );
    assert_eq!(running_again(&state(), &BTreeMap::new(), &item()), None);
    assert_eq!(running_again(&pressed(), &answer(None), &item()), None);
}

fn answer_of(tests: &[Value]) -> Value {
    json!({ "tests": tests })
}

#[test]
fn the_runs_object_parses_case_by_case() {
    let ids = ["QA1", "QA2"];
    let good = |id: &str, verdict: &str, shot: Value| json!({"id": id, "verdict": verdict, "evidence": "Export shows.\nMore.", "screenshot": shot});
    assert_eq!(
        parse_run(
            &answer_of(&[
                good("QA1", "passed", json!("QA1.jpg")),
                good("QA2", "blocked", Value::Null)
            ]),
            &ids
        ),
        Ok(vec![
            RunAnswer {
                id: "QA1".to_owned(),
                verdict: QaRunVerdict::Passed,
                evidence: "Export shows.".to_owned(),
                screenshot: Some("QA1.jpg".to_owned()),
            },
            RunAnswer {
                id: "QA2".to_owned(),
                verdict: QaRunVerdict::Blocked,
                evidence: "Export shows.".to_owned(),
                screenshot: None,
            },
        ])
    );
    // A test left out stays without a result.
    assert_eq!(
        parse_run(&answer_of(&[good("QA2", "failed", json!("a.PNG"))]), &ids)
            .unwrap()
            .len(),
        1
    );
    let refused: [(Value, RunRefusal); 9] = [
        (json!([]), RunRefusal::NoTests),
        (json!({"tests": []}), RunRefusal::NoTests),
        (
            answer_of(&[good("QA9", "passed", Value::Null)]),
            RunRefusal::UnknownTest("QA9".to_owned()),
        ),
        (
            answer_of(&[
                good("QA1", "passed", Value::Null),
                good("QA1", "failed", Value::Null),
            ]),
            RunRefusal::UnknownTest("QA1".to_owned()),
        ),
        (
            answer_of(&[good("QA1", "pass", Value::Null)]),
            RunRefusal::BadVerdict("QA1".to_owned()),
        ),
        (
            answer_of(&[json!({"id": "QA1", "verdict": "passed"})]),
            RunRefusal::MissingField("QA1".to_owned(), "evidence"),
        ),
        (
            answer_of(&[json!({"verdict": "passed"})]),
            RunRefusal::MissingField("test 1".to_owned(), "id"),
        ),
        (
            answer_of(&[good("QA1", "passed", json!("../../etc/passwd.png"))]),
            RunRefusal::BadScreenshot("QA1".to_owned()),
        ),
        (
            answer_of(&[good("QA1", "passed", json!("notes.txt"))]),
            RunRefusal::BadScreenshot("QA1".to_owned()),
        ),
    ];
    for (value, refusal) in refused {
        assert_eq!(parse_run(&value, &ids), Err(refusal), "{value}");
    }
    assert_eq!(
        RunRefusal::BadVerdict("QA1".to_owned()).to_string(),
        "QA1's verdict is not passed, failed or blocked"
    );
}

#[test]
fn a_screenshot_is_an_asset_of_its_run_and_test() {
    let shot = shot_asset(&card(), &at(PRESSED), "QA2", "QA2.png", 1234).unwrap();
    assert_eq!(
        shot.id.as_str(),
        format!("qa-acme-demo-17-1-{}-QA2.png", at(PRESSED).epoch_millis())
    );
    assert_eq!(
        (
            shot.name.as_str(),
            shot.content_type.as_str(),
            shot.size_bytes
        ),
        ("QA2.png", "image/png", 1234)
    );
    assert_eq!(shot_asset(&card(), &at(PRESSED), "QA2", "QA2.gif", 1), None);
    assert_eq!(
        run_folder(&item(), &at(PRESSED)),
        format!("qa-run-acme-demo-17-{}", at(PRESSED).epoch_millis())
    );
}

#[test]
fn the_prompt_fences_the_tests_and_names_the_folder_the_address_and_playwright() {
    let fence = crate::domain::routing::FenceId::from_bytes([1, 2, 3, 4, 5, 6, 7, 8]);
    let tests = [test(1), test(2)];
    let prompt = run_prompt(&RunInput {
        n: "17",
        repo: "acme/demo",
        url: "http://localhost:4110/runs",
        sha: "4f2c1ab",
        login: "",
        folder: "/home/me/.local/state/jarvis-app/attachments/qa-run-x",
        tests: &tests,
        fence: &fence,
    })
    .unwrap();

    assert!(
        prompt.starts_with(
            "Run the automated QA for GitHub issue #17 in acme/demo: the 2 tests of its QA card"
        ),
        "{prompt}"
    );
    assert!(prompt.contains("Log in as: no login."), "{prompt}");
    assert!(prompt.contains("npx -y playwright@1.64.1 install chromium"));
    assert!(
        prompt.contains("Your work folder: /home/me/.local/state/jarvis-app/attachments/qa-run-x.")
    );
    let first = r#"{"expected":"Criterion 1 shows.","id":"QA1","role":"admin","steps":["Open /runs/1.","Press Export."],"title":"Criterion 1 holds"}"#;
    assert!(
        prompt.contains(&crate::domain::routing::fenced(
            fence.as_str(),
            &format!(
                "{first}\n{}",
                r#"{"expected":"Criterion 2 shows.","id":"QA2","role":"admin","steps":["Open /runs/2.","Press Export."],"title":"Criterion 2 holds"}"#
            )
        )),
        "{prompt}"
    );
    assert!(prompt.contains(crate::domain::routing::DATA_SENTENCE));
    assert_eq!(
        names(super::QA_RUN_PROMPT),
        [
            "count",
            "folder",
            "login",
            "n",
            "playwright",
            "repo",
            "sha",
            "tests",
            "url"
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    );
}

/// Issue #139: what the QA author is told the run can do names each command the run's own
/// policy allows, and the work folder as the one place it reads.
#[test]
fn the_run_limits_name_each_command_the_runs_policy_allows() {
    let limits = super::run_limits();
    for command in ToolPolicy::automated_qa("/w/qa-run-x").bash_commands() {
        assert!(
            limits.contains(&format!("`{command}`")),
            "{limits} names {command}"
        );
    }
    assert!(limits.contains("only its own work folder"), "{limits}");
}

#[test]
fn the_call_is_the_qa_authors_cell_with_npx_node_and_the_folder_only() {
    let call = run_call(
        "/home/me/.local/state/jarvis-app/attachments/qa-run-x",
        &crate::domain::repo_settings::RepoSettings::defaults().bounds(),
    );
    assert_eq!(call.budget, Some(QA_RUN_BUDGET));
    assert_eq!(call.schema.as_deref(), Some(qa_run_schema().as_str()));
    assert_eq!(
        call.tools,
        ToolPolicy::automated_qa("/home/me/.local/state/jarvis-app/attachments/qa-run-x")
    );
    let argv = CliAgent::Claude.argv(&call);
    let tools = argv.iter().position(|arg| arg == "--tools").unwrap();
    assert_eq!(argv[tools + 1], "Read,Write,Bash");
    assert_eq!(argv[tools + 2], "--allowedTools");
    assert_eq!(
        &argv[tools + 3..],
        [
            "Bash(npx:*)",
            "Bash(node:*)",
            "Read(//home/me/.local/state/jarvis-app/attachments/qa-run-x/**)",
            "Edit(//home/me/.local/state/jarvis-app/attachments/qa-run-x/**)",
        ]
    );
    assert_eq!(
        &argv[1..4],
        ["-p", "--model", "sonnet"],
        "the QA author's cell"
    );
    let schema: Value = serde_json::from_str(&qa_run_schema()).unwrap();
    assert_eq!(schema["additionalProperties"], false);
}

/// Issue #95: a run on a round 2 card drives the tests the round asks, not the PASSes it kept;
/// when it kept every test, the run drives them all, as the user pressed Run.
#[test]
fn a_run_leaves_out_the_kept_passes_unless_every_test_is_kept() {
    let kept = |k: u32| QaTest {
        result: Some(crate::domain::question::QaVerdict::Pass),
        kept: Some(crate::domain::question::QaKept {
            round: 1,
            sha: "4f2c1ab".to_owned(),
        }),
        ..test(k)
    };
    let ids = |tests: Vec<QaTest>| tests.into_iter().map(|test| test.id).collect::<Vec<_>>();
    assert_eq!(
        ids(super::tests_to_run(&[kept(1), test(2), kept(3)])),
        ["QA2"]
    );
    assert_eq!(
        ids(super::tests_to_run(&[kept(1), kept(2)])),
        ["QA1", "QA2"]
    );
}

/// Issue #139: a test the author marked `"by": "person"` is never the run's: it is left out of
/// the run, even when the rest of the card is kept, so it never comes back "could not run".
#[test]
fn a_run_leaves_out_the_tests_a_person_runs() {
    let person = |k: u32| QaTest {
        by: Some(QaBy::Person),
        ..test(k)
    };
    let kept = |k: u32| QaTest {
        result: Some(crate::domain::question::QaVerdict::Pass),
        kept: Some(crate::domain::question::QaKept {
            round: 1,
            sha: "4f2c1ab".to_owned(),
        }),
        ..test(k)
    };
    let ids = |tests: Vec<QaTest>| tests.into_iter().map(|test| test.id).collect::<Vec<_>>();
    assert_eq!(ids(super::tests_to_run(&[person(1), test(2)])), ["QA2"]);
    assert_eq!(ids(super::tests_to_run(&[kept(1), person(2)])), ["QA1"]);
    assert_eq!(
        super::tests_to_run(&[person(1), person(2)]),
        Vec::<QaTest>::new()
    );
}

/// Issue #139: a press on a card whose every test a person runs asks no run and changes
/// nothing: the note says why.
#[test]
fn a_press_on_a_card_a_person_runs_whole_asks_no_run() {
    let mut before = state();
    if let Some(Question::Qa { tests, .. }) = before.questions.get_mut(&card()) {
        for test in tests.iter_mut() {
            test.by = Some(QaBy::Person);
        }
    }
    let mut next = before.clone();
    assert_eq!(
        take_run(
            &before,
            &BTreeMap::new(),
            &item(),
            &mut next,
            &at(PRESSED),
            false
        ),
        Err(NO_TEST_TO_RUN)
    );
    assert_eq!(next, before);
}
