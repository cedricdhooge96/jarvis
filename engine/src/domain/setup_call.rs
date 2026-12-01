//! The setup call (user-flow spec §5.3, fact F6): the one read-only `claude -p` call that fills
//! the [`Gap`]s the detection left in a repository's [`SetupProposal`]. This module owns its
//! [`AgentCall`] ([`setup_call`]: none when there is no gap), the `--json-schema` of the gaps
//! ([`setup_schema`]: only the gaps' keys), its prompt ([`setup_prompt`],
//! `engine/prompts/setup.md`) and the fill of the gap rows from its `structured_output`
//! ([`fill_gaps`]). `work::setup` makes the call.
//!
//! A row the call fills reads `proposed`, the Parts row too once the call gave a part its dev
//! server. A value the rules refuse (a command [`Command::parse`]
//! refuses, a port that is no port) leaves its row as the detection left it ("set this or leave
//! it"), and the reason is listed for the log. A filled dev server's first Worker port is
//! [`WORKER_PORTS_ABOVE`] above its port: the call names only the command and the port.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::cli_agent::{AgentCall, ToolPolicy, UsdCap};
use super::flow::RaterSettings;
use super::ids::RepoName;
use super::repo_setup::{
    Command, DevServer, START_TIMEOUT_DEFAULT_SECS, SetupProposal, SetupRow, SetupSource,
    WORKER_PORTS,
};
use super::routing::{DATA_SENTENCE, FenceId, fenced};
use super::setup_detect::Gap;
use super::template::{TemplateError, fill};

/// The setup call's prompt: `engine/prompts/setup.md`. Its names are `repo`, `facts` and
/// `gaps`.
const SETUP_PROMPT: &str = include_str!("../../prompts/setup.md");

/// How long the setup call may run (F6: 6.7 s).
pub const SETUP_TIMEOUT: Duration = Duration::from_mins(5);

/// The setup call's cost cap (F6: $0.009).
pub const SETUP_BUDGET: UsdCap = UsdCap { cents: 50 };

/// How far above its port a dev server's first Worker port is, when the call proposed the
/// server (as `4100` and `4110`).
pub const WORKER_PORTS_ABOVE: u16 = 10;

/// The schema's key of the whole repository's dev server.
const DEV_SERVER: &str = "devServer";
/// The schema's key of the checks.
const CHECKS: &str = "checks";
/// The schema's key of the parts' dev servers.
const PARTS: &str = "parts";

/// The setup call for `gaps`, on the model and effort of the repository's rater (`settings`),
/// read-only ([`ToolPolicy::read_only`]: `Read`, `Grep`, `Glob`, no shell, no `gh` login),
/// under [`SETUP_BUDGET`]; none when there is no gap. Under the write guard it is the same: it
/// writes nothing.
#[must_use]
pub fn setup_call(settings: &RaterSettings, gaps: &[Gap]) -> Option<AgentCall> {
    (!gaps.is_empty()).then(|| AgentCall {
        class: settings.class,
        effort: Some(settings.effort.effort()),
        schema: Some(setup_schema(gaps)),
        tools: ToolPolicy::read_only(),
        budget: Some(SETUP_BUDGET),
    })
}

/// The `--json-schema` of `gaps`: one object with exactly the gaps' keys, each required:
/// `devServer` (`{command, port}` or null), `checks` (a list of commands), `parts` (one
/// `{path, devServer}` per part).
#[must_use]
pub fn setup_schema(gaps: &[Gap]) -> String {
    let string = json!({ "type": "string" });
    let dev_server = json!({
        "type": ["object", "null"],
        "properties": { "command": string, "port": { "type": "integer" } },
        "required": ["command", "port"],
        "additionalProperties": false,
    });
    let mut properties = Map::new();
    if gaps.contains(&Gap::DevServer) {
        properties.insert(DEV_SERVER.to_owned(), dev_server.clone());
    }
    if gaps.contains(&Gap::Checks) {
        properties.insert(
            CHECKS.to_owned(),
            json!({ "type": "array", "items": string }),
        );
    }
    if gaps.iter().any(|gap| matches!(gap, Gap::PartDevServer(_))) {
        let part = json!({
            "type": "object",
            "properties": { "path": string, "devServer": dev_server },
            "required": ["path", "devServer"],
            "additionalProperties": false,
        });
        properties.insert(PARTS.to_owned(), json!({ "type": "array", "items": part }));
    }
    let required: Vec<Value> = properties.keys().cloned().map(Value::String).collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
    .to_string()
}

/// The prompt of the setup call for `repo`: what the detection found and the folders of the
/// parts with no dev server, as one JSON line in the fence `fence` (repository text: data), and
/// one line per key of [`setup_schema`] saying what it means.
///
/// # Errors
/// The template names a value this does not give (a broken template).
pub(crate) fn setup_prompt(
    repo: &RepoName,
    proposal: &SetupProposal,
    gaps: &[Gap],
    fence: &FenceId,
) -> Result<String, TemplateError> {
    let mut found = serde_json::to_value(&proposal.setup).unwrap_or(Value::Null);
    if let Value::Object(rows) = &mut found {
        rows.retain(|_, value| !value.is_null());
    }
    let parts: Vec<&str> = gaps
        .iter()
        .filter_map(|gap| match gap {
            Gap::PartDevServer(path) => Some(path.as_str()),
            Gap::DevServer | Gap::Checks => None,
        })
        .collect();
    let facts = json!({ "found": found, "partsWithoutDevServer": parts });
    let facts = format!(
        "{DATA_SENTENCE}\n{}",
        fenced(fence.as_str(), &facts.to_string())
    );
    let mut keys = Vec::new();
    if gaps.contains(&Gap::DevServer) {
        keys.push(
            "- `devServer`: `{command, port}`, the command that starts the whole repository's \
             dev server and the port it listens on; null when it has none.",
        );
    }
    if gaps.contains(&Gap::Checks) {
        keys.push(
            "- `checks`: the commands that test, lint or type-check a change, in the order \
             they run; `[]` when there are none.",
        );
    }
    if !parts.is_empty() {
        keys.push(
            "- `parts`: one `{path, devServer}` for each folder of `partsWithoutDevServer`: \
             the dev server of the part in that folder, as `devServer` is; null when it has \
             none.",
        );
    }
    let values: BTreeMap<&str, String> = [
        ("repo", repo.to_string()),
        ("facts", facts),
        ("gaps", keys.join("\n")),
    ]
    .into_iter()
    .collect();
    fill(SETUP_PROMPT, &values)
}

/// `proposal` with its `gaps` filled from the call's `answer`, each filled row `proposed`, and
/// why each value the rules refused was left out. A key that is null, empty or absent fills
/// nothing. The checks are taken whole or not at all: one refused command leaves the row as
/// the detection left it. Checks the call found mean the repository has tests (`noTests`
/// false). A part's dev server fills only a part of `gaps`, and makes the Parts row `proposed`
/// (part of it is the call's).
#[must_use]
pub fn fill_gaps(
    mut proposal: SetupProposal,
    gaps: &[Gap],
    answer: &Value,
) -> (SetupProposal, Vec<String>) {
    let mut refused = Vec::new();
    let Some(answer) = answer.as_object() else {
        refused.push("the answer is no JSON object".to_owned());
        return (proposal, refused);
    };
    if gaps.contains(&Gap::DevServer)
        && let Some(value) = answer.get(DEV_SERVER).filter(|value| !value.is_null())
    {
        match dev_server_of(value) {
            Ok(server) => {
                proposal.setup.dev_server = Some(server);
                proposal
                    .sources
                    .insert(SetupRow::DevServer, SetupSource::Proposed);
            }
            Err(reason) => refused.push(format!("devServer: {reason}")),
        }
    }
    if gaps.contains(&Gap::Checks)
        && let Some(value) = answer.get(CHECKS)
    {
        match checks_of(value) {
            Ok(checks) if checks.is_empty() => {}
            Ok(checks) => {
                proposal.setup.checks = Some(checks);
                proposal
                    .sources
                    .insert(SetupRow::Checks, SetupSource::Proposed);
                proposal.no_tests = false;
                // The call's checks are proposed allow list entries too (P2 Task 5).
                super::setup_detect::propose_allow_list(&mut proposal);
            }
            Err(reason) => refused.push(format!("checks: {reason}")),
        }
    }
    for entry in answer
        .get(PARTS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(path) = entry.get("path").and_then(Value::as_str) else {
            refused.push("parts: an entry has no path".to_owned());
            continue;
        };
        let gap = Gap::PartDevServer(path.to_owned());
        let Some(value) = entry.get(DEV_SERVER).filter(|value| !value.is_null()) else {
            continue;
        };
        let part = proposal
            .setup
            .parts
            .iter_mut()
            .flatten()
            .find(|part| part.path == path && part.dev_server.is_none());
        let Some(part) = part.filter(|_| gaps.contains(&gap)) else {
            refused.push(format!("parts: {path:?} is no part without a dev server"));
            continue;
        };
        match dev_server_of(value) {
            Ok(server) => {
                part.dev_server = Some(server);
                // The row is part guess now: the user checks it (the controller's ruling).
                proposal
                    .sources
                    .insert(SetupRow::Parts, SetupSource::Proposed);
            }
            Err(reason) => refused.push(format!("parts: {path}: {reason}")),
        }
    }
    (proposal, refused)
}

/// A dev server from `{command, port}`: the command [`Command::parse`] takes, a port from 1 up
/// whose Worker ports ([`WORKER_PORTS_ABOVE`] above it, [`WORKER_PORTS`] of them) fit in 16
/// bits.
fn dev_server_of(value: &Value) -> Result<DevServer, String> {
    let text = value
        .get("command")
        .and_then(Value::as_str)
        .ok_or("no command")?;
    let command = Command::parse(text).map_err(|error| format!("{text:?}: {error}"))?;
    let port = value.get("port").and_then(Value::as_u64).ok_or("no port")?;
    let fits = |port: u16| {
        port.checked_add(WORKER_PORTS_ABOVE)
            .and_then(|first| first.checked_add(WORKER_PORTS - 1))
            .map(|_| port)
    };
    let port = u16::try_from(port)
        .ok()
        .filter(|port| *port > 0)
        .and_then(fits)
        .ok_or_else(|| format!("{port} is no port a dev server and its Workers fit above"))?;
    Ok(DevServer {
        command,
        port,
        worker_ports: port + WORKER_PORTS_ABOVE,
        start_timeout_secs: START_TIMEOUT_DEFAULT_SECS,
    })
}

/// Each command of a list of texts, or why the first refused one is refused.
fn checks_of(value: &Value) -> Result<Vec<Command>, String> {
    let list = value.as_array().ok_or("no list")?;
    list.iter()
        .map(|text| {
            let text = text.as_str().ok_or("a check is no text")?;
            Command::parse(text).map_err(|error| format!("{text:?}: {error}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{fill_gaps, setup_call, setup_prompt, setup_schema};
    use crate::domain::RepoName;
    use crate::domain::flow::RaterSettings;
    use crate::domain::repo_setup::{
        Command, DevServer, Part, SetupProposal, SetupRow, SetupSource,
    };
    use crate::domain::routing::FenceId;
    use crate::domain::setup_detect::Gap;

    fn command(text: &str) -> Command {
        Command::parse(text).unwrap()
    }

    /// A proposal with no tests found, and one part `apps/web` with no dev server.
    fn proposal() -> SetupProposal {
        let mut proposal = SetupProposal {
            no_tests: true,
            ..SetupProposal::default()
        };
        proposal.setup.checks = Some(Vec::new());
        proposal
            .sources
            .insert(SetupRow::Checks, SetupSource::Proposed);
        proposal.setup.parts = Some(vec![Part {
            path: "apps/web".to_owned(),
            checks: Vec::new(),
            dev_server: None,
        }]);
        proposal.sources.insert(
            SetupRow::Parts,
            SetupSource::Found {
                file: "package.json".to_owned(),
            },
        );
        proposal
    }

    fn all_gaps() -> Vec<Gap> {
        vec![
            Gap::DevServer,
            Gap::Checks,
            Gap::PartDevServer("apps/web".to_owned()),
        ]
    }

    fn schema_keys(gaps: &[Gap]) -> Vec<String> {
        let schema: Value = serde_json::from_str(&setup_schema(gaps)).unwrap();
        schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|key| key.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn no_gap_is_no_call() {
        assert_eq!(setup_call(&RaterSettings::default(), &[]), None);
    }

    #[test]
    fn the_call_is_the_raters_model_read_only_with_the_gaps_schema() {
        let settings = RaterSettings::default();
        let call = setup_call(&settings, &[Gap::DevServer]).unwrap();
        assert_eq!(call.class, settings.class);
        assert_eq!(call.effort, Some(settings.effort.effort()));
        assert_eq!(call.schema, Some(setup_schema(&[Gap::DevServer])));
        assert_eq!(call.tools, crate::domain::ToolPolicy::read_only());
    }

    #[test]
    fn the_schema_holds_only_the_gaps_keys() {
        assert_eq!(schema_keys(&[Gap::DevServer]), ["devServer"]);
        assert_eq!(schema_keys(&all_gaps()), ["checks", "devServer", "parts"]);
    }

    #[test]
    fn the_prompt_fences_the_facts_and_names_each_gap() {
        let repo = RepoName::new("acme/demo").unwrap();
        let fence = FenceId::from_bytes([7; 8]);
        let mut found = proposal();
        found.setup.install = Some(command("npm ci"));
        let prompt = setup_prompt(&repo, &found, &all_gaps(), &fence).unwrap();
        assert!(prompt.contains("acme/demo"), "{prompt}");
        let line = prompt
            .lines()
            .skip_while(|line| !line.starts_with("<data id=\"0707070707070707\">"))
            .nth(1)
            .unwrap();
        let facts: Value = serde_json::from_str(line).unwrap();
        assert_eq!(facts["found"]["install"], "npm ci");
        assert_eq!(facts["partsWithoutDevServer"], json!(["apps/web"]));
        for key in ["`devServer`", "`checks`", "`parts`"] {
            assert!(prompt.contains(key), "{key}: {prompt}");
        }
        assert!(!prompt.contains("{gaps}"));
    }

    #[test]
    fn the_prompt_names_only_its_gaps() {
        let repo = RepoName::new("acme/demo").unwrap();
        let fence = FenceId::from_bytes([7; 8]);
        let prompt = setup_prompt(&repo, &proposal(), &[Gap::DevServer], &fence).unwrap();
        assert!(prompt.contains("- `devServer`"), "{prompt}");
        assert!(!prompt.contains("- `checks`"), "{prompt}");
        assert!(!prompt.contains("- `parts`"), "{prompt}");
    }

    #[test]
    fn the_answer_fills_each_gap_as_proposed() {
        let answer = json!({
            "devServer": {"command": "npm run dev", "port": 5173},
            "checks": ["npm test"],
            "parts": [{"path": "apps/web", "devServer": {"command": "npm run dev -w apps/web", "port": 4100}}],
        });
        let (filled, refused) = fill_gaps(proposal(), &all_gaps(), &answer);
        assert_eq!(refused, Vec::<String>::new());
        assert_eq!(
            filled.setup.dev_server,
            Some(DevServer {
                command: command("npm run dev"),
                port: 5173,
                worker_ports: 5183,
                start_timeout_secs: crate::domain::repo_setup::START_TIMEOUT_DEFAULT_SECS,
            })
        );
        assert_eq!(
            filled.sources.get(&SetupRow::DevServer),
            Some(&SetupSource::Proposed)
        );
        assert_eq!(filled.setup.checks, Some(vec![command("npm test")]));
        assert!(!filled.no_tests, "the call found tests");
        // The call's checks are proposed allow list entries too, not granted (P2 Task 5).
        let entries = filled.setup.allow_list.as_ref().unwrap();
        assert_eq!(
            (entries[0].text.as_str(), entries[0].granted),
            ("npm test", false)
        );
        let part = &filled.setup.parts.as_ref().unwrap()[0];
        assert_eq!(part.dev_server.as_ref().unwrap().worker_ports, 4110);
        assert_eq!(
            filled.sources.get(&SetupRow::Parts),
            Some(&SetupSource::Proposed),
            "the call's dev server makes the part row a guess"
        );
        assert_eq!(filled.setup.cleared, Vec::<SetupRow>::new());
    }

    #[test]
    fn a_refused_value_leaves_its_row_as_the_detection_left_it() {
        let answer = json!({
            "devServer": {"command": "npm run dev && rm -rf /", "port": 5173},
            "checks": ["npm test", "npm run lint | tee out"],
            "parts": [{"path": "apps/web", "devServer": {"command": "npm run dev", "port": 70000}}],
        });
        let (filled, refused) = fill_gaps(proposal(), &all_gaps(), &answer);
        assert_eq!(filled, proposal());
        assert_eq!(refused.len(), 3, "{refused:?}");
        assert!(refused[0].starts_with("devServer:"), "{refused:?}");
    }

    #[test]
    fn null_and_empty_fill_nothing_and_a_part_not_in_the_gaps_is_refused() {
        let answer = json!({
            "devServer": null,
            "checks": [],
            "parts": [{"path": "apps/api", "devServer": {"command": "npm run dev", "port": 4200}}],
        });
        let (filled, refused) = fill_gaps(proposal(), &all_gaps(), &answer);
        assert_eq!(filled, proposal());
        assert!(filled.no_tests);
        assert_eq!(
            refused,
            ["parts: \"apps/api\" is no part without a dev server"]
        );
    }

    #[test]
    fn a_key_that_is_no_gap_fills_nothing() {
        let answer = json!({"checks": ["npm test"]});
        let (filled, _) = fill_gaps(proposal(), &[Gap::DevServer], &answer);
        assert_eq!(filled, proposal());
    }

    #[test]
    fn a_port_at_the_top_has_no_room_for_its_workers() {
        let answer = json!({"devServer": {"command": "npm run dev", "port": 65530}});
        let (filled, refused) = fill_gaps(proposal(), &[Gap::DevServer], &answer);
        assert_eq!(filled.setup.dev_server, None);
        assert_eq!(refused.len(), 1);
    }
}
