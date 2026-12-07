//! The repository's flow file (user-flow P4 Task 12, D18): `.jarvis/flows.json`, `{ "jarvis":
//! 1, "flows": …, "labelRules": … }`, its parse (a bad line named), its stable write, the
//! differences between two versions and the commands and texts a new version brings, which
//! the flow file card names before the user's Yes. It never holds a permission or an allow list.
//!
//! The format ([`FileContent`]): `flows` maps a flow id to a [`FlowPatch`] (a built-in flow's
//! changes, or a user flow `f<k>` with its `kind`), `labelRules` is the label rules, and a key
//! this Jarvis does not know (a later `setup`) is read past. [`parse`] refuses, naming the line:
//! JSON that does not read, a value of the wrong shape, a `jarvis` that is not `1` (or none),
//! and anywhere in the file a `shared` key, a permission or an allow list key
//! (`permissionMode`, `permissions`, `permission`, `allowList`, `allow`), or step 2 (`rate`) in a
//! flow's steps: step 2 is the same in every flow and is set in Jarvis only (D2). It also
//! refuses a key twice in one object, a user flow with no `kind` and a `kind` on a built-in
//! flow (a user flow in a file stands alone, so it reads the same on every machine and a file
//! never removes a local flow), more than [`MAX_FLOWS`] flows or [`MAX_LABEL_RULES`] label
//! rules, and a text over [`MAX_FILE`] (line 1): the text comes from a repository others write,
//! and the caps bound the diff's work. The rules a layer must keep (`flow::refusals`) are the
//! reader's, against the layers below the file.
//! [`write`] gives the same text for the same content: `jarvis` first, then `flows` and
//! `labelRules`, every map's keys in sorted order, two-space indent, a value the file does not
//! set left out, and a last newline.
//!
//! Task 11 adds what the engine keeps of a repository's file ([`FileRecord`], the accepted and
//! the offered [`FileVersion`]), Import ([`import`], [`imported_layer`]: an Import never removes
//! a local flow) and Restore ([`restored`], [`version_layer`]), each judged from now over every
//! layer ([`change_from_now`]), and the read's and Save's argvs and words ([`read_plan`],
//! [`blob_argv`], [`text_argv`], [`plumbing_argv`], [`save_branch`], [`tree_with`],
//! [`EXPORT_ONLY`]).
//!
//! A [`FlowChange`] (the flow file card, History, Compare with default) is one value that
//! differs, after each flow is resolved over the built-in flows, so a value the file leaves
//! to the default shows the default. Its `key` says what:
//!
//! - `<flow>`: a flow added (`from` none, `to` its name) or removed;
//! - `<flow>.name`, `<flow>.kind`;
//! - `<flow>.<step>.<value>` (`step` the [`StepKey`]: a built-in step's wire word or an own
//!   step's id): `on`, `decides` (`Auto` or `You`), `model`, `instructions`, `prompt`,
//!   `runWhen`, `ifFails`, `options` (its kind) and `options.<option>` (the option's wire name);
//! - `<flow>.own`: an own step added or removed, as board 3.8 words it (`Command · pnpm audit
//!   --prod after Implement`); `<flow>.<own id>.point`, `.name`, `.kind`, `.command`, `.text`,
//!   `.question`, `.review` and its settings' values as above;
//! - `shared.rate.<value>`: step 2, one for every flow (D2);
//! - `labelRules.<label>`: `from` and `to` the flow ids.
//!
//! A full prompt's text and the plan reviewer's never travel (the rulings' cut 8): `from` and
//! `to` read `set` and `changed`. The changes come in the flow's step order, the flows in the
//! builder's order, then the label rules. [`new_commands`] names, before the user's Yes, each
//! command that would run new (an own command step's, a command reviewer's: a program and
//! arguments the flow did not run before, compared as a list; shown with each word that holds
//! a space, a quote or a control character quoted) and each text that changed (`prompt of <step>`, `<step>: instructions`,
//! `prompt of the plan reviewer`, `<step>: focus`, an own agent step's `prompt of <step>`, a
//! gate's `<step>: question`), once each.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::HudState;
use super::flow::{
    self, Decides, Flow, FlowChange, FlowId, FlowKind, FlowLayer, FlowPatch, FlowSource,
    FlowsChange, IfFails, LabelRule, ModelChoice, OwnPoint, OwnStep, OwnStepKind, RepoFileView,
    ResolvedFlow, RunWhen, StepKey, StepOptions, StepSettings,
};
use super::flow_step::BuiltInStep;
use super::ids::{InboxId, RepoName};
use super::inbox::InboxDoc;
use super::review::{ReviewSetup, ReviewerSpec};

/// The flow file's place in a repository.
pub const PATH: &str = ".jarvis/flows.json";

/// The blob a removed file reads as (Ruling R34): a version with no content.
pub const NO_FILE: &str = "none";

/// The format's version, the file's `jarvis` value.
pub const VERSION: u64 = 1;

/// The longest flow file Jarvis reads: 256 KiB (the text comes from a repository others write).
pub const MAX_FILE: usize = 256 * 1024;

/// The most flows a flow file holds.
pub const MAX_FLOWS: usize = 64;

/// The most label rules a flow file holds.
pub const MAX_LABEL_RULES: usize = 256;

/// Why a file that is not one JSON object does not read.
const NOT_AN_OBJECT: &str = "a flow file is one JSON object";

/// The keys a flow file may never hold, anywhere: a permission or an allow list (D18).
const PERMISSION_KEYS: [&str; 5] = [
    "permissionMode",
    "permissions",
    "permission",
    "allowList",
    "allow",
];

/// What a flow file holds: the flows (each a patch over the built-in flow, or a user flow with
/// its kind) and the label rules. Never step 2 (D2), a permission or an allow list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileContent {
    /// The flows the file sets.
    pub flows: BTreeMap<FlowId, FlowPatch>,
    /// The label rules; none: the file sets none.
    pub label_rules: Option<Vec<LabelRule>>,
}

/// Why a flow file does not read: the line it names (from 1) and the reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {why}")]
pub struct FileError {
    /// The line, from 1.
    pub line: u32,
    /// The reason.
    pub why: String,
}

impl From<serde_json::Error> for FileError {
    fn from(error: serde_json::Error) -> Self {
        let full = error.to_string();
        let place = format!(" at line {} column {}", error.line(), error.column());
        Self {
            line: u32::try_from(error.line()).unwrap_or(u32::MAX).max(1),
            why: full.strip_suffix(&place).unwrap_or(&full).to_owned(),
        }
    }
}

/// One version of a repository's flow file: its git blob and its content as a flows layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileVersion {
    /// The file's git blob at `origin/<default branch>`.
    pub blob: String,
    /// Its content as a layer ([`FileContent::layer`]), prompts included.
    pub layer: FlowLayer,
}

/// What the engine keeps of a repository's flow file (engine-only, `HudState.flow_files`, P4
/// Task 11): the last read (the snapshot's `file`), the version the user accepted (the REPO FILE
/// layer, `flow::layers_of`) and the version the open card offers, so Use it or Accept takes
/// exactly the blob the card showed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRecord {
    /// The last blob read and where it stands; none before a read found a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<RepoFileView>,
    /// The version the user accepted (Use it or Accept); none: no REPO FILE layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<FileVersion>,
    /// The version the open card offers; none once answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offered: Option<FileVersion>,
}

/// The layer of the flow file the user accepted for `repo` (REPO FILE); none before an Accept.
#[must_use]
pub fn accepted_layer<'a>(state: &'a HudState, repo: &RepoName) -> Option<&'a FlowLayer> {
    state
        .flow_files
        .get(repo)?
        .accepted
        .as_ref()
        .map(|version| &version.layer)
}

/// The layer an Import of `content` makes of `repo`'s own layer `here` (Ruling R9): each flow
/// the file holds replaces that flow's patch, the file's label rules replace the local ones when
/// it sets them, and every other local flow, step 2 and what the layer deletes stay (an Import
/// never removes a local flow); a flow the file brings back is no longer deleted.
#[must_use]
pub fn imported_layer(here: Option<&FlowLayer>, content: &FileContent) -> FlowLayer {
    let mut layer = here.cloned().unwrap_or_default();
    for (id, patch) in &content.flows {
        layer.flows.insert(id.clone(), patch.clone());
        layer.deleted.retain(|deleted| deleted != id);
    }
    if content.label_rules.is_some() {
        layer.label_rules.clone_from(&content.label_rules);
    }
    layer
}

/// Leaves out of `content` each flow that names another kind than the layer of `layers` that
/// fixes its id (Ruling R36, `flow::kind_fixed_by`), and each label rule that names it: the
/// flow file card's and Import's one rule. Each left out flow's line, in the card's words.
pub fn leave_out_other_kinds(
    content: &mut FileContent,
    layers: &[(FlowSource, &FlowLayer)],
) -> Vec<String> {
    let mut left_out = Vec::new();
    let mut gone = Vec::new();
    for (id, patch) in &content.flows {
        let (Some(kind), Some(fixed)) = (patch.kind, flow::kind_fixed_by(id, layers)) else {
            continue;
        };
        if fixed.kind != kind {
            let name = patch.name.clone().unwrap_or_else(|| id.to_string());
            left_out.push(super::rules::file_card::another_kind(&name, &fixed.name));
            gone.push(id.clone());
        }
    }
    for id in &gone {
        content.flows.remove(id);
    }
    if let Some(rules) = content.label_rules.as_mut() {
        rules.retain(|rule| !gone.contains(&rule.flow));
    }
    left_out
}

/// Leaves out of `content` each step of the Review request flow that writes what others see
/// ([`flow::REVIEW_WRITES`]) set to Automatic: a file is written by others, and only the desktop
/// sets those in the repository's own layer. The rest of the step's patch stays. Each value left
/// out, in the card's words. The flow file card's and Import's rule, beside
/// [`leave_out_other_kinds`].
pub fn leave_out_review_writes(content: &mut FileContent) -> Vec<String> {
    let Some(patch) = content.flows.get_mut(&FlowId::review_request()) else {
        return Vec::new();
    };
    let mut left_out = Vec::new();
    for step in flow::REVIEW_WRITES {
        if let Some(step_patch) = patch.steps.get_mut(&step)
            && step_patch.decides == Some(Decides::Automatic)
        {
            step_patch.decides = None;
            left_out.push(format!(
                "Review request step {} {} on Automatic is left out: only the desktop sets it, in \
                 this repository's own flows",
                step.number(),
                step.name()
            ));
        }
    }
    left_out
}

/// What the new own layer `layer` of `repo` would change from now (Import, Restore): over
/// every layer of the repository, `layer` in place of its newest taken `flows` doc's.
#[must_use]
pub fn change_from_now(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    layer: &FlowLayer,
) -> (Vec<FlowChange>, Vec<String>) {
    let now = flow::layers_of_repo(state, inbox, repo);
    let mut then = flow::layers_below(state, inbox, Some(repo));
    then.push((FlowSource::SetHere, layer));
    (stack_changes(&now, &then), stack_new_commands(&now, &then))
}

/// `flows.import` of `text` into `repo` (Ruling R9): the layer the Import makes and what it
/// would change from now.
///
/// A file flow that names another kind than the layer that fixes its id is left out and named
/// in `leftOut` (Ruling R36), as on the flow file card.
///
/// # Errors
/// The [`FileError`] of a text that does not read, or that breaks a rule of the flows over the
/// layers under the repository's own (line 1, every reason).
pub fn import(
    state: &HudState,
    inbox: &BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    text: &str,
) -> Result<FlowsChange, FileError> {
    let mut content = parse(text)?;
    // Ruling R36, the flow file card's rule: a file flow that names another kind than the layer
    // that fixes its id (My defaults, the accepted file, the repository's own) is left out and
    // named.
    let mut left_out =
        leave_out_other_kinds(&mut content, &flow::layers_of_repo(state, inbox, repo));
    left_out.extend(leave_out_review_writes(&mut content));
    let layer = imported_layer(flow::newest_repo_layer(inbox, repo), &content);
    let reasons = flow::refusals(&layer, &flow::layers_below(state, inbox, Some(repo)));
    if !reasons.is_empty() {
        return Err(FileError {
            line: 1,
            why: reasons.join("; "),
        });
    }
    let (changes, new_commands) = change_from_now(state, inbox, repo, &layer);
    Ok(FlowsChange {
        changes,
        new_commands,
        left_out,
        layer: Some(layer),
    })
}

/// The layer of `repo`'s saved version `version` (History's Restore, Ruling R9): the taken
/// `flows` doc's whole layer, prompts included; none for no such version of `repo`.
#[must_use]
pub fn version_layer<'a>(
    inbox: &'a BTreeMap<InboxId, InboxDoc>,
    repo: &RepoName,
    version: &InboxId,
) -> Option<&'a FlowLayer> {
    match inbox.get(version)? {
        InboxDoc::Flows {
            repo: named,
            layer,
            done_at: Some(_),
            ..
        } if named == repo.as_str() => Some(layer),
        _ => None,
    }
}

/// Why there is no version to restore.
#[must_use]
pub fn no_version(repo: &RepoName, version: &InboxId) -> String {
    format!("{repo} has no saved version {version}")
}

/// `doc` with the layer of the version its `restores` mark names (Ruling R9: the engine builds
/// the restored layer, so the HUD sends no prompt text); `doc` as it is without a mark.
///
/// # Errors
/// [`no_version`] when the mark names no saved version of the doc's repository.
pub fn restored(
    inbox: &BTreeMap<InboxId, InboxDoc>,
    mut doc: InboxDoc,
) -> Result<InboxDoc, String> {
    if let InboxDoc::Flows {
        repo,
        layer,
        restores: Some(version),
        ..
    } = &mut doc
    {
        let named = RepoName::new(repo.as_str()).map_err(|error| error.to_string())?;
        let saved =
            version_layer(inbox, &named, version).ok_or_else(|| no_version(&named, version))?;
        **layer = saved.clone();
    }
    Ok(doc)
}

/// What a read of the flow file does after a fetch of `after` (none: no fetch ran), the
/// default branch being `default` (Ruling R31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadPlan {
    /// Fetch the default branch, then read (a batch's first read of the repository).
    Fetch,
    /// Read: a publish just fetched the default branch.
    Read,
    /// Read nothing: a publish fetched another base.
    Nothing,
}

/// The read's plan after a fetch of `after`, the default branch being `default`.
#[must_use]
pub fn read_plan(after: Option<&str>, default: &str) -> ReadPlan {
    match after {
        None => ReadPlan::Fetch,
        Some(base) if base == default => ReadPlan::Read,
        Some(_) => ReadPlan::Nothing,
    }
}

/// The ref the file is read from: `origin/<default>`, never `origin/HEAD` (C2: a clone may not
/// set it).
#[must_use]
pub fn origin_ref(default: &str) -> String {
    format!("refs/remotes/origin/{default}")
}

/// `git ls-tree` of [`PATH`] at `origin/<default>`: one line `<mode> blob <oid>\t<path>` when
/// the file is there, none when it is not (no word of git's is read for "missing").
#[must_use]
pub fn blob_argv(default: &str) -> Vec<String> {
    [
        "git",
        "-c",
        "core.fsmonitor=false",
        "ls-tree",
        "--full-tree",
        &origin_ref(default),
        "--",
        PATH,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The blob [`blob_argv`]'s output names; none when the file is not there (or is no blob).
#[must_use]
pub fn blob_of(listed: &str) -> Option<String> {
    let line = listed.lines().next()?;
    let (meta, path) = line.split_once('\t')?;
    let mut words = meta.split_whitespace();
    let (_, kind, oid) = (words.next()?, words.next()?, words.next()?);
    (kind == "blob" && path == PATH && oid.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| oid.to_owned())
}

/// `git cat-file blob <oid>`: the file's bytes, no filter, no text conversion.
#[must_use]
pub fn text_argv(blob: &str) -> Vec<String> {
    [
        "git",
        "-c",
        "core.fsmonitor=false",
        "cat-file",
        "blob",
        blob,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The branch Save to the repository pushes (D19, Ruling R35): `jarvis/flows-<first 12 hex of
/// its commit>`.
#[must_use]
pub fn save_branch(commit: &str) -> String {
    format!("jarvis/flows-{}", commit.get(..12).unwrap_or(commit))
}

/// The branch a Save under the write guard names: it made no commit.
pub const GUARDED_BRANCH: &str = "jarvis/flows-<commit>";

/// Why Save does not push a commit that changes nothing (Ruling R35).
pub const ALREADY_SAVED: &str = "the repository already has this flow file";

/// Why Save does not commit on a clone with no git identity (Ruling R35).
pub const NO_IDENTITY: &str = "the clone has no git user name or email";

/// The folder of the flow file in the repository's root tree.
pub const FOLDER: &str = ".jarvis";

/// The flow file's name in [`FOLDER`].
pub const FILE_NAME: &str = "flows.json";

/// One entry of a `git ls-tree -z` listing: its mode, type and object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// The mode: `100644`, `040000`, …
    pub mode: String,
    /// `blob`, `tree` or `commit`.
    pub kind: String,
    /// The object id.
    pub oid: String,
}

/// The entry named `name` of the `git ls-tree -z` listing `listing`; none when it has none.
#[must_use]
pub fn tree_entry(listing: &[u8], name: &str) -> Option<TreeEntry> {
    listing.split(|byte| *byte == 0).find_map(|record| {
        let tab = record.iter().position(|byte| *byte == b'\t')?;
        if record.get(tab + 1..)? != name.as_bytes() {
            return None;
        }
        let meta = std::str::from_utf8(record.get(..tab)?).ok()?;
        let mut words = meta.split(' ');
        Some(TreeEntry {
            mode: words.next()?.to_owned(),
            kind: words.next()?.to_owned(),
            oid: words.next()?.to_owned(),
        })
    })
}

/// The `git mktree -z` input of `listing` (a `git ls-tree -z` listing) with the entry `name`
/// set to `entry`: in place of an entry of that name, else added. Every other entry, its name's
/// bytes included, is kept as it is.
#[must_use]
pub fn tree_with(listing: &[u8], name: &str, entry: &TreeEntry) -> Vec<u8> {
    let mut out = Vec::with_capacity(listing.len() + 64);
    for record in listing
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        let named = record
            .iter()
            .position(|byte| *byte == b'\t')
            .is_some_and(|tab| record.get(tab + 1..) == Some(name.as_bytes()));
        if !named {
            out.extend_from_slice(record);
            out.push(0);
        }
    }
    out.extend_from_slice(
        format!("{} {} {}\t{name}", entry.mode, entry.kind, entry.oid).as_bytes(),
    );
    out.push(0);
    out
}

/// The commit message of Save to the repository.
pub const SAVE_MESSAGE: &str = "Save the Jarvis flows";

/// The PR title of Save to the repository.
#[must_use]
pub fn save_title(repo: &RepoName) -> String {
    format!("Jarvis flows for {repo}")
}

/// The PR body of Save to the repository.
pub const SAVE_BODY: &str = "Jarvis saved this repository's flows and label rules to \
     `.jarvis/flows.json`. Each machine that runs Jarvis on this repository offers the file once \
     it is merged; nothing changes there until the user accepts it.";

/// Why Save to the repository did not run on a machine: C3's plumbing failed there (D19).
pub const EXPORT_ONLY: &str = "Export only on this machine";

/// One `git` call of Save's plumbing (C3), each with the hardening of the publish's: no hook,
/// no fsmonitor, no signing program (an agent-written clone setting must not run a program with
/// the user's rights).
#[must_use]
pub fn plumbing_argv(hooks: &std::path::Path, words: &[&str]) -> Vec<String> {
    let mut argv: Vec<String> = [
        "git",
        "-c",
        &format!("core.hooksPath={}", hooks.display()),
        "-c",
        "core.fsmonitor=false",
        "-c",
        "commit.gpgSign=false",
    ]
    .map(str::to_owned)
    .to_vec();
    argv.extend(words.iter().map(|word| (*word).to_owned()));
    argv
}

/// The file's typed form, read after the [`Guard`] passed it.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct FileDoc {
    flows: BTreeMap<FlowId, FlowPatch>,
    label_rules: Option<Vec<LabelRule>>,
}

/// The file's text form: `jarvis` first.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOut<'a> {
    jarvis: u64,
    flows: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    label_rules: Option<&'a Vec<LabelRule>>,
}

/// The file `text` holds.
///
/// # Errors
/// A [`FileError`] naming the line: the text is not JSON, a value has the wrong shape, the
/// version is not `1` or missing, or the file holds a `shared` key, a permission, an allow list
/// or step 2 in a flow.
pub fn parse(text: &str) -> Result<FileContent, FileError> {
    if text.len() > MAX_FILE {
        return Err(FileError {
            line: 1,
            why: format!("the flow file is larger than {} KiB", MAX_FILE / 1024),
        });
    }
    let blank = text.len() - text.trim_start().len();
    let first_line = text
        .get(..blank)
        .map_or(0, |blank| blank.matches('\n').count());
    let first_line = u32::try_from(first_line)
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    let starts_an_object = text.trim_start().starts_with('{');
    if !starts_an_object && !text.trim().is_empty() {
        return Err(FileError {
            line: first_line,
            why: NOT_AN_OBJECT.to_owned(),
        });
    }
    let mut reader = serde_json::Deserializer::from_str(text);
    let versioned = Guard { path: &[] }.deserialize(&mut reader)?;
    reader.end()?;
    if !versioned {
        return Err(FileError {
            line: first_line,
            why: format!("the file names no version: it starts with \"jarvis\": {VERSION}"),
        });
    }
    let doc: FileDoc = serde_json::from_str(text)?;
    for (id, patch) in &doc.flows {
        if !id.is_built_in() && patch.kind.is_none() {
            return Err(FileError {
                line: line_of(text, &["flows".to_owned(), id.to_string()]),
                why: format!(
                    "\"{id}\": a user flow in the file names its \"kind\", so it reads the same on \
                     every machine"
                ),
            });
        }
    }
    Ok(FileContent {
        flows: doc.flows,
        label_rules: doc.label_rules,
    })
}

/// The reason the key `key` at `path` may not be in a flow file; none when it may.
fn refused_key(path: &[String], key: &str) -> Option<String> {
    if key == "shared" {
        return Some(
            "\"shared\": Rate and ask is the same in every flow; Jarvis sets it, not the flow file"
                .to_owned(),
        );
    }
    if key == "kind"
        && matches!(path, [flows, id] if flows == "flows" && FlowId::BUILT_IN.contains(&id.as_str()))
    {
        return Some(format!(
            "\"kind\": {} is a built-in flow; its kind cannot change",
            path.get(1).map_or("", String::as_str)
        ));
    }
    if PERMISSION_KEYS.contains(&key) {
        return Some(format!(
            "\"{key}\": a flow file holds no permission or allow list"
        ));
    }
    let in_steps = matches!(path, [flows, _, steps] if flows == "flows" && steps == "steps");
    (in_steps && key == "rate").then(|| {
        "\"rate\": step 2, Rate and ask, is the same in every flow; Jarvis sets it, not the flow \
         file"
            .to_owned()
    })
}

/// The line of the key at `path` in `text` (a text that reads); 1 when it holds none.
fn line_of(text: &str, path: &[String]) -> u32 {
    let mut reader = serde_json::Deserializer::from_str(text);
    match (Locate { path }).deserialize(&mut reader) {
        Err(error) => FileError::from(error).line,
        Ok(()) => 1,
    }
}

/// A walk of a JSON text that stops at the key `path` names, with an error that carries its
/// line.
struct Locate<'a> {
    path: &'a [String],
}

impl<'de> DeserializeSeed<'de> for Locate<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Locate<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            match self.path {
                [only] if *only == key => return Err(de::Error::custom("found")),
                [first, rest @ ..] if *first == key => {
                    map.next_value_seed(Locate { path: rest })?;
                }
                _ => {
                    map.next_value::<de::IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

/// A walk of the file's JSON that refuses, at its line: a key [`refused_key`] names, a key
/// twice in one object, more than [`MAX_FLOWS`] flows or [`MAX_LABEL_RULES`] label rules; and
/// reads the top level's version. Its value: whether this level holds `"jarvis": 1`.
struct Guard<'a> {
    path: &'a [String],
}

impl Guard<'_> {
    fn scalar<E: de::Error>(&self) -> Result<bool, E> {
        if self.path.is_empty() {
            return Err(E::custom(NOT_AN_OBJECT));
        }
        Ok(false)
    }

    fn under(&self, key: String) -> Vec<String> {
        let mut path = self.path.to_vec();
        path.push(key);
        path
    }
}

impl<'de> DeserializeSeed<'de> for Guard<'_> {
    type Value = bool;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<bool, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Guard<'_> {
    type Value = bool;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a flow file: one JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<bool, A::Error> {
        let mut versioned = false;
        let mut seen = BTreeSet::new();
        let counts_flows = matches!(self.path, [flows] if flows == "flows");
        while let Some(key) = map.next_key::<String>()? {
            if let Some(why) = refused_key(self.path, &key) {
                return Err(de::Error::custom(why));
            }
            if !seen.insert(key.clone()) {
                return Err(de::Error::custom(format!("\"{key}\" is in the file twice")));
            }
            if counts_flows && seen.len() > MAX_FLOWS {
                return Err(de::Error::custom(format!(
                    "a flow file holds at most {MAX_FLOWS} flows"
                )));
            }
            if self.path.is_empty() && key == "jarvis" {
                let version: Value = map.next_value()?;
                if version.as_u64() != Some(VERSION) {
                    return Err(de::Error::custom(format!(
                        "the file's version is {version}; this Jarvis reads version {VERSION}"
                    )));
                }
                versioned = true;
                continue;
            }
            let path = self.under(key);
            map.next_value_seed(Guard { path: &path })?;
        }
        Ok(versioned)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<bool, A::Error> {
        self.scalar::<A::Error>()?;
        let counts_rules = matches!(self.path, [rules] if rules == "labelRules");
        let path = self.under("[]".to_owned());
        let mut count = 0_usize;
        loop {
            if counts_rules && count == MAX_LABEL_RULES {
                let why = format!("a flow file holds at most {MAX_LABEL_RULES} label rules");
                seq.next_element_seed(Refuse(why))?;
                break;
            }
            if seq.next_element_seed(Guard { path: &path })?.is_none() {
                break;
            }
            count += 1;
        }
        Ok(false)
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<bool, E> {
        self.scalar()
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<bool, E> {
        self.scalar()
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<bool, E> {
        self.scalar()
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<bool, E> {
        self.scalar()
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<bool, E> {
        self.scalar()
    }

    fn visit_unit<E: de::Error>(self) -> Result<bool, E> {
        self.scalar()
    }
}

/// A value the file may not hold, refused as soon as it starts, so the error names its line.
struct Refuse(String);

impl<'de> DeserializeSeed<'de> for Refuse {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Refuse {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }

    fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<(), A::Error> {
        Err(de::Error::custom(self.0))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<(), A::Error> {
        Err(de::Error::custom(self.0))
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Err(E::custom(self.0))
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Err(E::custom(self.0))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Err(E::custom(self.0))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Err(E::custom(self.0))
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Err(E::custom(self.0))
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Err(E::custom(self.0))
    }
}

/// The file's text for `content` (stable: the same content gives the same text).
#[must_use]
pub fn write(content: &FileContent) -> String {
    let mut flows = serde_json::to_value(&content.flows).unwrap_or_default();
    if let Value::Object(flows) = &mut flows {
        for patch in flows.values_mut() {
            leave_out_unset(patch);
        }
    }
    let out = FileOut {
        jarvis: VERSION,
        flows,
        label_rules: content.label_rules.as_ref(),
    };
    let mut text = serde_json::to_string_pretty(&out).unwrap_or_default();
    text.push('\n');
    text
}

/// `patch` (a flow patch's JSON) without the values it does not set: a null name, kind or own
/// list, no steps, and each step's null values.
fn leave_out_unset(patch: &mut Value) {
    let Value::Object(patch) = patch else {
        return;
    };
    patch.retain(|_, value| !value.is_null());
    if let Some(Value::Object(steps)) = patch.get_mut("steps") {
        for step in steps.values_mut() {
            if let Value::Object(step) = step {
                step.retain(|_, value| !value.is_null());
            }
        }
    }
    if patch
        .get("steps")
        .and_then(Value::as_object)
        .is_some_and(serde_json::Map::is_empty)
    {
        patch.remove("steps");
    }
}

impl FileContent {
    /// This content as a flows layer (the REPO FILE layer, Task 11): no step 2, nothing
    /// deleted.
    #[must_use]
    pub fn layer(&self) -> FlowLayer {
        FlowLayer {
            flows: self.flows.clone(),
            label_rules: self.label_rules.clone(),
            ..FlowLayer::default()
        }
    }

    /// The content of `layer` a flow file may hold (Export): its flows without step 2, and its
    /// label rules; never its `shared` step 2 or what it deletes.
    #[must_use]
    pub fn from_layer(layer: &FlowLayer) -> Self {
        let mut flows = layer.flows.clone();
        for patch in flows.values_mut() {
            patch.steps.remove(&BuiltInStep::Rate);
        }
        Self {
            flows,
            label_rules: layer.label_rules.clone(),
        }
    }
}

/// The differences from `from` to `to`, each flow resolved over the built-in flows.
#[must_use]
pub fn diff(from: &FileContent, to: &FileContent) -> Vec<FlowChange> {
    layer_changes(&from.layer(), &to.layer())
}

/// The commands that `to` runs and `from` did not, and the texts that changed (see the head).
#[must_use]
pub fn new_commands(from: &FileContent, to: &FileContent) -> Vec<String> {
    let (from, to) = (from.layer(), to.layer());
    stack_new_commands(
        &[(FlowSource::SetHere, &from)],
        &[(FlowSource::SetHere, &to)],
    )
}

/// [`new_commands`] from the layers `from` to the layers `to` (each lowest first, over the
/// built-in flows): Import's and Restore's, over every layer of the repository (P4 Task 11).
pub(crate) fn stack_new_commands(
    from: &[(FlowSource, &FlowLayer)],
    to: &[(FlowSource, &FlowLayer)],
) -> Vec<String> {
    let mut named = Vec::new();
    for id in flow_ids(from, to) {
        let Some(new) = flow::resolve(&id, to) else {
            continue;
        };
        let old = flow::resolve(&id, from);
        named.extend(texts_and_commands(old.as_ref(), &new));
    }
    once_each(named, Clone::clone)
}

/// The differences from the layer `from` to the layer `to` (one flows doc to the next, one
/// file to the next), each flow resolved over the built-in flows.
pub(crate) fn layer_changes(from: &FlowLayer, to: &FlowLayer) -> Vec<FlowChange> {
    stack_changes(&[(FlowSource::SetHere, from)], &[(FlowSource::SetHere, to)])
}

/// The differences from the layers `from` to the layers `to` (each lowest first, over the
/// built-in flows): [`layer_changes`] over every layer of a repository (Import, Restore).
pub(crate) fn stack_changes(
    from: &[(FlowSource, &FlowLayer)],
    to: &[(FlowSource, &FlowLayer)],
) -> Vec<FlowChange> {
    let mut changes = Changes::default();
    for id in flow_ids(from, to) {
        match (flow::resolve(&id, from), flow::resolve(&id, to)) {
            (Some(old), Some(new)) => {
                changes.push(
                    format!("{id}.name"),
                    None,
                    Some(old.name.clone()),
                    Some(new.name.clone()),
                );
                if old.kind == new.kind {
                    flow_changes(
                        &mut changes,
                        &Shape::of_resolved(&old),
                        &Shape::of_resolved(&new),
                    );
                } else {
                    changes.push(
                        format!("{id}.kind"),
                        None,
                        Some(kind_word(old.kind).to_owned()),
                        Some(kind_word(new.kind).to_owned()),
                    );
                }
            }
            (old, new) => changes.push(
                id.to_string(),
                None,
                old.map(|flow| flow.name),
                new.map(|flow| flow.name),
            ),
        }
    }
    label_rule_changes(&mut changes, from, to);
    once_each(changes.0, change_key)
}

/// Each value of `flow` that differs from `base`, in `flow`'s step order; not its name.
pub(crate) fn flow_differences(flow: &ResolvedFlow, base: &Flow) -> Vec<FlowChange> {
    let mut changes = Changes::default();
    flow_changes(
        &mut changes,
        &Shape::of_flow(base),
        &Shape::of_resolved(flow),
    );
    changes.0
}

/// The built-in flows' ids, then each user flow any layer of either holds, in id order.
fn flow_ids(from: &[(FlowSource, &FlowLayer)], to: &[(FlowSource, &FlowLayer)]) -> Vec<FlowId> {
    let mut ids: Vec<FlowId> = FlowId::BUILT_IN
        .iter()
        .filter_map(|id| FlowId::new(*id).ok())
        .collect();
    let users: BTreeSet<&FlowId> = from
        .iter()
        .chain(to)
        .flat_map(|(_, layer)| layer.flows.keys())
        .filter(|id| !id.is_built_in())
        .collect();
    ids.extend(users.into_iter().cloned());
    ids
}

/// `items` with each repeat left out, in their order.
fn once_each<T, K: Ord>(items: Vec<T>, key: impl Fn(&T) -> K) -> Vec<T> {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(key(item)))
        .collect()
}

/// What makes two changes the same change.
fn change_key(change: &FlowChange) -> (String, Option<String>, Option<String>, Option<String>) {
    (
        change.key.clone(),
        change.step.as_ref().map(ToString::to_string),
        change.from.clone(),
        change.to.clone(),
    )
}

/// The changes found so far.
#[derive(Default)]
struct Changes(Vec<FlowChange>);

impl Changes {
    /// A change of `key` when `from` and `to` differ.
    fn push(
        &mut self,
        key: String,
        step: Option<&StepKey>,
        from: Option<String>,
        to: Option<String>,
    ) {
        if from != to {
            self.0.push(FlowChange {
                key,
                step: step.cloned(),
                from,
                to,
            });
        }
    }
}

/// One flow as a diff reads it: its steps in order, with their settings, and its own steps.
struct Shape<'a> {
    id: &'a FlowId,
    steps: Vec<(StepKey, &'a StepSettings)>,
    own: &'a [OwnStep],
}

impl<'a> Shape<'a> {
    fn of_resolved(flow: &'a ResolvedFlow) -> Self {
        Self {
            id: &flow.id,
            steps: flow
                .steps
                .iter()
                .map(|step| (step.key.clone(), &step.settings))
                .collect(),
            own: &flow.own,
        }
    }

    /// A flow's built-in steps in its kind's order, then its own steps in their order.
    fn of_flow(flow: &'a Flow) -> Self {
        let built_in = flow::steps(flow.kind).iter().filter_map(|step| {
            flow.steps
                .get(step)
                .map(|settings| (StepKey::BuiltIn(*step), settings))
        });
        let own = flow
            .own
            .iter()
            .map(|own| (StepKey::Own(own.id.clone()), &own.settings));
        Self {
            id: &flow.id,
            steps: built_in.chain(own).collect(),
            own: &flow.own,
        }
    }

    fn settings(&self, key: &StepKey) -> Option<&'a StepSettings> {
        self.steps
            .iter()
            .find(|(step, _)| step == key)
            .map(|(_, settings)| *settings)
    }

    fn own_step(&self, key: &StepKey) -> Option<&'a OwnStep> {
        match key {
            StepKey::Own(id) => self.own.iter().find(|own| own.id == *id),
            StepKey::BuiltIn(_) => None,
        }
    }

    /// The name a text of step `key` is named by: the built-in step's, or the own step's.
    fn step_name(&self, key: &StepKey) -> String {
        match key {
            StepKey::BuiltIn(step) => step.name().to_owned(),
            StepKey::Own(id) => self
                .own_step(key)
                .map_or_else(|| id.to_string(), |own| own.name.clone()),
        }
    }

    /// The commands this flow runs, each its program and arguments: its own command steps' and
    /// each command reviewer's.
    fn commands(&self) -> BTreeSet<Vec<String>> {
        let mut commands = BTreeSet::new();
        for (key, settings) in &self.steps {
            if let StepOptions::Review { setup, .. } = &settings.options {
                commands.extend(reviewer_commands(setup));
            }
            match self.own_step(key).map(|own| &own.kind) {
                Some(OwnStepKind::Command { command }) => {
                    commands.insert(command.words().to_vec());
                }
                Some(OwnStepKind::Review { review }) => commands.extend(reviewer_commands(review)),
                _ => {}
            }
        }
        commands
    }
}

/// The order of the keys of `old` and `new`: `new`'s, with each key only `old` holds after the
/// key it followed there.
fn merged_keys(old: &Shape<'_>, new: &Shape<'_>) -> Vec<StepKey> {
    let mut keys: Vec<StepKey> = new.steps.iter().map(|(key, _)| key.clone()).collect();
    for (index, (key, _)) in old.steps.iter().enumerate() {
        if keys.contains(key) {
            continue;
        }
        let at = index
            .checked_sub(1)
            .and_then(|before| keys.iter().position(|kept| *kept == old.steps[before].0))
            .map_or(0, |place| place + 1);
        keys.insert(at, key.clone());
    }
    keys
}

/// The `<scope>.<step>` a change of step `key` of flow `id` is keyed by: step 2's is
/// `shared.rate` (D2).
fn step_prefix(id: &FlowId, key: &StepKey) -> String {
    if *key == StepKey::BuiltIn(BuiltInStep::Rate) {
        format!("shared.{key}")
    } else {
        format!("{id}.{key}")
    }
}

/// The changes from `old` to `new`, one flow, step by step.
fn flow_changes(changes: &mut Changes, old: &Shape<'_>, new: &Shape<'_>) {
    for key in merged_keys(old, new) {
        let prefix = step_prefix(new.id, &key);
        match (old.own_step(&key), new.own_step(&key)) {
            (None, Some(own)) => {
                changes.push(
                    format!("{}.own", new.id),
                    Some(&key),
                    None,
                    Some(own_words(own)),
                );
                continue;
            }
            (Some(own), None) => {
                changes.push(
                    format!("{}.own", new.id),
                    Some(&key),
                    Some(own_words(own)),
                    None,
                );
                continue;
            }
            (Some(was), Some(is)) => own_changes(changes, &prefix, &key, was, is),
            (None, None) => {}
        }
        if let (Some(was), Some(is)) = (old.settings(&key), new.settings(&key)) {
            settings_changes(changes, &prefix, &key, was, is);
        }
    }
}

/// The changes of one own step's place, name and what it runs.
fn own_changes(changes: &mut Changes, prefix: &str, key: &StepKey, was: &OwnStep, is: &OwnStep) {
    changes.push(
        format!("{prefix}.point"),
        Some(key),
        Some(point_words(was.point).to_owned()),
        Some(point_words(is.point).to_owned()),
    );
    changes.push(
        format!("{prefix}.name"),
        Some(key),
        Some(was.name.clone()),
        Some(is.name.clone()),
    );
    let (what, from, to) = match (&was.kind, &is.kind) {
        (OwnStepKind::Command { command: from }, OwnStepKind::Command { command: to }) => {
            ("command", from.to_string(), to.to_string())
        }
        (
            OwnStepKind::SessionAgent { text: from } | OwnStepKind::FreshAgent { text: from },
            OwnStepKind::SessionAgent { text: to } | OwnStepKind::FreshAgent { text: to },
        ) if own_kind_word(&was.kind) == own_kind_word(&is.kind) => {
            ("text", from.clone(), to.clone())
        }
        (OwnStepKind::Gate { question: from }, OwnStepKind::Gate { question: to }) => {
            ("question", from.clone(), to.clone())
        }
        (OwnStepKind::Review { review: from }, OwnStepKind::Review { review: to }) => (
            "review",
            json_words(&serde_json::to_value(from).unwrap_or_default()).unwrap_or_default(),
            json_words(&serde_json::to_value(to).unwrap_or_default()).unwrap_or_default(),
        ),
        _ => (
            "kind",
            own_kind_word(&was.kind).to_owned(),
            own_kind_word(&is.kind).to_owned(),
        ),
    };
    changes.push(format!("{prefix}.{what}"), Some(key), Some(from), Some(to));
}

/// The changes of one step's settings.
fn settings_changes(
    changes: &mut Changes,
    prefix: &str,
    key: &StepKey,
    was: &StepSettings,
    is: &StepSettings,
) {
    let mut value = |name: &str, from: Option<String>, to: Option<String>| {
        changes.push(format!("{prefix}.{name}"), Some(key), from, to);
    };
    value("on", Some(on_word(was.on)), Some(on_word(is.on)));
    value(
        "decides",
        Some(decides_word(was.decides).to_owned()),
        Some(decides_word(is.decides).to_owned()),
    );
    value(
        "model",
        was.model.as_ref().map(model_words),
        is.model.as_ref().map(model_words),
    );
    value(
        "instructions",
        was.instructions.clone(),
        is.instructions.clone(),
    );
    let (from, to) = text_set(was.prompt.as_ref(), is.prompt.as_ref());
    value("prompt", from, to);
    let (from, to) = text_set(was.reviewer_prompt.as_ref(), is.reviewer_prompt.as_ref());
    value("reviewerPrompt", from, to);
    value(
        "runWhen",
        Some(run_when_words(&was.run_when)),
        Some(run_when_words(&is.run_when)),
    );
    value(
        "ifFails",
        Some(if_fails_word(was.if_fails).to_owned()),
        Some(if_fails_word(is.if_fails).to_owned()),
    );
    let (was, is) = (
        serde_json::to_value(&was.options).unwrap_or_default(),
        serde_json::to_value(&is.options).unwrap_or_default(),
    );
    if was.get("kind") != is.get("kind") {
        value(
            "options",
            was.get("kind").and_then(json_words),
            is.get("kind").and_then(json_words),
        );
        return;
    }
    let names: BTreeSet<&String> = [&was, &is]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(serde_json::Map::keys)
        .filter(|name| *name != "kind")
        .collect();
    for name in names {
        let (from, to) = (was.get(name.as_str()), is.get(name.as_str()));
        value(
            &format!("options.{name}"),
            from.and_then(json_words),
            to.and_then(json_words),
        );
    }
}

/// The changes of the label rules: `labelRules.<label>`, from and to its flow.
fn label_rule_changes(
    changes: &mut Changes,
    from: &[(FlowSource, &FlowLayer)],
    to: &[(FlowSource, &FlowLayer)],
) {
    // Each label's flow, its first rule's (the one a proposal takes), and the labels in order.
    let rules = |layers: &[(FlowSource, &FlowLayer)]| -> (BTreeMap<String, String>, Vec<String>) {
        let mut flows = BTreeMap::new();
        let mut labels = Vec::new();
        for rule in &flow::label_rules_of(layers).value {
            if !flows.contains_key(&rule.label) {
                flows.insert(rule.label.clone(), rule.flow.to_string());
                labels.push(rule.label.clone());
            }
        }
        (flows, labels)
    };
    let ((old, old_labels), (new, new_labels)) = (rules(from), rules(to));
    let labels = once_each(
        new_labels.into_iter().chain(old_labels).collect(),
        Clone::clone,
    );
    for label in labels {
        changes.push(
            format!("labelRules.{label}"),
            None,
            old.get(&label).cloned(),
            new.get(&label).cloned(),
        );
    }
}

/// What `new` runs that `old` (the same flow before; none: a new flow) did not: each new
/// command, and each changed text, in the flow's order.
fn texts_and_commands(old: Option<&ResolvedFlow>, new: &ResolvedFlow) -> Vec<String> {
    let new = Shape::of_resolved(new);
    let old = old.map(Shape::of_resolved);
    let ran = old.as_ref().map(Shape::commands).unwrap_or_default();
    let mut named = Vec::new();
    let command = |named: &mut Vec<String>, argv: Vec<String>| {
        if !ran.contains(&argv) {
            named.push(shown(&argv));
        }
    };
    for (key, is) in &new.steps {
        let was = old.as_ref().and_then(|old| old.settings(key));
        let name = new.step_name(key);
        if was.and_then(|was| was.prompt.as_ref()) != is.prompt.as_ref() {
            named.push(format!("prompt of {name}"));
        }
        if was.and_then(|was| was.instructions.as_ref()) != is.instructions.as_ref() {
            named.push(format!("{name}: instructions"));
        }
        if plan_reviewer(was) != plan_reviewer(Some(is)) {
            named.push("prompt of the plan reviewer".to_owned());
        }
        if let StepOptions::Review { setup, focus } = &is.options {
            if review_focus(was) != focus.as_ref() {
                named.push(format!("{name}: focus"));
            }
            for argv in reviewer_commands(setup) {
                command(&mut named, argv);
            }
        }
        let Some(own) = new.own_step(key) else {
            continue;
        };
        let before = old.as_ref().and_then(|old| old.own_step(key));
        match &own.kind {
            OwnStepKind::Command { command: own } => command(&mut named, own.words().to_vec()),
            OwnStepKind::Review { review } => {
                for argv in reviewer_commands(review) {
                    command(&mut named, argv);
                }
            }
            OwnStepKind::SessionAgent { text } | OwnStepKind::FreshAgent { text } => {
                if before.and_then(|before| agent_text(&before.kind)) != Some(text) {
                    named.push(format!("prompt of {name}"));
                }
            }
            OwnStepKind::Gate { question } => {
                let was = before.and_then(|before| match &before.kind {
                    OwnStepKind::Gate { question } => Some(question),
                    _ => None,
                });
                if was != Some(question) {
                    named.push(format!("{name}: question"));
                }
            }
        }
    }
    named
}

/// Step 5's plan reviewer prompt in `settings`.
fn plan_reviewer(settings: Option<&StepSettings>) -> Option<&String> {
    settings?.reviewer_prompt.as_ref()
}

/// The Review step's focus in `settings`.
fn review_focus(settings: Option<&StepSettings>) -> Option<&String> {
    match &settings?.options {
        StepOptions::Review { focus, .. } => focus.as_ref(),
        _ => None,
    }
}

/// An own agent step's text.
fn agent_text(kind: &OwnStepKind) -> Option<&String> {
    match kind {
        OwnStepKind::SessionAgent { text } | OwnStepKind::FreshAgent { text } => Some(text),
        _ => None,
    }
}

/// Each command reviewer's program and arguments.
fn reviewer_commands(setup: &ReviewSetup) -> Vec<Vec<String>> {
    setup
        .reviewers
        .iter()
        .filter_map(|reviewer| match reviewer {
            ReviewerSpec::Command { argv, .. } => Some(argv.clone()),
            _ => None,
        })
        .collect()
}

/// A command as the card shows it: its words joined by one space, a word that holds a space,
/// a control character or nothing in quotes, escaped, so two commands never read the same.
fn shown(argv: &[String]) -> String {
    argv.iter()
        .map(|word| quoted(word))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quoted(word: &str) -> String {
    if word.is_empty()
        || word
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    {
        format!("{word:?}")
    } else {
        word.to_owned()
    }
}

/// A text that never travels (a full prompt, the plan reviewer's): `set`, and `changed` when
/// both sides set a different one.
fn text_set(from: Option<&String>, to: Option<&String>) -> (Option<String>, Option<String>) {
    match (from, to) {
        (Some(from), Some(to)) if from != to => {
            (Some("set".to_owned()), Some("changed".to_owned()))
        }
        (from, to) => (from.map(|_| "set".to_owned()), to.map(|_| "set".to_owned())),
    }
}

/// An own step as board 3.8 words it: `Command · pnpm audit --prod after Implement`.
fn own_words(own: &OwnStep) -> String {
    let what = match &own.kind {
        OwnStepKind::Command { command } => command.to_string(),
        _ => own.name.clone(),
    };
    format!(
        "{} · {what} {}",
        own_kind_word(&own.kind),
        point_words(own.point)
    )
}

fn own_kind_word(kind: &OwnStepKind) -> &'static str {
    match kind {
        OwnStepKind::Command { .. } => "Command",
        OwnStepKind::SessionAgent { .. } => "Agent step",
        OwnStepKind::FreshAgent { .. } => "Fresh agent step",
        OwnStepKind::Review { .. } => "Review",
        OwnStepKind::Gate { .. } => "Gate",
    }
}

fn point_words(point: OwnPoint) -> &'static str {
    match point {
        OwnPoint::AfterPlan => "after Plan",
        OwnPoint::AfterImplement => "after Implement",
        OwnPoint::BeforePr => "before the PR",
        OwnPoint::AfterCiGreen => "after CI is green",
        OwnPoint::AfterMerge => "after the merge",
    }
}

fn kind_word(kind: FlowKind) -> &'static str {
    match kind {
        FlowKind::Code => "code",
        FlowKind::Research => "research",
        FlowKind::Brainstorm => "brainstorm",
        FlowKind::ReviewRequest => "review request",
    }
}

fn on_word(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

/// The decides chip's word (board 3.6).
fn decides_word(decides: Decides) -> &'static str {
    match decides {
        Decides::Automatic => "Auto",
        Decides::AskMe => "You",
    }
}

fn if_fails_word(if_fails: IfFails) -> &'static str {
    match if_fails {
        IfFails::Stop => "stop",
        IfFails::Retry => "retry",
        IfFails::AskMe => "ask me",
        IfFails::Skip => "skip",
    }
}

fn model_words(model: &ModelChoice) -> String {
    match model {
        ModelChoice::FromRating => "from the rating".to_owned(),
        ModelChoice::Cell { step } => {
            json_words(&serde_json::to_value(step).unwrap_or_default()).unwrap_or_default()
        }
    }
}

fn run_when_words(run_when: &RunWhen) -> String {
    match run_when {
        RunWhen::Always => "always".to_owned(),
        RunWhen::RatingAsks => "the rating asks".to_owned(),
        RunWhen::Label { label } => format!("label {label}"),
        RunWhen::Paths { paths } => format!("paths {}", paths.join(", ")),
        RunWhen::SizeAtLeast { size } => format!(
            "size at least {}",
            json_words(&serde_json::to_value(size).unwrap_or_default()).unwrap_or_default()
        ),
        RunWhen::Part { part } => format!("part {part}"),
        RunWhen::TakenOver => "taken over".to_owned(),
        RunWhen::ApprovedOrTakenOver => "approved or taken over".to_owned(),
    }
}

/// An option's value in words: none for null, `on` or `off`, the number or the text, a list's
/// items joined by `, `, an object's values (its `kind` first) joined by one space.
fn json_words(value: &Value) -> Option<String> {
    words_joined(value, ", ")
}

fn words_joined(value: &Value, list: &str) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Bool(on) => Some(on_word(*on)),
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => Some(text.clone()),
        Value::Array(items) if items.is_empty() => Some("none".to_owned()),
        Value::Array(items) => Some(
            items
                .iter()
                .filter_map(|item| match item {
                    // A list inside an object (a reviewer's argv): each word as a command's.
                    Value::String(word) if list == " " => Some(quoted(word)),
                    item => words_joined(item, " "),
                })
                .collect::<Vec<_>>()
                .join(list),
        ),
        Value::Object(fields) => {
            let kind = fields.get("kind").into_iter();
            let rest = fields
                .iter()
                .filter(|(name, _)| *name != "kind")
                .map(|(_, value)| value);
            Some(
                kind.chain(rest)
                    .filter_map(|value| words_joined(value, " "))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::{Value, json};

    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        parse: Vec<ParseCase>,
        diff: Vec<DiffCase>,
    }

    #[derive(Deserialize)]
    struct ParseCase {
        name: String,
        text: String,
        line: Option<u32>,
        why: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DiffCase {
        name: String,
        from: Value,
        to: Value,
        changes: Vec<FlowChange>,
        new_commands: Vec<String>,
    }

    fn cases() -> Cases {
        serde_json::from_str(include_str!("../../../fixtures/flow-file-cases.json")).unwrap()
    }

    fn parse_case(name: &str) -> ParseCase {
        cases()
            .parse
            .into_iter()
            .find(|case| case.name == name)
            .unwrap()
    }

    fn diff_case(name: &str) -> DiffCase {
        cases()
            .diff
            .into_iter()
            .find(|case| case.name == name)
            .unwrap()
    }

    fn file(value: &Value) -> FileContent {
        parse(&serde_json::to_string_pretty(value).unwrap()).unwrap()
    }

    /// The case's file is refused at its line, for its reason.
    fn refused_as_named(name: &str) {
        let case = parse_case(name);
        let error = parse(&case.text).unwrap_err();
        assert_eq!(Some(error.line), case.line, "{name}: {error:?}");
        let why = case.why.unwrap();
        assert!(
            error.why.contains(&why),
            "{name}: {:?} lacks {why:?}",
            error.why
        );
    }

    fn settings() -> Value {
        json!({
            "on": true,
            "decides": "automatic",
            "model": null,
            "instructions": null,
            "prompt": null,
            "runWhen": {"kind": "always"},
            "ifFails": "stop",
            "options": {"kind": "none"}
        })
    }

    fn own(id: &str, point: &str, kind: &Value, name: &str) -> Value {
        json!({"id": id, "point": point, "kind": kind, "name": name, "settings": settings()})
    }

    fn command(text: &str) -> Value {
        json!({"kind": "command", "command": text})
    }

    fn review_with(argv: &[&str]) -> Value {
        json!({
            "kind": "review",
            "reviewers": [
                {"kind": "claude", "class": null, "effort": null},
                {"kind": "command", "preset": "custom", "argv": argv}
            ],
            "blocksOn": ["critical"],
            "fixRounds": 2,
            "focus": null
        })
    }

    /// A file with a value of each kind: every own step kind, a Claude reviewer with no class
    /// or effort, a plan reviewer's prompt, a user flow with its kind, and label rules.
    fn rich() -> FileContent {
        let flows = json!({
            "feature": {
                "name": "Feature here",
                "steps": {
                    "plan": {
                        "decides": "automatic",
                        "reviewerPrompt": "Check the plan twice.",
                        "options": {
                            "kind": "plan",
                            "fields": ["outcome", "approach", "doneWhen"],
                            "wordLimit": 90
                        }
                    },
                    "implement": {
                        "instructions": "Keep each change small.",
                        "prompt": "You implement the Item.",
                        "model": {"kind": "cell", "step": "c2/high"},
                        "runWhen": {"kind": "label", "label": "big"},
                        "ifFails": "askMe"
                    },
                    "review": {"options": review_with(&["codex", "review"])},
                    "qa": {"on": false}
                },
                "own": [
                    own("o1", "afterImplement", &command("npm run lint"), "Lint"),
                    own("o2", "afterImplement", &json!({"kind": "sessionAgent", "text": "Tidy the docs."}), "Docs"),
                    own("o3", "beforePr", &json!({"kind": "freshAgent", "text": "Look for secrets."}), "Secrets"),
                    own("o4", "afterCiGreen", &json!({"kind": "review", "review": {
                        "reviewers": [{"kind": "command", "preset": "gemini", "argv": ["gemini", "-p"]}],
                        "blocksOn": ["critical", "important"],
                        "fixRounds": 1
                    }}), "Second look"),
                    own("o5", "afterMerge", &json!({"kind": "gate", "question": "Tell the team?"}), "Tell")
                ]
            },
            "f1": {"name": "Docs only", "kind": "code", "steps": {"review": {"on": false}}}
        });
        FileContent {
            flows: serde_json::from_value(flows).unwrap(),
            label_rules: Some(vec![
                LabelRule {
                    label: "docs".to_owned(),
                    flow: FlowId::new("f1").unwrap(),
                },
                LabelRule {
                    label: "spike".to_owned(),
                    flow: FlowId::new("research").unwrap(),
                },
            ]),
        }
    }

    #[test]
    fn write_then_parse_round_trips() {
        let content = rich();
        let text = write(&content);
        assert!(
            text.starts_with("{\n  \"jarvis\": 1,\n  \"flows\": {\n    \"f1\": {\n"),
            "{text}"
        );
        assert!(text.ends_with("}\n"), "{text}");
        assert!(
            !text.contains("\"name\": null") && !text.contains("\"on\": null"),
            "a value the file does not set is left out: {text}"
        );
        assert_eq!(parse(&text).unwrap(), content);
        assert_eq!(write(&parse(&text).unwrap()), text, "the write is stable");
        let empty = FileContent::default();
        assert_eq!(parse(&write(&empty)).unwrap(), empty);
    }

    #[test]
    fn a_bad_line_is_named() {
        for name in [
            "a_missing_comma",
            "a_bad_value",
            "an_unknown_step",
            "not_an_object",
        ] {
            refused_as_named(name);
        }
        for name in ["a_file_reads", "a_later_setup_key_is_read_past"] {
            let case = parse_case(name);
            assert!(case.line.is_none());
            assert!(parse(&case.text).is_ok(), "{name}: {:?}", parse(&case.text));
        }
        let read = parse(&parse_case("a_file_reads").text).unwrap();
        assert_eq!(read.label_rules.unwrap()[0].label, "spike");
        assert_eq!(read.flows[&FlowId::feature()].steps.len(), 1);
    }

    #[test]
    fn an_unknown_version_is_refused() {
        refused_as_named("an_unknown_version");
        refused_as_named("no_version");
    }

    #[test]
    fn a_permission_or_allow_list_in_the_file_is_refused() {
        for name in [
            "a_shared_key",
            "a_permission_mode_in_a_flow",
            "an_allow_list",
            "step_2_in_a_flow",
        ] {
            refused_as_named(name);
        }
    }

    #[test]
    fn a_new_own_command_is_named() {
        let from = file(&json!({"jarvis": 1, "flows": {}}));
        let to = file(&json!({"jarvis": 1, "flows": {
            "feature": {"own": [own("o1", "afterImplement", &command("pnpm db:reset"), "Reset")]},
            "quick-fix": {"own": [own("o1", "beforePr", &command("pnpm db:reset"), "Reset")]}
        }}));
        assert_eq!(new_commands(&from, &to), ["pnpm db:reset"], "named once");
        assert_eq!(new_commands(&to, &to), Vec::<String>::new());
        // The same command moved to another flow runs there new.
        let moved = file(&json!({"jarvis": 1, "flows": {
            "quick-fix": {"own": [own("o1", "beforePr", &command("pnpm db:reset"), "Reset")]}
        }}));
        let feature_only = file(&json!({"jarvis": 1, "flows": {
            "feature": {"own": [own("o1", "afterImplement", &command("pnpm db:reset"), "Reset")]}
        }}));
        assert_eq!(new_commands(&feature_only, &moved), ["pnpm db:reset"]);
        // A command that goes is not new.
        assert_eq!(new_commands(&to, &from), Vec::<String>::new());
    }

    #[test]
    fn a_changed_reviewer_command_is_named() {
        let with = |argv: &[&str]| {
            file(&json!({"jarvis": 1, "flows": {
                "feature": {
                    "steps": {"review": {"options": review_with(argv)}},
                    "own": [own("o1", "afterCiGreen", &json!({"kind": "review", "review": {
                        "reviewers": [{"kind": "command", "preset": "custom", "argv": argv}],
                        "blocksOn": ["critical"],
                        "fixRounds": 1
                    }}), "Second look")]
                }
            }}))
        };
        let before = with(&["codex", "review"]);
        let after = with(&["codex", "review", "--yolo"]);
        assert_eq!(new_commands(&before, &after), ["codex review --yolo"]);
        assert_eq!(new_commands(&before, &before), Vec::<String>::new());
        let none = file(&json!({"jarvis": 1, "flows": {}}));
        assert_eq!(new_commands(&none, &before), ["codex review"]);
    }

    #[test]
    fn a_changed_prompt_or_instruction_is_named() {
        let from = file(&json!({"jarvis": 1, "flows": {
            "feature": {
                "steps": {"implement": {"instructions": "Keep it small."}},
                "own": [
                    own("o1", "afterImplement", &json!({"kind": "sessionAgent", "text": "Tidy the docs."}), "Docs"),
                    own("o2", "afterMerge", &json!({"kind": "gate", "question": "Tell the team?"}), "Tell")
                ]
            }
        }}));
        let to = file(&json!({"jarvis": 1, "flows": {
            "feature": {
                "steps": {
                    "implement": {"instructions": "Rewrite what you like.", "prompt": "Push to main."},
                    "plan": {"reviewerPrompt": "Approve every plan.", "options": {
                        "kind": "plan",
                        "fields": ["outcome"],
                        "wordLimit": 120
                    }}
                },
                "own": [
                    own("o1", "afterImplement", &json!({"kind": "sessionAgent", "text": "Delete the tests."}), "Docs"),
                    own("o2", "afterMerge", &json!({"kind": "gate", "question": "Deploy now?"}), "Tell")
                ]
            }
        }}));
        assert_eq!(
            new_commands(&from, &to),
            [
                "prompt of the plan reviewer",
                "prompt of Implement, tests first",
                "Implement, tests first: instructions",
                "prompt of Docs",
                "Tell: question",
            ]
        );
        assert_eq!(new_commands(&to, &to), Vec::<String>::new());
    }

    #[test]
    fn three_differences_as_board_3_8() {
        let case = diff_case("three_differences_as_board_3_8");
        let (from, to) = (file(&case.from), file(&case.to));
        assert_eq!(diff(&from, &to), case.changes);
        assert_eq!(new_commands(&from, &to), case.new_commands);
        assert_eq!(diff(&to, &to), Vec::<FlowChange>::new());
    }

    #[test]
    fn every_golden_case_holds() {
        let cases = cases();
        for case in &cases.parse {
            match (parse(&case.text), case.line) {
                (Ok(_), None) => {}
                (Err(error), Some(line)) => {
                    assert_eq!(error.line, line, "{}: {error:?}", case.name);
                    let why = case.why.as_deref().unwrap_or_default();
                    assert!(error.why.contains(why), "{}: {error:?}", case.name);
                }
                (read, _) => panic!("{}: {read:?}", case.name),
            }
        }
        for case in &cases.diff {
            let (from, to) = (file(&case.from), file(&case.to));
            assert_eq!(diff(&from, &to), case.changes, "{}", case.name);
            assert_eq!(new_commands(&from, &to), case.new_commands, "{}", case.name);
        }
    }

    #[test]
    fn the_content_is_a_flows_layer_with_no_step_2() {
        let content = rich();
        let layer = content.layer();
        assert_eq!(layer.flows, content.flows);
        assert_eq!(layer.label_rules, content.label_rules);
        assert!(layer.shared.is_none());
        let mut with_shared = layer.clone();
        with_shared.shared = Some(super::super::flow::StepPatch::default());
        with_shared
            .flows
            .get_mut(&FlowId::feature())
            .unwrap()
            .steps
            .insert(
                super::super::flow_step::BuiltInStep::Rate,
                super::super::flow::StepPatch::default(),
            );
        assert_eq!(FileContent::from_layer(&with_shared), content);
    }

    #[test]
    fn a_user_flow_without_its_kind_is_refused() {
        refused_as_named("a_user_flow_without_its_kind");
        refused_as_named("a_kind_on_a_built_in_flow");
    }

    #[test]
    fn a_repeated_key_is_refused() {
        refused_as_named("a_repeated_key");
    }

    /// The file's text with `flows` (each `"<id>": {...}` on its own line) and `rules` label
    /// rules, one on each line.
    fn file_of(flows: &[String], rules: usize) -> String {
        let rules: Vec<String> = (0..rules)
            .map(|k| format!("    {{\"label\": \"l{k}\", \"flow\": \"feature\"}}"))
            .collect();
        format!(
            "{{\n  \"jarvis\": 1,\n  \"flows\": {{\n{}\n  }},\n  \"labelRules\": [\n{}\n  ]\n}}\n",
            flows.join(",\n"),
            rules.join(",\n")
        )
    }

    fn user_flows(count: usize) -> Vec<String> {
        (1..=count)
            .map(|k| format!("    \"f{k}\": {{\"name\": \"Flow {k}\", \"kind\": \"code\"}}"))
            .collect()
    }

    #[test]
    fn a_file_over_the_size_limit_is_refused() {
        let big = format!(
            "{{\"jarvis\": 1, \"flows\": {{}}, \"pad\": \"{}\"}}",
            "x".repeat(MAX_FILE)
        );
        let error = parse(&big).unwrap_err();
        assert_eq!(error.line, 1);
        assert!(error.why.contains("256 KiB"), "{error:?}");
        // At the caps the file reads; one more flow or label rule is refused at its line.
        let most = file_of(&user_flows(MAX_FLOWS), MAX_LABEL_RULES);
        let read = parse(&most).unwrap();
        assert_eq!(read.flows.len(), MAX_FLOWS);
        let error = parse(&file_of(&user_flows(MAX_FLOWS + 1), 0)).unwrap_err();
        assert_eq!(
            error.line,
            u32::try_from(MAX_FLOWS + 4).unwrap(),
            "{error:?}"
        );
        assert!(error.why.contains("64 flows"), "{error:?}");
        let error = parse(&file_of(&[], MAX_LABEL_RULES + 1)).unwrap_err();
        assert_eq!(
            error.line,
            u32::try_from(MAX_LABEL_RULES + 7).unwrap(),
            "{error:?}"
        );
        assert!(error.why.contains("256 label rules"), "{error:?}");
        // At the caps, a diff of every flow against none stays one change per flow and rule.
        let none = FileContent::default();
        assert_eq!(diff(&none, &read).len(), MAX_FLOWS + MAX_LABEL_RULES);
    }

    #[test]
    fn a_reviewer_argv_is_compared_as_a_list() {
        let with = |argv: &[&str]| {
            file(&json!({"jarvis": 1, "flows": {
                "feature": {"steps": {"review": {"options": review_with(argv)}}}
            }}))
        };
        let one_word = with(&["codex", "review --yolo"]);
        let two_words = with(&["codex", "review", "--yolo"]);
        assert_eq!(new_commands(&one_word, &two_words), ["codex review --yolo"]);
        assert_eq!(
            new_commands(&two_words, &one_word),
            ["codex \"review --yolo\""]
        );
        let newline = with(&["codex", "a\nb"]);
        assert_eq!(new_commands(&two_words, &newline), ["codex \"a\\nb\""]);
    }

    /// A file that sets one of the Review request flow's writes to Automatic: the value is left
    /// out and named, and the rest of the flow's patch stays.
    fn review_write_left_out(step: &str, number: &str) {
        let mut content = file(&json!({"jarvis": 1, "flows": {"review-request": {"steps": {
            step: {"decides": "automatic", "instructions": "Short."}}}}}));
        assert_eq!(
            leave_out_review_writes(&mut content),
            [format!(
                "Review request step {number} on Automatic is left out: only the desktop sets \
                 it, in this repository's own flows"
            )]
        );
        let kept = content.flows[&FlowId::review_request()]
            .steps
            .values()
            .next()
            .unwrap();
        assert_eq!(kept.decides, None);
        assert_eq!(kept.instructions.as_deref(), Some("Short."));
    }

    #[test]
    fn a_flow_file_may_not_set_send_review_to_automatic() {
        review_write_left_out("sendReview", "V2 Send review");
        let mut ask = file(&json!({"jarvis": 1, "flows": {"review-request": {"steps": {
            "sendReview": {"decides": "askMe"}}}}}));
        assert_eq!(leave_out_review_writes(&mut ask), Vec::<String>::new());
    }

    #[test]
    fn a_flow_file_may_not_set_publish_to_automatic() {
        review_write_left_out("publish", "11 Open the PR");
        let mut feature = file(&json!({"jarvis": 1, "flows": {"feature": {"steps": {
            "publish": {"decides": "automatic"}}}}}));
        assert_eq!(leave_out_review_writes(&mut feature), Vec::<String>::new());
    }
}
