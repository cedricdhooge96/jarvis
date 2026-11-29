use std::path::Path;

use super::*;
use crate::domain::template::names;

#[test]
fn the_prompts_names_are_the_fills_values() {
    let expected: std::collections::BTreeSet<String> =
        "n repo clone facts subject approaches editable"
            .split(' ')
            .map(str::to_owned)
            .collect();
    assert_eq!(names(PromptStep::Brainstorm.frame_text()), expected);
    let n = ItemNumber::Int(8);
    let step = crate::domain::prompt::shipped(PromptStep::Brainstorm);
    let input = |approaches| BrainstormInput {
        n: &n,
        repo: "acme/api",
        clone: Path::new("/home/me/src/api"),
        facts: r#"{"title":"Fix the {old} import"}"#.to_owned(),
        subject: "the issue {n}".to_owned(),
        approaches,
        step: &step,
    };
    let filled = prompt(input(true)).unwrap();
    assert!(
        filled.starts_with("Brainstorm item #8 in acme/api with the user."),
        "{filled}"
    );
    assert!(
        filled.contains("the issue {n}"),
        "a value is never filled again"
    );
    assert!(filled.contains("APPROACHES: Which approach?"));
    assert!(
        !filled.contains("## Your instructions"),
        "none set: no heading"
    );
    let off = prompt(input(false)).unwrap();
    assert!(!off.contains("APPROACHES:"), "B2 off: no approaches turn");
    assert!(off.contains(APPROACHES_OFF));
    let mut mine_step = step.clone();
    mine_step.instructions = Some("Ask about the phone first.".to_owned());
    let mine = prompt(BrainstormInput {
        step: &mine_step,
        ..input(true)
    })
    .unwrap();
    assert!(
        mine.contains(
            "You may read the code to ask better questions.\n\n## Your instructions\n\nAsk about the phone first.\n"
        ),
        "{mine}"
    );
}

#[test]
fn a_question_block_is_the_last_one_with_its_answers() {
    let text = "QUESTION: An old one?\n- a\n- b\n\nThen I read more.\n\
        QUESTION: Who waits?\n- A person | recommended\n* A job\n- ";
    assert_eq!(
        parse(text),
        Some(Ok(Turn::Question {
            question: "Who waits?".to_owned(),
            options: vec!["A person".to_owned(), "A job".to_owned()],
            recommended: Some("A person".to_owned()),
        }))
    );
    assert_eq!(parse("Done with the first part."), None);
    assert_eq!(parse("READY: 3f9a2c1"), None);
    assert!(matches!(parse("QUESTION: Who?\n- only one"), Some(Err(_))));
    assert!(matches!(parse("QUESTION:\n- a\n- b"), Some(Err(_))));
    assert!(matches!(
        parse("QUESTION: Who?\n- a | recommended\n- b | recommended"),
        Some(Err(_))
    ));
}

#[test]
fn an_approaches_block_keeps_names_and_notes_apart() {
    let text = "APPROACHES:\n- Stream | Fast. Slow query. | recommended\n- Index then stream | Fastest.\n- Plain";
    let Some(Ok(Turn::Approaches {
        question,
        options,
        notes,
        recommended,
    })) = parse(text)
    else {
        panic!("{:?}", parse(text));
    };
    assert_eq!(question, "Which approach?");
    assert_eq!(options, ["Stream", "Index then stream", "Plain"]);
    assert_eq!(notes, ["Fast. Slow query.", "Fastest.", ""]);
    assert_eq!(recommended, "Stream");
    let four = "APPROACHES: X?\n- a | n | recommended\n- b | n\n- c | n\n- d | n";
    assert!(matches!(parse(four), Some(Err(_))));
}

#[test]
fn a_design_block_reads_its_five_fields() {
    let text = "Here is the design.\nDESIGN:\nGoal: Fast exports.\nApproach: Stream the rows.\n\
        It keeps memory low.\nParts:\n- One migration\n- The endpoint\nNot doing: CSV.\n\
        Open points: none";
    let Some(Ok(Turn::Design(design))) = parse(text) else {
        panic!("{:?}", parse(text));
    };
    assert_eq!(design.approach, "Stream the rows. It keeps memory low.");
    assert_eq!(design.parts, ["One migration", "The endpoint"]);
    assert_eq!(design.open_points, "none");
    let fields = design.fields();
    assert_eq!(
        fields[2],
        ("Parts".to_owned(), "One migration\nThe endpoint".to_owned())
    );
    assert_eq!(design.words(), 15);
    assert!(design_text(&design).contains("Parts:\n- One migration\n- The endpoint"));
    assert_eq!(
        parse("DESIGN:\nGoal: g\nParts:\n- p"),
        Some(Err(
            "the design has no Approach, Not doing, Open points".to_owned()
        ))
    );
}

#[test]
fn only_a_brainstorm_sessions_choice_is_its_card() {
    let now = Timestamp::from_epoch_millis(1_000);
    let id = ItemId::new("acme-demo-21").unwrap();
    let turn = Turn::Question {
        question: "Who?".to_owned(),
        options: vec!["a".to_owned(), "b".to_owned()],
        recommended: None,
    };
    let card = choice_card(&id, "gh-21-brainstorm", &turn, &now).unwrap();
    assert!(is_session_choice(&card) && is_card(&card));
    let other = choice_card(&id, "gh-21-cause", &turn, &now).unwrap();
    assert!(!is_session_choice(&other));
}
