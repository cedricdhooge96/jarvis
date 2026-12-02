//! Claims about how a system behaves (issue #92): each one a plan's approach depends on is
//! measured, or it carries the mark of an assumption that the Worker measures first.
//!
//! A plan lists such claims (how a framework, a library, a tool, a service or a specification
//! behaves) under its `### Claims` section ([`CLAIMS`]), one bullet each, marked
//! `measured: <claim> (<the command and what it printed>)` or `assumed: <claim> (measure:
//! <the command that measures it>)`. The planner's rules ask for the section
//! ([`planner_rule`]); the plan reviewer's rules make an unmarked claim, and an assumed claim one
//! command can measure, a finding ([`reviewer_rule`]). The Plan card shows the section in its
//! detail (`plan_card::PlanDetail::claims`).
//!
//! The assumed claims that stay are the Worker's first step: the staged plan file starts with
//! [`MEASURE_FIRST`] ([`measure_first_text`], `planner::WorkPlan::staged_text`), which tells it
//! to measure each one before any edit and to stop with a `QUESTION:` when one is false.
//!
//! A recommended answer names the rule it was checked against, when one exists
//! ([`RECOMMENDATION_RULE`]): the rater's rules carry it, and the Worker's prompt says the same
//! for its `QUESTION:` line.

use std::fmt::Write as _;

/// The name of a plan's section of claims: `### Claims` (any heading level).
pub(crate) const CLAIMS: &str = "Claims";

/// How a claim was established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClaimMark {
    /// The planner ran a command or read the code that shows it.
    Measured,
    /// Nobody measured it: the Worker measures it before any edit.
    Assumed,
}

impl ClaimMark {
    /// The mark's word in a plan: `measured` or `assumed`.
    #[must_use]
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Assumed => "assumed",
        }
    }
}

/// One marked claim of a plan's [`CLAIMS`] section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Claim {
    /// Its mark.
    pub mark: ClaimMark,
    /// The claim, as the plan words it after its mark.
    pub text: String,
}

/// The marked claims of `plan`'s [`CLAIMS`] section, in its order. A bullet with no mark is
/// left out: the plan reviewer judges it (`reviewer_rule`). The mark may be bold or in
/// backticks, in any case, and is followed by `:`.
#[must_use]
pub(crate) fn claims_in(plan: &str) -> Vec<Claim> {
    let mut in_claims = false;
    let mut claims = Vec::new();
    for line in plan.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            in_claims = trimmed
                .trim_start_matches('#')
                .trim()
                .eq_ignore_ascii_case(CLAIMS);
            continue;
        }
        if !in_claims {
            continue;
        }
        let Some(bullet) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        else {
            continue;
        };
        if let Some(claim) = marked(bullet) {
            claims.push(claim);
        }
    }
    claims
}

/// The claim of one bullet's text, when it leads with a mark and `:`.
fn marked(bullet: &str) -> Option<Claim> {
    let bare = bullet.trim_start_matches(['*', '`', '_']);
    let (lead, rest) = bare.split_once(':')?;
    let word = lead.trim_end_matches(['*', '`', '_']).trim();
    let mark = [ClaimMark::Measured, ClaimMark::Assumed]
        .into_iter()
        .find(|mark| word.eq_ignore_ascii_case(mark.word()))?;
    let text = rest.trim_start_matches(['*', '`', '_']).trim();
    (!text.is_empty()).then(|| Claim {
        mark,
        text: text.to_owned(),
    })
}

/// The assumed claims of `plan`, in its order.
#[must_use]
pub(crate) fn assumed_in(plan: &str) -> Vec<String> {
    claims_in(plan)
        .into_iter()
        .filter(|claim| claim.mark == ClaimMark::Assumed)
        .map(|claim| claim.text)
        .collect()
}

/// The heading the staged plan file starts with when its plan holds an assumed claim.
pub(crate) const MEASURE_FIRST: &str = "## Measure first";

/// The section the staged plan file starts with (the Worker's first step) for the `assumed`
/// claims of its plan: none when there is none.
#[must_use]
pub(crate) fn measure_first_text(assumed: &[String]) -> Option<String> {
    if assumed.is_empty() {
        return None;
    }
    let mut text = format!(
        "{MEASURE_FIRST}\n\nThe plan depends on these claims, and nobody measured them yet. \
         Before your first edit, measure each one in your worktree, with the command it names \
         or another that shows it. When a claim is false, stop before any edit and end your \
         reply with one line 'QUESTION: <the claim> is false: <what you measured>. <what the \
         plan should do now> | recommended: <the answer you would give>'. When each claim \
         holds, follow the plan.\n\n"
    );
    for claim in assumed {
        let _ = writeln!(text, "- {claim}");
    }
    Some(text)
}

/// The planner's rule of claims (issue #92): the `### Claims` section, its marks, and to
/// measure a claim itself when one command can.
#[must_use]
pub(crate) fn planner_rule() -> String {
    format!(
        "- Mark each claim about how a system behaves (a framework, a library, a tool, a \
         service, a schema or a specification) that the approach depends on, in a section \
         `### {CLAIMS}` under the detail, one bullet each: `- measured: <the claim> (<the \
         command you ran and what it printed, or the file and line that shows it>)` or `- \
         assumed: <the claim> (measure: <the command that measures it>)`. When one command can \
         measure a claim, run it and mark the claim measured: the plan reviewer refuses an \
         assumed claim that one command can measure. An assumed claim that stays is the \
         Worker's first step: it measures the claim before any edit and stops with a question \
         when the claim is false. Write `- None` when the approach depends on no such claim."
    )
}

/// The plan reviewer's rule of claims (issue #92): an unmarked claim, and an assumed claim one
/// command can measure, are findings.
#[must_use]
pub(crate) fn reviewer_rule() -> String {
    format!(
        "- Each claim about how a system behaves (a framework, a library, a tool, a service, a \
         schema or a specification) that the plan's approach depends on is in its `### \
         {CLAIMS}` section, marked `measured` or `assumed`. A claim the approach depends on \
         with no mark, or missing from that section, is a finding: `revise`. An `assumed` claim \
         that one command can measure is a finding too: `revise`, and name the command. A \
         `measured` claim whose evidence does not show it is a finding. Never approve a plan \
         because a claim reads right: what a system does is shown by a command or the code."
    )
}

/// The rule of a recommended answer (issue #92): it names the rule it was checked against.
pub(crate) const RECOMMENDATION_RULE: &str = "- A recommended answer names the rule you checked \
     it against (a schema, a specification, the code's own validation), when one exists, and \
     breaks none of it: an answer that gives an invalid document or call is never recommended.";

#[cfg(test)]
mod tests {
    use super::*;

    /// The Worker's frame, as the engine bundles it.
    const WORKER_FRAME: &str = include_str!("../../prompts/worker.frame.md");

    /// Issue #92's measured case: the plan assumed that the framework stops the start when a
    /// secret is absent.
    const PLAN: &str = "## Outcome\nThe pod exits without its secret.\n\n## Detail\n\n\
        ### Claims\n\
        - assumed: The web framework refuses to start when `API_SECRET` is absent (measure: \
        `API_SECRET= npm start` and read the exit code)\n\
        - measured: The config module reads `API_SECRET` at import (`src/config.ts:12`)\n\
        - a line with no mark\n\n\
        ### Steps\n1. assumed: not a claim, another section\n";

    /// A plan with an assumed claim gives that claim, and only the assumed ones.
    #[test]
    fn a_plan_with_an_assumed_claim_gives_it() {
        assert_eq!(
            assumed_in(PLAN),
            [
                "The web framework refuses to start when `API_SECRET` is absent (measure: \
              `API_SECRET= npm start` and read the exit code)"
            ]
        );
    }

    /// Each marked claim of the section, with its mark; an unmarked bullet and a line of
    /// another section are no claim.
    #[test]
    fn the_claims_section_gives_each_marked_claim() {
        let marks: Vec<ClaimMark> = claims_in(PLAN).iter().map(|claim| claim.mark).collect();
        assert_eq!(marks, [ClaimMark::Assumed, ClaimMark::Measured]);
    }

    /// A bold or code mark in any case reads as the mark.
    #[test]
    fn a_bold_mark_reads_as_the_mark() {
        let plan = "### claims\n* **Assumed**: A is B\n- `measured`: C is D\n";
        assert_eq!(
            claims_in(plan),
            [
                Claim {
                    mark: ClaimMark::Assumed,
                    text: "A is B".to_owned()
                },
                Claim {
                    mark: ClaimMark::Measured,
                    text: "C is D".to_owned()
                },
            ]
        );
    }

    /// A plan with no claims section, or with `- None`, has no assumed claim.
    #[test]
    fn a_plan_with_no_claim_has_nothing_to_measure_first() {
        assert_eq!(assumed_in("## Outcome\nA filter.\n"), [] as [String; 0]);
        assert_eq!(assumed_in("### Claims\n- None\n"), [] as [String; 0]);
        assert_eq!(measure_first_text(&[]), None);
    }

    /// The Worker's first step names each assumed claim and stops with a question when one is
    /// false.
    #[test]
    fn the_measure_first_section_names_each_claim_and_the_question() {
        let text = measure_first_text(&assumed_in(PLAN)).unwrap();
        assert!(text.starts_with(MEASURE_FIRST), "{text}");
        assert!(
            text.contains("Before your first edit, measure each one"),
            "{text}"
        );
        assert!(text.contains("'QUESTION: <the claim> is false"), "{text}");
        assert!(
            text.contains("- The web framework refuses to start when `API_SECRET` is absent"),
            "{text}"
        );
    }

    /// The planner's rule asks for the section and both marks.
    #[test]
    fn the_planner_rule_asks_for_marked_claims() {
        let rule = planner_rule();
        for part in ["`### Claims`", "`- measured:", "assumed:", "`- None`"] {
            assert!(rule.contains(part), "{part}: {rule}");
        }
    }

    /// The reviewer's rule refuses an assumed claim one command can measure.
    #[test]
    fn the_reviewer_rule_refuses_an_assumed_claim_one_command_measures() {
        let rule = reviewer_rule();
        assert!(
            rule.contains(
                "An `assumed` claim that one command can measure is a finding too: `revise`"
            ),
            "{rule}"
        );
    }

    /// The Worker's prompt checks a recommendation against the rule that decides it.
    #[test]
    fn the_worker_prompt_names_the_rule_of_a_recommendation() {
        assert!(
            WORKER_FRAME.contains("name that rule in the recommendation"),
            "{WORKER_FRAME}"
        );
    }
}
