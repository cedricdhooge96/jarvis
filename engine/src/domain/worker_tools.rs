//! What a Worker cannot use, and what it uses in its place (issue #93): the Worker contract a
//! plan must keep.
//!
//! A Worker is a `claude --bg` session with no user at its terminal (`worker::start_argv`). Its
//! start names no tool list (`--tools`), so the session has the agent tool's own tools; the
//! Worker's prompt (`engine/prompts/worker.frame.md`) forbids the ones that need a person in
//! the session or another worktree. [`TOOLS_A_WORKER_LACKS`] is that list, each tool with the
//! Jarvis form that replaces it; a test pins that the Worker's prompt forbids each one. A
//! Worker asks the user with a last line `QUESTION:` and reports with `READY:`, `FIXED:` or
//! `BLOCKED:` (`worker`).
//!
//! The planner's rules state the contract ([`planner_rule`]), and the plan reviewer's rules make
//! a step that breaks it a finding ([`reviewer_rule`]). A plan that still names a tool of
//! the list goes back to its planner one time, before the plan reviewer
//! (`rules::planned`, [`tools_round_text`]); the plan written again is reviewed whatever it
//! names.

use std::fmt::Write as _;

/// A tool a Worker's session may not use, and the Jarvis form a plan writes in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToolAWorkerLacks {
    /// The agent tool's name of the tool.
    pub tool: &'static str,
    /// What the Worker does in its place.
    pub instead: &'static str,
}

/// The tools the Worker's prompt forbids (`engine/prompts/worker.frame.md`: "Never call …").
pub(crate) const TOOLS_A_WORKER_LACKS: [ToolAWorkerLacks; 2] = [
    ToolAWorkerLacks {
        tool: "AskUserQuestion",
        instead: "the Worker stops and ends its reply with a last line `QUESTION: <the question> \
                  | recommended: <the answer it would give>`, which Jarvis shows the user as a \
                  card",
    },
    ToolAWorkerLacks {
        tool: "EnterWorktree",
        instead: "the Worker stays in the worktree its session started in and makes its branch \
                  there",
    },
];

/// The tools of [`TOOLS_A_WORKER_LACKS`] that `text` names, each once, in the list's order. A
/// name counts only as a whole word: `AskUserQuestions` or `myEnterWorktree` is not a match.
#[must_use]
pub(crate) fn named_in(text: &str) -> Vec<&'static ToolAWorkerLacks> {
    TOOLS_A_WORKER_LACKS
        .iter()
        .filter(|lacks| names_word(text, lacks.tool))
        .collect()
}

/// Whether `text` holds `word` with no letter, digit or `_` right before or after it.
fn names_word(text: &str, word: &str) -> bool {
    let part_of_a_word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(part_of_a_word) && !after.is_some_and(part_of_a_word)
    })
}

/// The planner's rule of the Worker contract (issue #93): how a Worker asks and reports, that
/// it has no interactive tools, and the Jarvis form to write when the repository's
/// instructions name one.
#[must_use]
pub(crate) fn planner_rule() -> String {
    let forms = TOOLS_A_WORKER_LACKS
        .iter()
        .map(|lacks| format!("in place of {}, {}", lacks.tool, lacks.instead))
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "- The Worker that follows this plan is a Jarvis Worker: a background session with no \
         user at its terminal. It asks the user only with a last line `QUESTION: <the \
         question> | recommended: <the answer it would give>`, and it reports with a last line \
         `READY: <sha>`, `FIXED: <sha>` after a `fix:` message, or `BLOCKED: <reason>`. It has \
         no interactive tools. When the repository's instructions (such as its CLAUDE.md, its \
         AGENTS.md or its rules files) name an interactive tool or say to ask the user in the \
         session, write the Jarvis form in the plan: {forms}. Never name such a tool in the plan, not even to forbid it."
    )
}

/// The plan reviewer's rule of the Worker contract (issue #93): a step that tells the Worker
/// to use a tool it lacks, or to ask the user in the session, is a finding.
#[must_use]
pub(crate) fn reviewer_rule() -> String {
    let tools = TOOLS_A_WORKER_LACKS
        .iter()
        .map(|lacks| lacks.tool)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "- The Worker that follows the plan has no user at its terminal and no interactive \
         tools ({tools}): it asks only with a last line `QUESTION:`. A step that tells it to use \
         such a tool, or to ask the user in the session, is a finding: `revise`, with the \
         `QUESTION:` line in its place."
    )
}

/// The lead of the text that sends a plan back for a tool a Worker lacks: a pause holds it
/// (`rules::pause`).
pub(crate) const TOOLS_LEAD: &str = "Your plan names a tool that a Jarvis Worker does not have";

/// What the planner is resumed with when its plan names `tools`: the lead, each tool with its
/// Jarvis form, then how to end.
#[must_use]
pub(crate) fn tools_round_text(tools: &[&ToolAWorkerLacks]) -> String {
    let mut text = format!("{TOOLS_LEAD}:\n");
    for lacks in tools {
        let _ = writeln!(text, "- {}: {}.", lacks.tool, lacks.instead);
    }
    text.push_str(
        "Write the Jarvis form in its place, and do not name the tool. Write the plan again, \
         whole, and end with the line PLAN: done, or BLOCKED: <reason>.",
    );
    text
}

/// The history line of the tools round (`<tools>` the names, comma-separated).
#[must_use]
pub(crate) fn tools_sent_back(tools: &[&ToolAWorkerLacks]) -> String {
    let names = tools
        .iter()
        .map(|lacks| lacks.tool)
        .collect::<Vec<_>>()
        .join(", ");
    format!("plan names a tool a Worker does not have ({names}): the planner writes it again")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Worker's frame, as the engine bundles it.
    const WORKER_FRAME: &str = include_str!("../../prompts/worker.frame.md");

    fn names(text: &str) -> Vec<&'static str> {
        named_in(text).iter().map(|lacks| lacks.tool).collect()
    }

    /// Issue #93: a plan that tells the Worker to ask with `AskUserQuestion` names a tool the
    /// Worker lacks.
    #[test]
    fn a_plan_that_says_ask_user_question_names_a_tool_the_worker_lacks() {
        assert_eq!(
            names("3. Ask the user with `AskUserQuestion` which column to sort by."),
            ["AskUserQuestion"]
        );
    }

    /// Each tool once, in the list's order, whatever the plan's order.
    #[test]
    fn each_tool_is_named_once_in_the_lists_order() {
        assert_eq!(
            names("Call EnterWorktree, then AskUserQuestion, then AskUserQuestion again."),
            ["AskUserQuestion", "EnterWorktree"]
        );
    }

    /// Only a whole word is a tool's name.
    #[test]
    fn a_longer_word_is_no_tools_name() {
        assert_eq!(
            names("AskUserQuestions myEnterWorktree Ask the user a question."),
            [] as [&str; 0]
        );
    }

    /// A plan in the Jarvis form names no tool the Worker lacks.
    #[test]
    fn a_question_line_names_no_tool() {
        assert_eq!(
            names("End with `QUESTION: Which column? | recommended: Name`."),
            [] as [&str; 0]
        );
    }

    /// The list is the Worker prompt's: the frame forbids each tool, and says what to do when
    /// the repository's instructions name one.
    #[test]
    fn the_worker_prompt_forbids_every_tool_on_the_list() {
        for lacks in &TOOLS_A_WORKER_LACKS {
            assert!(
                WORKER_FRAME.contains(&format!("Never call {}", lacks.tool)),
                "{}",
                lacks.tool
            );
        }
        assert!(
            WORKER_FRAME.contains("When the repository's instructions"),
            "{WORKER_FRAME}"
        );
    }

    /// The planner's rule states the contract and names each tool with its Jarvis form.
    #[test]
    fn the_planner_rule_states_the_worker_contract() {
        let rule = planner_rule();
        for part in [
            "`QUESTION:",
            "`READY:",
            "`FIXED:",
            "`BLOCKED:",
            "no interactive tools",
            "When the repository's instructions",
        ] {
            assert!(rule.contains(part), "{part}: {rule}");
        }
        for lacks in &TOOLS_A_WORKER_LACKS {
            assert!(rule.contains(lacks.tool), "{}: {rule}", lacks.tool);
            assert!(rule.contains(lacks.instead), "{}: {rule}", lacks.tool);
        }
    }

    /// The reviewer's rule names each tool and makes a step that uses one a finding.
    #[test]
    fn the_reviewer_rule_makes_a_tool_the_worker_lacks_a_finding() {
        let rule = reviewer_rule();
        assert!(rule.contains("is a finding: `revise`"), "{rule}");
        for lacks in &TOOLS_A_WORKER_LACKS {
            assert!(rule.contains(lacks.tool), "{}: {rule}", lacks.tool);
        }
    }

    /// The round names each tool and its Jarvis form, and says how to end.
    #[test]
    fn the_tools_round_names_each_tool_and_its_form() {
        let text = tools_round_text(&named_in("Use AskUserQuestion."));
        assert!(text.starts_with(TOOLS_LEAD), "{text}");
        assert!(text.contains("AskUserQuestion"), "{text}");
        assert!(text.contains("`QUESTION:"), "{text}");
        assert!(
            text.ends_with("PLAN: done, or BLOCKED: <reason>."),
            "{text}"
        );
    }
}
