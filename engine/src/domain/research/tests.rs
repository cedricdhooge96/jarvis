use std::path::Path;

use super::*;
use crate::domain::template::names;

fn report(next: &[&str]) -> Report {
    Report {
        question: "Why does checkout fail?".to_owned(),
        findings: vec!["A null card id.".to_owned()],
        evidence: vec!["src/cards/store.ts:88".to_owned()],
        next: next.iter().map(|step| (*step).to_owned()).collect(),
    }
}

#[test]
fn the_prompts_names_are_the_fills_values() {
    let expected: std::collections::BTreeSet<String> = "n repo clone facts issue editable"
        .split(' ')
        .map(str::to_owned)
        .collect();
    assert_eq!(names(PromptStep::Research.frame_text()), expected);
    let n = ItemNumber::Int(8);
    let mut step = crate::domain::prompt::shipped(PromptStep::Research);
    let filled = prompt(ResearchInput {
        n: &n,
        repo: "acme/api",
        clone: Path::new("/home/me/src/api"),
        facts: r#"{"title":"Fix the {old} import"}"#.to_owned(),
        issue: "the issue {n}".to_owned(),
        step: &step,
    })
    .unwrap();
    assert!(filled.starts_with("Research the question of item #8 in acme/api."));
    for value in [
        "/home/me/src/api",
        "Fix the {old} import",
        "the issue {n}",
        "1. Say the question the item asks, in one sentence.",
        REPORT_DONE,
        "Question:",
        "Findings:",
        "Evidence:",
        "Next:",
    ] {
        assert!(filled.contains(value), "the prompt holds {value}");
    }
    assert!(
        !filled.contains("## Your instructions"),
        "none set: no heading"
    );
    // The hand-off rule's text, migrated to R1's "Your instructions", goes under its heading.
    step.instructions = Some("Hand it to the platform team.".to_owned());
    let handed = prompt(ResearchInput {
        n: &n,
        repo: "acme/api",
        clone: Path::new("/home/me/src/api"),
        facts: String::new(),
        issue: String::new(),
        step: &step,
    })
    .unwrap();
    assert!(
        handed.ends_with("## Your instructions\n\nHand it to the platform team.\n"),
        "{handed}"
    );
}

#[test]
fn parse_reads_the_four_lists_above_the_last_line() {
    let text = "Some thinking first.\nQuestion: Why does checkout fail\nfor a saved card?\n\
        Findings:\n- A null card id.\n* The checkout reads it as null.\nEvidence:\n\
        - src/cards/store.ts:88\nNext:\n- Backfill the ids\n\nREPORT: done\n";
    let report = parse(text).unwrap().unwrap();
    assert_eq!(report.question, "Why does checkout fail for a saved card?");
    assert_eq!(
        report.findings,
        ["A null card id.", "The checkout reads it as null."]
    );
    assert_eq!(report.evidence, ["src/cards/store.ts:88"]);
    assert_eq!(report.next, ["Backfill the ids"]);
}

#[test]
fn parse_refuses_another_last_line_and_a_report_with_no_question() {
    assert_eq!(parse("Question: Why?\nFindings:\n- x\nREADY: abc"), None);
    assert_eq!(parse("HANDOFF: done"), None, "the hand-off's line is gone");
    assert_eq!(parse(""), None);
    assert_eq!(
        parse("Findings:\n- x\nREPORT: done"),
        Some(Err("the report names no question".to_owned()))
    );
    assert_eq!(
        parse("Question: Why?\nREPORT: done"),
        Some(Err(
            "the report has no findings and says nothing it checked".to_owned()
        ))
    );
}

#[test]
fn the_text_is_the_report_with_the_marker_last() {
    let text = text(&report(&["Backfill the ids"]));
    assert_eq!(
        text,
        "**Question:** Why does checkout fail?\n\n### Findings\n- A null card id.\n\n\
         ### Evidence\n- src/cards/store.ts:88\n\n### Next steps\n- Backfill the ids\n\n\
         <!-- jarvis: research -->"
    );
    let comment = |author: &str, body: &str| IssueComment {
        author: Some(author.to_owned()),
        body: body.to_owned(),
    };
    assert!(posted(&[comment("Me-Login", &text)], "me-login"));
    assert!(!posted(&[comment("someone", &text)], "me-login"));
    assert!(!posted(
        &[comment("me-login", "A plain comment.")],
        "me-login"
    ));
}

#[test]
fn the_card_is_built_from_the_item() {
    let id = ItemId::new("acme-demo-15").unwrap();
    let at = Timestamp::new("2026-11-26T12:00:00.000Z").unwrap();
    let research = Research {
        report: Some(report(&["One", "Two"])),
        made: vec![Some(41)],
        posted: true,
        pending: None,
        asked_at: None,
    };
    let Some(Question::Report {
        item,
        next,
        made,
        posted,
        text: shown,
        asked_at,
        ..
    }) = card(&id, &research, &at)
    else {
        panic!();
    };
    assert_eq!(item, Some(id.clone()));
    assert_eq!(next, ["One", "Two"]);
    assert_eq!(made, [Some(41), None], "made is as long as next");
    assert!(posted);
    assert_eq!(shown, text(research.report.as_ref().unwrap()));
    assert_eq!(asked_at, at);
    assert_eq!(QuestionId::of_report(&id).as_str(), "acme-demo-15-report");
    assert_eq!(
        card(&id, &Research::default(), &at),
        None,
        "no report, no card"
    );
}

#[test]
fn read_answer_takes_the_three_answers_only() {
    let mut item: Item =
        serde_json::from_str(include_str!("../../../../fixtures/samples/item.json")).unwrap();
    item.research = Some(Research {
        report: Some(report(&["One", "Two"])),
        made: vec![None, None],
        ..Research::default()
    });
    assert_eq!(
        read_answer(&item, " make issues ", false, &[1]),
        Ok(Answer::MakeIssues(vec![1]))
    );
    assert_eq!(read_answer(&item, "Done", false, &[]), Ok(Answer::Done));
    assert_eq!(
        read_answer(&item, "Done", false, &[0]),
        Ok(Answer::Done),
        "ticked is ignored"
    );
    assert!(read_answer(&item, "Done", true, &[]).is_err(), "no clarify");
    assert!(
        read_answer(&item, "Yes", false, &[]).is_err(),
        "no free answer"
    );
}

/// The shared write record (`make_issues::IssuesWrite`) keeps the stored shape of Task 7's
/// `Issues` record: a store written before the move reads the same.
#[test]
fn a_stored_issues_write_keeps_its_shape() {
    let stored = serde_json::json!({
        "kind": "issues", "ticked": [1, 2], "since": "2026-11-26T10:00:00.000Z", "held": 1
    });
    let write: ResearchWrite = serde_json::from_value(stored.clone()).unwrap();
    assert!(
        matches!(&write, ResearchWrite::Issues(write) if write.ticked == [1, 2] && write.held == 1)
    );
    assert_eq!(serde_json::to_value(&write).unwrap(), stored);
    let comment: ResearchWrite =
        serde_json::from_value(serde_json::json!({"kind": "comment"})).unwrap();
    assert_eq!(comment, ResearchWrite::Comment);
}
