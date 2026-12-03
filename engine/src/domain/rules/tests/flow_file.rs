//! User-flow P4 Task 11: the flow file `.jarvis/flows.json` (D18, Ruling R31), offered and never
//! applied by itself; its card's answers; My defaults, the file and the repository's own layer;
//! History, Restore, Export and Import.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::support::*;
use super::{BoardCommit, Patch, Taking, Wake, Work, WorkContext, WorkOutcome, take};
use crate::domain::file_card::{self, FileRead};
use crate::domain::flow::{self, FileState, FlowId, FlowSource, StepKey};
use crate::domain::flow_file::{self, FileContent};
use crate::domain::flow_history;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::{BoardRead, HudState, InboxDoc, InboxId, Question, RepoName};

/// acme/demo.
fn demo() -> RepoName {
    RepoName::new("acme/demo").unwrap()
}

/// A flow file: Feature without its manual QA, an own command step after Implement running
/// `command`, and a label rule `docs` to Quick fix.
fn file_text(command: &str) -> String {
    serde_json::to_string_pretty(&json!({
        "jarvis": 1,
        "flows": {
            "feature": {
                "steps": {"qa": {"on": false}},
                "own": [{
                    "id": "o1",
                    "point": "afterImplement",
                    "kind": {"kind": "command", "command": command},
                    "name": "Lint",
                    "settings": {
                        "on": true,
                        "decides": "automatic",
                        "runWhen": {"kind": "always"},
                        "ifFails": "stop",
                        "options": {"kind": "none"}
                    }
                }]
            }
        },
        "labelRules": [{"label": "docs", "flow": "quick-fix"}]
    }))
    .unwrap()
}

/// A batch on the board with acme-demo-15 and the repository acme/demo.
fn boarded() -> (HudState, BTreeMap<InboxId, InboxDoc>, Patch) {
    let (state, inbox) = begin(&HudState::default(), START);
    let read = WorkOutcome::Board(BoardRead {
        rows: vec![row("acme/demo", 15)],
        iteration: Some("Sprint 12".to_owned()),
        repos: BTreeSet::from([demo()]),
        board: None,
        holds: Vec::new(),
        hashes: BTreeMap::new(),
        resumed: false,
        gone: BTreeMap::new(),
        adopted: BTreeMap::new(),
    });
    let patch = apply_at(&state, &inbox, &result(START, read)).unwrap();
    (patch.state.clone().unwrap(), inbox, patch)
}

/// What the read of acme/demo's file found, applied.
fn read(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, found: FileRead) -> Option<Patch> {
    apply_at(
        state,
        inbox,
        &result(
            START,
            WorkOutcome::FlowFileRead {
                repo: demo(),
                read: found,
            },
        ),
    )
}

/// The file with blob `blob` and `text` found.
fn found(blob: &str, text: &str) -> FileRead {
    FileRead::Found {
        blob: blob.to_owned(),
        text: text.to_owned(),
    }
}

/// The open flow file card of acme/demo.
fn card(state: &HudState) -> Option<&Question> {
    state.questions.get(&file_card::card_id(&demo()))
}

/// `state` after the answer `answer` to acme/demo's open flow file card.
fn answer(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, answer: &str) -> HudState {
    let id = file_card::card_id(&demo());
    let asked = card(state).unwrap().clone();
    let mut doc = taken_answer(id.as_str(), &asked, answer);
    if let InboxDoc::Answer { done_at, .. } = &mut doc {
        *done_at = None;
    }
    let now = now();
    let taking = take(
        state,
        inbox,
        &InboxId::new("1793534400100-answer").unwrap(),
        &doc,
        &WorkContext {
            wake: Wake { now: &now },
            clones: &[],
            write_guard: false,
            ports: &crate::domain::dispatch::PortFacts::default(),
            windows: None,
            workspace: None,
            machines: &[],
            failed_clones: &[],
            idle_sessions: &[],
        },
        BoardCommit::Landed,
    );
    match taking {
        Some(Taking::Taken(patch)) => patch.state.unwrap_or_else(|| state.clone()),
        other => panic!("{other:?}"),
    }
}

/// Feature in acme/demo as `state` and `inbox` resolve it.
fn feature(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> flow::ResolvedFlow {
    flow::flow_of(state, inbox, "acme/demo", &FlowId::feature())
}

/// Whether Feature's manual QA is on, and where that comes from.
fn qa_of(flow: &flow::ResolvedFlow) -> (bool, FlowSource) {
    let step = flow
        .steps
        .iter()
        .find(|step| step.key == StepKey::BuiltIn(BuiltInStep::Qa))
        .unwrap();
    (step.settings.on, step.sources.on)
}

/// The history lines of acme-demo-15 holding `part`.
fn lines_with(state: &HudState, part: &str) -> Vec<String> {
    state.items[&crate::domain::examples::item_id("acme-demo-15")]
        .history
        .values()
        .filter(|line| line.contains(part))
        .cloned()
        .collect()
}

#[test]
fn a_flow_file_from_a_second_clone_is_offered_and_never_applied_by_itself() {
    let (state, inbox, board) = boarded();
    assert!(
        board.work.contains(&Work::ReadFlowFile {
            repo: demo(),
            known: None,
            after: None,
        }),
        "the Board commit reads the file: {:?}",
        board.work
    );
    let before = feature(&state, &inbox);

    let patch = read(&state, &inbox, found("b1", &file_text("npm run lint"))).unwrap();
    let next = patch.state.unwrap();

    assert_eq!(patch.asked, [file_card::card_id(&demo())]);
    let Some(Question::FlowFile {
        blob,
        first,
        new_commands,
        changes,
        ..
    }) = card(&next)
    else {
        panic!("no flow file card");
    };
    assert_eq!((blob.as_str(), *first), ("b1", true));
    assert!(
        new_commands.contains(&"npm run lint".to_owned()),
        "{new_commands:?}"
    );
    assert!(
        changes.iter().any(|change| change.key == "feature.qa.on"),
        "{changes:?}"
    );
    assert_eq!(feature(&next, &inbox), before, "never applied by itself");
    assert_eq!(
        flow::label_rules(&next, &inbox, "acme/demo"),
        Vec::new(),
        "nor its label rules"
    );
    assert_eq!(
        next.flow_files[&demo()].view.as_ref().unwrap().state,
        FileState::Offered,
        "the snapshot says it is offered"
    );
}

#[test]
fn accept_applies_the_file_as_repo_file_values() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();

    let used = answer(&offered, &inbox, file_card::USE_IT);

    assert!(card(&used).is_none(), "the card is answered");
    assert_eq!(
        qa_of(&feature(&used, &inbox)),
        (false, FlowSource::RepoFile)
    );
    let own = feature(&used, &inbox).own;
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].kind.what_runs(), "npm run lint");
    assert_eq!(
        flow::label_rules(&used, &inbox, "acme/demo")[0].flow,
        FlowId::quick_fix()
    );
    assert_eq!(
        used.flow_files[&demo()].view.as_ref().unwrap().state,
        FileState::Accepted
    );
    let view = flow::flows_of(&used, &inbox, &demo());
    assert_eq!(view.file.unwrap().state, FileState::Accepted);
}

#[test]
fn a_changed_command_is_named_before_the_yes() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();
    let used = answer(&offered, &inbox, file_card::USE_IT);

    let newer = read(&used, &inbox, found("b2", &file_text("npm audit --prod")))
        .unwrap()
        .state
        .unwrap();

    let Some(Question::FlowFile {
        first,
        new_commands,
        ..
    }) = card(&newer)
    else {
        panic!("a newer blob asks again");
    };
    assert!(!first, "Accept or Keep my version");
    assert_eq!(new_commands, &["npm audit --prod".to_owned()]);
    assert_eq!(
        feature(&newer, &inbox).own[0].kind.what_runs(),
        "npm run lint",
        "the accepted version runs until the Yes"
    );
    let accepted = answer(&newer, &inbox, file_card::ACCEPT);
    assert_eq!(
        feature(&accepted, &inbox).own[0].kind.what_runs(),
        "npm audit --prod"
    );
}

#[test]
fn keep_my_version_keeps_the_flow_and_asks_only_for_a_newer_blob() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();
    let before = feature(&state, &inbox);

    let kept = answer(&offered, &inbox, file_card::NOT_NOW);

    assert!(card(&kept).is_none());
    assert_eq!(feature(&kept, &inbox), before, "the flow stays");
    assert_eq!(
        kept.flow_files[&demo()].view.as_ref().unwrap().state,
        FileState::KeptMine
    );
    assert!(
        read(&kept, &inbox, found("b1", &file_text("npm run lint"))).is_none(),
        "the same blob asks nothing"
    );
    let again = read(&kept, &inbox, found("b2", &file_text("npm audit --prod")))
        .unwrap()
        .state
        .unwrap();
    assert!(card(&again).is_some(), "a newer blob asks again");
    let kept_again = answer(&again, &inbox, file_card::KEEP_MY_VERSION);
    assert_eq!(feature(&kept_again, &inbox), before);
}

#[test]
fn a_file_sets_no_permission_or_allow_list() {
    let (state, inbox, _) = boarded();
    let text = "{\n  \"jarvis\": 1,\n  \"allowList\": [\"Bash(rm -rf:*)\"]\n}\n";

    let next = read(&state, &inbox, found("b1", text))
        .unwrap()
        .state
        .unwrap();

    assert!(card(&next).is_none(), "nothing is offered");
    let FileState::Invalid { line, .. } = &next.flow_files[&demo()].view.as_ref().unwrap().state
    else {
        panic!(
            "{:?}",
            next.flow_files[&demo()].view.as_ref().unwrap().state
        );
    };
    assert_eq!(*line, 3);
    assert_eq!(
        crate::domain::repo_setup::setup_of(&next, &inbox, "acme/demo").allow_list,
        crate::domain::repo_setup::setup_of(&state, &inbox, "acme/demo").allow_list
    );
    // Even an accepted file is a layer of flows and label rules only: the Setup reads none.
    let offered = read(&state, &inbox, found("b2", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();
    let used = answer(&offered, &inbox, file_card::USE_IT);
    assert_eq!(
        crate::domain::repo_setup::setup_of(&used, &inbox, "acme/demo"),
        crate::domain::repo_setup::setup_of(&state, &inbox, "acme/demo")
    );
}

#[test]
fn a_file_that_does_not_parse_names_its_line() {
    let (state, inbox, _) = boarded();
    let before = feature(&state, &inbox);
    let text = "{\n  \"jarvis\": 1,\n  \"flows\": {,\n}\n";

    let next = read(&state, &inbox, found("b1", text))
        .unwrap()
        .state
        .unwrap();

    let lines = lines_with(&next, flow_file::PATH);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("line 3"), "{lines:?}");
    assert_eq!(feature(&next, &inbox), before, "the flow stays");
    assert!(card(&next).is_none());
    assert!(
        read(&next, &inbox, found("b1", text)).is_none(),
        "the same bad blob writes no second line"
    );
}

#[test]
fn an_unchanged_blob_reads_nothing_more() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();
    let used = answer(&offered, &inbox, file_card::USE_IT);

    assert_eq!(
        file_card::read_work(&used, &demo(), None),
        Work::ReadFlowFile {
            repo: demo(),
            known: Some("b1".to_owned()),
            after: None,
        },
        "the read names the blob it knows, so its text is not read again"
    );
    assert!(read(&used, &inbox, FileRead::Unchanged).is_none());
    assert!(read(&used, &inbox, found("b1", &file_text("npm run lint"))).is_none());
    assert!(
        read(&state, &inbox, FileRead::Missing).is_none(),
        "no file and none accepted is no error (one accepted asks, Ruling R34)"
    );
}

#[test]
fn the_same_blob_is_not_offered_twice() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();

    assert!(read(&offered, &inbox, found("b1", &file_text("npm run lint"))).is_none());
}

#[test]
fn a_failed_fetch_does_not_stop_the_batch() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();
    let used = answer(&offered, &inbox, file_card::USE_IT);

    let next = read(
        &used,
        &inbox,
        FileRead::Failed("fatal: could not read from remote repository".to_owned()),
    )
    .unwrap()
    .state
    .unwrap();

    let lines = lines_with(&next, "could not read from remote");
    assert_eq!(lines.len(), 1, "one line with git's reason");
    assert!(
        read(
            &next,
            &inbox,
            FileRead::Failed("fatal: could not read from remote repository".to_owned()),
        )
        .is_none(),
        "the same reason at the next batch writes no second line"
    );
    assert_eq!(
        next.items[&crate::domain::examples::item_id("acme-demo-15")].class,
        used.items[&crate::domain::examples::item_id("acme-demo-15")].class,
        "nothing blocks"
    );
    assert_eq!(next.workspace, used.workspace);
    assert_eq!(
        qa_of(&feature(&next, &inbox)),
        (false, FlowSource::RepoFile),
        "the accepted file stays"
    );
}

#[test]
fn the_file_is_read_only_after_an_existing_fetch() {
    // A publish's base fetch reads the file after it, naming its base; the work side reads only
    // when that base is the default branch (Ruling R31).
    assert_eq!(
        flow_file::read_plan(Some("main"), "main"),
        flow_file::ReadPlan::Read
    );
    assert_eq!(
        flow_file::read_plan(Some("release"), "main"),
        flow_file::ReadPlan::Nothing,
        "a publish onto another base reads no file"
    );
    assert_eq!(
        flow_file::read_plan(None, "main"),
        flow_file::ReadPlan::Fetch,
        "a batch's first read fetches the default branch itself"
    );
    let (state, inbox, _) = boarded();
    assert!(
        read(&state, &inbox, FileRead::NotRead).is_none(),
        "nothing read commits nothing"
    );
    assert_eq!(
        flow_file::blob_argv("main")[5],
        "refs/remotes/origin/main",
        "origin/<default>, never origin/HEAD"
    );
}

#[test]
fn a_repository_with_no_publish_gets_its_file_offered_at_the_first_batch() {
    let (_, _, board) = boarded();
    let reads: Vec<&Work> = board
        .work
        .iter()
        .filter(|work| matches!(work, Work::ReadFlowFile { .. }))
        .collect();
    assert_eq!(reads.len(), 1, "once per repository: {reads:?}");
    assert!(!reads[0].held_by_the_guard(), "a read, under the guard too");
    assert!(!crate::domain::rules::pause::held_while_paused(reads[0]));
}

#[test]
fn my_defaults_flows_apply_to_every_repository_below_set_here() {
    let (state, mut inbox, _) = boarded();
    // My defaults turn Feature's manual QA off, in every repository.
    inbox.insert(
        id("1793534400001-my-defaults"),
        serde_json::from_value(json!({
            "kind": "myDefaults",
            "flows": {"flows": {"feature": {"steps": {
                "qa": {"on": false},
                "checks": {"ifFails": "retry"}
            }}}},
            "at": "2026-11-01T11:59:00.000Z",
            "doneAt": "2026-11-01T11:59:00.000Z",
            "note": null
        }))
        .unwrap(),
    );
    for repo in ["acme/demo", "acme/api"] {
        let flow = flow::flow_of(&state, &inbox, repo, &FlowId::feature());
        assert_eq!(qa_of(&flow), (false, FlowSource::MyDefault), "{repo}");
    }
    // The file over My defaults: QA on again in acme/demo only.
    let text = json!({"jarvis": 1, "flows": {"feature": {"steps": {"qa": {"on": true}}}}});
    let offered = read(&state, &inbox, found("b1", &text.to_string()))
        .unwrap()
        .state
        .unwrap();
    let used = answer(&offered, &inbox, file_card::USE_IT);
    assert_eq!(qa_of(&feature(&used, &inbox)), (true, FlowSource::RepoFile));
    let api = flow::flow_of(&used, &inbox, "acme/api", &FlowId::feature());
    assert_eq!(qa_of(&api), (false, FlowSource::MyDefault));
    // SET HERE over the file.
    inbox.insert(
        id("1793534400900-flows"),
        saved(
            &json!({"flows": {"feature": {"steps": {"qa": {"on": false}}}}}),
            "2026-11-01T12:30:00.000Z",
            None,
        ),
    );
    assert_eq!(qa_of(&feature(&used, &inbox)), (false, FlowSource::SetHere));
}

/// A taken `flows` doc of acme/demo with `layer`, at `at`, sent by `via`.
fn saved(layer: &Value, at: &str, via: Option<&str>) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/demo", "layer": layer, "via": via,
        "at": at, "doneAt": at, "note": null
    }))
    .unwrap()
}

#[test]
fn history_lists_each_saved_version_and_restore_is_a_new_doc() {
    let mut inbox = BTreeMap::new();
    let first = json!({"flows": {
        "feature": {"steps": {"implement": {"prompt": "My own prompt."}}},
        "f1": {"name": "Docs", "kind": "code"}
    }});
    let second = json!({"flows": {"feature": {"steps": {"qa": {"on": false}}}}});
    inbox.insert(
        id("1793534400001-flows"),
        saved(&first, "2026-11-01T10:00:00.000Z", None),
    );
    inbox.insert(
        id("1793534400002-flows"),
        saved(&second, "2026-11-01T11:00:00.000Z", Some("phone")),
    );
    let state = HudState::default();

    let versions = flow_history::versions(&inbox, &demo(), &[]);
    let listed: Vec<(&str, &str)> = versions
        .iter()
        .map(|version| (version.doc.as_str(), version.by.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("1793534400002-flows", "phone"),
            ("1793534400001-flows", "desktop")
        ]
    );

    // Restore from now: the newer version names the flow it would drop.
    let first_id = id("1793534400001-flows");
    let layer = flow_file::version_layer(&inbox, &demo(), &first_id).unwrap();
    let (changes, _) = flow_file::change_from_now(&state, &inbox, &demo(), layer);
    assert!(
        changes
            .iter()
            .any(|change| change.key == "f1" && change.to.is_some()),
        "{changes:?}"
    );
    let second_id = id("1793534400002-flows");
    let back = flow_file::version_layer(&inbox, &demo(), &second_id).unwrap();
    let dropped = {
        let mut now = inbox.clone();
        now.insert(
            id("1793534400003-flows"),
            saved(&first, "2026-11-01T12:00:00.000Z", None),
        );
        flow_file::change_from_now(&state, &now, &demo(), back).0
    };
    assert!(
        dropped
            .iter()
            .any(|change| change.key == "f1" && change.to.is_none()),
        "a local flow is never dropped without naming it: {dropped:?}"
    );

    // The Restore is a new doc whose layer the engine takes whole from the version, prompts
    // included.
    let mark: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/demo", "layer": {}, "restores": "1793534400001-flows",
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    let InboxDoc::Flows { layer, .. } = flow_file::restored(&inbox, mark).unwrap() else {
        panic!("a flows doc");
    };
    assert_eq!(
        layer.flows[&FlowId::feature()].steps[&BuiltInStep::Implement]
            .prompt
            .as_deref(),
        Some("My own prompt.")
    );
    let missing: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/demo", "layer": {}, "restores": "nope",
        "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    assert!(flow_file::restored(&inbox, missing).is_err());
}

#[test]
fn export_then_import_round_trips() {
    let (state, inbox, _) = boarded();
    let offered = read(&state, &inbox, found("b1", &file_text("npm run lint")))
        .unwrap()
        .state
        .unwrap();
    let used = answer(&offered, &inbox, file_card::USE_IT);
    let mut inbox = inbox;
    inbox.insert(
        id("1793534400900-flows"),
        saved(
            &json!({"flows": {"feature": {"steps": {"checks": {"ifFails": "retry"}}}}}),
            "2026-11-01T12:30:00.000Z",
            None,
        ),
    );

    let own = flow::own_layer(&used, &inbox, &demo());
    let text = flow_file::write(&FileContent::from_layer(&own));
    let read_back = flow_file::parse(&text).unwrap();

    assert_eq!(read_back, FileContent::from_layer(&own));
    assert!(
        own.flows[&FlowId::feature()].own.is_some(),
        "the accepted file's own step is in the export: a Save keeps it"
    );
    assert!(own.shared.is_none(), "never step 2");
    let imported = flow_file::import(&used, &inbox, &demo(), &text).unwrap();
    let layer = imported.layer.unwrap();
    let mut then = inbox.clone();
    then.insert(
        id("1793534400999-flows"),
        serde_json::from_value(json!({
            "kind": "flows", "repo": "acme/demo", "layer": layer, "imported": true,
            "at": "2026-11-01T13:00:00.000Z", "doneAt": "2026-11-01T13:00:00.000Z", "note": null
        }))
        .unwrap(),
    );
    let settings = |flow: flow::ResolvedFlow| -> Vec<_> {
        flow.steps.into_iter().map(|step| step.settings).collect()
    };
    assert_eq!(
        settings(feature(&used, &then)),
        settings(feature(&used, &inbox)),
        "nothing changes but where the values come from (SET HERE now)"
    );
    assert_eq!(imported.changes, Vec::new());
    let bad = flow_file::import(
        &used,
        &inbox,
        &demo(),
        "{\n  \"jarvis\": 1,\n  \"flows\": {,\n}",
    )
    .unwrap_err();
    assert_eq!(bad.line, 3);
}

#[test]
fn an_import_never_removes_a_local_flow() {
    let mut inbox = BTreeMap::new();
    inbox.insert(
        id("1793534400001-flows"),
        saved(
            &json!({"flows": {"f1": {"name": "Docs", "kind": "code"}}}),
            "2026-11-01T10:00:00.000Z",
            None,
        ),
    );
    let state = HudState::default();
    let text = json!({"jarvis": 1, "flows": {"feature": {"steps": {"qa": {"on": false}}}}});

    let imported = flow_file::import(&state, &inbox, &demo(), &text.to_string()).unwrap();

    let layer = imported.layer.unwrap();
    assert!(layer.flows.contains_key(&FlowId::new("f1").unwrap()));
    assert!(
        imported.changes.iter().all(|change| change.key != "f1"),
        "{:?}",
        imported.changes
    );
}

#[test]
fn a_flows_doc_with_step_2_in_one_flow_is_refused() {
    // Task 1's gap (Task 12's carry): step 2 is set in `shared`, never per flow.
    let doc = saved(
        &json!({"flows": {"feature": {"steps": {"rate": {"on": true}}}}}),
        "2026-11-01T10:00:00.000Z",
        None,
    );
    let refused = flow::refusal(&HudState::default(), &doc, &BTreeMap::new()).unwrap_or_default();
    assert!(
        refused.contains("step 2 Rate and ask is the same in every flow"),
        "{refused}"
    );
}

#[test]
fn a_remote_device_may_not_accept_import_or_save() {
    use crate::protocol::Request;
    use crate::protocol::gate::{Source, admit};
    let card = file_card::card_id(&demo());
    let answer_with = |words: &str| -> Request {
        serde_json::from_value(json!({
            "type": "inbox.add", "req": "r1", "id": "1793534400100-answer",
            "doc": {"kind": "answer", "question": card.as_str(),
                "questionAskedAt": "2026-11-01T12:00:00.000Z", "answer": words,
                "attachments": [], "at": "2026-11-01T12:00:00.000Z", "doneAt": null,
                "note": null}
        }))
        .unwrap()
    };
    for words in [file_card::USE_IT, "accept "] {
        assert!(
            admit(&answer_with(words), Source::Remote).is_err(),
            "{words}"
        );
        assert!(admit(&answer_with(words), Source::Hud).is_ok(), "{words}");
    }
    assert!(admit(&answer_with(file_card::NOT_NOW), Source::Remote).is_ok());
    assert!(admit(&answer_with(file_card::KEEP_MY_VERSION), Source::Remote).is_ok());
    let import: Request = serde_json::from_value(json!({
        "type": "inbox.add", "req": "r2", "id": "1793534400101-flows",
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": {}, "imported": true,
            "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}
    }))
    .unwrap();
    assert!(admit(&import, Source::Remote).is_err());
    assert!(admit(&import, Source::Hud).is_ok());
    let save: Request =
        serde_json::from_value(json!({"type": "flows.save", "req": "r3", "repo": "acme/demo"}))
            .unwrap();
    assert!(admit(&save, Source::Remote).is_err());
    assert!(admit(&save, Source::Hud).is_ok());
    let stamped: Request = serde_json::from_value(json!({
        "type": "inbox.add", "req": "r4", "id": "1793534400102-flows",
        "doc": {"kind": "flows", "repo": "acme/demo", "layer": {}, "via": "phone",
            "at": "2026-11-01T12:00:00.000Z", "doneAt": null, "note": null}
    }))
    .unwrap();
    assert!(
        admit(&stamped, Source::Hud).is_err(),
        "`via` is the gateway's stamp"
    );
}

#[test]
fn a_user_flow_in_a_file_with_its_kind_names_its_own_command() {
    // Task 12's carry: a permanent positive case of `new_commands`.
    let text = json!({"jarvis": 1, "flows": {"f1": {
        "name": "Docs", "kind": "code",
        "own": [{
            "id": "o1", "point": "beforePr",
            "kind": {"kind": "command", "command": "pnpm audit --prod"},
            "name": "Audit",
            "settings": {"on": true, "decides": "automatic", "runWhen": {"kind": "always"},
                "ifFails": "stop", "options": {"kind": "none"}}
        }]
    }}});
    let content = flow_file::parse(&text.to_string()).unwrap();
    assert_eq!(
        flow_file::new_commands(&FileContent::default(), &content),
        ["pnpm audit --prod".to_owned()]
    );
}

#[test]
fn the_flow_file_card_sample_is_what_the_engine_asks() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/samples/question-flow-file.json"
    ))
    .unwrap();
    let text = json!({"jarvis": 1, "flows": {"feature": {
        "steps": {
            "implement": {"instructions": "Keep each change small."},
            "review": {"on": false}
        },
        "own": [{
            "id": "o1", "point": "afterImplement",
            "kind": {"kind": "command", "command": "npm run lint"},
            "name": "Lint",
            "settings": {"on": true, "decides": "automatic", "runWhen": {"kind": "always"},
                "ifFails": "stop", "options": {"kind": "none"}}
        }]
    }}});
    let content = flow_file::parse(&text.to_string()).unwrap();
    let none = FileContent::default();
    assert_eq!(
        serde_json::to_value(flow_file::diff(&none, &content)).unwrap(),
        sample["changes"]
    );
    assert_eq!(
        serde_json::to_value(flow_file::new_commands(&none, &content)).unwrap(),
        sample["newCommands"]
    );
}

// ---------------------------------------------------------------------------------------------
// Fix round 1: Rulings R32 to R35.

/// A user flow of `kind` named `name`, whole, as a new flow's patch.
fn user_flow(name: &str, kind: &str) -> Value {
    json!({"name": name, "kind": kind})
}

/// A flow file holding `flows` and `label_rules`.
fn file_of(flows: &Value, label_rules: Option<&Value>) -> String {
    let mut file = json!({"jarvis": 1, "flows": flows});
    if let Some(rules) = label_rules {
        file["labelRules"] = rules.clone();
    }
    file.to_string()
}

/// `inbox` with a newer taken `flows` doc of acme/demo holding `layer`.
fn set_here(inbox: &mut BTreeMap<InboxId, InboxDoc>, layer: &Value) {
    let n = inbox.len();
    inbox.insert(
        id(&format!("17935344009{n:02}-flows")),
        saved(layer, &format!("2026-11-01T12:{n:02}:00.000Z"), None),
    );
}

/// `state` after `text` (blob `blob`) was read and Use it answered.
fn accepted(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    blob: &str,
    text: &str,
) -> HudState {
    let offered = read(state, inbox, found(blob, text))
        .unwrap()
        .state
        .unwrap();
    answer(&offered, inbox, file_card::USE_IT)
}

/// The name of `repo`'s flow `id` as `state` and `inbox` resolve it; none for no such flow.
fn name_of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, flow: &str) -> Option<String> {
    flow::flows_of(state, inbox, &demo())
        .flows
        .into_iter()
        .find(|view| view.id.as_str() == flow)
        .map(|view| view.name)
}

#[test]
fn a_new_flows_id_comes_from_the_doc_and_is_not_a_counter() {
    // The HUD mints a new flow's id once (`f` and 12 random characters, R32): the engine takes
    // it from the doc as it is; two new flows are two ids.
    let (state, mut inbox, _) = boarded();
    set_here(
        &mut inbox,
        &json!({"flows": {
            "fk3x9m2q7a1b0": user_flow("Docs", "code"),
            "fz8w4n6p0c2d5": user_flow("Spikes", "research")
        }}),
    );
    assert_eq!(
        name_of(&state, &inbox, "fk3x9m2q7a1b0").as_deref(),
        Some("Docs")
    );
    assert_eq!(
        name_of(&state, &inbox, "fz8w4n6p0c2d5").as_deref(),
        Some("Spikes")
    );
}

#[test]
fn an_old_counter_id_is_still_a_valid_flow_id() {
    for id in ["f1", "f12", "o1"] {
        if id.starts_with('f') {
            assert!(FlowId::new(id).is_ok(), "{id}");
        } else {
            assert!(crate::domain::flow::OwnStepId::new(id).is_ok(), "{id}");
        }
    }
}

#[test]
fn a_bad_flow_id_is_refused() {
    let long = format!("f{}", "1".repeat(17));
    for id in ["F1", "fAb", "f-x", "f", "f ab", long.as_str(), "g1"] {
        assert!(FlowId::new(id).is_err(), "{id}");
    }
    assert!(FlowId::new(format!("f{}", "a".repeat(16))).is_ok());
    let long_own = format!("o{}", "1".repeat(17));
    for id in ["O1", "o-1", "o", long_own.as_str()] {
        assert!(crate::domain::flow::OwnStepId::new(id).is_err(), "{id}");
    }
    assert!(crate::domain::flow::OwnStepId::new("oa1b2c3d4e5f6").is_ok());
}

#[test]
fn the_file_and_set_here_merge_by_id_with_set_here_over_the_file() {
    let (state, mut inbox, _) = boarded();
    let text = file_of(
        &json!({"fk3x9m2q7a1b0": {"name": "Docs", "kind": "code",
            "steps": {"qa": {"on": false}, "checks": {"ifFails": "retry"}}}}),
        None,
    );
    let used = accepted(&state, &inbox, "b1", &text);
    set_here(
        &mut inbox,
        &json!({"flows": {"fk3x9m2q7a1b0": {"steps": {"qa": {"on": true}}}}}),
    );

    let docs = flow::flow_of(
        &used,
        &inbox,
        "acme/demo",
        &FlowId::new("fk3x9m2q7a1b0").unwrap(),
    );

    assert_eq!(qa_of(&docs), (true, FlowSource::SetHere));
    let checks = docs
        .steps
        .iter()
        .find(|step| step.key == StepKey::BuiltIn(BuiltInStep::Checks))
        .unwrap();
    assert_eq!(checks.sources.if_fails, FlowSource::RepoFile);
    assert_eq!(docs.name, "Docs");
}

#[test]
fn two_machines_flows_from_one_file_stay_two_flows() {
    let (state, mut inbox, _) = boarded();
    set_here(
        &mut inbox,
        &json!({"flows": {"fb2c4d6e8f0a1": {"name": "Mine", "kind": "code",
            "steps": {"qa": {"on": true}}}}}),
    );
    let text = file_of(
        &json!({"fa1b3c5d7e9f0": {"name": "Theirs", "kind": "code",
            "steps": {"qa": {"on": false}}}}),
        None,
    );

    let used = accepted(&state, &inbox, "b1", &text);

    assert_eq!(
        name_of(&used, &inbox, "fb2c4d6e8f0a1").as_deref(),
        Some("Mine")
    );
    assert_eq!(
        name_of(&used, &inbox, "fa1b3c5d7e9f0").as_deref(),
        Some("Theirs")
    );
    let theirs = flow::flow_of(
        &used,
        &inbox,
        "acme/demo",
        &FlowId::new("fa1b3c5d7e9f0").unwrap(),
    );
    let mine = flow::flow_of(
        &used,
        &inbox,
        "acme/demo",
        &FlowId::new("fb2c4d6e8f0a1").unwrap(),
    );
    assert!(!qa_of(&theirs).0);
    assert!(qa_of(&mine).0);
}

#[test]
fn the_same_id_with_another_kind_is_named_on_the_file_card_and_left_out() {
    let (state, mut inbox, _) = boarded();
    set_here(
        &mut inbox,
        &json!({"flows": {"f1": user_flow("Docs", "code")}}),
    );
    let text = file_of(
        &json!({
            "f1": user_flow("Spikes", "research"),
            "feature": {"steps": {"qa": {"on": false}}}
        }),
        None,
    );

    let offered = read(&state, &inbox, found("b1", &text))
        .unwrap()
        .state
        .unwrap();

    let Some(Question::FlowFile {
        left_out, changes, ..
    }) = card(&offered)
    else {
        panic!("no card");
    };
    assert_eq!(
        left_out,
        &["Spikes in the file has the id of your flow Docs, with another kind".to_owned()]
    );
    assert!(
        changes.iter().all(|change| !change.key.starts_with("f1")),
        "{changes:?}"
    );
    let used = answer(&offered, &inbox, file_card::USE_IT);
    let docs = flow::flow_of(&used, &inbox, "acme/demo", &FlowId::new("f1").unwrap());
    assert_eq!(
        (docs.name.as_str(), docs.kind),
        ("Docs", flow::FlowKind::Code)
    );
    assert_eq!(
        qa_of(&feature(&used, &inbox)),
        (false, FlowSource::RepoFile),
        "the rest is taken"
    );
}

#[test]
fn a_rename_set_here_over_the_files_flow_is_no_conflict() {
    let (state, mut inbox, _) = boarded();
    let text = file_of(&json!({"f1": user_flow("Docs", "code")}), None);
    let used = accepted(&state, &inbox, "b1", &text);
    set_here(&mut inbox, &json!({"flows": {"f1": {"name": "Documents"}}}));

    assert_eq!(name_of(&used, &inbox, "f1").as_deref(), Some("Documents"));
    let newer = read(
        &used,
        &inbox,
        found(
            "b2",
            &file_of(
                &json!({"f1": {
        "name": "Docs", "kind": "code", "steps": {"qa": {"on": false}}}}),
                None,
            ),
        ),
    )
    .unwrap()
    .state
    .unwrap();
    let Some(Question::FlowFile { left_out, .. }) = card(&newer) else {
        panic!("no card");
    };
    assert_eq!(left_out, &Vec::<String>::new());
}

#[test]
fn a_flow_under_a_lower_layers_id_takes_its_kind() {
    // Ruling R36 (it replaces R32's refusal of any lower layer's id): the same kind under a
    // lower layer's id merges by id; another kind is refused, naming the flow, its kind and
    // the layer that fixes it.
    let (state, mut inbox, _) = boarded();
    let used = accepted(
        &state,
        &inbox,
        "b1",
        &file_of(&json!({"f2": user_flow("Docs", "code")}), None),
    );
    inbox.insert(
        id("1793534400001-my-defaults"),
        serde_json::from_value(json!({
            "kind": "myDefaults",
            "flows": {"flows": {"f1": user_flow("Mine", "code")}},
            "at": "2026-11-01T11:59:00.000Z",
            "doneAt": "2026-11-01T11:59:00.000Z",
            "note": null
        }))
        .unwrap(),
    );
    for flow in ["f1", "f2"] {
        let doc = saved(
            &json!({"flows": {flow: user_flow("Again", "code")}}),
            "2026-11-01T13:00:00.000Z",
            None,
        );
        assert_eq!(
            flow::refusal(&used, &doc, &inbox),
            None,
            "{flow}: the same kind merges"
        );
    }
    for (flow, words) in [
        ("f1", "Mine is a code flow in My defaults"),
        ("f2", "Docs is a code flow in the flow file"),
    ] {
        let doc = saved(
            &json!({"flows": {flow: user_flow("Again", "research")}}),
            "2026-11-01T13:00:00.000Z",
            None,
        );
        let refused = flow::refusal(&used, &doc, &inbox).unwrap_or_default();
        assert!(refused.contains(words), "{flow}: {refused}");
    }
}

#[test]
fn a_kind_change_over_a_kind_less_patch_is_refused() {
    // The re-review's probe: a patch with no kind first, then a doc that names another kind.
    let (state, mut inbox, _) = boarded();
    let used = accepted(
        &state,
        &inbox,
        "b1",
        &file_of(&json!({"f2": user_flow("Docs", "code")}), None),
    );
    let research = saved(
        &json!({"flows": {"f2": {"kind": "research"}}}),
        "2026-11-01T14:00:00.000Z",
        None,
    );
    let words = "Docs is a code flow in the flow file";
    let refused = flow::refusal(&used, &research, &inbox).unwrap_or_default();
    assert!(refused.contains(words), "with no earlier doc: {refused}");
    set_here(&mut inbox, &json!({"flows": {"f2": {"name": "Documents"}}}));
    let refused = flow::refusal(&used, &research, &inbox).unwrap_or_default();
    assert!(
        refused.contains("Documents is a code flow in the flow file"),
        "over a kind-less patch (named as the flow reads now): {refused}"
    );
}

#[test]
fn a_restore_that_would_change_a_kind_is_refused() {
    let (state, mut inbox, _) = boarded();
    set_here(
        &mut inbox,
        &json!({"flows": {"f2": user_flow("Spikes", "research")}}),
    );
    let older = inbox.keys().last().unwrap().clone();
    set_here(&mut inbox, &json!({}));
    let used = accepted(
        &state,
        &inbox,
        "b1",
        &file_of(&json!({"f2": user_flow("Docs", "code")}), None),
    );
    let mark: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/demo", "layer": {}, "restores": older.as_str(),
        "at": "2026-11-01T14:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    let restore = flow_file::restored(&inbox, mark).unwrap();

    let refused = flow::refusal(&used, &restore, &inbox).unwrap_or_default();

    assert!(
        refused.contains("Docs is a code flow in the flow file"),
        "{refused}"
    );
}

#[test]
fn a_label_rule_in_the_file_names_the_files_flow_after_accept() {
    let (state, inbox, _) = boarded();
    let text = file_of(
        &json!({"f7x2c9v4b1n3m": user_flow("Docs", "code")}),
        Some(&json!([{"label": "docs", "flow": "f7x2c9v4b1n3m"}])),
    );

    let used = accepted(&state, &inbox, "b1", &text);

    let rules = flow::label_rules(&used, &inbox, "acme/demo");
    assert_eq!(rules[0].flow.as_str(), "f7x2c9v4b1n3m");
    assert!(flow::has_flow(&used, &inbox, "acme/demo", &rules[0].flow));
}

#[test]
fn export_then_import_on_a_second_store_keeps_the_ids() {
    let (state, mut inbox, _) = boarded();
    set_here(
        &mut inbox,
        &json!({"flows": {"fk3x9m2q7a1b0": {
            "name": "Docs", "kind": "code",
            "own": [{
                "id": "oa1b2c3d4e5f6", "point": "afterImplement",
                "kind": {"kind": "command", "command": "npm run lint"},
                "name": "Lint",
                "settings": {"on": true, "decides": "automatic", "runWhen": {"kind": "always"},
                    "ifFails": "stop", "options": {"kind": "none"}}
            }]
        }}}),
    );
    let text = flow_file::write(&FileContent::from_layer(&flow::own_layer(
        &state,
        &inbox,
        &demo(),
    )));

    let imported =
        flow_file::import(&HudState::default(), &BTreeMap::new(), &demo(), &text).unwrap();

    let layer = imported.layer.unwrap();
    let docs = &layer.flows[&FlowId::new("fk3x9m2q7a1b0").unwrap()];
    assert_eq!(docs.own.as_ref().unwrap()[0].id.as_str(), "oa1b2c3d4e5f6");
}

#[test]
fn a_layer_has_no_own_step_counter() {
    // R33: the HUD mints an own step's id; the layer counts nothing.
    let layer = serde_json::to_value(flow::FlowLayer::default()).unwrap();
    assert!(layer.get("ownIds").is_none(), "{layer}");
}

#[test]
fn a_file_removed_after_accept_asks_and_names_what_would_go() {
    let (state, inbox, _) = boarded();
    let used = accepted(&state, &inbox, "b1", &file_text("npm run lint"));

    let asked = read(&used, &inbox, FileRead::Missing)
        .unwrap()
        .state
        .unwrap();

    let Some(Question::FlowFile {
        blob,
        first,
        changes,
        ..
    }) = card(&asked)
    else {
        panic!("the removed file asks");
    };
    assert_eq!((blob.as_str(), *first), (flow_file::NO_FILE, false));
    assert!(
        changes
            .iter()
            .any(|change| change.key == "feature.qa.on" && change.to.as_deref() == Some("on")),
        "{changes:?}"
    );
    assert_eq!(
        qa_of(&feature(&asked, &inbox)),
        (false, FlowSource::RepoFile),
        "nothing goes before the Yes"
    );
}

#[test]
fn accept_of_a_removed_file_drops_the_layer() {
    let (state, inbox, _) = boarded();
    let used = accepted(&state, &inbox, "b1", &file_text("npm run lint"));
    let asked = read(&used, &inbox, FileRead::Missing)
        .unwrap()
        .state
        .unwrap();

    let dropped = answer(&asked, &inbox, file_card::ACCEPT);

    assert_eq!(
        qa_of(&feature(&dropped, &inbox)),
        (true, FlowSource::Default)
    );
    assert!(flow_file::accepted_layer(&dropped, &demo()).is_none());
    assert!(
        read(&dropped, &inbox, FileRead::Missing).is_none(),
        "no file, no layer: nothing"
    );
}

#[test]
fn keep_my_version_of_a_removed_file_keeps_it_and_asks_again_only_after_a_change() {
    let (state, inbox, _) = boarded();
    let used = accepted(&state, &inbox, "b1", &file_text("npm run lint"));
    let asked = read(&used, &inbox, FileRead::Missing)
        .unwrap()
        .state
        .unwrap();

    let kept = answer(&asked, &inbox, file_card::KEEP_MY_VERSION);

    assert_eq!(
        qa_of(&feature(&kept, &inbox)),
        (false, FlowSource::RepoFile)
    );
    assert!(
        read(&kept, &inbox, FileRead::Missing).is_none(),
        "the same removal asks once"
    );
    let not_now = answer(
        &read(&used, &inbox, FileRead::Missing)
            .unwrap()
            .state
            .unwrap(),
        &inbox,
        file_card::NOT_NOW,
    );
    assert!(read(&not_now, &inbox, FileRead::Missing).is_none());
    assert!(
        card(
            &read(&kept, &inbox, found("b2", &file_text("npm audit")))
                .unwrap()
                .state
                .unwrap()
        )
        .is_some(),
        "a new file asks again"
    );
}

#[test]
fn a_failed_read_writes_its_line_once_per_repository_per_batch() {
    let (state, inbox) = begin(&HudState::default(), START);
    let read_board = WorkOutcome::Board(BoardRead {
        rows: vec![row("acme/demo", 15), row("acme/demo", 16)],
        iteration: Some("Sprint 12".to_owned()),
        repos: BTreeSet::from([demo()]),
        board: None,
        holds: Vec::new(),
        hashes: BTreeMap::new(),
        resumed: false,
        gone: BTreeMap::new(),
        adopted: BTreeMap::new(),
    });
    let state = apply_at(&state, &inbox, &result(START, read_board))
        .unwrap()
        .state
        .unwrap();

    let once = read(&state, &inbox, FileRead::Failed("fatal: one".to_owned()))
        .unwrap()
        .state
        .unwrap();
    let lines = |state: &HudState, n: &str| -> usize {
        state.items[&crate::domain::examples::item_id(n)]
            .history
            .values()
            .filter(|line| line.contains("was not read"))
            .count()
    };
    assert_eq!(
        (lines(&once, "acme-demo-15"), lines(&once, "acme-demo-16")),
        (1, 0)
    );
    assert!(
        read(&once, &inbox, FileRead::Failed("fatal: two".to_owned())).is_none(),
        "a second failure in the same batch, other words too, writes nothing"
    );
}

// ---------------------------------------------------------------------------------------------
// Fix round 2.

#[test]
fn a_flow_saved_and_accepted_back_can_still_be_changed_here() {
    // The D19 round trip: a flow made here, saved to the repository, merged, read back and
    // accepted; a later doc that changes it, and a Restore of an older version that holds it,
    // are taken; so is a doc that adds it anew with the same kind (Ruling R36).
    let (state, mut inbox, _) = boarded();
    let made = json!({"flows": {"fk3x9m2q7a1b0": {"name": "Docs", "kind": "code"}}});
    set_here(&mut inbox, &made);
    let older = inbox.keys().last().unwrap().clone();
    let text = flow_file::write(&FileContent::from_layer(&flow::own_layer(
        &state,
        &inbox,
        &demo(),
    )));
    let used = accepted(&state, &inbox, "b1", &text);
    assert!(flow_file::accepted_layer(&used, &demo()).is_some());

    let changed = saved(
        &json!({"flows": {"fk3x9m2q7a1b0": {"name": "Docs", "kind": "code",
            "steps": {"qa": {"on": false}}}}}),
        "2026-11-01T13:00:00.000Z",
        None,
    );
    assert_eq!(
        flow::refusal(&used, &changed, &inbox),
        None,
        "a change of it is taken"
    );
    let restore: InboxDoc = serde_json::from_value(json!({
        "kind": "flows", "repo": "acme/demo", "layer": {}, "restores": older.as_str(),
        "at": "2026-11-01T13:00:00.000Z", "doneAt": null, "note": null
    }))
    .unwrap();
    let restore = flow_file::restored(&inbox, restore).unwrap();
    assert_eq!(
        flow::refusal(&used, &restore, &inbox),
        None,
        "a Restore of it is taken"
    );

    let mut without = inbox.clone();
    set_here(&mut without, &json!({}));
    let added_again = saved(&made, "2026-11-01T14:00:00.000Z", None);
    assert_eq!(
        flow::refusal(&used, &added_again, &without),
        None,
        "a doc that adds it anew, of the same kind, merges by id (Ruling R36)"
    );
}

#[test]
fn a_failed_read_goes_to_the_first_live_item_of_the_repository() {
    let (mut state, inbox, _) = boarded();
    // An Item of a batch the workspace no longer holds, first in order: no line goes there.
    let mut old = state.items[&crate::domain::examples::item_id("acme-demo-15")].clone();
    old.batch = Some(crate::domain::BatchId::new("b9").unwrap());
    state
        .items
        .shift_insert(0, crate::domain::examples::item_id("acme-demo-14"), old);

    let next = read(&state, &inbox, FileRead::Failed("fatal: gone".to_owned()))
        .unwrap()
        .state
        .unwrap();

    let lines = |n: &str| {
        next.items[&crate::domain::examples::item_id(n)]
            .history
            .values()
            .filter(|line| line.contains("was not read"))
            .count()
    };
    assert_eq!((lines("acme-demo-14"), lines("acme-demo-15")), (0, 1));
}

#[test]
fn an_import_names_and_leaves_out_a_kind_change_of_an_own_flow() {
    let mut inbox = BTreeMap::new();
    inbox.insert(
        id("1793534400001-flows"),
        saved(
            &json!({"flows": {"f1": user_flow("Docs", "code")}}),
            "2026-11-01T10:00:00.000Z",
            None,
        ),
    );
    let text = file_of(
        &json!({"f1": user_flow("Spikes", "research"),
            "feature": {"steps": {"qa": {"on": false}}}}),
        None,
    );

    let imported = flow_file::import(&HudState::default(), &inbox, &demo(), &text).unwrap();

    assert_eq!(
        imported.left_out,
        ["Spikes in the file has the id of your flow Docs, with another kind".to_owned()]
    );
    let layer = imported.layer.unwrap();
    assert_eq!(
        layer.flows[&FlowId::new("f1").unwrap()].kind,
        Some(flow::FlowKind::Code),
        "the own flow stays"
    );
    assert!(
        imported
            .changes
            .iter()
            .all(|change| !change.key.starts_with("f1"))
    );
}

// ---------------------------------------------------------------------------------------------
// Fix round 4: Ruling R36 on the `myDefaults` doc and on a newer version of the file.

/// A `myDefaults` doc whose flows layer is `layer`, at `at`; taken when `taken`.
fn my_defaults(layer: &Value, at: &str, taken: bool) -> InboxDoc {
    serde_json::from_value(json!({
        "kind": "myDefaults", "flows": layer,
        "at": at, "doneAt": taken.then_some(at), "note": null
    }))
    .unwrap()
}

/// The kind of acme/demo's flow `flow` as `state` and `inbox` resolve it.
fn kind_of(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, flow: &str) -> flow::FlowKind {
    flow::flow_of(state, inbox, "acme/demo", &FlowId::new(flow).unwrap()).kind
}

#[test]
fn my_defaults_cannot_change_the_kind_of_a_repositorys_file_flow() {
    // The re-review's probe 1: the accepted file holds f2 as code; a My defaults doc that
    // names f2 research would sit under the file and make it Research in that repository.
    let (state, mut inbox, _) = boarded();
    let used = accepted(
        &state,
        &inbox,
        "b1",
        &file_of(&json!({"f2": user_flow("Docs", "code")}), None),
    );
    let doc = my_defaults(
        &json!({"flows": {"f2": user_flow("Spikes", "research")}}),
        "2026-11-01T13:00:00.000Z",
        false,
    );

    let refused = flow::refusal(&used, &doc, &inbox).unwrap_or_default();

    assert_eq!(refused, "Docs is a code flow in the flow file of acme/demo");
    // What the refusal keeps: were the doc taken, the file's flow would change kind.
    inbox.insert(
        id("1793534400950-my-defaults"),
        my_defaults(
            &json!({"flows": {"f2": user_flow("Spikes", "research")}}),
            "2026-11-01T13:00:00.000Z",
            true,
        ),
    );
    assert_eq!(
        kind_of(&used, &inbox, "f2"),
        flow::FlowKind::Research,
        "the probe: the lowest layer that names a kind is the one the flow is built from"
    );
}

#[test]
fn my_defaults_cannot_change_the_kind_of_their_own_flow() {
    // The re-review's probe 2: My defaults hold f1 as code; a newer My defaults doc that names
    // it research would change it in every repository.
    let (state, mut inbox, _) = boarded();
    inbox.insert(
        id("1793534400001-my-defaults"),
        my_defaults(
            &json!({"flows": {"f1": user_flow("Mine", "code")}}),
            "2026-11-01T11:59:00.000Z",
            true,
        ),
    );
    let doc = my_defaults(
        &json!({"flows": {"f1": user_flow("Mine", "research")}}),
        "2026-11-01T13:00:00.000Z",
        false,
    );

    let refused = flow::refusal(&state, &doc, &inbox).unwrap_or_default();

    assert_eq!(refused, "Mine is a code flow in My defaults");
}

#[test]
fn my_defaults_cannot_change_the_kind_of_a_flow_set_in_a_repository() {
    // A flow only the repository's own newest layer holds, with a rename of a My defaults
    // flow beside it: the first is named with its repository, the second once.
    let (state, mut inbox, _) = boarded();
    inbox.insert(
        id("1793534400001-my-defaults"),
        my_defaults(
            &json!({"flows": {"f1": user_flow("Mine", "code")}}),
            "2026-11-01T11:59:00.000Z",
            true,
        ),
    );
    set_here(
        &mut inbox,
        &json!({"flows": {
            "f1": {"name": "Ours"},
            "f3": user_flow("Spikes", "research")
        }}),
    );
    let doc = my_defaults(
        &json!({"flows": {
            "f1": user_flow("Mine", "brainstorm"),
            "f3": user_flow("Other", "code")
        }}),
        "2026-11-01T13:00:00.000Z",
        false,
    );

    let refused = flow::refusal(&state, &doc, &inbox).unwrap_or_default();

    assert_eq!(
        refused.lines().collect::<Vec<_>>(),
        [
            "Mine is a code flow in My defaults",
            "Spikes is a research flow in acme/demo"
        ]
    );
}

#[test]
fn my_defaults_take_a_flow_of_the_same_kind_under_a_repositorys_id() {
    // Ruling R36's other half, for My defaults: the same kind under the id of a repository's
    // flow, and their own flow sent again, merge by id.
    let (state, mut inbox, _) = boarded();
    let used = accepted(
        &state,
        &inbox,
        "b1",
        &file_of(&json!({"f2": user_flow("Docs", "code")}), None),
    );
    inbox.insert(
        id("1793534400001-my-defaults"),
        my_defaults(
            &json!({"flows": {"f1": user_flow("Mine", "research")}}),
            "2026-11-01T11:59:00.000Z",
            true,
        ),
    );
    set_here(
        &mut inbox,
        &json!({"flows": {"f3": user_flow("Spikes", "research")}}),
    );
    let doc = my_defaults(
        &json!({"flows": {
            "f1": user_flow("Mine", "research"),
            "f2": user_flow("Docs", "code"),
            "f3": user_flow("Spikes", "research"),
            "f9": user_flow("New", "brainstorm")
        }}),
        "2026-11-01T13:00:00.000Z",
        false,
    );

    assert_eq!(flow::refusal(&used, &doc, &inbox), None);
}

#[test]
fn a_newer_file_cannot_change_the_kind_of_the_accepted_files_flow() {
    // The same rule on the file card: the accepted file fixes f2 as code, so a newer version
    // that names it research has that flow left out and named. The card says that Docs goes
    // before the Yes, and Accept never makes f2 Research.
    let (state, inbox, _) = boarded();
    let used = accepted(
        &state,
        &inbox,
        "b1",
        &file_of(&json!({"f2": user_flow("Docs", "code")}), None),
    );

    let newer = read(
        &used,
        &inbox,
        found(
            "b2",
            &file_of(&json!({"f2": user_flow("Spikes", "research")}), None),
        ),
    )
    .unwrap()
    .state
    .unwrap();

    let Some(Question::FlowFile {
        left_out, changes, ..
    }) = card(&newer)
    else {
        panic!("no card");
    };
    assert_eq!(
        left_out,
        &["Spikes in the file has the id of your flow Docs, with another kind".to_owned()]
    );
    let goes: Vec<_> = changes
        .iter()
        .map(|change| {
            (
                change.key.as_str(),
                change.from.as_deref(),
                change.to.as_deref(),
            )
        })
        .collect();
    assert_eq!(goes, [("f2", Some("Docs"), None)]);
    assert_eq!(kind_of(&newer, &inbox, "f2"), flow::FlowKind::Code);
    let taken = answer(&newer, &inbox, file_card::ACCEPT);
    assert_eq!(name_of(&taken, &inbox, "f2"), None, "f2 is never Research");
}

/// What the answer `answer`, sent at `at`, to acme/demo's open flow file card commits.
fn answered_at(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    answer: &str,
    at: &str,
) -> Patch {
    let asked = card(state).unwrap().clone();
    let mut doc = taken_answer(file_card::card_id(&demo()).as_str(), &asked, answer);
    if let InboxDoc::Answer { done_at, .. } = &mut doc {
        *done_at = None;
    }
    let now = crate::domain::Timestamp::new(at).unwrap();
    let taking = take(
        state,
        inbox,
        &id("1793534400100-answer"),
        &doc,
        &WorkContext {
            wake: Wake { now: &now },
            clones: &[],
            write_guard: false,
            ports: &crate::domain::dispatch::PortFacts::default(),
            windows: None,
            workspace: None,
            machines: &[],
            failed_clones: &[],
            idle_sessions: &[],
        },
        BoardCommit::Landed,
    );
    match taking {
        Some(Taking::Taken(patch)) => patch,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_yes_to_an_offer_gone_stale_asks_the_card_again() {
    // Ruling R37: the offer is judged again at the Yes. The card offers f9 as research; a
    // `flows` doc then adds f9 as code; Use it is not taken as a Yes, the card is asked again
    // with the flow left out, and f9 is never Research.
    let (state, mut inbox, _) = boarded();
    let text = file_of(
        &json!({
            "f9": user_flow("Spikes", "research"),
            "feature": {"steps": {"qa": {"on": false}}}
        }),
        None,
    );
    let offered = read(&state, &inbox, found("b1", &text))
        .unwrap()
        .state
        .unwrap();
    let first_card = card(&offered).unwrap().clone();
    set_here(
        &mut inbox,
        &json!({"flows": {"f9": user_flow("Docs", "code")}}),
    );

    let patch = answered_at(&offered, &inbox, file_card::USE_IT, MINUTE_ON);

    let note = patch.inbox.values().next().and_then(note_of_any);
    assert_eq!(note, Some("superseded"), "the Yes is not taken as a Yes");
    let again = patch.state.unwrap();
    assert!(flow_file::accepted_layer(&again, &demo()).is_none());
    assert_eq!(kind_of(&again, &inbox, "f9"), flow::FlowKind::Code);
    let Some(Question::FlowFile {
        left_out,
        changes,
        blob,
        first,
        asked_at,
        ..
    }) = card(&again)
    else {
        panic!("the card is asked again");
    };
    assert_eq!(
        left_out,
        &["Spikes in the file has the id of your flow Docs, with another kind".to_owned()]
    );
    assert!(
        changes.iter().all(|change| !change.key.starts_with("f9")),
        "{changes:?}"
    );
    assert_eq!((blob.as_str(), *first), ("b1", true));
    assert_ne!(asked_at, first_card.asked_at(), "a new askedAt");
    assert_eq!(patch.asked, [file_card::card_id(&demo())]);

    // The card asked again is what its Yes takes.
    let used = answer(&again, &inbox, file_card::USE_IT);
    assert_eq!(kind_of(&used, &inbox, "f9"), flow::FlowKind::Code);
    assert_eq!(
        qa_of(&feature(&used, &inbox)),
        (false, FlowSource::RepoFile),
        "the rest is taken"
    );
}
