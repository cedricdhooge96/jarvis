//! Test-only constructors the domain's test modules share. Each module keeps its own `now()`,
//! for its dates differ: `at(NOW)`.

use crate::domain::{ItemId, Tier, Timestamp};

/// The Tier `word` names: a cell (`c2/high`), or a word stored before the routing.
pub(crate) fn cell(word: &str) -> Tier {
    word.parse().unwrap()
}

/// The instant `text`.
pub(crate) fn at(text: &str) -> Timestamp {
    Timestamp::new(text).unwrap()
}

/// The Item id `text`.
pub(crate) fn item_id(text: &str) -> ItemId {
    ItemId::new(text).unwrap()
}

/// The Setup rows of the Agents' tests (the old acme-agents profile's): `reviewer-a` reviews,
/// and the board's words named (its cards move). Its flow values are [`agents_flows`].
pub(crate) fn agents_rows() -> serde_json::Value {
    serde_json::json!({
        "reviewers": {"kind": "logins", "logins": ["reviewer-a"]},
        "board": {"words": {"done": "Done", "progress": "In Progress", "review": "In Review",
            "hold": "On Hold"}, "fields": []}
    })
}

/// The flow values of the Agents' tests ([`set_flows`]): a hand-off rule (Research's R1) and
/// the design check on `acme-ui`.
pub(crate) fn agents_flows() -> serde_json::Value {
    serde_json::json!({
        "handOff": "Hand the issue to the payments team with the cause, its file and line, and the probe that proves it.",
        "design": {"check": true, "system": "acme-ui"}
    })
}

/// `inbox` with the Agents' tests' flow values ([`agents_flows`]) set for every repository the
/// tests name.
pub(crate) fn agents_inbox(
    inbox: &std::collections::BTreeMap<crate::domain::InboxId, crate::domain::InboxDoc>,
) -> std::collections::BTreeMap<crate::domain::InboxId, crate::domain::InboxDoc> {
    let mut inbox = inbox.clone();
    for repo in crate::domain::setup_card::examples::REPOS {
        set_flows(&mut inbox, repo, agents_flows());
    }
    inbox
}

/// The rows of the dev-server tests: `node server.mjs` on port 4100, its Workers' ports from
/// `worker_ports`.
pub(crate) fn dev_rows(worker_ports: u16) -> serde_json::Value {
    serde_json::json!({
        "devServer": {"command": "node server.mjs", "port": 4100, "workerPorts": worker_ports}
    })
}

/// `a`'s rows with `b`'s over them.
pub(crate) fn merged(a: serde_json::Value, b: serde_json::Value) -> serde_json::Value {
    let mut rows = a;
    if let (Some(rows), serde_json::Value::Object(over)) = (rows.as_object_mut(), b) {
        rows.extend(over);
    }
    rows
}

/// `state` with acme/demo's Setup confirmed on `rows`.
pub(crate) fn with_rows(
    state: &crate::domain::HudState,
    rows: serde_json::Value,
) -> crate::domain::HudState {
    let mut state = state.clone();
    set_up(&mut state, "acme/demo", rows);
    state
}

/// The Setup of a repository confirmed on `rows` (a `RepoSetup` in its wire form), as
/// `repo_setup::setup_of` reads it.
pub(crate) fn setup_with(rows: serde_json::Value) -> crate::domain::repo_setup::ResolvedSetup {
    let mut state: crate::domain::HudState =
        serde_json::from_value(serde_json::json!({"run": null, "items": {}, "questions": {}}))
            .unwrap();
    set_up(&mut state, "acme/demo", rows);
    crate::domain::repo_setup::setup_of(&state, &std::collections::BTreeMap::new(), "acme/demo")
}

/// The Setup rows and repository settings that moved into the flows in user-flow P4.
const MOVED: [&str; 16] = [
    "mergeMethod",
    "mergeAsk",
    "planWhen",
    "cherryPick",
    "design",
    "handOff",
    "instructions",
    "review",
    "conflict",
    "otherPRs",
    "missingApprovals",
    "cherryPickMerge",
    "raterClass",
    "raterEffort",
    "raterAccess",
    "raterAccessTrusted",
];

/// The id of the tests' `flows` doc of `repo` ([`set_flows`]).
fn flows_id(repo: &str) -> crate::domain::InboxId {
    crate::domain::InboxId::new(format!(
        "1793500000000-flows-{}",
        repo.replacen('/', "--", 1)
    ))
    .unwrap()
}

/// `inbox` with `repo`'s flows set as the schema 8 values `values` said them (the Setup's moved
/// rows and the repository settings by their wire names, `flow::moved`): one taken `flows` doc
/// of `repo`, its values over the ones an earlier call set (kept in its note, as JSON).
pub(crate) fn set_flows(
    inbox: &mut std::collections::BTreeMap<crate::domain::InboxId, crate::domain::InboxDoc>,
    repo: &str,
    values: serde_json::Value,
) {
    use crate::domain::flow::moved::{Moved, layer_of};
    let id = flows_id(repo);
    let before = match inbox.get(&id) {
        Some(crate::domain::InboxDoc::Flows {
            note: Some(note), ..
        }) => serde_json::from_str(note).unwrap(),
        _ => serde_json::json!({}),
    };
    let all = merged(before, values);
    let moved = Moved::read(
        &|name| all.get(name).cloned(),
        &|name| all.get(name).cloned(),
        &|_| None,
    );
    let doc = crate::domain::InboxDoc::Flows {
        repo: repo.to_owned(),
        layer: Box::new(layer_of(&moved)),
        restores: None,
        imported: false,
        via: None,
        at: at("2026-11-01T09:00:00.000Z"),
        done_at: Some(at("2026-11-01T09:00:00.000Z")),
        note: Some(all.to_string()),
    };
    inbox.insert(id, doc);
}

/// The flow `repo`'s Items read under `values` ([`set_flows`]): its Feature.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the tests pass a `json!` literal, which reads best by value"
)]
pub(crate) fn flow_with(values: serde_json::Value) -> crate::domain::flow::ResolvedFlow {
    crate::domain::flow::moved::flow_of_rows(&values)
}

/// `state` with `repo` connected and its Setup confirmed on `rows` (a `RepoSetup` in its wire
/// form, each row `proposed`): the rules read those rows over the defaults. A row that moved
/// into a flow (user-flow P4) goes through [`set_flows`] instead.
pub(crate) fn set_up(state: &mut crate::domain::HudState, repo: &str, rows: serde_json::Value) {
    use crate::domain::repo_setup::{RepoEntry, RepoSetup, SetupProposal, SetupState};
    if let Some(moved) = MOVED.iter().find(|row| rows.get(**row).is_some()) {
        panic!("{moved} moved into the flows: set it with examples::set_flows");
    }
    let setup: RepoSetup = serde_json::from_value(rows).unwrap();
    let proposal = SetupProposal {
        setup,
        ..SetupProposal::default()
    };
    state.repos.insert(
        crate::domain::RepoName::new(repo).unwrap(),
        RepoEntry {
            state: SetupState::Confirmed,
            proposal: Some(proposal),
            connected_at: at("2026-11-01T09:00:00.000Z"),
            failed: None,
            by_setup_doc: false,
            access: None,
        },
    );
}

/// The rule text of every file of `engine/src/domain` (its subfolders too) but those under a
/// `tests` folder or named `tests.rs`, each without its `#[cfg(test)]` modules ([`rule_text`]):
/// `(path relative to the folder, text)`. The scans of the Global Constraints read it.
pub(crate) fn domain_rule_texts() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/domain");
    let mut folders = vec![root.clone()];
    let mut texts = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "tests" {
                    folders.push(path);
                }
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") || name == "tests.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let rules = rule_text(&text);
            let relative = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            texts.push((relative, rules));
        }
    }
    texts.sort();
    texts
}

/// `text` (a file of Rust) without its top-level `#[cfg(test)]` modules: each `#[cfg(test)]`
/// line followed by `mod <name>;` goes with that line, and one followed by `mod <name> {` goes
/// up to its closing `}` at the start of a line (as rustfmt writes a top-level item). The rules
/// after a test module stay.
pub(crate) fn rule_text(text: &str) -> String {
    let mut kept = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let opens = line == "#[cfg(test)]"
            && lines.peek().is_some_and(|next| {
                next.starts_with("mod ") || next.starts_with("pub(crate) mod ")
            });
        if !opens {
            kept.push(line);
            continue;
        }
        let Some(head) = lines.next() else { break };
        if head.ends_with(';') {
            continue;
        }
        // rustfmt's form is assumed: a top-level module's body is indented, so the first line
        // that is exactly `}` closes it (a one-line `mod tests { … }` would swallow what follows).
        for body in lines.by_ref() {
            if body == "}" {
                break;
            }
        }
    }
    kept.join("\n")
}

#[test]
fn a_rule_after_a_test_module_is_rule_text() {
    let text = "const A: &str = \"a\";\n#[cfg(test)]\nmod tests {\n    const T: &str = \"t\";\n    fn f() {\n    }\n}\n\nconst B: &str = \"b\";\n#[cfg(test)]\nmod more;\nconst C: &str = \"c\";\n";
    let rules = rule_text(text);
    assert_eq!(
        rules,
        "const A: &str = \"a\";\n\nconst B: &str = \"b\";\nconst C: &str = \"c\";"
    );
}

/// The batch of `fixtures/samples/batch.json` as batch `run` (the batch a store of schema 7
/// held, whose start cards are `run-<k>`), open and begun before anything a test holds, put in
/// `state`'s workspace as its live batch, with each Item it holds but a request-born one.
pub(crate) fn put_batch(state: &mut crate::domain::HudState) -> &mut crate::domain::Batch {
    let mut batch: crate::domain::Batch =
        serde_json::from_str(include_str!("../../../fixtures/samples/batch.json")).unwrap();
    let id = crate::domain::BatchId::new("run").unwrap();
    batch.id = id.clone();
    // The batch began before anything a test holds.
    batch.began_at = 0;
    // The Items the state holds are the batch's (a request-born one stays loose).
    for item in state.items.values_mut() {
        if item.batch.is_none() && item.source != crate::domain::carry::FROM_THE_HUD {
            item.batch = Some(id.clone());
        }
    }
    state.workspace.batches.insert(id, batch);
    state.workspace.last_mut().unwrap()
}

/// The hold of a start in [`put_batch`]'s batch while it runs `agents` agents at once (P3
/// Task 7): `waits: My iteration in acme/6 runs <n> agents at once`.
pub(crate) fn batch_full(agents: u8) -> crate::domain::dispatch::Held {
    crate::domain::dispatch::Held::Batch {
        name: "My iteration in acme/6".to_owned(),
        agents,
    }
}
