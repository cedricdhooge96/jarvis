//! The test set's one seam into the rater (spec §7, Task 1): what ships, with no I/O. The
//! runner (`engine/tests/rater_cases`) hands it a case's input and a call that runs `claude`
//! (the real one, or a scripted stream), and gets back the rating, the tries, the cost and
//! the time. The prompt, the call (`cli_agent`'s argv, environment and stream read), the
//! schema, `parse_rating`, `validate` and the one retry with the refusal reason are the
//! engine's own, so the set tests what ships.

use serde_json::Value;

use super::cli_agent::{AgentCall, AgentEnv, CliAgent, HostTools};
use super::flow::RaterSettings;
use super::ids::RepoName;
use super::item::ItemNumber;
use super::prompt::{self, PromptStep};
use super::rating::{
    COST_CAP_STOP, LinkedPrFacts, RaterInput, RatingFacts, RatingRules, derived_tier, parse_rating,
    rater_call, rater_prompt, rating_object, rating_schema, validate,
};
use super::repo_setup::ResolvedSetup;
use super::routing::{Effort, FenceId, ModelClass, Tier};

/// How many tries a rating has, as `work::rate` gives it: the first, and one retry with the
/// first one's reason.
pub const TRIES: u8 = 2;

/// One configuration the set runs: its label (the run folder's), the call's model class and
/// effort. The prompt, the schema and the check are the shipped ones.
pub struct BenchConfig {
    /// The configuration's name, the run folder's.
    pub label: String,
    /// The model class `CliAgent` writes as `--model`.
    pub class: ModelClass,
    /// The effort; none passes no `--effort`.
    pub effort: Option<Effort>,
}

impl BenchConfig {
    /// The shipped configuration under `label`: the class and effort of `rater_call` on the
    /// default settings.
    #[must_use]
    pub fn shipped(label: &str) -> Self {
        let call = shipped_call(rating_schema());
        Self {
            label: label.to_owned(),
            class: call.class,
            effort: call.effort,
        }
    }
}

/// The shipped rating call on the default settings (the `facts` rung, the cost cap), unguarded.
fn shipped_call(schema: String) -> AgentCall {
    rater_call(&RaterSettings::default(), false, schema)
}

/// A case's input, as `rater_prompt` and `validate` take it.
#[derive(Debug, Clone)]
pub struct BenchInput {
    /// The Item's number.
    pub n: ItemNumber,
    /// Its repository.
    pub repo: RepoName,
    /// The clone the call runs in.
    pub clone: String,
    /// The repository's Setup: its board's fields.
    pub setup: ResolvedSetup,
    /// Whether the scope has a project (`{board}` is `none` without one).
    pub project: bool,
    /// The issue's facts, for an issue Item.
    pub facts: Option<RatingFacts>,
    /// The request's text, for a request Item.
    pub request: Option<String>,
    /// The linked PR's block.
    pub pr: Option<LinkedPrFacts>,
    /// The tools of the host the call runs on, for the call's environment.
    pub tools: HostTools,
    /// The fence id of each try, one per try: the runner draws them as the run side does
    /// (`work::rate::fence_id`), so no fixed id is ever sent to a model.
    pub fences: [FenceId; TRIES as usize],
    /// Whether the clone is big (more than `routing::BIG_REPO_FILES` tracked files), as the
    /// run side reads it: the table's M2 reads it for the derived cell.
    pub big_repo: bool,
}

/// One call the seam asks the runner to make: the argv (its first element `claude`), the
/// environment and the prompt for stdin. The runner runs it in [`BenchInput::clone`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchCall {
    /// The argv.
    pub argv: Vec<String>,
    /// What the call sets and unsets.
    pub env: AgentEnv,
    /// The prompt.
    pub prompt: String,
}

/// What one rating came to.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchRated {
    /// The `structured_output` that passed `parse_rating` and `validate`, or the last try's
    /// refusal reason.
    pub rating: Result<Value, String>,
    /// How many calls ran: 1, or 2 when the first was refused.
    pub tries: u8,
    /// The calls' `total_cost_usd`, summed (0 where a result line names none).
    pub cost_usd: f64,
    /// The calls' `duration_ms`, summed (0 where a result line names none).
    pub duration_ms: u64,
    /// The calls' tokens: every `*_tokens` count of each result line's `usage`, summed.
    pub tokens: u64,
    /// The model id of the last `system`/`init` line seen.
    pub model_id: Option<String>,
    /// The cell `routing::table` derives from the rating's signals and the input's `big_repo`,
    /// before any clamp (the test set reads the table's cell); none for a refused rating.
    pub cell: Option<Tier>,
}

/// Rates `input` under `config`: the shipped prompt, the shipped call with `config`'s model and
/// effort, then `exec` (the call's stdout back), the stream read, `parse_rating` and
/// `validate`; a refusal tries once more with its reason.
#[doc(hidden)]
#[must_use]
pub fn bench_rate(
    config: &BenchConfig,
    input: &BenchInput,
    exec: &mut dyn FnMut(&BenchCall) -> String,
) -> BenchRated {
    let agent = CliAgent::Claude;
    let call = AgentCall {
        class: config.class,
        effort: config.effort,
        ..shipped_call(rating_schema())
    };
    let argv = agent.argv(&call);
    let env = agent.env(&call.tools, &input.tools);
    let rules = RatingRules::of_item(input.n.clone());
    let mut rated = BenchRated {
        rating: Err(String::new()),
        tries: 0,
        cost_usd: 0.0,
        duration_ms: 0,
        tokens: 0,
        model_id: None,
        cell: None,
    };
    let mut refused: Option<String> = None;
    for fence in &input.fences {
        let call = BenchCall {
            argv: argv.clone(),
            env: env.clone(),
            prompt: shipped_prompt(input, fence, refused.as_deref()),
        };
        let stdout = exec(&call);
        rated.tries += 1;
        let output = agent.read_output(&stdout);
        if let Ok(result) = &output.result {
            rated.cost_usd += result.cost_usd.unwrap_or(0.0);
            rated.duration_ms += result.duration_ms.unwrap_or(0);
            rated.tokens += result.tokens();
            // A cost cap stop is the rating's end, as the run side's: never tried again (A6).
            if result.stopped_at_cost_cap() {
                rated.model_id = output.model_id.or(rated.model_id);
                rated.rating = Err(COST_CAP_STOP.to_owned());
                return rated;
            }
        }
        rated.model_id = output.model_id.or(rated.model_id);
        match output
            .result
            .and_then(rating_object)
            .and_then(|object| checked(object, &rules))
        {
            Ok(object) => {
                rated.cell = parse_rating(&object)
                    .ok()
                    .map(|rating| derived_tier(&rating, input.big_repo));
                rated.rating = Ok(object);
                return rated;
            }
            Err(reason) => refused = Some(reason),
        }
    }
    rated.rating = Err(refused.unwrap_or_default());
    rated
}

/// The shipped prompt of `input` in `fence`, with the retry's reason when there is one; step
/// 2's built-in editable text as it ships (the test set measures the built-in text: no full
/// prompt, no "Your instructions").
fn shipped_prompt(input: &BenchInput, fence: &FenceId, retry: Option<&str>) -> String {
    rater_prompt(&RaterInput {
        n: &input.n,
        repo: &input.repo,
        clone: &input.clone,
        setup: &input.setup,
        project: input.project,
        facts: input.facts.as_ref(),
        request: input.request.as_deref(),
        pr: input.pr.as_ref(),
        retry,
        fence,
        step: &prompt::shipped(PromptStep::Rate),
    })
}

/// `object` when it parses as a rating and passes `validate`, else the refusal's words.
fn checked(object: Value, rules: &RatingRules) -> Result<Value, String> {
    parse_rating(&object)
        .and_then(|rating| validate(&rating, rules))
        .map(|()| object)
        .map_err(|refusal| refusal.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::{BenchCall, BenchConfig, BenchInput, ResolvedSetup, bench_rate};
    use crate::domain::board::IssueState;
    use crate::domain::cli_agent::{CliAgent, HostTools};
    use crate::domain::ids::RepoName;
    use crate::domain::item::ItemNumber;
    use crate::domain::rating::{RatingFacts, rating_schema};
    use crate::domain::routing::{Effort, FenceId, ModelClass, Tier};

    fn rater_argv(schema: &str) -> Vec<String> {
        CliAgent::Claude.argv(&super::shipped_call(schema.to_owned()))
    }

    fn input() -> BenchInput {
        BenchInput {
            n: ItemNumber::Int(41),
            repo: RepoName::new("acme/demo").unwrap(),
            clone: "/clones/demo".to_owned(),
            setup: ResolvedSetup::defaults(),
            project: false,
            facts: Some(RatingFacts {
                title: "Due dates show a day early".to_owned(),
                body: "West of UTC the due date shows the day before.".to_owned(),
                issue_type: Some("Bug".to_owned()),
                state: IssueState::Open,
                comments: Vec::new(),
                parent: None,
                blocked_by: Vec::new(),
                linked_prs: Vec::new(),
                fields: std::collections::BTreeMap::new(),
                default_branch: None,
            }),
            request: None,
            pr: None,
            tools: HostTools {
                claude: PathBuf::from("/bin/claude"),
                git: None,
                gh: None,
                path: vec![PathBuf::from("/bin")],
                home: PathBuf::from("/home/me"),
            },
            fences: [FenceId::from_bytes([1; 8]), FenceId::from_bytes([2; 8])],
            big_repo: false,
        }
    }

    /// A rating in the shipped shape: `signals` and `plan`, no Tier.
    fn answer(tldr: &str) -> Value {
        json!({
            "n": 41, "issueType": "Bug",
            "signals": {"size": "one", "clarity": "named", "novelty": "edit", "risk": "none",
                "tests": "present"},
            "tierReason": "one file", "track": "standard", "trackReason": "a bug",
            "plan": "none", "planReason": "",
            "copilot": false, "design": "none", "designRef": "", "tldr": tldr,
            "links": [], "questions": [], "cherryPick": "", "dependsOn": [], "resumeBranch": ""
        })
    }

    fn stream(rating: &Value, cost: f64, ms: u64) -> String {
        [
            json!({"type": "system", "subtype": "init", "model": "claude-opus-5-5"}),
            json!({
                "type": "result", "subtype": "success", "is_error": false, "result": "rated",
                "total_cost_usd": cost, "duration_ms": ms,
                "usage": {"input_tokens": 100, "output_tokens": 20},
                "structured_output": rating
            }),
            json!({"type": "system", "subtype": "task_summary"}),
        ]
        .iter()
        .fold(String::new(), |mut out, line| {
            out.push_str(&line.to_string());
            out.push('\n');
            out
        })
    }

    #[test]
    fn bench_rate_retries_once_with_the_refusal() {
        let no_done_when = answer("The date shows a day early. Fix the parse.");
        let good = answer("The date shows a day early. Done when it shows the same day.");
        let mut calls: Vec<BenchCall> = Vec::new();
        let rated = bench_rate(&BenchConfig::shipped("shipped"), &input(), &mut |call| {
            calls.push(call.clone());
            if calls.len() == 1 {
                stream(&no_done_when, 0.05, 1000)
            } else {
                stream(&good, 0.04, 2000)
            }
        });

        assert_eq!(rated.rating, Ok(good));
        assert_eq!(rated.tries, 2);
        assert!((rated.cost_usd - 0.09).abs() < 1e-9, "{}", rated.cost_usd);
        assert_eq!(rated.duration_ms, 3000);
        assert_eq!(rated.tokens, 240);
        assert_eq!(rated.model_id.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].argv, rater_argv(&rating_schema()));
        assert!(
            !calls[0].prompt.contains("was refused"),
            "{}",
            calls[0].prompt
        );
        assert!(
            calls[1].prompt.contains(
                "Your last result was refused: the tldr has no sentence that starts with \"Done when\"."
            ),
            "{}",
            calls[1].prompt
        );
        // Each try is fenced by its own id.
        assert!(calls[0].prompt.contains("<data id=\"0101010101010101\">"));
        assert!(calls[1].prompt.contains("<data id=\"0202020202020202\">"));
        assert!(!calls[1].prompt.contains("0101010101010101"));
    }

    #[test]
    fn a_second_refusal_is_the_rating_s_reason_after_two_tries() {
        let mut count = 0;
        let rated = bench_rate(&BenchConfig::shipped("shipped"), &input(), &mut |_| {
            count += 1;
            "not json\n".to_owned()
        });

        assert_eq!(count, 2);
        assert_eq!(rated.tries, 2);
        assert!(
            rated
                .rating
                .as_ref()
                .is_err_and(|reason| reason.starts_with("the result is not JSON")),
            "{:?}",
            rated.rating
        );
    }

    /// The shipped rating's cell is `routing::table`'s over its signals and the clone's
    /// `bigRepo`, before any clamp: an exact one-line edit is `c1/medium`, and `c2/medium` in a
    /// big clone (M2).
    #[test]
    fn the_shipped_cell_is_the_tables_over_its_signals_and_big_repo() {
        let mut exact = answer("The label reads Sav. Done when it reads Save.");
        exact["signals"]["clarity"] = json!("exact");
        let rate = |big_repo: bool| {
            let input = BenchInput {
                big_repo,
                ..input()
            };
            bench_rate(&BenchConfig::shipped("shipped"), &input, &mut |_| {
                stream(&exact, 0.0, 0)
            })
        };

        assert_eq!(
            rate(false).cell,
            Some(Tier::new(ModelClass::C1, Effort::Medium))
        );
        assert_eq!(
            rate(true).cell,
            Some(Tier::new(ModelClass::C2, Effort::Medium))
        );
    }

    #[test]
    fn a_class_and_an_effort_take_the_models_place_and_the_shipped_argv_is_otherwise_kept() {
        let mut argv = Vec::new();
        let config = BenchConfig {
            effort: Some(Effort::Low),
            class: ModelClass::C1,
            ..BenchConfig::shipped("shipped")
        };
        let _ = bench_rate(&config, &input(), &mut |call| {
            argv.clone_from(&call.argv);
            String::new()
        });

        let mut expected = rater_argv(&rating_schema());
        assert_eq!(expected[3..6], ["sonnet", "--effort", "high"]);
        expected.splice(
            3..6,
            ["haiku".to_owned(), "--effort".to_owned(), "low".to_owned()],
        );
        assert_eq!(argv, expected);
        // No effort passes no `--effort`.
        let _ = bench_rate(
            &BenchConfig {
                effort: None,
                ..config
            },
            &input(),
            &mut |call| {
                argv.clone_from(&call.argv);
                String::new()
            },
        );
        assert!(!argv.contains(&"--effort".to_owned()), "{argv:?}");
    }

    /// A6: a call the cost cap ended is the rating's end, never a second try.
    #[test]
    fn a_budget_stop_ends_the_bench_rating_with_no_retry() {
        let stop = json!({
            "type": "result", "subtype": "error_max_budget_usd", "is_error": true,
            "total_cost_usd": 1.04
        });
        let rated = bench_rate(&BenchConfig::shipped("shipped"), &input(), &mut |_| {
            format!("{stop}\n")
        });
        assert_eq!(
            (rated.rating, rated.tries, rated.cost_usd),
            (Err("rating stopped at its cost cap".to_owned()), 1, 1.04)
        );
    }
}
