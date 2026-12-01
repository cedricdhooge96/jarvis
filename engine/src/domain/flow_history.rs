//! A repository's flow History and Compare with default (user-flow P4 Task 12, D1): each taken
//! `flows` doc is a saved version (the inbox keeps every doc), listed newest first with its
//! changes; Compare lists each value of a flow that differs from the built-in flow.
//!
//! A version's changes are against the version before it (the oldest against the built-in
//! flows), each flow resolved over the built-in flows alone, so a version reads the same
//! whatever My defaults say now; its time is when Jarvis took the doc, and its `by` is the
//! paired device the gateway stamped on the doc (`via`), else `desktop`. The changes are `flow_file`'s
//! [`FlowChange`]s, with the same keys and words. A Revoke of a paired device (issue #10
//! follow-up, `remote_edit::revocation`) says so in `by`: the desktop version that undid the
//! device's changes, and a device's version it left as it stands, changed again since.

use std::collections::BTreeMap;

use super::flow::{Flow, FlowChange, FlowLayer, FlowVersion, ResolvedFlow};
use super::flow_file;
use super::ids::{InboxId, RepoName};
use super::inbox::InboxDoc;
use super::remote_edit::{RemoteChange, Undo};

/// Who saved a version the gateway stamped no device on: the desktop.
const BY_DESKTOP: &str = "desktop";

/// Each saved version of `repo`'s flows (each taken `flows` doc), newest first, with its
/// changes against the version before it; `changes`, the paired devices' kept changes, say
/// which versions a Revoke wrote or left.
#[must_use]
pub fn versions(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    changes: &[RemoteChange],
) -> Vec<FlowVersion> {
    let mut saved: Vec<_> = inbox
        .iter()
        .filter(|(_, doc)| doc.done_at().is_some())
        .filter_map(|(id, doc)| match doc {
            InboxDoc::Flows {
                repo: named,
                layer,
                via,
                ..
            } if named == repo.as_str() => Some((doc.taking_order(id), id, doc, &**layer, via)),
            _ => None,
        })
        .collect();
    saved.sort_by(|left, right| left.0.cmp(&right.0));
    let built_in = FlowLayer::default();
    let mut before = &built_in;
    let mut listed = Vec::with_capacity(saved.len());
    for (_, id, doc, layer, via) in saved {
        let by = via
            .as_ref()
            .map_or_else(|| BY_DESKTOP.to_owned(), ToString::to_string);
        listed.push(FlowVersion {
            doc: id.clone(),
            at: doc.done_at().unwrap_or_else(|| doc.at()).clone(),
            by: revoke_words(id, by, changes),
            changes: flow_file::layer_changes(before, layer),
        });
        before = layer;
    }
    listed.reverse();
    listed
}

/// `by` with what a Revoke made of version `doc`: "desktop · undid Pixel's changes on
/// Revoke" for the version that undid them, "Pixel · kept on Revoke: changed again since" for a
/// device's version a Revoke left; `by` alone otherwise.
fn revoke_words(doc: &InboxId, by: String, changes: &[RemoteChange]) -> String {
    if let Some(change) = changes
        .iter()
        .find(|change| matches!(&change.undo, Some(Undo::Undone { by: undid }) if undid == doc))
    {
        return format!("{by} · undid {}'s changes on Revoke", change.name);
    }
    if changes
        .iter()
        .any(|change| change.doc == *doc && change.undo == Some(Undo::ChangedSince))
    {
        return format!("{by} · kept on Revoke: changed again since");
    }
    by
}

/// Each value of `flow` that differs from `built_in` (the built-in flow of its kind), in the
/// flow's step order: its steps' values and its own steps, not its name.
#[must_use]
pub fn compare(flow: &ResolvedFlow, built_in: &Flow) -> Vec<FlowChange> {
    flow_file::flow_differences(flow, built_in)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::flow::{FlowId, FlowLayer, FlowSource, StepKey, built_in, resolve};
    use crate::domain::flow_step::BuiltInStep;

    fn taken(fields: &Value, at: &str, done_at: Option<&str>) -> InboxDoc {
        let mut doc = fields.clone();
        doc["at"] = json!(at);
        doc["doneAt"] = json!(done_at);
        doc["note"] = Value::Null;
        serde_json::from_value(doc).unwrap()
    }

    fn flows_doc(repo: &str, layer: &Value, at: &str, done_at: Option<&str>) -> InboxDoc {
        taken(
            &json!({"kind": "flows", "repo": repo, "layer": layer}),
            at,
            done_at,
        )
    }

    fn change(
        key: &str,
        step: Option<StepKey>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> FlowChange {
        FlowChange {
            key: key.to_owned(),
            step,
            from: from.map(str::to_owned),
            to: to.map(str::to_owned),
        }
    }

    fn built(id: &str) -> Flow {
        built_in()
            .into_iter()
            .find(|flow| flow.id.as_str() == id)
            .unwrap()
    }

    /// Two taken versions of acme/demo (ids against their order), one waiting, one of another
    /// repository, and My defaults.
    fn history_inbox() -> BTreeMap<InboxId, InboxDoc> {
        let first = json!({"flows": {"feature": {"steps": {"qa": {"on": false}}}}});
        let second = json!({
            "shared": {"options": {
                "kind": "rate",
                "model": {"class": "c3", "effort": "high"},
                "access": "github",
                "trusted": false
            }},
            "flows": {"feature": {"steps": {"qa": {"on": false}, "checks": {"ifFails": "retry"}}}}
        });
        [
            (
                "z-first",
                flows_doc(
                    "acme/demo",
                    &first,
                    "2026-11-22T09:00:00.000Z",
                    Some("2026-11-22T09:00:01.000Z"),
                ),
            ),
            (
                "a-second",
                flows_doc(
                    "acme/demo",
                    &second,
                    "2026-11-22T10:00:00.000Z",
                    Some("2026-11-22T10:00:01.000Z"),
                ),
            ),
            (
                "c-waiting",
                flows_doc("acme/demo", &json!({}), "2026-11-22T11:00:00.000Z", None),
            ),
            (
                "d-other",
                flows_doc(
                    "acme/other",
                    &first,
                    "2026-11-22T12:00:00.000Z",
                    Some("2026-11-22T12:00:01.000Z"),
                ),
            ),
            (
                "e-defaults",
                taken(
                    &json!({"kind": "myDefaults"}),
                    "2026-11-22T12:30:00.000Z",
                    Some("2026-11-22T12:30:01.000Z"),
                ),
            ),
        ]
        .into_iter()
        .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
        .collect()
    }

    #[test]
    fn versions_list_each_taken_doc_newest_first() {
        let inbox = history_inbox();
        let repo = RepoName::new("acme/demo").unwrap();
        let listed = versions(&inbox, &repo, &[]);
        let docs: Vec<&str> = listed.iter().map(|version| version.doc.as_str()).collect();
        assert_eq!(
            docs,
            ["a-second", "z-first"],
            "taken docs of the repository, newest first"
        );
        assert_eq!(
            listed[0].at.as_str(),
            "2026-11-22T10:00:01.000Z",
            "when it was saved"
        );
        assert_eq!(listed[0].by, "desktop");
        let rate = Some(StepKey::BuiltIn(BuiltInStep::Rate));
        assert_eq!(
            listed[0].changes,
            [
                change(
                    "shared.rate.options.access",
                    rate.clone(),
                    Some("facts"),
                    Some("github")
                ),
                change(
                    "shared.rate.options.model",
                    rate,
                    Some("c2 high"),
                    Some("c3 high")
                ),
                change(
                    "feature.checks.ifFails",
                    Some(StepKey::BuiltIn(BuiltInStep::Checks)),
                    Some("stop"),
                    Some("retry")
                ),
            ],
            "against the version before it; step 2 once, for every flow"
        );
        assert_eq!(
            listed[1].changes,
            [change(
                "feature.qa.on",
                Some(StepKey::BuiltIn(BuiltInStep::Qa)),
                Some("on"),
                Some("off")
            )],
            "the first version against the built-in flows"
        );
        assert_eq!(
            versions(&inbox, &RepoName::new("acme/none").unwrap(), &[]),
            Vec::<FlowVersion>::new()
        );
    }

    /// Issue #10 follow-up: History says which version a Revoke wrote, and which device's
    /// version it left as it stands.
    #[test]
    fn a_revoke_says_so_in_the_history() {
        let inbox = history_inbox();
        let repo = RepoName::new("acme/demo").unwrap();
        let change = |doc: &str, undo: Undo| {
            let mut change = crate::domain::remote_edit::WhatRuns::default().change(
                InboxId::new(doc).unwrap(),
                crate::domain::DeviceId::new("0123456789abcdef").unwrap(),
                crate::domain::DeviceName::new("Pixel").unwrap(),
                Some("acme/demo".to_owned()),
                serde_json::from_value(json!("2026-11-22T09:00:00.000Z")).unwrap(),
            );
            change.undo = Some(undo);
            change
        };
        let changes = [
            change(
                "x-device",
                Undo::Undone {
                    by: InboxId::new("a-second").unwrap(),
                },
            ),
            change("z-first", Undo::ChangedSince),
        ];
        let listed = versions(&inbox, &repo, &changes);
        let by: Vec<&str> = listed.iter().map(|version| version.by.as_str()).collect();
        assert_eq!(
            by,
            [
                "desktop · undid Pixel's changes on Revoke",
                "desktop · kept on Revoke: changed again since"
            ]
        );
    }

    #[test]
    fn compare_lists_each_value_not_default() {
        let layer: FlowLayer = serde_json::from_value(json!({
            "flows": {
                "feature": {
                    "steps": {
                        "qa": {"on": false},
                        "implement": {"instructions": "Keep it small.", "prompt": "Your own prompt."},
                        "review": {"decides": "automatic", "ifFails": "skip"}
                    },
                    "own": [{
                        "id": "o1",
                        "point": "afterImplement",
                        "kind": {"kind": "command", "command": "npm run lint"},
                        "name": "Lint",
                        "settings": {
                            "on": true,
                            "decides": "automatic",
                            "runWhen": {"kind": "always"},
                            "ifFails": "stop",
                            "options": {"kind": "none"}
                        }
                    }]
                },
                "f1": {"name": "Docs only", "kind": "code", "steps": {"merge": {"decides": "automatic"}}}
            }
        }))
        .unwrap();
        let layers = [(FlowSource::SetHere, &layer)];
        let feature = resolve(&FlowId::feature(), &layers).unwrap();
        let implement = Some(StepKey::BuiltIn(BuiltInStep::Implement));
        assert_eq!(
            compare(&feature, &built("feature")),
            [
                change(
                    "feature.implement.instructions",
                    implement.clone(),
                    None,
                    Some("Keep it small.")
                ),
                change("feature.implement.prompt", implement, None, Some("set")),
                change(
                    "feature.own",
                    Some(StepKey::Own(
                        crate::domain::flow::OwnStepId::new("o1").unwrap()
                    )),
                    None,
                    Some("Command · npm run lint after Implement"),
                ),
                change(
                    "feature.review.ifFails",
                    Some(StepKey::BuiltIn(BuiltInStep::Review)),
                    Some("stop"),
                    Some("skip")
                ),
                change(
                    "feature.qa.on",
                    Some(StepKey::BuiltIn(BuiltInStep::Qa)),
                    Some("on"),
                    Some("off")
                ),
            ],
            "each value not default, in the flow's order; a prompt's text never shows"
        );
        let docs = resolve(&FlowId::new("f1").unwrap(), &layers).unwrap();
        assert_eq!(
            compare(&docs, &built("feature")),
            [change(
                "f1.merge.decides",
                Some(StepKey::BuiltIn(BuiltInStep::Merge)),
                Some("You"),
                Some("Auto")
            )],
            "a user flow against the built-in flow of its kind; its name is not a value"
        );
        let plain = resolve(&FlowId::new("quick-fix").unwrap(), &layers).unwrap();
        assert_eq!(
            compare(&plain, &built("quick-fix")),
            Vec::<FlowChange>::new()
        );
    }
}
