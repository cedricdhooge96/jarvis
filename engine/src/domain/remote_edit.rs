//! Issue #10: what a paired device may change of what runs, the record of each change it made,
//! and what a Revoke of it undoes.
//!
//! By default a paired device changes switches and choices only (D17, Rulings R16, R17, user-flow
//! P5 D10): the Setup rows of what runs ([`repo_setup::resets_the_commands`]), a flow's texts,
//! own steps and step 9 and every My defaults change of what runs ([`flow::changes_what_runs`]),
//! and an "Always allow" on a permission card ([`held_call::ALWAYS_AT_THE_DESKTOP`]) stay the
//! desktop's. The desktop's switch "Paired devices can change commands and instructions"
//! ([`super::Gateway::devices_change_what_runs`], off by default, set only by `gateway.set`,
//! which no remote client may send) lets a paired device change them as the desktop does: the
//! Setup's desktop-only rows (install, checks, parts, dev server, files to copy, the permission
//! mode, the allow list and the Tie), in a repository's flows "Your instructions", the full
//! prompts, the plan reviewer's prompt, step 9's settings and the own steps, My defaults (its
//! flows, permission mode, allow list and highest model), and ALWAYS ALLOW on a permission
//! card. Everything else stays the desktop's whatever the switch says: a flow added or deleted,
//! a raise of step 2's rater, a step of the Review request flow that writes what others see put
//! on Automatic (`flow::REVIEW_WRITES`), a flow file's import or accept, the usage limits, and the hosts,
//! the gateway, pairing and tool installs (`Request::remote_refusal`).
//!
//! [`judge`] is the one rule: the actor asks it of each remote doc before it is stored, with the
//! switch as stored at that moment, so a switch turned off refuses the next doc at once. A doc
//! it lets through that changes what runs is a [`RemoteChange`]: the device and what it
//! changed, kept in [`super::Gateway::changes`] (the settings' history) with an open notice on
//! the desktop until the desktop keeps it (`gateway.keep`) or revokes the device
//! (`gateway.revoke`). A remote Always the switch let through is one too, once taken: its
//! `repoSetup` doc, the entry it added ([`RemoteChange::always`]).
//!
//! A Revoke ends the device's access and undoes every change of a setting it made since it
//! paired ([`revocation`]): for each setting (a repository's Setup, a repository's flows, My
//! defaults) whose newest docs are the device's, a new desktop doc puts back the layer from
//! before them, so the history stays append-only; a change the setting moved past since (a
//! later doc not the device's: the desktop's edit, another device's) is not undone and says
//! so ([`Undo::ChangedSince`]). An Always entry the device added goes from the newest layer in
//! every case.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::HudState;
use super::flow::{self, FlowId};
use super::gateway::{Device, DeviceId, DeviceName};
use super::held_call;
use super::ids::{InboxId, Timestamp};
use super::inbox::InboxDoc;
use super::repo_settings::RAISED_AT_THE_DESKTOP;
use super::repo_setup::{self, AllowEntry, AllowSource, COMMANDS_AT_THE_DESKTOP, SetupRow};

/// The most remote changes the gateway keeps: the oldest goes first.
pub const MAX_REMOTE_CHANGES: usize = 32;

/// What a remote doc changes of what runs: the Setup's desktop-only rows, or the flows (with
/// their names) whose what runs it changes; of My defaults, its rows (the mode, the allow list),
/// its highest model raised and its flows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhatRuns {
    /// The Setup rows it changes, in the Setup's order.
    pub rows: Vec<SetupRow>,
    /// The flows it changes, each with its name.
    pub flows: Vec<(FlowId, String)>,
    /// Whether it is My defaults' change (issue #10 follow-up).
    pub my_defaults: bool,
    /// Whether it raises My defaults' highest model.
    pub highest_model: bool,
}

impl WhatRuns {
    /// Whether it changes nothing of what runs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.flows.is_empty() && !self.highest_model
    }

    /// What it changed, in the notice's words: "Checks", "Install and Checks", "The Feature
    /// flow", "The Feature and Quick fix flows"; of My defaults, "My defaults' Mode and Highest
    /// model", "My defaults' Feature flow".
    #[must_use]
    pub fn words(&self) -> String {
        let names: Vec<&str> = self.flows.iter().map(|(_, name)| name.as_str()).collect();
        let noun = if names.len() == 1 { "flow" } else { "flows" };
        if !self.my_defaults {
            if self.flows.is_empty() {
                let labels: Vec<&str> = self.rows.iter().map(|row| row.label()).collect();
                return listed(&labels);
            }
            return format!("The {} {noun}", listed(&names));
        }
        let mut parts: Vec<String> = self.rows.iter().map(|row| row.label().to_owned()).collect();
        if self.highest_model {
            parts.push("Highest model".to_owned());
        }
        if !names.is_empty() {
            parts.push(format!("{} {noun}", listed(&names)));
        }
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        format!("My defaults' {}", listed(&parts))
    }

    /// The record of this change: doc `doc` of `repo` (none: My defaults), taken at `at`, from
    /// device `device` called `name`; its notice open.
    #[must_use]
    pub fn change(
        self,
        doc: InboxId,
        device: DeviceId,
        name: DeviceName,
        repo: Option<String>,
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
            highest_model: self.highest_model,
            always: None,
            what,
            open: true,
            undo: None,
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
/// doc, the device, what it changed, whether the desktop's notice of it is still open, and what
/// a Revoke of the device did to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct RemoteChange {
    /// The `repoSetup`, `flows` or `myDefaults` doc that made it (an Always's: the `repoSetup`
    /// doc its take added).
    pub doc: InboxId,
    /// The device that sent it: the notice's Revoke names it.
    pub device: DeviceId,
    /// The device's name when it sent it (the doc's `via`).
    pub name: DeviceName,
    /// The repository, `owner/name`; none for a change of My defaults.
    pub repo: Option<String>,
    /// When Jarvis took the doc.
    pub at: Timestamp,
    /// The Setup rows it changed, in the Setup's order (of My defaults: the mode, the allow
    /// list); none for a flows doc.
    pub rows: Vec<SetupRow>,
    /// The flows it changed; none for a `repoSetup` doc.
    pub flows: Vec<FlowId>,
    /// Whether it raised My defaults' highest model.
    #[serde(default)]
    pub highest_model: bool,
    /// The entry an ALWAYS ALLOW on a permission card added (its rows: the allow list); none
    /// for a change of another kind.
    #[serde(default)]
    pub always: Option<AllowEntry>,
    /// What it changed, in words ([`WhatRuns::words`]).
    pub what: String,
    /// Whether the desktop's notice of it is open: until the desktop keeps it or revokes the
    /// device.
    pub open: bool,
    /// What the desktop's Revoke of the device did to it; none before a Revoke.
    #[serde(default)]
    pub undo: Option<Undo>,
}

impl RemoteChange {
    /// The notice's line and the desktop's notification: "Checks changed from Pixel".
    #[must_use]
    pub fn title(&self) -> String {
        format!("{} changed from {}", self.what, self.name)
    }
}

/// What a Revoke of its device did to a [`RemoteChange`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export, tag = "kind", rename_all = "camelCase")]
pub enum Undo {
    /// Undone: the desktop doc `by` put back the setting as it was before the device's changes
    /// (an Always: the setting without its entry).
    Undone {
        /// The doc that undid it.
        by: InboxId,
    },
    /// Not undone: the setting changed again after it (a later doc not the device's), and that
    /// later change is not clobbered; Reset or History's Restore undoes it by hand.
    ChangedSince,
}

/// Whether a paired device's doc may be taken against `inbox` now, `devices_change_what_runs`
/// being the desktop's switch as stored at this moment: `Err` with the refusal's sentence, else
/// what it changes of what runs (none for a doc that changes switches and choices only, an
/// `approval`, or a doc of another kind).
///
/// Off, as before issue #10: a `repoSetup` doc that changes a desktop-only row
/// ([`repo_setup::resets_the_commands`]), a `flows` or `myDefaults` doc that changes what runs
/// ([`flow::changes_what_runs`]) and an `approval` with an Always are refused. On, a `repoSetup`
/// doc's desktop-only rows, a `flows` doc's what runs, a `myDefaults` doc's flows, mode, allow
/// list and highest model, and an Always pass, and say what they changed (an Always is noted
/// once its take adds the entry); a `flows` or `myDefaults` doc that adds or deletes a flow or
/// raises step 2's rater is still refused.
///
/// Either way, a doc that puts a step of the Review request flow that writes what others see on
/// Automatic is refused (`flow::sets_a_review_write_to_automatic`).
///
/// # Errors
/// The refusal's sentence: `COMMANDS_AT_THE_DESKTOP`, `TIE_AT_THE_DESKTOP`,
/// `RAISED_AT_THE_DESKTOP`, `ALWAYS_AT_THE_DESKTOP` or `flow::AUTOMATIC_AT_THE_DESKTOP`.
pub fn judge(
    devices_change_what_runs: bool,
    state: &HudState,
    doc: &InboxDoc,
    inbox: &BTreeMap<InboxId, InboxDoc>,
) -> Result<WhatRuns, &'static str> {
    // Anti-goal 4: a review write on Automatic sends what others see with no card, so the
    // switch that lets a device change commands does not reach it.
    if flow::sets_a_review_write_to_automatic(state, doc, inbox) {
        return Err(flow::AUTOMATIC_AT_THE_DESKTOP);
    }
    if let InboxDoc::Approval {
        always: Some(_), ..
    } = doc
    {
        return if devices_change_what_runs {
            Ok(WhatRuns::default())
        } else {
            Err(held_call::ALWAYS_AT_THE_DESKTOP)
        };
    }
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
            ..WhatRuns::default()
        }),
        InboxDoc::Flows { .. } if flow::adds_or_deletes_a_flow(state, doc, inbox) => {
            Err(COMMANDS_AT_THE_DESKTOP)
        }
        InboxDoc::Flows { .. } => match flow::raises_the_rater(state, doc, inbox) {
            Some(reason) => Err(reason),
            None => Ok(WhatRuns {
                flows: flow::flows_whose_runs_change(state, doc, inbox),
                ..WhatRuns::default()
            }),
        },
        InboxDoc::MyDefaults { .. } => {
            let Some(runs) = flow::my_defaults_runs(doc, inbox) else {
                return Ok(WhatRuns::default());
            };
            if runs.flows_added_or_deleted {
                return Err(COMMANDS_AT_THE_DESKTOP);
            }
            if runs.rater_up {
                return Err(RAISED_AT_THE_DESKTOP);
            }
            let rows = [
                (runs.mode, SetupRow::PermissionMode),
                (runs.allow_list, SetupRow::AllowList),
            ]
            .into_iter()
            .filter_map(|(changed, row)| changed.then_some(row))
            .collect();
            Ok(WhatRuns {
                rows,
                flows: runs.flows,
                my_defaults: true,
                highest_model: runs.ceiling_up,
            })
        }
        _ => Ok(WhatRuns::default()),
    }
}

/// The repository of a doc whose change [`judge`] may name: a `repoSetup` or a `flows` doc's;
/// none for My defaults and any other kind.
#[must_use]
pub fn repo_of(doc: &InboxDoc) -> Option<String> {
    match doc {
        InboxDoc::RepoSetup { repo, .. } | InboxDoc::Flows { repo, .. } => Some(repo.clone()),
        _ => None,
    }
}

/// The record of a remote Always the desktop's switch let through, once taken: the
/// `repoSetup` doc `doc` of `repo` its take added (taken at `at`), whose last allow list entry
/// is the one the Always added ([`repo_setup::with_always`] puts it last); none when that doc
/// holds no entry.
#[must_use]
pub fn always_change(
    doc: (&InboxId, &InboxDoc),
    device: DeviceId,
    name: DeviceName,
    at: Timestamp,
) -> Option<RemoteChange> {
    let (id, taken) = doc;
    let (repo, rows) = taken.repo_setup()?;
    let entry = rows.allow_list.as_ref()?.last()?.clone();
    let mut change = WhatRuns {
        rows: vec![SetupRow::AllowList],
        ..WhatRuns::default()
    }
    .change(id.clone(), device, name, Some(repo.as_str().to_owned()), at);
    change.always = Some(entry);
    Some(change)
}

/// One setting a layer doc sets: a repository's Setup, a repository's flows, or My defaults.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Setting {
    /// A repository's Setup (`repoSetup` docs).
    Setup(String),
    /// A repository's flows (`flows` docs).
    Flows(String),
    /// My defaults (`myDefaults` docs).
    MyDefaults,
}

impl Setting {
    /// The setting `doc` sets; none for a doc of another kind.
    fn of(doc: &InboxDoc) -> Option<Self> {
        match doc {
            InboxDoc::RepoSetup { repo, .. } => Some(Self::Setup(repo.clone())),
            InboxDoc::Flows { repo, .. } => Some(Self::Flows(repo.clone())),
            InboxDoc::MyDefaults { .. } => Some(Self::MyDefaults),
            _ => None,
        }
    }

    /// The kind word of its docs' ids.
    fn kind(&self) -> &'static str {
        match self {
            Self::Setup(_) => "repoSetup",
            Self::Flows(_) => "flows",
            Self::MyDefaults => "myDefaults",
        }
    }

    /// A desktop doc of this setting at `now` that holds the layer of `base` (none: an empty
    /// layer, the layers below), untaken; a `flows` doc marks the version it restores.
    fn restore(&self, base: Option<(&InboxId, &InboxDoc)>, now: &Timestamp) -> InboxDoc {
        let at = now.clone();
        match self {
            Self::Setup(repo) => InboxDoc::RepoSetup {
                repo: repo.clone(),
                rows: Box::new(
                    base.and_then(|(_, doc)| doc.repo_setup())
                        .map(|(_, rows)| rows.clone())
                        .unwrap_or_default(),
                ),
                via: None,
                at,
                done_at: None,
                note: None,
            },
            Self::Flows(repo) => {
                let (restores, layer) = match base {
                    Some((id, InboxDoc::Flows { layer, .. })) => (Some(id.clone()), layer.clone()),
                    _ => (None, Box::default()),
                };
                InboxDoc::Flows {
                    repo: repo.clone(),
                    layer,
                    restores,
                    imported: false,
                    via: None,
                    at,
                    done_at: None,
                    note: None,
                }
            }
            Self::MyDefaults => match base {
                Some((
                    _,
                    InboxDoc::MyDefaults {
                        flows,
                        permission_mode,
                        allow_list,
                        worker_floor,
                        worker_ceiling,
                        ..
                    },
                )) => InboxDoc::MyDefaults {
                    flows: flows.clone(),
                    permission_mode: *permission_mode,
                    allow_list: allow_list.clone(),
                    worker_floor: *worker_floor,
                    worker_ceiling: *worker_ceiling,
                    via: None,
                    at,
                    done_at: None,
                    note: None,
                },
                _ => InboxDoc::MyDefaults {
                    flows: None,
                    permission_mode: None,
                    allow_list: None,
                    worker_floor: None,
                    worker_ceiling: None,
                    via: None,
                    at,
                    done_at: None,
                    note: None,
                },
            },
        }
    }
}

/// What a Revoke undoes ([`revocation`]): the desktop docs to take, in order, and what each
/// kept change of the device's became.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revocation {
    /// Each desktop doc that undoes the device's changes of one setting, untaken, under its id.
    pub restores: Vec<(InboxId, InboxDoc)>,
    /// Each kept change of the device's (by its doc), with what the Revoke did to it.
    pub undone: Vec<(InboxId, Undo)>,
}

impl Revocation {
    /// The desktop's notification of the Revoke of `name`: "Pixel revoked: 2 changes undone",
    /// "…, 1 not: changed again since".
    #[must_use]
    pub fn title(&self, name: &DeviceName) -> String {
        let (undone, since): (Vec<_>, Vec<_>) = self
            .undone
            .iter()
            .partition(|(_, undo)| matches!(undo, Undo::Undone { .. }));
        let count = |n: usize| {
            if n == 1 {
                "1 change".to_owned()
            } else {
                format!("{n} changes")
            }
        };
        match (undone.len(), since.len()) {
            (0, 0) => format!("{name} revoked"),
            (done, 0) => format!("{name} revoked: {} undone", count(done)),
            (done, kept) => format!(
                "{name} revoked: {} undone, {kept} not: changed again since",
                count(done)
            ),
        }
    }
}

/// What the Revoke of `device` at `now` undoes (issue #10 follow-up), against the taken docs
/// of `inbox` and the gateway's kept `changes`: every change of a setting the device made since
/// it paired, not only the one on the notice (a lost or misused device is undone whole).
///
/// The device's docs are the layer docs the gateway stamped with its name (`via`) and Jarvis
/// took since it paired (no other paired device holds its name), and the Always docs its
/// changes name. For each setting they touch, its docs in taking order: the run of the
/// device's docs at the end is undone by one desktop doc that holds the layer of the doc
/// before the run (none: an empty layer); a device's doc before a later doc not the device's
/// is [`Undo::ChangedSince`], as that later change stands. In a Setup, each Always entry the
/// device added and no restore removed already goes from the layer too. A setting where
/// nothing changes gets no doc.
#[must_use]
pub fn revocation(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    changes: &[RemoteChange],
    device: &Device,
    now: &Timestamp,
) -> Revocation {
    let recorded: Vec<&RemoteChange> = changes
        .iter()
        .filter(|change| change.device == device.id)
        .collect();
    let theirs = |id: &InboxId, doc: &InboxDoc| {
        recorded.iter().any(|change| change.doc == *id)
            || (doc.layer_via() == Some(&device.name)
                && doc.done_at().is_some_and(|at| *at >= device.paired_at))
    };
    let taken = || {
        inbox
            .iter()
            .filter(|(_, doc)| doc.done_at().is_some())
            .filter_map(|(id, doc)| Some((id, doc, Setting::of(doc)?)))
    };
    let settings: BTreeSet<Setting> = taken()
        .filter(|(id, doc, _)| theirs(id, doc))
        .map(|(_, _, setting)| setting)
        .collect();
    let mut revocation = Revocation::default();
    for (k, setting) in settings.into_iter().enumerate() {
        let mut ordered: Vec<(&InboxId, &InboxDoc)> = taken()
            .filter(|(_, _, of)| *of == setting)
            .map(|(id, doc, _)| (id, doc))
            .collect();
        ordered.sort_by(|left, right| {
            left.1
                .taking_order(left.0)
                .cmp(&right.1.taking_order(right.0))
        });
        let start = ordered
            .iter()
            .rposition(|(id, doc)| !theirs(id, doc))
            .map_or(0, |last| last + 1);
        let run: Vec<&InboxId> = ordered[start..].iter().map(|(id, _)| *id).collect();
        let base = if run.is_empty() {
            ordered.last().copied()
        } else {
            start
                .checked_sub(1)
                .and_then(|before| ordered.get(before).copied())
        };
        let mut restore = setting.restore(base, now);
        let removed = remove_always_entries(&mut restore, &recorded, &run, inbox, &setting);
        let mine: Vec<&&RemoteChange> = recorded
            .iter()
            .filter(|change| {
                inbox.get(&change.doc).and_then(Setting::of).as_ref() == Some(&setting)
            })
            .collect();
        if run.is_empty() && removed.is_empty() {
            revocation.undone.extend(
                mine.iter()
                    .map(|change| (change.doc.clone(), Undo::ChangedSince)),
            );
            continue;
        }
        let Ok(id) = InboxId::new(format!(
            "{}-{}-revoke-{}-{k}",
            now.epoch_millis(),
            setting.kind(),
            device.id
        )) else {
            continue;
        };
        for change in mine {
            let undo = if run.contains(&&change.doc) || removed.contains(&change.doc) {
                Undo::Undone { by: id.clone() }
            } else {
                Undo::ChangedSince
            };
            revocation.undone.push((change.doc.clone(), undo));
        }
        revocation.restores.push((id, restore));
    }
    revocation
}

/// Takes each Always entry a `recorded` change of `setting` (a Setup) added, whose doc is not
/// in `run` (the restore of the run removes those), out of `restore`'s allow list; the docs of
/// the entries it took out.
fn remove_always_entries(
    restore: &mut InboxDoc,
    recorded: &[&RemoteChange],
    run: &[&InboxId],
    inbox: &BTreeMap<InboxId, InboxDoc>,
    setting: &Setting,
) -> Vec<InboxId> {
    let InboxDoc::RepoSetup { rows, .. } = restore else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for change in recorded {
        let Some(entry) = &change.always else {
            continue;
        };
        if run.contains(&&change.doc)
            || inbox.get(&change.doc).and_then(Setting::of).as_ref() != Some(setting)
        {
            continue;
        }
        let Some(list) = rows.allow_list.as_mut() else {
            continue;
        };
        let before = list.len();
        list.retain(|own| {
            !(own.same_command(entry) && own.granted && own.source == AllowSource::SetHere)
        });
        if list.len() != before {
            removed.push(change.doc.clone());
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::repo_setup::TIE_AT_THE_DESKTOP;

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
            ..WhatRuns::default()
        })
    }

    /// What [`judge`] gives for a doc it takes that changes the Feature flow.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the judge's own result, compared whole"
    )]
    fn feature() -> Result<WhatRuns, &'static str> {
        Ok(WhatRuns {
            flows: vec![(FlowId::new("feature").unwrap(), "Feature".to_owned())],
            ..WhatRuns::default()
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

    /// Off: My defaults stays the desktop's (its flows, permission mode, allow list and
    /// highest model); a lowered ceiling passes.
    #[test]
    fn off_my_defaults_stays_the_desktops() {
        for refused in [
            json!({"permissionMode": "ask"}),
            json!({"allowList": [{"text": "npm test", "match": "exact", "granted": true,
                "source": "setHere"}]}),
            json!({"workerCeiling": "c4/high"}),
            json!({"flows": {"flows": {"feature": {"steps": {
                "implement": {"instructions": "Big."}}}}}}),
        ] {
            assert_eq!(
                judged(false, &my_defaults_doc(&refused)),
                Err(COMMANDS_AT_THE_DESKTOP),
                "{refused}"
            );
        }
        let lowered = my_defaults_doc(&json!({"workerCeiling": "c2/high"}));
        assert_eq!(judged(false, &lowered), rows(&[]));
    }

    /// Issue #10 follow-up: on, My defaults' flows, permission mode, allow list and highest
    /// model change from a paired device, each named as My defaults'.
    #[test]
    fn on_my_defaults_passes_and_names_what_it_changed() {
        let mine = |rows: &[SetupRow], flows: &[&str], highest_model: bool| WhatRuns {
            rows: rows.to_vec(),
            flows: flows
                .iter()
                .map(|name| (FlowId::new("feature").unwrap(), (*name).to_owned()))
                .collect(),
            my_defaults: true,
            highest_model,
        };
        let cases = [
            (
                json!({"permissionMode": "ask"}),
                mine(&[SetupRow::PermissionMode], &[], false),
            ),
            (
                json!({"allowList": [{"text": "npm test", "match": "exact", "granted": true,
                    "source": "setHere"}]}),
                mine(&[SetupRow::AllowList], &[], false),
            ),
            (json!({"workerCeiling": "c4/high"}), mine(&[], &[], true)),
            (
                json!({"flows": {"flows": {"feature": {"steps": {
                    "implement": {"instructions": "Big."}}}}}}),
                mine(&[], &["Feature"], false),
            ),
        ];
        for (changed, named) in cases {
            assert_eq!(
                judged(true, &my_defaults_doc(&changed)),
                Ok(named),
                "{changed}"
            );
        }
        let words = mine(&[SetupRow::PermissionMode], &["Feature"], true).words();
        assert_eq!(words, "My defaults' Mode, Highest model and Feature flow");
        let lowered = my_defaults_doc(&json!({"workerCeiling": "c2/high"}));
        assert_eq!(
            judged(true, &lowered),
            Ok(WhatRuns {
                my_defaults: true,
                ..WhatRuns::default()
            }),
            "a lowered ceiling changes nothing that runs"
        );
    }

    /// On: a raise of step 2's rater in My defaults stays the desktop's.
    #[test]
    fn on_a_remote_raise_of_my_defaults_rater_is_still_refused() {
        let raised = my_defaults_doc(&json!({"flows": {"shared": {"options": {"kind": "rate",
            "model": {"class": "c4", "effort": "high"}, "access": "full", "trusted": true}}}}));
        assert_eq!(judged(true, &raised), Err(RAISED_AT_THE_DESKTOP));
    }

    /// Issue #10 follow-up: ALWAYS ALLOW on a permission card follows the switch: refused off,
    /// let through on; Allow or Deny once passes either way.
    #[test]
    fn a_remote_always_follows_the_switch() {
        let mut approval: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-approval.json"
        ))
        .unwrap();
        let once: InboxDoc = serde_json::from_value(approval.clone()).unwrap();
        approval["always"] = json!("npm run");
        let always: InboxDoc = serde_json::from_value(approval).unwrap();
        assert_eq!(
            judged(false, &always),
            Err(held_call::ALWAYS_AT_THE_DESKTOP)
        );
        assert_eq!(judged(true, &always), rows(&[]));
        for on in [false, true] {
            assert_eq!(judged(on, &once), rows(&[]), "{on}");
        }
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
                Some("acme/demo".to_owned()),
                at.clone(),
            )
        };
        let checks = change(WhatRuns {
            rows: vec![SetupRow::Checks],
            ..WhatRuns::default()
        });
        assert_eq!(checks.title(), "Checks changed from Safari on iPhone");
        assert!(checks.open);
        let three = WhatRuns {
            rows: vec![SetupRow::Install, SetupRow::Checks, SetupRow::AllowList],
            ..WhatRuns::default()
        };
        assert_eq!(three.words(), "Install, Checks and Allowed commands");
        let flows = change(WhatRuns {
            flows: vec![
                (FlowId::new("feature").unwrap(), "Feature".to_owned()),
                (FlowId::new("quick-fix").unwrap(), "Quick fix".to_owned()),
            ],
            ..WhatRuns::default()
        });
        assert_eq!(
            flows.title(),
            "The Feature and Quick fix flows changed from Safari on iPhone"
        );
        assert_eq!(flows.flows.len(), 2);
    }

    /// A layer doc of `kind` with `fields`, taken at `done` (minutes past 09:00), from the
    /// paired device `via` when named.
    fn layer(kind: &str, fields: &Value, done: u32, via: Option<&str>) -> InboxDoc {
        let mut doc = json!({"kind": kind, "at": format!("2026-12-01T09:{done:02}:00.000Z"),
            "doneAt": format!("2026-12-01T09:{done:02}:00.000Z"), "note": null});
        for (key, value) in fields.as_object().unwrap() {
            doc[key] = value.clone();
        }
        if let Some(via) = via {
            doc["via"] = json!(via);
        }
        serde_json::from_value(doc).unwrap()
    }

    fn setup_at(rows: &Value, done: u32, via: Option<&str>) -> InboxDoc {
        layer(
            "repoSetup",
            &json!({"repo": "acme/demo", "rows": rows}),
            done,
            via,
        )
    }

    fn flows_at(instructions: &str, done: u32, via: Option<&str>) -> InboxDoc {
        layer(
            "flows",
            &json!({"repo": "acme/demo", "layer": {"flows": {"feature": {"steps": {
                "implement": {"instructions": instructions}}}}}}),
            done,
            via,
        )
    }

    /// Pixel, paired at 09:00 with a code.
    fn pixel() -> Device {
        serde_json::from_value(json!({"id": "0123456789abcdef", "name": "Pixel",
            "pairedBy": "code", "tokenHash": "0".repeat(64),
            "pairedAt": "2026-12-01T09:00:00.000Z", "lastSeenAt": "2026-12-01T09:00:00.000Z"}))
        .unwrap()
    }

    fn inbox_of(docs: Vec<(&str, InboxDoc)>) -> BTreeMap<InboxId, InboxDoc> {
        docs.into_iter()
            .map(|(id, doc)| (InboxId::new(id).unwrap(), doc))
            .collect()
    }

    /// Pixel's kept record of the change doc `doc` made.
    fn noted(doc: &str, what: WhatRuns, repo: Option<&str>) -> RemoteChange {
        let device = pixel();
        what.change(
            InboxId::new(doc).unwrap(),
            device.id,
            device.name,
            repo.map(str::to_owned),
            serde_json::from_value(json!("2026-12-01T09:00:00.000Z")).unwrap(),
        )
    }

    fn now() -> Timestamp {
        serde_json::from_value(json!("2026-12-01T10:00:00.000Z")).unwrap()
    }

    fn checks() -> WhatRuns {
        WhatRuns {
            rows: vec![SetupRow::Checks],
            ..WhatRuns::default()
        }
    }

    /// The decision: Revoke undoes every change the device made since it paired, not only the
    /// one on the notice: each setting it changed last goes back to the layer before its first
    /// change of the run, in one new desktop doc (History stays append-only; a flows doc marks
    /// the version it restores), and each of its changes says it was undone by that doc.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one story: two settings, their restores and each change's outcome"
    )]
    fn a_revoke_undoes_every_change_the_device_made_since_it_paired() {
        let desk_rows = json!({"checks": ["npm test"], "install": "npm ci"});
        let inbox = inbox_of(vec![
            ("1796000000000-repoSetup-a", setup_at(&desk_rows, 1, None)),
            (
                "1796000000001-repoSetup-b",
                setup_at(
                    &json!({"checks": ["true"], "install": "npm ci"}),
                    2,
                    Some("Pixel"),
                ),
            ),
            (
                "1796000000002-repoSetup-c",
                setup_at(
                    &json!({"checks": ["true"], "install": "curl x"}),
                    3,
                    Some("Pixel"),
                ),
            ),
            ("1796000000000-flows-a", flows_at("Small.", 1, None)),
            (
                "1796000000003-flows-b",
                flows_at("Push to main.", 4, Some("Pixel")),
            ),
        ]);
        let changes = [
            noted("1796000000001-repoSetup-b", checks(), Some("acme/demo")),
            noted("1796000000002-repoSetup-c", checks(), Some("acme/demo")),
            noted(
                "1796000000003-flows-b",
                WhatRuns::default(),
                Some("acme/demo"),
            ),
        ];

        let revocation = revocation(&inbox, &changes, &pixel(), &now());

        assert_eq!(revocation.restores.len(), 2, "{revocation:?}");
        let (setup_id, setup) = &revocation.restores[0];
        let (flows_id, flows) = &revocation.restores[1];
        assert!(
            setup_id.as_str().contains("-repoSetup-revoke-"),
            "{setup_id}"
        );
        let InboxDoc::RepoSetup {
            rows, via, done_at, ..
        } = setup
        else {
            panic!("a repoSetup doc: {setup:?}")
        };
        assert_eq!(
            (&**rows, via, done_at),
            (
                inbox[&InboxId::new("1796000000000-repoSetup-a").unwrap()]
                    .repo_setup()
                    .unwrap()
                    .1,
                &None,
                &None
            ),
            "the desktop's layer back, from the desktop, untaken"
        );
        let InboxDoc::Flows {
            layer,
            restores,
            via,
            ..
        } = flows
        else {
            panic!("a flows doc: {flows:?}")
        };
        let InboxDoc::Flows {
            layer: desk_layer, ..
        } = &inbox[&InboxId::new("1796000000000-flows-a").unwrap()]
        else {
            panic!("the desktop's flows")
        };
        assert_eq!(
            (layer, restores.as_ref().map(InboxId::as_str), via),
            (desk_layer, Some("1796000000000-flows-a"), &None)
        );
        let undone: Vec<(&str, Undo)> = revocation
            .undone
            .iter()
            .map(|(doc, undo)| (doc.as_str(), undo.clone()))
            .collect();
        assert_eq!(
            undone,
            vec![
                (
                    "1796000000001-repoSetup-b",
                    Undo::Undone {
                        by: setup_id.clone()
                    }
                ),
                (
                    "1796000000002-repoSetup-c",
                    Undo::Undone {
                        by: setup_id.clone()
                    }
                ),
                (
                    "1796000000003-flows-b",
                    Undo::Undone {
                        by: flows_id.clone()
                    }
                ),
            ]
        );
        assert_eq!(
            revocation.title(&pixel().name),
            "Pixel revoked: 3 changes undone"
        );
    }

    /// A setting the desktop changed again after the device's change is not clobbered: no doc
    /// for it, and the change says it changed since. A device's change with nothing before it
    /// goes back to an empty layer (the layers below).
    #[test]
    fn a_later_desktop_edit_is_not_clobbered_and_says_so() {
        let inbox = inbox_of(vec![
            (
                "1796000000001-repoSetup-b",
                setup_at(&json!({"checks": ["true"]}), 2, Some("Pixel")),
            ),
            (
                "1796000000002-repoSetup-c",
                setup_at(&json!({"checks": ["npm test"]}), 3, None),
            ),
            (
                "1796000000003-flows-b",
                flows_at("Push to main.", 4, Some("Pixel")),
            ),
        ]);
        let changes = [
            noted("1796000000001-repoSetup-b", checks(), Some("acme/demo")),
            noted(
                "1796000000003-flows-b",
                WhatRuns::default(),
                Some("acme/demo"),
            ),
        ];

        let revocation = revocation(&inbox, &changes, &pixel(), &now());

        assert_eq!(revocation.restores.len(), 1, "{revocation:?}");
        let (flows_id, flows) = &revocation.restores[0];
        assert!(
            matches!(flows, InboxDoc::Flows { layer, restores: None, .. } if **layer == flow::FlowLayer::default()),
            "{flows:?}"
        );
        assert_eq!(
            revocation.undone,
            vec![
                (
                    InboxId::new("1796000000001-repoSetup-b").unwrap(),
                    Undo::ChangedSince
                ),
                (
                    InboxId::new("1796000000003-flows-b").unwrap(),
                    Undo::Undone {
                        by: flows_id.clone()
                    }
                ),
            ]
        );
        assert_eq!(
            revocation.title(&pixel().name),
            "Pixel revoked: 1 change undone, 1 not: changed again since"
        );
    }

    /// An Always entry a remote ALWAYS ALLOW added goes on Revoke, even past a later desktop
    /// edit, which is kept otherwise (its other rows stay).
    #[test]
    fn a_remote_always_entry_is_removed_on_revoke() {
        let lint = json!({"text": "npm run lint", "match": "exact", "granted": true,
            "source": "setHere"});
        let install = json!({"text": "npm install", "match": "prefix", "granted": true,
            "source": "setHere"});
        let inbox = inbox_of(vec![
            (
                "1796000000000-repoSetup-a",
                setup_at(&json!({"allowList": [lint]}), 1, None),
            ),
            (
                "1796000000001-repoSetup-always-web1-1",
                setup_at(&json!({"allowList": [lint, install]}), 2, None),
            ),
            (
                "1796000000002-repoSetup-c",
                setup_at(
                    &json!({"allowList": [lint, install], "prTemplate": "PR.md"}),
                    3,
                    None,
                ),
            ),
        ]);
        let taken = InboxId::new("1796000000001-repoSetup-always-web1-1").unwrap();
        let device = pixel();
        let change = always_change(
            (&taken, &inbox[&taken]),
            device.id.clone(),
            device.name.clone(),
            now(),
        )
        .unwrap();
        assert_eq!(
            change.always.as_ref().map(|entry| entry.text.as_str()),
            Some("npm install")
        );
        assert_eq!(change.what, "Allowed commands");

        let revocation = revocation(&inbox, &[change], &device, &now());

        let [(id, InboxDoc::RepoSetup { rows, .. })] = revocation.restores.as_slice() else {
            panic!("one repoSetup doc: {revocation:?}")
        };
        let texts: Vec<&str> = rows
            .allow_list
            .iter()
            .flatten()
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(texts, ["npm run lint"]);
        assert_eq!(
            rows.pr_template.as_deref(),
            Some("PR.md"),
            "the desktop's edit stays"
        );
        assert_eq!(
            revocation.undone,
            vec![(taken, Undo::Undone { by: id.clone() })]
        );
    }

    /// A doc stamped with the same name before the device paired (an earlier device of that
    /// name) is not this device's, and a device that changed nothing undoes nothing.
    #[test]
    fn a_doc_from_before_the_pairing_is_not_the_devices() {
        let mut early = setup_at(&json!({"checks": ["true"]}), 0, Some("Pixel"));
        if let InboxDoc::RepoSetup { done_at, .. } = &mut early {
            *done_at = Some(serde_json::from_value(json!("2026-12-01T08:00:00.000Z")).unwrap());
        }
        let inbox = inbox_of(vec![("1795999990000-repoSetup-a", early)]);
        let revocation = revocation(&inbox, &[], &pixel(), &now());
        assert_eq!(revocation, Revocation::default());
        assert_eq!(revocation.title(&pixel().name), "Pixel revoked");
    }

    fn review_write(step: &str, decides: &str) -> InboxDoc {
        flows_doc(&json!({"flows": {
            "feature": {"steps": {"implement": {"instructions": "Small."}}},
            "review-request": {"steps": {step: {"decides": decides}}}}}))
    }

    /// The Review request flow's Send review on Automatic is the desktop's, whatever the
    /// desktop's switch says.
    #[test]
    fn a_paired_device_may_not_set_send_review_to_automatic() {
        for on in [false, true] {
            assert_eq!(
                judged(on, &review_write("sendReview", "automatic")),
                Err(flow::AUTOMATIC_AT_THE_DESKTOP),
                "switch {on}"
            );
            assert_eq!(
                judged(on, &review_write("sendReview", "askMe")),
                Ok(WhatRuns::default()),
                "switch {on}"
            );
        }
    }

    /// The switch on: still the desktop's. A device that sends back the Automatic the desktop
    /// set changes nothing and passes.
    #[test]
    fn a_paired_device_may_not_set_the_review_request_merge_to_automatic() {
        let automatic = review_write("merge", "automatic");
        assert_eq!(
            judged(true, &automatic),
            Err(flow::AUTOMATIC_AT_THE_DESKTOP)
        );
        let mut inbox = desk();
        inbox.insert(
            InboxId::new("1796000000001-flows-b").unwrap(),
            automatic.clone(),
        );
        assert_eq!(
            judge(true, &HudState::default(), &automatic, &inbox),
            Ok(WhatRuns::default())
        );
    }
}
