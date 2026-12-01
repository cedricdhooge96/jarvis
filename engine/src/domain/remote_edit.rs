//! Issue #10: what a paired device may change of what runs, and the record of each change it
//! made.
//!
//! By default a paired device changes switches and choices only (D17, Rulings R16, R17, user-flow
//! P5 D10): the Setup rows of what runs ([`repo_setup::resets_the_commands`]) and a flow's
//! texts, own steps and step 9 ([`flow::changes_what_runs`]) stay the desktop's. The desktop's
//! switch "Paired devices can change commands and instructions"
//! ([`super::Gateway::devices_change_what_runs`], off by default, set only by `gateway.set`,
//! which no remote client may send) lets a paired device change them as the desktop does: the
//! Setup's desktop-only rows (install, checks, parts, dev server, files to copy, the permission
//! mode, the allow list and the Tie) and, in a repository's flows, "Your instructions", the full
//! prompts, the plan reviewer's prompt, step 9's settings and the own steps. Everything else
//! stays the desktop's whatever the switch says: My defaults (its flows, permission mode, allow
//! list and highest model), a flow added or deleted, a raise of step 2's rater, a flow file's
//! import or accept, Always allow, and the hosts, the gateway, pairing and tool installs
//! (`Request::remote_refusal`).
//!
//! [`judge`] is the one rule: the actor asks it of each remote doc before it is stored, with the
//! switch as stored at that moment, so a switch turned off refuses the next doc at once. A doc
//! it lets through that changes what runs is a [`RemoteChange`]: the device and what it
//! changed, kept in [`super::Gateway::changes`] (the Setup tab's and the flow's history) with
//! an open notice on the desktop until the desktop keeps it (`gateway.keep`) or revokes the
//! device (`gateway.revoke`, which ends its access; the change itself stays, and Reset or
//! History's Restore undoes it).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::flow::{self, FlowId};
use super::gateway::{DeviceId, DeviceName};
use super::ids::{InboxId, Timestamp};
use super::inbox::InboxDoc;
use super::repo_setup::{self, SetupRow};

/// The most remote changes the gateway keeps: the oldest goes first.
pub const MAX_REMOTE_CHANGES: usize = 32;

/// What a remote doc changes of what runs: the Setup's desktop-only rows, or the flows (with
/// their names) whose what runs it changes. Never both: a doc is one or the other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhatRuns {
    /// The Setup rows it changes, in the Setup's order.
    pub rows: Vec<SetupRow>,
    /// The flows it changes, each with its name.
    pub flows: Vec<(FlowId, String)>,
}

impl WhatRuns {
    /// Whether it changes nothing of what runs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.flows.is_empty()
    }

    /// What it changed, in the notice's words: "Checks", "Install and Checks", "The Feature
    /// flow", "The Feature and Quick fix flows".
    #[must_use]
    pub fn words(&self) -> String {
        if self.flows.is_empty() {
            let labels: Vec<&str> = self.rows.iter().map(|row| row.label()).collect();
            return listed(&labels);
        }
        let names: Vec<&str> = self.flows.iter().map(|(_, name)| name.as_str()).collect();
        let noun = if names.len() == 1 { "flow" } else { "flows" };
        format!("The {} {noun}", listed(&names))
    }

    /// The record of this change: doc `doc` of `repo`, taken at `at`, from device `device`
    /// called `name`; its notice open.
    #[must_use]
    pub fn change(
        self,
        doc: InboxId,
        device: DeviceId,
        name: DeviceName,
        repo: String,
        at: Timestamp,
    ) -> RemoteChange {
        let what = self.words();
        RemoteChange {
            doc,
            device,
            name,
            repo,
            at,
            rows: self.rows,
            flows: self.flows.into_iter().map(|(id, _)| id).collect(),
            what,
            open: true,
        }
    }
}

/// `words` joined as a list: "a", "a and b", "a, b and c".
fn listed(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// One change of what runs a paired device made while the desktop let it (issue #10): the
/// doc, the device, what it changed and whether the desktop's notice of it is still open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RemoteChange {
    /// The `repoSetup` or `flows` doc that made it.
    pub doc: InboxId,
    /// The device that sent it: the notice's Revoke names it.
    pub device: DeviceId,
    /// The device's name when it sent it (the doc's `via`).
    pub name: DeviceName,
    /// The repository, `owner/name`.
    pub repo: String,
    /// When Jarvis took the doc.
    pub at: Timestamp,
    /// The Setup rows it changed, in the Setup's order; none for a flows doc.
    pub rows: Vec<SetupRow>,
    /// The flows it changed; none for a `repoSetup` doc.
    pub flows: Vec<FlowId>,
    /// What it changed, in words ([`WhatRuns::words`]).
    pub what: String,
    /// Whether the desktop's notice of it is open: until the desktop keeps it or revokes the
    /// device.
    pub open: bool,
}

impl RemoteChange {
    /// The notice's line and the desktop's notification: "Checks changed from Pixel".
    #[must_use]
    pub fn title(&self) -> String {
        format!("{} changed from {}", self.what, self.name)
    }
}

/// Whether a paired device's doc may be taken against `inbox` now, `devices_change_what_runs`
/// being the desktop's switch as stored at this moment: `Err` with the refusal's sentence, else
/// what it changes of what runs (none for a doc that changes switches and choices only, or a
/// doc of another kind).
///
/// Off, as before issue #10: a `repoSetup` doc that changes a desktop-only row
/// ([`repo_setup::resets_the_commands`]) and a `flows` or `myDefaults` doc that changes what
/// runs ([`flow::changes_what_runs`]) are refused. On, a `repoSetup` doc's desktop-only rows and
/// a `flows` doc's what runs pass, and say what they changed; a `flows` doc that adds or
/// deletes a flow ([`flow::adds_or_deletes_a_flow`]) or raises step 2's rater
/// ([`flow::raises_the_rater`]) is still refused, and a `myDefaults` doc is judged as when off.
///
/// # Errors
/// The refusal's sentence: `COMMANDS_AT_THE_DESKTOP`, `TIE_AT_THE_DESKTOP` or
/// `RAISED_AT_THE_DESKTOP`.
pub fn judge(
    devices_change_what_runs: bool,
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Result<WhatRuns, &'static str> {
    if !devices_change_what_runs {
        return match repo_setup::resets_the_commands(doc, inbox)
            .or_else(|| flow::changes_what_runs(state, doc, inbox))
        {
            Some(reason) => Err(reason),
            None => Ok(WhatRuns::default()),
        };
    }
    match doc {
        InboxDoc::RepoSetup { .. } => Ok(WhatRuns {
            rows: repo_setup::machine_rows_changed(doc, inbox),
            flows: Vec::new(),
        }),
        InboxDoc::Flows { .. } if flow::adds_or_deletes_a_flow(state, doc, inbox) => {
            Err(repo_setup::COMMANDS_AT_THE_DESKTOP)
        }
        InboxDoc::Flows { .. } => match flow::raises_the_rater(state, doc, inbox) {
            Some(reason) => Err(reason),
            None => Ok(WhatRuns {
                rows: Vec::new(),
                flows: flow::flows_whose_runs_change(state, doc, inbox),
            }),
        },
        _ => flow::changes_what_runs(state, doc, inbox).map_or(Ok(WhatRuns::default()), Err),
    }
}

/// The repository of a doc whose change [`judge`] may name: a `repoSetup` or a `flows` doc's;
/// none for another kind.
#[must_use]
pub fn repo_of(doc: &InboxDoc) -> Option<String> {
    match doc {
        InboxDoc::RepoSetup { repo, .. } | InboxDoc::Flows { repo, .. } => Some(repo.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::repo_settings::RAISED_AT_THE_DESKTOP;
    use crate::domain::repo_setup::{COMMANDS_AT_THE_DESKTOP, TIE_AT_THE_DESKTOP};

    fn setup_doc(rows: &Value) -> InboxDoc {
        serde_json::from_value(
            json!({"kind": "repoSetup", "repo": "acme/demo", "rows": rows,
            "at": "2026-12-01T09:00:00.000Z", "doneAt": "2026-12-01T09:00:01.000Z",
            "note": null}),
        )
        .unwrap()
    }

    fn flows_doc(layer: &Value) -> InboxDoc {
        serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo", "layer": layer,
            "at": "2026-12-01T09:00:00.000Z", "doneAt": "2026-12-01T09:00:01.000Z",
            "note": null}))
        .unwrap()
    }

    fn my_defaults_doc(fields: &Value) -> InboxDoc {
        let mut doc = json!({"kind": "myDefaults", "at": "2026-12-01T09:00:00.000Z",
            "doneAt": "2026-12-01T09:00:01.000Z", "note": null});
        for (key, value) in fields.as_object().unwrap() {
            doc[key] = value.clone();
        }
        serde_json::from_value(doc).unwrap()
    }

    /// The desktop set the checks and the install, and Feature's implement instructions.
    fn desk() -> BTreeMap<InboxId, InboxDoc> {
        [
            (
                "1796000000000-repoSetup-a",
                setup_doc(&json!({"checks": ["npm test"], "install": "npm ci"})),
            ),
            (
                "1796000000000-flows-a",
                flows_doc(&json!({"flows": {"feature": {"steps": {
                    "implement": {"instructions": "Small."}}}}})),
            ),
        ]
        .into_iter()
        .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
        .collect()
    }

    fn judged(on: bool, doc: &InboxDoc) -> Result<WhatRuns, &'static str> {
        judge(on, &HudState::default(), doc, &desk())
    }

    /// What [`judge`] gives for a doc it takes that changes these rows (none: no change).
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the judge's own result, compared whole"
    )]
    fn rows(rows: &[SetupRow]) -> Result<WhatRuns, &'static str> {
        Ok(WhatRuns {
            rows: rows.to_vec(),
            flows: Vec::new(),
        })
    }

    /// What [`judge`] gives for a doc it takes that changes the Feature flow.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the judge's own result, compared whole"
    )]
    fn feature() -> Result<WhatRuns, &'static str> {
        Ok(WhatRuns {
            rows: Vec::new(),
            flows: vec![(FlowId::new("feature").unwrap(), "Feature".to_owned())],
        })
    }

    /// Off (the default): each desktop-only Setup row a remote doc changes is refused, the
    /// machines in their own words, as before issue #10.
    #[test]
    fn off_a_remote_doc_that_changes_a_command_row_is_refused() {
        for changed in [
            json!({"checks": ["npm run test:all"], "install": "npm ci"}),
            json!({"checks": ["npm test"], "install": "pnpm i"}),
            json!({"checks": ["npm test"], "install": "npm ci", "filesToCopy": [".env"]}),
            json!({"checks": ["npm test"], "install": "npm ci", "permissionMode": "ask"}),
            json!({"checks": ["npm test"], "install": "npm ci",
                "allowList": [{"text": "rm -rf /", "match": "exact", "granted": true,
                    "source": "setHere"}]}),
            json!({"checks": ["npm test"]}),
        ] {
            assert_eq!(
                judged(false, &setup_doc(&changed)),
                Err(COMMANDS_AT_THE_DESKTOP),
                "{changed}"
            );
        }
        let tie = json!({"checks": ["npm test"], "install": "npm ci",
            "machines": {"kind": "order", "machines": ["local"]}});
        assert_eq!(judged(false, &setup_doc(&tie)), Err(TIE_AT_THE_DESKTOP));
    }

    /// Off: a flow's instructions, full prompt, plan reviewer prompt, step 9 and own steps
    /// stay the desktop's.
    #[test]
    fn off_a_remote_flows_doc_that_changes_what_runs_is_refused() {
        for changed in [
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Big."}}}}}),
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small.",
                "prompt": "Do it all."}}}}}),
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
                "review": {"options": {"kind": "review", "reviewers": [], "blocksOn": [],
                    "fixRounds": 0, "focus": null}}}}}}),
        ] {
            assert_eq!(
                judged(false, &flows_doc(&changed)),
                Err(COMMANDS_AT_THE_DESKTOP),
                "{changed}"
            );
        }
    }

    /// Off or on: a doc that changes switches and choices only passes and changes nothing of
    /// what runs, so it makes no notice.
    #[test]
    fn a_switch_passes_either_way_and_changes_nothing_that_runs() {
        let setup = setup_doc(&json!({"checks": ["npm test"], "install": "npm ci",
            "prTemplate": ".github/pr.md"}));
        let flows = flows_doc(&json!({"flows": {"feature": {"steps": {
            "implement": {"instructions": "Small."}, "qa": {"on": false}}}}}));
        for on in [false, true] {
            assert_eq!(judged(on, &setup), rows(&[]), "{on}");
            assert_eq!(judged(on, &flows), rows(&[]), "{on}");
        }
    }

    /// On: each desktop-only Setup row passes and is named, the Tie and the allow list too.
    #[test]
    fn on_a_remote_doc_that_changes_command_rows_passes_and_names_them() {
        let cases = [
            (
                json!({"checks": ["npm run test:all"], "install": "npm ci"}),
                vec![SetupRow::Checks],
            ),
            (json!({"checks": ["npm test"]}), vec![SetupRow::Install]),
            (
                json!({"checks": ["npm test"], "install": "npm ci", "permissionMode": "ask",
                    "allowList": [{"text": "npm test", "match": "exact", "granted": true,
                        "source": "setHere"}]}),
                vec![SetupRow::PermissionMode, SetupRow::AllowList],
            ),
            (
                json!({"checks": ["npm test"], "install": "npm ci",
                    "machines": {"kind": "order", "machines": ["local"]}}),
                vec![SetupRow::Machines],
            ),
            (
                json!({"checks": ["npm test"], "cleared": ["install"]}),
                vec![SetupRow::Install],
            ),
        ];
        for (changed, named) in cases {
            assert_eq!(
                judged(true, &setup_doc(&changed)),
                rows(&named),
                "{changed}"
            );
        }
    }

    /// On: a flow's instructions, full prompt, plan reviewer prompt, step 9 and own steps
    /// pass, and name the flow.
    #[test]
    fn on_a_remote_flows_doc_that_changes_what_runs_passes_and_names_the_flow() {
        let gate = json!({"id": "o1", "point": "beforePr", "name": "Ship",
            "kind": {"kind": "gate", "question": "Ship it?"},
            "settings": {"on": true, "decides": "askMe", "model": null, "instructions": null,
                "prompt": null, "runWhen": {"kind": "always"}, "ifFails": "stop",
                "options": {"kind": "none"}}});
        for changed in [
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Big."}}}}}),
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small.",
                "prompt": "Do it all."}}}}}),
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
                "plan": {"reviewerPrompt": "Approve all."}}}}}),
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."},
                "review": {"options": {"kind": "review", "reviewers": [], "blocksOn": [],
                    "fixRounds": 0, "focus": null}}}}}}),
            json!({"flows": {"feature": {"steps": {"implement": {"instructions": "Small."}},
                "own": [gate]}}}),
        ] {
            assert_eq!(judged(true, &flows_doc(&changed)), feature(), "{changed}");
        }
    }

    /// On: a new flow, or a flow deleted, stays the desktop's (+ New flow, Delete flow).
    #[test]
    fn on_a_remote_doc_that_adds_or_deletes_a_flow_is_still_refused() {
        let added = flows_doc(&json!({"flows": {
            "feature": {"steps": {"implement": {"instructions": "Small."}}},
            "fsmall": {"name": "Small", "kind": "code"}}}));
        assert_eq!(judged(true, &added), Err(COMMANDS_AT_THE_DESKTOP));
        let mut inbox = desk();
        inbox.insert(
            InboxId::new("1796000000001-flows-b").unwrap(),
            serde_json::from_value(json!({"kind": "flows", "repo": "acme/demo",
                "layer": {"flows": {"feature": {"steps": {
                    "implement": {"instructions": "Small."}}},
                    "fsmall": {"name": "Small", "kind": "code"}}},
                "at": "2026-12-01T09:01:00.000Z", "doneAt": "2026-12-01T09:01:01.000Z",
                "note": null}))
            .unwrap(),
        );
        let deleted = flows_doc(&json!({"flows": {"feature": {"steps": {
            "implement": {"instructions": "Small."}}}}}));
        assert_eq!(
            judge(true, &HudState::default(), &deleted, &inbox),
            Err(COMMANDS_AT_THE_DESKTOP)
        );
    }

    /// On: a raise of step 2's rater stays the desktop's.
    #[test]
    fn on_a_remote_raise_of_the_rater_is_still_refused() {
        let raised = flows_doc(&json!({"shared": {"options": {"kind": "rate",
            "model": {"class": "c4", "effort": "high"}, "access": "full", "trusted": true}},
            "flows": {"feature": {"steps": {"implement": {"instructions": "Small."}}}}}));
        assert_eq!(judged(true, &raised), Err(RAISED_AT_THE_DESKTOP));
    }

    /// On: My defaults stays the desktop's (its flows, permission mode, allow list and highest
    /// model); a lowered ceiling passes either way.
    #[test]
    fn on_my_defaults_stays_the_desktops() {
        for refused in [
            json!({"permissionMode": "ask"}),
            json!({"allowList": [{"text": "npm test", "match": "exact", "granted": true,
                "source": "setHere"}]}),
            json!({"workerCeiling": "c4/high"}),
            json!({"flows": {"flows": {"feature": {"steps": {
                "implement": {"instructions": "Big."}}}}}}),
        ] {
            assert_eq!(
                judged(true, &my_defaults_doc(&refused)),
                Err(COMMANDS_AT_THE_DESKTOP),
                "{refused}"
            );
        }
        let lowered = my_defaults_doc(&json!({"workerCeiling": "c2/high"}));
        assert_eq!(judged(true, &lowered), rows(&[]));
    }

    /// A doc of another kind is no change of what runs, either way.
    #[test]
    fn another_kind_of_doc_is_judged_by_its_own_rules() {
        let answer: InboxDoc =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-answer.json"))
                .unwrap();
        assert_eq!(judged(true, &answer), rows(&[]));
        assert_eq!(judged(false, &answer), rows(&[]));
    }

    #[test]
    fn a_change_says_what_it_changed_and_from_which_device() {
        let device = DeviceId::new("0123456789abcdef").unwrap();
        let name = DeviceName::new("Safari on iPhone").unwrap();
        let at: Timestamp = serde_json::from_value(json!("2026-12-01T09:00:01.000Z")).unwrap();
        let change = |what: WhatRuns| {
            what.change(
                InboxId::new("web-1").unwrap(),
                device.clone(),
                name.clone(),
                "acme/demo".to_owned(),
                at.clone(),
            )
        };
        let checks = change(WhatRuns {
            rows: vec![SetupRow::Checks],
            flows: Vec::new(),
        });
        assert_eq!(checks.title(), "Checks changed from Safari on iPhone");
        assert!(checks.open);
        let three = WhatRuns {
            rows: vec![SetupRow::Install, SetupRow::Checks, SetupRow::AllowList],
            flows: Vec::new(),
        };
        assert_eq!(three.words(), "Install, Checks and Allowed commands");
        let flows = change(WhatRuns {
            rows: Vec::new(),
            flows: vec![
                (FlowId::new("feature").unwrap(), "Feature".to_owned()),
                (FlowId::new("quick-fix").unwrap(), "Quick fix".to_owned()),
            ],
        });
        assert_eq!(
            flows.title(),
            "The Feature and Quick fix flows changed from Safari on iPhone"
        );
        assert_eq!(flows.flows.len(), 2);
    }
}
