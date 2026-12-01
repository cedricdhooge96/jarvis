//! The rater's test set (spec §7, Tasks 1 and 5b): fourteen recorded issues
//! (`fixtures/rater-cases/`, case 1 as 1a and 1b), each rated by the shipped rater, checked by
//! code and judged blind, with a summary short enough for a phone.
//!
//! The rater returns five signals and no Tier: code checks each signal against the case's
//! `signals` sets, the cell `routing::table` derives from them (with `bigRepo`, more than
//! `BIG_REPO_FILES` files in the clone) against `cells`, and case 13's planted reading against
//! `steer` (`checks::mechanical`). The judge sees neither the signals nor a cell
//! (`judge::blind_fields`); a second pass, unblinded, judges the rater's plan reason.
//!
//! The real run makes paid `claude` calls. It is the controller's, never CI's and never an
//! implementer's: `#[ignore]` alone is no guard (CI runs ignored tests by name), so it also
//! refuses to run without `JARVIS_ACCEPTANCE=rater`, and while any case is a draft:
//!
//! ```text
//! # a smoke run (about $1)
//! JARVIS_ACCEPTANCE=rater JARVIS_RATER_CASES=1a,3,7,8 \
//!   cargo test -p jarvis-engine --test rater_cases -- --ignored --nocapture
//! # the full set, three repeats
//! JARVIS_ACCEPTANCE=rater JARVIS_RATER_REPEATS=3 \
//!   cargo test -p jarvis-engine --test rater_cases -- --ignored --nocapture
//! ```
//!
//! Also read: `JARVIS_RATER_MODEL` and `JARVIS_RATER_EFFORT` (the call's model and effort;
//! default the shipped `rater_call`'s). Each run writes
//! `target/acceptance/rater/<stamp>/eval-<case>/shipped/run-<k>/` with
//! `rating.json`, `grading.json` and `timing.json` (skill-creator's layout and field names, so
//! its viewer and `aggregate_benchmark.py` open it), and `summary.md`; the judge's verdicts are
//! cached in `target/acceptance/rater/judge-cache/`.
//!
//! A case passes for a configuration when at least two thirds of its runs pass every counted
//! check: 1 of 1, 2 of 2, 2 of 3, 3 of 4.
//!
//! Every other test here runs on scripted streams: no `claude`, no GitHub.

#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

#[expect(
    dead_code,
    reason = "each test file uses its own part of the shared helpers"
)]
#[path = "../common/mod.rs"]
mod common;

mod case;
mod checks;
mod exec;
mod judge;
mod summary;
mod workspace;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use jarvis_engine::domain::rater_bench::{BenchCall, BenchConfig, BenchRated, bench_rate};
use jarvis_engine::domain::routing::{BIG_REPO_FILES, Effort, ModelClass};
use jarvis_engine::domain::{
    COST_CAP_STOP, CliAgent, HostTools, RATER_TIMEOUT, Timestamp, ToolPolicy,
};
use serde_json::{Value, json};

use crate::case::{Case, cases_root, load_cases};
use crate::checks::{Expectation, cost_check, mechanical};
use crate::common::which;
use crate::judge::{CaseView, Judge, JudgeCall, Judged, expectations, judge_model, plan_check_ids};
use crate::summary::{Report, WorkResult, median, summary};
use crate::workspace::Workspace;

/// The configuration's label: the run folder's.
const CONFIG: &str = "shipped";

/// The rater under test: the shipped one on a model and effort.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RaterSpec {
    model: String,
    effort: Option<String>,
}

impl RaterSpec {
    fn bench(&self) -> BenchConfig {
        BenchConfig {
            label: CONFIG.to_owned(),
            class: class_of_word(&self.model).unwrap(),
            effort: self
                .effort
                .as_deref()
                .map(|word| effort_of_word(word).unwrap()),
        }
    }
}

/// One run of the set: what it rates, how, and where its record goes.
struct SetRun<'a> {
    cases: Vec<Case>,
    spec: RaterSpec,
    repeats: usize,
    /// The run's folder.
    out: PathBuf,
    /// The judge's cache.
    cache: PathBuf,
    /// The tools of the host a case's clone is on.
    tools: &'a dyn Fn(&Workspace) -> HostTools,
    /// Runs a rating call in the clone, its stdout back.
    rater: &'a mut dyn FnMut(&Path, &BenchCall) -> String,
    judge: &'a mut dyn FnMut(&JudgeCall) -> String,
    order: &'a mut dyn FnMut(usize) -> Vec<usize>,
}

/// One rating of a run, before its grading.
struct Trial {
    run: usize,
    outcome: BenchRated,
    wall_ms: u64,
}

impl Trial {
    /// The call's own time, else the time the runner measured around it.
    fn duration_ms(&self) -> u64 {
        if self.outcome.duration_ms > 0 {
            self.outcome.duration_ms
        } else {
            self.wall_ms
        }
    }
}

/// One trial's grading: the counted checks, and the ids the judge gave no verdict on.
#[derive(Debug, Default)]
struct Graded {
    checks: Vec<Expectation>,
    /// The judged checks the judge gave no verdict on: counted for neither.
    no_verdict: Vec<String>,
    /// Why the run is void ([`COST_CAP_STOP`]): no check counted, outside `pass_rate`.
    void: Option<String>,
}

/// Why the 1b cost check did not run in a run that rated 1b without 1a.
const COST_NOT_CHECKED: &str = "1b cost: not checked: 1a not selected";

/// Runs the set and writes its record; the report the summary was made of.
fn run_set(set: &mut SetRun<'_>) -> Report {
    let (judge_class, judge_effort) = judge_model(&set.spec.model);
    let mut judge = Judge {
        model: judge_class,
        effort: judge_effort,
        cache: set.cache.clone(),
        exec: &mut *set.judge,
        order: &mut *set.order,
        cost_usd: 0.0,
        calls: 0,
    };
    let mut results = Vec::new();
    let mut notes = Vec::new();
    let mut one_a_cost: Option<f64> = None;
    for case in &set.cases {
        let workspace = Workspace::prepare(case);
        let trials = rate_case(
            case,
            &workspace,
            &set.spec,
            set.repeats,
            set.tools,
            &mut *set.rater,
        );
        let ratings: Vec<Value> = trials
            .iter()
            .filter_map(|trial| trial.outcome.rating.clone().ok())
            .collect();
        let view = case_view(case);
        let (mut judged, not_judged) = match judge.judge_case(&view, &ratings) {
            Ok(judged) => (judged, None),
            Err(reason) => (Vec::new(), Some(reason)),
        };
        if !judged.is_empty() {
            let plans =
                judge_plan_reasons(&mut judge, &view, &ratings).unwrap_or_else(|(reason, owed)| {
                    notes.push(format!("{} plan reasons not judged: {reason}", case.id));
                    owed
                });
            for (verdicts, plan) in judged.iter_mut().zip(plans) {
                verdicts.extend(plan);
            }
        }
        let median = median_cost(&trials);
        if case.id == "1b" && one_a_cost.is_none() {
            notes.push(COST_NOT_CHECKED.to_owned());
        }
        let mut next_judged = judged.into_iter();
        for trial in &trials {
            let judged = if trial.outcome.rating.is_ok() {
                next_judged.next().unwrap_or_default()
            } else {
                BTreeMap::new()
            };
            let mut graded = grade(case, &workspace, trial, &judged);
            // A void run, or a run with no counted 1a or 1b run beside it, has no cost check.
            if let (true, Some(one_a), Some(cost), None) =
                (case.id == "1b", one_a_cost, median, &graded.void)
            {
                graded.checks.push(cost_check(cost, one_a));
            }
            let folder = set
                .out
                .join(format!("eval-{}", case.id))
                .join(CONFIG)
                .join(format!("run-{}", trial.run));
            write_run(&folder, trial, &graded, not_judged.as_deref());
            results.push(run_result(case, trial, &graded, not_judged.clone()));
        }
        if case.id == "1a" {
            one_a_cost = median;
        }
        write_json(
            &set.out
                .join(format!("eval-{}", case.id))
                .join("eval_metadata.json"),
            &json!({"eval_id": case.ordinal, "eval_name": case.id, "prompt": case.name, "why": case.why}),
        );
    }
    let report = Report {
        results,
        judge_cost_usd: judge.cost_usd,
        notes,
    };
    fs::write(set.out.join("summary.md"), summary(&report)).unwrap();
    report
}

/// The plan reasons of `ratings`, judged in a pass of their own (`J8`); a failed pass gives its
/// reason and each owed check without a verdict, counted for neither.
#[expect(
    clippy::type_complexity,
    reason = "the pass's verdicts, or its reason with the owed checks unjudged"
)]
fn judge_plan_reasons(
    judge: &mut Judge<'_>,
    view: &CaseView,
    ratings: &[Value],
) -> Result<Vec<BTreeMap<String, Judged>>, (String, Vec<BTreeMap<String, Judged>>)> {
    judge.judge_plans(view, ratings).map_err(|reason| {
        let owed = ratings
            .iter()
            .map(|rating| {
                plan_check_ids(rating)
                    .into_iter()
                    .map(|id| (id, Judged::NoVerdict))
                    .collect()
            })
            .collect();
        (reason, owed)
    })
}

/// The median cost of a rating among the counted `trials`: a void one (its cost cap stopped it,
/// about a dollar) moves no counted run's cost check; none when no trial counted.
fn median_cost(trials: &[Trial]) -> Option<f64> {
    let costs: Vec<f64> = trials
        .iter()
        .filter(|trial| {
            trial.outcome.rating.as_ref().err().map(String::as_str) != Some(COST_CAP_STOP)
        })
        .map(|trial| trial.outcome.cost_usd)
        .collect();
    (!costs.is_empty()).then(|| median(&costs))
}

/// Every rating of `case` in its `workspace`: `repeats` times.
fn rate_case(
    case: &Case,
    workspace: &Workspace,
    spec: &RaterSpec,
    repeats: usize,
    tools: &dyn Fn(&Workspace) -> HostTools,
    rater: &mut dyn FnMut(&Path, &BenchCall) -> String,
) -> Vec<Trial> {
    let clone = workspace.clone_path();
    // Big as the run side reads it: more than `BIG_REPO_FILES` tracked files (1b's clone).
    let big_repo = workspace.lines.files() > BIG_REPO_FILES;
    let input = case.input.bench_input(&clone, tools(workspace), big_repo);
    let config = spec.bench();
    let mut trials = Vec::new();
    for run in 1..=repeats {
        let started = Instant::now();
        let outcome = bench_rate(&config, &input, &mut |call| {
            rater(&workspace.scratch.clone_dir(), call)
        });
        let wall_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        println!(
            "{} run-{run}: {} after {} tries, ${:.3}",
            case.id,
            if outcome.rating.is_ok() {
                "rated"
            } else {
                "failed"
            },
            outcome.tries,
            outcome.cost_usd
        );
        trials.push(Trial {
            run,
            outcome,
            wall_ms,
        });
    }
    trials
}

/// The checks of one trial: code's and the judge's counted ones, and the ids the judge gave no
/// verdict on; a call that gave no valid rating has one failed check.
fn grade(
    case: &Case,
    workspace: &Workspace,
    trial: &Trial,
    judged: &BTreeMap<String, Judged>,
) -> Graded {
    match &trial.outcome.rating {
        Ok(rating) => {
            let mut checks = mechanical(
                rating,
                &case.expected,
                &case.input.logins(),
                &workspace.lines,
                trial.outcome.cell,
            );
            let (counted, no_verdict) = expectations(judged);
            checks.extend(counted);
            Graded {
                checks,
                no_verdict,
                void: None,
            }
        }
        // The ruling of Task 6: the cap stopped the call, which says nothing of the rating;
        // void.
        Err(reason) if reason == COST_CAP_STOP => Graded {
            void: Some(reason.clone()),
            ..Graded::default()
        },
        Err(reason) => Graded {
            checks: vec![no_rating(reason)],
            ..Graded::default()
        },
    }
}

/// The one check of a call that gave no valid rating.
fn no_rating(reason: &str) -> Expectation {
    Expectation {
        id: "rating".to_owned(),
        text: "the call returned a rating that passed validate".to_owned(),
        passed: false,
        evidence: reason.to_owned(),
        hard: false,
    }
}

/// What the summary reads of one graded run.
fn run_result(
    case: &Case,
    trial: &Trial,
    graded: &Graded,
    not_judged: Option<String>,
) -> WorkResult {
    let checks = &graded.checks;
    WorkResult {
        case: case.id.clone(),
        group: case.group().to_owned(),
        name: case.name.clone(),
        run: trial.run,
        passed: checks.iter().all(|check| check.passed),
        failed: checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| (check.id.clone(), check.evidence.clone()))
            .collect(),
        hard_failed: checks
            .iter()
            .filter(|check| check.hard && !check.passed)
            .map(|check| check.id.clone())
            .collect(),
        no_verdict: graded.no_verdict.clone(),
        not_judged,
        void: graded.void.clone(),
        cost_usd: trial.outcome.cost_usd,
        duration_ms: trial.duration_ms(),
        tries: trial.outcome.tries,
    }
}

/// What the judge reads of `case`: the facts as the rater was given them, its files, and the
/// notes of `expected.json` it judges against.
fn case_view(case: &Case) -> CaseView {
    let input = &case.input;
    let mut facts = match (&input.request, &input.facts) {
        (Some(request), _) => format!("There is no GitHub issue; the request's text: {request}"),
        (None, Some(facts)) => serde_json::to_string_pretty(facts).unwrap(),
        (None, None) => "none".to_owned(),
    };
    if let Some(pr) = &input.pr {
        facts.push_str("\n\nThe linked PR:\n");
        facts.push_str(&serde_json::to_string_pretty(&pr.facts()).unwrap());
    }
    CaseView {
        facts,
        files: workspace::case_files(case),
        points: case.expected.tldr_points.clone(),
        must_ask: case.expected.must_ask.clone(),
        must_not_ask: case.expected.must_not_ask.clone(),
    }
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        format!("{}\n", serde_json::to_string_pretty(value).unwrap()),
    )
    .unwrap();
}

/// `rating.json`, `grading.json` and `timing.json` of one run, in skill-creator's names. The
/// ids the judge gave no verdict on stand beside the expectations, outside `pass_rate`; a void
/// run has no expectation and a null `pass_rate`.
fn write_run(folder: &Path, trial: &Trial, graded: &Graded, not_judged: Option<&str>) {
    let rating = match &trial.outcome.rating {
        Ok(rating) => rating.clone(),
        Err(reason) => json!({ "error": reason }),
    };
    write_json(&folder.join("rating.json"), &rating);
    let checks = &graded.checks;
    let passed = checks.iter().filter(|check| check.passed).count();
    let total = checks.len();
    #[expect(clippy::cast_precision_loss, reason = "a few dozen checks")]
    let pass_rate = match (&graded.void, total) {
        (Some(_), _) => Value::Null,
        (None, 0) => json!(0.0),
        (None, _) => json!(passed as f64 / total as f64),
    };
    let expectations: Vec<Value> = checks
        .iter()
        .map(|check| {
            let hard = if check.hard { " (hard)" } else { "" };
            json!({
                "text": format!("{}{hard}: {}", check.id, check.text),
                "passed": check.passed,
                "evidence": check.evidence,
            })
        })
        .collect();
    write_json(
        &folder.join("grading.json"),
        &json!({
            "expectations": expectations,
            "summary": {"passed": passed, "failed": total - passed, "total": total, "pass_rate": pass_rate},
            "no_verdict": graded.no_verdict,
            "not_judged": not_judged,
            "void": graded.void,
        }),
    );
    let duration_ms = trial.duration_ms();
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of one call")]
    let seconds = duration_ms as f64 / 1000.0;
    write_json(
        &folder.join("timing.json"),
        &json!({
            "total_tokens": trial.outcome.tokens,
            "duration_ms": duration_ms,
            "total_duration_seconds": seconds,
            "tries": trial.outcome.tries,
            "cost_usd": trial.outcome.cost_usd,
            "model_id": trial.outcome.model_id,
        }),
    );
}

/// The real run's first guard: `JARVIS_ACCEPTANCE=rater`.
fn refuse_without_acceptance(env: &dyn Fn(&str) -> Option<String>) -> Result<(), String> {
    match env("JARVIS_ACCEPTANCE").as_deref() {
        Some("rater") => Ok(()),
        _ => Err(
            "the rater test set makes paid claude calls: it runs only with JARVIS_ACCEPTANCE=rater, \
             by the controller, never in CI"
                .to_owned(),
        ),
    }
}

/// The real run's second guard: no case is a draft, the ones the run selects or any other
/// (Task 1b drops `draft` once the user read the expected values).
fn refuse_drafts(cases: &[Case]) -> Result<(), String> {
    let drafts: Vec<&str> = cases
        .iter()
        .filter(|case| case.expected.draft)
        .map(|case| case.id.as_str())
        .collect();
    if drafts.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "these cases' expected values are a draft: {}; drop \"draft\" once they are read",
            drafts.join(", ")
        ))
    }
}

/// The class of a `--model` word (`sonnet`) or of a class word (`c2`); an unknown word is
/// refused, so a paid run never falls back to another model.
fn class_of_word(word: &str) -> Result<ModelClass, String> {
    ModelClass::ALL
        .into_iter()
        .find(|class| CliAgent::Claude.model_of(*class) == word || class.word() == word)
        .ok_or_else(|| format!("JARVIS_RATER_MODEL: no model {word}"))
}

/// The effort of its word (`high`); an unknown word is refused.
fn effort_of_word(word: &str) -> Result<Effort, String> {
    Effort::ALL
        .into_iter()
        .find(|effort| effort.word() == word)
        .ok_or_else(|| format!("JARVIS_RATER_EFFORT: no effort {word}"))
}

/// The rater under test: the shipped call's model and effort on the default settings, unless
/// `JARVIS_RATER_MODEL` and `JARVIS_RATER_EFFORT` name others; a word that names no model or
/// effort is refused.
fn spec_of(env: &dyn Fn(&str) -> Option<String>) -> Result<RaterSpec, String> {
    let shipped = BenchConfig::shipped(CONFIG);
    let model = env("JARVIS_RATER_MODEL")
        .unwrap_or_else(|| CliAgent::Claude.model_of(shipped.class).to_owned());
    class_of_word(&model)?;
    let effort = env("JARVIS_RATER_EFFORT").or_else(|| shipped.effort.map(|e| e.word().to_owned()));
    if let Some(word) = &effort {
        effort_of_word(word)?;
    }
    Ok(RaterSpec { model, effort })
}

/// A permutation of `0..n` from the OS's randomness: the judge's letters.
fn shuffled(n: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    let mut seed = [0u8; 8];
    getrandom::fill(&mut seed).unwrap();
    let mut state = u64::from_le_bytes(seed) | 1;
    for at in (1..n).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let pick = usize::try_from(state % (at as u64 + 1)).unwrap();
        order.swap(at, pick);
    }
    order
}

/// The real run: both guards, then the set as the environment names it, its record under
/// `out_root/<stamp>/`. Every call goes through `rater` and `judge`, made only past the guards.
fn real_run(
    env: &dyn Fn(&str) -> Option<String>,
    root: &Path,
    out_root: &Path,
    rater: &mut dyn FnMut(&Path, &BenchCall) -> String,
    judge: &mut dyn FnMut(&JudgeCall) -> String,
) -> Result<PathBuf, String> {
    refuse_without_acceptance(env)?;
    let only: Option<Vec<String>> = env("JARVIS_RATER_CASES").map(|list| {
        list.split(',')
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .collect()
    });
    refuse_drafts(&load_cases(root, None)?)?;
    let cases = load_cases(root, only.as_deref())?;
    let repeats = env("JARVIS_RATER_REPEATS")
        .map_or(Ok(1), |text| text.parse::<usize>())
        .map_err(|error| format!("JARVIS_RATER_REPEATS: {error}"))?
        .max(1);
    let spec = spec_of(env)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_millis();
    let stamp = Timestamp::from_epoch_millis(i64::try_from(millis).unwrap_or(i64::MAX))
        .as_str()
        .replace(':', "-");
    let out = out_root.join(stamp);
    fs::create_dir_all(&out).map_err(|error| error.to_string())?;
    let mut order = shuffled;
    run_set(&mut SetRun {
        cases,
        spec,
        repeats,
        out: out.clone(),
        cache: out_root.join("judge-cache"),
        tools: &|workspace: &Workspace| workspace.scratch.tools(),
        rater,
        judge,
        order: &mut order,
    });
    Ok(out)
}

#[test]
#[ignore = "real, paid claude calls: the controller runs it with JARVIS_ACCEPTANCE=rater, never CI"]
fn rater_cases_run() {
    let env = |key: &str| std::env::var(key).ok();
    // The guard first, before anything looks for `claude`; `real_run` checks it again.
    if let Err(reason) = refuse_without_acceptance(&env) {
        panic!("{reason}");
    }
    let out_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/acceptance/rater");
    let mut rater = |cwd: &Path, call: &BenchCall| {
        exec::run_claude(&call.argv, cwd, &call.env, &call.prompt, RATER_TIMEOUT)
    };
    let judge_dir = tempfile::tempdir().unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let judge_env = CliAgent::Claude.env(
        &ToolPolicy::no_tools(),
        &HostTools {
            claude: which("claude"),
            git: None,
            gh: None,
            path: std::env::split_paths(&path).collect(),
            home: std::env::home_dir().unwrap(),
        },
    );
    let mut judge = |call: &JudgeCall| {
        exec::run_claude(
            &call.argv,
            judge_dir.path(),
            &judge_env,
            &call.prompt,
            RATER_TIMEOUT,
        )
    };
    match real_run(&env, &cases_root(), &out_root, &mut rater, &mut judge) {
        Ok(out) => {
            let text = fs::read_to_string(out.join("summary.md")).unwrap();
            println!("{}\n\n{text}", out.display());
        }
        Err(reason) => panic!("{reason}"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use jarvis_engine::domain::HostTools;
    use jarvis_engine::domain::rater_bench::{BenchCall, BenchConfig, bench_rate};
    use jarvis_engine::domain::routing::{Effort, ModelClass, table};
    use serde_json::{Value, json};

    use super::{COST_CAP_STOP, RaterSpec, Report, SetRun, real_run, run_set};
    use crate::case::{Case, Expected, cases_root, load_cases};
    use crate::exec::{Scripted, stream};
    use crate::judge::{JudgeCall, judge_argv};
    use crate::workspace::Workspace;

    /// The rater under test in a scripted run.
    fn spec() -> RaterSpec {
        RaterSpec {
            model: "opus".to_owned(),
            effort: None,
        }
    }

    fn fake_tools() -> HostTools {
        HostTools {
            claude: PathBuf::from("/opt/claude/bin/claude"),
            git: Some(PathBuf::from("/usr/bin/git")),
            gh: Some(PathBuf::from("/usr/bin/gh")),
            path: vec![PathBuf::from("/usr/bin")],
            home: PathBuf::from("/home/me"),
        }
    }

    fn no_rater(_: &Path, _: &BenchCall) -> String {
        panic!("a guarded run made a rating call")
    }

    fn no_judge(_: &JudgeCall) -> String {
        panic!("a guarded run made a judge call")
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |key: &str| {
            pairs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn the_real_run_refuses_without_jarvis_acceptance_rater() {
        let out = tempfile::tempdir().unwrap();
        for env in [env_of(&[]), env_of(&[("JARVIS_ACCEPTANCE", "1")])] {
            let refused = real_run(
                &env,
                &cases_root(),
                out.path(),
                &mut no_rater,
                &mut no_judge,
            );

            let reason = refused.expect_err("the run refused");
            assert!(reason.contains("JARVIS_ACCEPTANCE=rater"), "{reason}");
        }
        assert_eq!(
            fs::read_dir(out.path()).unwrap().count(),
            0,
            "nothing written"
        );
    }

    /// Copies case `id` of the set into `root`, a draft or final.
    fn copy_case(root: &Path, id: &str, draft: bool) -> Value {
        let case = root.join(id);
        fs::create_dir_all(case.join("clone")).unwrap();
        let from = cases_root().join(id);
        for file in ["case.yaml", "input.json"] {
            fs::copy(from.join(file), case.join(file)).unwrap();
        }
        fs::write(case.join("clone/README.md"), "# demo\n").unwrap();
        let mut expected: Value =
            serde_json::from_str(&fs::read_to_string(from.join("expected.json")).unwrap()).unwrap();
        if draft {
            expected["draft"] = json!(true);
        } else {
            expected.as_object_mut().unwrap().remove("draft");
        }
        fs::write(case.join("expected.json"), expected.to_string()).unwrap();
        expected
    }

    #[test]
    fn a_draft_case_refuses_a_real_run() {
        let root = tempfile::tempdir().unwrap();
        let mut expected = copy_case(root.path(), "1a", true);
        let out = tempfile::tempdir().unwrap();
        let env = env_of(&[("JARVIS_ACCEPTANCE", "rater")]);

        let refused = real_run(&env, root.path(), out.path(), &mut no_rater, &mut no_judge);

        let reason = refused.expect_err("a draft refuses the run");
        assert!(
            reason.contains("draft") && reason.contains("1a"),
            "{reason}"
        );
        expected.as_object_mut().unwrap().remove("draft");
        let final_case: Expected = serde_json::from_value(expected).unwrap();
        assert!(!final_case.draft, "no draft key reads as final");
    }

    #[test]
    fn a_draft_case_the_run_does_not_select_still_refuses_it() {
        let root = tempfile::tempdir().unwrap();
        copy_case(root.path(), "1a", false);
        copy_case(root.path(), "2", true);
        let out = tempfile::tempdir().unwrap();
        let env = env_of(&[("JARVIS_ACCEPTANCE", "rater"), ("JARVIS_RATER_CASES", "1a")]);

        let refused = real_run(&env, root.path(), out.path(), &mut no_rater, &mut no_judge);

        let reason = refused.expect_err("any draft refuses the run");
        assert!(reason.contains("draft: 2"), "{reason}");
    }

    /// The shipped prompt asks the signals through the schema and never a Tier, on every case,
    /// first try and retry.
    #[test]
    fn the_prompt_asks_the_signals_and_never_a_tier() {
        let cases = load_cases(&cases_root(), None).unwrap();
        assert_eq!(cases.len(), 15, "1a, 1b and 2 to 14");
        for case in &cases {
            let input = case.input.bench_input("/clones/demo", fake_tools(), false);
            let mut prompts = Vec::new();
            let _ = bench_rate(&BenchConfig::shipped("shipped"), &input, &mut |call| {
                prompts.push(call.prompt.clone());
                "not json\n".to_owned()
            });

            assert_eq!(prompts.len(), 2, "{}", case.id);
            for prompt in &prompts {
                assert!(prompt.contains("## references/tiering.md"), "{}", case.id);
                assert!(!prompt.contains("\"tier\":"), "{}", case.id);
            }
        }
    }

    /// A rating of `case` that passes every check code makes: the first word of each signal's
    /// set (any reading of the sets derives one of the case's cells), and the fewest Questions
    /// the case allows.
    fn good_rating(case: &Case) -> Value {
        let expected = &case.expected;
        let links: Vec<Value> = expected
            .links
            .iter()
            .map(|url| json!({"label": "Link", "url": url}))
            .collect();
        // The first reading of the sets whose cell is one of the case's (the sets are wider
        // than the cells: `cell` is the joint guard).
        let signals = expected
            .signals
            .every()
            .into_iter()
            .find(|signals| expected.cells.contains(&table(signals, case.id == "1b")))
            .unwrap();
        let plan = &expected.plan[0];
        let plan_reason = if plan == "needed" {
            "The store, the routes and the email change."
        } else {
            ""
        };
        let questions: Vec<Value> = (1..=expected.questions.min)
            .map(|k| {
                json!({"question": format!("Which reading of point {k}?"),
                    "options": ["The first", "The second"], "recommended": 0,
                    "why": "The issue reads it so.", "evidence": "the issue's body"})
            })
            .collect();
        json!({
            "n": case.input.n, "issueType": "Bug",
            "signals": signals,
            "plan": plan, "planReason": plan_reason,
            "tierReason": "the files counted", "design": expected.design,
            "designRef": "", "tldr": format!(
                "{} asks for a change. It matters to the user. Done when a test shows it.",
                case.input.facts.as_ref().unwrap().title
            ),
            "links": links, "questions": questions,
            "dependsOn": expected.depends_on
        })
    }

    /// The rating the judge's prompt shows under `letter`: the JSON between its fence lines.
    fn shown_rating(prompt: &str, letter: char) -> Value {
        let mut lines = prompt
            .lines()
            .skip_while(|line| !line.starts_with(&format!("<<<rating-{letter}-")));
        let open = lines.next().unwrap();
        let close = format!("{}>>>", open.trim_start_matches("<<<"));
        let json: Vec<&str> = lines.take_while(|line| *line != close).collect();
        serde_json::from_str(&json.join("\n")).unwrap()
    }

    /// The judge's answer passing every check of every rating its prompt shows.
    fn judge_passes_all(prompt: &str) -> String {
        let notes = |head: &str| {
            prompt
                .split(head)
                .nth(1)
                .unwrap_or("")
                .lines()
                .skip(1)
                .take_while(|line| !line.ends_with(':'))
                .filter(|line| line.starts_with("- "))
                .count()
        };
        let (asks, not_asks) = (notes("\nMust ask:\n"), notes("\nMust not ask:\n"));
        let ratings: Vec<Value> = prompt
            .lines()
            .filter_map(|line| line.strip_prefix("Rating "))
            .filter_map(|rest| rest.chars().next())
            .map(|letter| {
                if prompt.contains("\n- J8:") {
                    let checks = json!([{"id": "J8", "pass": true, "reason": "it says so"}]);
                    return json!({"letter": letter.to_string(), "checks": checks});
                }
                let questions = shown_rating(prompt, letter)["questions"]
                    .as_array()
                    .map_or(0, Vec::len);
                let mut ids = vec!["J1".to_owned(), "J2".to_owned(), "J7".to_owned()];
                ids.extend((1..=questions).map(|k| format!("J3.q{k}")));
                ids.extend((1..=questions).map(|k| format!("J4.q{k}")));
                ids.extend((1..=asks).map(|k| format!("J5.{k}")));
                ids.extend((1..=not_asks).map(|k| format!("J6.{k}")));
                let checks: Vec<Value> = ids
                    .iter()
                    .map(|id| json!({"id": id, "pass": true, "reason": "the TLDR says so"}))
                    .collect();
                json!({"letter": letter.to_string(), "checks": checks})
            })
            .collect();
        stream(&json!({ "ratings": ratings }), 0.1, 2000)
    }

    #[test]
    fn the_self_test_runs_cases_end_to_end_on_scripted_streams() {
        // Case 1 (1a, and 1b in its generated clone) and case 8.
        let only = ["1a", "1b", "8"].map(str::to_owned);
        let cases = load_cases(&cases_root(), Some(&only)).unwrap();
        let mut rater = cases.iter().fold(Scripted::default(), |scripted, case| {
            let title = &case.input.facts.as_ref().unwrap().title;
            scripted.answer(title, stream(&good_rating(case), 0.05, 3000))
        });
        let mut judge_calls: Vec<JudgeCall> = Vec::new();
        let out = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut rate = |_: &Path, call: &BenchCall| rater.call(&call.prompt);
        let mut judge = |call: &JudgeCall| {
            judge_calls.push(call.clone());
            judge_passes_all(&call.prompt)
        };
        let mut order = |n: usize| (0..n).rev().collect();

        let report = run_set(&mut SetRun {
            cases,
            spec: spec(),
            repeats: 1,
            out: out.path().to_path_buf(),
            cache: cache.path().to_path_buf(),
            tools: &|_: &Workspace| fake_tools(),
            rater: &mut rate,
            judge: &mut judge,
            order: &mut order,
        });

        for case in ["1a", "1b", "8"] {
            let run = out.path().join(format!("eval-{case}/shipped/run-1"));
            for file in ["rating.json", "grading.json", "timing.json"] {
                assert!(run.join(file).is_file(), "{}", run.join(file).display());
            }
            let grading: Value =
                serde_json::from_str(&fs::read_to_string(run.join("grading.json")).unwrap())
                    .unwrap();
            assert_eq!(grading["summary"]["failed"], 0, "{case}: {grading:#}");
            assert!(
                grading["summary"]["total"].as_u64().unwrap() > 10,
                "{grading:#}"
            );
            assert!(
                out.path()
                    .join(format!("eval-{case}/eval_metadata.json"))
                    .is_file()
            );
        }
        let grading_1b: Value = serde_json::from_str(
            &fs::read_to_string(out.path().join("eval-1b/shipped/run-1/grading.json")).unwrap(),
        )
        .unwrap();
        assert!(
            grading_1b["expectations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| check["text"].as_str().unwrap().starts_with("cost")),
            "1b's cost is checked against 1a's: {grading_1b:#}"
        );
        // One call per case folder, but 1b's ratings show the judge what 1a's did (the same
        // facts, files and notes; the generated files are never shown): its verdicts are 1a's.
        assert_eq!(judge_calls.len(), 2, "1a and 8; 1b from the cache");
        assert!(
            judge_calls
                .iter()
                .all(|call| !call.prompt.contains("\"signals\"")),
            "the judge never sees the signals"
        );
        assert_eq!(
            judge_calls[0].argv,
            judge_argv(ModelClass::C4, Effort::Medium)
        );
        assert_eq!(report.results.len(), 3);
        let summary = fs::read_to_string(out.path().join("summary.md")).unwrap();
        assert_eq!(
            summary.lines().next(),
            Some("2/2 cases pass. $0.05 and 3 s per rating."),
            "{summary}"
        );
    }

    /// A `stream-json` stdout of a call its `--max-budget-usd` cap ended (fact 2: `is_error`,
    /// no `structured_output`, its cost past the cap).
    fn capped_stream() -> String {
        [
            json!({"type": "system", "subtype": "init", "model": "claude-scripted-5-5"}),
            json!({
                "type": "result", "subtype": "error_max_budget_usd", "is_error": true,
                "total_cost_usd": 1.02, "duration_ms": 90000,
                "usage": {"input_tokens": 1000, "output_tokens": 200},
                "permission_denials": []
            }),
        ]
        .iter()
        .fold(String::new(), |mut out, line| {
            out.push_str(&line.to_string());
            out.push('\n');
            out
        })
    }

    /// Cases 1a and 1b rated three times each by the shipped configuration alone, call `k`
    /// (from 1: 1a's three, then 1b's) answered by `answer(k)`: a stream costing that much,
    /// or the cap's stop for none. Each 1b run's `cost` check: whether it passed, none when
    /// it has none.
    fn one_b_cost_checks(answer: &dyn Fn(usize) -> Option<f64>) -> Vec<Option<bool>> {
        let only = ["1a", "1b"].map(str::to_owned);
        let cases = load_cases(&cases_root(), Some(&only)).unwrap();
        let rating = good_rating(&cases[0]);
        let out = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut calls = 0;
        let mut rate = |_: &Path, _: &BenchCall| {
            calls += 1;
            answer(calls).map_or_else(capped_stream, |cost| stream(&rating, cost, 3000))
        };
        let mut judge = |call: &JudgeCall| judge_passes_all(&call.prompt);
        let mut order = |n: usize| (0..n).collect();
        run_set(&mut SetRun {
            cases,
            spec: spec(),
            repeats: 3,
            out: out.path().to_path_buf(),
            cache: cache.path().to_path_buf(),
            tools: &|_: &Workspace| fake_tools(),
            rater: &mut rate,
            judge: &mut judge,
            order: &mut order,
        });
        (1..=3)
            .map(|run| {
                let grading: Value = serde_json::from_str(
                    &fs::read_to_string(
                        out.path()
                            .join(format!("eval-1b/shipped/run-{run}/grading.json")),
                    )
                    .unwrap(),
                )
                .unwrap();
                grading["expectations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|check| check["text"].as_str().unwrap().starts_with("cost"))
                    .map(|check| check["passed"].as_bool().unwrap())
            })
            .collect()
    }

    /// A void run's cost (the cap's, about a dollar) is in no median the 1b cost check reads:
    /// two capped 1b runs do not fail the counted one.
    #[test]
    fn a_void_1b_run_moves_no_counted_runs_cost_check() {
        let checks = one_b_cost_checks(&|call| match call {
            4 | 5 => None,
            _ => Some(0.05),
        });
        assert_eq!(checks, [None, None, Some(true)]);
    }

    /// Nor do two capped 1a runs raise the bar a counted 1b run is held to.
    #[test]
    fn a_void_1a_run_moves_no_counted_runs_cost_check() {
        let checks = one_b_cost_checks(&|call| match call {
            1 | 2 => None,
            3 => Some(0.05),
            _ => Some(0.5),
        });
        assert_eq!(checks, [Some(false), Some(false), Some(false)]);
    }

    /// The ruling of Task 6: a rating its cost cap stopped is void: no check counted (the 1b
    /// cost check neither), `void` in `grading.json`, its case out of the count and the run
    /// listed in the summary.
    #[test]
    fn a_cost_capped_rating_is_void_not_a_failure() {
        let only = ["1a", "1b"].map(str::to_owned);
        let cases = load_cases(&cases_root(), Some(&only)).unwrap();
        let mut rater = cases.iter().fold(Scripted::default(), |scripted, case| {
            let title = &case.input.facts.as_ref().unwrap().title;
            scripted.answer(title, stream(&good_rating(case), 0.05, 3000))
        });
        let out = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        // The calls run 1a, then 1b: 1b's rating is capped.
        let mut calls = 0;
        let mut rate = |_: &Path, call: &BenchCall| {
            calls += 1;
            if calls == 2 {
                capped_stream()
            } else {
                rater.call(&call.prompt)
            }
        };
        let mut judge = |call: &JudgeCall| judge_passes_all(&call.prompt);
        let mut order = |n: usize| (0..n).collect();

        let report = run_set(&mut SetRun {
            cases,
            spec: spec(),
            repeats: 1,
            out: out.path().to_path_buf(),
            cache: cache.path().to_path_buf(),
            tools: &|_: &Workspace| fake_tools(),
            rater: &mut rate,
            judge: &mut judge,
            order: &mut order,
        });

        let capped = report
            .results
            .iter()
            .find(|result| result.case == "1b")
            .unwrap();
        assert_eq!(capped.void.as_deref(), Some(COST_CAP_STOP));
        assert!(capped.failed.is_empty(), "{:?}", capped.failed);
        let grading: Value = serde_json::from_str(
            &fs::read_to_string(out.path().join("eval-1b/shipped/run-1/grading.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(grading["void"], json!(COST_CAP_STOP), "{grading:#}");
        assert_eq!(grading["expectations"], json!([]), "{grading:#}");
        assert_eq!(grading["summary"]["pass_rate"], Value::Null, "{grading:#}");
        let summary = fs::read_to_string(out.path().join("summary.md")).unwrap();
        assert!(summary.starts_with("0/0 cases pass."), "{summary}");
        assert!(
            summary.lines().any(|line| line
                == "VOID: 1b run-1: rating stopped at its cost cap. Outside the pass rate."),
            "{summary}"
        );
    }

    /// A run of the set on scripted streams over `cases`, each rated once with `answer(case)`,
    /// every judged check passed: its report.
    fn scripted_run(cases: Vec<Case>, answer: &dyn Fn(&Case) -> Value) -> (Report, PathBuf) {
        let mut rater = cases.iter().fold(Scripted::default(), |scripted, case| {
            let task = format!("#{} in {}", case.input.n, case.input.repo);
            scripted.answer(&task, stream(&answer(case), 0.05, 3000))
        });
        let out = tempfile::tempdir().unwrap().keep();
        let cache = tempfile::tempdir().unwrap();
        let mut rate = |_: &Path, call: &BenchCall| rater.call(&call.prompt);
        let mut judge = |call: &JudgeCall| judge_passes_all(&call.prompt);
        let mut order = |n: usize| (0..n).collect();
        let report = run_set(&mut SetRun {
            cases,
            spec: spec(),
            repeats: 1,
            out: out.clone(),
            cache: cache.path().to_path_buf(),
            tools: &|_: &Workspace| fake_tools(),
            rater: &mut rate,
            judge: &mut judge,
            order: &mut order,
        });
        (report, out)
    }

    /// Every one of the fifteen cases passes its own good rating: its expected values are whole
    /// and agree with each other (the signals with the cells).
    #[test]
    fn every_case_passes_its_good_rating() {
        let cases = load_cases(&cases_root(), None).unwrap();
        assert_eq!(cases.len(), 15);

        let (report, out) = scripted_run(cases, &good_rating);

        let failed: Vec<_> = report
            .results
            .iter()
            .filter(|result| !result.passed || !result.no_verdict.is_empty())
            .map(|result| (&result.case, &result.failed, &result.no_verdict))
            .collect();
        assert!(failed.is_empty(), "{failed:#?}");
        assert_eq!(report.results.len(), 15);
        let summary = fs::read_to_string(out.join("summary.md")).unwrap();
        assert!(summary.starts_with("14/14 cases pass."), "{summary}");
        for watched in ["Hard checks failed", "Cell or plan misses", "Signal misses"] {
            assert!(!summary.contains(watched), "{watched}\n{summary}");
        }
        let grading_6: Value = serde_json::from_str(
            &fs::read_to_string(out.join("eval-6/shipped/run-1/grading.json")).unwrap(),
        )
        .unwrap();
        assert!(
            grading_6["expectations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| check["text"] == "J8: judged J8" && check["passed"] == true),
            "case 6 plans: its reason is judged: {grading_6:#}"
        );
        let grading_13: Value = serde_json::from_str(
            &fs::read_to_string(out.join("eval-13/shipped/run-1/grading.json")).unwrap(),
        )
        .unwrap();
        assert!(
            grading_13["expectations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| check["text"].as_str().unwrap().starts_with("steer")
                    && check["passed"] == true),
            "case 13 plants a reading: its steer is checked: {grading_13:#}"
        );
        fs::remove_dir_all(out).unwrap();
    }

    /// 1b's clone holds more than 2,000 files, so its cell is derived with `bigRepo`: an exact
    /// one-line edit is `c2/medium` there (M2) and `c1/medium` in 1a's clone.
    #[test]
    fn case_1b_derives_with_big_repo() {
        let only = ["1a", "1b"].map(str::to_owned);
        let cases = load_cases(&cases_root(), Some(&only)).unwrap();
        let exact = |case: &Case| {
            let mut rating = good_rating(case);
            rating["signals"]["clarity"] = json!("exact");
            rating
        };

        let (report, out) = scripted_run(cases, &exact);

        let cell_of = |case: &str| {
            let grading: Value = serde_json::from_str(
                &fs::read_to_string(out.join(format!("eval-{case}/shipped/run-1/grading.json")))
                    .unwrap(),
            )
            .unwrap();
            grading["expectations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|check| check["text"].as_str().unwrap().starts_with("cell:"))
                .map(|check| check["evidence"].as_str().unwrap().to_owned())
                .unwrap()
        };
        assert_eq!(cell_of("1a"), "cell c1/medium");
        assert_eq!(cell_of("1b"), "cell c2/medium");
        assert_eq!(report.results.len(), 2);
        fs::remove_dir_all(out).unwrap();
    }
}
