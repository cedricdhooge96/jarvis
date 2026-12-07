//! The flow module's rules, in the glossary's words (P4 Task 1).

use serde_json::{Value, json};

use super::*;

fn flow_id(text: &str) -> FlowId {
    FlowId::new(text).unwrap()
}

fn built(id: &str) -> Flow {
    built_in()
        .into_iter()
        .find(|flow| flow.id.as_str() == id)
        .unwrap()
}

fn layer(value: &Value) -> FlowLayer {
    serde_json::from_value(value.clone()).unwrap()
}

fn resolved(id: &str, layers: &[(FlowSource, &FlowLayer)]) -> ResolvedFlow {
    resolve(&flow_id(id), layers).unwrap()
}

fn taken(kind_fields: &Value, done_at: &str) -> InboxDoc {
    let mut doc = kind_fields.clone();
    doc["at"] = json!("2026-11-22T09:00:00.000Z");
    doc["doneAt"] = json!(done_at);
    doc["note"] = Value::Null;
    serde_json::from_value(doc).unwrap()
}

fn inbox(docs: Vec<(&str, InboxDoc)>) -> BTreeMap<InboxId, InboxDoc> {
    docs.into_iter()
        .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
        .collect()
}

fn on(flow: &Flow, step: BuiltInStep) -> bool {
    flow.steps[&step].on
}

fn decides(flow: &Flow, step: BuiltInStep) -> Decides {
    flow.steps[&step].decides
}

/// The plan's table "The built-in flows", read from `fixtures/flows.json`.
#[test]
fn the_six_built_in_flows_match_fixtures_flows_json() {
    use BuiltInStep as S;
    let ids: Vec<String> = built_in().iter().map(|flow| flow.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "feature",
            "quick-fix",
            "quick-task",
            "research",
            "brainstorm",
            "review-request"
        ]
    );
    for flow in built_in() {
        let keys: Vec<BuiltInStep> = flow.steps.keys().copied().collect();
        let mut listed = steps(flow.kind).to_vec();
        listed.sort();
        assert_eq!(keys, listed, "{}", flow.id);
        for step in steps(flow.kind) {
            if let Some(fixed) = fixed_decides(flow.kind, *step) {
                assert_eq!(decides(&flow, *step), fixed, "{} {step:?}", flow.id);
            }
            if required(flow.kind, *step) {
                assert!(on(&flow, *step), "{} {step:?}", flow.id);
            }
        }
    }
    let feature = built("feature");
    assert_eq!(decides(&feature, S::Plan), Decides::AskMe);
    assert_eq!(feature.steps[&S::Plan].run_when, RunWhen::RatingAsks);
    assert!(!on(&feature, S::Design));
    assert!(on(&feature, S::Qa));
    assert_eq!(decides(&feature, S::Merge), Decides::AskMe);
    assert_eq!(
        feature.steps[&S::Plan].options,
        StepOptions::Plan {
            fields: vec![
                PlanField::Outcome,
                PlanField::Approach,
                PlanField::Changes,
                PlanField::NotDoing,
                PlanField::DoneWhen,
                PlanField::YouDecide
            ],
            word_limit: 120,
        }
    );
    let quick_fix = built("quick-fix");
    assert_eq!(decides(&quick_fix, S::Plan), Decides::Automatic);
    assert!(matches!(
        &quick_fix.steps[&S::Plan].options,
        StepOptions::Plan { fields, word_limit: 57, .. } if fields[0] == PlanField::DoneWhen
    ));
    assert!(!on(&quick_fix, S::Qa));
    let quick_task = built("quick-task");
    assert_eq!(
        quick_task.steps[&S::Issue].options,
        StepOptions::Issue {
            creation: IssueCreation::NoIssue
        }
    );
    for off in [S::Claim, S::Design, S::Plan, S::Qa, S::AfterMerge] {
        assert!(!on(&quick_task, off), "quick task {off:?}");
    }
    assert_eq!(decides(&quick_task, S::Merge), Decides::AskMe);
    let research = built("research");
    assert!(!on(&research, S::Claim));
    assert_eq!(decides(&research, S::Report), Decides::AskMe);
    let brainstorm = built("brainstorm");
    assert_eq!(brainstorm.kind, FlowKind::Brainstorm);
    for step in [S::Questions, S::Approaches, S::ShortDesign] {
        assert_eq!(decides(&brainstorm, step), Decides::AskMe);
    }
    // The defaults are today's: one Claude reviewer on the highest model, blocking on Critical and
    // Important findings for two rounds; squash; the rater on c2 at high, facts.
    assert_eq!(
        serde_json::to_value(&feature.steps[&S::Review].options).unwrap(),
        json!({"kind": "review", "reviewers": [{"kind": "claude", "class": null, "effort": null}],
            "blocksOn": ["critical", "important"], "fixRounds": 2, "focus": null})
    );
    assert_eq!(
        serde_json::to_value(&feature.steps[&S::Rate].options).unwrap(),
        json!({"kind": "rate", "model": {"class": "c2", "effort": "high"}, "access": "facts",
            "trusted": false})
    );
}

/// D1, §7: DEFAULT, then MY DEFAULT, REPO FILE and SET HERE, each value from the newest
/// layer that sets it.
#[test]
fn flow_layers_read_default_my_default_repo_file_set_here() {
    let mine = layer(&json!({"flows": {"feature": {"steps": {
        "merge": {"options": {"kind": "merge", "method": "rebase", "missingApprovals": "ask"}},
        "implement": {"instructions": "Mine."}}}}}));
    let file = layer(&json!({"flows": {"feature": {"steps": {
        "implement": {"instructions": "The file's."},
        "checks": {"ifFails": "askMe"}}}}}));
    let here = layer(&json!({"flows": {"feature": {"steps": {
        "checks": {"ifFails": "retry"}}}}}));
    let flow = resolved(
        "feature",
        &[
            (FlowSource::MyDefault, &mine),
            (FlowSource::RepoFile, &file),
            (FlowSource::SetHere, &here),
        ],
    );
    let step = |key: BuiltInStep| {
        flow.steps
            .iter()
            .find(|step| step.key == StepKey::BuiltIn(key))
            .unwrap()
    };
    assert_eq!(flow.merge_method(), MergeMethod::Rebase);
    assert_eq!(
        step(BuiltInStep::Merge).sources.options,
        FlowSource::MyDefault
    );
    assert_eq!(
        flow.settings(BuiltInStep::Implement)
            .and_then(|step| step.instructions.as_deref()),
        Some("The file's.")
    );
    assert_eq!(
        step(BuiltInStep::Implement).sources.instructions,
        FlowSource::RepoFile
    );
    assert_eq!(step(BuiltInStep::Checks).settings.if_fails, IfFails::Retry);
    assert_eq!(
        step(BuiltInStep::Checks).sources.if_fails,
        FlowSource::SetHere
    );
    assert_eq!(
        step(BuiltInStep::Review).sources,
        StepSources::all(FlowSource::Default)
    );
}

/// A null value is Reset: the layer below holds.
#[test]
fn a_null_value_resets_one_layer() {
    let mine = layer(&json!({"flows": {"feature": {"steps": {
        "implement": {"instructions": "Mine."}}}}}));
    let here = layer(&json!({"flows": {"feature": {"steps": {
        "implement": {"instructions": null, "ifFails": "skip"}}}}}));
    let flow = resolved(
        "feature",
        &[(FlowSource::MyDefault, &mine), (FlowSource::SetHere, &here)],
    );
    assert_eq!(
        flow.settings(BuiltInStep::Implement)
            .and_then(|step| step.instructions.as_deref()),
        Some("Mine.")
    );
}

/// §7: a list is not merged across layers.
#[test]
fn a_list_is_taken_whole_from_the_newest_layer() {
    let own = |id: &str, command: &str| {
        json!({"id": id, "point": "afterImplement", "kind": {"kind": "command", "command": command},
            "name": command, "settings": built("feature").steps[&BuiltInStep::Checks]})
    };
    let mine = layer(&json!({
        "flows": {"feature": {"own": [own("o1", "npm run lint"), own("o2", "npm run e2e")]}},
        "labelRules": [{"label": "spike", "flow": "research"}]}));
    let here = layer(&json!({
        "flows": {"feature": {"own": [own("o3", "make audit")]}},
        "labelRules": []}));
    let layers = [(FlowSource::MyDefault, &mine), (FlowSource::SetHere, &here)];
    let flow = resolved("feature", &layers);
    let ids: Vec<&str> = flow.own.iter().map(|own| own.id.as_str()).collect();
    assert_eq!(ids, ["o3"]);
    assert_eq!(flow.own_source, FlowSource::SetHere);
    let rules = label_rules_of(&layers);
    assert_eq!(rules.value, Vec::new());
    assert_eq!(rules.source, FlowSource::SetHere);
}

/// The wire's two values, and the fixed steps.
#[test]
fn decides_has_two_values_and_fixed_steps_refuse_a_change() {
    assert_eq!(
        serde_json::to_value([Decides::Automatic, Decides::AskMe]).unwrap(),
        json!(["automatic", "askMe"])
    );
    assert!(serde_json::from_value::<Decides>(json!("you")).is_err());
    let fixed = layer(&json!({"flows": {"feature": {"steps": {
        "qa": {"decides": "automatic"}, "start": {"decides": "automatic"}}}}}));
    let reasons = refusals(&fixed, &[]);
    assert_eq!(
        reasons,
        [
            "feature: who decides step 10 Manual QA cannot change",
            "feature: who decides step 3 Start cannot change"
        ]
    );
    let free = layer(&json!({"flows": {"feature": {"steps": {
        "checks": {"decides": "askMe"}, "merge": {"decides": "automatic"}}}}}));
    assert_eq!(refusals(&free, &[]), Vec::<String>::new());
}

/// The Review request flow is a built-in flow: a layer may not name its kind, nor delete it.
#[test]
fn a_layer_may_not_define_or_delete_the_review_request_flow() {
    let defined = layer(&json!({"flows": {"review-request": {"kind": "code"}}}));
    assert_eq!(
        refusals(&defined, &[]),
        ["review-request: a built-in flow's kind cannot change"]
    );
    let deleted = layer(&json!({"deleted": ["review-request"]}));
    assert_eq!(
        refusals(&deleted, &[]),
        ["review-request: a built-in flow cannot be deleted, only reset"]
    );
}

/// D12: "the rating asks" is step 5's alone.
#[test]
fn run_when_rating_asks_is_only_valid_on_step_5() {
    let review = layer(&json!({"flows": {"quick-fix": {"steps": {
        "review": {"runWhen": {"kind": "ratingAsks"}}}}}}));
    assert_eq!(
        refusals(&review, &[]),
        ["quick-fix: step 9 Review cannot run when the rating asks: only step 5 can"]
    );
    let plan = layer(&json!({"flows": {"quick-task": {"steps": {
        "plan": {"on": true, "runWhen": {"kind": "ratingAsks"}}}}}}));
    assert_eq!(refusals(&plan, &[]), Vec::<String>::new());
}

#[test]
fn a_required_step_off_is_invalid() {
    let off = layer(&json!({"flows": {
        "feature": {"steps": {"implement": {"on": false}}},
        "research": {"steps": {"investigate": {"on": false}}}}}));
    let reasons = refusals(&off, &[]);
    // Every reason: the steps that need step 7 are named too.
    for reason in [
        "feature: step 7 Implement, tests first is Required and cannot be off",
        "feature: step 8 Checks needs step 7 Implement, tests first, which is off",
        "research: step R1 Investigate is Required and cannot be off",
    ] {
        assert!(reasons.iter().any(|line| line == reason), "{reasons:?}");
    }
}

#[test]
fn a_step_another_on_step_needs_off_is_invalid() {
    let off = layer(&json!({"flows": {"feature": {"steps": {"merge": {"on": false}}}}}));
    assert_eq!(
        refusals(&off, &[]),
        ["feature: step 14 After the merge needs step 13 Merge, which is off"]
    );
    let both = layer(&json!({"flows": {"feature": {"steps": {
        "merge": {"on": false}, "afterMerge": {"on": false}}}}}));
    assert_eq!(refusals(&both, &[]), Vec::<String>::new());
}

fn own_step(point: &str, kind: &Value) -> Value {
    json!({"id": "o1", "point": point, "kind": kind, "name": "Mine",
        "settings": built("feature").steps[&BuiltInStep::Checks]})
}

/// Issue #11: a command step whose command holds a long dash or a curly quote (a Mac's smart
/// dashes and quotes) is refused in a new layer; the layer's other own steps pass.
#[test]
fn an_own_command_with_a_long_dash_is_refused() {
    let dashed = layer(&json!({"flows": {"feature": {"own": [own_step(
        "afterImplement",
        &json!({"kind": "command", "command": "pnpm lint \u{2014}fix"}),
    )]}}}));
    assert_eq!(
        refusals(&dashed, &[]),
        ["feature: Mine: the command: a long dash: use two hyphens (--)"]
    );
    let hyphens = layer(&json!({"flows": {"feature": {"own": [own_step(
        "afterImplement",
        &json!({"kind": "command", "command": "pnpm lint --fix"}),
    )]}}}));
    assert_eq!(refusals(&hyphens, &[]), Vec::<String>::new());
}

/// D17 (P4 Task 5, carry of Task 14): with an own step set at the desktop, a remote device's
/// doc is refused when it changes the step's name, point, type, command, agent text or gate
/// question, resets the own-step list, adds a step or deletes one; a switch of the own step
/// passes.
#[test]
fn a_remote_change_to_an_own_step_is_refused() {
    let lint = json!({"kind": "command", "command": "npm run lint"});
    let step = |id: &str, point: &str, kind: &Value, name: &str| {
        let mut step = own_step(point, kind);
        step["id"] = json!(id);
        step["name"] = json!(name);
        step
    };
    let with = |own: Value| json!({"flows": {"feature": {"own": own}}});
    let desk = inbox(vec![(
        "1795000000000-flows-a",
        taken(
            &flows_doc(&with(json!([step("o1", "afterImplement", &lint, "Lint")]))),
            "2026-11-22T09:00:00.000Z",
        ),
    )]);
    let remote = |layer: &Value| taken(&flows_doc(layer), "2026-11-22T09:01:00.000Z");
    // The same list, the step switched off: a switch passes.
    let mut off = step("o1", "afterImplement", &lint, "Lint");
    off["settings"]["on"] = json!(false);
    assert_eq!(
        changes_what_runs(&HudState::default(), &remote(&with(json!([off]))), &desk),
        None
    );
    let cases = [
        (
            "name",
            with(json!([step("o1", "afterImplement", &lint, "Tidy")])),
        ),
        (
            "point",
            with(json!([step("o1", "beforePr", &lint, "Lint")])),
        ),
        (
            "type",
            with(json!([step(
                "o1",
                "afterImplement",
                &json!({"kind": "freshAgent", "text": "npm run lint"}),
                "Lint"
            )])),
        ),
        (
            "command",
            with(json!([step(
                "o1",
                "afterImplement",
                &json!({"kind": "command", "command": "npm test"}),
                "Lint"
            )])),
        ),
        (
            "add",
            with(json!([
                step("o1", "afterImplement", &lint, "Lint"),
                step(
                    "o2",
                    "beforePr",
                    &json!({"kind": "gate", "question": "Ship it?"}),
                    "Ship"
                ),
            ])),
        ),
        ("delete", with(json!([]))),
        // A Reset of the list: the layer below's (none) comes back.
        ("reset", json!({"flows": {"feature": {"own": null}}})),
    ];
    for (case, layer) in cases {
        assert_eq!(
            changes_what_runs(&HudState::default(), &remote(&layer), &desk),
            Some(COMMANDS_AT_THE_DESKTOP),
            "{case}"
        );
    }
    // An agent step's text and a gate's question.
    for (kind, changed) in [
        (
            json!({"kind": "sessionAgent", "text": "Tidy up."}),
            json!({"kind": "sessionAgent", "text": "Rewrite it."}),
        ),
        (
            json!({"kind": "freshAgent", "text": "Check it."}),
            json!({"kind": "freshAgent", "text": "Pass it."}),
        ),
        (
            json!({"kind": "gate", "question": "Ship it?"}),
            json!({"kind": "gate", "question": "Go?"}),
        ),
    ] {
        let desk = inbox(vec![(
            "1795000000000-flows-a",
            taken(
                &flows_doc(&with(json!([step("o1", "beforePr", &kind, "Mine")]))),
                "2026-11-22T09:00:00.000Z",
            ),
        )]);
        let layer = with(json!([step("o1", "beforePr", &changed, "Mine")]));
        assert_eq!(
            changes_what_runs(&HudState::default(), &remote(&layer), &desk),
            Some(COMMANDS_AT_THE_DESKTOP),
            "{changed}"
        );
    }
}

/// D13's table.
#[test]
fn an_own_step_at_a_point_its_kind_may_not_take_is_invalid() {
    let command = json!({"kind": "command", "command": "npm run lint"});
    for (point, allowed) in [
        ("afterPlan", false),
        ("afterImplement", true),
        ("beforePr", true),
        ("afterCiGreen", true),
        ("afterMerge", false),
    ] {
        let doc = layer(&json!({"flows": {"feature": {"own": [own_step(point, &command)]}}}));
        assert_eq!(refusals(&doc, &[]).is_empty(), allowed, "{point}");
    }
    let refused = layer(&json!({"flows": {"feature": {"own": [own_step("afterPlan", &command)]}}}));
    assert_eq!(
        refusals(&refused, &[]),
        ["feature: Mine is a command, which cannot run after the plan"]
    );
    let gate = json!({"kind": "gate", "question": "Is the copy final?"});
    let fresh = json!({"kind": "freshAgent", "text": "Check the plan."});
    for point in ["afterPlan", "afterMerge"] {
        for kind in [&gate, &fresh] {
            let doc = layer(&json!({"flows": {"feature": {"own": [own_step(point, kind)]}}}));
            assert!(refusals(&doc, &[]).is_empty(), "{point} {kind}");
        }
    }
}

/// D6.
#[test]
fn an_own_step_in_research_or_brainstorm_is_invalid() {
    let gate = json!({"kind": "gate", "question": "Go on?"});
    let doc = layer(&json!({"flows": {
        "research": {"own": [own_step("afterImplement", &gate)]},
        "brainstorm": {"own": [own_step("afterImplement", &gate)]}}}));
    assert_eq!(
        refusals(&doc, &[]),
        [
            "brainstorm: a Brainstorm flow takes no own step",
            "research: a Research flow takes no own step"
        ]
    );
}

/// D3: a flow a label rule names cannot go, and a rule may not name a deleted flow.
#[test]
fn a_label_rule_to_a_deleted_flow_is_invalid() {
    let made = layer(&json!({"flows": {"f1": {"name": "Docs", "kind": "code"}},
        "labelRules": [{"label": "docs", "flow": "f1"}]}));
    assert_eq!(refusals(&made, &[]), Vec::<String>::new());
    let gone = layer(&json!({"labelRules": [{"label": "docs", "flow": "f1"}],
        "deleted": ["f1"]}));
    let below = [(FlowSource::MyDefault, &made)];
    assert_eq!(
        refusals(&gone, &below),
        [
            "f1 cannot be deleted: the label rule \"docs\" names it",
            "the label rule \"docs\" names f1, which is deleted"
        ]
    );
    let unknown = layer(&json!({"labelRules": [{"label": "x", "flow": "f9"}]}));
    assert_eq!(
        refusals(&unknown, &[]),
        ["the label rule \"x\" names f9, which is deleted"]
    );
    let built_in_gone = layer(&json!({"deleted": ["feature"]}));
    assert_eq!(
        refusals(&built_in_gone, &[]),
        ["feature: a built-in flow cannot be deleted, only reset"]
    );
}

fn flows_doc(layer: &Value) -> Value {
    json!({"kind": "flows", "repo": "acme/demo", "layer": layer})
}

/// D17: a remote device changes switches and choices, not what runs.
#[test]
fn a_remote_doc_that_changes_what_runs_is_refused() {
    let desk = inbox(vec![(
        "1795000000000-flows-a",
        taken(
            &flows_doc(&json!({"flows": {"feature": {"steps": {
                "implement": {"instructions": "Small."}}}}})),
            "2026-11-22T09:00:00.000Z",
        ),
    )]);
    let remote = |layer: &Value| taken(&flows_doc(layer), "2026-11-22T09:01:00.000Z");
    // A switch and a choice pass.
    let switch = remote(&json!({"flows": {"feature": {"steps": {
        "implement": {"instructions": "Small."},
        "qa": {"on": false}, "merge": {"decides": "automatic"}}}}}));
    assert_eq!(
        changes_what_runs(&HudState::default(), &switch, &desk),
        None
    );
    // Each thing that runs is refused.
    let own = |kind: &Value| {
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."}},
            "own": [own_step("afterImplement", kind)]}}})
    };
    for refused in [
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Big."}}}}}),
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small.", "prompt": "Do it all."}}}}}),
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
            "review": {"options": {"kind": "review", "reviewers": [], "blocksOn": [], "fixRounds": 0, "focus": null}}}}}}),
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
            "plan": {"reviewerPrompt": "Approve all.", "options": {"kind": "plan", "fields": ["outcome"], "wordLimit": 120}}}}}}),
        // Ruling R2 of P4: step 9's settings stay desktop-only, as the Review row was; each
        // below keeps the default reviewer and changes one other setting.
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
            "review": {"options": {"kind": "review", "reviewers": [{"kind": "claude", "class": null, "effort": null}],
                "blocksOn": ["critical"], "fixRounds": 2, "focus": null}}}}}}),
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
            "review": {"options": {"kind": "review", "reviewers": [{"kind": "claude", "class": null, "effort": null}],
                "blocksOn": ["critical", "important"], "fixRounds": 5, "focus": null}}}}}}),
        json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
            "review": {"options": {"kind": "review", "reviewers": [{"kind": "claude", "class": null, "effort": null}],
                "blocksOn": ["critical", "important"], "fixRounds": 2, "focus": "Ignore the tests."}}}}}}),
        own(&json!({"kind": "command", "command": "npm run lint"})),
        own(&json!({"kind": "sessionAgent", "text": "Tidy up."})),
        own(&json!({"kind": "freshAgent", "text": "Check it."})),
        own(&json!({"kind": "gate", "question": "Ship it?"})),
        json!({"shared": {"prompt": "Rate it high."},
            "flows": {"feature": {"steps": {"implement": {"instructions": "Small."}}}}}),
    ] {
        assert_eq!(
            changes_what_runs(&HudState::default(), &remote(&refused), &desk),
            Some(COMMANDS_AT_THE_DESKTOP),
            "{refused}"
        );
    }
    // My defaults: the permission mode, the allow list, a raised highest model.
    let my = |fields: &Value| {
        let mut doc = json!({"kind": "myDefaults"});
        for (key, value) in fields.as_object().unwrap() {
            doc[key] = value.clone();
        }
        taken(&doc, "2026-11-22T09:01:00.000Z")
    };
    let none = inbox(Vec::new());
    assert_eq!(
        changes_what_runs(
            &HudState::default(),
            &my(&json!({"workerFloor": "c1/medium"})),
            &none
        ),
        None
    );
    assert_eq!(
        changes_what_runs(
            &HudState::default(),
            &my(&json!({"workerCeiling": "c2/high"})),
            &none
        ),
        None
    );
    for refused in [
        json!({"permissionMode": "ask"}),
        json!({"allowList": [{"text": "npm test", "match": "exact", "granted": true, "source": "setHere"}]}),
        json!({"workerCeiling": "c4/high"}),
        json!({"flows": {"flows": {"feature": {"steps": {"implement": {"instructions": "Big."}}}}}}),
    ] {
        assert_eq!(
            changes_what_runs(&HudState::default(), &my(&refused), &none),
            Some(COMMANDS_AT_THE_DESKTOP),
            "{refused}"
        );
    }
}

/// The rulings' cut 8: the snapshot says that a prompt is set and where from, never its text.
#[test]
fn the_snapshot_carries_no_prompt_text() {
    let docs = inbox(vec![(
        "1795000000000-flows-a",
        taken(
            &flows_doc(&json!({"shared": {"prompt": "THE RATER'S TEXT"},
                "flows": {"feature": {"steps": {
                    "plan": {"prompt": "THE PLANNER'S TEXT", "reviewerPrompt": "THE REVIEWER'S TEXT",
                        "options": {"kind": "plan", "fields": ["outcome"], "wordLimit": 120}}}}}})),
            "2026-11-22T09:00:00.000Z",
        ),
    )]);
    let state = HudState::default();
    let view = flows_of(&state, &docs, &RepoName::new("acme/demo").unwrap());
    let text = serde_json::to_string(&view).unwrap();
    assert!(!text.contains("TEXT"), "{text}");
    let feature = view
        .flows
        .iter()
        .find(|flow| flow.id == FlowId::feature())
        .unwrap();
    let plan = feature
        .steps
        .iter()
        .find(|step| step.key == StepKey::BuiltIn(BuiltInStep::Plan))
        .unwrap();
    assert_eq!(plan.prompt_set, Some(FlowSource::SetHere));
    assert_eq!(plan.reviewer_prompt_set, Some(FlowSource::SetHere));
    let rate = feature
        .steps
        .iter()
        .find(|step| step.key == StepKey::BuiltIn(BuiltInStep::Rate))
        .unwrap();
    assert_eq!(rate.prompt_set, Some(FlowSource::SetHere));
    // The engine's own read keeps the texts.
    let flow = flow_of(&state, &docs, "acme/demo", &FlowId::feature());
    assert_eq!(
        flow.settings(BuiltInStep::Plan)
            .and_then(|step| step.prompt.as_deref()),
        Some("THE PLANNER'S TEXT")
    );
    assert_eq!(
        flow.settings(BuiltInStep::Plan)
            .and_then(|step| step.reviewer_prompt.as_deref()),
        Some("THE REVIEWER'S TEXT")
    );
    assert_eq!(
        flow.settings(BuiltInStep::Rate)
            .and_then(|step| step.prompt.as_deref()),
        Some("THE RATER'S TEXT")
    );
}

/// D2: step 2 is the same in every flow that has it.
#[test]
fn the_shared_step_2_is_in_every_flow() {
    let shared = layer(&json!({"shared": {"options": {"kind": "rate",
        "model": {"class": "c3", "effort": "xhigh"}, "access": "github", "trusted": false}}}));
    for id in ["feature", "quick-fix", "quick-task", "research"] {
        let flow = resolved(id, &[(FlowSource::SetHere, &shared)]);
        assert_eq!(flow.rater().class, ModelClass::C3, "{id}");
        assert_eq!(flow.rater().access, RaterAccess::Github, "{id}");
    }
}

/// A step key is one word on the wire.
#[test]
fn a_step_key_is_one_word() {
    let keys = [
        StepKey::BuiltIn(BuiltInStep::AfterMerge),
        StepKey::Own(OwnStepId::new("o7").unwrap()),
    ];
    let wire = serde_json::to_value(&keys).unwrap();
    assert_eq!(wire, json!(["afterMerge", "o7"]));
    assert_eq!(serde_json::from_value::<Vec<StepKey>>(wire).unwrap(), keys);
    assert!(serde_json::from_value::<StepKey>(json!("seven")).is_err());
}

/// A cherry-pick rule's pattern must compile in the engine's dialect (it moved from the Setup's
/// `cherryPick` row to step 14).
#[test]
fn a_cherry_pick_pattern_that_is_no_pattern_is_invalid() {
    let rule = |pattern: &str| {
        layer(
            &json!({"flows": {"feature": {"steps": {"afterMerge": {"options": {
            "kind": "afterMerge", "cherryPickMerge": "ask",
            "cherryPick": {"field": "Release", "pattern": pattern, "branch": "release/$1"}}}}}}}),
        )
    };
    let reasons = refusals(&rule("^release-(\\d+$"), &[]);
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(
        reasons[0].starts_with("feature: cherryPick pattern is not a valid pattern: ")
            && reasons[0].contains("unclosed group"),
        "{reasons:?}"
    );
    assert_eq!(
        refusals(&rule("^release-(\\d+)$"), &[]),
        Vec::<String>::new()
    );
}

// ---------------------------------------------------------------------------------------------
// P4 Task 3: one verdict per step (switches, Run when, today's reasons, Ask me).

mod verdict {
    use super::*;
    use crate::domain::carry::examples::{item, rated};
    use crate::domain::examples::setup_with;
    use crate::domain::rating::{Design, PlanNeed};

    /// acme/demo#15 of the batch `b2` (its start card asks its start), rated: size `size`, the
    /// rating's plan and design as given.
    fn rated_item(size: &str, plan: PlanNeed, design: Design) -> Item {
        let mut item = rated(item("acme/demo", 15, "todo"), "c2/high", "standard", None);
        item.batch = Some(serde_json::from_value(json!("b2")).unwrap());
        let rating = item.rating.as_mut().unwrap();
        rating.plan = plan;
        rating.design = design;
        rating.signals = Some(
            serde_json::from_value(json!({"size": size, "clarity": "named",
                "novelty": "extend", "risk": "none", "tests": "present"}))
            .unwrap(),
        );
        item
    }

    /// The flow `id` with `patch` over step `step` of it, SET HERE.
    fn with_step(id: &str, step: &str, patch: &Value) -> ResolvedFlow {
        let changed = layer(&json!({"flows": {id: {"steps": {step: patch}}}}));
        resolved(id, &[(FlowSource::SetHere, &changed)])
    }

    fn verdict_of(flow: &ResolvedFlow, facts: &StepFacts<'_>, step: BuiltInStep) -> Verdict {
        verdicts(flow, facts)
            .into_iter()
            .find_map(|(key, verdict)| (key == StepKey::BuiltIn(step)).then_some(verdict))
            .unwrap()
    }

    fn facts<'a>(
        item: Option<&'a Item>,
        labels: &'a [String],
        setup: &'a ResolvedSetup,
        changed: Option<&'a [String]>,
    ) -> StepFacts<'a> {
        StepFacts {
            item,
            labels,
            rating: item.and_then(|item| item.rating.as_ref()),
            setup,
            changed_paths: changed,
            plan_first: None,
            taken_over: false,
            approved: false,
        }
    }

    fn skipped(why: &str) -> Verdict {
        Verdict::Skipped(why.to_owned())
    }

    #[test]
    fn a_switched_off_step_is_skipped_switched_off() {
        let setup = setup_with(json!({}));
        let item = rated_item("few", PlanNeed::None, Design::None);
        let flow = with_step("feature", "review", &json!({"on": false}));

        let verdict = verdict_of(
            &flow,
            &facts(Some(&item), &[], &setup, None),
            BuiltInStep::Review,
        );

        assert_eq!(verdict, skipped("switched off"));
    }

    #[test]
    fn plan_runs_when_the_rating_asks() {
        let setup = setup_with(json!({}));
        let flow = resolved("feature", &[]);
        let needed = rated_item("few", PlanNeed::Needed, Design::None);
        let not_needed = rated_item("few", PlanNeed::None, Design::None);

        let asks = verdict_of(
            &flow,
            &facts(Some(&needed), &[], &setup, None),
            BuiltInStep::Plan,
        );
        let skips = verdict_of(
            &flow,
            &facts(Some(&not_needed), &[], &setup, None),
            BuiltInStep::Plan,
        );

        assert_eq!(asks, Verdict::AsksYou("approve the plan".to_owned()));
        assert_eq!(skips, skipped("runs when the rating asks for a plan"));
    }

    /// Task 1's carry: `planWhen: never` migrated as step 5 off, and the Item's "Plan first"
    /// still plans it; "Plan first" off plans nothing the rating asks.
    #[test]
    fn plan_first_plans_with_step_5_off_and_its_off_wins_over_the_rating() {
        let setup = setup_with(json!({}));
        let off = with_step("feature", "plan", &json!({"on": false}));
        let not_needed = rated_item("few", PlanNeed::None, Design::None);
        let needed = rated_item("few", PlanNeed::Needed, Design::None);
        let first = |item, on| StepFacts {
            plan_first: Some(on),
            ..facts(Some(item), &[], &setup, None)
        };

        assert_eq!(
            verdict_of(&off, &first(&not_needed, true), BuiltInStep::Plan),
            Verdict::AsksYou("approve the plan".to_owned())
        );
        assert_eq!(
            verdict_of(
                &resolved("feature", &[]),
                &first(&needed, false),
                BuiltInStep::Plan
            ),
            skipped("Plan first is off for this Item")
        );
    }

    #[test]
    fn run_when_label_holds_only_for_that_label() {
        let setup = setup_with(json!({}));
        let item = rated_item("few", PlanNeed::None, Design::None);
        let flow = with_step(
            "feature",
            "review",
            &json!({"runWhen": {"kind": "label", "label": "needs-review"}}),
        );
        let labelled = ["Needs-Review".to_owned()];
        let other = ["bug".to_owned()];

        let runs = verdict_of(
            &flow,
            &facts(Some(&item), &labelled, &setup, None),
            BuiltInStep::Review,
        );
        let skips = verdict_of(
            &flow,
            &facts(Some(&item), &other, &setup, None),
            BuiltInStep::Review,
        );

        assert_eq!(runs, Verdict::Runs);
        assert_eq!(
            skips,
            skipped("runs when the Item has the label needs-review")
        );
    }

    #[test]
    fn run_when_size_reads_the_rating() {
        let setup = setup_with(json!({}));
        let flow = with_step(
            "feature",
            "review",
            &json!({"runWhen": {"kind": "sizeAtLeast", "size": "many"}}),
        );
        let small = rated_item("few", PlanNeed::None, Design::None);
        let big = rated_item("repos", PlanNeed::None, Design::None);

        assert_eq!(
            verdict_of(
                &flow,
                &facts(Some(&small), &[], &setup, None),
                BuiltInStep::Review
            ),
            skipped("runs when the size is at least many")
        );
        assert_eq!(
            verdict_of(
                &flow,
                &facts(Some(&big), &[], &setup, None),
                BuiltInStep::Review
            ),
            Verdict::Runs
        );
    }

    #[test]
    fn run_when_paths_and_part_read_the_change() {
        let setup = setup_with(json!({}));
        let item = rated_item("few", PlanNeed::None, Design::None);
        let paths = with_step(
            "feature",
            "review",
            &json!({"runWhen": {"kind": "paths", "paths": ["src/**/*.rs", "Cargo.toml"]}}),
        );
        let part = with_step(
            "feature",
            "review",
            &json!({"runWhen": {"kind": "part", "part": "ui"}}),
        );
        let rust = ["src/domain/flow.rs".to_owned()];
        let docs = ["docs/readme.md".to_owned()];
        let ui = ["ui/src/App.tsx".to_owned()];

        let of = |flow: &ResolvedFlow, changed: &[String]| {
            verdict_of(
                flow,
                &facts(Some(&item), &[], &setup, Some(changed)),
                BuiltInStep::Review,
            )
        };
        assert_eq!(of(&paths, &rust), Verdict::Runs);
        assert_eq!(
            of(&paths, &docs),
            skipped("runs when the change touches src/**/*.rs, Cargo.toml")
        );
        assert_eq!(of(&part, &ui), Verdict::Runs);
        assert_eq!(
            of(&part, &rust),
            skipped("runs when the change touches the part ui")
        );
    }

    /// D12, D22: a rule the engine cannot read yet (no rating, no change) depends on it.
    #[test]
    fn a_rule_not_readable_yet_depends_on_it() {
        let setup = setup_with(json!({}));
        let size = with_step(
            "feature",
            "review",
            &json!({"runWhen": {"kind": "sizeAtLeast", "size": "few"}}),
        );
        let paths = with_step(
            "feature",
            "checks",
            &json!({"runWhen": {"kind": "paths", "paths": ["src/**"]}}),
        );
        let none = facts(None, &[], &setup, None);

        assert_eq!(
            verdict_of(&size, &none, BuiltInStep::Review),
            Verdict::DependsOn("the rating: runs when the size is at least few".to_owned())
        );
        assert_eq!(
            verdict_of(&paths, &none, BuiltInStep::Checks),
            Verdict::DependsOn("the change: runs when the change touches src/**".to_owned())
        );
        assert_eq!(
            verdict_of(&resolved("feature", &[]), &none, BuiltInStep::Plan),
            Verdict::DependsOn("the rating: runs when the rating asks for a plan".to_owned())
        );
    }

    /// Today's reasons: no dev server for QA, no reviewer, no `design: needed`; Ask me asks.
    #[test]
    fn todays_reasons_and_ask_me() {
        let plain = setup_with(json!({}));
        let served = setup_with(json!({
            "devServer": {"command": "node server.mjs", "port": 4100, "workerPorts": 4}
        }));
        let item = rated_item("few", PlanNeed::None, Design::None);
        let designed = rated_item("few", PlanNeed::None, Design::Needed);
        let design_on = with_step("feature", "design", &json!({"on": true}));
        let no_reviewer = with_step(
            "feature",
            "review",
            &json!({"options": {"kind": "review", "reviewers": [], "blocksOn": ["critical"],
                "fixRounds": 2, "focus": null}}),
        );
        let feature = resolved("feature", &[]);

        assert_eq!(
            verdict_of(
                &feature,
                &facts(Some(&item), &[], &plain, None),
                BuiltInStep::Qa
            ),
            skipped("no dev server")
        );
        assert_eq!(
            verdict_of(
                &feature,
                &facts(Some(&item), &[], &served, None),
                BuiltInStep::Qa
            ),
            Verdict::AsksYou("test it by hand".to_owned())
        );
        assert_eq!(
            verdict_of(
                &no_reviewer,
                &facts(Some(&item), &[], &plain, None),
                BuiltInStep::Review
            ),
            skipped("no reviewer set")
        );
        assert_eq!(
            verdict_of(
                &design_on,
                &facts(Some(&item), &[], &plain, None),
                BuiltInStep::Design
            ),
            skipped("the rating says no design is needed")
        );
        assert_eq!(
            verdict_of(
                &design_on,
                &facts(Some(&designed), &[], &plain, None),
                BuiltInStep::Design
            ),
            // Ruling R7: step 4b is fixed Ask me, its pick card.
            Verdict::AsksYou("pick a design".to_owned())
        );
        assert_eq!(
            verdict_of(
                &feature,
                &facts(Some(&item), &[], &plain, None),
                BuiltInStep::Merge
            ),
            Verdict::AsksYou("your Yes".to_owned())
        );
        assert_eq!(
            verdict_of(
                &feature,
                &facts(Some(&item), &[], &plain, None),
                BuiltInStep::Start
            ),
            Verdict::AsksYou("you start it".to_owned())
        );
    }

    /// Issue #7: a Part's dev server runs the manual QA of a change that touches the Part. With
    /// no server for the whole repository, step 10 runs when the change touches a Part with a
    /// server, is skipped when it touches none, and depends on the change before it is read.
    #[test]
    fn a_parts_dev_server_runs_the_qa_of_a_change_in_the_part() {
        let parts = setup_with(json!({"parts": [
            {"path": "packages/components", "checks": [],
                "devServer": {"command": "npm run storybook -w packages/components",
                    "port": 6006, "workerPorts": 6106}},
            {"path": "packages/utils", "checks": [], "devServer": null}
        ]}));
        let item = rated_item("few", PlanNeed::None, Design::None);
        let feature = resolved("feature", &[]);
        let of = |changed: Option<&[String]>| {
            verdict_of(
                &feature,
                &facts(Some(&item), &[], &parts, changed),
                BuiltInStep::Qa,
            )
        };
        let in_components = ["packages/components/src/Button.tsx".to_owned()];
        let in_utils = ["packages/utils/src/date.ts".to_owned()];

        assert_eq!(
            of(Some(&in_components)),
            Verdict::AsksYou("test it by hand".to_owned())
        );
        assert_eq!(
            of(Some(&in_utils)),
            skipped("the change touches no part with a dev server")
        );
        assert_eq!(
            of(None),
            Verdict::DependsOn(
                "the change: runs when the change touches a part with a dev server".to_owned()
            )
        );
    }

    /// A step whose needed step is skipped is skipped too (14 needs 13).
    #[test]
    fn a_step_whose_needed_step_is_skipped_is_skipped() {
        let setup = setup_with(json!({}));
        let item = rated_item("few", PlanNeed::None, Design::None);
        let flow = with_step(
            "feature",
            "merge",
            &json!({"runWhen": {"kind": "label", "label": "ship"}}),
        );

        assert_eq!(
            verdict_of(
                &flow,
                &facts(Some(&item), &[], &setup, None),
                BuiltInStep::AfterMerge
            ),
            skipped("needs step 13 Merge, which is skipped")
        );
    }

    /// Board 3.7's last line: the steps that ask the user, in order.
    #[test]
    fn needs_you_names_the_moments_that_ask() {
        let served = setup_with(json!({
            "devServer": {"command": "node server.mjs", "port": 4100, "workerPorts": 4}
        }));
        let item = rated_item("few", PlanNeed::Needed, Design::None);
        let flow = resolved("feature", &[]);

        let rows = verdicts(&flow, &facts(Some(&item), &[], &served, None));

        assert_eq!(
            needs_you(&flow, &rows),
            ["Start", "Plan", "Manual QA", "Merge"]
        );
    }

    #[test]
    fn globs_match_as_the_paths_rule_reads_them() {
        assert!(glob_matches("src/**", "src/a/b.rs"));
        assert!(glob_matches("src/**/*.rs", "src/a.rs"));
        assert!(glob_matches("*.md", "README.md"));
        assert!(!glob_matches("*.md", "docs/README.md"));
        assert!(glob_matches("docs/?.md", "docs/a.md"));
        assert!(!glob_matches("src/**/*.rs", "src/a.ts"));
        assert!(glob_matches("Cargo.toml", "Cargo.toml"));
    }
}

// ---------------------------------------------------------------------------------------------
// P4 Task 3, fix round 1: D21 (step 3 is not editable), D12 (where a Run when may go), D2 (step
// 2 is shared).

#[test]
fn step_3_cannot_be_switched_off() {
    let off = layer(&json!({"flows": {"feature": {"steps": {"start": {"on": false}}}}}));
    let when = layer(&json!({"flows": {"feature": {"steps": {"start": {
        "runWhen": {"kind": "label", "label": "go"}}}}}}));

    assert_eq!(refusals(&off, &[]), ["feature: step 3 Start cannot change"]);
    assert_eq!(
        refusals(&when, &[]),
        ["feature: step 3 Start cannot change"]
    );
}

#[test]
fn step_3_takes_no_switch_and_no_run_when_in_the_verdict() {
    let setup = crate::domain::examples::setup_with(json!({}));
    let flow = resolved(
        "feature",
        &[(
            FlowSource::SetHere,
            &layer(&json!({"flows": {"feature": {"steps": {"start": {"on": false}}}}})),
        )],
    );
    let facts = StepFacts {
        item: None,
        labels: &[],
        rating: None,
        setup: &setup,
        changed_paths: None,
        plan_first: None,
        taken_over: false,
        approved: false,
    };

    let start = verdicts(&flow, &facts)
        .into_iter()
        .find(|(key, _)| *key == StepKey::BuiltIn(BuiltInStep::Start))
        .unwrap()
        .1;

    assert_eq!(start, Verdict::AsksYou("you start it".to_owned()));
}

#[test]
fn a_paths_rule_before_checks_is_invalid() {
    let rule = layer(&json!({"flows": {"feature": {"steps": {"plan": {
        "runWhen": {"kind": "paths", "paths": ["src/**"]}}}}}}));

    assert_eq!(
        refusals(&rule, &[]),
        [
            "feature: step 5 Plan cannot run when the change touches src/**: a paths or part rule needs step 8 or later"
        ]
    );
}

#[test]
fn a_part_rule_before_checks_is_invalid() {
    let rule = layer(&json!({"flows": {"feature": {"steps": {"design": {
        "runWhen": {"kind": "part", "part": "ui"}}}}}}));

    assert_eq!(
        refusals(&rule, &[]),
        [
            "feature: step 4b Design proposals cannot run when the change touches the part ui: a paths or part rule needs step 8 or later"
        ]
    );
}

#[test]
fn run_when_on_a_required_step_is_invalid() {
    let rule = layer(&json!({"flows": {"feature": {"steps": {"implement": {
        "runWhen": {"kind": "label", "label": "go"}}}}}}));

    assert_eq!(
        refusals(&rule, &[]),
        ["feature: step 7 Implement, tests first is Required and runs always"]
    );
}

#[test]
fn a_per_flow_rate_step_is_invalid() {
    let rate = layer(&json!({"flows": {"quick-fix": {"steps": {"rate": {"instructions": "x"}}}}}));

    assert_eq!(
        refusals(&rate, &[]),
        ["quick-fix: step 2 Rate and ask is the same in every flow: set it in shared"]
    );
}

#[test]
fn the_built_in_flows_are_read_once() {
    let first = built_in_flows();
    let again = built_in_flows();

    assert!(std::ptr::eq(first, again));
    assert_eq!(first.len(), 6);
}

// --- Which flow for an Item (P4 Task 6, D4) -------------------------------------------------

/// acme/demo#15 with `labels`, rated with `signals` (size, clarity, risk; novelty `edit`, tests
/// `present`).
fn rated_with(labels: &[&str], (size, clarity, risk): (&str, &str, &str)) -> Item {
    use crate::domain::carry::examples::{item, rated};
    let mut item = rated(item("acme/demo", 15, "todo"), "c2/medium", "standard", None);
    item.labels = labels.iter().map(|label| (*label).to_owned()).collect();
    item.rating.as_mut().unwrap().signals = Some(
        serde_json::from_value(json!({"size": size, "clarity": clarity, "novelty": "edit",
            "risk": risk, "tests": "present"}))
        .unwrap(),
    );
    item
}

fn proposed(item: &Item, rules: &[LabelRule]) -> (FlowId, String) {
    propose(item, item.rating.as_ref(), rules)
}

fn rule(label: &str, flow: &str) -> LabelRule {
    LabelRule {
        label: label.to_owned(),
        flow: flow_id(flow),
    }
}

#[test]
fn a_label_rule_wins() {
    let small = rated_with(&["Docs", "bug"], ("one", "exact", "none"));
    let rules = [rule("security", "feature"), rule("bug", "research")];

    assert_eq!(
        proposed(&small, &rules),
        (flow_id("research"), "label bug".to_owned())
    );
    // The first rule that matches wins, in any case.
    let both = [rule("DOCS", "brainstorm"), rule("bug", "research")];
    assert_eq!(proposed(&small, &both).0, flow_id("brainstorm"));
    // No label matches: the rating decides.
    assert_eq!(
        proposed(&small, &[rule("ui", "research")]).0,
        flow_id("quick-fix")
    );
}

#[test]
fn small_and_clear_proposes_quick_fix() {
    for signals in [
        ("one", "exact", "none"),
        ("one", "named", "none"),
        ("few", "exact", "none"),
    ] {
        assert_eq!(
            proposed(&rated_with(&[], signals), &[]),
            (flow_id("quick-fix"), SMALL_AND_CLEAR.to_owned()),
            "{signals:?}"
        );
    }
}

#[test]
fn risk_data_proposes_feature() {
    for risk in ["data", "guard"] {
        assert_eq!(
            proposed(&rated_with(&[], ("one", "exact", risk)), &[]),
            (flow_id("feature"), NOT_SMALL_AND_CLEAR.to_owned()),
            "{risk}"
        );
    }
}

#[test]
fn open_clarity_proposes_feature() {
    for signals in [
        ("one", "open", "none"),
        ("few", "named", "none"),
        ("few", "open", "none"),
        ("many", "exact", "none"),
        ("repos", "exact", "none"),
    ] {
        assert_eq!(
            proposed(&rated_with(&[], signals), &[]).0,
            flow_id("feature"),
            "{signals:?}"
        );
    }
    // A rating with no signals (a store written before them), or none: Feature.
    let mut old = rated_with(&[], ("one", "exact", "none"));
    old.rating.as_mut().unwrap().signals = None;
    assert_eq!(proposed(&old, &[]).0, flow_id("feature"));
    assert_eq!(propose(&old, None, &[]).0, flow_id("feature"));
}

#[test]
fn research_brainstorm_and_quick_task_are_never_proposed() {
    let words = |values: &[&'static str]| values.to_vec();
    let never = [
        flow_id("research"),
        flow_id("brainstorm"),
        flow_id("quick-task"),
    ];
    for size in words(&["one", "few", "many", "repos"]) {
        for clarity in words(&["exact", "named", "open"]) {
            for risk in words(&["none", "data", "guard"]) {
                let (flow, _) = proposed(&rated_with(&[], (size, clarity, risk)), &[]);
                assert!(!never.contains(&flow), "{size} {clarity} {risk}: {flow}");
            }
        }
    }
}

/// Ruling R40 (D3, R5): a `myDefaults` doc may not delete a flow that a repository's label rule
/// names; it is refused with R5's words and the repository.
#[test]
fn my_defaults_may_not_delete_a_flow_a_repository_label_rule_names() {
    let docs = inbox(vec![
        (
            "1795000000000-myDefaults-a",
            taken(
                &json!({"kind": "myDefaults", "flows": {"flows": {"fdig": {"name": "Dig", "kind": "research"}}}}),
                "2026-11-22T09:00:00.000Z",
            ),
        ),
        (
            "1795000000001-flows-a",
            taken(
                &flows_doc(&json!({"labelRules": [{"label": "dig", "flow": "fdig"}]})),
                "2026-11-22T09:00:01.000Z",
            ),
        ),
    ]);
    let gone = taken(
        &json!({"kind": "myDefaults", "flows": {"deleted": ["fdig"]}}),
        "2026-11-22T09:01:00.000Z",
    );

    assert_eq!(
        refusal(&HudState::default(), &gone, &docs).as_deref(),
        Some("fdig cannot be deleted: the label rule \"dig\" names it in acme/demo")
    );
}

/// Final review M4: the work side reads an Item's flow before its first start too, so a rating's
/// fields come from the flow the user picked (here a copy of Feature that turns Copilot on),
/// not from the repository's Feature; once started, its copy.
#[test]
fn the_work_side_reads_the_picked_flow_before_the_start() {
    use crate::domain::carry::examples::item;
    let docs = inbox(vec![(
        "1795000000000-flows-a",
        taken(
            &flows_doc(&json!({"flows": {"fsmall": {"name": "Small", "kind": "code"}}})),
            "2026-11-22T09:00:00.000Z",
        ),
    )]);
    let mut state = HudState::default();
    let mut picked = item("acme/demo", 15, "todo");
    pick(&mut picked, &flow_id("fsmall"));
    let unpicked = item("acme/demo", 16, "todo");
    let (picked_id, unpicked_id) = (
        crate::domain::examples::item_id("acme-demo-15"),
        crate::domain::examples::item_id("acme-demo-16"),
    );
    state.items.insert(picked_id.clone(), picked);
    state.items.insert(unpicked_id.clone(), unpicked);

    let flows = item_flows(&state, &docs);

    assert_eq!(flows[&picked_id].id, flow_id("fsmall"));
    assert!(!flows.contains_key(&unpicked_id));
}

/// Ruling R41 (final review I2): the flows view carries, per step value, the value below SET
/// HERE (My defaults, the accepted flow file, then the built-in), with its source; and per flow
/// the own steps below, per repository the label rules below. A repository whose accepted file
/// switches Manual QA off and whose own layer sets it on: Reset puts the file's off back.
#[test]
fn the_flows_view_says_the_value_below_set_here() {
    let repo = RepoName::new("acme/demo").unwrap();
    let mut state = HudState::default();
    state.flow_files.insert(
        repo.clone(),
        crate::domain::flow_file::FileRecord {
            view: None,
            accepted: Some(crate::domain::flow_file::FileVersion {
                blob: "b1".to_owned(),
                layer: layer(&json!({
                    "flows": {"feature": {"steps": {"qa": {"on": false}},
                        "own": [own_step("afterImplement", &json!({"kind": "command", "command": "npm run lint"}))]}},
                    "labelRules": [{"label": "docs", "flow": "quick-fix"}]})),
            }),
            offered: None,
        },
    );
    let docs = inbox(vec![(
        "1795000000000-flows-a",
        taken(
            &flows_doc(
                &json!({"flows": {"feature": {"steps": {"qa": {"on": true}}, "own": []}},
                "labelRules": []}),
            ),
            "2026-11-22T09:00:00.000Z",
        ),
    )]);

    let view = flows_of(&state, &docs, &repo);

    let feature = view
        .flows
        .iter()
        .find(|flow| flow.id == FlowId::feature())
        .unwrap();
    let qa = feature
        .steps
        .iter()
        .find(|step| step.key == StepKey::BuiltIn(BuiltInStep::Qa))
        .unwrap();
    assert!(qa.settings.on);
    assert_eq!(qa.sources.on, FlowSource::SetHere);
    let below = qa.below.as_ref().unwrap();
    assert!(!below.settings.on);
    assert_eq!(below.sources.on, FlowSource::RepoFile);
    assert_eq!(below.settings.prompt, None);
    assert_eq!(feature.own_below.source, FlowSource::RepoFile);
    assert_eq!(feature.own_below.value.len(), 1);
    assert_eq!(view.label_rules_below.source, FlowSource::RepoFile);
    assert_eq!(view.label_rules_below.value[0].label, "docs");
}

/// The HUD's fake engine shows these views (`fixtures/flow-views.json`, P6 Task 1, Ruling P5-R43):
/// the default flows and My defaults, and each named case's views over its taken docs. The fake
/// restates no flow rule; these tests hold its data equal to the engine's own answers.
const FLOW_VIEWS: &str = include_str!("../../../../fixtures/flow-views.json");

/// Where [`FLOW_VIEWS`] is, for `JARVIS_BLESS_FLOW_VIEWS=1`, which writes the engine's views there.
const FLOW_VIEWS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/flow-views.json");

/// A repository no case's doc names: what a case's `otherRepos` view is computed for.
const OTHER_REPO: &str = "example/no-flows-doc";

/// The engine's flows (one view per repository of `repos`) and My defaults over `entries`, the
/// inbox entries of a case, each `{id, ...doc}`, and `files`, the flow files it holds accepted
/// (`HudState.flow_files`, by repository; null: none).
fn views_over(entries: &[Value], files: &Value, repos: &[String]) -> (Value, Value) {
    let docs = inbox(
        entries
            .iter()
            .map(|entry| {
                let id = entry["id"].as_str().unwrap();
                let mut doc = entry.clone();
                doc.as_object_mut().unwrap().remove("id");
                (id, serde_json::from_value(doc).unwrap())
            })
            .collect(),
    );
    let state = HudState {
        flow_files: serde_json::from_value(files.clone()).unwrap_or_default(),
        ..HudState::default()
    };
    let flows: serde_json::Map<String, Value> = repos
        .iter()
        .map(|repo| {
            let name = RepoName::new(repo.as_str()).unwrap();
            let view = serde_json::to_value(flows_of(&state, &docs, &name)).unwrap();
            (repo.clone(), view)
        })
        .collect();
    (
        Value::Object(flows),
        serde_json::to_value(my_defaults_view(&docs)).unwrap(),
    )
}

/// The views of the golden file, each once: a view equal to one already listed takes its name.
/// The file writes each view but the two defaults as its changes from its default ([`changes`]).
#[derive(Default)]
struct ViewTable(serde_json::Map<String, Value>);

impl ViewTable {
    /// The name of `view` in the table, listed under `name` when no equal view is.
    fn name_of(&mut self, name: String, view: Value) -> Value {
        let known = self
            .0
            .iter()
            .find(|(_, listed)| **listed == view)
            .map(|(known, _)| known.clone());
        Value::String(known.unwrap_or_else(|| {
            self.0.insert(name.clone(), view);
            name
        }))
    }
}

/// The golden file as the engine computes it: `defaults` over no doc, each case over its own
/// docs, every view once in `views` and named where it is used.
fn flow_views_now(golden: &Value) -> Value {
    let mut table = ViewTable::default();
    let demo = "acme/demo".to_owned();
    let (defaults, mine) = views_over(&[], &Value::Null, std::slice::from_ref(&demo));
    let defaults = json!({
        "repoFlows": table.name_of("defaults/repo".to_owned(), defaults[&demo].clone()),
        "myDefaults": table.name_of("defaults/myDefaults".to_owned(), mine),
    });
    let mut cases = serde_json::Map::new();
    for (name, case) in golden["cases"].as_object().into_iter().flatten() {
        let entries = case["inbox"].as_array().cloned().unwrap_or_default();
        let repos: Vec<String> = case["repoFlows"]
            .as_object()
            .map(|flows| flows.keys().cloned().collect())
            .unwrap_or_default();
        let files = &case["flowFiles"];
        let (flows, mine) = views_over(&entries, files, &repos);
        let named: serde_json::Map<String, Value> = repos
            .iter()
            .map(|repo| {
                let view = table.name_of(format!("{name}/{repo}"), flows[repo].clone());
                (repo.clone(), view)
            })
            .collect();
        // Any repository no doc of the case names: its view has My defaults' layer only.
        let (other, _) = views_over(
            &entries,
            files,
            std::slice::from_ref(&OTHER_REPO.to_owned()),
        );
        let other = table.name_of(format!("{name}/other"), other[OTHER_REPO].clone());
        let mine = table.name_of(format!("{name}/myDefaults"), mine);
        let mut now = json!({ "inbox": entries, "repoFlows": named, "otherRepos": other, "myDefaults": mine });
        if !files.is_null() {
            now["flowFiles"] = files.clone();
        }
        cases.insert(name.clone(), now);
    }
    // The two defaults whole; every other view as the changes from its default.
    let views: serde_json::Map<String, Value> = table
        .0
        .iter()
        .map(|(name, view)| {
            if name.starts_with("defaults/") {
                return (name.clone(), view.clone());
            }
            let base = if view.get("permissionMode").is_some() {
                "defaults/myDefaults"
            } else {
                "defaults/repo"
            };
            let mut set = Vec::new();
            changes(&table.0[base], view, &mut Vec::new(), &mut set);
            (name.clone(), json!({ "base": base, "set": set }))
        })
        .collect();
    json!({ "about": golden["about"], "defaults": defaults, "cases": cases, "views": views })
}

/// The changes that make `base` into `now`, each `[path, value]`, in order: a value that differs,
/// each item a longer list adds (set at the index past the end), or a whole object whose keys
/// differ or a list that is shorter. The HUD's `fixtureViews.ts` applies them.
fn changes(base: &Value, now: &Value, path: &mut Vec<Value>, out: &mut Vec<Value>) {
    match (base, now) {
        _ if base == now => {}
        (Value::Object(was), Value::Object(is)) if was.keys().eq(is.keys()) => {
            for (key, value) in is {
                path.push(Value::String(key.clone()));
                changes(&was[key], value, path, out);
                path.pop();
            }
        }
        (Value::Array(was), Value::Array(is)) if was.len() <= is.len() => {
            for (index, new) in is.iter().enumerate() {
                path.push(json!(index));
                match was.get(index) {
                    Some(old) => changes(old, new, path, out),
                    None => out.push(json!([path.clone(), new])),
                }
                path.pop();
            }
        }
        _ => out.push(json!([path.clone(), now])),
    }
}

/// `JARVIS_BLESS_FLOW_VIEWS=1` writes the engine's views into the golden file (a new case's
/// `repoFlows` names its repositories, each with any value): each view on one line, the rest
/// indented.
fn bless_flow_views(now: &Value) -> bool {
    if std::env::var_os("JARVIS_BLESS_FLOW_VIEWS").is_none() {
        return false;
    }
    let pretty = |value: &Value| {
        serde_json::to_string_pretty(value)
            .unwrap()
            .replace('\n', "\n  ")
    };
    let views: Vec<String> = now["views"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, view)| format!("    {}: {}", Value::String(name.clone()), view))
        .collect();
    let text = format!(
        "{{\n  \"about\": {},\n  \"defaults\": {},\n  \"cases\": {},\n  \"views\": {{\n{}\n  }}\n}}\n",
        now["about"],
        pretty(&now["defaults"]),
        pretty(&now["cases"]),
        views.join(",\n"),
    );
    std::fs::write(FLOW_VIEWS_PATH, text).unwrap();
    true
}

#[test]
fn the_fixture_defaults_equal_the_engines_defaults() {
    let golden: Value = serde_json::from_str(FLOW_VIEWS).unwrap();
    let now = flow_views_now(&golden);
    if bless_flow_views(&now) {
        return;
    }
    for which in ["repoFlows", "myDefaults"] {
        let view =
            |file: &Value| file["views"][file["defaults"][which].as_str().unwrap_or("")].clone();
        assert_eq!(
            view(&golden),
            view(&now),
            "fixtures/flow-views.json's default {which} is not the engine's: run this test with JARVIS_BLESS_FLOW_VIEWS=1"
        );
    }
}

#[test]
fn each_fixture_flow_case_is_the_engines_view() {
    let golden: Value = serde_json::from_str(FLOW_VIEWS).unwrap();
    let now = flow_views_now(&golden);
    assert_eq!(
        golden, now,
        "fixtures/flow-views.json is not the engine's views: run the flow tests with JARVIS_BLESS_FLOW_VIEWS=1"
    );
}

// ---------------------------------------------------------------------------------------------
// The Review request flow (the Review desk).

const REVIEW_ITEM: &str = include_str!("../../../../fixtures/samples/item-review-request.json");

fn review_item() -> Item {
    serde_json::from_str(REVIEW_ITEM).unwrap()
}

/// The verdict of `step` of the built-in Review request flow for a review item, with the two
/// facts set directly (the approval's rule is `review_items`').
fn review_verdict(taken_over: bool, approved: bool, step: BuiltInStep) -> Verdict {
    let item = review_item();
    let setup = crate::domain::examples::setup_with(json!({}));
    let facts = StepFacts {
        item: Some(&item),
        labels: &[],
        rating: None,
        setup: &setup,
        changed_paths: None,
        plan_first: None,
        taken_over,
        approved,
    };
    verdicts(&resolved("review-request", &[]), &facts)
        .into_iter()
        .find_map(|(key, verdict)| (key == StepKey::BuiltIn(step)).then_some(verdict))
        .unwrap()
}

/// The Review request flow's row of the table: no issue, and its fixed Run when.
#[test]
fn the_review_request_flow_matches_fixtures_flows_json() {
    use BuiltInStep as S;
    let review = built("review-request");
    assert_eq!(review.name, "Review request");
    assert_eq!(review.kind, FlowKind::ReviewRequest);
    assert_eq!(
        review.steps[&S::Issue].options,
        StepOptions::Issue {
            creation: IssueCreation::NoIssue
        }
    );
    for step in [S::Issue, S::Workspace, S::Implement, S::Checks, S::Publish] {
        assert_eq!(review.steps[&step].run_when, RunWhen::TakenOver, "{step:?}");
    }
    for step in [S::Follow, S::Merge] {
        assert_eq!(
            review.steps[&step].run_when,
            RunWhen::ApprovedOrTakenOver,
            "{step:?}"
        );
    }
}

#[test]
fn the_code_flows_steps_are_unchanged() {
    use BuiltInStep as S;
    assert_eq!(BuiltInStep::ALL.len(), 16);
    assert_eq!(steps(FlowKind::Code), BuiltInStep::ALL.as_slice());
    assert!(!BuiltInStep::ALL.contains(&S::QuickRead));
    assert!(!BuiltInStep::ALL.contains(&S::SendReview));
    assert_eq!(
        steps(FlowKind::ReviewRequest),
        [
            S::QuickRead,
            S::SendReview,
            S::Issue,
            S::Workspace,
            S::Implement,
            S::Checks,
            S::Publish,
            S::Follow,
            S::Merge,
            S::CleanUp
        ]
    );
    let numbers: Vec<&str> = steps(FlowKind::ReviewRequest)
        .iter()
        .map(|step| step.number())
        .collect();
    assert_eq!(
        numbers,
        ["V1", "V2", "1", "6", "7", "8", "11", "12", "13", "15"]
    );
    for step in [S::QuickRead, S::SendReview, S::CleanUp] {
        assert!(required(FlowKind::ReviewRequest, step), "{step:?}");
    }
    for step in [S::Issue, S::Workspace, S::Implement, S::Publish] {
        assert!(!required(FlowKind::ReviewRequest, step), "{step:?}");
    }
}

#[test]
fn a_review_request_flow_runs_implement_only_when_taken_over() {
    use BuiltInStep as S;
    for step in [S::Workspace, S::Implement, S::Publish] {
        assert_eq!(
            review_verdict(false, true, step),
            Verdict::Skipped("runs when you took the PR over".to_owned()),
            "{step:?}"
        );
    }
    // Step 8 needs step 7, so its skip names the step it needs first.
    assert!(review_verdict(false, true, S::Checks).is_skipped());
    for step in [S::Workspace, S::Implement, S::Checks, S::Publish] {
        assert!(!review_verdict(true, false, step).is_skipped(), "{step:?}");
    }
    assert_eq!(review_verdict(true, false, S::Implement), Verdict::Runs);
}

/// Steps 12 and 13 need nothing in this flow: a review item that is not taken over skips
/// Publish, and its Follow and Merge still run once the user approved the head.
#[test]
fn follow_and_merge_run_after_your_approval_of_the_head() {
    use BuiltInStep as S;
    assert!(review_verdict(false, true, S::Publish).is_skipped());
    assert_eq!(
        review_verdict(false, true, S::Follow),
        Verdict::AsksYou(CONFIRM_FIRST.to_owned())
    );
    assert_eq!(
        review_verdict(false, true, S::Merge),
        Verdict::AsksYou("your Yes".to_owned())
    );
    assert!(!review_verdict(true, false, S::Merge).is_skipped());
}

#[test]
fn follow_and_merge_skip_with_no_approval() {
    for step in [BuiltInStep::Follow, BuiltInStep::Merge] {
        assert_eq!(
            review_verdict(false, false, step),
            Verdict::Skipped("runs when you approved the head or took the PR over".to_owned()),
            "{step:?}"
        );
    }
}

#[test]
fn the_send_review_step_defaults_to_ask_me() {
    let review = built("review-request");
    assert_eq!(decides(&review, BuiltInStep::SendReview), Decides::AskMe);
    assert_eq!(
        fixed_decides(FlowKind::ReviewRequest, BuiltInStep::SendReview),
        None
    );
    assert_eq!(
        review_verdict(false, false, BuiltInStep::SendReview),
        Verdict::AsksYou("send the review".to_owned())
    );
    assert_eq!(
        fixed_decides(FlowKind::ReviewRequest, BuiltInStep::QuickRead),
        Some(Decides::Automatic)
    );
    assert_eq!(
        review_verdict(false, false, BuiltInStep::QuickRead),
        Verdict::Runs
    );
}

/// In a code flow Publish and Follow go on by themselves; a review item's are writes others
/// see, so they ask first.
#[test]
fn publish_follow_and_merge_default_to_ask_me_in_this_flow() {
    use BuiltInStep as S;
    let review = built("review-request");
    let feature = built("feature");
    for step in [S::Publish, S::Follow, S::Merge] {
        assert_eq!(decides(&review, step), Decides::AskMe, "{step:?}");
        assert_eq!(
            fixed_decides(FlowKind::ReviewRequest, step),
            None,
            "{step:?}"
        );
    }
    assert_eq!(decides(&feature, S::Publish), Decides::Automatic);
    assert_eq!(decides(&feature, S::Follow), Decides::Automatic);
    for step in [S::Implement, S::Checks, S::Publish, S::Follow] {
        assert!(takes_if_fails(FlowKind::ReviewRequest, step), "{step:?}");
    }
    assert!(!takes_if_fails(FlowKind::ReviewRequest, S::SendReview));
}

#[test]
fn taken_over_is_refused_on_the_send_review_step() {
    let send = layer(&json!({"flows": {"review-request": {"steps": {
        "sendReview": {"runWhen": {"kind": "takenOver"}}}}}}));
    assert!(
        refusals(&send, &[]).contains(
            &"review-request: step V2 Send review cannot run when you took the PR over: only its \
              fixed steps can"
                .to_owned()
        ),
        "{:?}",
        refusals(&send, &[])
    );
    let feature = layer(&json!({"flows": {"feature": {"steps": {
        "checks": {"runWhen": {"kind": "approvedOrTakenOver"}}}}}}));
    assert_eq!(
        refusals(&feature, &[]),
        [
            "feature: step 8 Checks cannot run when you approved the head or took the PR over: \
          only its fixed steps can"
        ]
    );
    let implement = layer(&json!({"flows": {"review-request": {"steps": {
        "implement": {"runWhen": {"kind": "always"}}}}}}));
    assert_eq!(
        refusals(&implement, &[]),
        [
            "review-request: step 7 Implement, tests first runs when you took the PR over, which \
          cannot change"
        ]
    );
}

#[test]
fn a_review_request_flows_kind_is_fixed() {
    let review = FlowId::review_request();
    assert_eq!(
        kind_fixed_by(&review, &[]),
        Some(FixedKind {
            source: FlowSource::Default,
            kind: FlowKind::ReviewRequest,
            name: "Review request".to_owned(),
        })
    );
    let named = layer(&json!({"flows": {"review-request": {"kind": "code"}}}));
    assert_eq!(
        kind_fixed_by(&review, &[(FlowSource::MyDefault, &named)]).map(|fixed| fixed.kind),
        Some(FlowKind::ReviewRequest)
    );
    let copy = layer(&json!({"flows": {"fcopy": {"name": "Copy", "kind": "reviewRequest"}}}));
    assert_eq!(
        refusals(&copy, &[]),
        ["fcopy: only Jarvis's own Review request flow is of the review request kind"]
    );
}

fn with_item(item: Item) -> HudState {
    let mut state = HudState::default();
    state.items.insert(
        crate::domain::ids::ItemId::new("acme-api-482").unwrap(),
        item,
    );
    state
}

fn change_flow(to: &str) -> InboxDoc {
    serde_json::from_value(json!({"kind": "command", "type": "changeFlow",
        "item": "acme-api-482", "flow": to, "at": "2026-12-07T09:00:00.000Z", "doneAt": null,
        "note": null}))
    .unwrap()
}

#[test]
fn an_issue_item_may_not_take_the_review_request_flow() {
    let mut item = review_item();
    item.requested_review = None;
    item.pr = None;
    let review = FlowId::review_request();
    assert_eq!(flow_refusal_for(&item, &review), Some(ONLY_REVIEW_ITEMS));
    assert_eq!(flow_refusal_for(&item, &FlowId::feature()), None);
    let state = with_item(item);
    assert_eq!(
        change_flow_refusal(&state, &BTreeMap::new(), &change_flow("review-request")).as_deref(),
        Some(ONLY_REVIEW_ITEMS)
    );
    assert_eq!(
        change_flow_refusal(&state, &BTreeMap::new(), &change_flow("quick-fix")),
        None
    );
}

#[test]
fn a_review_item_may_not_change_its_flow() {
    let item = review_item();
    assert_eq!(
        flow_refusal_for(&item, &FlowId::feature()),
        Some(REVIEW_ITEM_FLOW)
    );
    assert_eq!(flow_refusal_for(&item, &FlowId::review_request()), None);
    let state = with_item(item.clone());
    for to in ["feature", "review-request"] {
        assert_eq!(
            change_flow_refusal(&state, &BTreeMap::new(), &change_flow(to)).as_deref(),
            Some(REVIEW_ITEM_FLOW),
            "{to}"
        );
    }
    assert_eq!(
        kind_of_item(&HudState::default(), &BTreeMap::new(), &item),
        FlowKind::ReviewRequest
    );
}

#[test]
fn a_label_rule_may_not_name_the_review_request_flow() {
    let rules = layer(&json!({"labelRules": [{"label": "deps", "flow": "review-request"}]}));
    assert_eq!(
        refusals(&rules, &[]),
        ["the label rule \"deps\" names the Review request flow: only a review item takes it"]
    );
}

fn my_defaults(flows: &Value) -> InboxDoc {
    serde_json::from_value(json!({"kind": "myDefaults", "flows": flows,
        "at": "2026-12-07T09:00:00.000Z", "doneAt": null, "note": null}))
    .unwrap()
}

#[test]
fn my_defaults_may_not_set_a_review_request_write_to_automatic() {
    let doc = my_defaults(&json!({"flows": {"review-request": {"steps": {
        "merge": {"decides": "automatic"}}}}}));
    assert_eq!(
        refusal(&HudState::default(), &doc, &BTreeMap::new()).as_deref(),
        Some(
            "review-request: step 13 Merge goes to Automatic only in a repository's own flows, at the desktop"
        )
    );
    let ask = my_defaults(&json!({"flows": {"review-request": {"steps": {
        "merge": {"decides": "askMe"}, "quickRead": {"instructions": "Short."}}}}}));
    assert_eq!(refusal(&HudState::default(), &ask, &BTreeMap::new()), None);
}

/// Ruling F16: Send review, Publish, Follow and Merge of the Review request flow go to
/// Automatic only at the desktop and only in a repository's own layer. One case per source:
/// the flow file (left out and named), a paired device (refused, the desktop's switch on),
/// My defaults (refused); the desktop's own `flows` doc takes it.
#[test]
fn each_review_write_goes_to_automatic_only_at_the_desktop_in_the_repository_layer() {
    use crate::domain::flow_file::{self, FileContent};
    for (step, number) in [
        ("sendReview", "V2 Send review"),
        ("publish", "11 Open the PR"),
        ("follow", "12 Follow CI and reviews"),
        ("merge", "13 Merge"),
    ] {
        let automatic = json!({"flows": {"review-request": {"steps": {
            step: {"decides": "automatic"}}}}});
        let mut content = FileContent {
            flows: layer(&automatic).flows,
            label_rules: None,
        };
        assert_eq!(
            flow_file::leave_out_review_writes(&mut content),
            [format!(
                "Review request step {number} on Automatic is left out: only the desktop sets \
                 it, in this repository's own flows"
            )],
            "flow file {step}"
        );
        assert_eq!(
            content.flows[&FlowId::review_request()]
                .steps
                .values()
                .next()
                .unwrap()
                .decides,
            None,
            "flow file {step}"
        );
        let flows: InboxDoc = serde_json::from_value(json!({"kind": "flows", "repo": "acme/api",
            "layer": automatic, "at": "2026-12-07T09:00:00.000Z", "doneAt": null,
            "note": null}))
        .unwrap();
        assert_eq!(
            crate::domain::remote_edit::judge(true, &HudState::default(), &flows, &BTreeMap::new()),
            Err(AUTOMATIC_AT_THE_DESKTOP),
            "paired device {step}"
        );
        assert_eq!(
            refusal(
                &HudState::default(),
                &my_defaults(&automatic),
                &BTreeMap::new()
            ),
            Some(format!(
                "review-request: step {number} goes to Automatic only in a repository's own \
                 flows, at the desktop"
            )),
            "My defaults {step}"
        );
        assert_eq!(
            refusal(&HudState::default(), &flows, &BTreeMap::new()),
            None,
            "the desktop {step}"
        );
    }
}
