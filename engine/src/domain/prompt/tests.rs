//! The full prompt's rules (P4 Task 10, D15), in the glossary's words.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::*;
use crate::domain::template::names;

fn set(words: &str) -> BTreeSet<String> {
    words.split_whitespace().map(str::to_owned).collect()
}

fn with_prompt(step: PromptStep, prompt: Option<&str>, instructions: Option<&str>) -> StepSettings {
    let mut settings = shipped(step);
    match step.which() {
        PromptWhich::Main => settings.prompt = prompt.map(str::to_owned),
        PromptWhich::PlanReviewer => settings.reviewer_prompt = prompt.map(str::to_owned),
    }
    settings.instructions = instructions.map(str::to_owned);
    settings
}

/// The review step's frame with every value but the editable text.
fn review_frame() -> Frame {
    Frame::of(PromptStep::Review)
        .with("subject", "GitHub issue #15")
        .with("repo", "acme/demo")
        .with("data", "THE DATA")
}

#[test]
fn an_edited_prompt_replaces_the_editable_text_only() {
    let shipped_text = compose(
        PromptStep::Review,
        &shipped(PromptStep::Review),
        &review_frame(),
    )
    .unwrap();
    let edited = compose(
        PromptStep::Review,
        &with_prompt(PromptStep::Review, Some("Check the {braces} too."), None),
        &review_frame(),
    )
    .unwrap();
    let built_in = PromptStep::Review.built_in_text().trim();
    assert!(shipped_text.contains(built_in), "{shipped_text}");
    assert!(!edited.contains(built_in), "{edited}");
    // The user's braces are never filled; the frame around it is the same text.
    assert_eq!(
        edited,
        shipped_text.replace(built_in, "Check the {braces} too.")
    );
    assert!(edited.contains(
        "Review the change for GitHub issue #15 in acme/demo.\n\nCheck the {braces} too.\n"
    ));
    // A blank prompt never blanks the step: the built-in text holds.
    let blank = compose(
        PromptStep::Review,
        &with_prompt(PromptStep::Review, Some("  \n"), None),
        &review_frame(),
    )
    .unwrap();
    assert_eq!(blank, shipped_text);
}

#[test]
fn the_frame_keeps_every_placeholder() {
    let expected = [
        (PromptStep::Rate, "data rules editable task"),
        (PromptStep::Plan, "data rules editable task"),
        (PromptStep::PlanReviewer, "data rules editable task"),
        (
            PromptStep::Design,
            "n repo system clone facts issue answers artifact copies editable",
        ),
        (
            PromptStep::Implement,
            "answers branch clone conflict copilot design editable extras issue n port pr_template \
             repo resume reviewers",
        ),
        (PromptStep::Review, "repo data editable subject"),
        (
            PromptStep::Qa,
            "n repo worktree sha url facts diffstat files editable round since run_limits preview",
        ),
        (PromptStep::Research, "n repo clone facts issue editable"),
        (
            PromptStep::Brainstorm,
            "n repo clone facts subject approaches editable",
        ),
        (PromptStep::QuickRead, "n repo data editable"),
    ];
    for (step, words) in expected {
        assert_eq!(names(step.frame_text()), set(words), "{step:?}");
        let lines: Vec<&str> = step
            .frame_text()
            .lines()
            .filter(|line| line.contains(EDITABLE_LINE))
            .collect();
        assert_eq!(lines, [EDITABLE_LINE], "{step:?}: one `{{editable}}` line");
        assert!(
            names(step.built_in_text()).is_empty(),
            "{step:?}: the editable text holds no placeholder"
        );
        assert!(!holds_the_heading(step.built_in_text()), "{step:?}");
    }
    assert_eq!(PromptStep::ALL.len(), expected.len());
}

/// `step`'s frame with every placeholder but `{editable}` given the value `V`.
fn frame_of(step: PromptStep) -> Frame {
    names(step.frame_text())
        .into_iter()
        .filter(|name| name != "editable")
        .fold(Frame::of(step), |frame, name| {
            frame.with(Box::leak(name.into_boxed_str()), "V")
        })
}

#[test]
fn your_instructions_go_under_their_heading() {
    let settings = with_prompt(PromptStep::Review, Some("Mine."), Some("  Use tabs.\n"));
    let composed = compose(PromptStep::Review, &settings, &frame_of(PromptStep::Review)).unwrap();
    assert!(
        composed.ends_with("Mine.\n\n## Your instructions\n\nUse tabs.\n"),
        "{composed}"
    );
    // The editable text is the step's text alone; blank instructions add no heading.
    assert_eq!(
        EditableText::of(PromptStep::Review, &settings).as_str(),
        "Mine."
    );
    let blank = with_prompt(PromptStep::Implement, None, Some(" "));
    let composed = compose(
        PromptStep::Implement,
        &blank,
        &frame_of(PromptStep::Implement),
    )
    .unwrap();
    assert!(!composed.contains("## Your instructions"), "{composed}");
    // The plan reviewer takes none: they are the planner's, which go before its task line.
    let reviewer = with_prompt(
        PromptStep::PlanReviewer,
        Some("Check it."),
        Some("Be short."),
    );
    let checked = compose(
        PromptStep::PlanReviewer,
        &reviewer,
        &frame_of(PromptStep::PlanReviewer),
    )
    .unwrap();
    assert_eq!(checked, "V\n\nV\n\nCheck it.\n\nV\n");
    let planned = compose(PromptStep::Plan, &reviewer, &frame_of(PromptStep::Plan)).unwrap();
    assert_eq!(
        planned,
        format!(
            "V\n\nV\n\n{}\n\n## Your instructions\n\nBe short.\n\nV\n",
            PromptStep::Plan.built_in_text().trim()
        )
    );
}

/// D15 ("at its end", fix round 1 M2): in the six frames whose task line does not come last
/// (the Worker's, the reviewer's, the QA author's, the design Agent's, the Research and the
/// Brainstorm sessions'), "Your instructions" end the prompt: no text of the frame follows
/// them, and the editable text comes right before them.
#[test]
fn your_instructions_end_the_six_prompts() {
    let six = [
        PromptStep::Implement,
        PromptStep::Review,
        PromptStep::Qa,
        PromptStep::Design,
        PromptStep::Research,
        PromptStep::Brainstorm,
    ];
    for step in six {
        let settings = with_prompt(step, Some("MY TEXT"), Some("MY RULES"));
        let composed = compose(step, &settings, &frame_of(step)).unwrap();
        let resume = if step == PromptStep::Implement {
            "\nV"
        } else {
            ""
        };
        assert!(
            composed.ends_with(&format!(
                "MY TEXT{resume}\n\n## Your instructions\n\nMY RULES\n"
            )),
            "{step:?}: {composed}"
        );
        assert_eq!(
            composed.matches("## Your instructions").count(),
            1,
            "{step:?}"
        );
    }
    // The design Agent's steps to publish and to save the copies come before its text.
    let design = compose(
        PromptStep::Design,
        &with_prompt(PromptStep::Design, None, Some("Use the dark theme.")),
        &frame_of(PromptStep::Design),
    )
    .unwrap();
    let heading = design.find("## Your instructions").unwrap();
    for frame_part in [
        "Draw the proposals as the artboards of one Design artifact",
        "End with the line 'PROPOSALS:'",
    ] {
        assert!(
            design.find(frame_part).unwrap() < heading,
            "{frame_part}: {design}"
        );
    }
    assert!(design.find("2. Draw 3 to 5 proposals").unwrap() < heading);
    assert!(design.ends_with("## Your instructions\n\nUse the dark theme.\n"));
}

#[test]
fn a_prompt_over_64_kib_is_too_large() {
    assert_eq!(EditableText::new("a".repeat(MAX_PROMPT + 1)), Err(TooLarge));
    assert!(EditableText::new("a".repeat(MAX_PROMPT)).is_ok());
    assert_eq!(TooLarge.to_string(), "a full prompt is over 64 KiB");
    // A stored text over the limit (a migrated one) still runs whole.
    let long = "b".repeat(MAX_PROMPT + 10);
    let settings = with_prompt(PromptStep::Rate, Some(&long), None);
    assert_eq!(EditableText::of(PromptStep::Rate, &settings).as_str(), long);
}

fn inbox(docs: &[(&str, Value)]) -> BTreeMap<InboxId, InboxDoc> {
    docs.iter()
        .map(|(id, doc)| {
            let mut doc = doc.clone();
            doc["at"] = json!("2026-11-22T09:00:00.000Z");
            doc["doneAt"] = json!("2026-11-22T09:00:01.000Z");
            doc["note"] = Value::Null;
            (
                InboxId::new(*id).unwrap(),
                serde_json::from_value(doc).unwrap(),
            )
        })
        .collect()
}

fn layer_with(step: &str, patch: &Value) -> Value {
    json!({"flows": {"feature": {"steps": {step: patch}}}})
}

fn read(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    scope: &str,
    step: BuiltInStep,
    which: PromptWhich,
    below: bool,
) -> PromptView {
    view(
        &crate::domain::HudState::default(),
        inbox,
        &PromptScope::of_word(scope).unwrap(),
        &FlowId::new("feature").unwrap(),
        &StepKey::BuiltIn(step),
        which,
        below,
    )
    .unwrap()
}

/// `prompt.get`: a layer's own text exactly (no "Your instructions" appended), the text below
/// a layer with `below`, for a repository and for My defaults; the built-in text with none.
#[test]
fn a_prompt_read_gives_a_layers_own_text_and_the_text_below_it() {
    let docs = inbox(&[
        (
            "1793534400000-my",
            json!({"kind": "myDefaults",
                "flows": layer_with("implement", &json!({"prompt": "Mine. {n}\n", "instructions": "Lint."}))}),
        ),
        (
            "1793534400001-flows",
            json!({"kind": "flows", "repo": "acme/demo",
                "layer": layer_with("implement", &json!({"prompt": "Here.  "}))}),
        ),
    ]);
    let main = PromptWhich::Main;
    let here = read(&docs, "acme/demo", BuiltInStep::Implement, main, false);
    assert_eq!(
        (here.editable.as_str(), here.source),
        ("Here.  ", FlowSource::SetHere)
    );
    assert_eq!(here.frame, PromptStep::Implement.frame_text());
    let under = read(&docs, "acme/demo", BuiltInStep::Implement, main, true);
    assert_eq!(
        (under.editable.as_str(), under.source),
        ("Mine. {n}\n", FlowSource::MyDefault)
    );
    let mine = read(
        &docs,
        MY_DEFAULTS_SCOPE,
        BuiltInStep::Implement,
        main,
        false,
    );
    assert_eq!(
        (mine.editable.as_str(), mine.source),
        ("Mine. {n}\n", FlowSource::MyDefault)
    );
    let under_mine = read(&docs, MY_DEFAULTS_SCOPE, BuiltInStep::Implement, main, true);
    assert_eq!(
        (under_mine.editable.as_str(), under_mine.source),
        (PromptStep::Implement.built_in_text(), FlowSource::Default)
    );
    // A repository with nothing set reads the layers under it; step 2 is shared.
    let other = read(&docs, "acme/other", BuiltInStep::Rate, main, false);
    assert_eq!(
        (other.editable.as_str(), other.source),
        (PromptStep::Rate.built_in_text(), FlowSource::Default)
    );
    assert_eq!(other.frame, "{data}\n\n{rules}\n\n{editable}\n\n{task}\n");
}

#[test]
fn a_step_no_agent_runs_and_an_unknown_scope_have_no_prompt() {
    let docs = inbox(&[]);
    let scope = PromptScope::of_word("acme/demo").unwrap();
    let feature = FlowId::new("feature").unwrap();
    for (key, which) in [
        (StepKey::BuiltIn(BuiltInStep::Merge), PromptWhich::Main),
        (
            StepKey::BuiltIn(BuiltInStep::Implement),
            PromptWhich::PlanReviewer,
        ),
        (
            StepKey::BuiltIn(BuiltInStep::Investigate),
            PromptWhich::Main,
        ),
    ] {
        assert!(
            view(
                &crate::domain::HudState::default(),
                &docs,
                &scope,
                &feature,
                &key,
                which,
                false
            )
            .is_err(),
            "{key}"
        );
    }
    assert!(
        view(
            &crate::domain::HudState::default(),
            &docs,
            &scope,
            &FlowId::new("f9").unwrap(),
            &StepKey::BuiltIn(BuiltInStep::Implement),
            PromptWhich::Main,
            false
        )
        .is_err()
    );
    assert_eq!(PromptScope::of_word("not a repo"), None);
}

/// Rulings R4 and R29: the plan reviewer's prompt is its own step key beside `prompt`. A newer
/// layer that changes step 5's options keeps the prompt below, with its source.
#[test]
fn an_options_change_keeps_the_plan_reviewers_prompt() {
    let docs = inbox(&[
        (
            "1793534400000-my",
            json!({"kind": "myDefaults", "flows": layer_with("plan", &json!({
                "reviewerPrompt": "Check mine.",
                "options": {"kind": "plan", "fields": ["outcome"], "wordLimit": 120}}))}),
        ),
        (
            "1793534400001-flows",
            json!({"kind": "flows", "repo": "acme/demo", "layer": layer_with("plan", &json!({"options":
                {"kind": "plan", "fields": ["doneWhen"], "wordLimit": 57}}))}),
        ),
    ]);
    let reviewer = read(
        &docs,
        "acme/demo",
        BuiltInStep::Plan,
        PromptWhich::PlanReviewer,
        false,
    );
    assert_eq!(
        (reviewer.editable.as_str(), reviewer.source),
        ("Check mine.", FlowSource::MyDefault)
    );
    let empty = crate::domain::HudState::default();
    let layers = flow::scope_layers(
        &empty,
        &docs,
        RepoName::new("acme/demo").ok().as_ref(),
        false,
    );
    let resolved = flow::resolve(&FlowId::new("feature").unwrap(), &layers).unwrap();
    let plan = resolved
        .view(&resolved)
        .steps
        .into_iter()
        .find(|step| step.key == StepKey::BuiltIn(BuiltInStep::Plan))
        .unwrap();
    assert_eq!(plan.reviewer_prompt_set, Some(FlowSource::MyDefault));
    assert_eq!(plan.sources.options, FlowSource::SetHere);
    assert_eq!(plan.sources.reviewer_prompt, FlowSource::MyDefault);
}

/// Ruling R29: a Reset of step 5's options in the same layer (`options: null`, the layer below's
/// options back) keeps that layer's own plan reviewer's prompt.
#[test]
fn a_same_layer_reset_of_step_5s_options_keeps_its_reviewer_prompt() {
    let docs = inbox(&[(
        "1793534400001-flows",
        json!({"kind": "flows", "repo": "acme/demo", "layer": layer_with("plan", &json!({
            "reviewerPrompt": "Check ours.", "options": null}))}),
    )]);
    let reviewer = read(
        &docs,
        "acme/demo",
        BuiltInStep::Plan,
        PromptWhich::PlanReviewer,
        false,
    );
    assert_eq!(
        (reviewer.editable.as_str(), reviewer.source),
        ("Check ours.", FlowSource::SetHere)
    );
}

/// D15: the bundled skills are gone, and so is the word. No line of the engine's source or of
/// `engine/prompts/` holds "skill" in any case, but a line that reads old data or keeps the old
/// text byte for byte, each named in [`OLD_DATA`]. Left out of the scan: `store/` (it reads an
/// old store's `skills` key and names), `helper/` and `host/` (Claude's own `skills/` config
/// folder; no helper change in P4), and this file.
#[test]
fn no_skill_word_is_left() {
    let skipped = ["store/", "helper/", "host/", "domain/prompt/tests.rs"];
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    for (root, extension) in [
        (manifest.join("src"), "rs"),
        (manifest.join("prompts"), "md"),
    ] {
        let mut files = vec![root.clone()];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                for entry in std::fs::read_dir(&path).unwrap() {
                    files.push(entry.unwrap().path());
                }
                continue;
            }
            let name = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.extension().is_none_or(|ext| ext != extension)
                || skipped.iter().any(|skip| name.starts_with(skip))
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (number, line) in text.lines().enumerate() {
                let allowed = OLD_DATA
                    .iter()
                    .any(|(file, words)| name.ends_with(file) && line.contains(words));
                if line.to_lowercase().contains("skill") && !allowed {
                    found.push(format!("{name}:{}: {}", number + 1, line.trim()));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
    assert!(!manifest.join("skills").exists(), "engine/skills is gone");
}

/// The lines [`no_skill_word_is_left`] allows, by file and the words they hold: each reads old
/// data (a store or an answer of before), refuses an old frame, or keeps the rater's text byte
/// for byte (its parity with before P4).
const OLD_DATA: &[(&str, &str)] = &[
    // The rater's test that the old words are gone from its prompt.
    (
        "domain/rating.rs",
        "[\"worker skill\", \"track rule\", \"Track\"]",
    ),
    // The frames P4 deleted, refused, and the snapshot key that is gone.
    (
        "protocol/mod.rs",
        "\"skill.get\", \"skill.put\", \"skill.remove\"",
    ),
    ("protocol/mod.rs", "\"skill\": \"rater\""),
    ("protocol/mod.rs", "get(\"skills\")"),
    // A stored start of before spec §9.1, and an old Worker line.
    ("domain/worker.rs", "noSkill"),
    ("domain/worker.rs", "no skill fix-issue"),
    ("rules/tests/results_and_commands.rs", "no skill fix-issue"),
    // An old store's confirm and route answer.
    (
        "domain/answers.rs",
        "the clone cannot load the worker skill ",
    ),
    (
        "rules/tests/results_and_commands.rs",
        "the clone cannot load the worker skill",
    ),
    ("domain/design.rs", "Follow the worker skill's design rule"),
];

/// D15 and Ruling R6: a doc that sets a full prompt over 64 KiB, or one that holds the line
/// `## Your instructions`, is refused with the reason, one per line.
#[test]
fn a_doc_refuses_a_prompt_over_64_kib_or_one_that_holds_the_heading() {
    let doc = |patch: Value| -> InboxDoc {
        serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
            "layer": layer_with("implement", &patch),
            "at": "2026-11-22T09:00:00.000Z", "doneAt": null, "note": null}))
        .unwrap()
    };
    let none = BTreeMap::new();
    let long = doc(json!({"prompt": "a".repeat(MAX_PROMPT + 1)}));
    assert_eq!(
        flow::refusal(&crate::domain::HudState::default(), &long, &none).as_deref(),
        Some("feature step 7: a full prompt is over 64 KiB")
    );
    let headed = doc(json!({"prompt": "Mine.\n\n## Your instructions\n\nLint."}));
    assert_eq!(
        flow::refusal(&crate::domain::HudState::default(), &headed, &none).as_deref(),
        Some(
            "feature step 7: a full prompt cannot hold the line ## Your instructions: the step \
             panel edits Your instructions"
        )
    );
    assert_eq!(
        flow::refusal(
            &crate::domain::HudState::default(),
            &doc(json!({"prompt": "Mine."})),
            &none
        ),
        None
    );
}
