//! Schema 8 to 9 (user-flow P4 Task 1, the plan's migration table), on the stored JSON before
//! the typed read, then on the typed state ([`flows_after_p4`]).
//!
//! - The Setup's step-shaped rows (a repository's newest taken `repoSetup` doc over its
//!   confirmed proposal: `mergeMethod`, `mergeAsk`, `planWhen`, `cherryPick`, `design`,
//!   `instructions`, `review`), the newest taken `repoSettings` doc's `conflict`, `otherPRs`,
//!   `missingApprovals`, `cherryPickMerge` and rater values, the hand-off rule's text and the
//!   store's skill overrides (each the bundled skill's whole text with them, [`old_text`])
//!   become one taken `flows` doc of the repository
//!   (`migrated-flows-<owner>--<name>`), each value in its step of each built-in code flow (the
//!   rater's in the shared step 2, the hand-off text in Research's R1), only where it differs
//!   from the built-in flow. The moved keys leave every doc and proposal; `prGate` and
//!   `filesToCopy`'s place stay as the table says (dropped; a Setup row).
//! - Each Item's `track` becomes its `flow` (`standard` → Feature, `hand-off` → Research, D5);
//!   a rating's `track` and `trackReason` go (D4).
//! - The `skills` key goes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::domain::flow::moved::{Moved, layer_of};
use crate::domain::flow::{self, FlowLayer};
use crate::domain::prompt::PromptStep;
use crate::domain::research::HAND_OFF_IS_RESEARCH;
use crate::domain::{Class, FlowId, HudState, InboxDoc, InboxId, RepoName, Timestamp};

/// The Setup rows that moved into their steps.
const MOVED_ROWS: [&str; 8] = [
    "mergeMethod",
    "mergeAsk",
    "planWhen",
    "cherryPick",
    "design",
    "handOff",
    "instructions",
    "review",
];

/// The repository settings that moved into their steps, and `prGate`, which went.
const MOVED_SETTINGS: [&str; 9] = [
    "conflict",
    "otherPRs",
    "missingApprovals",
    "prGate",
    "cherryPickMerge",
    "raterClass",
    "raterEffort",
    "raterAccess",
    "raterAccessTrusted",
];

/// The id of the `flows` doc the migration writes for `repo` (`owner/name`).
#[must_use]
pub(super) fn migrated_doc_id(repo: &str) -> String {
    format!("migrated-flows-{}", repo.replacen('/', "--", 1))
}

/// The store `Value` of schema 8 (or an older one migrated to 8) as schema 9.
pub(crate) fn migrate_p4(mut store: Value) -> Value {
    let Value::Object(fields) = &mut store else {
        return store;
    };
    // The `skills` map names repositories too (an override outlived its batch unseen), so the
    // repositories are read before the map goes.
    let repos = repos_of(fields);
    let skills = fields.remove("skills");
    let mut docs = Vec::new();
    for repo in &repos {
        if let Some(doc) = flows_doc(fields, repo, skills.as_ref()) {
            docs.push((migrated_doc_id(repo), doc));
        }
    }
    strip_moved(fields);
    if let Some(Value::Object(inbox)) = fields.get_mut("inbox") {
        for (id, doc) in docs {
            inbox.insert(id, doc);
        }
    }
    if let Some(Value::Object(items)) = fields.get_mut("hud").and_then(|hud| hud.get_mut("items")) {
        for item in items.values_mut() {
            track_to_flow(item);
        }
    }
    if let Some(hud) = fields.get_mut("hud") {
        read_report_work(hud);
    }
    fields.insert(
        "schema".to_owned(),
        Value::from(super::SCHEMA_BEFORE_FIRST_LAUNCH),
    );
    tracing::info!(
        repos = repos.len(),
        "store.json of schema 8 read as schema 9: the step-shaped Setup rows, the repository settings and the skills moved into the flows"
    );
    store
}

/// Each stored piece of work `readHandOff` under `value` (work the pause, the usage hold or an
/// Ask me card held) as `readReport`, its name since P4 Task 7: the same read of the issue's
/// comments, now for the Research report's marker.
fn read_report_work(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            if fields.get("work").and_then(Value::as_str) == Some("readHandOff") {
                fields.insert("work".to_owned(), Value::from("readReport"));
            }
            fields.values_mut().for_each(read_report_work);
        }
        Value::Array(values) => values.iter_mut().for_each(read_report_work),
        _ => {}
    }
}

/// Every repository the store names: connected ones, ones a `repoSetup` or `repoSettings` doc
/// names, and ones the `skills` map holds.
fn repos_of(fields: &Map<String, Value>) -> Vec<String> {
    let mut repos: Vec<String> = Vec::new();
    let mut add = |repo: &str| {
        if !repos.iter().any(|known| known == repo) && RepoName::new(repo).is_ok() {
            repos.push(repo.to_owned());
        }
    };
    if let Some(Value::Object(known)) = fields.get("hud").and_then(|hud| hud.get("repos")) {
        known.keys().for_each(|repo| add(repo));
    }
    if let Some(Value::Object(inbox)) = fields.get("inbox") {
        for doc in inbox.values() {
            let kind = doc.get("kind").and_then(Value::as_str);
            if matches!(kind, Some("repoSetup" | "repoSettings"))
                && let Some(repo) = doc.get("repo").and_then(Value::as_str)
            {
                add(repo);
            }
        }
    }
    if let Some(Value::Object(skills)) = fields.get("skills") {
        skills.keys().for_each(|repo| add(repo));
    }
    repos.sort();
    repos
}

/// The newest taken doc of `kind` for `repo` in `inbox`, by the engine's taking order
/// (`doneAt`, then `at`, then the id; the instants are of one form, so their text orders them).
fn newest_taken<'a>(inbox: &'a Map<String, Value>, kind: &str, repo: &str) -> Option<&'a Value> {
    inbox
        .iter()
        .filter(|(_, doc)| {
            doc.get("kind").and_then(Value::as_str) == Some(kind)
                && doc.get("repo").and_then(Value::as_str) == Some(repo)
                && doc.get("doneAt").is_some_and(|done| !done.is_null())
        })
        .max_by_key(|(id, doc)| {
            let text = |key: &str| doc.get(key).and_then(Value::as_str).unwrap_or_default();
            (text("doneAt"), text("at"), id.as_str())
        })
        .map(|(_, doc)| doc)
}

/// The value of the moved Setup row `row` of `repo`: the newest taken doc's (a row it clears
/// reads as `null`), else the confirmed proposal's; none when neither sets it.
fn moved_row(doc: Option<&Value>, proposal: Option<&Value>, row: &str) -> Option<Value> {
    if let Some(rows) = doc.and_then(|doc| doc.get("rows")) {
        if let Some(value) = rows.get(row).filter(|value| !value.is_null()) {
            return Some(value.clone());
        }
        let cleared = rows
            .get("cleared")
            .and_then(Value::as_array)
            .is_some_and(|cleared| cleared.iter().any(|named| named.as_str() == Some(row)));
        if cleared {
            return Some(Value::Null);
        }
    }
    proposal
        .and_then(|proposal| proposal.get(row))
        .filter(|value| !value.is_null())
        .cloned()
}

/// The name an old store gave the bundled text of `step` (`skills[repo][<name>]`), for the
/// three steps that had one.
fn old_name(step: PromptStep) -> Option<&'static str> {
    match step {
        PromptStep::Rate => Some("rate-issue"),
        PromptStep::Plan => Some("plan-item"),
        PromptStep::PlanReviewer => Some("review-plan"),
        _ => None,
    }
}

/// The file an old store's override of a bundled text's head was set as.
const OLD_HEAD: &str = "SKILL.md";

/// The lead of a reference's heading in the built-in texts (`rate.md`).
const REFERENCE_LEAD: &str = "\n## references/";

/// The whole text the overrides of `step`'s bundled text in `skills` give (D15): as the engine
/// sent it before P4, the override's head (`SKILL.md` without its frontmatter) or the built-in
/// one, then each reference under its `## references/<file>` heading, the override's or the
/// built-in one (the built-in text holds them in that shape). An override of a file the text
/// no longer has is left out, as it was. None without an override.
fn old_text(skills: Option<&Value>, step: PromptStep) -> Option<String> {
    let files: BTreeMap<String, String> =
        serde_json::from_value(skills?.get(old_name(step)?)?.clone()).ok()?;
    if files.is_empty() {
        return None;
    }
    let built_in = step.built_in_text();
    let mut parts = built_in.split(REFERENCE_LEAD);
    let head = parts.next().unwrap_or_default();
    let head = files
        .get(OLD_HEAD)
        .map_or(head, |text| without_frontmatter(text));
    let mut text = format!("{}\n", head.trim());
    for part in parts {
        let (name, body) = part.split_once('\n').unwrap_or((part, ""));
        let file = format!("references/{name}");
        let body = files.get(&file).map_or(body, String::as_str);
        let _ = write!(text, "\n## {file}\n\n{}\n", body.trim());
    }
    Some(text)
}

/// `text` without its frontmatter: the block between a first line `---` (after a byte order
/// mark) and the next line `---`; all of it without one (an old override's `SKILL.md` was
/// checked to have one).
fn without_frontmatter(text: &str) -> &str {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let is_rule = |line: &str| line.trim_end_matches(['\n', '\r']) == "---";
    if !lines.next().is_some_and(is_rule) {
        return text;
    }
    let mut offset = text.find('\n').map_or(text.len(), |at| at + 1);
    for line in lines {
        offset += line.len();
        if is_rule(line) {
            return text.get(offset..).unwrap_or_default();
        }
    }
    text
}

/// The `flows` doc of `repo` the stored values make; none when nothing moved.
fn flows_doc(fields: &Map<String, Value>, repo: &str, skills: Option<&Value>) -> Option<Value> {
    let empty = Map::new();
    let inbox = fields
        .get("inbox")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let entry = fields
        .get("hud")
        .and_then(|hud| hud.get("repos"))
        .and_then(|repos| repos.get(repo));
    let proposal = entry
        .filter(|entry| entry.get("state").and_then(Value::as_str) == Some("confirmed"))
        .and_then(|entry| entry.get("proposal"))
        .and_then(|proposal| proposal.get("setup"));
    let setup_doc = newest_taken(inbox, "repoSetup", repo);
    let settings_doc = newest_taken(inbox, "repoSettings", repo);
    let setting = |name: &str| settings_doc.and_then(|doc| doc.get(name));
    let repo_skills = skills.and_then(|skills| skills.get(repo));
    let moved = Moved::read(
        &|name| moved_row(setup_doc, proposal, name),
        &|name| setting(name).cloned(),
        &|step| old_text(repo_skills, step),
    );
    let layer = layer_of(&moved);
    if layer == FlowLayer::default() {
        return None;
    }
    // Its `at` and `doneAt` are the newest source doc's; with none, the repository's connection.
    let at = [setup_doc, settings_doc]
        .into_iter()
        .flatten()
        .filter_map(|doc| doc.get("doneAt").and_then(Value::as_str))
        .max()
        .map(str::to_owned)
        .or_else(|| {
            entry
                .and_then(|entry| entry.get("connectedAt"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| Timestamp::from_epoch_millis(0).as_str().to_owned());
    // The moved rows are stripped whatever comes back, so a doc that cannot be made is a loss:
    // say so rather than lose it silently.
    let doc = Timestamp::new(at.clone()).ok().and_then(|at_ts| {
        serde_json::to_value(InboxDoc::Flows {
            repo: repo.to_owned(),
            layer: Box::new(layer),
            restores: None,
            imported: false,
            via: None,
            at: at_ts,
            done_at: Timestamp::new(at.clone()).ok(),
            note: None,
        })
        .ok()
    });
    if doc.is_none() {
        tracing::warn!(
            repo,
            at,
            "store.json of schema 8: the moved values of this repository made no flows doc and are lost"
        );
    }
    doc
}

/// Final review M8: a `repoSetup` or `repoSettings` doc not taken at the upgrade loses its moved
/// values (only taken docs make the flows doc): a warning names it, so the loss is not hidden.
fn warn_untaken_loss(id: &str, doc: &Value) {
    if doc.get("doneAt").is_some_and(|done| !done.is_null()) {
        return;
    }
    let lost: Vec<&str> = match doc.get("kind").and_then(Value::as_str) {
        Some("repoSetup") => doc
            .get("rows")
            .and_then(Value::as_object)
            .map(|rows| {
                MOVED_ROWS
                    .iter()
                    .copied()
                    .filter(|row| rows.contains_key(*row))
                    .collect()
            })
            .unwrap_or_default(),
        Some("repoSettings") => MOVED_SETTINGS
            .iter()
            .copied()
            .filter(|key| doc.get(*key).is_some())
            .collect(),
        _ => Vec::new(),
    };
    if !lost.is_empty() {
        tracing::warn!(
            doc = id,
            values = lost.join(", "),
            "store.json of schema 8: a doc not taken at the upgrade loses its moved values"
        );
    }
}

/// Every stored doc and proposal without the moved Setup rows and repository settings.
fn strip_moved(fields: &mut Map<String, Value>) {
    let strip_rows = |rows: &mut Value| {
        if let Value::Object(rows) = rows {
            for row in MOVED_ROWS {
                rows.remove(row);
            }
            if let Some(Value::Array(cleared)) = rows.get_mut("cleared") {
                cleared.retain(|named| {
                    !named
                        .as_str()
                        .is_some_and(|named| MOVED_ROWS.contains(&named))
                });
            }
        }
    };
    if let Some(Value::Object(inbox)) = fields.get_mut("inbox") {
        for (id, doc) in inbox.iter_mut() {
            warn_untaken_loss(id, doc);
            match doc.get("kind").and_then(Value::as_str) {
                Some("repoSetup") => {
                    if let Some(rows) = doc.get_mut("rows") {
                        strip_rows(rows);
                    }
                }
                Some("repoSettings") => {
                    if let Value::Object(doc) = doc {
                        for key in MOVED_SETTINGS {
                            doc.remove(key);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(Value::Object(repos)) = fields.get_mut("hud").and_then(|hud| hud.get_mut("repos")) {
        for entry in repos.values_mut() {
            if let Some(proposal) = entry.get_mut("proposal").filter(|value| !value.is_null()) {
                if let Some(setup) = proposal.get_mut("setup") {
                    strip_rows(setup);
                }
                if let Some(Value::Object(sources)) = proposal.get_mut("sources") {
                    for row in MOVED_ROWS {
                        sources.remove(row);
                    }
                }
            }
        }
    }
}

/// An Item's `track` as its `flow` (`hand-off` → Research, any other → Feature); its rating's
/// `track` and `trackReason` go.
fn track_to_flow(item: &mut Value) {
    let Value::Object(item) = item else {
        return;
    };
    if let Some(track) = item.remove("track") {
        let flow = if track.as_str() == Some("hand-off") {
            "research"
        } else {
            "feature"
        };
        item.entry("flow".to_owned())
            .or_insert_with(|| Value::from(flow));
    }
    if let Some(Value::Object(rating)) = item.get_mut("rating") {
        rating.remove("track");
        rating.remove("trackReason");
    }
}

/// The typed half of schema 9 (the plan's table, its Item rows): an Item past its first start
/// (it has a step) on Feature keeps the migrated repository's Feature as its `flowRun` (D3); a
/// Research Item (a hand-off one) whose cause Agent runs is blocked, "hand-off is now Research",
/// and its Agent is stopped by the first commit (`research::migrated_stops`); RETRY starts it as
/// Research.
pub(super) fn flows_after_p4(hud: &mut HudState, inbox: &BTreeMap<InboxId, InboxDoc>) {
    let state = hud.clone();
    for item in hud.items.values_mut() {
        let flow = item.flow.clone().unwrap_or_else(FlowId::feature);
        if flow == FlowId::research() {
            let cause = item.worker.as_ref().is_some_and(|worker| {
                worker.state.is_live() && worker.role == Some(crate::domain::worker::Role::Cause)
            });
            if cause {
                item.class = Class::Blocked;
                item.next = Some(HAND_OFF_IS_RESEARCH.to_owned());
            }
            continue;
        }
        if item.step.is_some() && item.flow_run.is_none() {
            item.flow_run = Some(std::sync::Arc::new(flow::flow_of(
                &state, inbox, &item.repo, &flow,
            )));
        }
    }
}

#[cfg(test)]
mod tests;
