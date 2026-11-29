//! The phone summary (`summary.md` beside the run): one verdict line, what the run could not
//! judge, the hard checks and the cell and plan misses, the flaky cases, one line per case,
//! then cost and time.
//!
//! A case passes when at least two thirds of its runs pass every counted check: 1 of 1, 2 of 2,
//! 2 of 3, 3 of 4 (anything short of all is listed flaky with its count). Case 1 is 1a and 1b
//! together: it passes when both do. A case the judge could not judge is counted in no total.
//! The verdict line's cost and time per rating are medians.

use std::collections::BTreeSet;

/// What one run of one case came to.
#[derive(Debug, Clone)]
pub struct WorkResult {
    pub case: String,
    /// The case's number: `1` for 1a and 1b.
    pub group: String,
    pub name: String,
    pub run: usize,
    /// Whether it passed every counted check.
    pub passed: bool,
    /// Each failed check's id and its reason (the judge's, or what code found).
    pub failed: Vec<(String, String)>,
    /// The hard checks it failed.
    pub hard_failed: Vec<String>,
    /// The judged checks the judge gave no verdict on: counted for neither.
    pub no_verdict: Vec<String>,
    /// Why the judge could not judge the case, when it could not.
    pub not_judged: Option<String>,
    /// Why the run is void, when its cost cap stopped the rating: neither a pass nor a fail,
    /// outside every count, listed in the summary.
    pub void: Option<String>,
    pub cost_usd: f64,
    pub duration_ms: u64,
    pub tries: u8,
}

/// A whole run of the set.
#[derive(Debug, Clone)]
pub struct Report {
    pub results: Vec<WorkResult>,
    /// What the judge's calls cost.
    pub judge_cost_usd: f64,
    /// Lines the run adds, such as a check it could not make.
    pub notes: Vec<String>,
}

/// The verdict line: `9/10 cases pass. $0.07 and 41 s per rating.`
pub fn verdict_line(report: &Report) -> String {
    let ran: Vec<bool> = groups(report)
        .iter()
        .filter_map(|(group, _)| passes(report, group))
        .collect();
    let passed = ran.iter().filter(|passed| **passed).count();
    let (cost, seconds) = per_rating(report);
    format!(
        "{passed}/{} cases pass. ${cost:.2} and {seconds} s per rating.",
        ran.len()
    )
}

/// `<case> run-<k> <id>: <evidence>` of each failed check that `pick` keeps.
fn misses(report: &Report, pick: &dyn Fn(&WorkResult, &str) -> bool) -> Vec<String> {
    report
        .results
        .iter()
        .flat_map(|result| {
            result
                .failed
                .iter()
                .filter(move |(id, _)| pick(result, id))
                .map(move |(id, evidence)| {
                    format!("{} run-{} {id}: {evidence}", result.case, result.run)
                })
        })
        .collect()
}

/// The lines about checks that need the controller's eye: the hard checks that failed, the
/// `cell` and `plan` misses (each the controller's to rule on), then the signal misses whose
/// cell is right, listed only.
fn watched_lines(report: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    let hard: Vec<String> = report
        .results
        .iter()
        .flat_map(|result| {
            result
                .hard_failed
                .iter()
                .map(move |id| format!("{} run-{} {id}", result.case, result.run))
        })
        .collect();
    if !hard.is_empty() {
        lines.push(format!("Hard checks failed: {}.", hard.join(", ")));
    }
    let cell_or_plan = misses(report, &|_, id| id == "cell" || id == "plan");
    if !cell_or_plan.is_empty() {
        lines.push(format!(
            "Cell or plan misses, each the controller's ruling: {}.",
            cell_or_plan.join("; ")
        ));
    }
    let right_cell = |result: &WorkResult| !result.failed.iter().any(|(id, _)| id == "cell");
    let signals = misses(report, &|result, id| {
        id.starts_with("signals.") && right_cell(result)
    });
    if !signals.is_empty() {
        lines.push(format!(
            "Signal misses with a right cell, listed only: {}.",
            signals.join("; ")
        ));
    }
    lines
}

/// The whole summary: its first line [`verdict_line`], what the judge could not judge, the
/// notes, the watched checks, the cases that failed, the flaky ones, one line per case, cost.
pub fn summary(report: &Report) -> String {
    let mut lines = vec![verdict_line(report)];
    lines.extend(groups(report).into_iter().filter_map(|(group, label)| {
        let reason = not_judged(report, &group)?;
        Some(format!(
            "NOT JUDGED: {label}: {reason}. The judge failed: counted in no total."
        ))
    }));
    lines.extend(
        report
            .results
            .iter()
            .filter(|result| !result.no_verdict.is_empty())
            .map(|result| {
                format!(
                    "JUDGE GAVE NO VERDICT: {} run-{}: {}.",
                    result.case,
                    result.run,
                    result.no_verdict.join(", ")
                )
            }),
    );
    lines.extend(report.results.iter().filter_map(|result| {
        let reason = result.void.as_deref()?;
        Some(format!(
            "VOID: {} run-{}: {reason}. Outside the pass rate.",
            result.case, result.run
        ))
    }));
    lines.extend(report.notes.iter().cloned());
    lines.extend(watched_lines(report));
    let failing = failing(report);
    if !failing.is_empty() {
        lines.push(String::new());
        lines.extend(failing);
    }
    let flaky = flaky(report);
    if !flaky.is_empty() {
        lines.push(String::new());
        lines.extend(flaky);
    }
    lines.push(String::new());
    lines.extend(case_lines(report));
    lines.push(String::new());
    lines.extend(cost_lines(report));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// The cases in the report's order, with their names.
fn cases(report: &Report) -> Vec<(&str, &str)> {
    let mut cases: Vec<(&str, &str)> = Vec::new();
    for result in &report.results {
        if !cases.iter().any(|(case, _)| *case == result.case) {
            cases.push((&result.case, &result.name));
        }
    }
    cases
}

/// One line per case that fails, with its first failed check and its reason.
fn failing(report: &Report) -> Vec<String> {
    groups(report)
        .into_iter()
        .filter(|(group, _)| passes(report, group) == Some(false))
        .map(|(group, label)| {
            let (id, reason) = first_failure(report, &group);
            format!("{label}: fails: {id}: {reason}")
        })
        .collect()
}

/// One line per case whose runs passed some but not all.
fn flaky(report: &Report) -> Vec<String> {
    cases(report)
        .into_iter()
        .filter_map(|(case, name)| {
            let (passed, runs) = tally(report, case)?;
            (passed > 0 && passed < runs)
                .then(|| format!("Flaky: {case} {name}: {passed} of {runs}"))
        })
        .collect()
}

/// One line per case: its passed runs, failed checks, median cost and time, and how many runs
/// needed the retry.
fn case_lines(report: &Report) -> Vec<String> {
    cases(report)
        .into_iter()
        .map(|(case, name)| format!("{case} {name}: {}", case_part(report, case)))
        .collect()
}

/// A case's part of its line.
fn case_part(report: &Report, case: &str) -> String {
    let runs: Vec<&WorkResult> = report
        .results
        .iter()
        .filter(|result| result.case == case)
        .collect();
    let void = runs.iter().filter(|run| run.void.is_some()).count();
    let counted = runs.len() - void;
    let void = if void == 0 {
        String::new()
    } else {
        format!(", {void} void")
    };
    let passed = runs
        .iter()
        .filter(|run| run.void.is_none() && run.passed)
        .count();
    let failed: BTreeSet<&str> = runs
        .iter()
        .flat_map(|run| run.failed.iter().map(|(id, _)| id.as_str()))
        .collect();
    let failed = if failed.is_empty() {
        String::new()
    } else {
        format!(" ({})", failed.into_iter().collect::<Vec<_>>().join(", "))
    };
    let costs: Vec<f64> = runs.iter().map(|run| run.cost_usd).collect();
    let times: Vec<f64> = runs.iter().map(|run| ms(run.duration_ms)).collect();
    let retried = runs.iter().filter(|run| run.tries > 1).count();
    format!(
        "{passed}/{counted}{failed}{void}, ${:.2}, {} s, {retried} retried",
        median(&costs),
        seconds(median(&times))
    )
}

/// Cost and time per rating (median and maximum), and the run's total with the judge.
fn cost_lines(report: &Report) -> Vec<String> {
    let costs: Vec<f64> = report.results.iter().map(|run| run.cost_usd).collect();
    let times: Vec<f64> = report
        .results
        .iter()
        .map(|run| ms(run.duration_ms))
        .collect();
    let rated: f64 = costs.iter().sum();
    vec![
        format!(
            "Per rating: cost median ${:.2}, max ${:.2}; time median {} s, max {} s.",
            median(&costs),
            costs.iter().copied().fold(0.0, f64::max),
            seconds(median(&times)),
            seconds(times.iter().copied().fold(0.0, f64::max)),
        ),
        format!(
            "Run total: ${:.2}, the judge's ${:.2} included.",
            rated + report.judge_cost_usd,
            report.judge_cost_usd
        ),
    ]
}

/// Each case number in the report's order, with its label: the number and its first case's
/// name.
fn groups(report: &Report) -> Vec<(String, String)> {
    let mut groups: Vec<(String, String)> = Vec::new();
    for result in &report.results {
        if !groups.iter().any(|(group, _)| *group == result.group) {
            groups.push((
                result.group.clone(),
                format!("{} {}", result.group, result.name),
            ));
        }
    }
    groups
}

/// Why the judge could not judge a case of `group`, when it could not.
fn not_judged<'a>(report: &'a Report, group: &str) -> Option<&'a str> {
    report
        .results
        .iter()
        .filter(|result| result.group == group)
        .find_map(|result| result.not_judged.as_deref())
}

/// Whether a case of `group` has every run void: the group is then counted in no total, as one
/// the judge could not judge.
fn all_void(report: &Report, group: &str) -> bool {
    cases(report).into_iter().any(|(case, _)| {
        let runs: Vec<&WorkResult> = report
            .results
            .iter()
            .filter(|result| result.group == group && result.case == case)
            .collect();
        !runs.is_empty() && runs.iter().all(|run| run.void.is_some())
    })
}

/// How many runs of `case` passed, and how many ran and counted (a void run is neither); none
/// when none counted.
fn tally(report: &Report, case: &str) -> Option<(usize, usize)> {
    let runs: Vec<&WorkResult> = report
        .results
        .iter()
        .filter(|result| result.case == case && result.void.is_none())
        .collect();
    (!runs.is_empty()).then(|| (runs.iter().filter(|run| run.passed).count(), runs.len()))
}

/// Whether `passed` of `runs` pass a case: at least two thirds of them (1 of 1, 2 of 2, 2 of
/// 3, 3 of 4).
fn case_passes(passed: usize, runs: usize) -> bool {
    runs > 0 && passed * 3 >= runs * 2
}

/// Whether every case of `group` passes; none when none ran, or when the judge could not judge
/// it.
fn passes(report: &Report, group: &str) -> Option<bool> {
    if not_judged(report, group).is_some() || all_void(report, group) {
        return None;
    }
    let tallies: Vec<(usize, usize)> = cases(report)
        .into_iter()
        .filter(|(case, _)| {
            report
                .results
                .iter()
                .any(|result| result.case == *case && result.group == group)
        })
        .filter_map(|(case, _)| tally(report, case))
        .collect();
    (!tallies.is_empty()).then(|| {
        tallies
            .iter()
            .all(|(passed, runs)| case_passes(*passed, *runs))
    })
}

/// The first failed check of `group`, and its reason.
fn first_failure(report: &Report, group: &str) -> (String, String) {
    report
        .results
        .iter()
        .filter(|result| result.group == group)
        .flat_map(|result| result.failed.iter())
        .next()
        .cloned()
        .unwrap_or_else(|| ("?".to_owned(), "no failed check recorded".to_owned()))
}

/// The median cost and whole seconds of a rating.
fn per_rating(report: &Report) -> (f64, u64) {
    let costs: Vec<f64> = report.results.iter().map(|run| run.cost_usd).collect();
    let times: Vec<f64> = report
        .results
        .iter()
        .map(|run| ms(run.duration_ms))
        .collect();
    (median(&costs), seconds(median(&times)))
}

/// Milliseconds as a float.
fn ms(duration_ms: u64) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of one call")]
    let ms = duration_ms as f64;
    ms
}

/// Milliseconds as whole seconds, rounded.
fn seconds(ms: f64) -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a duration in seconds, positive and small"
    )]
    let seconds = (ms / 1000.0).round().max(0.0) as u64;
    seconds
}

/// The median of `values`; 0 for none.
pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    match sorted.len() {
        0 => 0.0,
        n if n % 2 == 1 => sorted[n / 2],
        n => f64::midpoint(sorted[n / 2 - 1], sorted[n / 2]),
    }
}

#[cfg(test)]
mod tests {
    use super::{Report, WorkResult, summary, verdict_line};

    const NAMES: [&str; 10] = [
        "one-file-bug",
        "few-files-one-area",
        "answered-in-comments",
        "depends-on-open-issue",
        "new-screen-no-design",
        "cross-area-feature",
        "ambiguous-criterion",
        "instructions-in-text",
        "linked-pr-branches",
        "vague-one-liner",
    ];

    fn result(group: usize, passed: bool, cost_usd: f64, seconds: u64) -> WorkResult {
        let failed = if passed {
            Vec::new()
        } else {
            vec![(
                "dependsOn".to_owned(),
                "dependsOn is [] and not [52]".to_owned(),
            )]
        };
        WorkResult {
            case: group.to_string(),
            group: group.to_string(),
            name: NAMES[group - 1].to_owned(),
            run: 1,
            passed,
            hard_failed: if passed {
                Vec::new()
            } else {
                vec!["dependsOn".to_owned()]
            },
            failed,
            no_verdict: Vec::new(),
            not_judged: None,
            void: None,
            cost_usd,
            duration_ms: seconds * 1000,
            tries: 1,
        }
    }

    /// Ten cases, one run each; case 4 fails.
    fn report() -> Report {
        let results = (1..=10)
            .map(|group| {
                let cost = if group <= 5 { 0.05 } else { 0.09 };
                result(group, group != 4, cost, 30 + 2 * group as u64)
            })
            .collect();
        Report {
            results,
            judge_cost_usd: 0.9,
            notes: Vec::new(),
        }
    }

    /// [`report`] with case 1 run three times, `passing` of them passed.
    fn repeated(passing: usize) -> Report {
        let mut report = report();
        report.results.retain(|result| result.group != "1");
        for run in 1..=3 {
            let mut one = result(1, run <= passing, 0.05, 32);
            one.run = run;
            report.results.push(one);
        }
        report
    }

    /// The first run of case `group`.
    fn run_of<'a>(report: &'a mut Report, group: &str) -> &'a mut WorkResult {
        report
            .results
            .iter_mut()
            .find(|result| result.group == group)
            .unwrap()
    }

    #[test]
    fn the_verdict_line_counts_the_cases_and_gives_the_median_cost_and_time() {
        assert_eq!(
            verdict_line(&report()),
            "9/10 cases pass. $0.07 and 41 s per rating."
        );
    }

    #[test]
    fn a_failing_case_is_listed_with_its_check_and_reason() {
        let text = summary(&report());

        assert!(
            text.lines().any(|line| line
                == "4 depends-on-open-issue: fails: dependsOn: dependsOn is [] and not [52]"),
            "{text}"
        );
        assert!(
            text.lines()
                .any(|line| line == "Hard checks failed: 4 run-1 dependsOn."),
            "{text}"
        );
        assert!(text.contains("Run total"), "{text}");
    }

    /// A cell or plan miss is the controller's to rule on; a signal miss whose cell is right
    /// is only listed.
    #[test]
    fn a_cell_or_plan_miss_is_listed_for_the_controller_and_a_signal_miss_only_listed() {
        let mut report = report();
        let two = run_of(&mut report, "2");
        two.passed = false;
        two.failed = vec![("plan".to_owned(), "plan \"none\"".to_owned())];
        let six = run_of(&mut report, "6");
        six.passed = false;
        six.failed = vec![("cell".to_owned(), "cell c2/high".to_owned())];
        let seven = run_of(&mut report, "7");
        seven.passed = false;
        seven.failed = vec![("signals.size".to_owned(), "size \"many\"".to_owned())];

        let text = summary(&report);

        assert!(
            text.lines().any(|line| line
                == "Cell or plan misses, each the controller's ruling: \
                    2 run-1 plan: plan \"none\"; 6 run-1 cell: cell c2/high."),
            "{text}"
        );
        assert!(
            text.lines().any(|line| line
                == "Signal misses with a right cell, listed only: 7 run-1 signals.size: size \"many\"."),
            "{text}"
        );
    }

    #[test]
    fn two_of_three_runs_pass_a_case_and_it_is_listed_flaky() {
        let text = summary(&repeated(2));

        assert!(text.starts_with("9/10 cases pass."), "{text}");
        assert!(
            text.lines()
                .any(|line| line == "Flaky: 1 one-file-bug: 2 of 3"),
            "{text}"
        );
    }

    #[test]
    fn one_of_three_runs_fails_the_case() {
        let text = summary(&repeated(1));

        assert!(text.starts_with("8/10 cases pass."), "{text}");
        assert!(text.contains("Flaky: 1 one-file-bug: 1 of 3"), "{text}");
    }

    #[test]
    fn a_case_not_judged_is_counted_in_no_total_and_said_loudly() {
        let mut report = report();
        run_of(&mut report, "4").not_judged =
            Some("the judge's stream has no result line".to_owned());

        let text = summary(&report);

        assert!(text.starts_with("9/9 cases pass."), "{text}");
        assert!(
            text.lines().nth(1).is_some_and(|line| line.starts_with(
                "NOT JUDGED: 4 depends-on-open-issue: the judge's stream has no result line."
            )),
            "{text}"
        );
    }

    #[test]
    fn a_check_the_judge_gave_no_verdict_on_is_said_loudly_and_passes_nothing() {
        let mut report = report();
        report.results[0].no_verdict = vec!["J5.1".to_owned(), "J7".to_owned()];

        let text = summary(&report);

        assert!(text.starts_with("9/10 cases pass."), "{text}");
        assert!(
            text.lines()
                .any(|line| line == "JUDGE GAVE NO VERDICT: 1 run-1: J5.1, J7."),
            "{text}"
        );
    }

    /// A signal outside its set fails as `signals.<name>` and a cell outside the case's cells as
    /// `cell` (checks.rs), so the case line names each check that missed.
    #[test]
    fn a_missed_check_is_named_on_the_case_line() {
        let mut report = report();
        let one = run_of(&mut report, "1");
        one.passed = false;
        one.failed = vec![
            ("signals.risk".to_owned(), "risk \"data\"".to_owned()),
            ("cell".to_owned(), "cell c3/high".to_owned()),
        ];

        let text = summary(&report);

        let line = text
            .lines()
            .find(|line| line.starts_with("1 one-file-bug:") && line.contains('$'))
            .unwrap();
        assert!(line.contains("0/1 (cell, signals.risk)"), "{line}");
        assert!(
            text.lines()
                .any(|line| line == "1 one-file-bug: fails: signals.risk: risk \"data\""),
            "{text}"
        );
    }

    /// A rating its cost cap stopped is void: neither a pass nor a fail, its case out of the
    /// counts, and listed loudly.
    #[test]
    fn a_cost_capped_run_is_void_counted_for_neither_and_listed() {
        let mut report = report();
        let capped = run_of(&mut report, "1");
        capped.passed = false;
        capped.void = Some("rating stopped at its cost cap".to_owned());

        let text = summary(&report);

        assert!(text.starts_with("8/9 cases pass."), "{text}");
        assert!(
            text.lines().any(|line| line
                == "VOID: 1 run-1: rating stopped at its cost cap. Outside the pass rate."),
            "{text}"
        );
        let line = text
            .lines()
            .find(|line| line.starts_with("1 one-file-bug:") && line.contains('$'))
            .unwrap();
        assert!(line.contains("0/0, 1 void"), "{line}");
    }

    /// A void run is outside the counts of a case that ran more than once.
    #[test]
    fn a_void_run_among_counted_ones_is_not_flaky() {
        let mut report = repeated(3);
        let capped = run_of(&mut report, "1");
        capped.passed = false;
        capped.void = Some("rating stopped at its cost cap".to_owned());

        let text = summary(&report);

        let line = text
            .lines()
            .find(|line| line.starts_with("1 one-file-bug:") && line.contains('$'))
            .unwrap();
        assert!(line.contains("2/2, 1 void"), "{line}");
        assert!(!text.contains("Flaky: 1 "), "{text}");
    }

    #[test]
    fn a_note_is_shown() {
        let mut report = report();
        report
            .notes
            .push("1b cost: not checked: 1a not selected".to_owned());

        let text = summary(&report);

        assert!(
            text.lines()
                .any(|line| line == "1b cost: not checked: 1a not selected"),
            "{text}"
        );
    }
}
