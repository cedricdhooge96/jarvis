//! The split of the user's part (issue #37), in the glossary's words.

use super::{
    NO, Proposal, Said, SplitStep, SplitWrites, YES, YourPart, card, is_card, proposal_of,
    todo_option, your_part,
};
use crate::domain::github::{IssueComment, Opened, WriteOutcome};
use crate::domain::ids::{ItemId, QuestionId, Timestamp};
use crate::domain::question::Question;

fn comment(author: &str, body: &str) -> IssueComment {
    IssueComment {
        author: Some(author.to_owned()),
        body: body.to_owned(),
    }
}

const NOTE: &str = "Meeting notes:\n\n- move the frame to the new host - bob\n- use a read-only \
                    key for the frame - Alex\n- [ ] review the access rules (@carol)\n";

#[test]
fn a_comments_action_list_names_the_users_part_by_login() {
    let part = your_part("", &[comment("bob", NOTE)], "alex").unwrap();
    assert_eq!(part.lines, ["use a read-only key for the frame"]);
    assert_eq!(part.source, "a comment by @bob");
    assert_eq!(part.quote, "- use a read-only key for the frame - Alex");
}

#[test]
fn an_at_mention_and_an_unchecked_task_name_the_user_too() {
    let body = "Steps:\n- [ ] @alex: rotate the key\n1. update the docs (@alex)\n";
    let part = your_part(body, &[], "alex").unwrap();
    assert_eq!(part.lines, ["rotate the key", "update the docs"]);
    assert_eq!(part.source, "its body");
}

#[test]
fn the_body_comes_before_the_comments() {
    let part = your_part(
        "- write the test - alex",
        &[comment("bob", "- ship it - alex")],
        "alex",
    )
    .unwrap();
    assert_eq!(part.lines, ["write the test", "ship it"]);
    assert_eq!(part.source, "its body");
}

#[test]
fn no_line_is_a_part_that_is_no_list_item_a_checked_task_code_or_another_login() {
    let body = "Thanks alex for the notes.\n- [x] set up the frame - alex\n```\n- alex: not \
                this\n```\n- ask alexander about it\n- ask @alex-two about it\n";
    assert_eq!(your_part(body, &[], "alex"), None);
}

#[test]
fn a_comment_jarvis_marked_is_its_own() {
    let marked = comment(
        "acme-demo",
        "- On Hold until acme/infra#3 closes - alex\n\n<!-- jarvis: hold -->",
    );
    assert_eq!(your_part("", &[marked], "alex"), None);
}

#[test]
fn an_item_that_is_the_login_alone_is_no_action() {
    assert_eq!(your_part("- @alex", &[], "alex"), None);
}

fn part() -> YourPart {
    YourPart {
        lines: vec!["use a read-only key for the frame".to_owned()],
        quote: "- use a read-only key for the frame - Alex".to_owned(),
        source: "a comment by @bob".to_owned(),
    }
}

#[test]
fn the_proposal_is_titled_by_the_first_action_and_its_body_says_part_of_the_parent() {
    let proposal = Proposal::of_part(12, "acme/infra#3", &part());
    assert_eq!(proposal.title, "Use a read-only key for the frame");
    assert_eq!(
        proposal.body,
        "Part of #12\n\nYour part of #12, from a comment by @bob:\n\n- use a read-only key for \
         the frame\n\n#12 waits for acme/infra#3; this part is yours to start now."
    );
    assert_eq!(Proposal::read(&proposal.draft()), Some(proposal));
}

#[test]
fn the_users_own_text_changes_the_title_and_with_more_lines_the_scope() {
    let proposal = Proposal::of_part(12, "acme/infra#3", &part());
    let titled = proposal.with_answer(12, "read-only key for the frame");
    assert_eq!(titled.title, "Read-only key for the frame");
    assert_eq!(titled.body, proposal.body);
    let scoped = proposal.with_answer(12, "Read-only key\nOnly the frame's key, not the API's.");
    assert_eq!(scoped.title, "Read-only key");
    assert_eq!(
        scoped.body,
        "Part of #12\n\nOnly the frame's key, not the API's."
    );
}

#[test]
fn an_answer_reads_as_yes_no_or_the_users_own_text() {
    assert_eq!(Said::read(YES), Some(Said::Yes));
    assert_eq!(Said::read("yes, make the sub-issue"), Some(Said::Yes));
    assert_eq!(Said::read(NO), Some(Said::No));
    assert_eq!(
        Said::read(" Read-only key "),
        Some(Said::Own("Read-only key".to_owned()))
    );
    assert_eq!(Said::read("  "), None);
}

#[test]
fn the_card_recommends_the_split_and_carries_the_sub_issue_as_its_draft() {
    let item = ItemId::new("acme-web-12").unwrap();
    let proposal = Proposal::of_part(12, "acme/infra#3", &part());
    let at = Timestamp::new("2026-12-01T10:00:00.000Z").unwrap();
    let asked = card((&item, 12), "acme/infra#3", &part(), &proposal, &at);
    let Question::Choice {
        question,
        recommended,
        evidence,
        why,
        options,
        ..
    } = &asked
    else {
        panic!("a choice");
    };
    assert_eq!(question, "Split your part of #12 into a sub-issue?");
    assert_eq!(recommended.as_deref(), Some(YES));
    assert_eq!(options, &[YES.to_owned(), NO.to_owned()]);
    assert_eq!(
        evidence,
        "A comment by @bob names you: \"- use a read-only key for the frame - Alex\""
    );
    assert!(why.as_deref().unwrap().contains("acme/infra#3"));
    assert_eq!(proposal_of(&asked), Some(proposal));
    assert!(is_card(
        &QuestionId::new("split-acme-web-12-1").unwrap(),
        &asked
    ));
    assert!(!is_card(
        &QuestionId::new("split-acme-web-12-x").unwrap(),
        &asked
    ));
    assert!(!is_card(&QuestionId::new("acme-web-12-1").unwrap(), &asked));
}

/// The card is the HUD's sample (`fixtures/samples/question-choice-split.json`), so the engine
/// and the HUD share its words.
#[test]
fn the_card_is_the_huds_sample() {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/samples/question-choice-split.json"
    ))
    .unwrap();
    let part = your_part(
        "",
        &[comment(
            "bob",
            "- move the event bus - bob\n- use a read-only key for the audit frame - acme-demo",
        )],
        "acme-demo",
    )
    .unwrap();
    let proposal = Proposal::of_part(15, "acme/demo#31", &part);
    let item = ItemId::new("acme-demo-15").unwrap();
    let at = Timestamp::new("2026-11-01T12:00:00.000Z").unwrap();

    let asked = card((&item, 15), "acme/demo#31", &part, &proposal, &at);

    assert_eq!(serde_json::to_value(&asked).unwrap(), sample);
}

#[test]
fn each_write_is_one_line_and_a_held_one_says_would() {
    let sent = SplitWrites {
        steps: vec![
            SplitStep::Opened(Ok(Opened::Sent {
                id: "I_13".to_owned(),
                number: 13,
            })),
            SplitStep::Linked(Ok(WriteOutcome::Sent)),
            SplitStep::Added(Ok(WriteOutcome::Sent)),
            SplitStep::Iteration(Ok(WriteOutcome::Sent)),
            SplitStep::Status("Todo".to_owned(), Err("no access".to_owned())),
        ],
    };
    assert_eq!(sent.opened(), Some(13));
    assert!(sent.linked());
    assert_eq!(
        sent.lines(12, "Read-only key"),
        [
            "opened #13 for your part, assigned to you: Read-only key",
            "linked #13 as a sub-issue of #12",
            "added #13 to #12's project",
            "gave #13 #12's iteration",
            "could not set #13's Status to Todo: no access",
        ]
    );
    let held = SplitWrites {
        steps: vec![
            SplitStep::Opened(Ok(Opened::Guarded)),
            SplitStep::Linked(Ok(WriteOutcome::Guarded)),
            SplitStep::Added(Ok(WriteOutcome::Guarded)),
            SplitStep::Iteration(Ok(WriteOutcome::Guarded)),
            SplitStep::Status("Todo".to_owned(), Ok(WriteOutcome::Guarded)),
        ],
    };
    assert!(!held.linked());
    assert_eq!(
        held.lines(12, "Read-only key"),
        [
            "would open your part as a sub-issue of #12, assigned to you: Read-only key",
            "would link the sub-issue to #12",
            "would add the sub-issue to the project",
            "would set the sub-issue's iteration",
            "would set the sub-issue's Status to Todo",
        ]
    );
}

#[test]
fn the_todo_status_is_found_in_any_case_and_spacing() {
    let options = ["Backlog", "To do", "Done"].map(str::to_owned);
    assert_eq!(todo_option(&options).map(String::as_str), Some("To do"));
    let none = ["Backlog", "Done"].map(str::to_owned);
    assert_eq!(todo_option(&none), None);
}
